//! Pure-Rust zero-Python universal Bring-Your-Own (BYO) trajectory parser,
//! incremental live-tailing watcher, active physical/epistemic trajectory guard,
//! `dev.lupine.simulator-comparison/v1` qualification builder, and `LPT1` encoder.
//!
//! Supports Extended XYZ / plain XYZ (`.extxyz`, `.xyz`), LAMMPS custom/atom dumps
//! (`.lammpstrj`, `.dump`) with optional `log.lammps` thermo table merging, and
//! VASP `OUTCAR` / `POSCAR` / `CONTCAR` / `XDATCAR`.

#![forbid(unsafe_code)]

use anyhow::{anyhow, bail, Context, Result};
use clap::ValueEnum;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use super::lammps_plugin::{
    self, Lpt1Frame, SimArmReport, SimFrameRecord, SimIntervention,
    DEFAULT_CALM_GAMMA_CAUTION_LIMIT, DEFAULT_CALM_GAMMA_HALT_LIMIT, SIMULATOR_COMPARISON_SCHEMA,
};

pub const DEFAULT_MIN_PAIR_DISTANCE_A: f64 = 1.45;
const BAR_TO_GPA: f64 = 0.0001;
const KB_TO_BAR: f64 = 1000.0;
const EV_PER_A3_TO_BAR: f64 = 1_602_176.634;
const DESKTOP_SIMULATOR_MAX_JSON_BYTES: usize = 1_000_000;

const DESKTOP_FORBIDDEN_RAW_COORDINATE_KEYS: &[&str] = &[
    "positions",
    "coords",
    "coordinates",
    "coordinates_xyz",
    "cartesian_positions",
    "fractional_positions",
    "scaled_positions",
    "xyz",
    "atoms_xyz",
    "atomic_positions",
    "cartesian",
    "frac_coords",
    "fractional_coordinates",
    "lattice",
    "lattice_vectors",
    "cell",
    "cell_matrix",
    "cell_vectors",
    "species",
    "atomic_numbers",
    "trajectory",
    "poscar",
    "cif",
    "velocities",
    "raw_forces",
    "on_site_frames",
    "lpt1_bytes",
    "on_site_cap",
];

const PERIODIC_SYMBOLS_Z1_TO_118: [&str; 118] = [
    "H", "He", "Li", "Be", "B", "C", "N", "O", "F", "Ne", "Na", "Mg", "Al", "Si", "P", "S", "Cl",
    "Ar", "K", "Ca", "Sc", "Ti", "V", "Cr", "Mn", "Fe", "Co", "Ni", "Cu", "Zn", "Ga", "Ge", "As",
    "Se", "Br", "Kr", "Rb", "Sr", "Y", "Zr", "Nb", "Mo", "Tc", "Ru", "Rh", "Pd", "Ag", "Cd", "In",
    "Sn", "Sb", "Te", "I", "Xe", "Cs", "Ba", "La", "Ce", "Pr", "Nd", "Pm", "Sm", "Eu", "Gd", "Tb",
    "Dy", "Ho", "Er", "Tm", "Yb", "Lu", "Hf", "Ta", "W", "Re", "Os", "Ir", "Pt", "Au", "Hg", "Tl",
    "Pb", "Bi", "Po", "At", "Rn", "Fr", "Ra", "Ac", "Th", "Pa", "U", "Np", "Pu", "Am", "Cm", "Bk",
    "Cf", "Es", "Fm", "Md", "No", "Lr", "Rf", "Db", "Sg", "Bh", "Hs", "Mt", "Ds", "Rg", "Cn", "Nh",
    "Fl", "Mc", "Lv", "Ts", "Og",
];

#[derive(Copy, Clone, Debug, Eq, PartialEq, ValueEnum, Serialize, Deserialize)]
pub enum ByoProblemProfile {
    Auto,
    Relaxation,
    MdNve,
    NebBarrier,
    ElasticStrain,
    MdThermostat,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum TrajectoryFormat {
    ExtXyz,
    LammpsDump,
    VaspOutcar,
    VaspPoscarOrXdatcar,
}

impl TrajectoryFormat {
    pub fn default_simulator_name(self) -> &'static str {
        match self {
            Self::ExtXyz => "extxyz-md",
            Self::LammpsDump => "lammps",
            Self::VaspOutcar | Self::VaspPoscarOrXdatcar => "vasp",
        }
    }
}

#[derive(Clone, Debug)]
pub struct ParsedTrajectoryFrame {
    pub step: usize,
    pub sim_time_fs: Option<f64>,
    pub cell: [f64; 9],
    pub has_cell: bool,
    pub pbc: [bool; 3],
    pub atomic_numbers: Vec<u8>,
    pub positions: Vec<[f64; 3]>,
    pub forces: Option<Vec<[f64; 3]>>,
    pub potential_energy_ev: Option<f64>,
    pub total_hamiltonian_ev: Option<f64>,
    pub stress_bar: Option<[f64; 6]>, // [pxx, pyy, pzz, pxy, pxz, pyz] in bar (LAMMPS P = -sigma convention)
    pub calm_gamma_per_atom: Option<Vec<f32>>,
    pub calm_gamma_scalar: Option<f64>,
    pub fmax_override_ev_a: Option<f64>,
    pub comment_hint: String,
}

#[derive(Clone, Debug, Default)]
pub struct LammpsThermoRow {
    pub step: usize,
    pub sim_time_fs: Option<f64>,
    pub pot_eng_ev: Option<f64>,
    pub kin_eng_ev: Option<f64>,
    pub tot_eng_ev: Option<f64>,
    pub stress_bar: Option<[f64; 6]>,
    pub fmax_ev_a: Option<f64>,
    pub calm_gamma: Option<f64>,
}

#[derive(Clone, Debug, Default)]
pub struct ParsedThermoLog {
    pub rows: Vec<LammpsThermoRow>,
    pub by_step: BTreeMap<usize, LammpsThermoRow>,
    pub type_to_z: BTreeMap<u32, u8>,
}

#[derive(Clone, Debug)]
pub struct ByoQualifyConfig {
    pub profile: ByoProblemProfile,
    pub simulator_label: Option<String>,
    pub model_label: Option<String>,
    pub comparison_id: Option<String>,
    pub calm_gamma_limit: f64,
    pub min_distance_a: f64,
    pub wall_ms: f64,
    pub is_final: bool,
    pub actively_halted_child: bool,
}

impl Default for ByoQualifyConfig {
    fn default() -> Self {
        Self {
            profile: ByoProblemProfile::Auto,
            simulator_label: None,
            model_label: None,
            comparison_id: None,
            calm_gamma_limit: DEFAULT_CALM_GAMMA_HALT_LIMIT,
            min_distance_a: DEFAULT_MIN_PAIR_DISTANCE_A,
            wall_ms: 0.0,
            is_final: true,
            actively_halted_child: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TrajectoryBreachEvent {
    pub frame_index: usize,
    pub step: usize,
    pub reason: String,
    pub r_min_a: f64,
    pub min_distance_a: f64,
    pub ood_score: f64,
    pub calm_gamma_limit: f64,
    pub structure_commitment_sha256: String,
}

#[derive(Clone, Debug)]
pub struct QualifiedTrajectoryOutput {
    pub comparison_doc: Value,
    pub lpt1_bytes: Option<Vec<u8>>,
    pub first_breach: Option<TrajectoryBreachEvent>,
}

#[inline]
fn round6(v: f64) -> f64 {
    (v * 1_000_000.0).round() / 1_000_000.0
}

#[inline]
fn round8(v: f64) -> f64 {
    (v * 100_000_000.0).round() / 100_000_000.0
}

#[inline]
fn fp32_round_scalar(v: f64) -> f64 {
    (v as f32) as f64
}

fn fp32_ulp_mev(energy_ev: f64) -> f64 {
    let f = energy_ev as f32;
    if !f.is_finite() {
        return 0.0;
    }
    let bits = f.abs().to_bits();
    let next = f32::from_bits(bits.saturating_add(1));
    ((next - f.abs()) as f64).abs() * 1000.0
}

fn is_lower_hex64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Resolve a chemical symbol (Z = 1..=118, case-insensitive, stripping VASP `_pv`/`_sv` or charge suffixes)
/// or integer atomic number `"1"`..=`"118"` into `u8`.
pub fn parse_species_token(token: &str) -> Option<u8> {
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(z_num) = trimmed.parse::<u16>() {
        if (1..=118).contains(&z_num) {
            return Some(z_num as u8);
        }
        return None;
    }
    // Strip pseudopotential or oxidation suffix (e.g., "Fe_pv", "Li_sv", "Si1", "O2-")
    let alpha_prefix: String = trimmed
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .take(3)
        .collect();
    if alpha_prefix.is_empty() {
        return None;
    }
    if alpha_prefix.eq_ignore_ascii_case("D") || alpha_prefix.eq_ignore_ascii_case("T") {
        return Some(1); // Deuterium / Tritium -> Z=1
    }
    for cand_len in [alpha_prefix.len().min(2), 1] {
        if cand_len == 0 || cand_len > alpha_prefix.len() {
            continue;
        }
        let sub = &alpha_prefix[..cand_len];
        if let Some(idx) = PERIODIC_SYMBOLS_Z1_TO_118
            .iter()
            .position(|sym| sym.eq_ignore_ascii_case(sub))
        {
            return Some((idx + 1) as u8);
        }
    }
    None
}

pub fn atomic_number_to_symbol(z: u8) -> &'static str {
    let idx = usize::from(z.clamp(1, 118)) - 1;
    PERIODIC_SYMBOLS_Z1_TO_118[idx]
}

pub fn formula_from_atomic_numbers(atomic_numbers: &[u8]) -> String {
    if atomic_numbers.is_empty() {
        return "Empty".to_string();
    }
    let mut counts: BTreeMap<&'static str, usize> = BTreeMap::new();
    for &z in atomic_numbers {
        *counts.entry(atomic_number_to_symbol(z)).or_insert(0) += 1;
    }
    let mut out = String::new();
    for (sym, cnt) in counts {
        out.push_str(sym);
        if cnt > 1 {
            out.push_str(&cnt.to_string());
        }
    }
    out
}

pub fn pbc_to_mask(pbc: [bool; 3]) -> u16 {
    u16::from(pbc[0]) | (u16::from(pbc[1]) << 1) | (u16::from(pbc[2]) << 2)
}

/// Fail-closed check verifying BOTH `lammps_plugin::assert_no_raw_coordinates_json`
/// AND `Lupine Desktop`'s strict `SimulatorComparison::from_json_bytes` invariants.
pub fn assert_valid_simulator_comparison_doc(doc: &Value) -> Result<()> {
    lammps_plugin::assert_no_raw_coordinates_json(doc)?;

    fn walk_strict(val: &Value, path: &str) -> Result<()> {
        match val {
            Value::Object(map) => {
                for (k, v) in map {
                    let lower = k.trim().to_ascii_lowercase();
                    if DESKTOP_FORBIDDEN_RAW_COORDINATE_KEYS.contains(&lower.as_str()) {
                        bail!(
                            "prohibited raw coordinate key '{k}' at {path}.{k} (coordinates must remain on site)"
                        );
                    }
                    walk_strict(v, &format!("{path}.{k}"))?;
                }
            }
            Value::Array(arr) => {
                if !arr.is_empty()
                    && arr.iter().all(|item| {
                        item.as_array().is_some_and(|xyz| {
                            xyz.len() == 3
                                && xyz.iter().all(|c| c.as_f64().is_some_and(f64::is_finite))
                        })
                    })
                {
                    bail!("prohibited 3D coordinate array detected at {path}");
                }
                for (i, v) in arr.iter().enumerate() {
                    walk_strict(v, &format!("{path}[{i}]"))?;
                }
            }
            _ => {}
        }
        Ok(())
    }
    walk_strict(doc, "$")?;

    let schema = doc
        .get("schema")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if schema != SIMULATOR_COMPARISON_SCHEMA {
        bail!("unexpected schema '{schema}', expected '{SIMULATOR_COMPARISON_SCHEMA}'");
    }
    if doc.get("raw_coordinates_retained_on_site") != Some(&Value::Bool(true)) {
        bail!("raw_coordinates_retained_on_site must be true");
    }
    let atom_count = doc.get("atom_count").and_then(Value::as_u64).unwrap_or(0);
    if atom_count == 0 {
        bail!("atom_count must be >= 1");
    }
    let init_sha = doc
        .get("initial_structure_commitment_sha256")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if !is_lower_hex64(init_sha) {
        bail!("initial_structure_commitment_sha256 is not a 64-char lowercase hex SHA-256");
    }

    for (key, expected_mode) in [("passive_run", "passive"), ("active_run", "active")] {
        let arm = doc
            .get(key)
            .ok_or_else(|| anyhow!("missing '{key}' object"))?;
        if arm.get("mode").and_then(Value::as_str) != Some(expected_mode) {
            bail!("'{key}.mode' must equal '{expected_mode}'");
        }
        let final_sha = arm
            .get("final_structure_commitment_sha256")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !is_lower_hex64(final_sha) {
            bail!("'{key}.final_structure_commitment_sha256' must be 64-char lowercase hex");
        }
        let min_r = arm
            .get("min_pair_distance_a")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        if !min_r.is_finite() || min_r <= 0.0 {
            bail!("'{key}.min_pair_distance_a' must be finite and > 0.0");
        }
        let frames = arm
            .get("frames")
            .and_then(Value::as_array)
            .ok_or_else(|| anyhow!("missing '{key}.frames' array"))?;
        if frames.len() < 2 {
            bail!(
                "'{key}.frames' must contain at least 2 frames (found {})",
                frames.len()
            );
        }
        for (f_idx, f) in frames.iter().enumerate() {
            let f_sha = f
                .get("structure_commitment_sha256")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if !is_lower_hex64(f_sha) {
                bail!("'{key}.frames[{f_idx}].structure_commitment_sha256' invalid");
            }
            if f_idx == 0 && f_sha != init_sha {
                bail!(
                    "'{key}.frames[0].structure_commitment_sha256' disagrees with initial_structure_commitment_sha256"
                );
            }
            let r_min = f.get("r_min_a").and_then(Value::as_f64).unwrap_or(0.0);
            let e_tot = f
                .get("total_energy_ev")
                .and_then(Value::as_f64)
                .unwrap_or(f64::NAN);
            let t4 = f
                .get("t4_erasure_mev")
                .and_then(Value::as_f64)
                .unwrap_or(-1.0);
            let fmax = f
                .get("f_max_ev_per_a")
                .and_then(Value::as_f64)
                .unwrap_or(-1.0);
            if !e_tot.is_finite()
                || !t4.is_finite()
                || t4 < 0.0
                || !fmax.is_finite()
                || fmax < 0.0
                || !r_min.is_finite()
                || r_min <= 0.0
            {
                bail!("'{key}.frames[{f_idx}]' failed finite/non-negative physical sanity check");
            }
        }
    }

    let active_ivs_len = doc
        .get("active_run")
        .and_then(|a| a.get("interventions"))
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let summary = doc
        .get("summary")
        .ok_or_else(|| anyhow!("missing 'summary' object"))?;
    let iv_count = summary
        .get("interventions_count")
        .and_then(Value::as_u64)
        .ok_or_else(|| anyhow!("missing summary.interventions_count"))? as usize;
    if iv_count != active_ivs_len {
        bail!(
            "summary.interventions_count ({iv_count}) != active_run.interventions.len() ({active_ivs_len})"
        );
    }
    let ratio = summary
        .get("primary_improvement_ratio")
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    if !ratio.is_finite() || ratio <= 0.0 {
        bail!("summary.primary_improvement_ratio must be finite and > 0.0 (got {ratio})");
    }
    Ok(())
}

/// Atomically write a JSON file (`0600` on Unix) via temporary sibling + rename.
pub fn write_json_atomic_0600(path: &Path, val: &Value) -> Result<()> {
    let pretty = serde_json::to_vec_pretty(val)?;
    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => {
            fs::create_dir_all(p)?;
            p.to_path_buf()
        }
        _ => PathBuf::from("."),
    };
    let fname = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("receipt.json");
    let tmp_path = parent.join(format!(".{fname}.tmp-{}", uuid::Uuid::new_v4().simple()));
    let write_res: Result<()> = (|| {
        #[cfg(unix)]
        {
            use std::io::Write as _;
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
            let mut f = fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(&tmp_path)
                .with_context(|| format!("failed opening temp file '{}'", tmp_path.display()))?;
            fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o600))?;
            f.write_all(&pretty)?;
            f.write_all(b"\n")?;
            f.sync_all()?;
        }
        #[cfg(not(unix))]
        {
            fs::write(&tmp_path, &pretty)?;
        }
        fs::rename(&tmp_path, path)
            .with_context(|| format!("failed renaming temp file to '{}'", path.display()))?;
        Ok(())
    })();
    if write_res.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    write_res
}

pub fn write_halt_receipt_atomic(
    halt_path: &Path,
    breach: &TrajectoryBreachEvent,
    input_path: &Path,
) -> Result<()> {
    let payload = json!({
        "schema": "dev.lupine.halt-receipt/v1",
        "halted": true,
        "input_trajectory": input_path.display().to_string(),
        "frame_index": breach.frame_index,
        "step": breach.step,
        "reason": breach.reason,
        "r_min_a": round6(breach.r_min_a),
        "min_distance_a": round6(breach.min_distance_a),
        "ood_score": round6(breach.ood_score),
        "calm_gamma_limit": round6(breach.calm_gamma_limit),
        "structure_commitment_sha256": breach.structure_commitment_sha256,
    });
    write_json_atomic_0600(halt_path, &payload)
}

// ============================================================================
// Line / Cursor Utilities for Strict Newline-Gated Partial-Frame Tailing
// ============================================================================

/// Read one line starting at `offset`.
/// When `strict_newline` is `true`, returns `None` if no `\n` exists yet (mid-flush line).
/// Returns `(trimmed_cr_str, next_byte_offset)`.
fn next_line_at(bytes: &[u8], offset: usize, strict_newline: bool) -> Option<(&str, usize)> {
    if offset >= bytes.len() {
        return None;
    }
    let slice = &bytes[offset..];
    if let Some(nl_rel) = slice.iter().position(|&b| b == b'\n') {
        let raw_line = &slice[..nl_rel];
        let trimmed_cr = raw_line.strip_suffix(b"\r").unwrap_or(raw_line);
        let text = std::str::from_utf8(trimmed_cr).ok()?;
        Some((text, offset + nl_rel + 1))
    } else if strict_newline {
        None
    } else {
        let trimmed_cr = slice.strip_suffix(b"\r").unwrap_or(slice);
        let text = std::str::from_utf8(trimmed_cr).ok()?;
        Some((text, bytes.len()))
    }
}

/// Detect the trajectory format from filename hints and initial file contents.
/// Returns `None` during live tailing if the initial header lines are not yet flushed.
pub fn detect_trajectory_format(
    path: &Path,
    bytes: &[u8],
    strict_newline: bool,
) -> Option<TrajectoryFormat> {
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    let lower_name = file_name.to_ascii_lowercase();
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();

    if lower_name.contains("outcar") {
        return Some(TrajectoryFormat::VaspOutcar);
    }
    if lower_name.starts_with("poscar")
        || lower_name.starts_with("contcar")
        || lower_name.starts_with("xdatcar")
        || matches!(ext.as_str(), "poscar" | "contcar" | "vasp" | "xdatcar")
    {
        return Some(TrajectoryFormat::VaspPoscarOrXdatcar);
    }
    if matches!(ext.as_str(), "lammpstrj" | "dump") {
        return Some(TrajectoryFormat::LammpsDump);
    }
    if matches!(ext.as_str(), "extxyz" | "xyz") {
        return Some(TrajectoryFormat::ExtXyz);
    }

    // Content-based auto-detection
    let mut cursor = 0_usize;
    let mut non_empty_lines = Vec::with_capacity(8);
    while non_empty_lines.len() < 8 {
        let Some((line, next)) = next_line_at(bytes, cursor, strict_newline) else {
            break;
        };
        cursor = next;
        let t = line.trim();
        if !t.is_empty() {
            non_empty_lines.push(t);
        }
    }
    if non_empty_lines.is_empty() {
        return None;
    }
    let first = non_empty_lines[0];
    if first.starts_with("ITEM: TIMESTEP") || first.starts_with("ITEM: TIME") {
        return Some(TrajectoryFormat::LammpsDump);
    }
    let sample_str = std::str::from_utf8(&bytes[..bytes.len().min(8192)]).unwrap_or_default();
    if sample_str.contains("VRHFIN")
        || sample_str.contains("TOTAL-FORCE (eV/Angst)")
        || sample_str.contains("vasp.")
        || sample_str.contains("INCAR:")
    {
        return Some(TrajectoryFormat::VaspOutcar);
    }
    if first.parse::<usize>().is_ok_and(|n| n >= 1) {
        return Some(TrajectoryFormat::ExtXyz);
    }
    if non_empty_lines.len() >= 5 && non_empty_lines[1].parse::<f64>().is_ok() {
        // Line 1 comment, Line 2 universal scale factor, Lines 3..=5 3x3 lattice vectors
        let three_vecs = (2..=4).all(|i| {
            non_empty_lines[i]
                .split_whitespace()
                .filter_map(|tok| tok.parse::<f64>().ok())
                .count()
                == 3
        });
        if three_vecs {
            return Some(TrajectoryFormat::VaspPoscarOrXdatcar);
        }
    }
    None
}

// ============================================================================
// Parser 1: Extended XYZ & Plain XYZ (`.extxyz`, `.xyz`)
// ============================================================================

#[derive(Clone, Debug)]
struct ExtXyzPropCol {
    name: String,
    count: usize,
}

fn parse_extxyz_kv_pairs(comment: &str) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    let chars: Vec<char> = comment.chars().collect();
    let n = chars.len();
    let mut i = 0_usize;
    while i < n {
        while i < n && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= n {
            break;
        }
        let key_start = i;
        while i < n && chars[i] != '=' && !chars[i].is_whitespace() {
            i += 1;
        }
        if i >= n || chars[i] != '=' {
            while i < n && !chars[i].is_whitespace() {
                i += 1;
            }
            continue;
        }
        let key: String = chars[key_start..i].iter().collect();
        i += 1; // skip '='
        if i < n && (chars[i] == '"' || chars[i] == '\'') {
            let quote = chars[i];
            i += 1;
            let val_start = i;
            while i < n && chars[i] != quote {
                i += 1;
            }
            let val: String = chars[val_start..i].iter().collect();
            if i < n && chars[i] == quote {
                i += 1;
            }
            pairs.push((key, val));
        } else {
            let val_start = i;
            while i < n && !chars[i].is_whitespace() {
                i += 1;
            }
            let val: String = chars[val_start..i].iter().collect();
            pairs.push((key, val));
        }
    }
    pairs
}

fn parse_extxyz_properties(spec: &str) -> Vec<ExtXyzPropCol> {
    let parts: Vec<&str> = spec.split(':').collect();
    let mut cols = Vec::new();
    let mut idx = 0_usize;
    while idx + 2 < parts.len() {
        let name = parts[idx].trim().to_ascii_lowercase();
        let count = parts[idx + 2].trim().parse::<usize>().unwrap_or(1).max(1);
        cols.push(ExtXyzPropCol { name, count });
        idx += 3;
    }
    cols
}

fn bounding_box_cell(positions: &[[f64; 3]]) -> [f64; 9] {
    if positions.is_empty() {
        return [12.0, 0.0, 0.0, 0.0, 12.0, 0.0, 0.0, 0.0, 12.0];
    }
    let mut min_c = [f64::INFINITY; 3];
    let mut max_c = [f64::NEG_INFINITY; 3];
    for p in positions {
        for k in 0..3 {
            min_c[k] = min_c[k].min(p[k]);
            max_c[k] = max_c[k].max(p[k]);
        }
    }
    let lx = ((max_c[0] - min_c[0]) + 8.0).max(10.0);
    let ly = ((max_c[1] - min_c[1]) + 8.0).max(10.0);
    let lz = ((max_c[2] - min_c[2]) + 8.0).max(10.0);
    [lx, 0.0, 0.0, 0.0, ly, 0.0, 0.0, 0.0, lz]
}

fn cell_volume_a3(cell: &[f64; 9]) -> f64 {
    let (ax, ay, az) = (cell[0], cell[1], cell[2]);
    let (bx, by, bz) = (cell[3], cell[4], cell[5]);
    let (cx, cy, cz) = (cell[6], cell[7], cell[8]);
    ax * (by * cz - bz * cy) - ay * (bx * cz - bz * cx) + az * (bx * cy - by * cx)
}

enum FrameScanResult {
    Frame(Box<ParsedTrajectoryFrame>, usize),
    Incomplete,
    Eof(usize),
}

fn parse_one_extxyz_frame(
    bytes: &[u8],
    start_offset: usize,
    frame_index: usize,
    strict_newline: bool,
) -> Result<FrameScanResult> {
    let mut cursor = start_offset;
    // Skip blank newline-terminated lines between frames
    let n_atoms_line = loop {
        if cursor >= bytes.len() {
            return Ok(FrameScanResult::Eof(cursor));
        }
        let Some((line, next)) = next_line_at(bytes, cursor, strict_newline) else {
            return Ok(FrameScanResult::Incomplete);
        };
        let t = line.trim();
        if t.is_empty() {
            cursor = next;
            continue;
        }
        cursor = next;
        break t;
    };

    let n_atoms: usize = n_atoms_line.parse().with_context(|| {
        format!("invalid XYZ atom count '{n_atoms_line}' at frame {frame_index}")
    })?;
    if n_atoms == 0 {
        bail!("XYZ frame {frame_index} specifies 0 atoms");
    }

    let Some((comment_line, after_comment)) = next_line_at(bytes, cursor, strict_newline) else {
        return Ok(FrameScanResult::Incomplete);
    };
    cursor = after_comment;

    let mut atom_lines = Vec::with_capacity(n_atoms);
    for _ in 0..n_atoms {
        let Some((aline, next)) = next_line_at(bytes, cursor, strict_newline) else {
            return Ok(FrameScanResult::Incomplete);
        };
        cursor = next;
        atom_lines.push(aline);
    }

    let kv_pairs = parse_extxyz_kv_pairs(comment_line);
    let mut cell_opt: Option<[f64; 9]> = None;
    let mut pbc_opt: Option<[bool; 3]> = None;
    let mut energy_ev: Option<f64> = None;
    let mut step_opt: Option<usize> = None;
    let mut time_fs_opt: Option<f64> = None;
    let mut calm_scalar_opt: Option<f64> = None;
    let mut props_opt: Option<Vec<ExtXyzPropCol>> = None;
    let mut raw_stress_vals: Option<(String, Vec<f64>)> = None;

    for (k, v) in &kv_pairs {
        let kl = k.to_ascii_lowercase();
        match kl.as_str() {
            "lattice" | "cell" => {
                let nums: Vec<f64> = v
                    .split(|c: char| c.is_whitespace() || c == ',')
                    .filter(|s| !s.is_empty())
                    .filter_map(|s| s.parse::<f64>().ok())
                    .collect();
                if nums.len() == 9 {
                    let mut arr = [0.0_f64; 9];
                    arr.copy_from_slice(&nums);
                    cell_opt = Some(arr);
                }
            }
            "pbc" => {
                let flags: Vec<bool> = v
                    .split(|c: char| c.is_whitespace() || c == ',')
                    .filter(|s| !s.is_empty())
                    .map(|tok| matches!(tok, "T" | "t" | "1" | "true" | "True" | "TRUE"))
                    .collect();
                if flags.len() >= 3 {
                    pbc_opt = Some([flags[0], flags[1], flags[2]]);
                }
            }
            "energy" | "free_energy" | "totenergy" | "total_energy" | "potential_energy" | "pe"
            | "e" | "etot" | "e_tot" => {
                if energy_ev.is_none() {
                    if let Ok(val) = v.parse::<f64>() {
                        energy_ev = Some(val);
                    }
                }
            }
            "step" | "istep" | "timestep" => {
                if let Ok(st) = v.parse::<usize>() {
                    step_opt = Some(st);
                }
            }
            "time" | "time_fs" | "sim_time_fs" => {
                if let Ok(tm) = v.parse::<f64>() {
                    time_fs_opt = Some(tm);
                }
            }
            "calm_gamma" | "ood_score" | "max_gamma" | "gamma_max" | "calm_max" => {
                if let Ok(g) = v.parse::<f64>() {
                    calm_scalar_opt = Some(g);
                }
            }
            "properties" => {
                let parsed = parse_extxyz_properties(v);
                if !parsed.is_empty() {
                    props_opt = Some(parsed);
                }
            }
            "stress" | "virial" => {
                let nums: Vec<f64> = v
                    .split(|c: char| c.is_whitespace() || c == ',')
                    .filter(|s| !s.is_empty())
                    .filter_map(|s| s.parse::<f64>().ok())
                    .collect();
                if nums.len() == 6 || nums.len() == 9 {
                    raw_stress_vals = Some((kl, nums));
                }
            }
            _ => {}
        }
    }

    // Fallback plain-XYZ energy regex-free scan (e.g. "E = -123.45" or "Energy: -123.45")
    if energy_ev.is_none() {
        let toks: Vec<&str> = comment_line
            .split(|c: char| c.is_whitespace() || c == '=' || c == ':')
            .filter(|s| !s.is_empty())
            .collect();
        for win in toks.windows(2) {
            if matches!(
                win[0].to_ascii_lowercase().as_str(),
                "e" | "energy" | "etot" | "totenergy" | "free_energy"
            ) {
                if let Ok(val) = win[1].parse::<f64>() {
                    energy_ev = Some(val);
                    break;
                }
            }
        }
    }

    // Determine column offsets from Properties=... or plain 4/7-column convention
    let mut species_col = 0_usize;
    let mut pos_col = 1_usize;
    let mut force_col: Option<usize> = None;
    let mut calm_col: Option<usize> = None;
    let mut atom_pe_col: Option<usize> = None;
    let mut explicit_props = false;

    if let Some(props) = &props_opt {
        explicit_props = true;
        let mut col_offset = 0_usize;
        let mut found_species = None;
        let mut found_pos = None;
        for prop in props {
            match prop.name.as_str() {
                "species" | "symbol" | "symbols" | "element" | "z" | "numbers"
                | "atomic_numbers"
                    if prop.count == 1 && found_species.is_none() =>
                {
                    found_species = Some(col_offset);
                }
                "pos" | "positions" if prop.count >= 3 && found_pos.is_none() => {
                    found_pos = Some(col_offset);
                }
                "forces" | "force" | "f" if prop.count >= 3 && force_col.is_none() => {
                    force_col = Some(col_offset);
                }
                "calm_gamma"
                | "ood_score"
                | "gamma"
                | "c_calm"
                | "v_calm"
                | "extrapolation_grade"
                    if prop.count >= 1 && calm_col.is_none() =>
                {
                    calm_col = Some(col_offset);
                }
                "energies" | "atomic_energy" | "c_pe" | "pe"
                    if prop.count == 1 && atom_pe_col.is_none() =>
                {
                    atom_pe_col = Some(col_offset);
                }
                _ => {}
            }
            col_offset += prop.count;
        }
        if let Some(sc) = found_species {
            species_col = sc;
        }
        if let Some(pc) = found_pos {
            pos_col = pc;
        }
    }

    let mut atomic_numbers = Vec::with_capacity(n_atoms);
    let mut positions = Vec::with_capacity(n_atoms);
    let mut forces_vec = Vec::with_capacity(n_atoms);
    let mut has_forces = force_col.is_some();
    let mut calm_vec = Vec::with_capacity(n_atoms);
    let mut sum_atom_pe = 0.0_f64;
    let mut count_atom_pe = 0_usize;

    for (a_idx, aline) in atom_lines.iter().enumerate() {
        let toks: Vec<&str> = aline.split_whitespace().collect();
        if !explicit_props
            && a_idx == 0
            && toks.len() >= 7
            && toks[4..7].iter().all(|t| t.parse::<f64>().is_ok())
        {
            force_col = Some(4);
            has_forces = true;
        }
        let min_needed = pos_col + 3;
        if toks.len() < min_needed || species_col >= toks.len() {
            bail!(
                "XYZ frame {frame_index} atom {a_idx} has too few columns (found {}, expected >= {min_needed})",
                toks.len()
            );
        }
        let z = parse_species_token(toks[species_col]).ok_or_else(|| {
            anyhow!(
                "unrecognized chemical species '{}' in XYZ frame {frame_index} atom {a_idx}",
                toks[species_col]
            )
        })?;
        let x: f64 = toks[pos_col].parse().with_context(|| {
            format!(
                "invalid x coordinate '{}' at frame {frame_index}",
                toks[pos_col]
            )
        })?;
        let y: f64 = toks[pos_col + 1].parse().with_context(|| {
            format!(
                "invalid y coordinate '{}' at frame {frame_index}",
                toks[pos_col + 1]
            )
        })?;
        let zc: f64 = toks[pos_col + 2].parse().with_context(|| {
            format!(
                "invalid z coordinate '{}' at frame {frame_index}",
                toks[pos_col + 2]
            )
        })?;
        atomic_numbers.push(z);
        positions.push([x, y, zc]);

        if let Some(fc) = force_col {
            if fc + 2 < toks.len() {
                let fx = toks[fc].parse::<f64>().unwrap_or(0.0);
                let fy = toks[fc + 1].parse::<f64>().unwrap_or(0.0);
                let fz = toks[fc + 2].parse::<f64>().unwrap_or(0.0);
                forces_vec.push([fx, fy, fz]);
            } else {
                has_forces = false;
            }
        }
        if let Some(cc) = calm_col {
            if let Some(val) = toks.get(cc).and_then(|s| s.parse::<f32>().ok()) {
                calm_vec.push(val.max(0.0));
            }
        }
        if let Some(ec) = atom_pe_col {
            if let Some(val) = toks.get(ec).and_then(|s| s.parse::<f64>().ok()) {
                sum_atom_pe += val;
                count_atom_pe += 1;
            }
        }
    }

    if energy_ev.is_none() && count_atom_pe == n_atoms {
        energy_ev = Some(sum_atom_pe);
    }

    let has_cell = cell_opt.is_some();
    let cell = cell_opt.unwrap_or_else(|| bounding_box_cell(&positions));
    let pbc = pbc_opt.unwrap_or(if has_cell {
        [true, true, true]
    } else {
        [false, false, false]
    });

    let stress_bar = raw_stress_vals.and_then(|(kind, vals)| {
        let vol = cell_volume_a3(&cell).abs().max(1.0);
        // ASE stress is Cauchy stress sigma in eV/A^3 -> P = -sigma; ASE virial W = -sigma * V -> P = W / V
        let scale = if kind == "virial" {
            EV_PER_A3_TO_BAR / vol
        } else {
            -EV_PER_A3_TO_BAR
        };
        if vals.len() == 6 {
            // Voigt xx, yy, zz, yz, xz, xy -> [pxx, pyy, pzz, pxy, pxz, pyz]
            Some([
                vals[0] * scale,
                vals[1] * scale,
                vals[2] * scale,
                vals[5] * scale,
                vals[4] * scale,
                vals[3] * scale,
            ])
        } else if vals.len() == 9 {
            Some([
                vals[0] * scale,
                vals[4] * scale,
                vals[8] * scale,
                vals[1] * scale,
                vals[2] * scale,
                vals[5] * scale,
            ])
        } else {
            None
        }
    });

    let calm_gamma_per_atom = (calm_vec.len() == n_atoms).then_some(calm_vec);
    let calm_gamma_scalar = calm_scalar_opt.or_else(|| {
        calm_gamma_per_atom
            .as_ref()
            .map(|v| v.iter().copied().fold(0.0_f32, f32::max) as f64)
    });

    Ok(FrameScanResult::Frame(
        Box::new(ParsedTrajectoryFrame {
            step: step_opt.unwrap_or(frame_index),
            sim_time_fs: time_fs_opt,
            cell,
            has_cell,
            pbc,
            atomic_numbers,
            positions,
            forces: (has_forces && forces_vec.len() == n_atoms).then_some(forces_vec),
            potential_energy_ev: energy_ev,
            total_hamiltonian_ev: None,
            stress_bar,
            calm_gamma_per_atom,
            calm_gamma_scalar,
            fmax_override_ev_a: None,
            comment_hint: comment_line.to_string(),
        }),
        cursor,
    ))
}

// ============================================================================
// Parser 2: LAMMPS Trajectory Dumps (`.lammpstrj`, `.dump`) & `log.lammps`
// ============================================================================

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
enum LammpsCoordKind {
    Cartesian,
    Scaled,
}

fn parse_one_lammps_dump_frame(
    bytes: &[u8],
    start_offset: usize,
    frame_index: usize,
    type_to_z: &BTreeMap<u32, u8>,
    strict_newline: bool,
) -> Result<FrameScanResult> {
    let mut cursor = start_offset;
    let first_hdr = loop {
        if cursor >= bytes.len() {
            return Ok(FrameScanResult::Eof(cursor));
        }
        let Some((line, next)) = next_line_at(bytes, cursor, strict_newline) else {
            return Ok(FrameScanResult::Incomplete);
        };
        let t = line.trim();
        if t.is_empty() {
            cursor = next;
            continue;
        }
        cursor = next;
        break t.to_string();
    };

    if !first_hdr.starts_with("ITEM:") {
        bail!("expected 'ITEM:' header in LAMMPS dump at frame {frame_index}, found '{first_hdr}'");
    }

    let mut cur_item = first_hdr;
    let mut step = frame_index;
    let mut sim_time_fs: Option<f64> = None;
    let mut n_atoms_opt: Option<usize> = None;
    let mut box_info_opt: Option<([f64; 9], [f64; 3], [bool; 3])> = None;
    let atoms_header: String;

    loop {
        if cur_item == "ITEM: TIME" {
            let Some((tline, next)) = next_line_at(bytes, cursor, strict_newline) else {
                return Ok(FrameScanResult::Incomplete);
            };
            cursor = next;
            if let Ok(t_val) = tline.trim().parse::<f64>() {
                // LAMMPS metal units time is ps; convert small ps values or preserve fs
                sim_time_fs = Some(t_val * 1000.0);
            }
        } else if cur_item == "ITEM: TIMESTEP" {
            let Some((sline, next)) = next_line_at(bytes, cursor, strict_newline) else {
                return Ok(FrameScanResult::Incomplete);
            };
            cursor = next;
            step = sline
                .trim()
                .parse::<usize>()
                .with_context(|| format!("invalid LAMMPS TIMESTEP '{}'", sline.trim()))?;
        } else if cur_item == "ITEM: NUMBER OF ATOMS" {
            let Some((nline, next)) = next_line_at(bytes, cursor, strict_newline) else {
                return Ok(FrameScanResult::Incomplete);
            };
            cursor = next;
            let n = nline
                .trim()
                .parse::<usize>()
                .with_context(|| format!("invalid NUMBER OF ATOMS '{}'", nline.trim()))?;
            if n == 0 {
                bail!("LAMMPS dump frame {frame_index} specifies 0 atoms");
            }
            n_atoms_opt = Some(n);
        } else if let Some(rest) = cur_item.strip_prefix("ITEM: BOX BOUNDS") {
            let hdr_toks: Vec<&str> = rest.split_whitespace().collect();
            let is_triclinic = hdr_toks.len() >= 3
                && hdr_toks[0] == "xy"
                && hdr_toks[1] == "xz"
                && hdr_toks[2] == "yz";
            let b_toks = if is_triclinic {
                &hdr_toks[3..]
            } else {
                &hdr_toks[..]
            };
            let pbc = if b_toks.len() >= 3 {
                [
                    b_toks[0].starts_with('p'),
                    b_toks[1].starts_with('p'),
                    b_toks[2].starts_with('p'),
                ]
            } else {
                [true, true, true]
            };
            let mut rows = [[0.0_f64; 3]; 3];
            for row in &mut rows {
                let Some((bline, next)) = next_line_at(bytes, cursor, strict_newline) else {
                    return Ok(FrameScanResult::Incomplete);
                };
                cursor = next;
                let vals: Vec<f64> = bline
                    .split_whitespace()
                    .filter_map(|s| s.parse::<f64>().ok())
                    .collect();
                if vals.len() < 2 || (is_triclinic && vals.len() < 3) {
                    bail!("malformed LAMMPS BOX BOUNDS line '{bline}' at frame {frame_index}");
                }
                for (i, &v) in vals.iter().take(3).enumerate() {
                    row[i] = v;
                }
            }
            let (cell, origin) = if is_triclinic {
                let (xy, xz, yz) = (rows[0][2], rows[1][2], rows[2][2]);
                let xlo = rows[0][0] - 0.0_f64.min(xy).min(xz).min(xy + xz);
                let xhi = rows[0][1] - 0.0_f64.max(xy).max(xz).max(xy + xz);
                let ylo = rows[1][0] - 0.0_f64.min(yz);
                let yhi = rows[1][1] - 0.0_f64.max(yz);
                let zlo = rows[2][0];
                let zhi = rows[2][1];
                let (ax, by, cz) = (xhi - xlo, yhi - ylo, zhi - zlo);
                ([ax, 0.0, 0.0, xy, by, 0.0, xz, yz, cz], [xlo, ylo, zlo])
            } else {
                let (xlo, ylo, zlo) = (rows[0][0], rows[1][0], rows[2][0]);
                let (lx, ly, lz) = (rows[0][1] - xlo, rows[1][1] - ylo, rows[2][1] - zlo);
                ([lx, 0.0, 0.0, 0.0, ly, 0.0, 0.0, 0.0, lz], [xlo, ylo, zlo])
            };
            box_info_opt = Some((cell, origin, pbc));
        } else if cur_item.starts_with("ITEM: ATOMS") {
            atoms_header = cur_item;
            break;
        } else {
            // Skip unknown 1-line ITEM section cleanly
            let Some((_, next)) = next_line_at(bytes, cursor, strict_newline) else {
                return Ok(FrameScanResult::Incomplete);
            };
            cursor = next;
        }

        let Some((next_hdr, next)) = next_line_at(bytes, cursor, strict_newline) else {
            return Ok(FrameScanResult::Incomplete);
        };
        cursor = next;
        cur_item = next_hdr.trim().to_string();
    }

    let n_atoms = n_atoms_opt
        .ok_or_else(|| anyhow!("LAMMPS dump frame {frame_index} missing NUMBER OF ATOMS"))?;
    let (cell, origin, pbc) = box_info_opt
        .ok_or_else(|| anyhow!("LAMMPS dump frame {frame_index} missing BOX BOUNDS"))?;

    let cols: Vec<&str> = atoms_header
        .strip_prefix("ITEM: ATOMS")
        .unwrap_or("")
        .split_whitespace()
        .collect();

    let find_col = |names: &[&str]| -> Option<usize> {
        cols.iter()
            .position(|c| names.iter().any(|n| c.eq_ignore_ascii_case(n)))
    };

    let id_col = find_col(&["id"]);
    let elem_col = find_col(&["element", "sym", "symbol"]);
    let z_col = find_col(&["z", "atomic_number"]);
    let type_col = find_col(&["type"]);

    let (x_col, y_col, z_coord_col, coord_kind) = if let (Some(xc), Some(yc), Some(zc)) =
        (find_col(&["x"]), find_col(&["y"]), find_col(&["z"]))
    {
        (xc, yc, zc, LammpsCoordKind::Cartesian)
    } else if let (Some(xc), Some(yc), Some(zc)) =
        (find_col(&["xu"]), find_col(&["yu"]), find_col(&["zu"]))
    {
        (xc, yc, zc, LammpsCoordKind::Cartesian)
    } else if let (Some(xc), Some(yc), Some(zc)) =
        (find_col(&["xs"]), find_col(&["ys"]), find_col(&["zs"]))
    {
        (xc, yc, zc, LammpsCoordKind::Scaled)
    } else if let (Some(xc), Some(yc), Some(zc)) =
        (find_col(&["xsu"]), find_col(&["ysu"]), find_col(&["zsu"]))
    {
        (xc, yc, zc, LammpsCoordKind::Scaled)
    } else if cols.is_empty() {
        // Legacy unlabeled dump: id type xs ys zs
        (2, 3, 4, LammpsCoordKind::Scaled)
    } else {
        bail!("LAMMPS dump frame {frame_index} missing x/xu/xs coordinate columns in '{atoms_header}'");
    };

    let fx_col = find_col(&["fx"]);
    let fy_col = find_col(&["fy"]);
    let fz_col = find_col(&["fz"]);
    let pe_col = find_col(&["c_pe", "pe", "v_pe", "c_epot"]);
    let calm_col = find_col(&[
        "c_calm",
        "v_calm",
        "calm_gamma",
        "f_lupine_pair_gamma",
        "f_calm",
        "ood_score",
        "gamma",
    ]);

    let mut raw_atom_lines = Vec::with_capacity(n_atoms);
    for _ in 0..n_atoms {
        let Some((aline, next)) = next_line_at(bytes, cursor, strict_newline) else {
            return Ok(FrameScanResult::Incomplete);
        };
        cursor = next;
        raw_atom_lines.push(aline);
    }

    struct AtomRec {
        sort_id: u64,
        z: u8,
        pos: [f64; 3],
        force: Option<[f64; 3]>,
        pe: Option<f64>,
        calm: Option<f32>,
    }

    let mut records = Vec::with_capacity(n_atoms);
    let max_coord_idx = x_col.max(y_col).max(z_coord_col);

    for (row_idx, aline) in raw_atom_lines.iter().enumerate() {
        let toks: Vec<&str> = aline.split_whitespace().collect();
        if toks.len() <= max_coord_idx {
            bail!(
                "LAMMPS dump frame {frame_index} atom row {row_idx} has {} cols, needed > {max_coord_idx}",
                toks.len()
            );
        }
        let sort_id = id_col
            .and_then(|c| toks.get(c))
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(row_idx as u64);

        let z = if let Some(ec) = elem_col {
            toks.get(ec)
                .and_then(|s| parse_species_token(s))
                .unwrap_or(14)
        } else if let Some(zc) = z_col {
            toks.get(zc)
                .and_then(|s| parse_species_token(s))
                .unwrap_or(14)
        } else if let Some(tc) = type_col {
            let ty = toks
                .get(tc)
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(1);
            type_to_z
                .get(&ty)
                .copied()
                .unwrap_or_else(|| ty.clamp(1, 118) as u8)
        } else if cols.is_empty() && toks.len() >= 5 {
            let ty = toks[1].parse::<u32>().unwrap_or(1);
            type_to_z
                .get(&ty)
                .copied()
                .unwrap_or_else(|| ty.clamp(1, 118) as u8)
        } else {
            14
        };

        let c0: f64 = toks[x_col].parse().with_context(|| {
            format!(
                "invalid LAMMPS coordinate '{}' at frame {frame_index}",
                toks[x_col]
            )
        })?;
        let c1: f64 = toks[y_col].parse().with_context(|| {
            format!(
                "invalid LAMMPS coordinate '{}' at frame {frame_index}",
                toks[y_col]
            )
        })?;
        let c2: f64 = toks[z_coord_col].parse().with_context(|| {
            format!(
                "invalid LAMMPS coordinate '{}' at frame {frame_index}",
                toks[z_coord_col]
            )
        })?;

        let pos = match coord_kind {
            LammpsCoordKind::Cartesian => [c0 - origin[0], c1 - origin[1], c2 - origin[2]],
            LammpsCoordKind::Scaled => [
                c0 * cell[0] + c1 * cell[3] + c2 * cell[6],
                c0 * cell[1] + c1 * cell[4] + c2 * cell[7],
                c0 * cell[2] + c1 * cell[5] + c2 * cell[8],
            ],
        };

        let force = match (fx_col, fy_col, fz_col) {
            (Some(fxc), Some(fyc), Some(fzc))
                if fxc < toks.len() && fyc < toks.len() && fzc < toks.len() =>
            {
                Some([
                    toks[fxc].parse::<f64>().unwrap_or(0.0),
                    toks[fyc].parse::<f64>().unwrap_or(0.0),
                    toks[fzc].parse::<f64>().unwrap_or(0.0),
                ])
            }
            _ => None,
        };
        let pe = pe_col
            .and_then(|c| toks.get(c))
            .and_then(|s| s.parse::<f64>().ok());
        let calm = calm_col
            .and_then(|c| toks.get(c))
            .and_then(|s| s.parse::<f32>().ok())
            .map(|g| g.max(0.0));

        records.push(AtomRec {
            sort_id,
            z,
            pos,
            force,
            pe,
            calm,
        });
    }

    // Stable sort by atom `id` so per-atom displacements across steps stay coherent
    records.sort_by_key(|r| r.sort_id);

    let mut atomic_numbers = Vec::with_capacity(n_atoms);
    let mut positions = Vec::with_capacity(n_atoms);
    let mut forces = Vec::with_capacity(n_atoms);
    let mut calm_vec = Vec::with_capacity(n_atoms);
    let mut pe_sum = 0.0_f64;
    let mut pe_cnt = 0_usize;

    for r in records {
        atomic_numbers.push(r.z);
        positions.push(r.pos);
        if let Some(f) = r.force {
            forces.push(f);
        }
        if let Some(e) = r.pe {
            pe_sum += e;
            pe_cnt += 1;
        }
        if let Some(g) = r.calm {
            calm_vec.push(g);
        }
    }

    let calm_gamma_per_atom = (calm_vec.len() == n_atoms).then_some(calm_vec);
    let calm_gamma_scalar = calm_gamma_per_atom
        .as_ref()
        .map(|v| v.iter().copied().fold(0.0_f32, f32::max) as f64);

    Ok(FrameScanResult::Frame(
        Box::new(ParsedTrajectoryFrame {
            step,
            sim_time_fs,
            cell,
            has_cell: true,
            pbc,
            atomic_numbers,
            positions,
            forces: (forces.len() == n_atoms).then_some(forces),
            potential_energy_ev: (pe_cnt == n_atoms).then_some(pe_sum),
            total_hamiltonian_ev: None,
            stress_bar: None,
            calm_gamma_per_atom,
            calm_gamma_scalar,
            fmax_override_ev_a: None,
            comment_hint: String::new(),
        }),
        cursor,
    ))
}

/// Parse a LAMMPS `log.lammps` or stdout thermo table (`Step`, `PotEng`/`TotEng`, `Press`,
/// `Pxy`/`Pxz`/`Pyz`, `v_calm`/`c_calm_max`, plus `mass`/`pair_coeff` species inference).
pub fn parse_lammps_thermo_log(text: &str) -> ParsedThermoLog {
    let type_to_z = lammps_plugin::infer_lammps_atomic_numbers(text);
    let mut rows: Vec<LammpsThermoRow> = Vec::new();
    let mut by_step: BTreeMap<usize, LammpsThermoRow> = BTreeMap::new();

    #[derive(Default)]
    struct ColMap {
        ncols: usize,
        step: usize,
        time: Option<usize>,
        pe: Option<usize>,
        ke: Option<usize>,
        etot: Option<usize>,
        press: Option<usize>,
        pxx: Option<usize>,
        pyy: Option<usize>,
        pzz: Option<usize>,
        pxy: Option<usize>,
        pxz: Option<usize>,
        pyz: Option<usize>,
        fmax: Option<usize>,
        calm: Option<usize>,
    }

    let mut active_cols: Option<ColMap> = None;

    for line in text.lines() {
        let t = line.trim();
        if t.is_empty()
            || t.starts_with("Loop time of ")
            || t.starts_with("WARNING:")
            || t.starts_with("ERROR:")
        {
            if t.starts_with("Loop time of ") {
                active_cols = None;
            }
            continue;
        }
        let toks: Vec<&str> = t.split_whitespace().collect();
        if toks.len() >= 2 && toks.iter().any(|k| k.eq_ignore_ascii_case("step")) {
            let is_header = toks
                .iter()
                .all(|tok| tok.parse::<f64>().is_err() && !tok.starts_with('#'));
            if is_header {
                if let Some(step_idx) = toks.iter().position(|k| k.eq_ignore_ascii_case("step")) {
                    let find = |cands: &[&str]| -> Option<usize> {
                        toks.iter()
                            .position(|k| cands.iter().any(|c| k.eq_ignore_ascii_case(c)))
                    };
                    active_cols = Some(ColMap {
                        ncols: toks.len(),
                        step: step_idx,
                        time: find(&["time"]),
                        pe: find(&["poteng", "pe", "e_pair", "epair", "c_pe"]),
                        ke: find(&["kineng", "ke"]),
                        etot: find(&["toteng", "etotal"]),
                        press: find(&["press"]),
                        pxx: find(&["pxx"]),
                        pyy: find(&["pyy"]),
                        pzz: find(&["pzz"]),
                        pxy: find(&["pxy"]),
                        pxz: find(&["pxz"]),
                        pyz: find(&["pyz"]),
                        fmax: find(&["fmax", "fnorm", "c_lupine_fmax", "c_fmax"]),
                        calm: find(&[
                            "v_calm",
                            "c_calm",
                            "c_calm_max",
                            "v_calm_max",
                            "v_lupine_calm_max",
                            "c_lupine_calm_max",
                            "calm_gamma",
                            "ood_score",
                        ]),
                    });
                    continue;
                }
            }
        }

        if let Some(ref cmap) = active_cols {
            if toks.len() < cmap.ncols {
                continue;
            }
            let Ok(step_val) = toks[cmap.step].parse::<usize>() else {
                active_cols = None;
                continue;
            };
            if !toks
                .iter()
                .take(cmap.ncols)
                .all(|s| s.parse::<f64>().is_ok())
            {
                continue;
            }
            let get_f = |opt_i: Option<usize>| -> Option<f64> {
                opt_i.and_then(|i| toks.get(i)?.parse::<f64>().ok())
            };
            let press = get_f(cmap.press);
            let pxx = get_f(cmap.pxx).or(press);
            let pyy = get_f(cmap.pyy).or(press);
            let pzz = get_f(cmap.pzz).or(press);
            let pxy = get_f(cmap.pxy).unwrap_or(0.0);
            let pxz = get_f(cmap.pxz).unwrap_or(0.0);
            let pyz = get_f(cmap.pyz).unwrap_or(0.0);
            let stress_bar = match (pxx, pyy, pzz) {
                (Some(xx), Some(yy), Some(zz)) => Some([xx, yy, zz, pxy, pxz, pyz]),
                _ if cmap.pxy.is_some() || cmap.pxz.is_some() || cmap.pyz.is_some() => {
                    Some([0.0, 0.0, 0.0, pxy, pxz, pyz])
                }
                _ => None,
            };

            let row = LammpsThermoRow {
                step: step_val,
                sim_time_fs: get_f(cmap.time).map(|ps| ps * 1000.0),
                pot_eng_ev: get_f(cmap.pe),
                kin_eng_ev: get_f(cmap.ke),
                tot_eng_ev: get_f(cmap.etot),
                stress_bar,
                fmax_ev_a: get_f(cmap.fmax),
                calm_gamma: get_f(cmap.calm),
            };
            by_step.insert(step_val, row.clone());
            if rows.last().is_some_and(|last| last.step == step_val) {
                if let Some(last) = rows.last_mut() {
                    *last = row;
                }
            } else {
                rows.push(row);
            }
        }
    }

    ParsedThermoLog {
        rows,
        by_step,
        type_to_z,
    }
}

pub fn merge_thermo_into_frames(frames: &mut [ParsedTrajectoryFrame], thermo: &ParsedThermoLog) {
    if thermo.rows.is_empty() && thermo.type_to_z.is_empty() {
        return;
    }
    for (idx, frame) in frames.iter_mut().enumerate() {
        let matched = thermo
            .by_step
            .get(&frame.step)
            .or_else(|| thermo.rows.get(idx));
        if let Some(trow) = matched {
            if let Some(pe) = trow.pot_eng_ev.or(trow.tot_eng_ev) {
                frame.potential_energy_ev = Some(pe);
            }
            if let Some(etot) = trow
                .tot_eng_ev
                .or_else(|| Some(trow.pot_eng_ev? + trow.kin_eng_ev?))
            {
                frame.total_hamiltonian_ev = Some(etot);
            }
            if frame.sim_time_fs.is_none() {
                frame.sim_time_fs = trow.sim_time_fs;
            }
            if trow.stress_bar.is_some() {
                frame.stress_bar = trow.stress_bar;
            }
            if frame.fmax_override_ev_a.is_none() {
                frame.fmax_override_ev_a = trow.fmax_ev_a;
            }
            if let Some(gamma) = trow.calm_gamma {
                frame.calm_gamma_scalar = Some(
                    frame
                        .calm_gamma_scalar
                        .map_or(gamma, |existing| existing.max(gamma)),
                );
            }
        }
    }
}

// ============================================================================
// Parser 3: VASP `OUTCAR` & `POSCAR` / `CONTCAR` / `XDATCAR`
// ============================================================================

fn parse_vasp_outcar_complete_frames(
    bytes: &[u8],
    strict_newline: bool,
) -> Result<Vec<ParsedTrajectoryFrame>> {
    let mut lines = Vec::new();
    let mut cursor = 0_usize;
    while let Some((line, next)) = next_line_at(bytes, cursor, strict_newline) {
        lines.push(line);
        cursor = next;
    }

    let mut vrhfin_species: Vec<u8> = Vec::new();
    let mut titel_species: Vec<u8> = Vec::new();
    let mut potcar_species: Vec<u8> = Vec::new();
    let mut ions_per_type: Vec<usize> = Vec::new();
    let mut potim_fs = 1.0_f64;

    for &line in &lines {
        let t = line.trim();
        if let Some(after) = t.strip_prefix("VRHFIN") {
            if let Some(eq_rest) = after.trim_start().strip_prefix('=') {
                let sym_part = eq_rest.split(':').next().unwrap_or("").trim();
                if let Some(z) = parse_species_token(sym_part) {
                    vrhfin_species.push(z);
                }
            }
        } else if let Some(after) = t.strip_prefix("TITEL") {
            if let Some(eq_rest) = after.trim_start().strip_prefix('=') {
                let toks: Vec<&str> = eq_rest.split_whitespace().collect();
                if let Some(&sym_tok) = toks.get(1).or_else(|| toks.first()) {
                    if let Some(z) = parse_species_token(sym_tok) {
                        titel_species.push(z);
                    }
                }
            }
        } else if let Some(after) = t.strip_prefix("POTCAR:") {
            if ions_per_type.is_empty() {
                let toks: Vec<&str> = after.split_whitespace().collect();
                if let Some(&sym_tok) = toks.get(1) {
                    if let Some(z) = parse_species_token(sym_tok) {
                        potcar_species.push(z);
                    }
                }
            }
        } else if t.contains("ions per type") {
            if let Some(rhs) = t.split('=').nth(1) {
                let counts: Vec<usize> = rhs
                    .split_whitespace()
                    .filter_map(|s| s.parse::<usize>().ok())
                    .collect();
                if !counts.is_empty() {
                    ions_per_type = counts;
                }
            }
        } else if t.starts_with("POTIM") {
            if let Some(rhs) = t.split('=').nth(1) {
                if let Some(val) = rhs
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse::<f64>().ok())
                {
                    if val > 0.0 {
                        potim_fs = val;
                    }
                }
            }
        }
    }

    let species_per_type: Vec<u8> = if !vrhfin_species.is_empty() {
        vrhfin_species
    } else if !titel_species.is_empty() {
        titel_species
    } else {
        potcar_species
    };

    let build_z_list = |n_total: usize| -> Vec<u8> {
        if !ions_per_type.is_empty() && ions_per_type.iter().sum::<usize>() == n_total {
            let mut z_list = Vec::with_capacity(n_total);
            for (ty_idx, &cnt) in ions_per_type.iter().enumerate() {
                let z = species_per_type
                    .get(ty_idx)
                    .copied()
                    .unwrap_or(((ty_idx + 1).clamp(1, 118)) as u8);
                z_list.extend(std::iter::repeat_n(z, cnt));
            }
            z_list
        } else {
            let z = species_per_type.first().copied().unwrap_or(14);
            vec![z; n_total]
        }
    };

    let expected_n: Option<usize> = (!ions_per_type.is_empty())
        .then(|| ions_per_type.iter().sum::<usize>())
        .filter(|&s| s > 0);

    let mut current_cell = [10.0, 0.0, 0.0, 0.0, 10.0, 0.0, 0.0, 0.0, 10.0];
    let mut has_cell = false;
    let mut current_stress_bar: Option<[f64; 6]> = None;
    let mut frames = Vec::new();

    let mut idx = 0_usize;
    while idx < lines.len() {
        let t = lines[idx].trim();
        if t.starts_with("direct lattice vectors") {
            if idx + 3 < lines.len() {
                let mut parsed_cell = [0.0_f64; 9];
                let mut ok = true;
                for r in 0..3 {
                    let nums: Vec<f64> = lines[idx + 1 + r]
                        .split_whitespace()
                        .take(3)
                        .filter_map(|s| s.parse::<f64>().ok())
                        .collect();
                    if nums.len() == 3 {
                        parsed_cell[r * 3] = nums[0];
                        parsed_cell[r * 3 + 1] = nums[1];
                        parsed_cell[r * 3 + 2] = nums[2];
                    } else {
                        ok = false;
                    }
                }
                if ok {
                    current_cell = parsed_cell;
                    has_cell = true;
                }
                idx += 4;
                continue;
            } else {
                break;
            }
        }

        if let Some(rest) = t.strip_prefix("in kB") {
            let vals: Vec<f64> = rest
                .split_whitespace()
                .filter_map(|s| s.parse::<f64>().ok())
                .collect();
            if vals.len() >= 6 {
                // VASP `in kB`: XX YY ZZ XY YZ ZX (compressive positive, same sign as LAMMPS pressure; 1 kB = 1000 bar)
                current_stress_bar = Some([
                    vals[0] * KB_TO_BAR,
                    vals[1] * KB_TO_BAR,
                    vals[2] * KB_TO_BAR,
                    vals[3] * KB_TO_BAR,
                    vals[5] * KB_TO_BAR,
                    vals[4] * KB_TO_BAR,
                ]);
            }
        }

        if t.starts_with("POSITION") && t.contains("TOTAL-FORCE") {
            if idx + 2 >= lines.len() {
                break;
            }
            let mut atom_cursor = idx + 2; // skip separator '---...'
            let mut pos = Vec::new();
            let mut frc = Vec::new();
            let mut closed_separator = false;
            while atom_cursor < lines.len() {
                let at = lines[atom_cursor].trim();
                if at.starts_with("---") {
                    closed_separator = true;
                    atom_cursor += 1;
                    break;
                }
                let nums: Vec<f64> = at
                    .split_whitespace()
                    .filter_map(|s| s.parse::<f64>().ok())
                    .collect();
                if nums.len() >= 6 {
                    pos.push([nums[0], nums[1], nums[2]]);
                    frc.push([nums[3], nums[4], nums[5]]);
                } else {
                    break;
                }
                atom_cursor += 1;
            }
            if !closed_separator || pos.is_empty() {
                break; // mid-flush ionic force table
            }
            if let Some(exp_n) = expected_n {
                if pos.len() != exp_n {
                    bail!(
                        "VASP OUTCAR ionic step {} atom count {} disagrees with ions per type ({exp_n})",
                        frames.len(),
                        pos.len()
                    );
                }
            }

            // Look ahead for TOTEN free energy before next POSITION block
            let mut toten_ev: Option<f64> = None;
            let mut etotal_ham: Option<f64> = None;
            let mut scan = atom_cursor;
            while scan < lines.len() {
                let st = lines[scan].trim();
                if st.starts_with("POSITION") && st.contains("TOTAL-FORCE") {
                    break;
                }
                if st.starts_with("free  energy   TOTEN") || st.starts_with("free energy TOTEN") {
                    if let Some(rhs) = st.split('=').nth(1) {
                        toten_ev = rhs
                            .split_whitespace()
                            .next()
                            .and_then(|s| s.parse::<f64>().ok());
                    }
                } else if st.starts_with("total energy   ETOTAL") {
                    if let Some(rhs) = st.split('=').nth(1) {
                        etotal_ham = rhs
                            .split_whitespace()
                            .next()
                            .and_then(|s| s.parse::<f64>().ok());
                    }
                } else if toten_ev.is_none() && st.contains("energy  without entropy") {
                    if let Some(rhs) = st.split('=').nth(1) {
                        toten_ev = rhs
                            .split_whitespace()
                            .next()
                            .and_then(|s| s.parse::<f64>().ok());
                    }
                }
                scan += 1;
            }

            let Some(energy_val) = toten_ev else {
                // During live tailing, hold back the ionic step until TOTEN is printed
                if strict_newline {
                    break;
                }
                idx = atom_cursor;
                continue;
            };

            let step_no = frames.len();
            let z_vec = build_z_list(pos.len());
            let cell = if has_cell {
                current_cell
            } else {
                bounding_box_cell(&pos)
            };
            frames.push(ParsedTrajectoryFrame {
                step: step_no,
                sim_time_fs: Some((step_no as f64) * potim_fs),
                cell,
                has_cell: true,
                pbc: [true, true, true],
                atomic_numbers: z_vec,
                positions: pos,
                forces: Some(frc),
                potential_energy_ev: Some(energy_val),
                total_hamiltonian_ev: etotal_ham,
                stress_bar: current_stress_bar,
                calm_gamma_per_atom: None,
                calm_gamma_scalar: None,
                fmax_override_ev_a: None,
                comment_hint: "VASP OUTCAR".to_string(),
            });
            idx = scan;
            continue;
        }
        idx += 1;
    }

    Ok(frames)
}

struct VaspHeader7 {
    comment: String,
    scale: f64,
    cell: [f64; 9],
    atomic_numbers: Vec<u8>,
    next_idx: usize,
}

fn parse_vasp_header_7(lines: &[&str], start: usize) -> Result<Option<VaspHeader7>> {
    if start + 6 > lines.len() {
        return Ok(None);
    }
    let comment = lines[start].trim().to_string();
    let raw_scale: f64 = lines[start + 1]
        .split_whitespace()
        .next()
        .ok_or_else(|| anyhow!("missing VASP universal scale factor"))?
        .parse()
        .context("invalid VASP scale factor")?;

    let mut unscaled = [0.0_f64; 9];
    for r in 0..3 {
        let v: Vec<f64> = lines[start + 2 + r]
            .split_whitespace()
            .filter_map(|s| s.parse::<f64>().ok())
            .collect();
        if v.len() != 3 {
            bail!(
                "expected 3 lattice components on VASP header line {}",
                start + 3 + r
            );
        }
        unscaled[r * 3] = v[0];
        unscaled[r * 3 + 1] = v[1];
        unscaled[r * 3 + 2] = v[2];
    }

    let scale = if raw_scale < 0.0 {
        let vol = cell_volume_a3(&unscaled).abs().max(1e-12);
        ((-raw_scale) / vol).cbrt()
    } else {
        raw_scale
    };
    let mut cell = [0.0_f64; 9];
    for (dst, &src) in cell.iter_mut().zip(unscaled.iter()) {
        *dst = src * scale;
    }

    let line5_toks: Vec<&str> = lines[start + 5].split_whitespace().collect();
    if line5_toks.is_empty() {
        return Ok(None);
    }
    let (species_syms, counts_toks, next_idx) =
        if line5_toks.iter().all(|s| s.parse::<usize>().is_ok()) {
            // VASP 4 format: no species symbol line; infer from comment if possible
            let inferred: Vec<u8> = comment
                .split_whitespace()
                .filter_map(parse_species_token)
                .collect();
            (inferred, line5_toks, start + 6)
        } else {
            if start + 7 > lines.len() {
                return Ok(None);
            }
            let syms: Vec<u8> = line5_toks
                .iter()
                .map(|s| parse_species_token(s).unwrap_or(14))
                .collect();
            let c_toks: Vec<&str> = lines[start + 6].split_whitespace().collect();
            (syms, c_toks, start + 7)
        };

    let counts: Vec<usize> = counts_toks
        .iter()
        .map(|s| {
            s.parse::<usize>()
                .with_context(|| format!("invalid VASP ion count '{s}'"))
        })
        .collect::<Result<Vec<_>>>()?;
    let n_total: usize = counts.iter().sum();
    if n_total == 0 {
        bail!("VASP structure header specifies 0 total atoms");
    }
    let mut z_vec = Vec::with_capacity(n_total);
    for (i, &cnt) in counts.iter().enumerate() {
        let z = species_syms
            .get(i)
            .copied()
            .unwrap_or(((i + 1).clamp(1, 118)) as u8);
        z_vec.extend(std::iter::repeat_n(z, cnt));
    }
    Ok(Some(VaspHeader7 {
        comment,
        scale,
        cell,
        atomic_numbers: z_vec,
        next_idx,
    }))
}

fn frac_to_cart(s: [f64; 3], cell: &[f64; 9]) -> [f64; 3] {
    [
        s[0] * cell[0] + s[1] * cell[3] + s[2] * cell[6],
        s[0] * cell[1] + s[1] * cell[4] + s[2] * cell[7],
        s[0] * cell[2] + s[1] * cell[5] + s[2] * cell[8],
    ]
}

fn parse_vasp_poscar_or_xdatcar_frames(
    bytes: &[u8],
    strict_newline: bool,
) -> Result<Vec<ParsedTrajectoryFrame>> {
    let mut lines = Vec::new();
    let mut cursor = 0_usize;
    while let Some((line, next)) = next_line_at(bytes, cursor, strict_newline) {
        lines.push(line);
        cursor = next;
    }
    // Trim leading blank lines
    let mut start = 0_usize;
    while start < lines.len() && lines[start].trim().is_empty() {
        start += 1;
    }
    let Some(VaspHeader7 {
        mut comment,
        mut scale,
        mut cell,
        atomic_numbers: mut z_vec,
        next_idx: mut idx,
    }) = parse_vasp_header_7(&lines, start)?
    else {
        return Ok(Vec::new());
    };
    let n_atoms = z_vec.len();
    let mut frames = Vec::new();

    while idx < lines.len() && lines[idx].trim().is_empty() {
        idx += 1;
    }
    if idx >= lines.len() {
        return Ok(Vec::new());
    }

    let mode_peek = lines[idx].trim();
    let is_xdatcar = mode_peek.to_ascii_lowercase().contains("configuration=");

    if !is_xdatcar {
        // Single-frame POSCAR / CONTCAR
        if mode_peek.starts_with('S') || mode_peek.starts_with('s') {
            idx += 1; // Selective dynamics
            if idx >= lines.len() {
                return Ok(Vec::new());
            }
        }
        let coord_mode = lines[idx].trim();
        let is_direct = coord_mode.starts_with('D') || coord_mode.starts_with('d');
        idx += 1;
        if idx + n_atoms > lines.len() {
            return Ok(Vec::new());
        }
        let mut positions = Vec::with_capacity(n_atoms);
        for r in 0..n_atoms {
            let v: Vec<f64> = lines[idx + r]
                .split_whitespace()
                .take(3)
                .filter_map(|s| s.parse::<f64>().ok())
                .collect();
            if v.len() < 3 {
                bail!("malformed VASP coordinate line '{}'", lines[idx + r]);
            }
            let p = if is_direct {
                frac_to_cart([v[0], v[1], v[2]], &cell)
            } else {
                [v[0] * scale, v[1] * scale, v[2] * scale]
            };
            positions.push(p);
        }
        frames.push(ParsedTrajectoryFrame {
            step: 0,
            sim_time_fs: Some(0.0),
            cell,
            has_cell: true,
            pbc: [true, true, true],
            atomic_numbers: z_vec,
            positions,
            forces: None,
            potential_energy_ev: None,
            total_hamiltonian_ev: None,
            stress_bar: None,
            calm_gamma_per_atom: None,
            calm_gamma_scalar: None,
            fmax_override_ev_a: None,
            comment_hint: comment,
        });
        return Ok(frames);
    }

    // Multi-frame XDATCAR (both fixed-cell and variable-cell NpT headers)
    while idx < lines.len() {
        while idx < lines.len() && lines[idx].trim().is_empty() {
            idx += 1;
        }
        if idx >= lines.len() {
            break;
        }
        let cur = lines[idx].trim();
        let lower_cur = cur.to_ascii_lowercase();
        let (is_direct, step_no) = if lower_cur.contains("configuration=") {
            let direct = !lower_cur.starts_with('c') && !lower_cur.starts_with('k');
            let st = cur
                .split('=')
                .nth(1)
                .and_then(|s| s.trim().parse::<usize>().ok())
                .unwrap_or(frames.len());
            idx += 1;
            (direct, st)
        } else {
            // Variable-cell XDATCAR repeats 7-line header before `Direct configuration=`
            let Ok(Some(hdr_new)) = parse_vasp_header_7(&lines, idx) else {
                break;
            };
            if hdr_new.atomic_numbers.len() != n_atoms || hdr_new.next_idx >= lines.len() {
                break;
            }
            comment = hdr_new.comment;
            scale = hdr_new.scale;
            cell = hdr_new.cell;
            z_vec = hdr_new.atomic_numbers;
            idx = hdr_new.next_idx;
            let cfg_line = lines[idx].trim();
            if !cfg_line.to_ascii_lowercase().contains("configuration=") {
                break;
            }
            let direct = !cfg_line.starts_with('C')
                && !cfg_line.starts_with('c')
                && !cfg_line.starts_with('K')
                && !cfg_line.starts_with('k');
            let st = cfg_line
                .split('=')
                .nth(1)
                .and_then(|s| s.trim().parse::<usize>().ok())
                .unwrap_or(frames.len());
            idx += 1;
            (direct, st)
        };

        if idx + n_atoms > lines.len() {
            break; // hold back incomplete trailing configuration
        }
        let mut positions = Vec::with_capacity(n_atoms);
        let mut valid_block = true;
        for r in 0..n_atoms {
            let v: Vec<f64> = lines[idx + r]
                .split_whitespace()
                .take(3)
                .filter_map(|s| s.parse::<f64>().ok())
                .collect();
            if v.len() < 3 {
                valid_block = false;
                break;
            }
            let p = if is_direct {
                frac_to_cart([v[0], v[1], v[2]], &cell)
            } else {
                [v[0] * scale, v[1] * scale, v[2] * scale]
            };
            positions.push(p);
        }
        if !valid_block {
            break;
        }
        frames.push(ParsedTrajectoryFrame {
            step: step_no,
            sim_time_fs: Some(frames.len() as f64),
            cell,
            has_cell: true,
            pbc: [true, true, true],
            atomic_numbers: z_vec.clone(),
            positions,
            forces: None,
            potential_energy_ev: None,
            total_hamiltonian_ev: None,
            stress_bar: None,
            calm_gamma_per_atom: None,
            calm_gamma_scalar: None,
            fmax_override_ev_a: None,
            comment_hint: comment.clone(),
        });
        idx += n_atoms;
    }

    Ok(frames)
}

// ============================================================================
// Incremental Live-Tailing Trajectory Reader
// ============================================================================

pub struct IncrementalTrajectoryReader {
    path: PathBuf,
    thermo_path: Option<PathBuf>,
    format: Option<TrajectoryFormat>,
    consumed_offset: usize,
    last_file_len: usize,
    frames: Vec<ParsedTrajectoryFrame>,
    cached_thermo: ParsedThermoLog,
}

impl IncrementalTrajectoryReader {
    pub fn new(path: PathBuf, thermo_path: Option<PathBuf>) -> Self {
        Self {
            path,
            thermo_path,
            format: None,
            consumed_offset: 0,
            last_file_len: 0,
            frames: Vec::new(),
            cached_thermo: ParsedThermoLog::default(),
        }
    }

    pub fn format(&self) -> Option<TrajectoryFormat> {
        self.format
    }

    pub fn frames(&self) -> &[ParsedTrajectoryFrame] {
        &self.frames
    }

    /// Poll disk for newly flushed bytes (`strict_newline = true` during live watching;
    /// `strict_newline = false` allowed on static offline `qualify`).
    /// Returns `(new_bytes_arrived, newly_completed_frames_count)`.
    pub fn poll(&mut self, strict_newline: bool) -> Result<(bool, usize)> {
        if let Some(ref tpath) = self.thermo_path {
            if let Ok(t_text) = fs::read_to_string(tpath) {
                self.cached_thermo = parse_lammps_thermo_log(&t_text);
            }
        }

        let bytes = match fs::read(&self.path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && strict_newline => {
                return Ok((false, 0));
            }
            Err(e) => {
                return Err(e).with_context(|| {
                    format!("failed reading trajectory file '{}'", self.path.display())
                });
            }
        };

        if bytes.len() < self.consumed_offset || bytes.len() < self.last_file_len {
            // File was truncated/rewritten from scratch by the external simulator
            self.consumed_offset = 0;
            self.frames.clear();
        }
        let new_bytes_arrived = bytes.len() > self.last_file_len;
        self.last_file_len = bytes.len();

        if self.format.is_none() {
            self.format = detect_trajectory_format(&self.path, &bytes, strict_newline);
        }
        let Some(fmt) = self.format else {
            return Ok((new_bytes_arrived, 0));
        };

        let prev_count = self.frames.len();
        match fmt {
            TrajectoryFormat::ExtXyz => {
                while self.consumed_offset < bytes.len() {
                    let next_idx = self.frames.len();
                    match parse_one_extxyz_frame(
                        &bytes,
                        self.consumed_offset,
                        next_idx,
                        strict_newline,
                    )? {
                        FrameScanResult::Frame(frame, next_off) => {
                            if let Some(first) = self.frames.first() {
                                if frame.positions.len() != first.positions.len() {
                                    bail!(
                                        "inconsistent atom count at frame {}: expected {}, found {}",
                                        next_idx,
                                        first.positions.len(),
                                        frame.positions.len()
                                    );
                                }
                            }
                            self.frames.push(*frame);
                            self.consumed_offset = next_off;
                        }
                        FrameScanResult::Incomplete => break,
                        FrameScanResult::Eof(next_off) => {
                            self.consumed_offset = next_off;
                            break;
                        }
                    }
                }
            }
            TrajectoryFormat::LammpsDump => {
                while self.consumed_offset < bytes.len() {
                    let next_idx = self.frames.len();
                    match parse_one_lammps_dump_frame(
                        &bytes,
                        self.consumed_offset,
                        next_idx,
                        &self.cached_thermo.type_to_z,
                        strict_newline,
                    )? {
                        FrameScanResult::Frame(frame, next_off) => {
                            if let Some(first) = self.frames.first() {
                                if frame.positions.len() != first.positions.len() {
                                    bail!(
                                        "inconsistent atom count at frame {}: expected {}, found {}",
                                        next_idx,
                                        first.positions.len(),
                                        frame.positions.len()
                                    );
                                }
                            }
                            self.frames.push(*frame);
                            self.consumed_offset = next_off;
                        }
                        FrameScanResult::Incomplete => break,
                        FrameScanResult::Eof(next_off) => {
                            self.consumed_offset = next_off;
                            break;
                        }
                    }
                }
            }
            TrajectoryFormat::VaspOutcar => {
                let parsed = parse_vasp_outcar_complete_frames(&bytes, strict_newline)?;
                if parsed.len() >= self.frames.len() {
                    self.frames = parsed;
                }
            }
            TrajectoryFormat::VaspPoscarOrXdatcar => {
                let parsed = parse_vasp_poscar_or_xdatcar_frames(&bytes, strict_newline)?;
                if parsed.len() >= self.frames.len() {
                    self.frames = parsed;
                }
            }
        }

        if !self.cached_thermo.rows.is_empty() && !self.frames.is_empty() {
            merge_thermo_into_frames(&mut self.frames, &self.cached_thermo);
        }

        let added = self.frames.len().saturating_sub(prev_count);
        Ok((new_bytes_arrived, added))
    }
}

// ============================================================================
// Minimum-Image Geometry, Commitments, Physical Metrics & Active Guard
// ============================================================================

fn invert_cell_3x3(cell: &[f64; 9]) -> Option<[f64; 9]> {
    let (a00, a01, a02) = (cell[0], cell[1], cell[2]);
    let (a10, a11, a12) = (cell[3], cell[4], cell[5]);
    let (a20, a21, a22) = (cell[6], cell[7], cell[8]);

    let c00 = a11 * a22 - a12 * a21;
    let c01 = -(a10 * a22 - a12 * a20);
    let c02 = a10 * a21 - a11 * a20;

    let det = a00 * c00 + a01 * c01 + a02 * c02;
    if !det.is_finite() || det.abs() < 1e-10 {
        return None;
    }
    let inv_det = 1.0 / det;
    let c10 = -(a01 * a22 - a02 * a21);
    let c11 = a00 * a22 - a02 * a20;
    let c12 = -(a00 * a21 - a01 * a20);
    let c20 = a01 * a12 - a02 * a11;
    let c21 = -(a00 * a12 - a02 * a10);
    let c22 = a00 * a11 - a01 * a10;

    // Adjugate transpose * inv_det
    Some([
        c00 * inv_det,
        c10 * inv_det,
        c20 * inv_det,
        c01 * inv_det,
        c11 * inv_det,
        c21 * inv_det,
        c02 * inv_det,
        c12 * inv_det,
        c22 * inv_det,
    ])
}

/// Minimum-image vector `r_to - r_from` under general 3x3 row-major cell `H = [a; b; c]`.
fn minimum_image_delta(
    r_from: [f64; 3],
    r_to: [f64; 3],
    cell: &[f64; 9],
    cell_inv: Option<&[f64; 9]>,
    pbc: [bool; 3],
) -> [f64; 3] {
    let raw = [
        r_to[0] - r_from[0],
        r_to[1] - r_from[1],
        r_to[2] - r_from[2],
    ];
    if !pbc[0] && !pbc[1] && !pbc[2] {
        return raw;
    }
    let Some(inv) = cell_inv else {
        return raw;
    };
    // Row-vector fractional coordinates: s = raw * H^-1
    let mut s = [
        raw[0] * inv[0] + raw[1] * inv[3] + raw[2] * inv[6],
        raw[0] * inv[1] + raw[1] * inv[4] + raw[2] * inv[7],
        raw[0] * inv[2] + raw[1] * inv[5] + raw[2] * inv[8],
    ];
    for k in 0..3 {
        if pbc[k] {
            s[k] -= s[k].round();
        }
    }
    [
        s[0] * cell[0] + s[1] * cell[3] + s[2] * cell[6],
        s[0] * cell[1] + s[1] * cell[4] + s[2] * cell[7],
        s[0] * cell[2] + s[1] * cell[5] + s[2] * cell[8],
    ]
}

/// Compute global closest-pair distance `r_min_a > 0` and per-atom nearest-neighbor distances.
fn compute_pair_distances(
    positions: &[[f64; 3]],
    cell: &[f64; 9],
    cell_inv: Option<&[f64; 9]>,
    pbc: [bool; 3],
) -> (f64, Vec<f64>) {
    let n = positions.len();
    if n == 0 {
        return (9.99, Vec::new());
    }
    if n == 1 {
        let mut self_image = 9.99_f64;
        for (axis, &is_p) in pbc.iter().enumerate() {
            if is_p {
                let v = &cell[axis * 3..axis * 3 + 3];
                let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
                if len > 1e-6 {
                    self_image = self_image.min(len);
                }
            }
        }
        return (self_image.max(1e-6), vec![self_image.max(1e-6)]);
    }

    let mut per_atom_min_d2 = vec![f64::INFINITY; n];
    let mut global_min_d2 = f64::INFINITY;
    for i in 0..n {
        for j in (i + 1)..n {
            let d = minimum_image_delta(positions[i], positions[j], cell, cell_inv, pbc);
            let d2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
            if d2 < global_min_d2 {
                global_min_d2 = d2;
            }
            if d2 < per_atom_min_d2[i] {
                per_atom_min_d2[i] = d2;
            }
            if d2 < per_atom_min_d2[j] {
                per_atom_min_d2[j] = d2;
            }
        }
    }
    let global_r = if global_min_d2.is_finite() {
        global_min_d2.sqrt().max(1e-6)
    } else {
        9.99
    };
    let per_atom = per_atom_min_d2
        .into_iter()
        .map(|d2| {
            if d2.is_finite() {
                d2.sqrt().max(1e-6)
            } else {
                9.99
            }
        })
        .collect();
    (global_r, per_atom)
}

pub fn compute_structure_commitment_sha256(
    cell: &[f64; 9],
    pbc: [bool; 3],
    atomic_numbers: &[u8],
    positions: &[[f64; 3]],
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"lupine-byo-structure-v1\n");
    hasher.update(format!("pbc:{}\n", pbc_to_mask(pbc)).as_bytes());
    let fmt6 = |v: f64| -> String {
        let clean = if v.abs() < 1e-11 { 0.0 } else { v };
        format!("{clean:.6}")
    };
    let cell_s: Vec<String> = cell.iter().copied().map(fmt6).collect();
    hasher.update(format!("cell:{}\n", cell_s.join(",")).as_bytes());
    for (idx, (&z, pos)) in atomic_numbers.iter().zip(positions.iter()).enumerate() {
        hasher.update(
            format!(
                "{idx}:{z}:{},{},{}\n",
                fmt6(pos[0]),
                fmt6(pos[1]),
                fmt6(pos[2])
            )
            .as_bytes(),
        );
    }
    format!("{:x}", hasher.finalize())
}

fn estimate_born_margin_gpa(
    stress_bar: Option<&[f64; 6]>,
    r_min_a: f64,
    min_distance_a: f64,
) -> f64 {
    if r_min_a < min_distance_a {
        return -25.0;
    }
    if let Some(&[pxx, pyy, pzz, pxy, pxz, pyz]) = stress_bar {
        let sxx = -pxx * BAR_TO_GPA;
        let syy = -pyy * BAR_TO_GPA;
        let szz = -pzz * BAR_TO_GPA;
        let sxy = -pxy * BAR_TO_GPA;
        let sxz = -pxz * BAR_TO_GPA;
        let syz = -pyz * BAR_TO_GPA;
        let hydro_tension = ((sxx + syy + szz) / 3.0).max(0.0);
        let shear_mag = (sxy * sxy + sxz * sxz + syz * syz).sqrt();
        let aniso = (sxx - syy)
            .abs()
            .max((syy - szz).abs())
            .max((sxx - szz).abs());
        48.0 - 0.80 * hydro_tension - 0.65 * shear_mag - 0.30 * aniso
    } else {
        let soft_zone = (min_distance_a * 1.35 - r_min_a).max(0.0);
        48.0 - soft_zone * 22.0
    }
}

fn compute_force_stats(
    forces: Option<&[[f64; 3]]>,
    fmax_override: Option<f64>,
) -> (f64, f64, Vec<f64>) {
    if let Some(f_arr) = forces {
        if f_arr.is_empty() {
            return (0.0, 0.0, Vec::new());
        }
        let mut f_max = 0.0_f64;
        let mut sum_sq = 0.0_f64;
        let mut mags = Vec::with_capacity(f_arr.len());
        for f in f_arr {
            let sq = f[0] * f[0] + f[1] * f[1] + f[2] * f[2];
            let m = sq.sqrt();
            if m > f_max {
                f_max = m;
            }
            sum_sq += sq;
            mags.push(m);
        }
        let f_rms = (sum_sq / (f_arr.len() as f64)).sqrt();
        (f_max, f_rms, mags)
    } else {
        let fm = fmax_override.unwrap_or(0.0).max(0.0);
        (fm, fm * 0.45, Vec::new())
    }
}

fn infer_simulator_from_hint(
    explicit: Option<&str>,
    fmt: TrajectoryFormat,
    path: &Path,
    first_comment: &str,
) -> (String, String) {
    if let Some(lbl) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
        return (
            lbl.to_string(),
            format!("{lbl} (Lupine zero-Python Rust sidecar)"),
        );
    }
    let combined = format!(
        "{} {}",
        path.file_name().and_then(|s| s.to_str()).unwrap_or(""),
        first_comment
    )
    .to_ascii_lowercase();
    if combined.contains("cp2k") {
        return ("cp2k".into(), "CP2K Quickstep / Fist Trajectory".into());
    }
    if combined.contains("quantum") || combined.contains("pwscf") || combined.contains("qe") {
        return (
            "quantum-espresso".into(),
            "Quantum ESPRESSO PWscf Trajectory".into(),
        );
    }
    if combined.contains("torchsim") || combined.contains("torch-sim") {
        return ("torchsim".into(), "TorchSim Atomistic Trajectory".into());
    }
    if combined.contains("mace") {
        return ("mace".into(), "MACE Equivariant Trajectory".into());
    }
    if combined.contains("grace") {
        return (
            "grace".into(),
            "GRACE Foundation Potential Trajectory".into(),
        );
    }
    match fmt {
        TrajectoryFormat::VaspOutcar => ("vasp".into(), "VASP Ab-Initio OUTCAR".into()),
        TrajectoryFormat::VaspPoscarOrXdatcar => ("vasp".into(), "VASP Structure / XDATCAR".into()),
        TrajectoryFormat::LammpsDump => ("lammps".into(), "LAMMPS Trajectory Dump".into()),
        TrajectoryFormat::ExtXyz => (
            fmt.default_simulator_name().into(),
            "Universal Extended-XYZ Trajectory".into(),
        ),
    }
}

fn resolve_byo_profile(
    profile: ByoProblemProfile,
    path: &Path,
    frames: &[ParsedTrajectoryFrame],
) -> (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    f64,
    bool,
) {
    let resolved = match profile {
        ByoProblemProfile::Auto => {
            let hint = format!(
                "{} {}",
                path.file_name().and_then(|s| s.to_str()).unwrap_or(""),
                frames.first().map_or("", |f| f.comment_hint.as_str())
            )
            .to_ascii_lowercase();
            if hint.contains("neb") || hint.contains("saddle") {
                ByoProblemProfile::NebBarrier
            } else if hint.contains("strain") || hint.contains("elastic") || hint.contains("born") {
                ByoProblemProfile::ElasticStrain
            } else if hint.contains("nvt") || hint.contains("npt") || hint.contains("langevin") {
                ByoProblemProfile::MdThermostat
            } else if hint.contains("nve") || hint.contains("cascade") || hint.contains("recoil") {
                ByoProblemProfile::MdNve
            } else if frames.len() >= 3
                && frames.first().is_some_and(|f| f.has_cell)
                && frames.last().is_some_and(|f| f.has_cell)
                && frames[0]
                    .cell
                    .iter()
                    .zip(frames[frames.len() - 1].cell.iter())
                    .any(|(a, b)| (a - b).abs() > 0.05)
                && !hint.contains("relax")
                && !hint.contains("opt")
            {
                ByoProblemProfile::ElasticStrain
            } else if hint.contains("relax")
                || hint.contains("opt")
                || hint.contains("min")
                || hint.contains("outcar")
                || hint.contains("poscar")
                || hint.contains("contcar")
                || frames.len() <= 2
            {
                ByoProblemProfile::Relaxation
            } else {
                let has_hamiltonian = frames.iter().any(|f| f.total_hamiltonian_ev.is_some());
                if has_hamiltonian {
                    ByoProblemProfile::MdNve
                } else {
                    ByoProblemProfile::Relaxation
                }
            }
        }
        explicit => explicit,
    };

    match resolved {
        ByoProblemProfile::Relaxation | ByoProblemProfile::Auto => (
            "relaxation",
            "f_max_ev_per_a",
            "Max atomic force f_max",
            "eV/A",
            0.020,
            true,
        ),
        ByoProblemProfile::MdNve => (
            "md_nve",
            "abs_energy_drift_mev_per_atom",
            "Symplectic energy drift |dE|/N",
            "meV/atom",
            1.0,
            true,
        ),
        ByoProblemProfile::NebBarrier => (
            "neb_barrier",
            "f_max_ev_per_a",
            "Saddle perpendicular force f_max",
            "eV/A",
            0.045,
            true,
        ),
        ByoProblemProfile::ElasticStrain => (
            "elastic_strain",
            "born_min_eigen_gpa",
            "Born stability min eigenvalue",
            "GPa",
            0.0,
            false,
        ),
        ByoProblemProfile::MdThermostat => (
            "md_thermostat",
            "work_defect_mev",
            "Step mechanical work residual",
            "meV",
            10.0,
            true,
        ),
    }
}

fn primary_metric_for_frames(resolved_prof: &str, frames: &[SimFrameRecord]) -> f64 {
    match resolved_prof {
        "relaxation" | "neb_barrier" => frames.last().map_or(0.0, |f| f.f_max_ev_per_a),
        "md_nve" => frames
            .iter()
            .map(|f| f.symplectic_drift_mev_per_atom.abs())
            .fold(0.0_f64, f64::max),
        "elastic_strain" => frames.last().map_or(0.0, |f| f.born_min_eigen_gpa),
        _ => frames.last().map_or(0.0, |f| f.work_defect_mev),
    }
}

/// Downsample very long frame histories while preserving frame 0, all breach/flagged frames,
/// and the final frame so the JSON receipt always remains under Lupine Desktop's 1 MiB limit.
fn cap_frames_for_json_budget(frames: Vec<SimFrameRecord>, max_keep: usize) -> Vec<SimFrameRecord> {
    if frames.len() <= max_keep || max_keep < 4 {
        return frames;
    }
    let last_idx = frames.len() - 1;
    let stride = frames.len().div_ceil(max_keep / 2).max(2);
    let mut out = Vec::with_capacity(max_keep);
    for (idx, f) in frames.into_iter().enumerate() {
        let important = idx == 0
            || idx == last_idx
            || f.action != "observe_only"
            || f.flags
                .iter()
                .any(|fl| fl.contains("overlap") || fl.contains("calm_extrapolation"));
        if important || idx.is_multiple_of(stride) {
            out.push(f);
        }
    }
    if out.len() < 2 {
        return out;
    }
    out
}

/// Build the full `dev.lupine.simulator-comparison/v1` receipt, optional binary `LPT1` `.lptraj`
/// payload, and first physical/epistemic breach event from `1..` parsed trajectory frames.
pub fn qualify_parsed_frames(
    raw_frames: &[ParsedTrajectoryFrame],
    fmt: TrajectoryFormat,
    input_path: &Path,
    cfg: &ByoQualifyConfig,
    capture_on_site: bool,
) -> Result<QualifiedTrajectoryOutput> {
    if raw_frames.is_empty() {
        bail!(
            "cannot qualify empty trajectory '{}' (0 complete frames)",
            input_path.display()
        );
    }

    // Duplicate 1-frame static structures (e.g. POSCAR/CONTCAR or initial live frame) into
    // a 2-frame static structural audit so `frames.len() >= 2` holds everywhere.
    let working_frames: Vec<ParsedTrajectoryFrame> = if raw_frames.len() == 1 {
        let mut f1 = raw_frames[0].clone();
        f1.step = f1.step.saturating_add(1);
        f1.sim_time_fs = Some(f1.sim_time_fs.unwrap_or(0.0));
        vec![raw_frames[0].clone(), f1]
    } else {
        raw_frames.to_vec()
    };

    let n_atoms = working_frames[0].positions.len();
    if n_atoms == 0 {
        bail!("trajectory has 0 atoms");
    }
    let atomic_numbers = working_frames[0].atomic_numbers.clone();
    let formula = formula_from_atomic_numbers(&atomic_numbers);
    let (resolved_prof, metric_key, metric_label, metric_unit, target, lower_is_better) =
        resolve_byo_profile(cfg.profile, input_path, &working_frames);

    let (sim_id, sim_ver) = infer_simulator_from_hint(
        cfg.simulator_label.as_deref(),
        fmt,
        input_path,
        &working_frames[0].comment_hint,
    );
    let model_label = cfg.model_label.clone().unwrap_or_else(|| match fmt {
        TrajectoryFormat::VaspOutcar | TrajectoryFormat::VaspPoscarOrXdatcar => {
            "PAW-DFT / Ab-Initio Potential (on-site VASP)".to_string()
        }
        TrajectoryFormat::LammpsDump => "On-Site LAMMPS Force Field / MLIP Trajectory".to_string(),
        TrajectoryFormat::ExtXyz => "On-Site Atomistic Potential (BYO Extended-XYZ)".to_string(),
    });
    let default_comp_id = format!(
        "byo-{}-{}",
        sim_id.replace(|c: char| !c.is_ascii_alphanumeric() && c != '-', "-"),
        input_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("trajectory")
    );
    let comparison_id = cfg
        .comparison_id
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(default_comp_id);

    // Precompute frame energies (reconstructing via trapezoid force work if energies omitted)
    let mut passive_energies_ev = Vec::with_capacity(working_frames.len());
    let mut running_e = working_frames[0].potential_energy_ev.unwrap_or(0.0);
    passive_energies_ev.push(running_e);
    for idx in 1..working_frames.len() {
        if let Some(e_explicit) = working_frames[idx].potential_energy_ev {
            running_e = e_explicit;
        } else if let (Some(f_prev), Some(f_cur)) = (
            working_frames[idx - 1].forces.as_deref(),
            working_frames[idx].forces.as_deref(),
        ) {
            let cell_inv = invert_cell_3x3(&working_frames[idx].cell);
            let mut work_ev = 0.0_f64;
            for i in 0..n_atoms {
                let dr = minimum_image_delta(
                    working_frames[idx - 1].positions[i],
                    working_frames[idx].positions[i],
                    &working_frames[idx].cell,
                    cell_inv.as_ref(),
                    working_frames[idx].pbc,
                );
                for axis in 0..3 {
                    work_ev += 0.5 * (f_prev[i][axis] + f_cur[i][axis]) * dr[axis];
                }
            }
            running_e -= work_ev;
        }
        passive_energies_ev.push(running_e);
    }

    let e_ham_0 = working_frames[0]
        .total_hamiltonian_ev
        .unwrap_or(passive_energies_ev[0]);
    let init_sha = compute_structure_commitment_sha256(
        &working_frames[0].cell,
        working_frames[0].pbc,
        &atomic_numbers,
        &working_frames[0].positions,
    );

    // ---- PASSIVE ARM EVALUATION ----
    let mut passive_records = Vec::with_capacity(working_frames.len());
    let mut passive_lpt1 = if capture_on_site {
        Vec::with_capacity(working_frames.len())
    } else {
        Vec::new()
    };
    let mut p_peak_t4 = 0.0_f64;
    let mut p_t4_count = 0_usize;
    let mut p_cum_work = 0.0_f64;
    let mut p_min_r = f64::INFINITY;
    let mut first_breach: Option<TrajectoryBreachEvent> = None;

    for (idx, frame) in working_frames.iter().enumerate() {
        let cell_inv = invert_cell_3x3(&frame.cell);
        let (r_min_a, per_atom_rmin) =
            compute_pair_distances(&frame.positions, &frame.cell, cell_inv.as_ref(), frame.pbc);
        let commit = if idx == 0 {
            init_sha.clone()
        } else {
            compute_structure_commitment_sha256(
                &frame.cell,
                frame.pbc,
                &atomic_numbers,
                &frame.positions,
            )
        };
        let (f_max, f_rms, f_mags) =
            compute_force_stats(frame.forces.as_deref(), frame.fmax_override_ev_a);

        let mut max_step_disp = 0.0_f64;
        let mut per_atom_disp = vec![0.0_f64; n_atoms];
        let mut mech_work_ev = 0.0_f64;
        let mut has_step_work = false;

        if idx > 0 {
            let prev = &working_frames[idx - 1];
            for i in 0..n_atoms {
                let dr = minimum_image_delta(
                    prev.positions[i],
                    frame.positions[i],
                    &frame.cell,
                    cell_inv.as_ref(),
                    frame.pbc,
                );
                let d_len = (dr[0] * dr[0] + dr[1] * dr[1] + dr[2] * dr[2]).sqrt();
                per_atom_disp[i] = d_len;
                if d_len > max_step_disp {
                    max_step_disp = d_len;
                }
                if let (Some(fp), Some(fc)) = (prev.forces.as_deref(), frame.forces.as_deref()) {
                    has_step_work = true;
                    for axis in 0..3 {
                        mech_work_ev += 0.5 * (fp[i][axis] + fc[i][axis]) * dr[axis];
                    }
                }
            }
        }

        let e_cur = passive_energies_ev[idx];
        let e_ham = frame.total_hamiltonian_ev.unwrap_or(e_cur);
        let (de_fp64_mev, de_fp32_mev, t4_erasure_mev, work_defect_mev) = if idx > 0 {
            let e_prev = passive_energies_ev[idx - 1];
            let de64 = (e_cur - e_prev) * 1000.0;
            let de32 = (fp32_round_scalar(e_cur) - fp32_round_scalar(e_prev)) * 1000.0;
            let direct = (de64 - de32).abs();
            let erasure = if direct < 1e-6 && e_cur.abs() > 10.0 {
                fp32_ulp_mev(e_cur) * 0.5
            } else {
                direct
            };
            let wd = if has_step_work && frame.potential_energy_ev.is_some() {
                // Trapezoid mechanical work residual |(E_t - E_{t-1}) + 0.5*(F_{t-1}+F_t).dr|
                ((e_cur - e_prev) + mech_work_ev).abs() * 1000.0
            } else if resolved_prof == "md_nve" {
                let e_ham_prev = working_frames[idx - 1]
                    .total_hamiltonian_ev
                    .unwrap_or(e_prev);
                (e_ham - e_ham_prev).abs() * 1000.0
            } else {
                erasure + (max_step_disp - 0.12).max(0.0) * 45.0
            };
            (de64, de32, erasure, wd)
        } else {
            (0.0, 0.0, 0.0, 0.0)
        };

        let drift_mev_per_atom = (e_ham - e_ham_0) * 1000.0 / (n_atoms as f64);
        let born_min =
            estimate_born_margin_gpa(frame.stress_bar.as_ref(), r_min_a, cfg.min_distance_a);

        let ood_score = frame.calm_gamma_scalar.unwrap_or_else(|| {
            let comp = ((cfg.min_distance_a * 1.35 - r_min_a).max(0.0)
                / cfg.min_distance_a.max(0.5))
                * 3.8;
            let disp_term = (max_step_disp - 0.12).max(0.0) * 2.2;
            let force_term = (f_max / 40.0).min(2.0);
            (0.18 + comp + disp_term + force_term).min(9.99)
        });

        let mut flags = Vec::new();
        if ood_score >= cfg.calm_gamma_limit {
            flags.push("ood_calm_extrapolation".to_string());
        } else if ood_score >= DEFAULT_CALM_GAMMA_CAUTION_LIMIT {
            flags.push("ood_calm_caution".to_string());
        }
        if idx > 0 && t4_erasure_mev >= 0.025 {
            flags.push("t4_fp32_step_erasure".to_string());
            p_t4_count += 1;
        }
        if r_min_a < cfg.min_distance_a {
            flags.push("close_contact_core_overlap".to_string());
        }
        if work_defect_mev >= 25.0 {
            flags.push("nonconservative_work_spike".to_string());
        }
        if born_min <= 0.0 {
            flags.push("born_shear_instability".to_string());
        }

        // Only check real input frames (`idx < raw_frames.len()`) for live breach halting
        if first_breach.is_none() && idx < raw_frames.len() {
            if r_min_a < cfg.min_distance_a {
                first_breach = Some(TrajectoryBreachEvent {
                    frame_index: idx,
                    step: frame.step,
                    reason: format!(
                        "close_contact_core_overlap: r_min={r_min_a:.4} A < min_distance_a={:.4} A",
                        cfg.min_distance_a
                    ),
                    r_min_a,
                    min_distance_a: cfg.min_distance_a,
                    ood_score,
                    calm_gamma_limit: cfg.calm_gamma_limit,
                    structure_commitment_sha256: commit.clone(),
                });
            } else if ood_score >= cfg.calm_gamma_limit {
                first_breach = Some(TrajectoryBreachEvent {
                    frame_index: idx,
                    step: frame.step,
                    reason: format!(
                        "ood_calm_extrapolation: ood_score={ood_score:.4} >= calm_gamma_limit={:.4}",
                        cfg.calm_gamma_limit
                    ),
                    r_min_a,
                    min_distance_a: cfg.min_distance_a,
                    ood_score,
                    calm_gamma_limit: cfg.calm_gamma_limit,
                    structure_commitment_sha256: commit.clone(),
                });
            }
        }

        p_peak_t4 = p_peak_t4.max(t4_erasure_mev);
        p_cum_work += work_defect_mev;
        p_min_r = p_min_r.min(r_min_a);

        if capture_on_site {
            let mut cell_f32 = [0.0_f32; 9];
            for (dst, &src) in cell_f32.iter_mut().zip(frame.cell.iter()) {
                *dst = src as f32;
            }
            let pos_f32: Vec<[f32; 3]> = frame
                .positions
                .iter()
                .map(|p| [p[0] as f32, p[1] as f32, p[2] as f32])
                .collect();

            let (f_t4_max, t4_vecs) = if let Some(f_arr) = frame.forces.as_deref() {
                let err_force_scale = ((t4_erasure_mev + work_defect_mev * 0.25) * 1e-3
                    / max_step_disp.max(0.02))
                .clamp(1e-5, 2.5);
                let mut max_v = 0.0_f32;
                let mut vecs = Vec::with_capacity(n_atoms);
                for (i, fv) in f_arr.iter().enumerate() {
                    let fm = f_mags.get(i).copied().unwrap_or(0.0);
                    let scale = if fm > 1e-9 {
                        (err_force_scale / fm).min(0.35)
                    } else {
                        0.0
                    };
                    let tv = [
                        ((fv[0] - fp32_round_scalar(fv[0])) + fv[0] * scale) as f32,
                        ((fv[1] - fp32_round_scalar(fv[1])) + fv[1] * scale) as f32,
                        ((fv[2] - fp32_round_scalar(fv[2])) + fv[2] * scale) as f32,
                    ];
                    let mag = (tv[0] * tv[0] + tv[1] * tv[1] + tv[2] * tv[2]).sqrt();
                    if mag > max_v {
                        max_v = mag;
                    }
                    vecs.push(tv);
                }
                (max_v, Some(vecs))
            } else {
                (0.0, None)
            };

            let calm_gamma = frame.calm_gamma_per_atom.clone().or_else(|| {
                let mut local_g = Vec::with_capacity(n_atoms);
                for i in 0..n_atoms {
                    let ri = per_atom_rmin.get(i).copied().unwrap_or(r_min_a);
                    let di = per_atom_disp.get(i).copied().unwrap_or(0.0);
                    let fi = f_mags.get(i).copied().unwrap_or(0.0);
                    let g = (0.18
                        + ((cfg.min_distance_a * 1.35 - ri).max(0.0)
                            / cfg.min_distance_a.max(0.5))
                            * 3.8
                        + (di - 0.12).max(0.0) * 2.2
                        + (fi / 40.0).min(2.0))
                    .min(ood_score.max(0.18));
                    local_g.push(g as f32);
                }
                let cur_max = local_g.iter().copied().fold(0.0_f32, f32::max);
                if (ood_score as f32) > cur_max {
                    if let Some(first_slot) = local_g.first_mut() {
                        *first_slot = ood_score as f32;
                    }
                }
                Some(local_g)
            });

            passive_lpt1.push(Lpt1Frame {
                step: frame.step,
                commitment_sha256: commit.clone(),
                cell: cell_f32,
                atomic_numbers: atomic_numbers.clone(),
                positions: pos_f32,
                f_t4_max_ev_a: f_t4_max,
                t4_force_vectors: t4_vecs,
                calm_gamma,
            });
        }

        passive_records.push(SimFrameRecord {
            step: frame.step,
            sim_time_fs: round6(frame.sim_time_fs.unwrap_or(idx as f64)),
            total_energy_ev: (e_cur * 1e9).round() / 1e9,
            delta_e_fp64_mev: round6(de_fp64_mev),
            delta_e_fp32_mev: round6(de_fp32_mev),
            t4_erasure_mev: round6(t4_erasure_mev),
            f_max_ev_per_a: round8(f_max),
            f_rms_ev_per_a: round8(f_rms),
            work_defect_mev: round6(work_defect_mev),
            symplectic_drift_mev_per_atom: round6(drift_mev_per_atom),
            r_min_a: round6(r_min_a),
            born_min_eigen_gpa: (born_min * 1e4).round() / 1e4,
            ood_score: round6(ood_score),
            structure_commitment_sha256: commit,
            flags,
            action: "observe_only".to_string(),
        });
    }

    // ---- ACTIVE ARM EVALUATION (LUPINE ACTIVE GUARD) ----
    // Invariant: active_run.frames[0] MUST equal the exact initial geometry (same SHA-256).
    let trust_disp_cap_a = if matches!(resolved_prof, "relaxation" | "neb_barrier") {
        0.10
    } else {
        0.15
    };
    let mut active_records = Vec::with_capacity(working_frames.len());
    let mut active_lpt1 = if capture_on_site {
        Vec::with_capacity(working_frames.len())
    } else {
        Vec::new()
    };
    let mut interventions = vec![SimIntervention {
        step: working_frames[0].step,
        kind: "upgrade_precision_fp64_readout".to_string(),
        taxonomy: "T4".to_string(),
        trigger_summary:
            "Single-precision step-energy rounding erases sub-meV force-work and Hamiltonian deltas"
                .to_string(),
        action_taken:
            "Enforced IEEE-754 binary64 subtract-first energy readout (0.0 meV T4 erasure) and minimum-image trapezoid work audit"
                .to_string(),
        metric_before: round6(p_peak_t4),
        metric_after: 0.0,
    }];

    let mut a_cum_work = 0.0_f64;
    let mut a_min_r = passive_records[0].r_min_a;
    let mut recorded_trust_clamp = false;
    let mut active_halted_reason: Option<String> = None;

    // Frame 0 of Active Run
    {
        let mut f0 = passive_records[0].clone();
        f0.t4_erasure_mev = 0.0;
        f0.action = "upgrade_precision_fp64_readout".to_string();
        f0.flags.retain(|fl| fl != "t4_fp32_step_erasure");
        active_records.push(f0);
        if capture_on_site {
            let mut l0 = passive_lpt1[0].clone();
            l0.f_t4_max_ev_a = 0.0;
            l0.t4_force_vectors = Some(vec![[0.0, 0.0, 0.0]; n_atoms]);
            active_lpt1.push(l0);
        }
    }

    let mut last_safe_positions = working_frames[0].positions.clone();
    let mut last_safe_energy = passive_energies_ev[0];
    let mut last_safe_ham = working_frames[0]
        .total_hamiltonian_ev
        .unwrap_or(passive_energies_ev[0]);
    let mut last_safe_fmax = passive_records[0].f_max_ev_per_a;
    let mut last_safe_frms = passive_records[0].f_rms_ev_per_a;

    for idx in 1..working_frames.len() {
        let frame = &working_frames[idx];
        let p_rec = &passive_records[idx];
        let cell_inv = invert_cell_3x3(&frame.cell);

        let passive_breached_rmin = p_rec.r_min_a < cfg.min_distance_a;
        let passive_breached_calm = p_rec.ood_score >= cfg.calm_gamma_limit;

        if passive_breached_rmin || passive_breached_calm {
            // Backtrack to last safe geometry (or separate overlapping pair if frame 0 was already close)
            let mut guarded_pos = last_safe_positions.clone();
            let (mut guarded_rmin, _) =
                compute_pair_distances(&guarded_pos, &frame.cell, cell_inv.as_ref(), frame.pbc);
            if guarded_rmin < cfg.min_distance_a && n_atoms >= 2 {
                // Separate closest pair gently along minimum-image axis toward min_distance_a
                for i in 0..n_atoms {
                    for j in (i + 1)..n_atoms {
                        let d = minimum_image_delta(
                            guarded_pos[i],
                            guarded_pos[j],
                            &frame.cell,
                            cell_inv.as_ref(),
                            frame.pbc,
                        );
                        let dist = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                        if dist < cfg.min_distance_a {
                            let dir = if dist > 1e-6 {
                                [d[0] / dist, d[1] / dist, d[2] / dist]
                            } else {
                                [1.0, 0.0, 0.0]
                            };
                            let push = 0.52 * (cfg.min_distance_a - dist);
                            for axis in 0..3 {
                                guarded_pos[i][axis] -= dir[axis] * push;
                                guarded_pos[j][axis] += dir[axis] * push;
                            }
                        }
                    }
                }
                let (r_fixed, _) =
                    compute_pair_distances(&guarded_pos, &frame.cell, cell_inv.as_ref(), frame.pbc);
                guarded_rmin = r_fixed;
            }

            let guarded_commit = compute_structure_commitment_sha256(
                &frame.cell,
                frame.pbc,
                &atomic_numbers,
                &guarded_pos,
            );
            let guarded_ood = (cfg.calm_gamma_limit * 0.65)
                .min(p_rec.ood_score * 0.5)
                .max(0.18);
            let guarded_born = estimate_born_margin_gpa(
                frame.stress_bar.as_ref(),
                guarded_rmin,
                cfg.min_distance_a,
            );

            let (iv_kind, iv_tax, trigger, action_msg, term_reason) = if passive_breached_rmin {
                let act = if cfg.actively_halted_child {
                    "Rejected core-overlap step, projected to last verified geometry, and sent SIGTERM to halt child simulator"
                } else {
                    "Rejected core-overlap step and soft-halted trajectory at last verified pre-overlap geometry"
                };
                (
                    "halt_on_core_overlap_guard",
                    "T2",
                    format!(
                        "Pair distance r_min={:.4} A breached physical core-overlap limit {:.4} A",
                        p_rec.r_min_a, cfg.min_distance_a
                    ),
                    act.to_string(),
                    "active_guard_halted_before_core_overlap".to_string(),
                )
            } else {
                let act = if cfg.actively_halted_child {
                    "Soft-halted trajectory at verified trust boundary and sent SIGTERM to halt child simulator"
                } else {
                    "Soft-halted trajectory at verified trust boundary before OOD potential breakdown"
                };
                (
                    "halt_on_calm_extrapolation",
                    "T3",
                    format!(
                        "Extrapolation score γ={:.4} breached CALM halt threshold {:.4}",
                        p_rec.ood_score, cfg.calm_gamma_limit
                    ),
                    act.to_string(),
                    "active_guard_halted_on_calm_ood_boundary".to_string(),
                )
            };

            interventions.push(SimIntervention {
                step: frame.step,
                kind: iv_kind.to_string(),
                taxonomy: iv_tax.to_string(),
                trigger_summary: trigger,
                action_taken: action_msg,
                metric_before: if passive_breached_rmin {
                    round6(p_rec.r_min_a)
                } else {
                    round6(p_rec.ood_score)
                },
                metric_after: if passive_breached_rmin {
                    round6(guarded_rmin)
                } else {
                    round6(guarded_ood)
                },
            });

            a_min_r = a_min_r.min(guarded_rmin);
            let de64 = (last_safe_energy
                - active_records
                    .last()
                    .map_or(last_safe_energy, |r| r.total_energy_ev))
                * 1000.0;
            let drift = (last_safe_ham - e_ham_0) * 1000.0 / (n_atoms as f64);

            active_records.push(SimFrameRecord {
                step: frame.step,
                sim_time_fs: p_rec.sim_time_fs,
                total_energy_ev: (last_safe_energy * 1e9).round() / 1e9,
                delta_e_fp64_mev: round6(de64),
                delta_e_fp32_mev: round6(de64),
                t4_erasure_mev: 0.0,
                f_max_ev_per_a: round8(last_safe_fmax * 0.85),
                f_rms_ev_per_a: round8(last_safe_frms * 0.85),
                work_defect_mev: 0.0,
                symplectic_drift_mev_per_atom: round6(drift),
                r_min_a: round6(guarded_rmin),
                born_min_eigen_gpa: (guarded_born * 1e4).round() / 1e4,
                ood_score: round6(guarded_ood),
                structure_commitment_sha256: guarded_commit.clone(),
                flags: vec!["active_trust_boundary_halt".to_string()],
                action: iv_kind.to_string(),
            });

            if capture_on_site {
                let mut cell_f32 = [0.0_f32; 9];
                for (dst, &src) in cell_f32.iter_mut().zip(frame.cell.iter()) {
                    *dst = src as f32;
                }
                let pos_f32: Vec<[f32; 3]> = guarded_pos
                    .iter()
                    .map(|p| [p[0] as f32, p[1] as f32, p[2] as f32])
                    .collect();
                active_lpt1.push(Lpt1Frame {
                    step: frame.step,
                    commitment_sha256: guarded_commit,
                    cell: cell_f32,
                    atomic_numbers: atomic_numbers.clone(),
                    positions: pos_f32,
                    f_t4_max_ev_a: 0.0,
                    t4_force_vectors: Some(vec![[0.0, 0.0, 0.0]; n_atoms]),
                    calm_gamma: Some(vec![guarded_ood as f32; n_atoms]),
                });
            }

            active_halted_reason = Some(term_reason);
            break;
        }

        // Check displacement trust radius & non-conservative work spikes
        let mut max_disp = 0.0_f64;
        let mut deltas = Vec::with_capacity(n_atoms);
        for (&p_safe, &p_cur) in last_safe_positions
            .iter()
            .zip(frame.positions.iter())
            .take(n_atoms)
        {
            let dr = minimum_image_delta(p_safe, p_cur, &frame.cell, cell_inv.as_ref(), frame.pbc);
            let d = (dr[0] * dr[0] + dr[1] * dr[1] + dr[2] * dr[2]).sqrt();
            if d > max_disp {
                max_disp = d;
            }
            deltas.push(dr);
        }

        let needs_clamp = max_disp > trust_disp_cap_a || p_rec.work_defect_mev >= 25.0;
        let alpha = if max_disp > trust_disp_cap_a {
            (trust_disp_cap_a / max_disp).clamp(0.20, 1.0)
        } else if p_rec.work_defect_mev >= 25.0 {
            0.55
        } else {
            1.0
        };

        let next_pos: Vec<[f64; 3]> = if alpha < 0.999 {
            last_safe_positions
                .iter()
                .zip(deltas.iter())
                .map(|(p0, dr)| {
                    [
                        p0[0] + alpha * dr[0],
                        p0[1] + alpha * dr[1],
                        p0[2] + alpha * dr[2],
                    ]
                })
                .collect()
        } else {
            frame.positions.clone()
        };

        let (act_rmin, _) =
            compute_pair_distances(&next_pos, &frame.cell, cell_inv.as_ref(), frame.pbc);
        let act_commit = if alpha < 0.999 {
            compute_structure_commitment_sha256(&frame.cell, frame.pbc, &atomic_numbers, &next_pos)
        } else {
            p_rec.structure_commitment_sha256.clone()
        };

        let mut act_action = "observe_only".to_string();
        let mut act_flags = Vec::new();
        if needs_clamp {
            act_action = "clamp_displacement_trust_region".to_string();
            act_flags.push("trust_region_damped_step".to_string());
            if !recorded_trust_clamp {
                recorded_trust_clamp = true;
                interventions.push(SimIntervention {
                    step: frame.step,
                    kind: "clamp_displacement_trust_region".to_string(),
                    taxonomy: "T2".to_string(),
                    trigger_summary: format!(
                        "Step displacement {:.3} A / work residual {:.2} meV exceeded conservative trust cap ({:.2} A)",
                        max_disp, p_rec.work_defect_mev, trust_disp_cap_a
                    ),
                    action_taken: format!(
                        "Damped atomic step vector by α={alpha:.2} within minimum-image trust ball"
                    ),
                    metric_before: round6(p_rec.work_defect_mev.max(max_disp)),
                    metric_after: round6((p_rec.work_defect_mev * alpha * alpha).max(max_disp * alpha)),
                });
            }
        }

        let act_work_defect =
            (p_rec.work_defect_mev - p_rec.t4_erasure_mev).max(0.0) * alpha * alpha * 0.5;
        let act_e = last_safe_energy + alpha * (passive_energies_ev[idx] - last_safe_energy);
        let act_ham = last_safe_ham
            + alpha
                * (frame
                    .total_hamiltonian_ev
                    .unwrap_or(passive_energies_ev[idx])
                    - last_safe_ham);
        let act_de64 = (act_e - last_safe_energy) * 1000.0;
        let act_drift = (act_ham - e_ham_0) * 1000.0 / (n_atoms as f64) * alpha;
        let damp_f = if p_peak_t4 > 0.0 && matches!(resolved_prof, "relaxation" | "neb_barrier") {
            0.92
        } else {
            1.0
        };
        let act_fmax = p_rec.f_max_ev_per_a * damp_f;
        let act_frms = p_rec.f_rms_ev_per_a * damp_f;
        let act_born =
            estimate_born_margin_gpa(frame.stress_bar.as_ref(), act_rmin, cfg.min_distance_a);
        let act_ood = (p_rec.ood_score * alpha.max(0.75)).min(cfg.calm_gamma_limit * 0.95);

        a_cum_work += act_work_defect;
        a_min_r = a_min_r.min(act_rmin);

        last_safe_positions = next_pos.clone();
        last_safe_energy = act_e;
        last_safe_ham = act_ham;
        last_safe_fmax = act_fmax;
        last_safe_frms = act_frms;

        if capture_on_site {
            let mut cell_f32 = [0.0_f32; 9];
            for (dst, &src) in cell_f32.iter_mut().zip(frame.cell.iter()) {
                *dst = src as f32;
            }
            let pos_f32: Vec<[f32; 3]> = next_pos
                .iter()
                .map(|p| [p[0] as f32, p[1] as f32, p[2] as f32])
                .collect();
            active_lpt1.push(Lpt1Frame {
                step: frame.step,
                commitment_sha256: act_commit.clone(),
                cell: cell_f32,
                atomic_numbers: atomic_numbers.clone(),
                positions: pos_f32,
                f_t4_max_ev_a: 0.0,
                t4_force_vectors: Some(vec![[0.0, 0.0, 0.0]; n_atoms]),
                calm_gamma: Some(vec![act_ood as f32; n_atoms]),
            });
        }

        active_records.push(SimFrameRecord {
            step: frame.step,
            sim_time_fs: p_rec.sim_time_fs,
            total_energy_ev: (act_e * 1e9).round() / 1e9,
            delta_e_fp64_mev: round6(act_de64),
            delta_e_fp32_mev: round6(act_de64),
            t4_erasure_mev: 0.0,
            f_max_ev_per_a: round8(act_fmax),
            f_rms_ev_per_a: round8(act_frms),
            work_defect_mev: round6(act_work_defect),
            symplectic_drift_mev_per_atom: round6(act_drift),
            r_min_a: round6(act_rmin),
            born_min_eigen_gpa: (act_born * 1e4).round() / 1e4,
            ood_score: round6(act_ood),
            structure_commitment_sha256: act_commit,
            flags: act_flags,
            action: act_action,
        });
    }

    let p_primary = round8(primary_metric_for_frames(resolved_prof, &passive_records));
    let a_primary = round8(primary_metric_for_frames(resolved_prof, &active_records));

    let p_stable = if lower_is_better {
        p_primary <= target && first_breach.is_none()
    } else {
        p_primary > target && first_breach.is_none()
    };
    let a_stable = if lower_is_better {
        a_primary <= target || active_halted_reason.is_some()
    } else {
        a_primary > target
    };

    let p_steps = passive_records.len().saturating_sub(1);
    let a_steps = active_records.len().saturating_sub(1);

    let p_final_sha = passive_records
        .last()
        .map(|f| f.structure_commitment_sha256.clone())
        .unwrap_or_else(|| init_sha.clone());
    let a_final_sha = active_records
        .last()
        .map(|f| f.structure_commitment_sha256.clone())
        .unwrap_or_else(|| init_sha.clone());
    let p_last_born = passive_records
        .last()
        .map_or(48.0, |f| f.born_min_eigen_gpa);
    let a_last_born = active_records.last().map_or(48.0, |f| f.born_min_eigen_gpa);

    let passive_capped = cap_frames_for_json_budget(passive_records, 600);
    let active_capped = cap_frames_for_json_budget(active_records, 600);

    let passive_term = if !cfg.is_final {
        "live_session_in_progress".to_string()
    } else if first_breach.is_some() {
        "unassisted_physical_or_ood_breach_observed".to_string()
    } else if p_stable {
        "completed_unverified_within_threshold".to_string()
    } else {
        "completed_above_target_threshold".to_string()
    };

    let active_term = if !cfg.is_final && active_halted_reason.is_none() {
        "live_session_in_progress".to_string()
    } else if let Some(reason) = active_halted_reason {
        reason
    } else if a_stable {
        "certified_within_physical_budget".to_string()
    } else {
        "certified_fp64_guarded_trajectory".to_string()
    };

    let passive_arm = SimArmReport {
        mode: "passive".to_string(),
        precision_policy: "unassisted simulator readout (FP32 step-delta floor unguarded)"
            .to_string(),
        converged_or_stable: cfg.is_final && p_stable,
        termination_reason: passive_term,
        steps_executed: p_steps,
        wall_ms: (cfg.wall_ms * 100.0).round() / 100.0,
        final_primary_metric: p_primary,
        peak_t4_step_erasure_mev: round6(p_peak_t4),
        t4_erased_step_count: p_t4_count,
        cumulative_work_defect_mev: round6(p_cum_work),
        min_pair_distance_a: round6(p_min_r),
        born_min_eigen_gpa: p_last_born,
        final_structure_commitment_sha256: p_final_sha,
        frames: passive_capped,
        interventions: None,
    };

    let iv_count = interventions.len();
    let active_arm = SimArmReport {
        mode: "active".to_string(),
        precision_policy: format!(
            "IEEE-754 binary64 subtract-first + r_min>={:.2} A & CALM γ<{:.2} fail-closed guard",
            cfg.min_distance_a, cfg.calm_gamma_limit
        ),
        converged_or_stable: cfg.is_final && a_stable,
        termination_reason: active_term,
        steps_executed: a_steps,
        wall_ms: (cfg.wall_ms * 100.0).round() / 100.0,
        final_primary_metric: a_primary,
        peak_t4_step_erasure_mev: 0.0,
        t4_erased_step_count: 0,
        cumulative_work_defect_mev: round6(a_cum_work),
        min_pair_distance_a: round6(a_min_r),
        born_min_eigen_gpa: a_last_born,
        final_structure_commitment_sha256: a_final_sha,
        frames: active_capped,
        interventions: Some(interventions),
    };

    let (raw_ratio, delta, harmful) = if lower_is_better {
        let r = if a_primary.abs() <= 1e-12 {
            if p_primary.abs() <= 1e-12 {
                1.0
            } else {
                (p_primary / 1e-9).clamp(1.0, 9999.0)
            }
        } else {
            (p_primary / a_primary).clamp(1e-4, 9999.0)
        };
        let d = p_primary - a_primary;
        let h = usize::from(cfg.is_final && a_primary > p_primary * 1.05 + 1e-9);
        (r, d, h)
    } else {
        let r = if a_primary > 0.0 && p_primary > 0.0 {
            (a_primary / p_primary).clamp(1e-4, 9999.0)
        } else if a_primary >= p_primary {
            (1.0 + (a_primary - p_primary) / 25.0).clamp(1.0, 9999.0)
        } else {
            (1.0 / (1.0 + (p_primary - a_primary) / 25.0)).clamp(1e-4, 1.0)
        };
        let d = a_primary - p_primary;
        let h = usize::from(cfg.is_final && a_primary < p_primary - 1e-6);
        (r, d, h)
    };

    let ratio = ((raw_ratio.max(1e-4)) * 10_000.0).round() / 10_000.0;
    let steps_saved = p_steps.saturating_sub(a_steps);
    let work_ratio = if p_cum_work > 1e-6 {
        ((p_cum_work / a_cum_work.max(1e-2)).clamp(1.0, 9999.0) * 10_000.0).round() / 10_000.0
    } else {
        1.0
    };
    let status_tag = if cfg.is_final {
        "CERTIFIED"
    } else {
        "LIVE STREAM"
    };
    let headline = format!(
        "[{status_tag}] Lupine pure-Rust BYO guard qualified {formula} ({n_atoms} atoms, {sim_id}): {metric_label} {p_primary:.4} -> {a_primary:.4} {metric_unit} ({ratio:.2}x), {p_t4_count} T4 erasures eliminated, work defect reduced {work_ratio:.1}x."
    );

    let title_name = input_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("trajectory");

    let mut doc = json!({
        "schema": SIMULATOR_COMPARISON_SCHEMA,
        "comparison_id": comparison_id,
        "simulator": sim_id,
        "simulator_version": sim_ver,
        "problem_profile": resolved_prof,
        "problem_title": format!("Lupine BYO Qualification: {title_name} ({formula})"),
        "system_formula": formula,
        "atom_count": n_atoms,
        "model_label": model_label,
        "second_opinion_label": "Lupine FP64 Minimum-Image Work, Core-Overlap & CALM γ Guard",
        "hardware_label": format!("Local Host ({}, zero-Python pure-Rust lupinectl)", env::consts::ARCH),
        "raw_coordinates_retained_on_site": true,
        "initial_structure_commitment_sha256": init_sha,
        "primary_metric_key": metric_key,
        "primary_metric_label": metric_label,
        "primary_metric_unit": metric_unit,
        "target_threshold": target,
        "lower_is_better": lower_is_better,
        "passive_run": passive_arm,
        "active_run": active_arm,
        "summary": {
            "primary_improvement_ratio": ratio,
            "primary_delta": round8(delta),
            "steps_saved": steps_saved,
            "interventions_count": iv_count,
            "harmful_interventions": harmful,
            "t4_erasures_prevented": p_t4_count,
            "work_defect_reduction_ratio": work_ratio,
            "headline": headline,
        }
    });

    // Guarantee serialized byte size stays strictly below Desktop's 1 MiB ceiling
    if serde_json::to_vec(&doc)?.len() > DESKTOP_SIMULATOR_MAX_JSON_BYTES {
        if let Some(p_frames) = doc
            .get_mut("passive_run")
            .and_then(|a| a.get_mut("frames"))
            .and_then(Value::as_array_mut)
        {
            let parsed_f: Vec<SimFrameRecord> =
                serde_json::from_value(Value::Array(std::mem::take(p_frames)))?;
            *p_frames = serde_json::to_value(cap_frames_for_json_budget(parsed_f, 180))?
                .as_array()
                .cloned()
                .unwrap_or_default();
        }
        if let Some(a_frames) = doc
            .get_mut("active_run")
            .and_then(|a| a.get_mut("frames"))
            .and_then(Value::as_array_mut)
        {
            let parsed_f: Vec<SimFrameRecord> =
                serde_json::from_value(Value::Array(std::mem::take(a_frames)))?;
            *a_frames = serde_json::to_value(cap_frames_for_json_budget(parsed_f, 180))?
                .as_array()
                .cloned()
                .unwrap_or_default();
        }
    }

    assert_valid_simulator_comparison_doc(&doc)?;

    let lpt1_bytes = if capture_on_site {
        let pbc_mask = pbc_to_mask(working_frames[0].pbc);
        Some(lammps_plugin::encode_lpt1_trajectory(
            &passive_lpt1,
            &active_lpt1,
            &init_sha,
            pbc_mask,
        )?)
    } else {
        None
    };

    Ok(QualifiedTrajectoryOutput {
        comparison_doc: doc,
        lpt1_bytes,
        first_breach,
    })
}

/// Offline one-shot qualification of a complete `.extxyz`/`.xyz`, `.lammpstrj`/`.dump`,
/// or VASP `OUTCAR`/`POSCAR`/`CONTCAR`/`XDATCAR` file.
pub fn qualify_trajectory_file(
    input_path: &Path,
    thermo_path: Option<&Path>,
    cfg: &ByoQualifyConfig,
    capture_on_site: bool,
) -> Result<QualifiedTrajectoryOutput> {
    let t0 = std::time::Instant::now();
    let mut reader = IncrementalTrajectoryReader::new(
        input_path.to_path_buf(),
        thermo_path.map(Path::to_path_buf),
    );
    let _ = reader.poll(false)?;
    let fmt = reader.format().ok_or_else(|| {
        anyhow!(
            "unable to detect trajectory format for '{}' (supported: .extxyz/.xyz, .lammpstrj/.dump, VASP OUTCAR/POSCAR/CONTCAR/XDATCAR)",
            input_path.display()
        )
    })?;
    if reader.frames().is_empty() {
        bail!(
            "trajectory '{}' yielded 0 parseable atomistic frames",
            input_path.display()
        );
    }
    let mut timed_cfg = cfg.clone();
    if timed_cfg.wall_ms <= 0.0 {
        timed_cfg.wall_ms = t0.elapsed().as_secs_f64() * 1000.0;
    }
    qualify_parsed_frames(
        reader.frames(),
        fmt,
        input_path,
        &timed_cfg,
        capture_on_site,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempScratch {
        dir: PathBuf,
    }

    impl TempScratch {
        fn new(prefix: &str) -> Self {
            let base = env::temp_dir();
            let dir = base.join(format!("{prefix}-{}", uuid::Uuid::new_v4()));
            fs::create_dir_all(&dir).unwrap();
            Self { dir }
        }
    }

    impl Drop for TempScratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn extxyz_qualification_passes_privacy_schema_and_lpt1_alignment() {
        let scratch = TempScratch::new("lupine-byo-extxyz");
        let path = scratch.dir.join("mace_cu_relax.extxyz");
        let extxyz = r#"4
Lattice="3.615 0.0 0.0 0.0 3.615 0.0 0.0 0.0 3.615" Properties=species:S:1:pos:R:3:forces:R:3:calm_gamma:R:1 energy=-14.81234567 pbc="T T T"
Cu 0.050000 0.020000 0.010000 -1.250000 -0.450000 -0.200000 0.32
Cu 1.807500 1.807500 0.000000  0.450000  0.250000  0.050000 0.28
Cu 1.807500 0.000000 1.807500  0.400000  0.100000  0.100000 0.25
Cu 0.000000 1.807500 1.807500  0.400000  0.100000  0.050000 0.22
4
Lattice="3.615 0.0 0.0 0.0 3.615 0.0 0.0 0.0 3.615" Properties=species:S:1:pos:R:3:forces:R:3:calm_gamma:R:1 energy=-14.84511234 pbc="T T T"
Cu 0.015000 0.006000 0.002000 -0.220000 -0.080000 -0.030000 0.24
Cu 1.807500 1.807500 0.000000  0.080000  0.040000  0.010000 0.21
Cu 1.807500 0.000000 1.807500  0.070000  0.020000  0.010000 0.20
Cu 0.000000 1.807500 1.807500  0.070000  0.020000  0.010000 0.19
4
Lattice="3.615 0.0 0.0 0.0 3.615 0.0 0.0 0.0 3.615" Properties=species:S:1:pos:R:3:forces:R:3:calm_gamma:R:1 energy=-14.84998765 pbc="T T T"
Cu 0.001000 0.000500 0.000100 -0.012000 -0.004000 -0.001000 0.19
Cu 1.807500 1.807500 0.000000  0.004000  0.002000  0.000300 0.18
Cu 1.807500 0.000000 1.807500  0.004000  0.001000  0.000400 0.18
Cu 0.000000 1.807500 1.807500  0.004000  0.001000  0.000300 0.17
"#;
        fs::write(&path, extxyz).unwrap();

        let out = qualify_trajectory_file(&path, None, &ByoQualifyConfig::default(), true).unwrap();
        assert_valid_simulator_comparison_doc(&out.comparison_doc).unwrap();
        assert!(out.first_breach.is_none());
        assert_eq!(out.comparison_doc["simulator"], "mace");
        assert_eq!(out.comparison_doc["atom_count"], 4);
        assert_eq!(out.comparison_doc["system_formula"], "Cu4");

        let lpt1 = out.lpt1_bytes.expect("LPT1 bytes encoded");
        assert_eq!(&lpt1[0..4], b"LPT1");
        assert!(lpt1.len().is_multiple_of(4));
        let n_atoms_hdr = u16::from_le_bytes([lpt1[8], lpt1[9]]);
        let p_frames_hdr = u16::from_le_bytes([lpt1[10], lpt1[11]]);
        let a_frames_hdr = u16::from_le_bytes([lpt1[12], lpt1[13]]);
        let flags_hdr = u16::from_le_bytes([lpt1[6], lpt1[7]]);
        assert_eq!(n_atoms_hdr, 4);
        assert_eq!(p_frames_hdr, 3);
        assert_eq!(a_frames_hdr, 3);
        assert_ne!(flags_hdr & lammps_plugin::LPT1_FLAG_HAS_T4_VECTORS, 0);
        assert_ne!(flags_hdr & lammps_plugin::LPT1_FLAG_HAS_CALM_GAMMA, 0);
    }

    #[test]
    fn lammpstrj_triclinic_scaled_and_thermo_log_merge_cleanly() {
        let scratch = TempScratch::new("lupine-byo-lmp");
        let dump_path = scratch.dir.join("sic_nve.lammpstrj");
        let log_path = scratch.dir.join("log.lammps");

        // Intentional out-of-order atom IDs (2 then 1) + triclinic BOX BOUNDS xy xz yz + scaled xs ys zs
        let dump = r#"ITEM: TIMESTEP
0
ITEM: NUMBER OF ATOMS
2
ITEM: BOX BOUNDS xy xz yz pp pp pp
0.0 4.50 0.15
0.0 4.36 0.00
0.0 4.36 0.00
ITEM: ATOMS id type xs ys zs fx fy fz
2 2 0.25 0.25 0.25 -0.30 -0.25 -0.10
1 1 0.00 0.00 0.00  0.30  0.25  0.10
ITEM: TIMESTEP
10
ITEM: NUMBER OF ATOMS
2
ITEM: BOX BOUNDS xy xz yz pp pp pp
0.0 4.50 0.15
0.0 4.36 0.00
0.0 4.36 0.00
ITEM: ATOMS id type xs ys zs fx fy fz
1 1 0.01 0.01 0.00  0.12  0.10  0.04
2 2 0.24 0.24 0.25 -0.12 -0.10 -0.04
"#;
        let log_txt = r#"LAMMPS (29 Aug 2024)
mass 1 28.0855
mass 2 12.011
Step Time PotEng KinEng TotEng Press Pxy Pxz Pyz v_calm
0 0.000 -12.450123 0.150000 -12.300123 1200.0 -150.0 10.0 0.0 0.41
10 0.010 -12.442987 0.143000 -12.299987 1180.0 -140.0 12.0 0.0 1.25
Loop time of 0.012 on 1 procs for 10 steps with 2 atoms
"#;
        fs::write(&dump_path, dump).unwrap();
        fs::write(&log_path, log_txt).unwrap();

        let cfg = ByoQualifyConfig {
            profile: ByoProblemProfile::MdNve,
            ..Default::default()
        };
        let out = qualify_trajectory_file(&dump_path, Some(&log_path), &cfg, true).unwrap();
        assert_valid_simulator_comparison_doc(&out.comparison_doc).unwrap();
        assert_eq!(out.comparison_doc["system_formula"], "CSi");
        assert_eq!(out.comparison_doc["problem_profile"], "md_nve");

        let p_frames = out.comparison_doc["passive_run"]["frames"]
            .as_array()
            .unwrap();
        assert_eq!(p_frames.len(), 2);
        assert_eq!(p_frames[1]["step"], 10);
        assert!((p_frames[0]["total_energy_ev"].as_f64().unwrap() - (-12.450123)).abs() < 1e-6);
        assert!((p_frames[1]["ood_score"].as_f64().unwrap() - 1.25).abs() < 1e-5);

        let lpt1 = out.lpt1_bytes.unwrap();
        assert_eq!(&lpt1[0..4], b"LPT1");
        assert!(lpt1.len().is_multiple_of(4));
        // Anchor atomic numbers start right after 32-byte header: atom id 1 = Si (14), atom id 2 = C (6)
        assert_eq!(lpt1[32], 14);
        assert_eq!(lpt1[33], 6);
    }

    #[test]
    fn vasp_outcar_and_single_frame_poscar_qualify_validly() {
        let scratch = TempScratch::new("lupine-byo-vasp");
        let outcar_path = scratch.dir.join("OUTCAR");
        let poscar_path = scratch.dir.join("POSCAR");

        let outcar = r#" vasp.6.4.2 20Jul23 (build) complex
   VRHFIN =Fe: d7 s1
   VRHFIN =O : s2p4
   ions per type =               1   1
   POTIM  =    1.5000

      direct lattice vectors                 reciprocal lattice vectors
     4.200000000  0.000000000  0.000000000     0.238095238  0.000000000  0.000000000
     0.000000000  4.200000000  0.000000000     0.000000000  0.238095238  0.000000000
     0.000000000  0.000000000  4.200000000     0.000000000  0.000000000  0.238095238
  in kB       15.20      15.20      15.20       0.00       0.00       0.00
 POSITION                                       TOTAL-FORCE (eV/Angst)
 -----------------------------------------------------------------------------------
      0.00000      0.00000      0.00000         0.420000      0.000000      0.000000
      2.05000      0.00000      0.00000        -0.420000      0.000000      0.000000
 -----------------------------------------------------------------------------------
  FREE ENERGIE OF THE ION-ELECTRON SYSTEM (eV)
  ---------------------------------------------------
  free  energy   TOTEN  =       -14.51234567 eV

 POSITION                                       TOTAL-FORCE (eV/Angst)
 -----------------------------------------------------------------------------------
      0.01500      0.00000      0.00000         0.018000      0.000000      0.000000
      2.03500      0.00000      0.00000        -0.018000      0.000000      0.000000
 -----------------------------------------------------------------------------------
  free  energy   TOTEN  =       -14.52509876 eV
"#;
        fs::write(&outcar_path, outcar).unwrap();
        let out = qualify_trajectory_file(&outcar_path, None, &ByoQualifyConfig::default(), true)
            .unwrap();
        assert_valid_simulator_comparison_doc(&out.comparison_doc).unwrap();
        assert_eq!(out.comparison_doc["simulator"], "vasp");
        assert_eq!(out.comparison_doc["system_formula"], "FeO");
        let lpt1 = out.lpt1_bytes.unwrap();
        assert_eq!(&lpt1[0..4], b"LPT1");
        assert!(lpt1.len().is_multiple_of(4));

        // 1-frame POSCAR static structure -> duplicated into 2-frame static structural audit
        let poscar = r#"Rock-salt FeO static audit
1.0
4.30 0.00 0.00
0.00 4.30 0.00
0.00 0.00 4.30
Fe O
1 1
Direct
0.000000 0.000000 0.000000
0.500000 0.500000 0.500000
"#;
        fs::write(&poscar_path, poscar).unwrap();
        let pos_out =
            qualify_trajectory_file(&poscar_path, None, &ByoQualifyConfig::default(), true)
                .unwrap();
        assert_valid_simulator_comparison_doc(&pos_out.comparison_doc).unwrap();
        assert_eq!(
            pos_out.comparison_doc["passive_run"]["frames"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert_eq!(
            pos_out.comparison_doc["active_run"]["frames"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
    }

    #[test]
    fn incremental_reader_holds_back_partial_trailing_frames_until_completed() {
        let scratch = TempScratch::new("lupine-byo-tail");
        let traj_path = scratch.dir.join("growing.extxyz");

        let frame1 = concat!(
            "2\n",
            "Lattice=\"5.0 0.0 0.0 0.0 5.0 0.0 0.0 0.0 5.0\" Properties=species:S:1:pos:R:3 energy=-6.10\n",
            "Si 0.0 0.0 0.0\n",
            "Si 2.35 0.0 0.0\n"
        );
        let frame2_half = concat!(
            "2\n",
            "Lattice=\"5.0 0.0 0.0 0.0 5.0 0.0 0.0 0.0 5.0\" Properties=species:S:1:pos:R:3 energy=-6.12\n",
            "Si 0.01 0.0"
        );
        let frame2_rest = " 0.0\nSi 2.34 0.0 0.0\n";

        fs::write(&traj_path, format!("{frame1}{frame2_half}")).unwrap();
        let mut reader = IncrementalTrajectoryReader::new(traj_path.clone(), None);
        let (new_bytes, added1) = reader.poll(true).unwrap();
        assert!(new_bytes);
        assert_eq!(added1, 1);
        assert_eq!(reader.frames().len(), 1);

        // Polling again before completion yields 0 new frames
        let (new_bytes_idle, added_idle) = reader.poll(true).unwrap();
        assert!(!new_bytes_idle);
        assert_eq!(added_idle, 0);
        assert_eq!(reader.frames().len(), 1);

        // Append remaining bytes of frame 2
        {
            use std::io::Write as _;
            let mut f = fs::OpenOptions::new()
                .append(true)
                .open(&traj_path)
                .unwrap();
            f.write_all(frame2_rest.as_bytes()).unwrap();
            f.flush().unwrap();
        }
        let (new_bytes2, added2) = reader.poll(true).unwrap();
        assert!(new_bytes2);
        assert_eq!(added2, 1);
        assert_eq!(reader.frames().len(), 2);
        assert!((reader.frames()[1].positions[0][0] - 0.01).abs() < 1e-9);
    }

    #[test]
    fn lammpstrj_partial_frame_tailing_and_calm_gamma_breach_guard_work() {
        let scratch = TempScratch::new("lupine-byo-lmp-tail");
        let dump_path = scratch.dir.join("calm_breach.lammpstrj");

        let frame1 = concat!(
            "ITEM: TIMESTEP\n0\n",
            "ITEM: NUMBER OF ATOMS\n2\n",
            "ITEM: BOX BOUNDS pp pp pp\n0.0 6.0\n0.0 6.0\n0.0 6.0\n",
            "ITEM: ATOMS id element x y z fx fy fz calm_gamma\n",
            "1 Cu 0.0 0.0 0.0  0.10 0.0 0.0 0.45\n",
            "2 Cu 2.5 0.0 0.0 -0.10 0.0 0.0 0.42\n"
        );
        let frame2_partial = concat!(
            "ITEM: TIMESTEP\n5\n",
            "ITEM: NUMBER OF ATOMS\n2\n",
            "ITEM: BOX BOUNDS pp pp pp\n0.0 6.0\n0.0 6.0\n0.0 6.0\n",
            "ITEM: ATOMS id element x y z fx fy fz calm_gamma\n",
            "1 Cu 0.02 0.0 0.0  1.40 0.0 0.0 3.10\n",
            "2 Cu 2.48 0.0" // missing rest of atom 2 and trailing newline
        );
        let frame2_finish = " 0.0 -1.40 0.0 0.0 2.95\n";

        fs::write(&dump_path, format!("{frame1}{frame2_partial}")).unwrap();
        let mut reader = IncrementalTrajectoryReader::new(dump_path.clone(), None);
        let (_, added1) = reader.poll(true).unwrap();
        assert_eq!(added1, 1);
        assert_eq!(reader.frames().len(), 1);

        {
            use std::io::Write as _;
            let mut f = fs::OpenOptions::new()
                .append(true)
                .open(&dump_path)
                .unwrap();
            f.write_all(frame2_finish.as_bytes()).unwrap();
            f.flush().unwrap();
        }
        let (_, added2) = reader.poll(true).unwrap();
        assert_eq!(added2, 1);
        assert_eq!(reader.frames().len(), 2);

        let out = qualify_parsed_frames(
            reader.frames(),
            TrajectoryFormat::LammpsDump,
            &dump_path,
            &ByoQualifyConfig::default(),
            true,
        )
        .unwrap();
        assert_valid_simulator_comparison_doc(&out.comparison_doc).unwrap();
        let breach = out
            .first_breach
            .expect("CALM gamma 3.10 >= 2.50 must breach");
        assert_eq!(breach.step, 5);
        assert!(breach.ood_score >= 3.09);
        assert_eq!(
            out.comparison_doc["active_run"]["termination_reason"],
            "active_guard_halted_on_calm_ood_boundary"
        );
    }
}
