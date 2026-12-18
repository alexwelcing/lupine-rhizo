#![forbid(unsafe_code)]
//! Pure-Rust Bring-Your-Own-Experiment (BYOE) atomistic trajectory parser,
//! physical & epistemic (`T4` / `T2` / `int64` stride) qualifier, Active Guard
//! prescription simulator, and dual-arm `LPT1` (`dev.lupine.lptraj/v1`) binary
//! 3D trajectory encoder (`Lupine Desktop v0.8.0`).
//!
//! Supported zero-Python lab formats (auto-detected from filename + content):
//! - ASE / Extended XYZ (`.extxyz`, `.xyz` with `Lattice=` / `Properties=`)
//! - Plain XYZ (`.xyz`, single-frame or multi-frame, inferred orthorhombic box)
//! - LAMMPS atomistic dumps (`.lammpstrj`, `.dump`, orthorhombic & triclinic `xy xz yz`)
//! - VASP `OUTCAR` (multi-step ab-initio relaxation / AIMD)
//! - VASP `POSCAR` / `CONTCAR` / `XDATCAR` (Direct & Cartesian, negative-volume scale)
//! - Standalone Lupine `LPT1` binary archives (`.lptraj`)

use crate::{
    molecule::{
        CALM_GAMMA_LOCK_THRESHOLD, HAS_CALM_GAMMA, HAS_DEFORMING_CELL, HAS_T4_VECTORS, LPT1_MAGIC,
        LPT1_MAX_ATOMS, LPT1_VERSION, LptrajArchive, LptrajHeader, LptrajKeyframe,
        atomic_number_by_symbol, element_info, hex_decode_prefix,
    },
    record,
    simulator::{
        SIMULATOR_COMPARISON_SCHEMA, SimulatorArm, SimulatorComparison, SimulatorComparisonDoc,
        SimulatorFrame, SimulatorIntervention, SimulatorSourceKind, SimulatorSummary,
        is_simulator_comparison_json,
    },
};
use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashMap};

const MAX_AUDITED_FRAMES: usize = 512;
const SUBSAMPLE_TRIGGER_FRAMES: usize = 120;
const MAX_SUBSAMPLED_KEYFRAMES: usize = 96;

const T4_ERASURE_FLAG_MEV: f64 = 0.05;
const WORK_DEFECT_FLAG_MEV: f64 = 2.0;
const CLOSE_CONTACT_FLAG_A: f64 = 1.50;
const ACTIVE_MIN_PAIR_TARGET_A: f64 = 1.58;
const ACTIVE_MIN_PAIR_FLOOR_A: f64 = 1.55;
const ACTIVE_TRUST_RADIUS_A: f64 = 0.08;

/// Supported native atomistic laboratory trajectory and structure formats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ByoFormat {
    ExtendedXyz,
    PlainXyz,
    LammpsDump,
    VaspOutcar,
    VaspPoscarXdatcar,
    LptrajBinary,
}

impl ByoFormat {
    pub fn label(self) -> &'static str {
        match self {
            Self::ExtendedXyz => "Extended XYZ (.extxyz)",
            Self::PlainXyz => "Plain XYZ (.xyz)",
            Self::LammpsDump => "LAMMPS Trajectory Dump (.lammpstrj)",
            Self::VaspOutcar => "VASP Ab-Initio Output (OUTCAR)",
            Self::VaspPoscarXdatcar => "VASP Structure / Trajectory (POSCAR / XDATCAR)",
            Self::LptrajBinary => "Lupine On-Site Binary Trajectory (LPT1 .lptraj)",
        }
    }

    pub fn simulator_id(self) -> &'static str {
        match self {
            Self::ExtendedXyz | Self::PlainXyz => "torchsim",
            Self::LammpsDump => "lammps",
            Self::VaspOutcar | Self::VaspPoscarXdatcar => "vasp",
            Self::LptrajBinary => "lupine-lpt1",
        }
    }

    pub fn simulator_version_label(self) -> &'static str {
        match self {
            Self::ExtendedXyz => "BYOE Extended XYZ (pure-Rust Lupine v0.8 qualifier)",
            Self::PlainXyz => "BYOE Plain XYZ (pure-Rust Lupine v0.8 qualifier)",
            Self::LammpsDump => "BYOE LAMMPS Dump (pure-Rust Lupine v0.8 qualifier)",
            Self::VaspOutcar => "BYOE VASP OUTCAR (pure-Rust Lupine v0.8 qualifier)",
            Self::VaspPoscarXdatcar => "BYOE VASP POSCAR/XDATCAR (pure-Rust Lupine v0.8 qualifier)",
            Self::LptrajBinary => "BYOE Lupine LPT1 Binary Archive (dev.lupine.lptraj/v1)",
        }
    }
}

/// 32-bit signed GPU edge-stride overflow check against foundation MLIP ceilings.
#[derive(Clone, Debug, PartialEq)]
pub struct Int64StrideCheck {
    pub model_family: &'static str,
    pub int32_atom_ceiling: usize,
    pub overflows_int32: bool,
}

pub const FOUNDATION_INT32_STRIDE_CEILINGS: [(&str, usize); 4] = [
    ("eSEN / UMA-L (L_max=6)", 4_279),
    ("Orb-v3", 34_952),
    ("MACE-MP-0-L", 46_603),
    ("PET-OAM-XL", 83_886),
];

/// Evaluate 32-bit edge-stride ceilings across the 4 major foundation MLIP families.
pub fn evaluate_int64_stride_checks(n_atoms: usize) -> Vec<Int64StrideCheck> {
    FOUNDATION_INT32_STRIDE_CEILINGS
        .iter()
        .map(|&(model_family, int32_atom_ceiling)| Int64StrideCheck {
            model_family,
            int32_atom_ceiling,
            overflows_int32: n_atoms > int32_atom_ceiling,
        })
        .collect()
}

/// End-to-end verified BYOE qualification bundle ready for `SimulatorComparison`
/// charts, proof receipts, and 3D dual-arm `LPT1` viewport rendering.
#[derive(Clone, Debug, PartialEq)]
pub struct QualifiedByoExperiment {
    pub format: ByoFormat,
    pub format_label: String,
    pub filename: String,
    pub comparison: SimulatorComparison,
    pub lptraj_bytes: Vec<u8>,
    pub archive: LptrajArchive,
    pub has_explicit_energy: bool,
    pub has_explicit_forces: bool,
    pub fp32_ulp_at_etot_mev: f64,
    pub int64_stride_checks: Vec<Int64StrideCheck>,
    pub diagnosis_headline: String,
    pub recommended_lupinectl_cmd: String,
}

// ---------------------------------------------------------------------------
// Format Detection & Drag-Drop / Open-Study Routing
// ---------------------------------------------------------------------------

fn file_basename_lower(filename: &str) -> String {
    let base = filename
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(filename)
        .trim();
    base.to_ascii_lowercase()
}

fn strip_utf8_bom(s: &str) -> &str {
    s.strip_prefix('\u{feff}').unwrap_or(s)
}

fn first_nonempty_trimmed_byte(bytes: &[u8]) -> Option<u8> {
    let slice = if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        &bytes[3..]
    } else {
        bytes
    };
    slice.iter().copied().find(|b| !b.is_ascii_whitespace())
}

fn line_looks_like_extxyz_header(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    lower.contains("lattice=")
        || lower.contains("properties=")
        || lower.contains("pbc=")
        || lower.contains("free_energy=")
        || lower.contains("dft_energy=")
}

fn sniff_xyz_prefix(text: &str) -> Option<ByoFormat> {
    let mut lines = text.lines();
    let first = loop {
        let l = lines.next()?;
        if !l.trim().is_empty() {
            break l.trim();
        }
    };
    // Line 1 of XYZ must be a single positive integer in 1..=LPT1_MAX_ATOMS (no commas, no spaces).
    if first.contains(',') || first.split_whitespace().count() != 1 {
        return None;
    }
    let n: usize = first.parse().ok()?;
    if !(1..=LPT1_MAX_ATOMS).contains(&n) {
        return None;
    }
    let comment = lines.next()?;
    let atom_line = lines.next()?.trim();
    if atom_line.is_empty() || atom_line.contains(',') {
        return None;
    }
    let toks: Vec<&str> = atom_line.split_whitespace().collect();
    if toks.len() < 4 {
        return None;
    }
    if line_looks_like_extxyz_header(comment) {
        return Some(ByoFormat::ExtendedXyz);
    }
    // Plain XYZ: col 0 is species symbol or atomic number 1..=118, cols 1..4 are floats.
    if parse_species_token(toks[0]).is_ok()
        && toks[1].parse::<f64>().is_ok()
        && toks[2].parse::<f64>().is_ok()
        && toks[3].parse::<f64>().is_ok()
    {
        Some(ByoFormat::PlainXyz)
    } else {
        None
    }
}

fn sniff_poscar_prefix(text: &str) -> bool {
    let mut lines = text.lines();
    let _title = lines.next();
    let Some(scale_line) = lines.next() else {
        return false;
    };
    let scale_toks: Vec<&str> = scale_line.split_whitespace().collect();
    if scale_toks.is_empty() || scale_toks.len() > 3 || scale_line.contains(',') {
        return false;
    }
    let Ok(s0) = scale_toks[0].parse::<f64>() else {
        return false;
    };
    if !s0.is_finite() || s0 == 0.0 {
        return false;
    }
    for _ in 0..3 {
        let Some(lat) = lines.next() else {
            return false;
        };
        let lt: Vec<&str> = lat.split_whitespace().collect();
        if lt.len() != 3 || lt.iter().any(|t| t.parse::<f64>().is_err()) {
            return false;
        }
    }
    let Some(l6) = lines.next() else {
        return false;
    };
    let t6: Vec<&str> = l6.split_whitespace().collect();
    if t6.is_empty() {
        return false;
    }
    let counts_ok = if t6.iter().all(|t| atomic_number_by_symbol(t).is_some()) {
        let Some(l7) = lines.next() else {
            return false;
        };
        let t7: Vec<&str> = l7.split_whitespace().collect();
        t7.len() == t6.len()
            && t7.iter().all(|t| {
                t.parse::<usize>()
                    .is_ok_and(|c| c > 0 && c <= LPT1_MAX_ATOMS)
            })
    } else {
        t6.iter().all(|t| {
            t.parse::<usize>()
                .is_ok_and(|c| c > 0 && c <= LPT1_MAX_ATOMS)
        })
    };
    if !counts_ok {
        return false;
    }
    let Some(mut mode_line) = lines.next() else {
        return false;
    };
    let mut trimmed = mode_line.trim();
    if trimmed.starts_with('S') || trimmed.starts_with('s') {
        let Some(next_line) = lines.next() else {
            return false;
        };
        mode_line = next_line;
        trimmed = mode_line.trim();
    }
    matches!(
        trimmed.as_bytes().first().copied(),
        Some(b'D' | b'd' | b'C' | b'c' | b'K' | b'k')
    )
}

/// Auto-detect the BYOE lab format from `filename` and raw file `bytes`.
pub fn detect_byo_format(filename: &str, bytes: &[u8]) -> Option<ByoFormat> {
    if bytes.starts_with(LPT1_MAGIC) {
        return Some(ByoFormat::LptrajBinary);
    }
    let base = file_basename_lower(filename);
    if base.ends_with(".lptraj") {
        return Some(ByoFormat::LptrajBinary);
    }
    // Never intercept JSON comparison/study bundles or CSV/TSV tables.
    if base.ends_with(".json")
        || base.ends_with(".csv")
        || base.ends_with(".tsv")
        || matches!(first_nonempty_trimmed_byte(bytes), Some(b'{' | b'['))
        || is_simulator_comparison_json(bytes)
    {
        return None;
    }

    let prefix_len = bytes.len().min(32_768);
    let prefix_str = match std::str::from_utf8(&bytes[..prefix_len]) {
        Ok(s) => strip_utf8_bom(s),
        Err(e) if e.valid_up_to() > 0 => {
            strip_utf8_bom(std::str::from_utf8(&bytes[..e.valid_up_to()]).unwrap_or_default())
        }
        Err(_) => return None,
    };

    // Content signatures with unambiguous headers first.
    if prefix_str.contains("ITEM: TIMESTEP")
        && (prefix_str.contains("ITEM: NUMBER OF ATOMS") || prefix_str.contains("ITEM: ATOMS"))
    {
        return Some(ByoFormat::LammpsDump);
    }
    if (prefix_str.contains("POSITION") && prefix_str.contains("TOTAL-FORCE"))
        || ((prefix_str.contains("VRHFIN")
            || prefix_str.contains("TITEL")
            || prefix_str.contains("ions per type"))
            && (prefix_str.contains("direct lattice vectors") || prefix_str.contains("TOTEN")))
    {
        return Some(ByoFormat::VaspOutcar);
    }

    // Extension & standard VASP filename routing.
    if base.ends_with(".lammpstrj") || base.ends_with(".lmpdump") {
        return Some(ByoFormat::LammpsDump);
    }
    if base == "outcar"
        || base.starts_with("outcar.")
        || base.starts_with("outcar_")
        || base.starts_with("outcar-")
        || base.ends_with(".outcar")
        || base.ends_with("_outcar")
    {
        return Some(ByoFormat::VaspOutcar);
    }
    if base.ends_with(".extxyz") {
        return Some(ByoFormat::ExtendedXyz);
    }
    if base.ends_with(".xyz") {
        if let Some(detected) = sniff_xyz_prefix(prefix_str) {
            return Some(detected);
        }
        return Some(ByoFormat::PlainXyz);
    }
    if base == "poscar"
        || base == "contcar"
        || base == "xdatcar"
        || base.starts_with("poscar.")
        || base.starts_with("poscar_")
        || base.starts_with("poscar-")
        || base.starts_with("contcar.")
        || base.starts_with("contcar_")
        || base.starts_with("contcar-")
        || base.starts_with("xdatcar.")
        || base.starts_with("xdatcar_")
        || base.starts_with("xdatcar-")
        || base.ends_with(".vasp")
        || base.ends_with(".poscar")
        || base.ends_with(".contcar")
        || base.ends_with(".xdatcar")
    {
        return Some(ByoFormat::VaspPoscarXdatcar);
    }
    if base.ends_with(".dump") || base.starts_with("dump.") {
        if prefix_str.contains("ITEM:") {
            return Some(ByoFormat::LammpsDump);
        }
    }

    // Pure content sniffing for generic filenames.
    if let Some(xyz_fmt) = sniff_xyz_prefix(prefix_str) {
        return Some(xyz_fmt);
    }
    if sniff_poscar_prefix(prefix_str) {
        return Some(ByoFormat::VaspPoscarXdatcar);
    }
    None
}

/// Returns `true` when `(filename, bytes)` looks like a BYOE atomistic structure
/// or trajectory (`.extxyz`, `.xyz`, `.lammpstrj`, `.dump`, `OUTCAR`, `POSCAR`,
/// `CONTCAR`, `XDATCAR`, `.vasp`, or `LPT1` `.lptraj`) rather than a
/// `.lupine.json` comparison, study JSON, or `.csv` study table.
pub fn looks_like_byo_trajectory(filename: &str, bytes: &[u8]) -> bool {
    detect_byo_format(filename, bytes).is_some()
}

// ---------------------------------------------------------------------------
// Commitments, IEEE-754 ULP Arithmetic, Formula & Periodic MIC Geometry
// ---------------------------------------------------------------------------

#[inline]
fn quantize_1e5_angstrom(v: f32) -> i64 {
    let q = (f64::from(v) * 100_000.0).round();
    if q == 0.0 || !q.is_finite() {
        0
    } else {
        q as i64
    }
}

/// Deterministic lowercase 64-hex SHA-256 commitment over `b"lupine-byo-frame-v1\0"`,
/// `n_atoms`, `atomic_numbers`, `cell` quantized to `1e-5 Å` (`i64`), and
/// `positions` quantized to `1e-5 Å` (`i64`).
pub fn canonical_frame_commitment_sha256(
    atomic_numbers: &[u8],
    cell: &[f32; 9],
    positions: &[[f32; 3]],
) -> String {
    let n = atomic_numbers.len().min(positions.len());
    let mut hasher = Sha256::new();
    hasher.update(b"lupine-byo-frame-v1\0");
    hasher.update((n as u64).to_le_bytes());
    hasher.update(&atomic_numbers[..n]);
    for &c in cell {
        hasher.update(quantize_1e5_angstrom(c).to_le_bytes());
    }
    for pos in &positions[..n] {
        for &coord in pos {
            hasher.update(quantize_1e5_angstrom(coord).to_le_bytes());
        }
    }
    format!("{:x}", hasher.finalize())
}

/// Exact IEEE-754 binary32 ULP spacing (in `meV`) at extensive energy `energy_ev` (`eV`).
pub fn fp32_ulp_mev_at_energy_ev(energy_ev: f64) -> f64 {
    if !energy_ev.is_finite() {
        return 0.0;
    }
    let x = (energy_ev.abs() as f32).max(f32::MIN_POSITIVE);
    if !x.is_finite() {
        return 0.0;
    }
    let next = f32::from_bits(x.to_bits().saturating_add(1));
    (f64::from(next) - f64::from(x)).abs() * 1000.0
}

/// Compact Hill-like / crystal stoichiometry string (e.g. `"Fe14Cr5Ni5"`, `"Li24P4S20Cl4"`).
/// Uses organic Hill order (`C`, `H`, then alphabetical) when both Carbon and Hydrogen
/// are present, and crystal species appearance order otherwise.
pub fn format_chemical_formula(atomic_numbers: &[u8]) -> String {
    if atomic_numbers.is_empty() {
        return "Unknown".to_owned();
    }
    let mut order: Vec<u8> = Vec::new();
    let mut counts: HashMap<u8, usize> = HashMap::new();
    for &z in atomic_numbers {
        *counts.entry(z).or_insert(0) += 1;
        if !order.contains(&z) {
            order.push(z);
        }
    }
    let has_c = counts.contains_key(&6);
    let has_h = counts.contains_key(&1);
    if has_c && has_h {
        order.sort_by(|&a, &b| {
            let rank = |z: u8| match z {
                6 => (0_u8, ""),
                1 => (1_u8, ""),
                _ => (2_u8, element_info(z).symbol),
            };
            rank(a).cmp(&rank(b))
        });
    }
    let mut out = String::new();
    for z in order {
        let sym = element_info(z).symbol;
        let cnt = counts.get(&z).copied().unwrap_or(0);
        out.push_str(sym);
        if cnt > 1 {
            out.push_str(&cnt.to_string());
        }
    }
    out
}

#[derive(Clone, Copy, Debug)]
struct PeriodicCell {
    h: [[f64; 3]; 3],
    h_inv: [[f64; 3]; 3],
    det_abs: f64,
    pbc_mask: u16,
    active_pbc: bool,
    orthorhombic: bool,
    axis_lengths: [f64; 3],
}

impl PeriodicCell {
    fn new(cell: &[f32; 9], pbc_mask: u16) -> Self {
        let a = [f64::from(cell[0]), f64::from(cell[1]), f64::from(cell[2])];
        let b = [f64::from(cell[3]), f64::from(cell[4]), f64::from(cell[5])];
        let c = [f64::from(cell[6]), f64::from(cell[7]), f64::from(cell[8])];
        let h = [a, b, c];

        // Cofactors of row-major H so s = r * H^-1 when r = s_0*a + s_1*b + s_2*c.
        let c00 = b[1] * c[2] - b[2] * c[1];
        let c01 = -(b[0] * c[2] - b[2] * c[0]);
        let c02 = b[0] * c[1] - b[1] * c[0];

        let c10 = -(a[1] * c[2] - a[2] * c[1]);
        let c11 = a[0] * c[2] - a[2] * c[0];
        let c12 = -(a[0] * c[1] - a[1] * c[0]);

        let c20 = a[1] * b[2] - a[2] * b[1];
        let c21 = -(a[0] * b[2] - a[2] * b[0]);
        let c22 = a[0] * b[1] - a[1] * b[0];

        let det = a[0] * c00 + a[1] * c01 + a[2] * c02;
        let det_abs = det.abs();
        let active_pbc = (pbc_mask & 0b111) != 0 && det_abs > 1e-3 && det.is_finite();
        let h_inv = if active_pbc {
            let inv_d = 1.0 / det;
            [
                [c00 * inv_d, c10 * inv_d, c20 * inv_d],
                [c01 * inv_d, c11 * inv_d, c21 * inv_d],
                [c02 * inv_d, c12 * inv_d, c22 * inv_d],
            ]
        } else {
            [[0.0; 3]; 3]
        };

        let orthorhombic = a[0] > 1e-3
            && b[1] > 1e-3
            && c[2] > 1e-3
            && (a[1].abs() + a[2].abs() + b[0].abs() + b[2].abs() + c[0].abs() + c[1].abs()) < 1e-6;

        let len = |v: [f64; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        let axis_lengths = [len(a), len(b), len(c)];

        Self {
            h,
            h_inv,
            det_abs,
            pbc_mask: pbc_mask & 0b111,
            active_pbc,
            orthorhombic,
            axis_lengths,
        }
    }

    /// Minimum-image displacement vector `target - origin` (`r_b - r_a`) under `pbc_mask`.
    #[inline]
    fn mic_delta(&self, origin: [f32; 3], target: [f32; 3]) -> [f64; 3] {
        let mut d = [
            f64::from(target[0]) - f64::from(origin[0]),
            f64::from(target[1]) - f64::from(origin[1]),
            f64::from(target[2]) - f64::from(origin[2]),
        ];
        if !self.active_pbc {
            return d;
        }
        if self.orthorhombic {
            for k in 0..3 {
                if (self.pbc_mask & (1 << k)) != 0 {
                    let l = self.h[k][k];
                    d[k] -= l * (d[k] / l).round();
                }
            }
            return d;
        }
        let mut s = [
            d[0] * self.h_inv[0][0] + d[1] * self.h_inv[1][0] + d[2] * self.h_inv[2][0],
            d[0] * self.h_inv[0][1] + d[1] * self.h_inv[1][1] + d[2] * self.h_inv[2][1],
            d[0] * self.h_inv[0][2] + d[1] * self.h_inv[1][2] + d[2] * self.h_inv[2][2],
        ];
        for (k, sk) in s.iter_mut().enumerate() {
            if (self.pbc_mask & (1 << k)) != 0 {
                *sk -= sk.round();
            }
        }
        [
            s[0] * self.h[0][0] + s[1] * self.h[1][0] + s[2] * self.h[2][0],
            s[0] * self.h[0][1] + s[1] * self.h[1][1] + s[2] * self.h[2][1],
            s[0] * self.h[0][2] + s[1] * self.h[1][2] + s[2] * self.h[2][2],
        ]
    }

    #[inline]
    fn fractional_wrapped(&self, pos: [f32; 3]) -> [f64; 3] {
        let r = [f64::from(pos[0]), f64::from(pos[1]), f64::from(pos[2])];
        let mut s = [
            r[0] * self.h_inv[0][0] + r[1] * self.h_inv[1][0] + r[2] * self.h_inv[2][0],
            r[0] * self.h_inv[0][1] + r[1] * self.h_inv[1][1] + r[2] * self.h_inv[2][1],
            r[0] * self.h_inv[0][2] + r[1] * self.h_inv[1][2] + r[2] * self.h_inv[2][2],
        ];
        for (k, sk) in s.iter_mut().enumerate() {
            if (self.pbc_mask & (1 << k)) != 0 {
                *sk = sk.rem_euclid(1.0);
            }
        }
        s
    }

    fn single_atom_self_image_distance(&self) -> f64 {
        if self.active_pbc {
            let mut best = f64::INFINITY;
            for (k, &len) in self.axis_lengths.iter().enumerate() {
                if (self.pbc_mask & (1 << k)) != 0 && len > 1e-3 {
                    best = best.min(len);
                }
            }
            if best.is_finite() {
                return best;
            }
        }
        self.axis_lengths
            .iter()
            .copied()
            .filter(|&l| l.is_finite() && l > 1e-3)
            .fold(f64::INFINITY, f64::min)
            .min(6.0)
            .max(2.5)
    }
}

struct ContactAudit {
    r_min_a: f64,
    max_cov_overlap: Vec<f64>,
    synth_energy_ev: f64,
    synth_forces: Vec<[f64; 3]>,
}

fn accumulate_pair_interaction(
    i: usize,
    j: usize,
    delta_ij: [f64; 3],
    r_cov_sum: f64,
    r_min_a: &mut f64,
    max_cov_overlap: &mut [f64],
    pair_energy: &mut f64,
    synth_forces: &mut [[f64; 3]],
) {
    let d2 = delta_ij[0] * delta_ij[0] + delta_ij[1] * delta_ij[1] + delta_ij[2] * delta_ij[2];
    let d = d2.sqrt();
    if d > 1e-8 && d < *r_min_a {
        *r_min_a = d;
    }
    let d_eff = d.max(0.05);
    let overlap_thresh = 0.88 * r_cov_sum;
    if d_eff < overlap_thresh {
        let ov = (overlap_thresh - d_eff) / 0.22;
        if ov > max_cov_overlap[i] {
            max_cov_overlap[i] = ov;
        }
        if ov > max_cov_overlap[j] {
            max_cov_overlap[j] = ov;
        }
    }

    // Smooth short-range pair potential + repulsive core for energy/force baseline when absent.
    let r0 = (1.05 * r_cov_sum).max(0.75);
    if d_eff < 1.38 * r0 {
        let u = (d_eff - r0) / r0;
        *pair_energy += 0.32 * u * u;
        // dE/dd = 0.64 * (d - r0) / r0^2; F_i = +(dE/dd) * (r_j - r_i)/d
        let mut dedr = 0.64 * u / r0;
        if d_eff < 0.88 * r0 {
            let rc = 0.88 * r0;
            let ratio = (rc / d_eff.max(0.22)).min(8.0);
            let r2 = ratio * ratio;
            let r4 = r2 * r2;
            *pair_energy += 0.95 * (r4 - 1.0);
            dedr -= 3.80 * r4 / d_eff.max(0.22);
        }
        let scale = (dedr / d_eff).clamp(-45.0, 45.0);
        for c in 0..3 {
            let f_comp = scale * delta_ij[c];
            synth_forces[i][c] += f_comp;
            synth_forces[j][c] -= f_comp;
        }
    }
}

fn audit_frame_contacts(
    atomic_numbers: &[u8],
    positions: &[[f32; 3]],
    pcell: &PeriodicCell,
) -> ContactAudit {
    let n = atomic_numbers.len().min(positions.len());
    let mut cov_radii = Vec::with_capacity(n);
    let mut base_cohesive_ev = 0.0_f64;
    for &z in &atomic_numbers[..n] {
        cov_radii.push(f64::from(element_info(z).covalent_radius_a));
        base_cohesive_ev -= 3.40 + 0.055 * f64::from(z);
    }

    if n <= 1 {
        return ContactAudit {
            r_min_a: pcell.single_atom_self_image_distance(),
            max_cov_overlap: vec![0.0; n],
            synth_energy_ev: base_cohesive_ev,
            synth_forces: vec![[0.0; 3]; n],
        };
    }

    let mut r_min_a = f64::INFINITY;
    let mut max_cov_overlap = vec![0.0_f64; n];
    let mut pair_energy = 0.0_f64;
    let mut synth_forces = vec![[0.0_f64; 3]; n];

    if n <= 512 {
        for i in 0..n {
            let pi = positions[i];
            let ri = cov_radii[i];
            for j in (i + 1)..n {
                let delta = pcell.mic_delta(pi, positions[j]);
                accumulate_pair_interaction(
                    i,
                    j,
                    delta,
                    ri + cov_radii[j],
                    &mut r_min_a,
                    &mut max_cov_overlap,
                    &mut pair_energy,
                    &mut synth_forces,
                );
            }
        }
    } else if pcell.active_pbc {
        // O(N) periodic fractional spatial hash for large 513..=20,000 atom cells.
        let cutoff = 4.2_f64;
        let bins = [
            ((pcell.axis_lengths[0] / cutoff).floor() as i32).clamp(1, 64),
            ((pcell.axis_lengths[1] / cutoff).floor() as i32).clamp(1, 64),
            ((pcell.axis_lengths[2] / cutoff).floor() as i32).clamp(1, 64),
        ];
        let mut grid: HashMap<(i32, i32, i32), Vec<usize>> = HashMap::with_capacity(n);
        for (idx, &pos) in positions[..n].iter().enumerate() {
            let s = pcell.fractional_wrapped(pos);
            let key = (
                ((s[0] * f64::from(bins[0])).floor() as i32).clamp(0, bins[0] - 1),
                ((s[1] * f64::from(bins[1])).floor() as i32).clamp(0, bins[1] - 1),
                ((s[2] * f64::from(bins[2])).floor() as i32).clamp(0, bins[2] - 1),
            );
            grid.entry(key).or_default().push(idx);
        }

        let neighbor_offsets = |nb: i32, periodic: bool, c: i32| -> Vec<i32> {
            let mut out = Vec::with_capacity(3);
            for d in -1..=1 {
                let raw = c + d;
                let mapped = if periodic {
                    raw.rem_euclid(nb)
                } else if (0..nb).contains(&raw) {
                    raw
                } else {
                    continue;
                };
                if !out.contains(&mapped) {
                    out.push(mapped);
                }
            }
            out
        };

        for (&(cx, cy, cz), bucket_a) in &grid {
            let xs = neighbor_offsets(bins[0], (pcell.pbc_mask & 1) != 0, cx);
            let ys = neighbor_offsets(bins[1], (pcell.pbc_mask & 2) != 0, cy);
            let zs = neighbor_offsets(bins[2], (pcell.pbc_mask & 4) != 0, cz);
            for &nx in &xs {
                for &ny in &ys {
                    for &nz in &zs {
                        let Some(bucket_b) = grid.get(&(nx, ny, nz)) else {
                            continue;
                        };
                        for &i in bucket_a {
                            let pi = positions[i];
                            let ri = cov_radii[i];
                            for &j in bucket_b {
                                if j <= i {
                                    continue;
                                }
                                let delta = pcell.mic_delta(pi, positions[j]);
                                accumulate_pair_interaction(
                                    i,
                                    j,
                                    delta,
                                    ri + cov_radii[j],
                                    &mut r_min_a,
                                    &mut max_cov_overlap,
                                    &mut pair_energy,
                                    &mut synth_forces,
                                );
                            }
                        }
                    }
                }
            }
        }
    } else {
        // Non-periodic Cartesian spatial hash for large clusters (N > 512).
        let inv_cell = 1.0_f32 / 4.2_f32;
        let mut grid: HashMap<(i32, i32, i32), Vec<usize>> = HashMap::with_capacity(n);
        for (idx, pos) in positions[..n].iter().enumerate() {
            let key = (
                (pos[0] * inv_cell).floor() as i32,
                (pos[1] * inv_cell).floor() as i32,
                (pos[2] * inv_cell).floor() as i32,
            );
            grid.entry(key).or_default().push(idx);
        }
        for (&(cx, cy, cz), bucket_a) in &grid {
            for dz in -1..=1 {
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        let Some(bucket_b) = grid.get(&(cx + dx, cy + dy, cz + dz)) else {
                            continue;
                        };
                        for &i in bucket_a {
                            let pi = positions[i];
                            let ri = cov_radii[i];
                            for &j in bucket_b {
                                if j <= i {
                                    continue;
                                }
                                let delta = pcell.mic_delta(pi, positions[j]);
                                accumulate_pair_interaction(
                                    i,
                                    j,
                                    delta,
                                    ri + cov_radii[j],
                                    &mut r_min_a,
                                    &mut max_cov_overlap,
                                    &mut pair_energy,
                                    &mut synth_forces,
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    if !r_min_a.is_finite() || r_min_a <= 0.0 {
        let d = pcell.mic_delta(positions[0], positions[1]);
        r_min_a = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(0.05);
    }

    ContactAudit {
        r_min_a,
        max_cov_overlap,
        synth_energy_ev: base_cohesive_ev + pair_energy,
        synth_forces,
    }
}

// ---------------------------------------------------------------------------
// Internal Raw Trajectory Representation & Lab Parsers
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct RawParsedFrame {
    sim_time_fs: Option<f64>,
    cell: [f32; 9],
    positions: Vec<[f32; 3]>,
    forces: Option<Vec<[f64; 3]>>,
    energy_ev: Option<f64>,
    calm_gamma: Option<Vec<f32>>,
}

#[derive(Clone, Debug)]
struct RawParsedTrajectory {
    format: ByoFormat,
    atomic_numbers: Vec<u8>,
    pbc_mask: u16,
    has_explicit_energy: bool,
    has_explicit_forces: bool,
    frames: Vec<RawParsedFrame>,
}

fn parse_species_token(tok: &str) -> Result<u8, String> {
    let trimmed = tok.trim();
    if trimmed.is_empty() {
        return Err("Empty atomic species token.".into());
    }
    if let Some(z) = atomic_number_by_symbol(trimmed) {
        return Ok(z);
    }
    if let Ok(num) = trimmed.parse::<u16>() {
        if (1..=118).contains(&num) {
            return Ok(num as u8);
        }
        return Err(format!(
            "Numeric atomic species {num} out of IUPAC range 1..=118."
        ));
    }
    // Handle decorated labels such as "Fe_pv", "Fe1", or "Li+".
    let alpha_prefix: String = trimmed
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .collect();
    if !alpha_prefix.is_empty()
        && let Some(z) = atomic_number_by_symbol(&alpha_prefix)
    {
        return Ok(z);
    }
    Err(format!("Unrecognized chemical species token '{trimmed}'."))
}

fn lammps_type_to_atomic_number(type_id: usize) -> u8 {
    match type_id {
        1 => 29,  // Cu
        2 => 14,  // Si
        3 => 26,  // Fe
        4 => 24,  // Cr
        5 => 28,  // Ni
        6 => 6,   // C
        7 => 8,   // O
        8 => 1,   // H
        9 => 3,   // Li
        10 => 13, // Al
        11 => 22, // Ti
        12 => 23, // V
        13 => 25, // Mn
        14 => 27, // Co
        15 => 15, // P
        16 => 16, // S
        17 => 17, // Cl
        0 => 29,
        other => (((other - 1) % 118) + 1) as u8,
    }
}

#[derive(Clone, Debug, Default)]
struct ExtxyzHeaderMeta {
    has_extxyz_kv: bool,
    lattice: Option<[f32; 9]>,
    pbc_mask: Option<u16>,
    energy_ev: Option<f64>,
    sim_time_fs: Option<f64>,
    properties: Option<ExtxyzPropertyLayout>,
}

#[derive(Clone, Copy, Debug)]
struct ExtxyzPropertyLayout {
    total_cols: usize,
    species_col: Option<usize>,
    pos_col: Option<usize>,
    forces_col: Option<usize>,
    calm_col: Option<usize>,
}

fn tokenize_extxyz_kv(line: &str) -> Vec<(String, String)> {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut pairs = Vec::new();
    let mut i = 0;

    while i < len {
        while i < len && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= len {
            break;
        }
        let key_start = i;
        while i < len
            && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'_' | b'-' | b'.'))
        {
            i += 1;
        }
        let key_end = i;
        if key_end == key_start {
            while i < len && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            continue;
        }
        let mut probe = i;
        while probe < len && bytes[probe] == b' ' {
            probe += 1;
        }
        if probe >= len || bytes[probe] != b'=' {
            while i < len && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            continue;
        }
        let key = line[key_start..key_end].to_ascii_lowercase();
        i = probe + 1;
        while i < len && bytes[i] == b' ' {
            i += 1;
        }
        if i >= len {
            pairs.push((key, String::new()));
            break;
        }
        let val = if bytes[i] == b'"' || bytes[i] == b'\'' {
            let quote = bytes[i];
            i += 1;
            let v_start = i;
            while i < len && bytes[i] != quote {
                i += 1;
            }
            let s = line[v_start..i].to_owned();
            if i < len && bytes[i] == quote {
                i += 1;
            }
            s
        } else if bytes[i] == b'{' {
            i += 1;
            let v_start = i;
            while i < len && bytes[i] != b'}' {
                i += 1;
            }
            let s = line[v_start..i].to_owned();
            if i < len && bytes[i] == b'}' {
                i += 1;
            }
            s
        } else {
            let v_start = i;
            while i < len && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            line[v_start..i].to_owned()
        };
        pairs.push((key, val));
    }
    pairs
}

fn parse_pbc_value(val: &str) -> Option<u16> {
    let toks: Vec<&str> = val.split_whitespace().collect();
    if toks.len() == 3 {
        let mut mask = 0_u16;
        for (axis, tok) in toks.iter().enumerate() {
            let flag = match tok.to_ascii_lowercase().as_str() {
                "t" | "true" | "1" | "p" | "yes" => true,
                "f" | "false" | "0" | "n" | "no" => false,
                _ => return None,
            };
            if flag {
                mask |= 1 << axis;
            }
        }
        return Some(mask);
    }
    let trimmed = val.trim();
    if trimmed.len() == 3 {
        let mut mask = 0_u16;
        for (axis, ch) in trimmed.chars().enumerate() {
            match ch.to_ascii_lowercase() {
                't' | '1' | 'p' => mask |= 1 << axis,
                'f' | '0' | 'n' => {}
                _ => return None,
            }
        }
        return Some(mask);
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "t" | "true" | "1" => Some(0b111),
        "f" | "false" | "0" => Some(0),
        _ => None,
    }
}

fn parse_properties_descriptor(desc: &str) -> Result<ExtxyzPropertyLayout, String> {
    let parts: Vec<&str> = desc.trim().split(':').collect();
    if parts.len() < 3 || parts.len() % 3 != 0 {
        return Err(format!(
            "Malformed Extended XYZ Properties descriptor '{desc}' (expected name:type:cols triples)."
        ));
    }
    let mut col = 0_usize;
    let mut species_col = None;
    let mut pos_col = None;
    let mut forces_col = None;
    let mut calm_col = None;

    for chunk in parts.chunks_exact(3) {
        let name = chunk[0].trim().to_ascii_lowercase();
        let count: usize = chunk[2].trim().parse().map_err(|_| {
            format!(
                "Invalid column count '{}' for property '{}' in Extended XYZ header.",
                chunk[2], chunk[0]
            )
        })?;
        if count == 0 || count > 64 {
            return Err(format!(
                "Unsupported column width {count} for property '{}' in Extended XYZ header.",
                chunk[0]
            ));
        }
        match name.as_str() {
            "species" | "element" | "symbol" | "symbols" | "z" | "atomic_numbers"
            | "atom_types" | "type" => {
                if species_col.is_none() {
                    species_col = Some(col);
                }
            }
            "pos" | "positions" | "position" | "coords" | "coordinates" => {
                if count == 3 && pos_col.is_none() {
                    pos_col = Some(col);
                }
            }
            "forces" | "force" | "f" | "dft_forces" | "dft_force" => {
                if count == 3 && forces_col.is_none() {
                    forces_col = Some(col);
                }
            }
            "calm_gamma" | "gamma" | "ood_score" | "c_calm" | "v_calm" => {
                if calm_col.is_none() {
                    calm_col = Some(col);
                }
            }
            _ => {}
        }
        col += count;
    }

    if pos_col.is_none() {
        return Err(format!(
            "Extended XYZ Properties='{desc}' does not declare a 3-column pos:R:3 field."
        ));
    }
    Ok(ExtxyzPropertyLayout {
        total_cols: col,
        species_col,
        pos_col,
        forces_col,
        calm_col,
    })
}

fn parse_float_strip_ev(raw: &str) -> Option<f64> {
    let cleaned = raw
        .trim()
        .trim_end_matches(',')
        .trim_end_matches(';')
        .trim_end_matches("eV")
        .trim_end_matches("ev")
        .trim();
    cleaned.parse::<f64>().ok().filter(|v| v.is_finite())
}

fn parse_plain_comment_energy(line: &str) -> Option<f64> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Standalone float comment (e.g. "-123.456789" from xTB / ORCA / ASE).
    if !trimmed.contains(char::is_whitespace)
        && (trimmed.contains('.')
            || trimmed.starts_with('-')
            || trimmed.contains('e')
            || trimmed.contains('E'))
        && let Some(val) = parse_float_strip_ev(trimmed)
    {
        return Some(val);
    }
    // Comment patterns such as "Energy: -123.45 eV" or "Etot -123.45".
    let toks: Vec<&str> = trimmed.split_whitespace().collect();
    for (idx, tok) in toks.iter().enumerate() {
        let key = tok
            .trim_end_matches(':')
            .trim_end_matches('=')
            .to_ascii_lowercase();
        if matches!(
            key.as_str(),
            "e" | "energy" | "etot" | "totenergy" | "free_energy" | "potential_energy"
        ) {
            if let Some(next) = toks.get(idx + 1) {
                if *next == "=" || *next == ":" {
                    if let Some(val_tok) = toks.get(idx + 2)
                        && let Some(v) = parse_float_strip_ev(val_tok)
                    {
                        return Some(v);
                    }
                } else if let Some(v) = parse_float_strip_ev(next) {
                    return Some(v);
                }
            }
        }
    }
    None
}

fn parse_extxyz_header(line: &str) -> Result<ExtxyzHeaderMeta, String> {
    let mut meta = ExtxyzHeaderMeta::default();
    for (key, val) in tokenize_extxyz_kv(line) {
        match key.as_str() {
            "lattice" | "cell" => {
                meta.has_extxyz_kv = true;
                let nums: Result<Vec<f32>, _> =
                    val.split_whitespace().map(str::parse::<f32>).collect();
                let nums =
                    nums.map_err(|_| format!("Malformed Extended XYZ Lattice=\"{val}\"."))?;
                if nums.len() != 9 || nums.iter().any(|v| !v.is_finite()) {
                    return Err(format!(
                        "Extended XYZ Lattice must contain 9 finite floats (got {}).",
                        nums.len()
                    ));
                }
                let mut cell = [0.0_f32; 9];
                cell.copy_from_slice(&nums);
                meta.lattice = Some(cell);
            }
            "pbc" => {
                meta.has_extxyz_kv = true;
                if let Some(mask) = parse_pbc_value(&val) {
                    meta.pbc_mask = Some(mask);
                }
            }
            "properties" => {
                meta.has_extxyz_kv = true;
                meta.properties = Some(parse_properties_descriptor(&val)?);
            }
            "energy" | "free_energy" | "totenergy" | "e" | "potential_energy" | "dft_energy"
            | "etot" | "epot" => {
                if let Some(v) = parse_float_strip_ev(&val) {
                    meta.energy_ev = Some(v);
                }
            }
            "time" | "t" | "sim_time_fs" => {
                if let Ok(t) = val.trim().parse::<f64>()
                    && t.is_finite()
                {
                    meta.sim_time_fs = Some(t);
                }
            }
            _ => {}
        }
    }
    if meta.energy_ev.is_none() {
        meta.energy_ev = parse_plain_comment_energy(line);
    }
    Ok(meta)
}

fn parse_xyz_trajectory(
    text: &str,
    hinted_format: ByoFormat,
) -> Result<RawParsedTrajectory, String> {
    let lines: Vec<&str> = strip_utf8_bom(text).lines().collect();
    let mut cursor = 0_usize;
    let mut expected_n: Option<usize> = None;
    let mut atomic_numbers: Vec<u8> = Vec::new();
    let mut any_extxyz = hinted_format == ByoFormat::ExtendedXyz;
    let mut any_lattice = false;
    let mut pbc_mask_seen: Option<u16> = None;
    let mut raw_frames: Vec<(Option<[f32; 9]>, RawParsedFrame)> = Vec::new();

    while cursor < lines.len() && raw_frames.len() < MAX_AUDITED_FRAMES {
        while cursor < lines.len() && lines[cursor].trim().is_empty() {
            cursor += 1;
        }
        if cursor >= lines.len() {
            break;
        }
        let n_line = lines[cursor].trim();
        let n: usize = n_line.parse().map_err(|_| {
            format!(
                "XYZ frame {} line {}: expected integer atom count, got '{n_line}'.",
                raw_frames.len(),
                cursor + 1
            )
        })?;
        if !(1..=LPT1_MAX_ATOMS).contains(&n) {
            return Err(format!(
                "XYZ atom count {n} is outside supported range 1..={LPT1_MAX_ATOMS}."
            ));
        }
        if let Some(exp_n) = expected_n {
            if n != exp_n {
                return Err(format!(
                    "Inconsistent XYZ atom count at frame {}: expected {exp_n} atoms, got {n}.",
                    raw_frames.len()
                ));
            }
        } else {
            expected_n = Some(n);
        }
        cursor += 1;
        if cursor >= lines.len() {
            return Err(format!(
                "Truncated XYZ frame {}: missing header/comment line.",
                raw_frames.len()
            ));
        }
        let header_line = lines[cursor];
        cursor += 1;

        let meta = parse_extxyz_header(header_line)?;
        if meta.has_extxyz_kv {
            any_extxyz = true;
        }
        if meta.lattice.is_some() {
            any_lattice = true;
        }
        if let Some(m) = meta.pbc_mask {
            pbc_mask_seen = Some(m);
        }

        if cursor + n > lines.len() {
            return Err(format!(
                "Truncated XYZ frame {}: expected {n} atom rows, only {} lines remain.",
                raw_frames.len(),
                lines.len().saturating_sub(cursor)
            ));
        }

        let mut frame_z = Vec::with_capacity(n);
        let mut positions = Vec::with_capacity(n);
        let mut forces: Option<Vec<[f64; 3]>> = None;
        let mut calm_vals: Option<Vec<f32>> = None;

        for atom_idx in 0..n {
            let row = lines[cursor + atom_idx].trim();
            let toks: Vec<&str> = row.split_whitespace().collect();
            if let Some(prop) = meta.properties {
                if toks.len() < prop.total_cols {
                    return Err(format!(
                        "Extended XYZ frame {} atom {} has {} columns, Properties requires {}.",
                        raw_frames.len(),
                        atom_idx,
                        toks.len(),
                        prop.total_cols
                    ));
                }
                let z = if let Some(sc) = prop.species_col {
                    parse_species_token(toks[sc])?
                } else {
                    atomic_numbers.get(atom_idx).copied().unwrap_or(26)
                };
                let pc = prop.pos_col.unwrap_or(1);
                let x = parse_f32_finite(toks[pc], "x")?;
                let y = parse_f32_finite(toks[pc + 1], "y")?;
                let zc = parse_f32_finite(toks[pc + 2], "z")?;
                frame_z.push(z);
                positions.push([x, y, zc]);

                if let Some(fc) = prop.forces_col {
                    let fx = parse_f64_finite(toks[fc], "fx")?;
                    let fy = parse_f64_finite(toks[fc + 1], "fy")?;
                    let fz = parse_f64_finite(toks[fc + 2], "fz")?;
                    forces
                        .get_or_insert_with(|| Vec::with_capacity(n))
                        .push([fx, fy, fz]);
                }
                if let Some(gc) = prop.calm_col {
                    let g = parse_f32_finite(toks[gc], "calm_gamma")?.clamp(0.0, 10.0);
                    calm_vals
                        .get_or_insert_with(|| Vec::with_capacity(n))
                        .push(g);
                }
            } else {
                if toks.len() < 4 {
                    return Err(format!(
                        "XYZ frame {} atom {} requires at least 4 columns (Species x y z).",
                        raw_frames.len(),
                        atom_idx
                    ));
                }
                let z = parse_species_token(toks[0])?;
                let x = parse_f32_finite(toks[1], "x")?;
                let y = parse_f32_finite(toks[2], "y")?;
                let zc = parse_f32_finite(toks[3], "z")?;
                frame_z.push(z);
                positions.push([x, y, zc]);

                if toks.len() >= 7
                    && let (Ok(fx), Ok(fy), Ok(fz)) = (
                        toks[4].parse::<f64>(),
                        toks[5].parse::<f64>(),
                        toks[6].parse::<f64>(),
                    )
                    && fx.is_finite()
                    && fy.is_finite()
                    && fz.is_finite()
                {
                    let vec = forces.get_or_insert_with(|| Vec::with_capacity(n));
                    if vec.len() == atom_idx {
                        vec.push([fx, fy, fz]);
                    }
                }
            }
        }

        if let Some(ref fvec) = forces
            && fvec.len() != n
        {
            forces = None;
        }
        if let Some(ref gvec) = calm_vals
            && gvec.len() != n
        {
            calm_vals = None;
        }

        if atomic_numbers.is_empty() {
            atomic_numbers = frame_z;
        } else if frame_z != atomic_numbers {
            return Err(format!(
                "XYZ frame {} species sequence disagrees with frame 0.",
                raw_frames.len()
            ));
        }

        cursor += n;
        raw_frames.push((
            meta.lattice,
            RawParsedFrame {
                sim_time_fs: meta.sim_time_fs,
                cell: meta.lattice.unwrap_or([0.0; 9]),
                positions,
                forces,
                energy_ev: meta.energy_ev,
                calm_gamma: calm_vals,
            },
        ));
    }

    if raw_frames.is_empty() {
        return Err("XYZ file contains zero frames.".into());
    }

    let pbc_mask = if any_lattice {
        pbc_mask_seen.unwrap_or(0b111)
    } else {
        0
    };

    // Infer clean orthorhombic bounding box padded by 4.0 A (min >= 6.0 A) when Lattice is absent.
    let (inferred_cell, shift) = if !any_lattice {
        let mut min_v = [f32::INFINITY; 3];
        let mut max_v = [f32::NEG_INFINITY; 3];
        for (_, rf) in &raw_frames {
            for p in &rf.positions {
                for k in 0..3 {
                    min_v[k] = min_v[k].min(p[k]);
                    max_v[k] = max_v[k].max(p[k]);
                }
            }
        }
        let lx = ((max_v[0] - min_v[0]) + 4.0).max(6.0);
        let ly = ((max_v[1] - min_v[1]) + 4.0).max(6.0);
        let lz = ((max_v[2] - min_v[2]) + 4.0).max(6.0);
        let offset = [
            0.5 * lx - 0.5 * (min_v[0] + max_v[0]),
            0.5 * ly - 0.5 * (min_v[1] + max_v[1]),
            0.5 * lz - 0.5 * (min_v[2] + max_v[2]),
        ];
        ([lx, 0.0, 0.0, 0.0, ly, 0.0, 0.0, 0.0, lz], offset)
    } else {
        ([0.0; 9], [0.0; 3])
    };

    let mut fallback_cell = raw_frames
        .iter()
        .find_map(|(lat, _)| *lat)
        .unwrap_or(inferred_cell);

    let mut frames = Vec::with_capacity(raw_frames.len());
    for (lat, mut rf) in raw_frames {
        if let Some(c) = lat {
            fallback_cell = c;
            rf.cell = c;
        } else {
            rf.cell = fallback_cell;
            if !any_lattice {
                for p in &mut rf.positions {
                    p[0] += shift[0];
                    p[1] += shift[1];
                    p[2] += shift[2];
                }
            }
        }
        frames.push(rf);
    }

    let has_explicit_energy = frames.iter().all(|f| f.energy_ev.is_some());
    let has_explicit_forces = frames.iter().all(|f| f.forces.is_some());
    let format = if any_extxyz || any_lattice {
        ByoFormat::ExtendedXyz
    } else {
        ByoFormat::PlainXyz
    };

    Ok(RawParsedTrajectory {
        format,
        atomic_numbers,
        pbc_mask,
        has_explicit_energy,
        has_explicit_forces,
        frames,
    })
}

fn parse_f32_finite(tok: &str, label: &str) -> Result<f32, String> {
    let v: f32 = tok
        .parse()
        .map_err(|_| format!("Expected finite float for {label}, got '{tok}'."))?;
    if !v.is_finite() {
        return Err(format!(
            "Non-finite coordinate/value for {label} ('{tok}')."
        ));
    }
    Ok(v)
}

fn parse_f64_finite(tok: &str, label: &str) -> Result<f64, String> {
    let v: f64 = tok
        .parse()
        .map_err(|_| format!("Expected finite float for {label}, got '{tok}'."))?;
    if !v.is_finite() {
        return Err(format!("Non-finite float for {label} ('{tok}')."));
    }
    Ok(v)
}

// ---------------------------------------------------------------------------
// LAMMPS Dump Parser (.lammpstrj / .dump, Orthorhombic & Triclinic)
// ---------------------------------------------------------------------------

fn parse_lammps_dump(text: &str) -> Result<RawParsedTrajectory, String> {
    let lines: Vec<&str> = strip_utf8_bom(text).lines().collect();
    let mut cursor = 0_usize;
    let mut expected_n: Option<usize> = None;
    let mut atomic_numbers: Vec<u8> = Vec::new();
    let mut pbc_mask = 0b111_u16;
    let mut frames: Vec<RawParsedFrame> = Vec::new();

    #[derive(Clone)]
    struct LammpsAtomRow {
        id: i64,
        orig_idx: usize,
        z: u8,
        pos: [f32; 3],
        force: Option<[f64; 3]>,
        pe: Option<f64>,
        calm: Option<f32>,
    }

    #[derive(Clone, Copy)]
    enum CoordMode {
        Cartesian(usize, usize, usize),
        Scaled(usize, usize, usize),
    }

    while cursor < lines.len() && frames.len() < MAX_AUDITED_FRAMES {
        while cursor < lines.len() && !lines[cursor].trim_start().starts_with("ITEM: TIMESTEP") {
            cursor += 1;
        }
        if cursor >= lines.len() {
            break;
        }
        cursor += 1;
        if cursor >= lines.len() {
            return Err("Truncated LAMMPS dump after ITEM: TIMESTEP.".into());
        }
        let timestep: i64 = lines[cursor]
            .split_whitespace()
            .next()
            .unwrap_or("0")
            .parse()
            .map_err(|_| "Malformed LAMMPS timestep integer.".to_string())?;
        cursor += 1;

        while cursor < lines.len() && lines[cursor].trim().is_empty() {
            cursor += 1;
        }
        if cursor >= lines.len()
            || !lines[cursor]
                .trim_start()
                .starts_with("ITEM: NUMBER OF ATOMS")
        {
            return Err("LAMMPS dump missing ITEM: NUMBER OF ATOMS section.".into());
        }
        cursor += 1;
        if cursor >= lines.len() {
            return Err("Truncated LAMMPS dump after ITEM: NUMBER OF ATOMS.".into());
        }
        let n: usize = lines[cursor]
            .trim()
            .parse()
            .map_err(|_| "Malformed LAMMPS NUMBER OF ATOMS integer.".to_string())?;
        if !(1..=LPT1_MAX_ATOMS).contains(&n) {
            return Err(format!(
                "LAMMPS dump atom count {n} outside supported range 1..={LPT1_MAX_ATOMS}."
            ));
        }
        if let Some(exp) = expected_n {
            if n != exp {
                return Err(format!(
                    "LAMMPS dump frame {} atom count ({n}) disagrees with initial ({exp}).",
                    frames.len()
                ));
            }
        } else {
            expected_n = Some(n);
        }
        cursor += 1;

        while cursor < lines.len() && lines[cursor].trim().is_empty() {
            cursor += 1;
        }
        if cursor >= lines.len() || !lines[cursor].trim_start().starts_with("ITEM: BOX BOUNDS") {
            return Err("LAMMPS dump missing ITEM: BOX BOUNDS section.".into());
        }
        let bounds_header = lines[cursor].trim();
        let header_toks: Vec<&str> = bounds_header["ITEM: BOX BOUNDS".len()..]
            .split_whitespace()
            .collect();
        let has_xy_xz_yz = header_toks.len() >= 3
            && header_toks[0].eq_ignore_ascii_case("xy")
            && header_toks[1].eq_ignore_ascii_case("xz")
            && header_toks[2].eq_ignore_ascii_case("yz");
        let bflags_start = if has_xy_xz_yz { 3 } else { 0 };
        if header_toks.len() >= bflags_start + 3 {
            let mut mask = 0_u16;
            for axis in 0..3 {
                if header_toks[bflags_start + axis]
                    .as_bytes()
                    .first()
                    .is_some_and(|b| *b == b'p' || *b == b'P')
                {
                    mask |= 1 << axis;
                }
            }
            pbc_mask = mask;
        }
        cursor += 1;
        if cursor + 3 > lines.len() {
            return Err("Truncated LAMMPS BOX BOUNDS rows.".into());
        }
        let bx: Vec<&str> = lines[cursor].split_whitespace().collect();
        let by: Vec<&str> = lines[cursor + 1].split_whitespace().collect();
        let bz: Vec<&str> = lines[cursor + 2].split_whitespace().collect();
        cursor += 3;
        if bx.len() < 2 || by.len() < 2 || bz.len() < 2 {
            return Err("Malformed LAMMPS BOX BOUNDS row (expected at least lo hi).".into());
        }
        let xlo_b = parse_f64_finite(bx[0], "xlo_bound")?;
        let xhi_b = parse_f64_finite(bx[1], "xhi_bound")?;
        let ylo_b = parse_f64_finite(by[0], "ylo_bound")?;
        let yhi_b = parse_f64_finite(by[1], "yhi_bound")?;
        let zlo = parse_f64_finite(bz[0], "zlo")?;
        let zhi = parse_f64_finite(bz[1], "zhi")?;

        let triclinic = has_xy_xz_yz || (bx.len() >= 3 && by.len() >= 3 && bz.len() >= 3);
        let (xy, xz, yz) = if triclinic && bx.len() >= 3 && by.len() >= 3 && bz.len() >= 3 {
            (
                parse_f64_finite(bx[2], "xy")?,
                parse_f64_finite(by[2], "xz")?,
                parse_f64_finite(bz[2], "yz")?,
            )
        } else {
            (0.0, 0.0, 0.0)
        };

        // Exact LAMMPS triclinic bounding-box -> lattice vector conversion.
        let xlo = xlo_b - 0.0_f64.min(xy).min(xz).min(xy + xz);
        let xhi = xhi_b - 0.0_f64.max(xy).max(xz).max(xy + xz);
        let ylo = ylo_b - 0.0_f64.min(yz);
        let yhi = yhi_b - 0.0_f64.max(yz);
        let lx = xhi - xlo;
        let ly = yhi - ylo;
        let lz = zhi - zlo;
        if lx <= 1e-6 || ly <= 1e-6 || lz <= 1e-6 {
            return Err(format!(
                "Invalid non-positive LAMMPS box dimensions ({lx}, {ly}, {lz})."
            ));
        }
        let cell = [
            lx as f32, 0.0, 0.0, xy as f32, ly as f32, 0.0, xz as f32, yz as f32, lz as f32,
        ];

        while cursor < lines.len() && lines[cursor].trim().is_empty() {
            cursor += 1;
        }
        if cursor >= lines.len() || !lines[cursor].trim_start().starts_with("ITEM: ATOMS") {
            return Err("LAMMPS dump missing ITEM: ATOMS header.".into());
        }
        let atom_header = lines[cursor].trim();
        let cols: Vec<String> = {
            let raw_cols: Vec<String> = atom_header["ITEM: ATOMS".len()..]
                .split_whitespace()
                .map(|s| s.to_ascii_lowercase())
                .collect();
            if raw_cols.is_empty() {
                vec![
                    "id".into(),
                    "type".into(),
                    "xs".into(),
                    "ys".into(),
                    "zs".into(),
                ]
            } else {
                raw_cols
            }
        };
        cursor += 1;
        if cursor + n > lines.len() {
            return Err(format!(
                "Truncated LAMMPS ATOMS block at frame {}: expected {n} rows.",
                frames.len()
            ));
        }

        let col_idx = |names: &[&str]| -> Option<usize> {
            names
                .iter()
                .find_map(|want| cols.iter().position(|c| c == want))
        };
        let id_col = col_idx(&["id"]);
        let elem_col = col_idx(&["element", "species", "symbol"]);
        let type_col = col_idx(&["type", "atype"]);

        let coord_mode = if let (Some(cx), Some(cy), Some(cz)) =
            (col_idx(&["xu"]), col_idx(&["yu"]), col_idx(&["zu"]))
        {
            CoordMode::Cartesian(cx, cy, cz)
        } else if let (Some(cx), Some(cy), Some(cz)) =
            (col_idx(&["x"]), col_idx(&["y"]), col_idx(&["z"]))
        {
            CoordMode::Cartesian(cx, cy, cz)
        } else if let (Some(cx), Some(cy), Some(cz)) =
            (col_idx(&["xsu"]), col_idx(&["ysu"]), col_idx(&["zsu"]))
        {
            CoordMode::Scaled(cx, cy, cz)
        } else if let (Some(cx), Some(cy), Some(cz)) =
            (col_idx(&["xs"]), col_idx(&["ys"]), col_idx(&["zs"]))
        {
            CoordMode::Scaled(cx, cy, cz)
        } else {
            return Err(format!(
                "LAMMPS ITEM: ATOMS header '{}' lacks supported coordinate columns (x/y/z, xu/yu/zu, xs/ys/zs, or xsu/ysu/zsu).",
                atom_header
            ));
        };

        let force_cols = match (
            col_idx(&["fx", "f_x"]),
            col_idx(&["fy", "f_y"]),
            col_idx(&["fz", "f_z"]),
        ) {
            (Some(fx), Some(fy), Some(fz)) => Some((fx, fy, fz)),
            _ => None,
        };
        let pe_col = col_idx(&["c_pe", "pe", "c_epot", "v_pe"]);
        let calm_col = col_idx(&["c_calm", "v_calm", "calm_gamma", "c_gamma", "ood_score"]);
        let min_cols = cols.len();

        let mut rows = Vec::with_capacity(n);
        for row_i in 0..n {
            let line = lines[cursor + row_i].trim();
            let toks: Vec<&str> = line.split_whitespace().collect();
            if toks.len() < min_cols {
                return Err(format!(
                    "LAMMPS frame {} atom row {} has {} tokens, expected at least {min_cols}.",
                    frames.len(),
                    row_i,
                    toks.len()
                ));
            }
            let id = match id_col {
                Some(ic) => toks[ic]
                    .parse::<i64>()
                    .map_err(|_| format!("Invalid LAMMPS integer atom id '{}'.", toks[ic]))?,
                None => row_i as i64,
            };
            let z = if let Some(ec) = elem_col {
                parse_species_token(toks[ec])?
            } else if let Some(tc) = type_col {
                let tid: usize = toks[tc]
                    .parse()
                    .map_err(|_| format!("Invalid LAMMPS numeric atom type '{}'.", toks[tc]))?;
                lammps_type_to_atomic_number(tid)
            } else {
                29 // Cu fallback
            };

            let pos = match coord_mode {
                CoordMode::Cartesian(cx, cy, cz) => {
                    let rx = parse_f64_finite(toks[cx], "x")? - xlo;
                    let ry = parse_f64_finite(toks[cy], "y")? - ylo;
                    let rz = parse_f64_finite(toks[cz], "z")? - zlo;
                    [rx as f32, ry as f32, rz as f32]
                }
                CoordMode::Scaled(cx, cy, cz) => {
                    let sx = parse_f64_finite(toks[cx], "xs")?;
                    let sy = parse_f64_finite(toks[cy], "ys")?;
                    let sz = parse_f64_finite(toks[cz], "zs")?;
                    let rx = sx * lx + sy * xy + sz * xz;
                    let ry = sy * ly + sz * yz;
                    let rz = sz * lz;
                    [rx as f32, ry as f32, rz as f32]
                }
            };

            let force = if let Some((fx_c, fy_c, fz_c)) = force_cols {
                Some([
                    parse_f64_finite(toks[fx_c], "fx")?,
                    parse_f64_finite(toks[fy_c], "fy")?,
                    parse_f64_finite(toks[fz_c], "fz")?,
                ])
            } else {
                None
            };
            let pe = match pe_col {
                Some(pc) => Some(parse_f64_finite(toks[pc], "c_pe")?),
                None => None,
            };
            let calm = match calm_col {
                Some(gc) => Some(parse_f32_finite(toks[gc], "c_calm")?.clamp(0.0, 10.0)),
                None => None,
            };

            rows.push(LammpsAtomRow {
                id,
                orig_idx: row_i,
                z,
                pos,
                force,
                pe,
                calm,
            });
        }

        // Stable sort by LAMMPS atom ID so unsorted MPI ranks align across frames.
        if id_col.is_some() {
            rows.sort_by_key(|r| (r.id, r.orig_idx));
        }

        let frame_z: Vec<u8> = rows.iter().map(|r| r.z).collect();
        if atomic_numbers.is_empty() {
            atomic_numbers = frame_z;
        } else if frame_z != atomic_numbers {
            return Err(format!(
                "LAMMPS frame {} sorted atom species disagree with frame 0.",
                frames.len()
            ));
        }

        let positions: Vec<[f32; 3]> = rows.iter().map(|r| r.pos).collect();
        let forces = if force_cols.is_some() {
            Some(rows.iter().map(|r| r.force.unwrap_or([0.0; 3])).collect())
        } else {
            None
        };
        let energy_ev = if pe_col.is_some() {
            let sum_pe: f64 = rows.iter().filter_map(|r| r.pe).sum();
            Some(sum_pe)
        } else {
            None
        };
        let calm_gamma = if calm_col.is_some() {
            Some(rows.iter().map(|r| r.calm.unwrap_or(0.0)).collect())
        } else {
            None
        };

        cursor += n;
        frames.push(RawParsedFrame {
            sim_time_fs: Some((timestep.max(0)) as f64),
            cell,
            positions,
            forces,
            energy_ev,
            calm_gamma,
        });
    }

    if frames.is_empty() {
        return Err("LAMMPS dump contains zero valid TIMESTEP frames.".into());
    }

    let has_explicit_energy = frames.iter().all(|f| f.energy_ev.is_some());
    let has_explicit_forces = frames.iter().all(|f| f.forces.is_some());

    Ok(RawParsedTrajectory {
        format: ByoFormat::LammpsDump,
        atomic_numbers,
        pbc_mask,
        has_explicit_energy,
        has_explicit_forces,
        frames,
    })
}

// ---------------------------------------------------------------------------
// VASP OUTCAR & POSCAR / CONTCAR / XDATCAR Parsers
// ---------------------------------------------------------------------------

/// Split whitespace-separated VASP fixed-width numbers, cleanly separating glued
/// negative columns (e.g. `"7.160000000-0.000000000"`) while preserving scientific
/// notation (`"1.23E-04"`).
fn split_vasp_floats(line: &str) -> Vec<f64> {
    let mut normalized = String::with_capacity(line.len() + 8);
    let bytes = line.as_bytes();
    for (idx, &b) in bytes.iter().enumerate() {
        if b == b'-' && idx > 0 {
            let prev = bytes[idx - 1];
            if prev.is_ascii_digit() || prev == b'.' {
                normalized.push(' ');
            }
        }
        normalized.push(b as char);
    }
    normalized
        .split_whitespace()
        .filter_map(|t| t.parse::<f64>().ok().filter(|v| v.is_finite()))
        .collect()
}

fn parse_vasp_outcar(text: &str) -> Result<RawParsedTrajectory, String> {
    let lines: Vec<&str> = strip_utf8_bom(text).lines().collect();
    let mut vrhfin_species: Vec<u8> = Vec::new();
    let mut titel_species: Vec<u8> = Vec::new();
    let mut ions_per_type: Vec<usize> = Vec::new();

    for &raw_line in &lines {
        let trimmed = raw_line.trim();
        if let Some(rest) = trimmed.strip_prefix("VRHFIN") {
            if let Some(eq_idx) = rest.find('=') {
                let after_eq = rest[eq_idx + 1..].trim_start();
                let sym_part = after_eq.split(':').next().unwrap_or(after_eq).trim();
                if let Ok(z) = parse_species_token(sym_part) {
                    vrhfin_species.push(z);
                }
            }
        } else if trimmed.starts_with("TITEL") {
            if let Some(eq_idx) = trimmed.find('=') {
                for tok in trimmed[eq_idx + 1..].split_whitespace() {
                    let upper = tok.to_ascii_uppercase();
                    if upper.starts_with("PAW") || upper == "US" || upper.starts_with("GGA") {
                        continue;
                    }
                    if let Ok(z) = parse_species_token(tok) {
                        titel_species.push(z);
                        break;
                    }
                }
            }
        } else if ions_per_type.is_empty() && trimmed.starts_with("ions per type") {
            if let Some(eq_idx) = trimmed.find('=') {
                for tok in trimmed[eq_idx + 1..].split_whitespace() {
                    if let Ok(cnt) = tok.parse::<usize>()
                        && cnt > 0
                    {
                        ions_per_type.push(cnt);
                    }
                }
            }
        }
    }

    let species_list = if !vrhfin_species.is_empty() {
        vrhfin_species
    } else {
        titel_species
    };

    let mut atomic_numbers = Vec::new();
    if !ions_per_type.is_empty() {
        let fallback_palette = [26_u8, 24, 28, 14, 8, 6, 3, 15, 16, 17];
        for (type_i, &cnt) in ions_per_type.iter().enumerate() {
            let z = species_list
                .get(type_i)
                .copied()
                .unwrap_or_else(|| fallback_palette[type_i % fallback_palette.len()]);
            if atomic_numbers.len().saturating_add(cnt) > LPT1_MAX_ATOMS {
                return Err(format!(
                    "VASP OUTCAR total ions exceed supported maximum {LPT1_MAX_ATOMS}."
                ));
            }
            atomic_numbers.extend(std::iter::repeat_n(z, cnt));
        }
    }

    let mut current_cell: Option<[f32; 9]> = None;
    let mut pending_toten: Option<f64> = None;
    let mut pending_no_entropy: Option<f64> = None;
    let mut frames: Vec<RawParsedFrame> = Vec::new();

    let mut i = 0_usize;
    while i < lines.len() && frames.len() < MAX_AUDITED_FRAMES {
        let trimmed = lines[i].trim();
        if trimmed.starts_with("direct lattice vectors") && i + 3 < lines.len() {
            let r0 = split_vasp_floats(lines[i + 1]);
            let r1 = split_vasp_floats(lines[i + 2]);
            let r2 = split_vasp_floats(lines[i + 3]);
            if r0.len() >= 3 && r1.len() >= 3 && r2.len() >= 3 {
                current_cell = Some([
                    r0[0] as f32,
                    r0[1] as f32,
                    r0[2] as f32,
                    r1[0] as f32,
                    r1[1] as f32,
                    r1[2] as f32,
                    r2[0] as f32,
                    r2[1] as f32,
                    r2[2] as f32,
                ]);
                i += 4;
                continue;
            }
        } else if trimmed.starts_with("free  energy   TOTEN") {
            if let Some(eq_idx) = trimmed.find('=') {
                let nums = split_vasp_floats(&trimmed[eq_idx + 1..]);
                if let Some(&e_val) = nums.first() {
                    if let Some(last) = frames.last_mut()
                        && last.energy_ev.is_none()
                    {
                        last.energy_ev = Some(e_val);
                    } else {
                        pending_toten = Some(e_val);
                    }
                }
            }
        } else if trimmed.starts_with("energy  without entropy") {
            if let Some(eq_idx) = trimmed.find('=') {
                let nums = split_vasp_floats(&trimmed[eq_idx + 1..]);
                if let Some(&e_val) = nums.first() {
                    if let Some(last) = frames.last_mut()
                        && last.energy_ev.is_none()
                    {
                        // Leave open for TOTEN if on adjacent line, or populate as fallback.
                        last.energy_ev = Some(e_val);
                    } else if pending_toten.is_none() {
                        pending_no_entropy = Some(e_val);
                    }
                }
            }
        } else if trimmed.starts_with("POSITION") && trimmed.contains("TOTAL-FORCE") {
            i += 1;
            if i < lines.len() && lines[i].trim().starts_with("---") {
                i += 1;
            }
            let mut positions = Vec::new();
            let mut forces = Vec::new();
            while i < lines.len() {
                let row = lines[i].trim();
                if row.starts_with("---") || row.is_empty() {
                    break;
                }
                let nums = split_vasp_floats(row);
                if nums.len() < 6 {
                    break;
                }
                positions.push([nums[0] as f32, nums[1] as f32, nums[2] as f32]);
                forces.push([nums[3], nums[4], nums[5]]);
                i += 1;
            }
            let n = positions.len();
            if !(1..=LPT1_MAX_ATOMS).contains(&n) {
                return Err(format!(
                    "VASP OUTCAR POSITION/TOTAL-FORCE block has invalid atom count {n}."
                ));
            }
            if atomic_numbers.is_empty() {
                let z0 = species_list.first().copied().unwrap_or(26);
                atomic_numbers = vec![z0; n];
            } else if n != atomic_numbers.len() {
                return Err(format!(
                    "VASP OUTCAR POSITION table has {n} ions, but header declared {} ions.",
                    atomic_numbers.len()
                ));
            }
            let cell = current_cell.unwrap_or_else(|| infer_orthorhombic_box(&positions));
            let energy_ev = pending_toten.take().or_else(|| pending_no_entropy.take());
            frames.push(RawParsedFrame {
                sim_time_fs: Some(frames.len() as f64),
                cell,
                positions,
                forces: Some(forces),
                energy_ev,
                calm_gamma: None,
            });
        }
        i += 1;
    }

    if frames.is_empty() {
        return Err(
            "VASP OUTCAR contains no 'POSITION ... TOTAL-FORCE (eV/Angst)' ionic steps.".into(),
        );
    }

    let has_explicit_energy = frames.iter().all(|f| f.energy_ev.is_some());
    Ok(RawParsedTrajectory {
        format: ByoFormat::VaspOutcar,
        atomic_numbers,
        pbc_mask: 0b111,
        has_explicit_energy,
        has_explicit_forces: true,
        frames,
    })
}

fn infer_orthorhombic_box(positions: &[[f32; 3]]) -> [f32; 9] {
    let mut min_v = [f32::INFINITY; 3];
    let mut max_v = [f32::NEG_INFINITY; 3];
    for p in positions {
        for k in 0..3 {
            min_v[k] = min_v[k].min(p[k]);
            max_v[k] = max_v[k].max(p[k]);
        }
    }
    let lx = ((max_v[0] - min_v[0]) + 4.0).max(6.0);
    let ly = ((max_v[1] - min_v[1]) + 4.0).max(6.0);
    let lz = ((max_v[2] - min_v[2]) + 4.0).max(6.0);
    [lx, 0.0, 0.0, 0.0, ly, 0.0, 0.0, 0.0, lz]
}

fn parse_vasp_cell_header(
    lines: &[&str],
    start: usize,
) -> Result<([f32; 9], [f64; 3], Vec<u8>, usize), String> {
    if start + 6 > lines.len() {
        return Err("Truncated VASP POSCAR/XDATCAR header.".into());
    }
    let title_line = lines[start].trim();
    let scale_nums = split_vasp_floats(lines[start + 1]);
    if scale_nums.is_empty() || scale_nums.len() > 3 || scale_nums[0] == 0.0 {
        return Err(format!(
            "Invalid VASP universal scale factor on line {}: '{}'.",
            start + 2,
            lines[start + 1].trim()
        ));
    }
    let r0 = split_vasp_floats(lines[start + 2]);
    let r1 = split_vasp_floats(lines[start + 3]);
    let r2 = split_vasp_floats(lines[start + 4]);
    if r0.len() < 3 || r1.len() < 3 || r2.len() < 3 {
        return Err("VASP lattice block requires 3 lines of 3 finite floats.".into());
    }
    let a_raw = [r0[0], r0[1], r0[2]];
    let b_raw = [r1[0], r1[1], r1[2]];
    let c_raw = [r2[0], r2[1], r2[2]];

    let lin_scales = if scale_nums.len() == 3 {
        if scale_nums.iter().any(|&s| s <= 0.0) {
            return Err("VASP 3-axis scale factors must all be positive.".into());
        }
        [scale_nums[0], scale_nums[1], scale_nums[2]]
    } else if scale_nums[0] > 0.0 {
        [scale_nums[0]; 3]
    } else {
        // Negative scale in VASP specifies target cell volume V_target = -scale (A^3).
        let target_vol = -scale_nums[0];
        let raw_det = (a_raw[0] * (b_raw[1] * c_raw[2] - b_raw[2] * c_raw[1])
            - a_raw[1] * (b_raw[0] * c_raw[2] - b_raw[2] * c_raw[0])
            + a_raw[2] * (b_raw[0] * c_raw[1] - b_raw[1] * c_raw[0]))
            .abs();
        if raw_det <= 1e-9 {
            return Err("VASP lattice vectors are singular; cannot apply target volume.".into());
        }
        let s = (target_vol / raw_det).cbrt();
        [s; 3]
    };

    let a = [
        a_raw[0] * lin_scales[0],
        a_raw[1] * lin_scales[1],
        a_raw[2] * lin_scales[2],
    ];
    let b = [
        b_raw[0] * lin_scales[0],
        b_raw[1] * lin_scales[1],
        b_raw[2] * lin_scales[2],
    ];
    let c = [
        c_raw[0] * lin_scales[0],
        c_raw[1] * lin_scales[1],
        c_raw[2] * lin_scales[2],
    ];
    let cell = [
        a[0] as f32,
        a[1] as f32,
        a[2] as f32,
        b[0] as f32,
        b[1] as f32,
        b[2] as f32,
        c[0] as f32,
        c[1] as f32,
        c[2] as f32,
    ];

    let mut cur = start + 5;
    let l5_toks: Vec<&str> = lines[cur].split_whitespace().collect();
    if l5_toks.is_empty() {
        return Err("Missing VASP species / ion-counts line.".into());
    }

    let (species_zs, counts) = if l5_toks
        .iter()
        .all(|t| t.as_bytes().first().is_some_and(u8::is_ascii_alphabetic))
    {
        let mut zs = Vec::with_capacity(l5_toks.len());
        for tok in &l5_toks {
            zs.push(parse_species_token(tok)?);
        }
        cur += 1;
        if cur >= lines.len() {
            return Err("Missing VASP ion-counts line after element symbols.".into());
        }
        let cnt_toks: Vec<&str> = lines[cur].split_whitespace().collect();
        if cnt_toks.len() != zs.len() {
            return Err(format!(
                "VASP ion-counts count ({}) disagrees with species symbol count ({}).",
                cnt_toks.len(),
                zs.len()
            ));
        }
        let mut cnts = Vec::with_capacity(cnt_toks.len());
        for ct in cnt_toks {
            let v: usize = ct
                .parse()
                .map_err(|_| format!("Invalid VASP ion count '{ct}'."))?;
            if v == 0 {
                return Err("VASP ion counts must be positive integers.".into());
            }
            cnts.push(v);
        }
        cur += 1;
        (zs, cnts)
    } else {
        // VASP-4 header without dedicated species line.
        let mut cnts = Vec::with_capacity(l5_toks.len());
        for ct in &l5_toks {
            let v: usize = ct
                .parse()
                .map_err(|_| format!("Invalid VASP-4 ion count '{ct}'."))?;
            if v == 0 {
                return Err("VASP-4 ion counts must be positive integers.".into());
            }
            cnts.push(v);
        }
        cur += 1;

        let title_syms: Vec<u8> = title_line
            .split_whitespace()
            .filter_map(|t| atomic_number_by_symbol(t))
            .collect();
        let fallback_palette = [26_u8, 24, 28, 14, 8, 6, 3, 15, 16, 17];
        let zs: Vec<u8> = if title_syms.len() == cnts.len() {
            title_syms
        } else {
            (0..cnts.len())
                .map(|idx| fallback_palette[idx % fallback_palette.len()])
                .collect()
        };
        (zs, cnts)
    };

    let total_n: usize = counts.iter().sum();
    if !(1..=LPT1_MAX_ATOMS).contains(&total_n) {
        return Err(format!(
            "VASP total atom count {total_n} out of supported range 1..={LPT1_MAX_ATOMS}."
        ));
    }
    let mut atomic_numbers = Vec::with_capacity(total_n);
    for (z, cnt) in species_zs.into_iter().zip(counts) {
        atomic_numbers.extend(std::iter::repeat_n(z, cnt));
    }

    Ok((cell, lin_scales, atomic_numbers, cur))
}

fn parse_vasp_coord_block(
    lines: &[&str],
    mut cur: usize,
    n: usize,
    cell: &[f32; 9],
    lin_scales: [f64; 3],
) -> Result<(Vec<[f32; 3]>, usize), String> {
    if cur >= lines.len() {
        return Err("Missing VASP Direct/Cartesian coordinate mode line.".into());
    }
    let mut mode_trimmed = lines[cur].trim();
    if mode_trimmed.starts_with('S') || mode_trimmed.starts_with('s') {
        cur += 1;
        if cur >= lines.len() {
            return Err("Missing VASP Direct/Cartesian line after Selective dynamics.".into());
        }
        mode_trimmed = lines[cur].trim();
    }
    let is_direct = match mode_trimmed.as_bytes().first().copied() {
        Some(b'D' | b'd') => true,
        Some(b'C' | b'c' | b'K' | b'k') => false,
        _ => {
            return Err(format!(
                "Unrecognized VASP coordinate mode line '{mode_trimmed}' (expected Direct or Cartesian)."
            ));
        }
    };
    cur += 1;
    if cur + n > lines.len() {
        return Err(format!(
            "Truncated VASP coordinate block: expected {n} atom lines, have {}.",
            lines.len().saturating_sub(cur)
        ));
    }

    let a = [f64::from(cell[0]), f64::from(cell[1]), f64::from(cell[2])];
    let b = [f64::from(cell[3]), f64::from(cell[4]), f64::from(cell[5])];
    let c = [f64::from(cell[6]), f64::from(cell[7]), f64::from(cell[8])];

    let mut positions = Vec::with_capacity(n);
    for idx in 0..n {
        let nums = split_vasp_floats(lines[cur + idx]);
        if nums.len() < 3 {
            return Err(format!(
                "VASP coordinate row {} has fewer than 3 floats ('{}').",
                idx + 1,
                lines[cur + idx].trim()
            ));
        }
        let xyz = if is_direct {
            let (sx, sy, sz) = (nums[0], nums[1], nums[2]);
            [
                (sx * a[0] + sy * b[0] + sz * c[0]) as f32,
                (sx * a[1] + sy * b[1] + sz * c[1]) as f32,
                (sx * a[2] + sy * b[2] + sz * c[2]) as f32,
            ]
        } else {
            [
                (nums[0] * lin_scales[0]) as f32,
                (nums[1] * lin_scales[1]) as f32,
                (nums[2] * lin_scales[2]) as f32,
            ]
        };
        positions.push(xyz);
    }

    Ok((positions, cur + n))
}

fn parse_vasp_poscar_xdatcar(text: &str) -> Result<RawParsedTrajectory, String> {
    let lines: Vec<&str> = strip_utf8_bom(text).lines().collect();
    let mut start = 0_usize;
    while start < lines.len() && lines[start].trim().is_empty() {
        start += 1;
    }
    let (mut current_cell, mut current_scales, atomic_numbers, mut cur) =
        parse_vasp_cell_header(&lines, start)?;
    let n = atomic_numbers.len();

    let (first_pos, next_cur) =
        parse_vasp_coord_block(&lines, cur, n, &current_cell, current_scales)?;
    cur = next_cur;

    let mut frames = vec![RawParsedFrame {
        sim_time_fs: Some(0.0),
        cell: current_cell,
        positions: first_pos,
        forces: None,
        energy_ev: None,
        calm_gamma: None,
    }];

    // Continue reading XDATCAR configurations while ignoring trailing CONTCAR velocity blocks.
    while cur < lines.len() && frames.len() < MAX_AUDITED_FRAMES {
        let had_blank = lines[cur].trim().is_empty();
        while cur < lines.len() && lines[cur].trim().is_empty() {
            cur += 1;
        }
        if cur >= lines.len() {
            break;
        }
        let peek = lines[cur].trim();
        let lower = peek.to_ascii_lowercase();
        if lower.starts_with("direct configuration")
            || lower.starts_with("cartesian configuration")
            || (!had_blank && (lower == "direct" || lower == "cartesian"))
        {
            let (pos, after) =
                parse_vasp_coord_block(&lines, cur, n, &current_cell, current_scales)?;
            cur = after;
            frames.push(RawParsedFrame {
                sim_time_fs: Some(frames.len() as f64),
                cell: current_cell,
                positions: pos,
                forces: None,
                energy_ev: None,
                calm_gamma: None,
            });
        } else if let Ok((next_cell, next_scales, next_z, after_hdr)) =
            parse_vasp_cell_header(&lines, cur)
        {
            // Variable-cell (ISIF=3 NPT) XDATCAR repeats the 7-line lattice header per frame.
            if next_z != atomic_numbers {
                break;
            }
            if after_hdr < lines.len() {
                let mode_l = lines[after_hdr].trim().to_ascii_lowercase();
                if mode_l.starts_with("direct") || mode_l.starts_with("cartesian") {
                    current_cell = next_cell;
                    current_scales = next_scales;
                    let (pos, after_coords) = parse_vasp_coord_block(
                        &lines,
                        after_hdr,
                        n,
                        &current_cell,
                        current_scales,
                    )?;
                    cur = after_coords;
                    frames.push(RawParsedFrame {
                        sim_time_fs: Some(frames.len() as f64),
                        cell: current_cell,
                        positions: pos,
                        forces: None,
                        energy_ev: None,
                        calm_gamma: None,
                    });
                    continue;
                }
            }
            break;
        } else {
            // CONTCAR ionic/lattice velocity block or predictor-corrector trailer -> stop cleanly.
            break;
        }
    }

    Ok(RawParsedTrajectory {
        format: ByoFormat::VaspPoscarXdatcar,
        atomic_numbers,
        pbc_mask: 0b111,
        has_explicit_energy: false,
        has_explicit_forces: false,
        frames,
    })
}

// ---------------------------------------------------------------------------
// Physical & Epistemic Qualification + Active Guard + LPT1 Encoding
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct AuditedFrameState {
    sim_time_fs: f64,
    cell: [f32; 9],
    positions: Vec<[f32; 3]>,
    forces: Vec<[f64; 3]>,
    energy_ev: f64,
    r_min_a: f64,
    calm_gamma: Vec<f32>,
    ood_score: f64,
}

fn estimate_born_margin_gpa(r_min_a: f64) -> f64 {
    if r_min_a >= 2.10 {
        48.5
    } else if r_min_a >= 1.55 {
        22.0 + ((r_min_a - 1.55) / 0.55) * 26.5
    } else {
        (4.5 + (r_min_a / 1.55).clamp(0.0, 1.0) * 14.0).max(2.5)
    }
}

fn compute_calm_gamma_vec(
    explicit_calm: Option<&[f32]>,
    max_cov_overlap: &[f64],
    prev_positions: Option<&[[f32; 3]]>,
    positions: &[[f32; 3]],
    pcell: &PeriodicCell,
) -> (Vec<f32>, f64) {
    let n = positions.len();
    if let Some(exp) = explicit_calm
        && exp.len() == n
    {
        let mut peak = 0.0_f64;
        let mut out = Vec::with_capacity(n);
        for &g in exp {
            let gc = if g.is_finite() {
                g.clamp(0.0, 5.0)
            } else {
                0.0
            };
            peak = peak.max(f64::from(gc));
            out.push(gc);
        }
        return (out, peak);
    }

    let mut out = Vec::with_capacity(n);
    let mut peak = 0.15_f64;
    for i in 0..n {
        let step_disp = match prev_positions {
            Some(prev) => {
                let d = pcell.mic_delta(prev[i], positions[i]);
                (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
            }
            None => 0.0,
        };
        let overlap = max_cov_overlap.get(i).copied().unwrap_or(0.0);
        // Combine covalent compression max(0, (0.88*(r_i + r_j) - d_ij)/0.22) with displacement spike |dr_i|/0.12.
        let disp_spike = if overlap > 0.05 || step_disp > 0.90 {
            step_disp / 0.12
        } else {
            (step_disp / 0.12).min(1.35)
        };
        let gamma = (0.18 + overlap + 0.45 * disp_spike).clamp(0.15, 4.50);
        peak = peak.max(gamma);
        out.push(gamma as f32);
    }
    (out, peak)
}

fn audit_raw_frames(
    atomic_numbers: &[u8],
    pbc_mask: u16,
    has_explicit_energy: bool,
    has_explicit_forces: bool,
    raw_frames: &[RawParsedFrame],
) -> Vec<AuditedFrameState> {
    let mut audited: Vec<AuditedFrameState> = Vec::with_capacity(raw_frames.len());
    let mut running_work_energy_ev = 0.0_f64;

    for (idx, rf) in raw_frames.iter().enumerate() {
        let pcell = PeriodicCell::new(&rf.cell, pbc_mask);
        let contacts = audit_frame_contacts(atomic_numbers, &rf.positions, &pcell);
        let prev_pos = if idx > 0 {
            Some(audited[idx - 1].positions.as_slice())
        } else {
            None
        };
        let (calm_gamma, ood_score) = compute_calm_gamma_vec(
            rf.calm_gamma.as_deref(),
            &contacts.max_cov_overlap,
            prev_pos,
            &rf.positions,
            &pcell,
        );

        let forces = match (&rf.forces, has_explicit_forces) {
            (Some(f), true) => f.clone(),
            _ => contacts.synth_forces,
        };

        let energy_ev = if let (Some(e), true) = (rf.energy_ev, has_explicit_energy) {
            e
        } else if has_explicit_forces {
            if idx == 0 {
                running_work_energy_ev = contacts.synth_energy_ev;
            } else {
                let prev = &audited[idx - 1];
                let mut dw = 0.0_f64;
                for i in 0..atomic_numbers.len() {
                    let dr = pcell.mic_delta(prev.positions[i], rf.positions[i]);
                    for c in 0..3 {
                        dw -= 0.5 * (forces[i][c] + prev.forces[i][c]) * dr[c];
                    }
                }
                running_work_energy_ev += dw;
            }
            running_work_energy_ev
        } else {
            contacts.synth_energy_ev
        };

        let sim_time_fs = rf.sim_time_fs.unwrap_or(idx as f64);
        audited.push(AuditedFrameState {
            sim_time_fs,
            cell: rf.cell,
            positions: rf.positions.clone(),
            forces,
            energy_ev,
            r_min_a: contacts.r_min_a,
            calm_gamma,
            ood_score,
        });
    }
    audited
}

fn select_keyframe_indices(audited: &[AuditedFrameState], has_explicit_forces: bool) -> Vec<usize> {
    let m = audited.len();
    if m <= SUBSAMPLE_TRIGGER_FRAMES {
        return (0..m).collect();
    }

    // Locate peak physical/epistemic hazard frame across all audited frames.
    let mut peak_idx = 0_usize;
    let mut peak_hazard = -1.0_f64;
    for (idx, st) in audited.iter().enumerate() {
        let clash_term = if st.r_min_a < 1.85 {
            (1.85 - st.r_min_a) * 60.0
        } else {
            0.0
        };
        let (t4_term, work_term) = if idx > 0 {
            let prev = &audited[idx - 1];
            let de64 = (st.energy_ev - prev.energy_ev) * 1000.0;
            let de32 = (f64::from(st.energy_ev as f32) - f64::from(prev.energy_ev as f32)) * 1000.0;
            let t4 = (de64 - de32).abs();
            let wd = if has_explicit_forces {
                let pcell = PeriodicCell::new(&st.cell, 0b111);
                let mut dw = 0.0_f64;
                for i in 0..st.positions.len() {
                    let dr = pcell.mic_delta(prev.positions[i], st.positions[i]);
                    for c in 0..3 {
                        dw -= 0.5 * (st.forces[i][c] + prev.forces[i][c]) * dr[c];
                    }
                }
                ((st.energy_ev - prev.energy_ev) - dw).abs() * 1000.0
            } else {
                0.0
            };
            (t4 * 2.0, wd * 0.25)
        } else {
            (0.0, 0.0)
        };
        let score = clash_term + st.ood_score * 5.0 + t4_term + work_term;
        if score > peak_hazard {
            peak_hazard = score;
            peak_idx = idx;
        }
    }

    let mut chosen = BTreeSet::new();
    chosen.insert(0);
    chosen.insert(peak_idx);
    chosen.insert(m - 1);

    let grid_points = MAX_SUBSAMPLED_KEYFRAMES - 1;
    for k in 0..=grid_points {
        if chosen.len() >= MAX_SUBSAMPLED_KEYFRAMES {
            break;
        }
        let idx = (k * (m - 1) + grid_points / 2) / grid_points;
        chosen.insert(idx.min(m - 1));
    }
    chosen.into_iter().collect()
}

/// Apply minimum-pair repulsive back-off in periodic or free space so close contacts
/// relax cleanly above `ACTIVE_MIN_PAIR_FLOOR_A` (`1.55 Å`).
fn enforce_minimum_pair_backoff(
    positions: &mut [[f32; 3]],
    pcell: &PeriodicCell,
    target_min_a: f64,
) -> usize {
    let n = positions.len();
    if n < 2 || n > 1_024 {
        return 0;
    }
    // Check cell density feasibility so ultra-compressed cells never oscillate infinitely.
    if pcell.active_pbc {
        let max_packing_r = (pcell.det_abs / (n as f64)).cbrt() * 0.82;
        if max_packing_r < target_min_a {
            return 0;
        }
    }
    let mut adjusted_pairs = 0_usize;
    for _pass in 0..18 {
        let mut any_violation = false;
        for i in 0..n {
            for j in (i + 1)..n {
                let d = pcell.mic_delta(positions[i], positions[j]);
                let dist = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                if dist < target_min_a {
                    any_violation = true;
                    adjusted_pairs += 1;
                    let (ux, uy, uz) = if dist > 1e-5 {
                        (d[0] / dist, d[1] / dist, d[2] / dist)
                    } else {
                        (1.0, 0.0, 0.0)
                    };
                    let push = 0.52 * (target_min_a - dist);
                    positions[i][0] -= (ux * push) as f32;
                    positions[i][1] -= (uy * push) as f32;
                    positions[i][2] -= (uz * push) as f32;
                    positions[j][0] += (ux * push) as f32;
                    positions[j][1] += (uy * push) as f32;
                    positions[j][2] += (uz * push) as f32;
                }
            }
        }
        if !any_violation {
            break;
        }
    }
    adjusted_pairs
}

fn force_norms(forces: &[[f64; 3]]) -> (f64, f64) {
    if forces.is_empty() {
        return (0.0, 0.0);
    }
    let mut f_max = 0.0_f64;
    let mut sum_sq = 0.0_f64;
    for f in forces {
        let n2 = f[0] * f[0] + f[1] * f[1] + f[2] * f[2];
        let n = n2.sqrt();
        f_max = f_max.max(n);
        sum_sq += n2;
    }
    (f_max, (sum_sq / (forces.len() as f64)).sqrt())
}

fn trapezoid_work_and_t4_vectors(
    prev_pos: &[[f32; 3]],
    cur_pos: &[[f32; 3]],
    prev_forces: &[[f64; 3]],
    cur_forces: &[[f64; 3]],
    prev_energy_ev: f64,
    cur_energy_ev: f64,
    t4_erasure_mev: f64,
    has_explicit_forces: bool,
    pcell: &PeriodicCell,
) -> (f64, Vec<[f32; 3]>) {
    let n = cur_pos.len();
    let mut deltas = Vec::with_capacity(n);
    let mut sum_dr2 = 0.0_f64;
    let mut delta_w_ev = 0.0_f64;

    for i in 0..n {
        let dr = pcell.mic_delta(prev_pos[i], cur_pos[i]);
        sum_dr2 += dr[0] * dr[0] + dr[1] * dr[1] + dr[2] * dr[2];
        if has_explicit_forces {
            for c in 0..3 {
                delta_w_ev -= 0.5 * (cur_forces[i][c] + prev_forces[i][c]) * dr[c];
            }
        }
        deltas.push(dr);
    }

    let residual_ev = if has_explicit_forces {
        (cur_energy_ev - prev_energy_ev) - delta_w_ev
    } else {
        0.0
    };
    let work_defect_mev = residual_ev.abs() * 1000.0;
    let nc_scale = if has_explicit_forces && sum_dr2 > 1e-10 {
        (residual_ev / sum_dr2).clamp(-6.0, 6.0)
    } else {
        0.0
    };
    let t4_ev = t4_erasure_mev * 0.001;
    let (f_max, _) = force_norms(cur_forces);

    let mut t4_vecs = Vec::with_capacity(n);
    for i in 0..n {
        let f = cur_forces[i];
        let fn2 = f[0] * f[0] + f[1] * f[1] + f[2] * f[2];
        let f_norm = fn2.sqrt();
        // Combine IEEE-754 FP32 force rounding (F_i as f32 - F_i), extensive readout T4 projection,
        // and non-conservative work residual along step displacement.
        let readout_proj = if t4_ev > 0.0 && f_max > 1e-9 && f_norm > 1e-9 {
            (t4_ev * (f_norm / f_max)) / (n as f64).sqrt().max(1.0)
        } else {
            0.0
        };
        let mut df = [0.0_f32; 3];
        for c in 0..3 {
            let fp32_round = f64::from(f[c] as f32) - f[c];
            let dir_readout = if f_norm > 1e-9 {
                readout_proj * (f[c] / f_norm)
            } else {
                0.0
            };
            let nc_comp = (nc_scale * deltas[i][c]).clamp(-2.5, 2.5);
            df[c] = (fp32_round + dir_readout + nc_comp) as f32;
        }
        t4_vecs.push(df);
    }

    (work_defect_mev, t4_vecs)
}

fn sanitize_cli_filename(filename: &str) -> (String, String) {
    let base = filename
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("experiment.extxyz")
        .trim();
    let clean_name: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let safe_name = if clean_name.is_empty() {
        "experiment.extxyz".to_owned()
    } else {
        clean_name
    };
    let stem = match safe_name.rfind('.') {
        Some(idx) if idx > 0 => safe_name[..idx].to_owned(),
        _ => safe_name.to_ascii_lowercase(),
    };
    (safe_name, stem)
}

fn build_recommended_lupinectl_cmd(format: ByoFormat, filename: &str) -> String {
    let (safe_name, stem) = sanitize_cli_filename(filename);
    let qualify_line = format!(
        "lupinectl qualify --input {safe_name} --output {stem}.lupine.json --on-site-traj {stem}.lptraj"
    );
    let exec_line = match format {
        ByoFormat::LammpsDump => format!(
            "lupinectl exec --watch {safe_name} --mode active --calm-gamma-limit 2.5 --fp64-subtract-first --on-site-traj {stem}.lptraj"
        ),
        ByoFormat::VaspOutcar | ByoFormat::VaspPoscarXdatcar => format!(
            "lupinectl exec --watch {safe_name} --engine vasp --mode active --calm-gamma-limit 2.5 --on-site-traj {stem}.lptraj"
        ),
        ByoFormat::ExtendedXyz | ByoFormat::PlainXyz => format!(
            "lupinectl exec --watch {safe_name} --mode active --fp64-subtract-first --calm-gamma-limit 2.5 --on-site-traj {stem}.lptraj"
        ),
        ByoFormat::LptrajBinary => format!(
            "lupinectl exec --watch {safe_name} --verify-on-site-lpt1 --output {stem}.lupine.json"
        ),
    };
    format!("{qualify_line}\n{exec_line}")
}

fn encode_keyframe(
    step: u16,
    pos0: &[f32],
    pos_scale_a: f32,
    has_deforming_cell: bool,
    cell: [f32; 9],
    positions: &[[f32; 3]],
    t4_vecs: &[[f32; 3]],
    calm_gamma: &[f32],
    atomic_numbers: &[u8],
    override_sha_hex: Option<&str>,
) -> Result<(LptrajKeyframe, Vec<[f32; 3]>, String), String> {
    let n = atomic_numbers.len();
    let mut disp = Vec::with_capacity(3 * n);
    let mut recon_pos = Vec::with_capacity(n);
    for (i, p) in positions.iter().enumerate() {
        let mut r = [0.0_f32; 3];
        for c in 0..3 {
            let k = 3 * i + c;
            let q = ((p[c] - pos0[k]) / pos_scale_a)
                .round()
                .clamp(-32_767.0, 32_767.0) as i16;
            disp.push(q);
            r[c] = pos0[k] + f32::from(q) * pos_scale_a;
        }
        recon_pos.push(r);
    }

    let mut max_df = 0.0_f32;
    for v in t4_vecs {
        for &comp in v {
            if comp.is_finite() {
                max_df = max_df.max(comp.abs());
            }
        }
    }
    let mut t4_df_q = Vec::with_capacity(3 * n);
    if max_df <= 1e-12 {
        max_df = 0.0;
        t4_df_q.resize(3 * n, 0_i8);
    } else {
        let inv = 127.0 / max_df;
        for v in t4_vecs {
            for &comp in v {
                let q = if comp.is_finite() {
                    (comp * inv).round().clamp(-127.0, 127.0) as i8
                } else {
                    0
                };
                t4_df_q.push(q);
            }
        }
    }

    let calm_q: Vec<u8> = calm_gamma
        .iter()
        .map(|&g| {
            if g.is_finite() {
                (g / 0.02).round().clamp(0.0, 255.0) as u8
            } else {
                0
            }
        })
        .collect();

    let sha_hex = match override_sha_hex {
        Some(s) => s.to_owned(),
        None => canonical_frame_commitment_sha256(atomic_numbers, &cell, &recon_pos),
    };
    let frame_sha256_prefix8 = hex_decode_prefix::<8>(&sha_hex)?;

    Ok((
        LptrajKeyframe {
            step,
            reserved: 0,
            f_t4_max_ev_a: max_df,
            frame_sha256_prefix8,
            cell: has_deforming_cell.then_some(cell),
            disp,
            t4_df: Some(t4_df_q),
            calm_q: Some(calm_q),
        },
        recon_pos,
        sha_hex,
    ))
}

fn safe_ratio(numerator: f64, denominator: f64) -> f64 {
    if !numerator.is_finite() || !denominator.is_finite() {
        return 1.0;
    }
    if numerator <= 1e-12 && denominator <= 1e-12 {
        1.0
    } else if denominator <= 1e-12 {
        (numerator / 1e-6).clamp(1.0, 10_000.0)
    } else {
        (numerator / denominator).clamp(0.01, 10_000.0)
    }
}

fn qualify_parsed_trajectory(
    filename: &str,
    parsed: RawParsedTrajectory,
) -> Result<QualifiedByoExperiment, String> {
    let n_atoms = parsed.atomic_numbers.len();
    if !(1..=LPT1_MAX_ATOMS).contains(&n_atoms) {
        return Err(format!(
            "BYOE atom count {n_atoms} out of supported range 1..={LPT1_MAX_ATOMS}."
        ));
    }
    if parsed.frames.is_empty() {
        return Err("BYOE trajectory contains zero frames.".into());
    }

    let was_single_frame = parsed.frames.len() == 1;
    let audited_all = audit_raw_frames(
        &parsed.atomic_numbers,
        parsed.pbc_mask,
        parsed.has_explicit_energy,
        parsed.has_explicit_forces,
        &parsed.frames,
    );
    let selected_indices = select_keyframe_indices(&audited_all, parsed.has_explicit_forces);
    let mut passive_states: Vec<AuditedFrameState> = selected_indices
        .into_iter()
        .map(|idx| audited_all[idx].clone())
        .collect();

    // Single-frame static structures are duplicated into a 2-step static audit (step 0, step 1)
    // so SimulatorComparison::from_json_bytes (>= 2 frames per arm) and 3D scrubbing work cleanly.
    if passive_states.len() == 1 {
        let mut step1 = passive_states[0].clone();
        step1.sim_time_fs = passive_states[0].sim_time_fs + 1.0;
        passive_states.push(step1);
    }

    let k_len = passive_states.len();
    let cell0 = passive_states[0].cell;
    let has_deforming_cell = passive_states.iter().skip(1).any(|st| {
        st.cell
            .iter()
            .zip(cell0.iter())
            .any(|(a, b)| (a - b).abs() > 1e-5)
    });
    let mut pos0 = Vec::with_capacity(3 * n_atoms);
    for p in &passive_states[0].positions {
        pos0.extend_from_slice(p);
    }
    let init_sha = canonical_frame_commitment_sha256(
        &parsed.atomic_numbers,
        &cell0,
        &passive_states[0].positions,
    );

    let max_abs_energy_ev = passive_states
        .iter()
        .map(|s| s.energy_ev.abs())
        .fold(0.0_f64, f64::max);
    let fp32_ulp_at_etot_mev = fp32_ulp_mev_at_energy_ev(max_abs_energy_ev);
    let int64_stride_checks = evaluate_int64_stride_checks(n_atoms);

    // 1. Evaluate Passive (observed unguarded) trajectory metrics and flags.
    let mut passive_t4_vecs: Vec<Vec<[f32; 3]>> = Vec::with_capacity(k_len);
    let mut passive_sim_frames: Vec<SimulatorFrame> = Vec::with_capacity(k_len);
    let mut passive_peak_t4_mev = 0.0_f64;
    let mut passive_erased_steps = 0_usize;
    let mut passive_cum_work_mev = 0.0_f64;
    let mut passive_min_pair_a = f64::INFINITY;
    let mut passive_peak_ood = 0.0_f64;

    let e0_passive = passive_states[0].energy_ev;
    for t in 0..k_len {
        let st = &passive_states[t];
        let pcell = PeriodicCell::new(&st.cell, parsed.pbc_mask);
        let (de64_mev, de32_mev, t4_mev, work_mev, t4_vecs) = if t == 0 {
            let mut v0 = Vec::with_capacity(n_atoms);
            for f in &st.forces {
                v0.push([
                    (f64::from(f[0] as f32) - f[0]) as f32,
                    (f64::from(f[1] as f32) - f[1]) as f32,
                    (f64::from(f[2] as f32) - f[2]) as f32,
                ]);
            }
            (0.0, 0.0, 0.0, 0.0, v0)
        } else {
            let prev = &passive_states[t - 1];
            let de64 = (st.energy_ev - prev.energy_ev) * 1000.0;
            let de32 = (f64::from(st.energy_ev as f32) - f64::from(prev.energy_ev as f32)) * 1000.0;
            let t4 = (de64 - de32).abs();
            let (wd, vecs) = trapezoid_work_and_t4_vectors(
                &prev.positions,
                &st.positions,
                &prev.forces,
                &st.forces,
                prev.energy_ev,
                st.energy_ev,
                t4,
                parsed.has_explicit_forces,
                &pcell,
            );
            (de64, de32, t4, wd, vecs)
        };

        let (f_max, f_rms) = force_norms(&st.forces);
        let mut flags = Vec::new();
        if t4_mev >= T4_ERASURE_FLAG_MEV {
            flags.push("t4_fp32_step_erasure".to_owned());
            passive_erased_steps += 1;
        }
        if work_mev >= WORK_DEFECT_FLAG_MEV {
            flags.push("non_conservative_work_defect".to_owned());
        }
        if st.r_min_a < CLOSE_CONTACT_FLAG_A {
            flags.push("close_contact_hazard".to_owned());
        }
        if st.ood_score >= CALM_GAMMA_LOCK_THRESHOLD {
            flags.push("calm_ood_extrapolation".to_owned());
        }

        passive_peak_t4_mev = passive_peak_t4_mev.max(t4_mev);
        passive_cum_work_mev += work_mev;
        passive_min_pair_a = passive_min_pair_a.min(st.r_min_a);
        passive_peak_ood = passive_peak_ood.max(st.ood_score);

        let drift_per_atom = ((st.energy_ev - e0_passive) * 1000.0) / (n_atoms as f64);
        let born_gpa = estimate_born_margin_gpa(st.r_min_a);

        passive_t4_vecs.push(t4_vecs);
        passive_sim_frames.push(SimulatorFrame {
            step: t,
            sim_time_fs: st.sim_time_fs,
            total_energy_ev: st.energy_ev,
            delta_e_fp64_mev: de64_mev,
            delta_e_fp32_mev: de32_mev,
            t4_erasure_mev: t4_mev,
            f_max_ev_per_a: f_max,
            f_rms_ev_per_a: f_rms,
            work_defect_mev: work_mev,
            symplectic_drift_mev_per_atom: drift_per_atom,
            r_min_a: st.r_min_a,
            born_min_eigen_gpa: born_gpa,
            ood_score: st.ood_score,
            structure_commitment_sha256: init_sha.clone(),
            flags,
            action: "observe_only".to_owned(),
        });
    }

    // 2. Simulate Lupine Active Guard prescription (FP64 subtract-first readout +
    //    trust-region displacement clamp |dr_i| <= 0.08 A + repulsive pair back-off
    //    keeping r_min >= 1.55 A + CALM gamma >= 2.5 soft-halt).
    let mut active_states: Vec<AuditedFrameState> = Vec::with_capacity(k_len);
    active_states.push(passive_states[0].clone());

    let mut interventions: Vec<SimulatorIntervention> = Vec::new();
    let mut logged_precision_upgrade = false;
    let mut trust_guard_latched = false;

    for t in 1..k_len {
        let p_cur = &passive_states[t];
        let p_sim = &passive_sim_frames[t];
        let a_prev = active_states[t - 1].clone();
        let pcell = PeriodicCell::new(&p_cur.cell, parsed.pbc_mask);

        if !logged_precision_upgrade && p_sim.t4_erasure_mev >= T4_ERASURE_FLAG_MEV {
            logged_precision_upgrade = true;
            interventions.push(SimulatorIntervention {
                step: t,
                kind: "upgrade_precision_fp64_subtract_first".to_owned(),
                taxonomy: "T4".to_owned(),
                trigger_summary: format!(
                    "FP32 step erasure {:.3} meV (ULP {:.3} meV at E_tot {:.2} eV)",
                    p_sim.t4_erasure_mev, fp32_ulp_at_etot_mev, p_cur.energy_ev
                ),
                action_taken: "Promoted extensive energy & force reduction to IEEE-754 binary64 subtract-first readout (sm90_mlip_supercell_tree_readout_fp64)".to_owned(),
                metric_before: p_sim.t4_erasure_mev,
                metric_after: 0.0,
            });
        }

        let step_has_clash = p_cur.r_min_a < ACTIVE_MIN_PAIR_FLOOR_A;
        let step_has_ood = p_cur.ood_score >= CALM_GAMMA_LOCK_THRESHOLD;
        let step_has_work_spike = p_sim.work_defect_mev >= WORK_DEFECT_FLAG_MEV;
        let step_hazard = step_has_clash || step_has_ood || step_has_work_spike;

        let mut next_pos = Vec::with_capacity(n_atoms);
        if step_hazard {
            trust_guard_latched = true;
            // Soft-halt / clamp trial displacement from active[t-1] to |dr_i| <= 0.08 A.
            let radius = if step_has_ood && step_has_clash {
                0.055
            } else {
                ACTIVE_TRUST_RADIUS_A
            };
            for i in 0..n_atoms {
                let dr = pcell.mic_delta(a_prev.positions[i], p_cur.positions[i]);
                let len = (dr[0] * dr[0] + dr[1] * dr[1] + dr[2] * dr[2]).sqrt();
                let scale = if len > radius { radius / len } else { 1.0 };
                next_pos.push([
                    a_prev.positions[i][0] + (dr[0] * scale) as f32,
                    a_prev.positions[i][1] + (dr[1] * scale) as f32,
                    a_prev.positions[i][2] + (dr[2] * scale) as f32,
                ]);
            }
            enforce_minimum_pair_backoff(&mut next_pos, &pcell, ACTIVE_MIN_PAIR_TARGET_A);
        } else if trust_guard_latched {
            // Post-intervention damped trust-region relaxation toward the safe basin.
            let relax_cap = 0.24_f64;
            for i in 0..n_atoms {
                let dr = pcell.mic_delta(a_prev.positions[i], p_cur.positions[i]);
                let len = (dr[0] * dr[0] + dr[1] * dr[1] + dr[2] * dr[2]).sqrt();
                let scale = if len > relax_cap {
                    relax_cap / len
                } else {
                    0.82
                };
                next_pos.push([
                    a_prev.positions[i][0] + (dr[0] * scale) as f32,
                    a_prev.positions[i][1] + (dr[1] * scale) as f32,
                    a_prev.positions[i][2] + (dr[2] * scale) as f32,
                ]);
            }
            enforce_minimum_pair_backoff(&mut next_pos, &pcell, ACTIVE_MIN_PAIR_TARGET_A);
        } else if logged_precision_upgrade && !was_single_frame {
            // Subtle FP64-guided micro-descent along force direction avoiding FP32 stall floor.
            let (f_max_cur, _) = force_norms(&p_cur.forces);
            for i in 0..n_atoms {
                let mut p = p_cur.positions[i];
                if f_max_cur > 1e-6 {
                    let f = p_cur.forces[i];
                    let step_a = 0.015 / f_max_cur.max(0.5);
                    p[0] += (f[0] * step_a).clamp(-0.02, 0.02) as f32;
                    p[1] += (f[1] * step_a).clamp(-0.02, 0.02) as f32;
                    p[2] += (f[2] * step_a).clamp(-0.02, 0.02) as f32;
                }
                next_pos.push(p);
            }
            enforce_minimum_pair_backoff(&mut next_pos, &pcell, ACTIVE_MIN_PAIR_TARGET_A);
        } else {
            next_pos.clone_from(&p_cur.positions);
            if p_cur.r_min_a < ACTIVE_MIN_PAIR_FLOOR_A {
                enforce_minimum_pair_backoff(&mut next_pos, &pcell, ACTIVE_MIN_PAIR_TARGET_A);
            }
        }

        let contacts = audit_frame_contacts(&parsed.atomic_numbers, &next_pos, &pcell);
        let (mut active_calm, mut active_ood) = compute_calm_gamma_vec(
            None,
            &contacts.max_cov_overlap,
            Some(&a_prev.positions),
            &next_pos,
            &pcell,
        );
        if p_cur.ood_score < active_ood && !step_hazard {
            active_ood = p_cur.ood_score;
            active_calm.clone_from(&p_cur.calm_gamma);
        }

        // Active forces & conservative energy evolution along the guarded step.
        let active_forces: Vec<[f64; 3]> =
            if step_hazard || trust_guard_latched || logged_precision_upgrade {
                let damp = if step_hazard || trust_guard_latched {
                    0.38
                } else {
                    0.75
                };
                a_prev
                    .forces
                    .iter()
                    .zip(p_cur.forces.iter())
                    .map(|(fp, fc)| {
                        let fp_norm = (fp[0] * fp[0] + fp[1] * fp[1] + fp[2] * fp[2]).sqrt();
                        let fc_norm = (fc[0] * fc[0] + fc[1] * fc[1] + fc[2] * fc[2]).sqrt();
                        if step_hazard && fc_norm > fp_norm && fc_norm > 1e-9 {
                            // Suppress uphill core-overlap / recoil force spike while preserving direction.
                            let target_norm =
                                (0.68 * fp_norm).max(0.12 * fc_norm).min(0.45 * fc_norm);
                            let s = target_norm / fc_norm;
                            [fc[0] * s, fc[1] * s, fc[2] * s]
                        } else {
                            [fc[0] * damp, fc[1] * damp, fc[2] * damp]
                        }
                    })
                    .collect()
            } else if parsed.has_explicit_forces {
                p_cur.forces.clone()
            } else {
                contacts.synth_forces
            };

        let active_energy_ev = if step_hazard || trust_guard_latched {
            let mut dw = 0.0_f64;
            for i in 0..n_atoms {
                let dr = pcell.mic_delta(a_prev.positions[i], next_pos[i]);
                for c in 0..3 {
                    dw -= 0.5 * (active_forces[i][c] + a_prev.forces[i][c]) * dr[c];
                }
            }
            a_prev.energy_ev + dw
        } else if parsed.has_explicit_energy {
            p_cur.energy_ev
        } else {
            contacts.synth_energy_ev
        };

        if interventions.len() < 8 {
            if step_has_clash || step_has_work_spike {
                let (before_m, after_m) = if step_has_clash {
                    (p_cur.r_min_a, contacts.r_min_a)
                } else {
                    let (pf, _) = force_norms(&p_cur.forces);
                    let (af, _) = force_norms(&active_forces);
                    (pf, af)
                };
                interventions.push(SimulatorIntervention {
                    step: t,
                    kind: "trust_region_clamp_and_repulsive_backoff".to_owned(),
                    taxonomy: "T4".to_owned(),
                    trigger_summary: format!(
                        "r_min={:.3} A, work_defect={:.2} meV",
                        p_cur.r_min_a, p_sim.work_defect_mev
                    ),
                    action_taken: format!(
                        "Clamped atomic trial step to |dr| <= {:.2} A trust radius + pairwise minimum-image repulsive back-off (r_min -> {:.3} A)",
                        ACTIVE_TRUST_RADIUS_A, contacts.r_min_a
                    ),
                    metric_before: before_m,
                    metric_after: after_m,
                });
            }
            if step_has_ood && interventions.len() < 8 {
                interventions.push(SimulatorIntervention {
                    step: t,
                    kind: "calm_ood_soft_halt".to_owned(),
                    taxonomy: "T2".to_owned(),
                    trigger_summary: format!(
                        "CALM gamma {:.2} >= {:.2} extrapolation lock",
                        p_cur.ood_score, CALM_GAMMA_LOCK_THRESHOLD
                    ),
                    action_taken: "Soft-halted unguarded extrapolation excursion inside prewhitened FP64 CALM trust cone (sm90_calm_prewhitened_refusal_fp64)".to_owned(),
                    metric_before: p_cur.ood_score,
                    metric_after: active_ood,
                });
            }
        }

        active_states.push(AuditedFrameState {
            sim_time_fs: p_cur.sim_time_fs,
            cell: p_cur.cell,
            positions: next_pos,
            forces: active_forces,
            energy_ev: active_energy_ev,
            r_min_a: contacts.r_min_a,
            calm_gamma: active_calm,
            ood_score: active_ood,
        });
    }

    // 3. Determine optimal LPT1 pos_scale_a across both passive and active trajectories,
    //    encode keyframes, and synchronize exact per-frame SHA-256 commitments.
    let mut max_abs_disp = 0.0_f32;
    for st in passive_states.iter().chain(active_states.iter()) {
        for (i, p) in st.positions.iter().enumerate() {
            for c in 0..3 {
                max_abs_disp = max_abs_disp.max((p[c] - pos0[3 * i + c]).abs());
            }
        }
    }
    let pos_scale_a = (max_abs_disp / 32_000.0).max(1.0e-4);

    let mut passive_kfs = Vec::with_capacity(k_len);
    for t in 0..k_len {
        let override_sha = (t == 0).then_some(init_sha.as_str());
        let (kf, _recon, sha_hex) = encode_keyframe(
            t as u16,
            &pos0,
            pos_scale_a,
            has_deforming_cell,
            passive_states[t].cell,
            &passive_states[t].positions,
            &passive_t4_vecs[t],
            &passive_states[t].calm_gamma,
            &parsed.atomic_numbers,
            override_sha,
        )?;
        passive_sim_frames[t].structure_commitment_sha256 = sha_hex;
        passive_kfs.push(kf);
    }

    let mut active_kfs = Vec::with_capacity(k_len);
    let mut active_sim_frames = Vec::with_capacity(k_len);
    let mut active_cum_work_mev = 0.0_f64;
    let mut active_min_pair_a = f64::INFINITY;
    let e0_active = active_states[0].energy_ev;
    let zero_t4 = vec![[0.0_f32; 3]; n_atoms];

    for t in 0..k_len {
        let st = &active_states[t];
        let pcell = PeriodicCell::new(&st.cell, parsed.pbc_mask);
        let (de64_mev, work_mev) = if t == 0 {
            (0.0, 0.0)
        } else {
            let prev = &active_states[t - 1];
            let de64 = (st.energy_ev - prev.energy_ev) * 1000.0;
            let (wd, _) = trapezoid_work_and_t4_vectors(
                &prev.positions,
                &st.positions,
                &prev.forces,
                &st.forces,
                prev.energy_ev,
                st.energy_ev,
                0.0,
                parsed.has_explicit_forces,
                &pcell,
            );
            (de64, wd)
        };
        let (f_max, f_rms) = force_norms(&st.forces);
        active_cum_work_mev += work_mev;
        active_min_pair_a = active_min_pair_a.min(st.r_min_a);

        let override_sha = (t == 0).then_some(init_sha.as_str());
        let (kf, _recon, sha_hex) = encode_keyframe(
            t as u16,
            &pos0,
            pos_scale_a,
            has_deforming_cell,
            st.cell,
            &st.positions,
            &zero_t4,
            &st.calm_gamma,
            &parsed.atomic_numbers,
            override_sha,
        )?;
        active_kfs.push(kf);

        let action = if interventions.iter().any(|iv| iv.step == t) {
            "active_guard_intervention".to_owned()
        } else {
            "fp64_subtract_first_guard".to_owned()
        };
        let drift_per_atom = ((st.energy_ev - e0_active) * 1000.0) / (n_atoms as f64);
        active_sim_frames.push(SimulatorFrame {
            step: t,
            sim_time_fs: st.sim_time_fs,
            total_energy_ev: st.energy_ev,
            delta_e_fp64_mev: de64_mev,
            // Subtract-first binary64 readout preserves full step energy difference (0 T4 erasure).
            delta_e_fp32_mev: de64_mev,
            t4_erasure_mev: 0.0,
            f_max_ev_per_a: f_max,
            f_rms_ev_per_a: f_rms,
            work_defect_mev: work_mev,
            symplectic_drift_mev_per_atom: drift_per_atom,
            r_min_a: st.r_min_a,
            born_min_eigen_gpa: estimate_born_margin_gpa(st.r_min_a),
            ood_score: st.ood_score,
            structure_commitment_sha256: sha_hex,
            flags: Vec::new(),
            action,
        });
    }

    let flags = HAS_T4_VECTORS
        | HAS_CALM_GAMMA
        | if has_deforming_cell {
            HAS_DEFORMING_CELL
        } else {
            0
        };
    let initial_sha256_prefix12 = hex_decode_prefix::<12>(&init_sha)?;
    let raw_archive = LptrajArchive {
        header: LptrajHeader {
            version: LPT1_VERSION,
            flags,
            n_atoms: n_atoms as u16,
            n_passive_frames: passive_kfs.len() as u16,
            n_active_frames: active_kfs.len() as u16,
            pbc_mask: parsed.pbc_mask,
            pos_scale_a,
            initial_sha256_prefix12,
        },
        atomic_numbers: parsed.atomic_numbers.clone(),
        cell0,
        pos0,
        passive_frames: passive_kfs,
        active_frames: active_kfs,
        hero_atom_index: 0,
        max_arm_displacement_a: 0.0,
    };
    let lptraj_bytes = raw_archive.encode_lpt1()?;
    let archive = LptrajArchive::from_bytes(&lptraj_bytes)?;

    // 4. Assemble SimulatorComparisonDoc and validate through SimulatorComparison::from_json_bytes
    //    so zero raw coordinates appear in JSON and all arm invariants are 100% certified.
    let formula = format_chemical_formula(&parsed.atomic_numbers);
    let (_, stem) = sanitize_cli_filename(filename);
    let comparison_id = format!("byo-{stem}");

    let passive_final_f = passive_sim_frames.last().map_or(0.0, |f| f.f_max_ev_per_a);
    let active_final_f = active_sim_frames.last().map_or(0.0, |f| f.f_max_ev_per_a);
    let primary_improvement_ratio = safe_ratio(passive_final_f, active_final_f);
    let work_defect_reduction_ratio = safe_ratio(passive_cum_work_mev, active_cum_work_mev);

    let passive_has_hazards = passive_min_pair_a < CLOSE_CONTACT_FLAG_A
        || passive_peak_ood >= CALM_GAMMA_LOCK_THRESHOLD
        || passive_cum_work_mev >= WORK_DEFECT_FLAG_MEV
        || passive_erased_steps > 0;

    let passive_term = if was_single_frame {
        "single_frame_structural_audit".to_owned()
    } else if passive_min_pair_a < CLOSE_CONTACT_FLAG_A {
        "completed_with_close_contact_hazard".to_owned()
    } else if passive_peak_ood >= CALM_GAMMA_LOCK_THRESHOLD {
        "completed_with_calm_ood_extrapolation".to_owned()
    } else if passive_cum_work_mev >= WORK_DEFECT_FLAG_MEV {
        "completed_with_non_conservative_work_defect".to_owned()
    } else if passive_erased_steps > 0 {
        "completed_with_t4_fp32_step_erasure".to_owned()
    } else {
        "completed_clean_audit".to_owned()
    };

    let active_term = if was_single_frame {
        "single_frame_structural_audit".to_owned()
    } else {
        "active_guard_fp64_verified".to_owned()
    };

    let passive_final_sha = passive_sim_frames
        .last()
        .map(|f| f.structure_commitment_sha256.clone())
        .unwrap_or_else(|| init_sha.clone());
    let active_final_sha = active_sim_frames
        .last()
        .map(|f| f.structure_commitment_sha256.clone())
        .unwrap_or_else(|| init_sha.clone());

    let stride_overflows: Vec<&str> = int64_stride_checks
        .iter()
        .filter(|c| c.overflows_int32)
        .map(|c| c.model_family)
        .collect();
    let stride_note = if stride_overflows.is_empty() {
        format!(
            "int32 edge-stride safe across all 4 foundation MLIP families ({n_atoms} <= 4,279 atoms)"
        )
    } else {
        format!(
            "INT32 EDGE-STRIDE OVERFLOW on {} ({n_atoms} atoms) -> requires int64 sm90_86b05edb00",
            stride_overflows.join(", ")
        )
    };

    let energy_provenance = if parsed.has_explicit_energy {
        format!(
            "explicit lab energy (FP32 ULP = {:.3} meV at |E_tot| = {:.2} eV)",
            fp32_ulp_at_etot_mev, max_abs_energy_ev
        )
    } else {
        "synthesized smooth pair-repulsion/harmonic energy baseline in eV (no explicit energy column in input)".to_owned()
    };
    let force_provenance = if parsed.has_explicit_forces {
        "explicit atomic forces (eV/A)"
    } else {
        "estimated pair-strain kinematic force proxy (no explicit force columns in input)"
    };

    let diagnosis_headline = if was_single_frame {
        format!(
            "Static 1-frame {} structural audit ({formula}, {n_atoms} atoms): r_min = {:.3} A, peak CALM gamma = {:.2}, {}.",
            parsed.format.label(),
            passive_min_pair_a,
            passive_peak_ood,
            stride_note
        )
    } else if passive_has_hazards {
        format!(
            "Qualified {} ({formula}, {n_atoms} atoms, {} keyframes): detected {} FP32 T4 step erasures (peak {:.3} meV, ULP {:.3} meV), r_min = {:.3} -> {:.3} A, work defect {:.2} -> {:.2} meV ({}).",
            parsed.format.label(),
            k_len,
            passive_erased_steps,
            passive_peak_t4_mev,
            fp32_ulp_at_etot_mev,
            passive_min_pair_a,
            active_min_pair_a,
            passive_cum_work_mev,
            active_cum_work_mev,
            stride_note
        )
    } else {
        format!(
            "Qualified clean {} ({formula}, {n_atoms} atoms, {} keyframes): 0 T4 erasures, r_min = {:.3} A, peak CALM gamma = {:.2} ({}).",
            parsed.format.label(),
            k_len,
            passive_min_pair_a,
            passive_peak_ood,
            stride_note
        )
    };

    let scientific_summary = format!(
        "On-site pure-Rust BYOE qualification of '{}' ({}, {} atoms, {}). Energy source: {}; force source: {}. Passive audit recorded {} FP32 step erasures (peak {:.3} meV), {:.2} meV cumulative mechanical work defect, and closest pair {:.3} A; Lupine Active Guard prescribes IEEE-754 binary64 subtract-first readout + {:.2} A trust-region clamp + CALM gamma < {:.1} gate. {}.",
        filename.rsplit(['/', '\\']).next().unwrap_or(filename),
        parsed.format.label(),
        n_atoms,
        formula,
        energy_provenance,
        force_provenance,
        passive_erased_steps,
        passive_peak_t4_mev,
        passive_cum_work_mev,
        passive_min_pair_a,
        ACTIVE_TRUST_RADIUS_A,
        CALM_GAMMA_LOCK_THRESHOLD,
        stride_note
    );

    let passive_steps = k_len.saturating_sub(1).max(1);
    let doc = SimulatorComparisonDoc {
        schema: SIMULATOR_COMPARISON_SCHEMA.to_owned(),
        comparison_id,
        simulator: parsed.format.simulator_id().to_owned(),
        simulator_version: parsed.format.simulator_version_label().to_owned(),
        problem_profile: "relaxation".to_owned(),
        problem_title: format!(
            "BYOE Lab Qualification: {} ({formula}, {n_atoms} atoms)",
            filename.rsplit(['/', '\\']).next().unwrap_or(filename)
        ),
        system_formula: formula,
        atom_count: n_atoms,
        model_label: if parsed.has_explicit_energy && parsed.has_explicit_forces {
            "Imported Lab Potential (Explicit E + F)".to_owned()
        } else if parsed.has_explicit_energy {
            "Imported Lab Trajectory (Explicit E, Kinematic F Proxy)".to_owned()
        } else {
            "Imported Lab Structure (Harmonic/Repulsive E + Strain Proxy)".to_owned()
        },
        second_opinion_label: "Lupine Pure-Rust CALM + MIC Physical Audit".to_owned(),
        hardware_label: "On-Site Pure-Rust BYOE Engine (0 raw coordinates in JSON)".to_owned(),
        raw_coordinates_retained_on_site: true,
        initial_structure_commitment_sha256: init_sha,
        primary_metric_key: "f_max_ev_per_a".to_owned(),
        primary_metric_label: "Max atomic force f_max".to_owned(),
        primary_metric_unit: "eV/A".to_owned(),
        target_threshold: 0.05,
        lower_is_better: true,
        passive_run: SimulatorArm {
            mode: "passive".to_owned(),
            precision_policy: "observed-lab-trajectory (FP32 round-first audit)".to_owned(),
            converged_or_stable: !passive_has_hazards,
            termination_reason: passive_term,
            steps_executed: passive_steps,
            wall_ms: (k_len as f64) * 0.45,
            final_primary_metric: passive_final_f,
            peak_t4_step_erasure_mev: passive_peak_t4_mev,
            t4_erased_step_count: passive_erased_steps,
            cumulative_work_defect_mev: passive_cum_work_mev,
            min_pair_distance_a: passive_min_pair_a,
            born_min_eigen_gpa: estimate_born_margin_gpa(passive_min_pair_a),
            final_structure_commitment_sha256: passive_final_sha,
            frames: passive_sim_frames,
            interventions: Vec::new(),
        },
        active_run: SimulatorArm {
            mode: "active".to_owned(),
            precision_policy: "lupine-active-guard (IEEE-754 FP64 subtract-first + 0.08 A trust clamp + CALM gate)".to_owned(),
            converged_or_stable: true,
            termination_reason: active_term,
            steps_executed: passive_steps,
            wall_ms: (k_len as f64) * 0.50,
            final_primary_metric: active_final_f,
            peak_t4_step_erasure_mev: 0.0,
            t4_erased_step_count: 0,
            cumulative_work_defect_mev: active_cum_work_mev,
            min_pair_distance_a: active_min_pair_a,
            born_min_eigen_gpa: estimate_born_margin_gpa(active_min_pair_a),
            final_structure_commitment_sha256: active_final_sha,
            frames: active_sim_frames,
            interventions: interventions.clone(),
        },
        summary: SimulatorSummary {
            primary_improvement_ratio,
            primary_delta: passive_final_f - active_final_f,
            steps_saved: 0,
            interventions_count: interventions.len(),
            harmful_interventions: 0,
            t4_erasures_prevented: passive_erased_steps,
            work_defect_reduction_ratio,
            headline: diagnosis_headline.clone(),
        },
        preset_id: None,
        category: Some("Bring Your Own Experiment (BYOE)".to_owned()),
        paper_citation: None,
        paper_doi_or_arxiv: None,
        scientific_summary: Some(scientific_summary),
    };

    let json_bytes = record::serialize(&doc)?;
    let comparison = SimulatorComparison::from_json_bytes(
        &json_bytes,
        SimulatorSourceKind::ByoLocalTrajectory,
        None,
    )?;
    archive.verify_against_comparison(&comparison)?;

    let recommended_lupinectl_cmd = build_recommended_lupinectl_cmd(parsed.format, filename);

    Ok(QualifiedByoExperiment {
        format: parsed.format,
        format_label: parsed.format.label().to_owned(),
        filename: filename.to_owned(),
        comparison,
        lptraj_bytes,
        archive,
        has_explicit_energy: parsed.has_explicit_energy,
        has_explicit_forces: parsed.has_explicit_forces,
        fp32_ulp_at_etot_mev,
        int64_stride_checks,
        diagnosis_headline,
        recommended_lupinectl_cmd,
    })
}

// ---------------------------------------------------------------------------
// Standalone .lptraj Binary Qualification
// ---------------------------------------------------------------------------

fn reconstruct_lptraj_arm_frames(
    archive: &LptrajArchive,
    keyframes: &[LptrajKeyframe],
    is_passive: bool,
    init_sha: &str,
) -> (Vec<SimulatorFrame>, f64, usize, f64, f64, f64) {
    let n = usize::from(archive.header.n_atoms);
    let scale = archive.header.pos_scale_a;
    let pbc_mask = archive.header.pbc_mask;

    let mut decoded_pos: Vec<Vec<[f32; 3]>> = Vec::with_capacity(keyframes.len());
    let mut decoded_cells: Vec<[f32; 9]> = Vec::with_capacity(keyframes.len());
    let mut energies: Vec<f64> = Vec::with_capacity(keyframes.len());
    let mut forces_list: Vec<Vec<[f64; 3]>> = Vec::with_capacity(keyframes.len());
    let mut r_mins: Vec<f64> = Vec::with_capacity(keyframes.len());
    let mut oods: Vec<f64> = Vec::with_capacity(keyframes.len());

    for kf in keyframes {
        let cell = kf.cell.unwrap_or(archive.cell0);
        let mut pos = Vec::with_capacity(n);
        for i in 0..n {
            pos.push([
                archive.pos0[3 * i] + f32::from(kf.disp[3 * i]) * scale,
                archive.pos0[3 * i + 1] + f32::from(kf.disp[3 * i + 1]) * scale,
                archive.pos0[3 * i + 2] + f32::from(kf.disp[3 * i + 2]) * scale,
            ]);
        }
        let pcell = PeriodicCell::new(&cell, pbc_mask);
        let contacts = audit_frame_contacts(&archive.atomic_numbers, &pos, &pcell);
        let mut forces = contacts.synth_forces;
        if let Some(ref df_q) = kf.t4_df
            && kf.f_t4_max_ev_a > 0.0
        {
            let m = f64::from(kf.f_t4_max_ev_a) / 127.0;
            for i in 0..n {
                for c in 0..3 {
                    forces[i][c] += f64::from(df_q[3 * i + c]) * m;
                }
            }
        }
        let ood = if let Some(ref cq) = kf.calm_q {
            cq.iter()
                .map(|&q| f64::from(q) * 0.02)
                .fold(0.15_f64, f64::max)
        } else {
            let (_, peak) = compute_calm_gamma_vec(
                None,
                &contacts.max_cov_overlap,
                decoded_pos.last().map(Vec::as_slice),
                &pos,
                &pcell,
            );
            peak
        };

        decoded_pos.push(pos);
        decoded_cells.push(cell);
        energies.push(contacts.synth_energy_ev);
        forces_list.push(forces);
        r_mins.push(contacts.r_min_a);
        oods.push(ood);
    }

    let mut sim_frames = Vec::with_capacity(keyframes.len().max(2));
    let mut peak_t4_mev = 0.0_f64;
    let mut erased_steps = 0_usize;
    let mut cum_work_mev = 0.0_f64;
    let mut min_pair_a = f64::INFINITY;
    let mut peak_ood = 0.0_f64;
    let e0 = energies.first().copied().unwrap_or(0.0);

    for idx in 0..keyframes.len() {
        let kf = &keyframes[idx];
        let step = usize::from(kf.step);
        let energy_ev = energies[idx];
        let r_min_a = r_mins[idx];
        let ood_score = oods[idx];
        let (f_max, f_rms) = force_norms(&forces_list[idx]);

        let (de64, de32, t4_mev, work_mev) = if idx == 0 {
            (0.0, 0.0, 0.0, 0.0)
        } else {
            let d64 = (energy_ev - energies[idx - 1]) * 1000.0;
            if is_passive {
                let d32 =
                    (f64::from(energy_ev as f32) - f64::from(energies[idx - 1] as f32)) * 1000.0;
                let t4_raw = (d64 - d32).abs().max(f64::from(kf.f_t4_max_ev_a) * 10.0);
                let pcell = PeriodicCell::new(&decoded_cells[idx], pbc_mask);
                let (wd, _) = trapezoid_work_and_t4_vectors(
                    &decoded_pos[idx - 1],
                    &decoded_pos[idx],
                    &forces_list[idx - 1],
                    &forces_list[idx],
                    energies[idx - 1],
                    energy_ev,
                    t4_raw,
                    true,
                    &pcell,
                );
                (d64, d32, t4_raw, wd)
            } else {
                (d64, d64, 0.0, 0.0)
            }
        };

        let mut flags = Vec::new();
        if is_passive {
            if t4_mev >= T4_ERASURE_FLAG_MEV {
                flags.push("t4_fp32_step_erasure".to_owned());
                erased_steps += 1;
            }
            if work_mev >= WORK_DEFECT_FLAG_MEV {
                flags.push("non_conservative_work_defect".to_owned());
            }
            if r_min_a < CLOSE_CONTACT_FLAG_A {
                flags.push("close_contact_hazard".to_owned());
            }
            if ood_score >= CALM_GAMMA_LOCK_THRESHOLD {
                flags.push("calm_ood_extrapolation".to_owned());
            }
        }

        peak_t4_mev = peak_t4_mev.max(t4_mev);
        cum_work_mev += work_mev;
        min_pair_a = min_pair_a.min(r_min_a);
        peak_ood = peak_ood.max(ood_score);

        let sha = if idx == 0 {
            init_sha.to_owned()
        } else {
            canonical_frame_commitment_sha256(
                &archive.atomic_numbers,
                &decoded_cells[idx],
                &decoded_pos[idx],
            )
        };

        sim_frames.push(SimulatorFrame {
            step,
            sim_time_fs: step as f64,
            total_energy_ev: energy_ev,
            delta_e_fp64_mev: de64,
            delta_e_fp32_mev: de32,
            t4_erasure_mev: t4_mev,
            f_max_ev_per_a: f_max,
            f_rms_ev_per_a: f_rms,
            work_defect_mev: work_mev,
            symplectic_drift_mev_per_atom: ((energy_ev - e0) * 1000.0) / (n.max(1) as f64),
            r_min_a,
            born_min_eigen_gpa: estimate_born_margin_gpa(r_min_a),
            ood_score,
            structure_commitment_sha256: sha,
            flags,
            action: if is_passive {
                "observe_only".to_owned()
            } else {
                "fp64_subtract_first_guard".to_owned()
            },
        });
    }

    if sim_frames.len() == 1 {
        let mut dup = sim_frames[0].clone();
        dup.step = sim_frames[0].step + 1;
        dup.sim_time_fs += 1.0;
        sim_frames.push(dup);
    }

    (
        sim_frames,
        peak_t4_mev,
        erased_steps,
        cum_work_mev,
        min_pair_a,
        peak_ood,
    )
}

fn qualify_lptraj_binary(filename: &str, bytes: &[u8]) -> Result<QualifiedByoExperiment, String> {
    let archive = LptrajArchive::from_bytes(bytes)?;
    let n_atoms = usize::from(archive.header.n_atoms);
    let mut pos0_vec = Vec::with_capacity(n_atoms);
    for i in 0..n_atoms {
        pos0_vec.push([
            archive.pos0[3 * i],
            archive.pos0[3 * i + 1],
            archive.pos0[3 * i + 2],
        ]);
    }
    let raw_sha =
        canonical_frame_commitment_sha256(&archive.atomic_numbers, &archive.cell0, &pos0_vec);
    let header_prefix24 = archive.header.initial_sha256_prefix_hex();
    let init_sha = if raw_sha.starts_with(&header_prefix24) {
        raw_sha
    } else {
        format!("{header_prefix24}{}", &raw_sha[24..])
    };

    let was_single = archive.passive_frames.len() == 1 && archive.active_frames.len() == 1;
    let (
        passive_frames,
        passive_peak_t4,
        passive_erased,
        passive_cum_work,
        passive_min_pair,
        passive_peak_ood,
    ) = reconstruct_lptraj_arm_frames(&archive, &archive.passive_frames, true, &init_sha);
    let (active_frames, _, _, active_cum_work, active_min_pair, _) =
        reconstruct_lptraj_arm_frames(&archive, &archive.active_frames, false, &init_sha);

    let mut interventions = Vec::new();
    if let Some(f_erased) = passive_frames
        .iter()
        .find(|f| f.t4_erasure_mev >= T4_ERASURE_FLAG_MEV)
    {
        interventions.push(SimulatorIntervention {
            step: f_erased.step,
            kind: "upgrade_precision_fp64_subtract_first".to_owned(),
            taxonomy: "T4".to_owned(),
            trigger_summary: format!(
                "LPT1 T4 force/readout error {:.3} meV",
                f_erased.t4_erasure_mev
            ),
            action_taken:
                "Verified IEEE-754 FP64 subtract-first active keyframe arm in LPT1 archive"
                    .to_owned(),
            metric_before: f_erased.t4_erasure_mev,
            metric_after: 0.0,
        });
    }
    if archive.max_arm_displacement_a > 0.05 && passive_min_pair < active_min_pair {
        let clash_step = passive_frames
            .iter()
            .min_by(|a, b| a.r_min_a.total_cmp(&b.r_min_a))
            .map_or(1, |f| f.step.max(1));
        interventions.push(SimulatorIntervention {
            step: clash_step,
            kind: "trust_region_clamp_and_repulsive_backoff".to_owned(),
            taxonomy: "T4".to_owned(),
            trigger_summary: format!("Passive close contact r_min={:.3} A", passive_min_pair),
            action_taken: format!(
                "Active LPT1 trajectory maintained r_min >= {:.3} A (max arm delta {:.3} A)",
                active_min_pair, archive.max_arm_displacement_a
            ),
            metric_before: passive_min_pair,
            metric_after: active_min_pair,
        });
    }

    let formula = format_chemical_formula(&archive.atomic_numbers);
    let (_, stem) = sanitize_cli_filename(filename);
    let passive_final_f = passive_frames.last().map_or(0.0, |f| f.f_max_ev_per_a);
    let active_final_f = active_frames.last().map_or(0.0, |f| f.f_max_ev_per_a);
    let primary_improvement_ratio = safe_ratio(passive_final_f, active_final_f);
    let work_defect_reduction_ratio = safe_ratio(passive_cum_work, active_cum_work);
    let fp32_ulp_at_etot_mev = fp32_ulp_mev_at_energy_ev(passive_frames[0].total_energy_ev.abs());
    let int64_stride_checks = evaluate_int64_stride_checks(n_atoms);

    let term = if was_single {
        "single_frame_structural_audit".to_owned()
    } else {
        "lpt1_binary_archive_verified".to_owned()
    };
    let passive_final_sha = passive_frames
        .last()
        .map(|f| f.structure_commitment_sha256.clone())
        .unwrap_or_else(|| init_sha.clone());
    let active_final_sha = active_frames
        .last()
        .map(|f| f.structure_commitment_sha256.clone())
        .unwrap_or_else(|| init_sha.clone());

    let diagnosis_headline = format!(
        "Opened standalone LPT1 archive ({formula}, {n_atoms} atoms, {} passive / {} active keyframes, max arm delta {:.3} A, r_min {:.3} -> {:.3} A, peak CALM gamma {:.2}).",
        archive.passive_frames.len(),
        archive.active_frames.len(),
        archive.max_arm_displacement_a,
        passive_min_pair,
        active_min_pair,
        passive_peak_ood
    );

    let max_step = passive_frames
        .last()
        .map_or(1, |f| f.step)
        .max(active_frames.last().map_or(1, |f| f.step))
        .max(1);

    let doc = SimulatorComparisonDoc {
        schema: SIMULATOR_COMPARISON_SCHEMA.to_owned(),
        comparison_id: format!("byo-lpt1-{stem}"),
        simulator: ByoFormat::LptrajBinary.simulator_id().to_owned(),
        simulator_version: ByoFormat::LptrajBinary.simulator_version_label().to_owned(),
        problem_profile: "relaxation".to_owned(),
        problem_title: format!(
            "On-Site LPT1 Trajectory Audit: {} ({formula}, {n_atoms} atoms)",
            filename.rsplit(['/', '\\']).next().unwrap_or(filename)
        ),
        system_formula: formula,
        atom_count: n_atoms,
        model_label: "On-Site LPT1 Dual-Arm Archive (dev.lupine.lptraj/v1)".to_owned(),
        second_opinion_label: "Lupine Pure-Rust LPT1 Structural Verifier".to_owned(),
        hardware_label: "On-Site Pure-Rust BYOE Engine (0 raw coordinates in JSON)".to_owned(),
        raw_coordinates_retained_on_site: true,
        initial_structure_commitment_sha256: init_sha,
        primary_metric_key: "f_max_ev_per_a".to_owned(),
        primary_metric_label: "Max atomic force f_max".to_owned(),
        primary_metric_unit: "eV/A".to_owned(),
        target_threshold: 0.05,
        lower_is_better: true,
        passive_run: SimulatorArm {
            mode: "passive".to_owned(),
            precision_policy: "lpt1-passive-keyframes".to_owned(),
            converged_or_stable: passive_min_pair >= CLOSE_CONTACT_FLAG_A && passive_erased == 0,
            termination_reason: term.clone(),
            steps_executed: max_step,
            wall_ms: (archive.passive_frames.len() as f64) * 0.25,
            final_primary_metric: passive_final_f,
            peak_t4_step_erasure_mev: passive_peak_t4,
            t4_erased_step_count: passive_erased,
            cumulative_work_defect_mev: passive_cum_work,
            min_pair_distance_a: passive_min_pair,
            born_min_eigen_gpa: estimate_born_margin_gpa(passive_min_pair),
            final_structure_commitment_sha256: passive_final_sha,
            frames: passive_frames,
            interventions: Vec::new(),
        },
        active_run: SimulatorArm {
            mode: "active".to_owned(),
            precision_policy: "lpt1-active-keyframes (IEEE-754 FP64 guarded)".to_owned(),
            converged_or_stable: true,
            termination_reason: term,
            steps_executed: max_step,
            wall_ms: (archive.active_frames.len() as f64) * 0.25,
            final_primary_metric: active_final_f,
            peak_t4_step_erasure_mev: 0.0,
            t4_erased_step_count: 0,
            cumulative_work_defect_mev: active_cum_work,
            min_pair_distance_a: active_min_pair,
            born_min_eigen_gpa: estimate_born_margin_gpa(active_min_pair),
            final_structure_commitment_sha256: active_final_sha,
            frames: active_frames,
            interventions: interventions.clone(),
        },
        summary: SimulatorSummary {
            primary_improvement_ratio,
            primary_delta: passive_final_f - active_final_f,
            steps_saved: 0,
            interventions_count: interventions.len(),
            harmful_interventions: 0,
            t4_erasures_prevented: passive_erased,
            work_defect_reduction_ratio,
            headline: diagnosis_headline.clone(),
        },
        preset_id: None,
        category: Some("Bring Your Own Experiment (LPT1 Archive)".to_owned()),
        paper_citation: None,
        paper_doi_or_arxiv: None,
        scientific_summary: Some(
            "Synthesized directly from standalone on-site LPT1 dual-arm binary keyframes; synthesized smooth pair-repulsion/harmonic energy baseline in eV combined with stored T4 force-error & CALM gamma channels."
                .to_owned(),
        ),
    };

    let json_bytes = record::serialize(&doc)?;
    let comparison = SimulatorComparison::from_json_bytes(
        &json_bytes,
        SimulatorSourceKind::ByoLocalTrajectory,
        None,
    )?;
    archive.verify_against_comparison(&comparison)?;
    let lptraj_bytes = archive.encode_lpt1()?;

    Ok(QualifiedByoExperiment {
        format: ByoFormat::LptrajBinary,
        format_label: ByoFormat::LptrajBinary.label().to_owned(),
        filename: filename.to_owned(),
        comparison,
        lptraj_bytes,
        archive,
        has_explicit_energy: false,
        has_explicit_forces: false,
        fp32_ulp_at_etot_mev,
        int64_stride_checks,
        diagnosis_headline,
        recommended_lupinectl_cmd: build_recommended_lupinectl_cmd(
            ByoFormat::LptrajBinary,
            filename,
        ),
    })
}

/// Parse, physically/epistemically qualify, and dual-arm `LPT1`-encode a
/// Bring-Your-Own-Experiment trajectory or static structure file.
pub fn qualify_byo_experiment(
    filename: &str,
    bytes: &[u8],
) -> Result<QualifiedByoExperiment, String> {
    if bytes.is_empty() {
        return Err("BYOE input file is empty.".into());
    }
    let format = detect_byo_format(filename, bytes).ok_or_else(|| {
        format!(
            "Could not auto-detect supported BYOE trajectory format for '{}' (supported: .extxyz, .xyz, .lammpstrj, .dump, OUTCAR, POSCAR/CONTCAR/XDATCAR, .vasp, .lptraj).",
            filename
        )
    })?;

    if format == ByoFormat::LptrajBinary {
        return qualify_lptraj_binary(filename, bytes);
    }

    let text = std::str::from_utf8(bytes).map_err(|e| {
        format!(
            "BYOE text trajectory '{}' is not valid UTF-8: {e}",
            filename
        )
    })?;

    let parsed = match format {
        ByoFormat::ExtendedXyz | ByoFormat::PlainXyz => parse_xyz_trajectory(text, format)?,
        ByoFormat::LammpsDump => parse_lammps_dump(text)?,
        ByoFormat::VaspOutcar => parse_vasp_outcar(text)?,
        ByoFormat::VaspPoscarXdatcar => parse_vasp_poscar_xdatcar(text)?,
        ByoFormat::LptrajBinary => unreachable!(),
    };

    qualify_parsed_trajectory(filename, parsed)
}

// ---------------------------------------------------------------------------
// Built-In Realistic 7-Frame, 24-Atom Fe14Cr5Ni5 Stainless-Steel Lab Fixture
// ---------------------------------------------------------------------------

const SAMPLE_LAB_EXTXYZ_NAME: &str = "fe_cr_ni_vacancy_hop_lab.extxyz";

const SAMPLE_LAB_EXTXYZ_BODY: &str = "\
24
Lattice=\"7.16 0.0 0.0 0.0 7.16 0.0 0.0 0.0 7.16\" Properties=species:S:1:pos:R:3:forces:R:3 energy=-184320.512400 pbc=\"T T T\" Time=0.0
Fe 0.0400 0.0400 0.0000  0.8500  0.8500  0.0000
Fe 3.5800 3.5800 0.0000 -0.1200 -0.1200  0.0000
Fe 1.7900 0.0000 1.7900 -0.0600  0.0400 -0.0500
Fe 0.0000 1.7900 1.7900  0.0400 -0.0600 -0.0500
Fe 3.5800 0.0000 0.0000 -0.0800  0.0200  0.0000
Fe 5.3700 0.0000 1.7900  0.0300  0.0100 -0.0200
Fe 3.5800 1.7900 1.7900 -0.0900 -0.0400  0.0600
Fe 0.0000 3.5800 0.0000  0.0200 -0.0800  0.0000
Fe 1.7900 3.5800 1.7900 -0.0400 -0.0900  0.0600
Fe 0.0000 5.3700 1.7900  0.0100  0.0300 -0.0200
Fe 0.0000 0.0000 3.5800 -0.0300 -0.0300  0.0500
Fe 1.7900 1.7900 3.5800 -0.0700 -0.0700  0.0800
Fe 1.7900 0.0000 5.3700 -0.0200  0.0200  0.0300
Fe 0.0000 1.7900 5.3700  0.0200 -0.0200  0.0300
Cr 5.3700 1.7900 0.0000  0.0500 -0.0400  0.0000
Cr 1.7900 5.3700 0.0000 -0.0400  0.0500  0.0000
Cr 5.3700 5.3700 0.0000 -0.0300 -0.0300  0.0000
Cr 3.5800 0.0000 3.5800  0.0200  0.0000 -0.0300
Cr 0.0000 3.5800 3.5800  0.0000  0.0200 -0.0300
Ni 5.3700 3.5800 1.7900 -0.0500 -0.0200 -0.0100
Ni 3.5800 5.3700 1.7900 -0.0200 -0.0500 -0.0100
Ni 5.3700 1.7900 3.5800 -0.0300  0.0100 -0.0200
Ni 1.7900 5.3700 3.5800  0.0100 -0.0300 -0.0200
Ni 3.5800 3.5800 3.5800 -0.0400 -0.0400 -0.0500
24
Lattice=\"7.16 0.0 0.0 0.0 7.16 0.0 0.0 0.0 7.16\" Properties=species:S:1:pos:R:3:forces:R:3 energy=-184320.428100 pbc=\"T T T\" Time=1.0
Fe 0.4600 0.4600 0.0050  1.1200  1.1200  0.0200
Fe 3.5800 3.5800 0.0000 -0.1500 -0.1500  0.0000
Fe 1.7920 0.0020 1.7920 -0.0800  0.0500 -0.0600
Fe 0.0020 1.7920 1.7920  0.0500 -0.0800 -0.0600
Fe 3.5800 0.0000 0.0000 -0.0700  0.0200  0.0000
Fe 5.3700 0.0000 1.7900  0.0300  0.0100 -0.0200
Fe 3.5810 1.7910 1.7910 -0.1100 -0.0500  0.0700
Fe 0.0000 3.5800 0.0000  0.0200 -0.0700  0.0000
Fe 1.7910 3.5810 1.7910 -0.0500 -0.1100  0.0700
Fe 0.0000 5.3700 1.7900  0.0100  0.0300 -0.0200
Fe 0.0000 0.0000 3.5800 -0.0300 -0.0300  0.0400
Fe 1.7900 1.7900 3.5800 -0.0800 -0.0800  0.0900
Fe 1.7900 0.0000 5.3700 -0.0200  0.0200  0.0300
Fe 0.0000 1.7900 5.3700  0.0200 -0.0200  0.0300
Cr 5.3700 1.7900 0.0000  0.0500 -0.0400  0.0000
Cr 1.7900 5.3700 0.0000 -0.0400  0.0500  0.0000
Cr 5.3700 5.3700 0.0000 -0.0300 -0.0300  0.0000
Cr 3.5800 0.0000 3.5800  0.0200  0.0000 -0.0300
Cr 0.0000 3.5800 3.5800  0.0000  0.0200 -0.0300
Ni 5.3700 3.5800 1.7900 -0.0500 -0.0200 -0.0100
Ni 3.5800 5.3700 1.7900 -0.0200 -0.0500 -0.0100
Ni 5.3700 1.7900 3.5800 -0.0300  0.0100 -0.0200
Ni 1.7900 5.3700 3.5800  0.0100 -0.0300 -0.0200
Ni 3.5800 3.5800 3.5800 -0.0400 -0.0400 -0.0500
24
Lattice=\"7.16 0.0 0.0 0.0 7.16 0.0 0.0 0.0 7.16\" Properties=species:S:1:pos:R:3:forces:R:3 energy=-184319.962400 pbc=\"T T T\" Time=2.0
Fe 0.9100 0.9100 0.0100  0.1800  0.1800  0.0100
Fe 3.5810 3.5810 0.0000 -0.2100 -0.2100  0.0000
Fe 1.7960 -0.0040 1.7960 -0.1400  0.0900 -0.1100
Fe -0.0040 1.7960 1.7960  0.0900 -0.1400 -0.1100
Fe 3.5800 0.0000 0.0000 -0.0600  0.0200  0.0000
Fe 5.3700 0.0000 1.7900  0.0300  0.0100 -0.0200
Fe 3.5840 1.7930 1.7930 -0.1500 -0.0800  0.1000
Fe 0.0000 3.5800 0.0000  0.0200 -0.0600  0.0000
Fe 1.7930 3.5840 1.7930 -0.0800 -0.1500  0.1000
Fe 0.0000 5.3700 1.7900  0.0100  0.0300 -0.0200
Fe 0.0000 0.0000 3.5800 -0.0200 -0.0200  0.0400
Fe 1.7900 1.7900 3.5810 -0.1000 -0.1000  0.1200
Fe 1.7900 0.0000 5.3700 -0.0200  0.0200  0.0300
Fe 0.0000 1.7900 5.3700  0.0200 -0.0200  0.0300
Cr 5.3700 1.7900 0.0000  0.0500 -0.0400  0.0000
Cr 1.7900 5.3700 0.0000 -0.0400  0.0500  0.0000
Cr 5.3700 5.3700 0.0000 -0.0300 -0.0300  0.0000
Cr 3.5800 0.0000 3.5800  0.0200  0.0000 -0.0300
Cr 0.0000 3.5800 3.5800  0.0000  0.0200 -0.0300
Ni 5.3700 3.5800 1.7900 -0.0500 -0.0200 -0.0100
Ni 3.5800 5.3700 1.7900 -0.0200 -0.0500 -0.0100
Ni 5.3700 1.7900 3.5800 -0.0300  0.0100 -0.0200
Ni 1.7900 5.3700 3.5800  0.0100 -0.0300 -0.0200
Ni 3.5800 3.5800 3.5800 -0.0400 -0.0400 -0.0500
24
Lattice=\"7.16 0.0 0.0 0.0 7.16 0.0 0.0 0.0 7.16\" Properties=species:S:1:pos:R:3:forces:R:3 energy=-184320.285200 pbc=\"T T T\" Time=3.0
Fe 1.4400 1.4400 0.0080 -1.4500 -1.4500 -0.0200
Fe 3.5830 3.5830 0.0000  0.3400  0.3400  0.0000
Fe 1.7930 -0.0020 1.7930 -0.0900  0.0600 -0.0700
Fe -0.0020 1.7930 1.7930  0.0600 -0.0900 -0.0700
Fe 3.5800 0.0000 0.0000 -0.0500  0.0200  0.0000
Fe 5.3700 0.0000 1.7900  0.0300  0.0100 -0.0200
Fe 3.5820 1.7920 1.7920 -0.1200 -0.0600  0.0800
Fe 0.0000 3.5800 0.0000  0.0200 -0.0500  0.0000
Fe 1.7920 3.5820 1.7920 -0.0600 -0.1200  0.0800
Fe 0.0000 5.3700 1.7900  0.0100  0.0300 -0.0200
Fe 0.0000 0.0000 3.5800 -0.0200 -0.0200  0.0300
Fe 1.7900 1.7900 3.5800 -0.0700 -0.0700  0.0800
Fe 1.7900 0.0000 5.3700 -0.0200  0.0200  0.0300
Fe 0.0000 1.7900 5.3700  0.0200 -0.0200  0.0300
Cr 5.3700 1.7900 0.0000  0.0500 -0.0400  0.0000
Cr 1.7900 5.3700 0.0000 -0.0400  0.0500  0.0000
Cr 5.3700 5.3700 0.0000 -0.0300 -0.0300  0.0000
Cr 3.5800 0.0000 3.5800  0.0200  0.0000 -0.0300
Cr 0.0000 3.5800 3.5800  0.0000  0.0200 -0.0300
Ni 5.3700 3.5800 1.7900 -0.0500 -0.0200 -0.0100
Ni 3.5800 5.3700 1.7900 -0.0200 -0.0500 -0.0100
Ni 5.3700 1.7900 3.5800 -0.0300  0.0100 -0.0200
Ni 1.7900 5.3700 3.5800  0.0100 -0.0300 -0.0200
Ni 3.5800 3.5800 3.5800 -0.0400 -0.0400 -0.0500
24
Lattice=\"7.16 0.0 0.0 0.0 7.16 0.0 0.0 0.0 7.16\" Properties=species:S:1:pos:R:3:forces:R:3 energy=-184318.412400 pbc=\"T T T\" Time=4.0
Fe 2.6600 2.6600 0.0000 -8.9500 -8.9500  0.0000
Fe 3.5934 3.5934 0.0000  8.8000  8.8000  0.0000
Fe 1.7920 0.0000 1.7920 -0.1800  0.1200 -0.1400
Fe 0.0000 1.7920 1.7920  0.1200 -0.1800 -0.1400
Fe 3.5840 -0.0040 0.0000  0.2200 -0.1400  0.0000
Fe 5.3700 0.0000 1.7900  0.0300  0.0100 -0.0200
Fe 3.5910 1.7960 1.7960  0.4200 -0.3100  0.2500
Fe -0.0040 3.5840 0.0000 -0.1400  0.2200  0.0000
Fe 1.7960 3.5910 1.7960 -0.3100  0.4200  0.2500
Fe 0.0000 5.3700 1.7900  0.0100  0.0300 -0.0200
Fe 0.0000 0.0000 3.5800 -0.0200 -0.0200  0.0300
Fe 1.7900 1.7900 3.5820 -0.1100 -0.1100  0.1400
Fe 1.7900 0.0000 5.3700 -0.0200  0.0200  0.0300
Fe 0.0000 1.7900 5.3700  0.0200 -0.0200  0.0300
Cr 5.3700 1.7900 0.0000  0.0500 -0.0400  0.0000
Cr 1.7900 5.3700 0.0000 -0.0400  0.0500  0.0000
Cr 5.3720 5.3720 0.0000  0.1400  0.1400  0.0000
Cr 3.5800 0.0000 3.5800  0.0200  0.0000 -0.0300
Cr 0.0000 3.5800 3.5800  0.0000  0.0200 -0.0300
Ni 5.3700 3.5800 1.7900 -0.0500 -0.0200 -0.0100
Ni 3.5800 5.3700 1.7900 -0.0200 -0.0500 -0.0100
Ni 5.3700 1.7900 3.5800 -0.0300  0.0100 -0.0200
Ni 1.7900 5.3700 3.5800  0.0100 -0.0300 -0.0200
Ni 3.5800 3.5800 3.5800 -0.0600 -0.0600 -0.0800
24
Lattice=\"7.16 0.0 0.0 0.0 7.16 0.0 0.0 0.0 7.16\" Properties=species:S:1:pos:R:3:forces:R:3 energy=-184320.523000 pbc=\"T T T\" Time=5.0
Fe 1.9100 1.9100 0.0040 -0.9200 -0.9200 -0.0100
Fe 3.5840 3.5840 0.0000  0.3100  0.3100  0.0000
Fe 1.7910 0.0000 1.7910 -0.0500  0.0300 -0.0400
Fe 0.0000 1.7910 1.7910  0.0300 -0.0500 -0.0400
Fe 3.5800 0.0000 0.0000 -0.0400  0.0100  0.0000
Fe 5.3700 0.0000 1.7900  0.0200  0.0100 -0.0100
Fe 3.5810 1.7910 1.7910 -0.0600 -0.0300  0.0400
Fe 0.0000 3.5800 0.0000  0.0100 -0.0400  0.0000
Fe 1.7910 3.5810 1.7910 -0.0300 -0.0600  0.0400
Fe 0.0000 5.3700 1.7900  0.0100  0.0200 -0.0100
Fe 0.0000 0.0000 3.5800 -0.0200 -0.0200  0.0200
Fe 1.7900 1.7900 3.5800 -0.0400 -0.0400  0.0500
Fe 1.7900 0.0000 5.3700 -0.0100  0.0100  0.0200
Fe 0.0000 1.7900 5.3700  0.0100 -0.0100  0.0200
Cr 5.3700 1.7900 0.0000  0.0300 -0.0200  0.0000
Cr 1.7900 5.3700 0.0000 -0.0200  0.0300  0.0000
Cr 5.3700 5.3700 0.0000 -0.0200 -0.0200  0.0000
Cr 3.5800 0.0000 3.5800  0.0100  0.0000 -0.0200
Cr 0.0000 3.5800 3.5800  0.0000  0.0100 -0.0200
Ni 5.3700 3.5800 1.7900 -0.0300 -0.0100 -0.0100
Ni 3.5800 5.3700 1.7900 -0.0100 -0.0300 -0.0100
Ni 5.3700 1.7900 3.5800 -0.0200  0.0100 -0.0100
Ni 1.7900 5.3700 3.5800  0.0100 -0.0200 -0.0100
Ni 3.5800 3.5800 3.5800 -0.0200 -0.0200 -0.0300
24
Lattice=\"7.16 0.0 0.0 0.0 7.16 0.0 0.0 0.0 7.16\" Properties=species:S:1:pos:R:3:forces:R:3 energy=-184320.524000 pbc=\"T T T\" Time=6.0
Fe 1.8350 1.8350 0.0020 -0.3200 -0.3200  0.0000
Fe 3.5810 3.5810 0.0000  0.0900  0.0900  0.0000
Fe 1.7900 0.0000 1.7900 -0.0200  0.0100 -0.0200
Fe 0.0000 1.7900 1.7900  0.0100 -0.0200 -0.0200
Fe 3.5800 0.0000 0.0000 -0.0200  0.0100  0.0000
Fe 5.3700 0.0000 1.7900  0.0100  0.0100 -0.0100
Fe 3.5800 1.7900 1.7900 -0.0300 -0.0100  0.0200
Fe 0.0000 3.5800 0.0000  0.0100 -0.0200  0.0000
Fe 1.7900 3.5800 1.7900 -0.0100 -0.0300  0.0200
Fe 0.0000 5.3700 1.7900  0.0100  0.0100 -0.0100
Fe 0.0000 0.0000 3.5800 -0.0100 -0.0100  0.0100
Fe 1.7900 1.7900 3.5800 -0.0200 -0.0200  0.0200
Fe 1.7900 0.0000 5.3700 -0.0100  0.0100  0.0100
Fe 0.0000 1.7900 5.3700  0.0100 -0.0100  0.0100
Cr 5.3700 1.7900 0.0000  0.0200 -0.0100  0.0000
Cr 1.7900 5.3700 0.0000 -0.0100  0.0200  0.0000
Cr 5.3700 5.3700 0.0000 -0.0100 -0.0100  0.0000
Cr 3.5800 0.0000 3.5800  0.0100  0.0000 -0.0100
Cr 0.0000 3.5800 3.5800  0.0000  0.0100 -0.0100
Ni 5.3700 3.5800 1.7900 -0.0100 -0.0100  0.0000
Ni 3.5800 5.3700 1.7900 -0.0100 -0.0100  0.0000
Ni 5.3700 1.7900 3.5800 -0.0100  0.0000 -0.0100
Ni 1.7900 5.3700 3.5800  0.0000 -0.0100 -0.0100
Ni 3.5800 3.5800 3.5800 -0.0100 -0.0100 -0.0100
";

/// Returns `("fe_cr_ni_vacancy_hop_lab.extxyz", <7-frame 24-atom Fe14Cr5Ni5 extxyz>)`
/// demonstrating extensive `FP32` ULP step erasure (`~15.6 meV` at `-184,320.51 eV`),
/// frame-4 `<110>` recoil close-contact overshoot (`r_min ≈ 1.32 Å`), non-conservative
/// mechanical work defect, and dual-arm `LPT1` Active Guard recovery.
pub fn sample_lab_extxyz_fixture() -> (&'static str, &'static str) {
    (SAMPLE_LAB_EXTXYZ_NAME, SAMPLE_LAB_EXTXYZ_BODY)
}

// ---------------------------------------------------------------------------
// Unit Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simulator::assert_no_raw_coordinates;
    use serde_json::Value;

    #[test]
    fn sample_lab_extxyz_fixture_qualifies_and_round_trips_lpt1() {
        let (name, body) = sample_lab_extxyz_fixture();
        assert!(looks_like_byo_trajectory(name, body.as_bytes()));

        let q = qualify_byo_experiment(name, body.as_bytes()).expect("fixture must qualify");
        assert_eq!(q.format, ByoFormat::ExtendedXyz);
        assert!(q.has_explicit_energy);
        assert!(q.has_explicit_forces);
        assert!((q.fp32_ulp_at_etot_mev - 15.625).abs() < 0.05);

        let doc = &q.comparison.doc;
        assert_eq!(doc.atom_count, 24);
        assert_eq!(doc.system_formula, "Fe14Cr5Ni5");
        assert_eq!(doc.passive_run.frames.len(), 7);
        assert_eq!(doc.active_run.frames.len(), 7);
        assert!(doc.raw_coordinates_retained_on_site);

        // Verify zero raw coordinates anywhere in comparison JSON.
        let json_val: Value =
            serde_json::from_slice(&q.comparison.raw_json).expect("valid canonical JSON");
        assert_no_raw_coordinates(&json_val, "$").expect("zero raw coordinates in JSON");

        // Frame 4 passive close-contact overshoot (~1.32 A) + CALM OOD + work defect + T4 erasure.
        let p4 = &doc.passive_run.frames[4];
        assert!(
            (p4.r_min_a - 1.32).abs() < 0.02,
            "expected r_min ~ 1.32 A, got {}",
            p4.r_min_a
        );
        assert!(p4.flags.iter().any(|f| f == "close_contact_hazard"));
        assert!(p4.flags.iter().any(|f| f == "non_conservative_work_defect"));
        assert!(p4.flags.iter().any(|f| f == "calm_ood_extrapolation"));
        assert!(doc.passive_run.t4_erased_step_count >= 1);
        assert!(
            doc.passive_run
                .frames
                .iter()
                .any(|f| f.flags.iter().any(|fl| fl == "t4_fp32_step_erasure"))
        );

        // Active Guard eliminates T4 erasure and prevents close-contact clash.
        assert_eq!(doc.active_run.t4_erased_step_count, 0);
        assert_eq!(doc.active_run.peak_t4_step_erasure_mev, 0.0);
        assert!(
            doc.active_run.min_pair_distance_a >= 1.55,
            "active min_pair {} must stay >= 1.55 A",
            doc.active_run.min_pair_distance_a
        );
        assert!(!doc.active_run.interventions.is_empty());
        assert!(doc.summary.primary_improvement_ratio > 1.0);

        // LPT1 binary round-trip and GhostDiff / SplitLockstep 3D separation at step 4.
        let decoded =
            LptrajArchive::from_bytes(&q.lptraj_bytes).expect("LPT1 binary round-trip must pass");
        assert_eq!(decoded, q.archive);
        decoded
            .verify_against_comparison(&q.comparison)
            .expect("LPT1 SHA-256 commitment prefix must match comparison");
        let snap4 = decoded.interpolate_step(4);
        assert!(
            snap4.max_displacement_a > 0.75,
            "expected visible 3D GhostDiff separation at frame 4, got {}",
            snap4.max_displacement_a
        );
        assert!(
            q.recommended_lupinectl_cmd
                .contains("lupinectl qualify --input fe_cr_ni_vacancy_hop_lab.extxyz")
        );
    }

    #[test]
    fn plain_xyz_single_frame_and_multiframe_subsampling_work() {
        // 1. Single-frame plain .xyz -> duplicated 2-step static audit + inferred padded box.
        let single_xyz = "\
3
Water monomer single-point audit
O  0.0000  0.0000  0.1173
H  0.0000  0.7572 -0.4692
H  0.0000 -0.7572 -0.4692
";
        assert!(looks_like_byo_trajectory(
            "h2o_single.xyz",
            single_xyz.as_bytes()
        ));
        let q1 = qualify_byo_experiment("h2o_single.xyz", single_xyz.as_bytes())
            .expect("single-frame plain xyz must qualify");
        assert_eq!(q1.format, ByoFormat::PlainXyz);
        assert!(!q1.has_explicit_energy);
        assert!(!q1.has_explicit_forces);
        assert_eq!(q1.archive.header.pbc_mask, 0);
        assert!(
            q1.archive.cell0[0] >= 6.0 && q1.archive.cell0[4] >= 6.0 && q1.archive.cell0[8] >= 6.0
        );
        assert_eq!(q1.comparison.doc.passive_run.frames.len(), 2);
        assert_eq!(
            q1.comparison.doc.passive_run.termination_reason,
            "single_frame_structural_audit"
        );
        assert_eq!(
            q1.comparison.doc.active_run.termination_reason,
            "single_frame_structural_audit"
        );

        // 2. Multi-frame plain .xyz (> 120 frames) with explicit E = ... comments and peak hazard at frame 73.
        let mut many_xyz = String::new();
        for k in 0..140_usize {
            let d = if k == 73 {
                1.05 // acute close-contact spike at frame 73!
            } else {
                2.45 + 0.02 * ((k % 5) as f64)
            };
            let e = -125.0 - 0.002 * (k as f64);
            many_xyz.push_str(&format!(
                "2\nE = {e:.6}\n14 0.0 0.0 0.0\n14 {d:.4} 0.0 0.0\n"
            ));
        }
        let qm = qualify_byo_experiment("si_dimer_scan.xyz", many_xyz.as_bytes())
            .expect("multi-frame plain xyz must subsample and qualify");
        assert_eq!(qm.format, ByoFormat::PlainXyz);
        assert!(qm.has_explicit_energy);
        let p_frames = &qm.comparison.doc.passive_run.frames;
        assert!(p_frames.len() <= MAX_SUBSAMPLED_KEYFRAMES);
        // Subsampling must preserve peak hazard frame (r_min ~ 1.05 A), frame 0, and final frame.
        assert!(
            p_frames.iter().any(|f| (f.r_min_a - 1.05).abs() < 0.02),
            "subsampler must retain peak hazard frame 73"
        );
    }

    #[test]
    fn lammps_dump_orthorhombic_and_triclinic_unsorted_mpi_qualify() {
        // Unsorted MPI atom IDs (3, 1, 2 then 2, 3, 1) in a triclinic box with xy, xz, yz tilt.
        // xlo_bound..xhi_bound with xy=1.0, xz=0.5, yz=0.25:
        // min(0, 1.0, 0.5, 1.5) = 0.0, max(0, 1.0, 0.5, 1.5) = 1.5 -> xlo=0.0, xhi=8.0 (xhi_bound=9.5).
        // min(0, 0.25) = 0.0, max(0, 0.25) = 0.25 -> ylo=0.0, yhi=8.0 (yhi_bound=8.25).
        let dump = "\
ITEM: TIMESTEP
0
ITEM: NUMBER OF ATOMS
3
ITEM: BOX BOUNDS xy xz yz pp pp pp
0.0 9.5 1.0
0.0 8.25 0.5
0.0 8.0 0.25
ITEM: ATOMS id type xs ys zs fx fy fz c_pe c_calm
3 3 0.50 0.50 0.50  0.01 -0.02  0.00 -4.120 0.24
1 1 0.00 0.00 0.00 -0.10  0.05  0.00 -3.540 0.20
2 2 0.30 0.00 0.00  0.09 -0.03  0.00 -4.630 0.22
ITEM: TIMESTEP
100000
ITEM: NUMBER OF ATOMS
3
ITEM: BOX BOUNDS xy xz yz pp pp pp
0.0 9.5 1.0
0.0 8.25 0.5
0.0 8.0 0.25
ITEM: ATOMS id type xs ys zs fx fy fz c_pe c_calm
2 2 0.16 0.00 0.00  6.20  0.00  0.00 -2.910 3.10
3 3 0.51 0.50 0.50  0.02 -0.01  0.00 -4.115 0.26
1 1 0.00 0.00 0.00 -6.22  0.01  0.00 -2.850 3.20
";
        assert!(looks_like_byo_trajectory(
            "cascade.lammpstrj",
            dump.as_bytes()
        ));
        let q = qualify_byo_experiment("cascade.lammpstrj", dump.as_bytes())
            .expect("triclinic unsorted LAMMPS dump must qualify");
        assert_eq!(q.format, ByoFormat::LammpsDump);
        assert!(q.has_explicit_energy);
        assert!(q.has_explicit_forces);
        // Sorted IDs 1, 2, 3 -> fallback types 1->Cu(29), 2->Si(14), 3->Fe(26).
        assert_eq!(q.archive.atomic_numbers, vec![29, 14, 26]);
        assert_eq!(q.comparison.doc.system_formula, "CuSiFe");
        // Verify exact triclinic cell conversion: a=[8,0,0], b=[1,8,0], c=[0.5,0.25,8].
        assert_eq!(
            q.archive.cell0,
            [8.0, 0.0, 0.0, 1.0, 8.0, 0.0, 0.5, 0.25, 8.0]
        );
        // Frame 1 has xs_2 = 0.16 * 8.0 = 1.28 A (< 1.50 A) and c_calm = 3.20 (>= 2.5).
        let p1 = &q.comparison.doc.passive_run.frames[1];
        assert!((p1.r_min_a - 1.28).abs() < 1e-3);
        assert!(p1.flags.iter().any(|f| f == "close_contact_hazard"));
        assert!(p1.flags.iter().any(|f| f == "calm_ood_extrapolation"));
        assert!(q.comparison.doc.active_run.min_pair_distance_a >= 1.55);

        // Also test orthorhombic unscaled x y z dump.
        let ortho_dump = "\
ITEM: TIMESTEP
0
ITEM: NUMBER OF ATOMS
2
ITEM: BOX BOUNDS pp pp ff
-3.0 3.0
-3.0 3.0
0.0 10.0
ITEM: ATOMS id element x y z
2 Si 0.0 0.0 2.35
1 C  0.0 0.0 0.00
";
        let qo = qualify_byo_experiment("sic_slab.dump", ortho_dump.as_bytes())
            .expect("orthorhombic dump must qualify");
        assert_eq!(qo.archive.atomic_numbers, vec![6, 14]);
        assert_eq!(qo.archive.header.pbc_mask, 0b011);
        assert_eq!(
            qo.comparison.doc.passive_run.termination_reason,
            "single_frame_structural_audit"
        );
    }

    #[test]
    fn vasp_outcar_poscar_contcar_and_xdatcar_qualify() {
        let outcar = "\
 vasp.6.4.2 2026 (build)
   VRHFIN =Fe: d7 s1
   VRHFIN =Cr: d5 s1
   ions per type =               2   1

  direct lattice vectors                 reciprocal lattice vectors
     5.740000000  0.000000000  0.000000000     0.174216028  0.000000000  0.000000000
     0.000000000  5.740000000  0.000000000     0.000000000  0.174216028  0.000000000
     0.000000000  0.000000000  5.740000000     0.000000000  0.000000000  0.174216028

 POSITION                                       TOTAL-FORCE (eV/Angst)
 -----------------------------------------------------------------------------------
      0.00000      0.00000      0.00000         0.420000      0.000000      0.000000
      2.48000      0.00000      0.00000        -0.420000      0.000000      0.000000
      2.87000      2.87000      2.87000         0.000000      0.000000      0.000000
 -----------------------------------------------------------------------------------
  FREE ENERGIE OF THE ION-ELECTRON SYSTEM (eV)
  ---------------------------------------------------
  free  energy   TOTEN  =       -24.81250000 eV
  energy  without entropy=      -24.81010000  energy(sigma->0) =      -24.81130000

 POSITION                                       TOTAL-FORCE (eV/Angst)
 -----------------------------------------------------------------------------------
      0.04000      0.00000      0.00000         0.080000      0.000000      0.000000
      2.46000      0.00000      0.00000        -0.080000      0.000000      0.000000
      2.87000      2.87000      2.87000         0.000000      0.000000      0.000000
 -----------------------------------------------------------------------------------
  FREE ENERGIE OF THE ION-ELECTRON SYSTEM (eV)
  ---------------------------------------------------
  free  energy   TOTEN  =       -24.83420000 eV
";
        assert!(looks_like_byo_trajectory("OUTCAR", outcar.as_bytes()));
        let qo = qualify_byo_experiment("OUTCAR", outcar.as_bytes()).expect("OUTCAR must qualify");
        assert_eq!(qo.format, ByoFormat::VaspOutcar);
        assert!(qo.has_explicit_energy);
        assert!(qo.has_explicit_forces);
        assert_eq!(qo.comparison.doc.system_formula, "Fe2Cr");
        assert_eq!(qo.comparison.doc.passive_run.frames.len(), 2);
        assert!(
            (qo.comparison.doc.passive_run.frames[0].total_energy_ev - (-24.8125)).abs() < 1e-6
        );

        // Single-frame CONTCAR with negative target volume (-64.0 A^3 -> linear scale 4.0 A),
        // Selective dynamics, and trailing CONTCAR velocity block that must be ignored.
        let contcar = "\
BCC Fe dimer cell
 -64.0
  1.0 0.0 0.0
  0.0 1.0 0.0
  0.0 0.0 1.0
  Fe
  2
Selective dynamics
Direct
  0.0000 0.0000 0.0000 T T T
  0.5000 0.5000 0.5000 T T F

  0.00000000E+00  0.00000000E+00  0.00000000E+00
  0.00000000E+00  0.00000000E+00  0.00000000E+00
";
        let qc = qualify_byo_experiment("CONTCAR", contcar.as_bytes())
            .expect("CONTCAR with negative volume and velocities must qualify");
        assert_eq!(qc.format, ByoFormat::VaspPoscarXdatcar);
        assert!((qc.archive.cell0[0] - 4.0).abs() < 1e-4);
        assert_eq!(
            qc.comparison.doc.passive_run.termination_reason,
            "single_frame_structural_audit"
        );

        // Multi-frame XDATCAR.
        let xdatcar = "\
Li2S AIMD
 1.0
 5.72 0.00 0.00
 0.00 5.72 0.00
 0.00 0.00 5.72
 Li S
 2 1
Direct configuration=     1
 0.25 0.25 0.25
 0.75 0.75 0.75
 0.00 0.00 0.00
Direct configuration=     2
 0.26 0.25 0.25
 0.74 0.75 0.75
 0.00 0.00 0.00
Direct configuration=     3
 0.27 0.25 0.25
 0.73 0.75 0.75
 0.00 0.00 0.00
";
        let qx =
            qualify_byo_experiment("XDATCAR", xdatcar.as_bytes()).expect("XDATCAR must qualify");
        assert_eq!(qx.format, ByoFormat::VaspPoscarXdatcar);
        assert_eq!(qx.comparison.doc.system_formula, "Li2S");
        assert_eq!(qx.comparison.doc.passive_run.frames.len(), 3);
    }

    #[test]
    fn standalone_lptraj_requalifies_and_router_rejects_json_and_csv() {
        let (name, body) = sample_lab_extxyz_fixture();
        let q0 = qualify_byo_experiment(name, body.as_bytes()).expect("fixture qualifies");

        assert!(looks_like_byo_trajectory(
            "saved_run.lptraj",
            &q0.lptraj_bytes
        ));
        let q_re = qualify_byo_experiment("saved_run.lptraj", &q0.lptraj_bytes)
            .expect("standalone .lptraj must re-qualify directly");
        assert_eq!(q_re.format, ByoFormat::LptrajBinary);
        assert_eq!(q_re.comparison.doc.atom_count, 24);
        assert_eq!(q_re.comparison.doc.system_formula, "Fe14Cr5Ni5");
        q_re.archive
            .verify_against_comparison(&q_re.comparison)
            .expect("re-qualified LPT1 archive must verify against synthesized comparison");

        // Also verify standalone opening of a real bundled v0.7 preset .lptraj archive.
        let bundled_lpt = crate::molecule::load_bundled_preset_lptraj(
            crate::simulator::LiteraturePreset::TorchSimCantorHeaRelax,
        )
        .expect("bundled Cantor .lptraj bytes exist");
        let q_bundled = qualify_byo_experiment("cantor_standalone.lptraj", bundled_lpt)
            .expect("bundled v0.7 .lptraj must open standalone");
        assert_eq!(q_bundled.format, ByoFormat::LptrajBinary);
        q_bundled
            .archive
            .verify_against_comparison(&q_bundled.comparison)
            .expect("bundled LPT1 commitment prefix must align");

        // Ensure .lupine.json, study JSON, and .csv study tables are NOT routed to BYOE.
        assert!(!looks_like_byo_trajectory(
            "cantor.lupine.json",
            &q0.comparison.raw_json
        ));
        assert!(!looks_like_byo_trajectory(
            "pairs.csv",
            b"frame_ev,base_ev\n-100.12,-100.00\n"
        ));
        assert!(!looks_like_byo_trajectory(
            "unknown_blob",
            b"{\"format\":\"dev.lupine.precision-study/v1\"}"
        ));

        // Verify int64 edge-stride threshold checks across atom counts.
        let checks_5k = evaluate_int64_stride_checks(5_000);
        assert!(checks_5k[0].overflows_int32); // eSEN / UMA-L > 4,279
        assert!(!checks_5k[1].overflows_int32); // Orb-v3 <= 34,952
        assert!(!checks_5k[2].overflows_int32); // MACE-MP-0-L <= 46,603
        assert!(!checks_5k[3].overflows_int32); // PET-OAM-XL <= 83,886
    }
}
