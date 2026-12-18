//! Unified multi-format atomistic structure & trajectory parsers (`.extxyz`, `.xyz`,
//! `.lammpstrj`/`.dump` + `log.lammps`, VASP `OUTCAR`, and `POSCAR`/`CONTCAR`/`XDATCAR`)
//! and strictly `O(N)` newline-gated [`IncrementalTrajectoryReader`].

use crate::calm::CalmFrameView;
use crate::cell::PeriodicCell;
use crate::elements::{atomic_number_by_symbol, infer_lammps_type_map_from_script};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// Conversion factor from $\text{eV}/\text{Å}^3$ to $\text{GPa}$.
pub const EV_PER_A3_TO_GPA: f64 = 160.217_662_08;

/// Conversion factor from $\text{kBar}$ (VASP `in kB`) to $\text{GPa}$.
pub const KBAR_TO_GPA: f64 = 0.1;

/// Conversion factor from $\text{bar}$ (LAMMPS `metal`/`real` pressure) to $\text{GPa}$.
pub const BAR_TO_GPA: f64 = 0.0001;

/// Supported native atomistic laboratory structure and trajectory formats.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AtomisticFormat {
    ExtendedXyz,
    PlainXyz,
    LammpsDump,
    VaspOutcar,
    VaspPoscarXdatcar,
}

impl AtomisticFormat {
    pub fn label(self) -> &'static str {
        match self {
            Self::ExtendedXyz => "Extended XYZ (.extxyz)",
            Self::PlainXyz => "Plain XYZ (.xyz)",
            Self::LammpsDump => "LAMMPS Trajectory Dump (.lammpstrj)",
            Self::VaspOutcar => "VASP Ab-Initio Output (OUTCAR)",
            Self::VaspPoscarXdatcar => "VASP Structure / Trajectory (POSCAR / XDATCAR)",
        }
    }

    pub fn default_simulator_id(self) -> &'static str {
        match self {
            Self::ExtendedXyz => "extxyz-md",
            Self::PlainXyz => "xyz-md",
            Self::LammpsDump => "lammps",
            Self::VaspOutcar | Self::VaspPoscarXdatcar => "vasp",
        }
    }

    pub fn default_simulator_version(self) -> &'static str {
        match self {
            Self::ExtendedXyz => "BYOE Extended XYZ (pure-Rust Lupine qualifier)",
            Self::PlainXyz => "BYOE Plain XYZ (pure-Rust Lupine qualifier)",
            Self::LammpsDump => "BYOE LAMMPS Dump (pure-Rust Lupine qualifier)",
            Self::VaspOutcar => "BYOE VASP OUTCAR (pure-Rust Lupine qualifier)",
            Self::VaspPoscarXdatcar => "BYOE VASP POSCAR/XDATCAR (pure-Rust Lupine qualifier)",
        }
    }

    /// Auto-detect format from `filename` and initial `bytes`.
    /// When `strict_newline` is `true`, holds back ambiguous content detection until complete
    /// newline-terminated header lines have flushed.
    pub fn detect(filename: &str, bytes: &[u8], strict_newline: bool) -> Option<Self> {
        detect_atomistic_format(filename, bytes, strict_newline)
    }
}

/// Unified parsed atomistic structure / trajectory frame.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ParsedAtomisticFrame {
    pub step: u64,
    pub sim_time_fs: Option<f64>,
    pub pbc_mask: u16,
    /// Row-major `3×3` lattice vectors `[ax, ay, az, bx, by, bz, cx, cy, cz]` in Å.
    pub cell: [f32; 9],
    pub atomic_numbers: Vec<u8>,
    pub positions: Vec<[f32; 3]>,
    pub forces: Option<Vec<[f64; 3]>>,
    pub energy_ev: Option<f64>,
    /// Stress/pressure tensor in `GPa` in standard Voigt-6 order `[xx, yy, zz, yz, xz, xy]`.
    pub stress_gpa_voigt6: Option<[f64; 6]>,
    /// Explicit per-atom native `CALM γ` / OOD values when emitted by the simulator.
    pub explicit_calm_gamma: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_hamiltonian_ev: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fmax_override_ev_a: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measured_born_min_eigen_gpa: Option<f64>,
    #[serde(default)]
    pub has_explicit_cell: bool,
    #[serde(default)]
    pub comment_hint: String,
}

impl CalmFrameView for ParsedAtomisticFrame {
    fn calm_cell(&self) -> PeriodicCell {
        PeriodicCell::from_row_major_f32(&self.cell, self.pbc_mask)
    }

    fn calm_atomic_numbers(&self) -> &[u8] {
        &self.atomic_numbers
    }

    fn calm_positions(&self) -> &[[f32; 3]] {
        &self.positions
    }
}

/// One parsed thermodynamic step row from a LAMMPS `log.lammps` or stdout table.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LammpsThermoRow {
    pub step: u64,
    pub sim_time_fs: Option<f64>,
    pub pot_eng_ev: Option<f64>,
    pub kin_eng_ev: Option<f64>,
    pub tot_eng_ev: Option<f64>,
    /// Pressure tensor converted from `bar` to `GPa` (`bar * 0.0001`) in Voigt-6 `[xx, yy, zz, yz, xz, xy]`.
    pub stress_gpa_voigt6: Option<[f64; 6]>,
    pub fmax_ev_a: Option<f64>,
    pub calm_gamma: Option<f64>,
}

/// Complete parsed LAMMPS thermo log with `O(log F)` lookup by timestep and inferred `type -> Z` map.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ParsedLammpsThermoLog {
    pub rows: Vec<LammpsThermoRow>,
    pub by_step: BTreeMap<u64, LammpsThermoRow>,
    pub type_to_z: BTreeMap<u32, u8>,
}

// ============================================================================
// Low-level Line Cursor & Format Sniffing Helpers
// ============================================================================

fn strip_utf8_bom_bytes(bytes: &[u8]) -> &[u8] {
    bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes)
}

fn file_basename_lower(filename: &str) -> String {
    filename
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(filename)
        .trim()
        .to_ascii_lowercase()
}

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

fn line_looks_like_extxyz_header(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    lower.contains("lattice=")
        || lower.contains("properties=")
        || lower.contains("pbc=")
        || lower.contains("stress=")
        || lower.contains("virial=")
        || lower.contains("free_energy=")
        || lower.contains("dft_energy=")
}

fn sniff_xyz_lines(lines: &[&str]) -> Option<AtomisticFormat> {
    if lines.is_empty() {
        return None;
    }
    let first = lines[0].trim();
    if first.contains(',') || first.split_whitespace().count() != 1 {
        return None;
    }
    let n: usize = first.parse().ok()?;
    if n == 0 || n > 1_000_000 {
        return None;
    }
    if lines.len() < 3 {
        return None;
    }
    let comment = lines[1];
    let atom0 = lines[2].trim();
    if atom0.is_empty() || atom0.contains(',') {
        return None;
    }
    let toks: Vec<&str> = atom0.split_whitespace().collect();
    if toks.len() < 4 {
        return None;
    }
    if line_looks_like_extxyz_header(comment) {
        return Some(AtomisticFormat::ExtendedXyz);
    }
    if atomic_number_by_symbol(toks[0]).is_some()
        && toks[1].parse::<f64>().is_ok()
        && toks[2].parse::<f64>().is_ok()
        && toks[3].parse::<f64>().is_ok()
    {
        Some(AtomisticFormat::PlainXyz)
    } else {
        None
    }
}

/// Split whitespace-separated VASP fixed-width numbers, cleanly separating glued negative
/// numbers (`"7.160000000-0.000000000"`) while preserving scientific notation (`"1.23E-04"`).
pub fn split_vasp_floats(line: &str) -> Vec<f64> {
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

fn sniff_poscar_lines(lines: &[&str]) -> bool {
    if lines.len() < 7 {
        return false;
    }
    let scale_nums = split_vasp_floats(lines[1]);
    if scale_nums.is_empty() || scale_nums.len() > 3 || scale_nums[0] == 0.0 {
        return false;
    }
    for lat_line in &lines[2..=4] {
        if split_vasp_floats(lat_line).len() != 3 {
            return false;
        }
    }
    let t5: Vec<&str> = lines[5].split_whitespace().collect();
    if t5.is_empty() {
        return false;
    }
    let mut idx = 6_usize;
    let counts_ok = if t5
        .iter()
        .all(|t| atomic_number_by_symbol(t).is_some() && t.parse::<u32>().is_err())
    {
        if idx >= lines.len() {
            return false;
        }
        let t6: Vec<&str> = lines[idx].split_whitespace().collect();
        idx += 1;
        t6.len() == t5.len() && t6.iter().all(|c| c.parse::<usize>().is_ok_and(|v| v > 0))
    } else {
        t5.iter().all(|c| c.parse::<usize>().is_ok_and(|v| v > 0))
    };
    if !counts_ok || idx >= lines.len() {
        return false;
    }
    let mut mode = lines[idx].trim();
    if mode.starts_with('S') || mode.starts_with('s') {
        idx += 1;
        if idx >= lines.len() {
            return false;
        }
        mode = lines[idx].trim();
    }
    matches!(
        mode.as_bytes().first().copied(),
        Some(b'D' | b'd' | b'C' | b'c' | b'K' | b'k')
    )
}

/// Auto-detect [`AtomisticFormat`] from filename and byte prefix.
pub fn detect_atomistic_format(
    filename: &str,
    raw_bytes: &[u8],
    strict_newline: bool,
) -> Option<AtomisticFormat> {
    let bytes = strip_utf8_bom_bytes(raw_bytes);
    if bytes.starts_with(b"LPT1") || bytes.starts_with(b"LPT2") {
        return None;
    }
    let base = file_basename_lower(filename);
    if base.ends_with(".json")
        || base.ends_with(".csv")
        || base.ends_with(".tsv")
        || base.ends_with(".lptraj")
    {
        return None;
    }
    let first_non_ws = bytes.iter().copied().find(|b| !b.is_ascii_whitespace());
    if matches!(first_non_ws, Some(b'{' | b'[')) {
        return None;
    }

    // Explicit unambiguous filename matches first:
    if base == "outcar"
        || base.starts_with("outcar.")
        || base.starts_with("outcar_")
        || base.starts_with("outcar-")
        || base.ends_with(".outcar")
        || base.ends_with("_outcar")
    {
        return Some(AtomisticFormat::VaspOutcar);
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
        return Some(AtomisticFormat::VaspPoscarXdatcar);
    }
    if base.ends_with(".lammpstrj") || base.ends_with(".lmpdump") {
        return Some(AtomisticFormat::LammpsDump);
    }
    if base.ends_with(".extxyz") {
        return Some(AtomisticFormat::ExtendedXyz);
    }

    // Read up to 12 complete lines from the prefix for content sniffing:
    let prefix = &bytes[..bytes.len().min(32_768)];
    let mut cursor = 0_usize;
    let mut raw_lines = Vec::with_capacity(12);
    while raw_lines.len() < 12 {
        let Some((line, next)) = next_line_at(prefix, cursor, strict_newline) else {
            break;
        };
        cursor = next;
        raw_lines.push(line);
    }
    // Trim leading blank lines while preserving comment line (which may be blank in Plain XYZ!).
    let first_nonempty_idx = raw_lines.iter().position(|l| !l.trim().is_empty())?;
    let lines = &raw_lines[first_nonempty_idx..];

    let prefix_text = std::str::from_utf8(&prefix[..cursor]).unwrap_or_default();
    if prefix_text.contains("ITEM: TIMESTEP")
        || prefix_text.contains("ITEM: TIME")
        || ((base.ends_with(".dump") || base.starts_with("dump.")) && prefix_text.contains("ITEM:"))
    {
        return Some(AtomisticFormat::LammpsDump);
    }
    if (prefix_text.contains("POSITION") && prefix_text.contains("TOTAL-FORCE"))
        || prefix_text.contains("VRHFIN")
        || prefix_text.contains("ions per type")
        || prefix_text.contains("INCAR:")
    {
        return Some(AtomisticFormat::VaspOutcar);
    }

    if let Some(xyz_fmt) = sniff_xyz_lines(lines) {
        return Some(xyz_fmt);
    }
    if base.ends_with(".xyz") {
        // Wait during strict tailing until line 3 arrives to know ExtendedXyz vs PlainXyz
        if strict_newline && lines.len() < 3 {
            return None;
        }
        return Some(AtomisticFormat::PlainXyz);
    }
    if sniff_poscar_lines(lines) {
        return Some(AtomisticFormat::VaspPoscarXdatcar);
    }

    None
}

// ============================================================================
// LAMMPS `log.lammps` Thermo Parser & Merger
// ============================================================================

/// Parse a LAMMPS `log.lammps` or stdout transcript for `Step`, `Time`, `PotEng`/`TotEng`,
/// `Press`/`Pxx..Pyz` (`bar * 0.0001 -> GPa`), `Fmax`, `v_calm`/`c_calm_max`, and `mass`/`pair_coeff`
/// species mappings.
pub fn parse_lammps_thermo_log(text: &str) -> ParsedLammpsThermoLog {
    let type_to_z = infer_lammps_type_map_from_script(text);
    let mut rows: Vec<LammpsThermoRow> = Vec::new();
    let mut by_step: BTreeMap<u64, LammpsThermoRow> = BTreeMap::new();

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
        if t.is_empty() || t.starts_with("WARNING:") || t.starts_with("ERROR:") {
            continue;
        }
        if t.starts_with("Loop time of ") {
            active_cols = None;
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
            let Ok(step_val) = toks[cmap.step].parse::<u64>() else {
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
                opt_i
                    .and_then(|i| toks.get(i)?.parse::<f64>().ok())
                    .filter(|v| v.is_finite())
            };
            let press = get_f(cmap.press);
            let pxx = get_f(cmap.pxx).or(press);
            let pyy = get_f(cmap.pyy).or(press);
            let pzz = get_f(cmap.pzz).or(press);
            let pxy = get_f(cmap.pxy).unwrap_or(0.0);
            let pxz = get_f(cmap.pxz).unwrap_or(0.0);
            let pyz = get_f(cmap.pyz).unwrap_or(0.0);

            // Voigt-6 order `[xx, yy, zz, yz, xz, xy]` in GPa (`bar * 0.0001`).
            let stress_gpa_voigt6 = match (pxx, pyy, pzz) {
                (Some(xx), Some(yy), Some(zz)) => Some([
                    xx * BAR_TO_GPA,
                    yy * BAR_TO_GPA,
                    zz * BAR_TO_GPA,
                    pyz * BAR_TO_GPA,
                    pxz * BAR_TO_GPA,
                    pxy * BAR_TO_GPA,
                ]),
                _ if cmap.pxy.is_some() || cmap.pxz.is_some() || cmap.pyz.is_some() => Some([
                    0.0,
                    0.0,
                    0.0,
                    pyz * BAR_TO_GPA,
                    pxz * BAR_TO_GPA,
                    pxy * BAR_TO_GPA,
                ]),
                _ => None,
            };

            let row = LammpsThermoRow {
                step: step_val,
                sim_time_fs: get_f(cmap.time).map(|ps| ps * 1000.0),
                pot_eng_ev: get_f(cmap.pe),
                kin_eng_ev: get_f(cmap.ke),
                tot_eng_ev: get_f(cmap.etot),
                stress_gpa_voigt6,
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

    ParsedLammpsThermoLog {
        rows,
        by_step,
        type_to_z,
    }
}

fn apply_thermo_row_to_frame(frame: &mut ParsedAtomisticFrame, trow: &LammpsThermoRow) {
    if let Some(pe) = trow.pot_eng_ev.or(trow.tot_eng_ev) {
        frame.energy_ev = Some(pe);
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
    if trow.stress_gpa_voigt6.is_some() {
        frame.stress_gpa_voigt6 = trow.stress_gpa_voigt6;
    }
    if frame.fmax_override_ev_a.is_none() {
        frame.fmax_override_ev_a = trow.fmax_ev_a;
    }
    if let Some(gamma) = trow.calm_gamma {
        let n = frame.positions.len();
        match frame.explicit_calm_gamma {
            Some(ref mut vec) if !vec.is_empty() => {
                let cur_max = vec.iter().copied().fold(0.0_f64, f64::max);
                if gamma > cur_max {
                    vec[0] = gamma;
                }
            }
            _ => {
                frame.explicit_calm_gamma = Some(vec![gamma.max(0.0); n.max(1)]);
            }
        }
    }
}

/// Merge parsed LAMMPS thermodynamic table rows into parsed dump frames by timestep.
pub fn merge_lammps_thermo_into_frames(
    frames: &mut [ParsedAtomisticFrame],
    thermo: &ParsedLammpsThermoLog,
) {
    if thermo.rows.is_empty() {
        return;
    }
    let allow_index_fallback = thermo.rows.len() == frames.len();
    for (idx, frame) in frames.iter_mut().enumerate() {
        let matched = thermo.by_step.get(&frame.step).or_else(|| {
            if allow_index_fallback {
                thermo.rows.get(idx)
            } else {
                None
            }
        });
        if let Some(trow) = matched {
            apply_thermo_row_to_frame(frame, trow);
        }
    }
}

// ============================================================================
// Format 1: Extended XYZ & Plain XYZ Frame Scanner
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
        i += 1;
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

enum ScanStatus {
    Frame(Box<ParsedAtomisticFrame>, usize),
    Incomplete,
    Eof(usize),
}

fn parse_one_xyz_frame(
    bytes: &[u8],
    start_offset: usize,
    frame_index: u64,
    fallback_cell: Option<([f32; 9], u16)>,
    strict_newline: bool,
) -> Result<ScanStatus, String> {
    let mut cursor = start_offset;
    let n_atoms_line = loop {
        if cursor >= bytes.len() {
            return Ok(ScanStatus::Eof(cursor));
        }
        let Some((line, next)) = next_line_at(bytes, cursor, strict_newline) else {
            return Ok(ScanStatus::Incomplete);
        };
        let t = line.trim();
        if t.is_empty() {
            cursor = next;
            continue;
        }
        cursor = next;
        break t;
    };

    let n_atoms: usize = n_atoms_line
        .parse()
        .map_err(|_| format!("Invalid XYZ atom count '{n_atoms_line}' at frame {frame_index}."))?;
    if n_atoms == 0 {
        return Err(format!("XYZ frame {frame_index} specifies 0 atoms."));
    }

    let Some((comment_line, after_comment)) = next_line_at(bytes, cursor, strict_newline) else {
        return Ok(ScanStatus::Incomplete);
    };
    cursor = after_comment;

    let mut atom_lines = Vec::with_capacity(n_atoms);
    for _ in 0..n_atoms {
        let Some((aline, next)) = next_line_at(bytes, cursor, strict_newline) else {
            return Ok(ScanStatus::Incomplete);
        };
        cursor = next;
        atom_lines.push(aline);
    }

    let kv_pairs = parse_extxyz_kv_pairs(comment_line);
    let mut cell_opt: Option<[f32; 9]> = None;
    let mut cell_f64_opt: Option<[f64; 9]> = None;
    let mut pbc_mask_opt: Option<u16> = None;
    let mut energy_ev: Option<f64> = None;
    let mut total_ham_ev: Option<f64> = None;
    let mut step_opt: Option<u64> = None;
    let mut time_fs_opt: Option<f64> = None;
    let mut calm_scalar_opt: Option<f64> = None;
    let mut born_eigen_opt: Option<f64> = None;
    let mut props_opt: Option<Vec<ExtXyzPropCol>> = None;
    let mut raw_stress_vals: Option<(String, Vec<f64>)> = None;

    for (k, v) in &kv_pairs {
        let kl = k.to_ascii_lowercase();
        match kl.as_str() {
            "lattice" | "cell" => {
                let nums: Vec<f64> = v
                    .split(|c: char| c.is_whitespace() || c == ',')
                    .filter(|s| !s.is_empty())
                    .filter_map(|s| s.parse::<f64>().ok().filter(|x| x.is_finite()))
                    .collect();
                if nums.len() == 9 {
                    let mut c64 = [0.0_f64; 9];
                    let mut c32 = [0.0_f32; 9];
                    for idx in 0..9 {
                        c64[idx] = nums[idx];
                        c32[idx] = nums[idx] as f32;
                    }
                    cell_f64_opt = Some(c64);
                    cell_opt = Some(c32);
                }
            }
            "pbc" => {
                let flags: Vec<bool> = v
                    .split(|c: char| c.is_whitespace() || c == ',')
                    .filter(|s| !s.is_empty())
                    .map(|tok| matches!(tok, "T" | "t" | "1" | "true" | "True" | "TRUE"))
                    .collect();
                if flags.len() >= 3 {
                    let mask = u16::from(flags[0])
                        | (u16::from(flags[1]) << 1)
                        | (u16::from(flags[2]) << 2);
                    pbc_mask_opt = Some(mask);
                }
            }
            "energy" | "free_energy" | "dft_energy" | "potential_energy" | "pe" | "e" | "etot"
            | "e_tot" | "totenergy" | "total_energy" => {
                if energy_ev.is_none() {
                    if let Ok(val) = v.parse::<f64>() {
                        if val.is_finite() {
                            energy_ev = Some(val);
                        }
                    }
                }
            }
            "total_hamiltonian" | "hamiltonian_ev" => {
                if let Ok(val) = v.parse::<f64>() {
                    if val.is_finite() {
                        total_ham_ev = Some(val);
                    }
                }
            }
            "step" | "istep" | "timestep" => {
                if let Ok(st) = v.parse::<u64>() {
                    step_opt = Some(st);
                }
            }
            "time" | "time_fs" | "sim_time_fs" => {
                if let Ok(tm) = v.parse::<f64>() {
                    if tm.is_finite() {
                        time_fs_opt = Some(tm);
                    }
                }
            }
            "calm_gamma" | "ood_score" | "max_gamma" | "gamma_max" | "calm_max" => {
                if let Ok(g) = v.parse::<f64>() {
                    if g.is_finite() {
                        calm_scalar_opt = Some(g.max(0.0));
                    }
                }
            }
            "born_min_eigen_gpa" => {
                if let Ok(b) = v.parse::<f64>() {
                    if b.is_finite() {
                        born_eigen_opt = Some(b);
                    }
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
                    .filter_map(|s| s.parse::<f64>().ok().filter(|x| x.is_finite()))
                    .collect();
                if nums.len() == 6 || nums.len() == 9 {
                    raw_stress_vals = Some((kl, nums));
                }
            }
            _ => {}
        }
    }

    // Plain XYZ comment energy fallback (`E = -123.45` or `Energy: -123.45`):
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
                    if val.is_finite() {
                        energy_ev = Some(val);
                        break;
                    }
                }
            }
        }
    }

    let mut species_col = 0_usize;
    let mut pos_col = 1_usize;
    let mut force_col: Option<usize> = None;
    let mut calm_col: Option<usize> = None;
    let mut atom_pe_col: Option<usize> = None;
    let mut explicit_props = false;

    if let Some(ref props) = props_opt {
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
                "forces" | "force" | "f" | "dft_forces"
                    if prop.count >= 3 && force_col.is_none() =>
                {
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
            && toks[4..7]
                .iter()
                .all(|t| t.parse::<f64>().is_ok_and(|x| x.is_finite()))
        {
            force_col = Some(4);
            has_forces = true;
        }
        let min_needed = (pos_col + 3).max(species_col + 1);
        if toks.len() < min_needed {
            return Err(format!(
                "XYZ frame {frame_index} atom {a_idx} has {} columns, expected >= {min_needed}.",
                toks.len()
            ));
        }
        let z = atomic_number_by_symbol(toks[species_col]).ok_or_else(|| {
            format!(
                "Unrecognized chemical species '{}' in XYZ frame {frame_index} atom {a_idx}.",
                toks[species_col]
            )
        })?;
        let x: f32 = toks[pos_col]
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or_else(|| {
                format!(
                    "Invalid x coordinate '{}' at frame {frame_index}.",
                    toks[pos_col]
                )
            })?;
        let y: f32 = toks[pos_col + 1]
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or_else(|| {
                format!(
                    "Invalid y coordinate '{}' at frame {frame_index}.",
                    toks[pos_col + 1]
                )
            })?;
        let zc: f32 = toks[pos_col + 2]
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or_else(|| {
                format!(
                    "Invalid z coordinate '{}' at frame {frame_index}.",
                    toks[pos_col + 2]
                )
            })?;
        atomic_numbers.push(z);
        positions.push([x, y, zc]);

        if let Some(fc) = force_col {
            if fc + 2 < toks.len() {
                match (
                    toks[fc].parse::<f64>(),
                    toks[fc + 1].parse::<f64>(),
                    toks[fc + 2].parse::<f64>(),
                ) {
                    (Ok(fx), Ok(fy), Ok(fz))
                        if fx.is_finite() && fy.is_finite() && fz.is_finite() =>
                    {
                        forces_vec.push([fx, fy, fz]);
                    }
                    _ => {
                        has_forces = false;
                    }
                }
            } else {
                has_forces = false;
            }
        }
        if let Some(cc) = calm_col {
            if let Some(val) = toks
                .get(cc)
                .and_then(|s| s.parse::<f64>().ok())
                .filter(|v| v.is_finite())
            {
                calm_vec.push(val.max(0.0));
            }
        }
        if let Some(ec) = atom_pe_col {
            if let Some(val) = toks
                .get(ec)
                .and_then(|s| s.parse::<f64>().ok())
                .filter(|v| v.is_finite())
            {
                sum_atom_pe += val;
                count_atom_pe += 1;
            }
        }
    }

    if energy_ev.is_none() && count_atom_pe == n_atoms {
        energy_ev = Some(sum_atom_pe);
    }

    let (cell, pbc_mask, has_explicit_cell) = if let Some(c) = cell_opt {
        (c, pbc_mask_opt.unwrap_or(0b111), true)
    } else if let Some((fb_c, fb_pbc)) = fallback_cell {
        (fb_c, pbc_mask_opt.unwrap_or(fb_pbc), true)
    } else {
        let inferred = PeriodicCell::inferred_open_bounding_box(&positions, 4.0);
        (
            inferred.to_row_major_f32(),
            pbc_mask_opt.unwrap_or(0),
            false,
        )
    };

    let stress_gpa_voigt6 = raw_stress_vals.and_then(|(kind, vals)| {
        let pcell = if let Some(c64) = cell_f64_opt {
            PeriodicCell::from_row_major_f64(&c64, pbc_mask)
        } else {
            PeriodicCell::from_row_major_f32(&cell, pbc_mask)
        };
        let scale = if kind == "virial" {
            let vol = pcell.volume_a3.max(1e-6);
            EV_PER_A3_TO_GPA / vol
        } else {
            EV_PER_A3_TO_GPA
        };
        if vals.len() == 6 {
            // ASE Voigt-6 `[xx, yy, zz, yz, xz, xy]`
            Some([
                vals[0] * scale,
                vals[1] * scale,
                vals[2] * scale,
                vals[3] * scale,
                vals[4] * scale,
                vals[5] * scale,
            ])
        } else if vals.len() == 9 {
            // 3x3 `[xx, xy, xz, yx, yy, yz, zx, zy, zz]` -> Voigt-6 `[xx, yy, zz, yz, xz, xy]`
            Some([
                vals[0] * scale,
                vals[4] * scale,
                vals[8] * scale,
                0.5 * (vals[5] + vals[7]) * scale,
                0.5 * (vals[2] + vals[6]) * scale,
                0.5 * (vals[1] + vals[3]) * scale,
            ])
        } else {
            None
        }
    });

    let explicit_calm_gamma = if calm_vec.len() == n_atoms {
        Some(calm_vec)
    } else {
        calm_scalar_opt.map(|s| vec![s; n_atoms])
    };

    Ok(ScanStatus::Frame(
        Box::new(ParsedAtomisticFrame {
            step: step_opt.unwrap_or(frame_index),
            sim_time_fs: time_fs_opt,
            pbc_mask,
            cell,
            atomic_numbers,
            positions,
            forces: (has_forces && forces_vec.len() == n_atoms).then_some(forces_vec),
            energy_ev,
            stress_gpa_voigt6,
            explicit_calm_gamma,
            total_hamiltonian_ev: total_ham_ev,
            fmax_override_ev_a: None,
            measured_born_min_eigen_gpa: born_eigen_opt,
            has_explicit_cell,
            comment_hint: comment_line.to_owned(),
        }),
        cursor,
    ))
}

// ============================================================================
// Format 2: LAMMPS Dump Frame Scanner (Orthorhombic & Triclinic `xy xz yz`)
// ============================================================================

#[derive(Clone, Copy, PartialEq, Eq)]
enum LammpsCoordMode {
    Cartesian,
    Scaled,
}

fn default_lammps_palette_z(type_id: u32) -> u8 {
    // Common fallback mapping when neither `element` column nor `log.lammps` `mass`/`pair_coeff` is supplied.
    match type_id {
        1 => 29, // Cu / primary metal default if single-type, or indexable
        _ => type_id.clamp(1, 118) as u8,
    }
}

fn parse_one_lammps_frame(
    bytes: &[u8],
    start_offset: usize,
    frame_index: u64,
    type_to_z: &BTreeMap<u32, u8>,
    strict_newline: bool,
) -> Result<ScanStatus, String> {
    let mut cursor = start_offset;
    let first_hdr = loop {
        if cursor >= bytes.len() {
            return Ok(ScanStatus::Eof(cursor));
        }
        let Some((line, next)) = next_line_at(bytes, cursor, strict_newline) else {
            return Ok(ScanStatus::Incomplete);
        };
        let t = line.trim();
        if t.is_empty() {
            cursor = next;
            continue;
        }
        cursor = next;
        break t.to_owned();
    };

    if !first_hdr.starts_with("ITEM:") {
        return Err(format!(
            "Expected 'ITEM:' header in LAMMPS dump at frame {frame_index}, found '{first_hdr}'."
        ));
    }

    let mut cur_item = first_hdr;
    let mut step = frame_index;
    let mut sim_time_fs: Option<f64> = None;
    let mut n_atoms_opt: Option<usize> = None;
    let mut box_info_opt: Option<(PeriodicCell, [f64; 3])> = None;
    let atoms_header: String;

    loop {
        if cur_item == "ITEM: TIME" {
            let Some((tline, next)) = next_line_at(bytes, cursor, strict_newline) else {
                return Ok(ScanStatus::Incomplete);
            };
            cursor = next;
            if let Ok(t_val) = tline.trim().parse::<f64>() {
                if t_val.is_finite() {
                    sim_time_fs = Some(t_val * 1000.0);
                }
            }
        } else if cur_item == "ITEM: TIMESTEP" {
            let Some((sline, next)) = next_line_at(bytes, cursor, strict_newline) else {
                return Ok(ScanStatus::Incomplete);
            };
            cursor = next;
            let raw_step: i64 = sline
                .split_whitespace()
                .next()
                .unwrap_or("0")
                .parse()
                .map_err(|_| format!("Invalid LAMMPS TIMESTEP '{}'.", sline.trim()))?;
            step = raw_step.max(0) as u64;
        } else if cur_item == "ITEM: NUMBER OF ATOMS" {
            let Some((nline, next)) = next_line_at(bytes, cursor, strict_newline) else {
                return Ok(ScanStatus::Incomplete);
            };
            cursor = next;
            let n: usize = nline
                .trim()
                .parse()
                .map_err(|_| format!("Invalid LAMMPS NUMBER OF ATOMS '{}'.", nline.trim()))?;
            if n == 0 {
                return Err(format!(
                    "LAMMPS dump frame {frame_index} specifies 0 atoms."
                ));
            }
            n_atoms_opt = Some(n);
        } else if let Some(rest) = cur_item.strip_prefix("ITEM: BOX BOUNDS") {
            let hdr_toks: Vec<&str> = rest.split_whitespace().collect();
            let is_triclinic = hdr_toks.len() >= 3
                && hdr_toks[0].eq_ignore_ascii_case("xy")
                && hdr_toks[1].eq_ignore_ascii_case("xz")
                && hdr_toks[2].eq_ignore_ascii_case("yz");
            let b_toks = if is_triclinic {
                &hdr_toks[3..]
            } else {
                &hdr_toks[..]
            };
            let pbc_mask = if b_toks.len() >= 3 {
                let mut m = 0_u16;
                for (axis, tok) in b_toks.iter().take(3).enumerate() {
                    if tok.starts_with('p') || tok.starts_with('P') {
                        m |= 1 << axis;
                    }
                }
                m
            } else {
                0b111
            };

            let mut rows = [[0.0_f64; 3]; 3];
            let mut cols_per_row = [0_usize; 3];
            for r in 0..3 {
                let Some((bline, next)) = next_line_at(bytes, cursor, strict_newline) else {
                    return Ok(ScanStatus::Incomplete);
                };
                cursor = next;
                let vals: Vec<f64> = bline
                    .split_whitespace()
                    .filter_map(|s| s.parse::<f64>().ok().filter(|v| v.is_finite()))
                    .collect();
                if vals.len() < 2 || (is_triclinic && vals.len() < 3) {
                    return Err(format!(
                        "Malformed LAMMPS BOX BOUNDS line '{bline}' at frame {frame_index}."
                    ));
                }
                cols_per_row[r] = vals.len();
                for (i, &v) in vals.iter().take(3).enumerate() {
                    rows[r][i] = v;
                }
            }
            let has_tilts = is_triclinic || cols_per_row.iter().all(|&c| c >= 3);
            let (xy, xz, yz) = if has_tilts {
                (rows[0][2], rows[1][2], rows[2][2])
            } else {
                (0.0, 0.0, 0.0)
            };
            let (pcell, origin) = PeriodicCell::lammps_box_bounds_with_origin(
                rows[0][0], rows[0][1], xy, rows[1][0], rows[1][1], xz, rows[2][0], rows[2][1], yz,
                pbc_mask,
            );
            box_info_opt = Some((pcell, origin));
        } else if cur_item.starts_with("ITEM: ATOMS") {
            atoms_header = cur_item;
            break;
        } else {
            let Some((_, next)) = next_line_at(bytes, cursor, strict_newline) else {
                return Ok(ScanStatus::Incomplete);
            };
            cursor = next;
        }

        let Some((next_hdr, next)) = next_line_at(bytes, cursor, strict_newline) else {
            return Ok(ScanStatus::Incomplete);
        };
        cursor = next;
        cur_item = next_hdr.trim().to_owned();
    }

    let n_atoms = n_atoms_opt
        .ok_or_else(|| format!("LAMMPS dump frame {frame_index} missing NUMBER OF ATOMS."))?;
    let (pcell, origin) = box_info_opt
        .ok_or_else(|| format!("LAMMPS dump frame {frame_index} missing BOX BOUNDS."))?;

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
    let elem_col = find_col(&["element", "species", "sym", "symbol"]);
    let z_col = find_col(&["atomic_number", "anum"]);
    let type_col = find_col(&["type", "atype"]);

    let (x_col, y_col, zc_col, coord_mode) = if let (Some(xc), Some(yc), Some(zc)) =
        (find_col(&["xu"]), find_col(&["yu"]), find_col(&["zu"]))
    {
        (xc, yc, zc, LammpsCoordMode::Cartesian)
    } else if let (Some(xc), Some(yc), Some(zc)) =
        (find_col(&["x"]), find_col(&["y"]), find_col(&["z"]))
    {
        (xc, yc, zc, LammpsCoordMode::Cartesian)
    } else if let (Some(xc), Some(yc), Some(zc)) =
        (find_col(&["xsu"]), find_col(&["ysu"]), find_col(&["zsu"]))
    {
        (xc, yc, zc, LammpsCoordMode::Scaled)
    } else if let (Some(xc), Some(yc), Some(zc)) =
        (find_col(&["xs"]), find_col(&["ys"]), find_col(&["zs"]))
    {
        (xc, yc, zc, LammpsCoordMode::Scaled)
    } else if cols.is_empty() {
        (2, 3, 4, LammpsCoordMode::Scaled)
    } else {
        return Err(format!(
            "LAMMPS dump frame {frame_index} missing coordinate columns in '{atoms_header}'."
        ));
    };

    let fx_col = find_col(&["fx", "f_x"]);
    let fy_col = find_col(&["fy", "f_y"]);
    let fz_col = find_col(&["fz", "f_z"]);
    let pe_col = find_col(&["c_pe", "pe", "v_pe", "c_epot"]);
    let calm_col = find_col(&[
        "c_calm",
        "v_calm",
        "calm_gamma",
        "f_lupine_pair_gamma",
        "f_calm",
        "c_gamma",
        "ood_score",
        "gamma",
    ]);

    let mut raw_atom_lines = Vec::with_capacity(n_atoms);
    for _ in 0..n_atoms {
        let Some((aline, next)) = next_line_at(bytes, cursor, strict_newline) else {
            return Ok(ScanStatus::Incomplete);
        };
        cursor = next;
        raw_atom_lines.push(aline);
    }

    struct LammpsAtomRec {
        sort_id: i64,
        orig_idx: usize,
        z: u8,
        pos: [f32; 3],
        force: Option<[f64; 3]>,
        pe: Option<f64>,
        calm: Option<f64>,
    }

    let mut records = Vec::with_capacity(n_atoms);
    let max_coord_idx = x_col.max(y_col).max(zc_col);

    for (row_idx, aline) in raw_atom_lines.iter().enumerate() {
        let toks: Vec<&str> = aline.split_whitespace().collect();
        if toks.len() <= max_coord_idx {
            return Err(format!(
                "LAMMPS frame {frame_index} row {row_idx} has {} cols, needed > {max_coord_idx}.",
                toks.len()
            ));
        }
        let sort_id = id_col
            .and_then(|c| toks.get(c))
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(row_idx as i64);

        let z = if let Some(ec) = elem_col {
            toks.get(ec)
                .and_then(|s| atomic_number_by_symbol(s))
                .ok_or_else(|| {
                    format!(
                        "Invalid LAMMPS element '{}' at frame {frame_index}.",
                        toks[ec]
                    )
                })?
        } else if let Some(zc) = z_col {
            toks.get(zc)
                .and_then(|s| atomic_number_by_symbol(s))
                .unwrap_or(14)
        } else if let Some(tc) = type_col {
            let ty = toks
                .get(tc)
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(1);
            type_to_z
                .get(&ty)
                .copied()
                .unwrap_or_else(|| default_lammps_palette_z(ty))
        } else if cols.is_empty() && toks.len() >= 5 {
            let ty = toks[1].parse::<u32>().unwrap_or(1);
            type_to_z
                .get(&ty)
                .copied()
                .unwrap_or_else(|| default_lammps_palette_z(ty))
        } else {
            14
        };

        let c0: f64 = toks[x_col]
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or_else(|| {
                format!(
                    "Invalid LAMMPS coord '{}' at frame {frame_index}.",
                    toks[x_col]
                )
            })?;
        let c1: f64 = toks[y_col]
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or_else(|| {
                format!(
                    "Invalid LAMMPS coord '{}' at frame {frame_index}.",
                    toks[y_col]
                )
            })?;
        let c2: f64 = toks[zc_col]
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or_else(|| {
                format!(
                    "Invalid LAMMPS coord '{}' at frame {frame_index}.",
                    toks[zc_col]
                )
            })?;

        let pos = match coord_mode {
            LammpsCoordMode::Cartesian => [
                (c0 - origin[0]) as f32,
                (c1 - origin[1]) as f32,
                (c2 - origin[2]) as f32,
            ],
            LammpsCoordMode::Scaled => [
                (c0 * pcell.h[0] + c1 * pcell.h[3] + c2 * pcell.h[6]) as f32,
                (c0 * pcell.h[1] + c1 * pcell.h[4] + c2 * pcell.h[7]) as f32,
                (c0 * pcell.h[2] + c1 * pcell.h[5] + c2 * pcell.h[8]) as f32,
            ],
        };

        let force = match (fx_col, fy_col, fz_col) {
            (Some(fxc), Some(fyc), Some(fzc))
                if fxc < toks.len() && fyc < toks.len() && fzc < toks.len() =>
            {
                match (
                    toks[fxc].parse::<f64>(),
                    toks[fyc].parse::<f64>(),
                    toks[fzc].parse::<f64>(),
                ) {
                    (Ok(fx), Ok(fy), Ok(fz))
                        if fx.is_finite() && fy.is_finite() && fz.is_finite() =>
                    {
                        Some([fx, fy, fz])
                    }
                    _ => None,
                }
            }
            _ => None,
        };
        let pe = pe_col
            .and_then(|c| toks.get(c))
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|v| v.is_finite());
        let calm = calm_col
            .and_then(|c| toks.get(c))
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|v| v.is_finite())
            .map(|g| g.max(0.0));

        records.push(LammpsAtomRec {
            sort_id,
            orig_idx: row_idx,
            z,
            pos,
            force,
            pe,
            calm,
        });
    }

    if id_col.is_some() || cols.is_empty() {
        records.sort_by_key(|r| (r.sort_id, r.orig_idx));
    }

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

    Ok(ScanStatus::Frame(
        Box::new(ParsedAtomisticFrame {
            step,
            sim_time_fs,
            pbc_mask: pcell.pbc_mask,
            cell: pcell.to_row_major_f32(),
            atomic_numbers,
            positions,
            forces: (forces.len() == n_atoms).then_some(forces),
            energy_ev: (pe_cnt == n_atoms).then_some(pe_sum),
            stress_gpa_voigt6: None,
            explicit_calm_gamma: (calm_vec.len() == n_atoms).then_some(calm_vec),
            total_hamiltonian_ev: None,
            fmax_override_ev_a: None,
            measured_born_min_eigen_gpa: None,
            has_explicit_cell: true,
            comment_hint: String::new(),
        }),
        cursor,
    ))
}

// ============================================================================
// Format 3: Incremental VASP `OUTCAR` & `POSCAR` / `XDATCAR` Stream States
// ============================================================================

#[derive(Clone, Debug)]
struct OutcarStreamState {
    vrhfin_species: Vec<u8>,
    titel_species: Vec<u8>,
    potcar_species: Vec<u8>,
    ions_per_type: Vec<usize>,
    potim_fs: f64,
    current_cell: Option<[f32; 9]>,
    current_stress_gpa: Option<[f64; 6]>,
    frame_count: u64,
}

impl Default for OutcarStreamState {
    fn default() -> Self {
        Self {
            vrhfin_species: Vec::new(),
            titel_species: Vec::new(),
            potcar_species: Vec::new(),
            ions_per_type: Vec::new(),
            potim_fs: 1.0,
            current_cell: None,
            current_stress_gpa: None,
            frame_count: 0,
        }
    }
}

impl OutcarStreamState {
    fn build_z_list(&self, n_total: usize) -> Vec<u8> {
        let species = if !self.vrhfin_species.is_empty() {
            &self.vrhfin_species
        } else if !self.titel_species.is_empty() {
            &self.titel_species
        } else {
            &self.potcar_species
        };
        if !self.ions_per_type.is_empty() && self.ions_per_type.iter().sum::<usize>() == n_total {
            let mut z_list = Vec::with_capacity(n_total);
            for (idx, &cnt) in self.ions_per_type.iter().enumerate() {
                let z = species
                    .get(idx)
                    .copied()
                    .unwrap_or(((idx + 1).clamp(1, 118)) as u8);
                z_list.extend(std::iter::repeat_n(z, cnt));
            }
            z_list
        } else {
            let z0 = species.first().copied().unwrap_or(14);
            vec![z0; n_total]
        }
    }

    fn drain_from_buffer(
        &mut self,
        bytes: &[u8],
        start_offset: usize,
        strict_newline: bool,
    ) -> Result<(Vec<ParsedAtomisticFrame>, usize), String> {
        let mut cursor = start_offset;
        let mut out = Vec::new();

        while cursor < bytes.len() {
            let line_start = cursor;
            let Some((line, next_off)) = next_line_at(bytes, cursor, strict_newline) else {
                break;
            };
            let t = line.trim();

            if let Some(after) = t.strip_prefix("VRHFIN") {
                if let Some(eq_rest) = after.trim_start().strip_prefix('=') {
                    let sym_part = eq_rest.split(':').next().unwrap_or("").trim();
                    if let Some(z) = atomic_number_by_symbol(sym_part) {
                        self.vrhfin_species.push(z);
                    }
                }
                cursor = next_off;
                continue;
            }
            if let Some(after) = t.strip_prefix("TITEL") {
                if let Some(eq_rest) = after.trim_start().strip_prefix('=') {
                    for tok in eq_rest.split_whitespace() {
                        if let Some(z) = atomic_number_by_symbol(tok) {
                            self.titel_species.push(z);
                            break;
                        }
                    }
                }
                cursor = next_off;
                continue;
            }
            if let Some(after) = t.strip_prefix("POTCAR:") {
                if self.ions_per_type.is_empty() {
                    for tok in after.split_whitespace() {
                        if let Some(z) = atomic_number_by_symbol(tok) {
                            self.potcar_species.push(z);
                            break;
                        }
                    }
                }
                cursor = next_off;
                continue;
            }
            if t.contains("ions per type") {
                if let Some(rhs) = t.split('=').nth(1) {
                    let counts: Vec<usize> = rhs
                        .split_whitespace()
                        .filter_map(|s| s.parse::<usize>().ok().filter(|&c| c > 0))
                        .collect();
                    if !counts.is_empty() {
                        self.ions_per_type = counts;
                    }
                }
                cursor = next_off;
                continue;
            }
            if t.starts_with("POTIM") {
                if let Some(rhs) = t.split('=').nth(1) {
                    if let Some(val) = rhs
                        .split_whitespace()
                        .next()
                        .and_then(|s| s.parse::<f64>().ok())
                    {
                        if val.is_finite() && val > 0.0 {
                            self.potim_fs = val;
                        }
                    }
                }
                cursor = next_off;
                continue;
            }

            if t.starts_with("direct lattice vectors") {
                let mut vec_cur = next_off;
                let mut rows = [[0.0_f64; 3]; 3];
                let mut complete = true;
                let mut valid = true;
                for row in &mut rows {
                    let Some((vline, vnext)) = next_line_at(bytes, vec_cur, strict_newline) else {
                        complete = false;
                        break;
                    };
                    vec_cur = vnext;
                    let nums = split_vasp_floats(vline);
                    if nums.len() >= 3 {
                        row[0] = nums[0];
                        row[1] = nums[1];
                        row[2] = nums[2];
                    } else {
                        valid = false;
                    }
                }
                if !complete {
                    cursor = line_start;
                    break;
                }
                if valid {
                    self.current_cell = Some([
                        rows[0][0] as f32,
                        rows[0][1] as f32,
                        rows[0][2] as f32,
                        rows[1][0] as f32,
                        rows[1][1] as f32,
                        rows[1][2] as f32,
                        rows[2][0] as f32,
                        rows[2][1] as f32,
                        rows[2][2] as f32,
                    ]);
                }
                cursor = vec_cur;
                continue;
            }

            if let Some(rest) = t.strip_prefix("in kB") {
                let vals = split_vasp_floats(rest);
                if vals.len() >= 6 {
                    // VASP `in kB`: `XX YY ZZ XY YZ ZX` -> Voigt-6 `[xx, yy, zz, yz, xz, xy]` in GPa (`kBar * 0.1`)
                    self.current_stress_gpa = Some([
                        vals[0] * KBAR_TO_GPA,
                        vals[1] * KBAR_TO_GPA,
                        vals[2] * KBAR_TO_GPA,
                        vals[4] * KBAR_TO_GPA,
                        vals[5] * KBAR_TO_GPA,
                        vals[3] * KBAR_TO_GPA,
                    ]);
                }
                cursor = next_off;
                continue;
            }

            if t.starts_with("POSITION") && t.contains("TOTAL-FORCE") {
                let Some((sep_line, mut scan_cur)) = next_line_at(bytes, next_off, strict_newline)
                else {
                    cursor = line_start;
                    break;
                };
                if !sep_line.trim().starts_with("---") {
                    cursor = next_off;
                    continue;
                }

                let mut positions = Vec::new();
                let mut forces = Vec::new();
                let mut closed_sep = false;
                let mut incomplete_table = false;

                loop {
                    let Some((row_line, after_row)) = next_line_at(bytes, scan_cur, strict_newline)
                    else {
                        incomplete_table = true;
                        break;
                    };
                    scan_cur = after_row;
                    let rt = row_line.trim();
                    if rt.starts_with("---") {
                        closed_sep = true;
                        break;
                    }
                    let nums = split_vasp_floats(rt);
                    if nums.len() >= 6 {
                        positions.push([nums[0] as f32, nums[1] as f32, nums[2] as f32]);
                        forces.push([nums[3], nums[4], nums[5]]);
                    } else {
                        break;
                    }
                }

                if incomplete_table || !closed_sep || positions.is_empty() {
                    if strict_newline {
                        cursor = line_start;
                        break;
                    } else if !closed_sep || positions.is_empty() {
                        cursor = scan_cur;
                        continue;
                    }
                }

                if !self.ions_per_type.is_empty() {
                    let exp_n: usize = self.ions_per_type.iter().sum();
                    if exp_n > 0 && positions.len() != exp_n {
                        return Err(format!(
                            "VASP OUTCAR step {} has {} ions, but header declared {exp_n}.",
                            self.frame_count,
                            positions.len()
                        ));
                    }
                }

                // Scan ahead to `TOTEN` (or next `POSITION` / `in kB` / `direct lattice vectors`)
                let mut toten_ev: Option<f64> = None;
                let mut no_entropy_ev: Option<f64> = None;
                let mut etotal_ham: Option<f64> = None;
                let mut energy_scan_cur = scan_cur;
                let mut hit_next_block = false;
                let mut reached_incomplete_tail = false;

                while energy_scan_cur < bytes.len() {
                    let peek_start = energy_scan_cur;
                    let Some((eline, after_eline)) =
                        next_line_at(bytes, energy_scan_cur, strict_newline)
                    else {
                        reached_incomplete_tail = true;
                        break;
                    };
                    let et = eline.trim();
                    if (et.starts_with("POSITION") && et.contains("TOTAL-FORCE"))
                        || et.starts_with("direct lattice vectors")
                        || et.starts_with("in kB")
                    {
                        energy_scan_cur = peek_start;
                        hit_next_block = true;
                        break;
                    }
                    energy_scan_cur = after_eline;

                    if et.starts_with("free  energy   TOTEN") || et.starts_with("free energy TOTEN")
                    {
                        if let Some(rhs) = et.split('=').nth(1) {
                            toten_ev = split_vasp_floats(rhs).first().copied();
                        }
                    } else if et.contains("energy  without entropy") {
                        if let Some(rhs) = et.split('=').nth(1) {
                            no_entropy_ev = split_vasp_floats(rhs).first().copied();
                        }
                        // In standard VASP relaxation (`IBRION=1/2`), `energy without entropy` is the
                        // final energy line of the ionic step; check if `ETOTAL` immediately follows,
                        // otherwise stop scanning so we don't consume the next step's `in kB`/`lattice`!
                        if toten_ev.is_some() {
                            // Peek up to 4 lines for AIMD `total energy   ETOTAL` without consuming `in kB`/`lattice`
                            let mut aimd_cur = energy_scan_cur;
                            for _ in 0..5 {
                                let Some((aline, after_a)) =
                                    next_line_at(bytes, aimd_cur, strict_newline)
                                else {
                                    break;
                                };
                                let at = aline.trim();
                                if at.starts_with("direct lattice vectors")
                                    || at.starts_with("in kB")
                                    || (at.starts_with("POSITION") && at.contains("TOTAL-FORCE"))
                                {
                                    break;
                                }
                                aimd_cur = after_a;
                                if at.starts_with("total energy   ETOTAL") {
                                    if let Some(rhs) = at.split('=').nth(1) {
                                        etotal_ham = split_vasp_floats(rhs).first().copied();
                                        energy_scan_cur = aimd_cur;
                                        break;
                                    }
                                }
                            }
                            break;
                        }
                    } else if et.starts_with("total energy   ETOTAL") {
                        if let Some(rhs) = et.split('=').nth(1) {
                            etotal_ham = split_vasp_floats(rhs).first().copied();
                            break;
                        }
                    }
                }

                let resolved_energy = toten_ev.or(no_entropy_ev);
                if resolved_energy.is_none() && strict_newline && !hit_next_block {
                    // Hold back this ionic step until VASP flushes `TOTEN`
                    cursor = line_start;
                    break;
                }
                if reached_incomplete_tail && resolved_energy.is_none() && strict_newline {
                    cursor = line_start;
                    break;
                }

                let step_no = self.frame_count;
                self.frame_count += 1;
                let z_vec = self.build_z_list(positions.len());
                let (cell, has_explicit_cell) = match self.current_cell {
                    Some(c) => (c, true),
                    None => (
                        PeriodicCell::inferred_open_bounding_box(&positions, 4.0)
                            .to_row_major_f32(),
                        false,
                    ),
                };

                out.push(ParsedAtomisticFrame {
                    step: step_no,
                    sim_time_fs: Some((step_no as f64) * self.potim_fs),
                    pbc_mask: if has_explicit_cell { 0b111 } else { 0 },
                    cell,
                    atomic_numbers: z_vec,
                    positions,
                    forces: Some(forces),
                    energy_ev: resolved_energy,
                    stress_gpa_voigt6: self.current_stress_gpa,
                    explicit_calm_gamma: None,
                    total_hamiltonian_ev: etotal_ham,
                    fmax_override_ev_a: None,
                    measured_born_min_eigen_gpa: None,
                    has_explicit_cell,
                    comment_hint: "VASP OUTCAR".to_owned(),
                });
                cursor = energy_scan_cur;
                continue;
            }

            cursor = next_off;
        }

        Ok((out, cursor))
    }
}

#[derive(Clone, Debug)]
struct VaspPoscarHeader {
    comment: String,
    lin_scales: [f64; 3],
    cell: [f32; 9],
    atomic_numbers: Vec<u8>,
}

#[derive(Clone, Debug, Default)]
struct PoscarXdatcarStreamState {
    header: Option<VaspPoscarHeader>,
    is_xdatcar: Option<bool>,
    single_poscar_finished: bool,
    frame_count: u64,
}

fn try_parse_vasp_poscar_header(
    bytes: &[u8],
    start_offset: usize,
    strict_newline: bool,
) -> Result<Option<(VaspPoscarHeader, usize)>, String> {
    let mut cursor = start_offset;
    let comment = loop {
        if cursor >= bytes.len() {
            return Ok(None);
        }
        let Some((line, next)) = next_line_at(bytes, cursor, strict_newline) else {
            return Ok(None);
        };
        if line.trim().is_empty() && cursor == start_offset {
            cursor = next;
            continue;
        }
        cursor = next;
        break line.trim().to_owned();
    };

    let Some((scale_line, next1)) = next_line_at(bytes, cursor, strict_newline) else {
        return Ok(None);
    };
    cursor = next1;
    let scale_nums = split_vasp_floats(scale_line);
    if scale_nums.is_empty() || scale_nums.len() > 3 || scale_nums[0] == 0.0 {
        return Err(format!(
            "Invalid VASP scale factor line '{}'.",
            scale_line.trim()
        ));
    }

    let mut raw_vecs = [[0.0_f64; 3]; 3];
    for rv in &mut raw_vecs {
        let Some((lat_line, next_lat)) = next_line_at(bytes, cursor, strict_newline) else {
            return Ok(None);
        };
        cursor = next_lat;
        let v = split_vasp_floats(lat_line);
        if v.len() < 3 {
            return Err(format!(
                "Expected 3 VASP lattice floats in '{}'.",
                lat_line.trim()
            ));
        }
        *rv = [v[0], v[1], v[2]];
    }

    let lin_scales = if scale_nums.len() == 3 {
        if scale_nums.iter().any(|&s| s <= 0.0) {
            return Err("VASP 3-axis scale factors must all be positive.".into());
        }
        [scale_nums[0], scale_nums[1], scale_nums[2]]
    } else if scale_nums[0] > 0.0 {
        [scale_nums[0]; 3]
    } else {
        let target_vol = -scale_nums[0];
        let det = (raw_vecs[0][0]
            * (raw_vecs[1][1] * raw_vecs[2][2] - raw_vecs[1][2] * raw_vecs[2][1])
            - raw_vecs[0][1] * (raw_vecs[1][0] * raw_vecs[2][2] - raw_vecs[1][2] * raw_vecs[2][0])
            + raw_vecs[0][2] * (raw_vecs[1][0] * raw_vecs[2][1] - raw_vecs[1][1] * raw_vecs[2][0]))
            .abs();
        if det <= 1e-12 {
            return Err("Singular VASP lattice vectors with negative volume scale.".into());
        }
        [(target_vol / det).cbrt(); 3]
    };

    let cell = [
        (raw_vecs[0][0] * lin_scales[0]) as f32,
        (raw_vecs[0][1] * lin_scales[1]) as f32,
        (raw_vecs[0][2] * lin_scales[2]) as f32,
        (raw_vecs[1][0] * lin_scales[0]) as f32,
        (raw_vecs[1][1] * lin_scales[1]) as f32,
        (raw_vecs[1][2] * lin_scales[2]) as f32,
        (raw_vecs[2][0] * lin_scales[0]) as f32,
        (raw_vecs[2][1] * lin_scales[1]) as f32,
        (raw_vecs[2][2] * lin_scales[2]) as f32,
    ];

    let Some((line5, next5)) = next_line_at(bytes, cursor, strict_newline) else {
        return Ok(None);
    };
    cursor = next5;
    let l5_toks: Vec<&str> = line5.split_whitespace().collect();
    if l5_toks.is_empty() {
        return Err("Empty VASP species / ion-counts line.".into());
    }

    let (species_zs, counts) = if l5_toks
        .iter()
        .all(|t| t.as_bytes().first().is_some_and(u8::is_ascii_alphabetic))
    {
        let mut zs = Vec::with_capacity(l5_toks.len());
        for tok in &l5_toks {
            let z = atomic_number_by_symbol(tok)
                .ok_or_else(|| format!("Unrecognized VASP species symbol '{tok}'."))?;
            zs.push(z);
        }
        let Some((line6, next6)) = next_line_at(bytes, cursor, strict_newline) else {
            return Ok(None);
        };
        cursor = next6;
        let c_toks: Vec<&str> = line6.split_whitespace().collect();
        if c_toks.len() != zs.len() {
            return Err(format!(
                "VASP ion-counts length ({}) disagrees with species count ({}).",
                c_toks.len(),
                zs.len()
            ));
        }
        let mut cnts = Vec::with_capacity(c_toks.len());
        for ct in c_toks {
            let v: usize = ct
                .parse()
                .map_err(|_| format!("Invalid VASP ion count '{ct}'."))?;
            if v == 0 {
                return Err("VASP ion counts must be >= 1.".into());
            }
            cnts.push(v);
        }
        (zs, cnts)
    } else {
        let mut cnts = Vec::with_capacity(l5_toks.len());
        for ct in &l5_toks {
            let v: usize = ct
                .parse()
                .map_err(|_| format!("Invalid VASP-4 ion count '{ct}'."))?;
            if v == 0 {
                return Err("VASP-4 ion counts must be >= 1.".into());
            }
            cnts.push(v);
        }
        let inferred: Vec<u8> = comment
            .split_whitespace()
            .filter_map(atomic_number_by_symbol)
            .collect();
        let zs = if inferred.len() == cnts.len() {
            inferred
        } else {
            (0..cnts.len())
                .map(|i| ((i + 1).clamp(1, 118)) as u8)
                .collect()
        };
        (zs, cnts)
    };

    let n_total: usize = counts.iter().sum();
    let mut atomic_numbers = Vec::with_capacity(n_total);
    for (z, cnt) in species_zs.into_iter().zip(counts) {
        atomic_numbers.extend(std::iter::repeat_n(z, cnt));
    }

    Ok(Some((
        VaspPoscarHeader {
            comment,
            lin_scales,
            cell,
            atomic_numbers,
        },
        cursor,
    )))
}

impl PoscarXdatcarStreamState {
    fn drain_from_buffer(
        &mut self,
        bytes: &[u8],
        start_offset: usize,
        strict_newline: bool,
    ) -> Result<(Vec<ParsedAtomisticFrame>, usize), String> {
        let mut cursor = start_offset;
        let mut out = Vec::new();

        if self.single_poscar_finished {
            return Ok((out, bytes.len()));
        }

        if self.header.is_none() {
            match try_parse_vasp_poscar_header(bytes, cursor, strict_newline)? {
                Some((hdr, after_hdr)) => {
                    self.header = Some(hdr);
                    cursor = after_hdr;
                }
                None => return Ok((out, cursor)),
            }
        }

        while cursor < bytes.len() {
            let block_start = cursor;
            let mode_line = loop {
                if cursor >= bytes.len() {
                    return Ok((out, cursor));
                }
                let Some((line, next)) = next_line_at(bytes, cursor, strict_newline) else {
                    return Ok((out, block_start));
                };
                if line.trim().is_empty() {
                    cursor = next;
                    continue;
                }
                cursor = next;
                break line.trim();
            };

            let lower_mode = mode_line.to_ascii_lowercase();
            let (is_direct, step_no, is_cfg_block) = if lower_mode.contains("configuration=") {
                self.is_xdatcar = Some(true);
                let direct = !lower_mode.starts_with('c') && !lower_mode.starts_with('k');
                let st = mode_line
                    .split('=')
                    .nth(1)
                    .and_then(|s| s.trim().parse::<u64>().ok())
                    .unwrap_or(self.frame_count);
                (direct, st, true)
            } else if self.frame_count == 0 {
                let actual_mode = if lower_mode.starts_with('s') {
                    let Some((mline, next_m)) = next_line_at(bytes, cursor, strict_newline) else {
                        return Ok((out, block_start));
                    };
                    cursor = next_m;
                    mline.trim().to_ascii_lowercase()
                } else {
                    lower_mode
                };
                let direct = match actual_mode.as_bytes().first().copied() {
                    Some(b'd') => true,
                    Some(b'c' | b'k') => false,
                    _ => {
                        return Err(format!(
                            "Unrecognized VASP coordinate mode '{actual_mode}' (expected Direct or Cartesian)."
                        ));
                    }
                };
                self.is_xdatcar = Some(false);
                (direct, 0, false)
            } else if self.is_xdatcar == Some(true) {
                // Variable-cell (NpT ISIF=3) XDATCAR repeats the 7-line header before `Direct configuration=`
                let Some((new_hdr, after_new_hdr)) =
                    try_parse_vasp_poscar_header(bytes, block_start, strict_newline)?
                else {
                    return Ok((out, block_start));
                };
                let cur_n = self.header.as_ref().map_or(0, |h| h.atomic_numbers.len());
                if new_hdr.atomic_numbers.len() != cur_n {
                    self.single_poscar_finished = true;
                    return Ok((out, bytes.len()));
                }
                let Some((cfg_line, after_cfg)) =
                    next_line_at(bytes, after_new_hdr, strict_newline)
                else {
                    return Ok((out, block_start));
                };
                let cfg_trim = cfg_line.trim();
                let cfg_lower = cfg_trim.to_ascii_lowercase();
                if !cfg_lower.contains("configuration=") {
                    self.single_poscar_finished = true;
                    return Ok((out, bytes.len()));
                }
                self.header = Some(new_hdr);
                cursor = after_cfg;
                let direct = !cfg_lower.starts_with('c') && !cfg_lower.starts_with('k');
                let st = cfg_trim
                    .split('=')
                    .nth(1)
                    .and_then(|s| s.trim().parse::<u64>().ok())
                    .unwrap_or(self.frame_count);
                (direct, st, true)
            } else {
                // CONTCAR velocity / predictor-corrector trailer after single-frame POSCAR/CONTCAR
                self.single_poscar_finished = true;
                return Ok((out, bytes.len()));
            };

            let hdr = self.header.as_ref().expect("header present");
            let n_atoms = hdr.atomic_numbers.len();
            let a = [
                f64::from(hdr.cell[0]),
                f64::from(hdr.cell[1]),
                f64::from(hdr.cell[2]),
            ];
            let b = [
                f64::from(hdr.cell[3]),
                f64::from(hdr.cell[4]),
                f64::from(hdr.cell[5]),
            ];
            let c = [
                f64::from(hdr.cell[6]),
                f64::from(hdr.cell[7]),
                f64::from(hdr.cell[8]),
            ];

            let mut positions = Vec::with_capacity(n_atoms);
            for row_i in 0..n_atoms {
                let Some((aline, next_a)) = next_line_at(bytes, cursor, strict_newline) else {
                    return Ok((out, block_start));
                };
                cursor = next_a;
                let nums = split_vasp_floats(aline);
                if nums.len() < 3 {
                    return Err(format!(
                        "Malformed VASP coordinate row {} ('{}').",
                        row_i + 1,
                        aline.trim()
                    ));
                }
                let xyz = if is_direct {
                    [
                        (nums[0] * a[0] + nums[1] * b[0] + nums[2] * c[0]) as f32,
                        (nums[0] * a[1] + nums[1] * b[1] + nums[2] * c[1]) as f32,
                        (nums[0] * a[2] + nums[1] * b[2] + nums[2] * c[2]) as f32,
                    ]
                } else {
                    [
                        (nums[0] * hdr.lin_scales[0]) as f32,
                        (nums[1] * hdr.lin_scales[1]) as f32,
                        (nums[2] * hdr.lin_scales[2]) as f32,
                    ]
                };
                positions.push(xyz);
            }

            let sim_time = self.frame_count as f64;
            self.frame_count += 1;
            out.push(ParsedAtomisticFrame {
                step: step_no,
                sim_time_fs: Some(sim_time),
                pbc_mask: 0b111,
                cell: hdr.cell,
                atomic_numbers: hdr.atomic_numbers.clone(),
                positions,
                forces: None,
                energy_ev: None,
                stress_gpa_voigt6: None,
                explicit_calm_gamma: None,
                total_hamiltonian_ev: None,
                fmax_override_ev_a: None,
                measured_born_min_eigen_gpa: None,
                has_explicit_cell: true,
                comment_hint: hdr.comment.clone(),
            });

            if !is_cfg_block {
                self.single_poscar_finished = true;
                break;
            }
        }

        Ok((out, cursor))
    }
}

// ============================================================================
// Incremental Live-Tailing & In-Memory Streaming Trajectory Reader (`O(N)`/frame)
// ============================================================================

/// Strictly `O(N)`-per-frame newline-gated streaming reader for growing `.extxyz`, `.xyz`,
/// `.lammpstrj`/`.dump` (+ optional `log.lammps`), VASP `OUTCAR`, and `POSCAR`/`XDATCAR` files.
///
/// Holds back partially flushed trailing frames until newline-complete, seeks only over newly
/// appended disk bytes on each poll, and compacts internal buffers so memory remains `O(N)`.
pub struct IncrementalTrajectoryReader {
    filename_hint: String,
    path: Option<PathBuf>,
    thermo_path: Option<PathBuf>,
    file_read_offset: u64,
    format: Option<AtomisticFormat>,
    buffer: Vec<u8>,
    cursor: usize,
    emitted_frames: u64,
    expected_atom_count: Option<usize>,
    last_xyz_cell: Option<([f32; 9], u16)>,
    cached_thermo: ParsedLammpsThermoLog,
    last_thermo_len: usize,
    outcar_state: OutcarStreamState,
    poscar_state: PoscarXdatcarStreamState,
}

impl IncrementalTrajectoryReader {
    /// Create a file-backed live-tailing reader for `path` (with optional `log.lammps` `thermo_path`).
    pub fn new(path: PathBuf, thermo_path: Option<PathBuf>) -> Self {
        let hint = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("trajectory")
            .to_owned();
        Self {
            filename_hint: hint,
            path: Some(path),
            thermo_path,
            file_read_offset: 0,
            format: None,
            buffer: Vec::new(),
            cursor: 0,
            emitted_frames: 0,
            expected_atom_count: None,
            last_xyz_cell: None,
            cached_thermo: ParsedLammpsThermoLog::default(),
            last_thermo_len: 0,
            outcar_state: OutcarStreamState::default(),
            poscar_state: PoscarXdatcarStreamState::default(),
        }
    }

    /// Create an in-memory streaming reader (WASM-friendly & unit-testable without disk I/O).
    pub fn new_streaming(filename_hint: impl Into<String>) -> Self {
        Self {
            filename_hint: filename_hint.into(),
            path: None,
            thermo_path: None,
            file_read_offset: 0,
            format: None,
            buffer: Vec::new(),
            cursor: 0,
            emitted_frames: 0,
            expected_atom_count: None,
            last_xyz_cell: None,
            cached_thermo: ParsedLammpsThermoLog::default(),
            last_thermo_len: 0,
            outcar_state: OutcarStreamState::default(),
            poscar_state: PoscarXdatcarStreamState::default(),
        }
    }

    pub fn format(&self) -> Option<AtomisticFormat> {
        self.format
    }

    pub fn emitted_frame_count(&self) -> u64 {
        self.emitted_frames
    }

    /// Provide or update a LAMMPS `log.lammps` text snapshot for automatic species & thermo merging.
    pub fn update_thermo_log_text(&mut self, text: &str) {
        self.cached_thermo = parse_lammps_thermo_log(text);
    }

    /// Override LAMMPS `type -> Z` mapping explicitly.
    pub fn set_lammps_type_map(&mut self, type_to_z: BTreeMap<u32, u8>) {
        for (ty, z) in type_to_z {
            self.cached_thermo.type_to_z.insert(ty, z);
        }
    }

    fn reset_stream_state(&mut self) {
        self.file_read_offset = 0;
        self.buffer.clear();
        self.cursor = 0;
        self.emitted_frames = 0;
        self.expected_atom_count = None;
        self.last_xyz_cell = None;
        self.outcar_state = OutcarStreamState::default();
        self.poscar_state = PoscarXdatcarStreamState::default();
    }

    /// Append newly arrived raw bytes into the streaming buffer.
    pub fn push_bytes(&mut self, chunk: &[u8]) {
        if self.buffer.is_empty() && self.emitted_frames == 0 {
            self.buffer.extend_from_slice(strip_utf8_bom_bytes(chunk));
        } else {
            self.buffer.extend_from_slice(chunk);
        }
    }

    /// Parse and return all newly completed frames currently buffered (`O(N)` per new frame).
    ///
    /// When `strict_newline == true`, any trailing frame lacking its final `\n` (or `OUTCAR` step
    /// lacking `TOTEN`) is held back cleanly in the buffer until subsequent bytes arrive.
    pub fn drain_frames(
        &mut self,
        strict_newline: bool,
    ) -> Result<Vec<ParsedAtomisticFrame>, String> {
        let unread = &self.buffer[self.cursor..];
        if unread.is_empty() {
            return Ok(Vec::new());
        }

        if self.format.is_none() {
            self.format = detect_atomistic_format(&self.filename_hint, unread, strict_newline);
        }
        let Some(fmt) = self.format else {
            return Ok(Vec::new());
        };

        let mut newly_parsed = Vec::new();
        match fmt {
            AtomisticFormat::ExtendedXyz | AtomisticFormat::PlainXyz => {
                while self.cursor < self.buffer.len() {
                    match parse_one_xyz_frame(
                        &self.buffer,
                        self.cursor,
                        self.emitted_frames,
                        self.last_xyz_cell,
                        strict_newline,
                    )? {
                        ScanStatus::Frame(mut frame, next_off) => {
                            self.validate_and_track_atom_count(&frame)?;
                            if frame.has_explicit_cell {
                                self.last_xyz_cell = Some((frame.cell, frame.pbc_mask));
                                if self.format == Some(AtomisticFormat::PlainXyz) {
                                    self.format = Some(AtomisticFormat::ExtendedXyz);
                                }
                            } else if line_looks_like_extxyz_header(&frame.comment_hint) {
                                self.format = Some(AtomisticFormat::ExtendedXyz);
                            }
                            frame.comment_hint = frame.comment_hint.trim().to_owned();
                            self.emitted_frames += 1;
                            self.cursor = next_off;
                            newly_parsed.push(*frame);
                        }
                        ScanStatus::Incomplete => break,
                        ScanStatus::Eof(next_off) => {
                            self.cursor = next_off;
                            break;
                        }
                    }
                }
            }
            AtomisticFormat::LammpsDump => {
                while self.cursor < self.buffer.len() {
                    match parse_one_lammps_frame(
                        &self.buffer,
                        self.cursor,
                        self.emitted_frames,
                        &self.cached_thermo.type_to_z,
                        strict_newline,
                    )? {
                        ScanStatus::Frame(mut frame, next_off) => {
                            self.validate_and_track_atom_count(&frame)?;
                            if let Some(trow) = self.cached_thermo.by_step.get(&frame.step) {
                                apply_thermo_row_to_frame(&mut frame, trow);
                            }
                            self.emitted_frames += 1;
                            self.cursor = next_off;
                            newly_parsed.push(*frame);
                        }
                        ScanStatus::Incomplete => break,
                        ScanStatus::Eof(next_off) => {
                            self.cursor = next_off;
                            break;
                        }
                    }
                }
            }
            AtomisticFormat::VaspOutcar => {
                let (frames, next_off) = self.outcar_state.drain_from_buffer(
                    &self.buffer,
                    self.cursor,
                    strict_newline,
                )?;
                for frame in frames {
                    self.validate_and_track_atom_count(&frame)?;
                    self.emitted_frames += 1;
                    newly_parsed.push(frame);
                }
                self.cursor = next_off;
            }
            AtomisticFormat::VaspPoscarXdatcar => {
                let (frames, next_off) = self.poscar_state.drain_from_buffer(
                    &self.buffer,
                    self.cursor,
                    strict_newline,
                )?;
                for frame in frames {
                    self.validate_and_track_atom_count(&frame)?;
                    self.emitted_frames += 1;
                    newly_parsed.push(frame);
                }
                self.cursor = next_off;
            }
        }

        // Compact already-consumed prefix so buffer memory remains O(1 frame).
        if self.cursor >= 65_536 || self.cursor == self.buffer.len() {
            self.buffer.drain(..self.cursor);
            self.cursor = 0;
        }

        Ok(newly_parsed)
    }

    fn validate_and_track_atom_count(
        &mut self,
        frame: &ParsedAtomisticFrame,
    ) -> Result<(), String> {
        let n = frame.positions.len();
        if let Some(exp) = self.expected_atom_count {
            if n != exp {
                return Err(format!(
                    "Inconsistent atom count at frame {}: expected {exp}, found {n}.",
                    self.emitted_frames
                ));
            }
        } else {
            self.expected_atom_count = Some(n);
        }
        Ok(())
    }

    /// Poll the watched file on disk by seeking directly to `self.file_read_offset` (reading only
    /// newly flushed bytes!) and return `(new_bytes_arrived, newly_completed_frames)`.
    pub fn poll_file(
        &mut self,
        strict_newline: bool,
    ) -> Result<(bool, Vec<ParsedAtomisticFrame>), String> {
        if let Some(ref tpath) = self.thermo_path {
            if let Ok(meta) = std::fs::metadata(tpath) {
                let tlen = meta.len() as usize;
                if tlen != self.last_thermo_len {
                    if let Ok(t_text) = std::fs::read_to_string(tpath) {
                        self.last_thermo_len = tlen;
                        self.cached_thermo = parse_lammps_thermo_log(&t_text);
                    }
                }
            }
        }

        let Some(path) = self.path.clone() else {
            let frames = self.drain_frames(strict_newline)?;
            return Ok((!frames.is_empty(), frames));
        };

        let mut file = match File::open(&path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && strict_newline => {
                return Ok((false, Vec::new()));
            }
            Err(e) => {
                return Err(format!(
                    "Failed opening trajectory '{}': {e}",
                    path.display()
                ));
            }
        };

        let file_len = file
            .metadata()
            .map_err(|e| format!("Failed reading metadata for '{}': {e}", path.display()))?
            .len();

        if file_len < self.file_read_offset {
            self.reset_stream_state();
        }

        let new_bytes_arrived = file_len > self.file_read_offset;
        if new_bytes_arrived {
            file.seek(SeekFrom::Start(self.file_read_offset))
                .map_err(|e| format!("Failed seeking trajectory '{}': {e}", path.display()))?;
            let to_read = (file_len - self.file_read_offset) as usize;
            let mut chunk = Vec::with_capacity(to_read);
            file.take(to_read as u64)
                .read_to_end(&mut chunk)
                .map_err(|e| {
                    format!(
                        "Failed reading appended bytes from '{}': {e}",
                        path.display()
                    )
                })?;
            self.file_read_offset += chunk.len() as u64;
            self.push_bytes(&chunk);
        }

        let frames = self.drain_frames(strict_newline)?;
        Ok((new_bytes_arrived, frames))
    }
}

/// Parse an entire in-memory structure or trajectory payload in one call.
pub fn parse_atomistic_bytes(
    filename: &str,
    bytes: &[u8],
) -> Result<(AtomisticFormat, Vec<ParsedAtomisticFrame>), String> {
    let mut reader = IncrementalTrajectoryReader::new_streaming(filename);
    reader.push_bytes(bytes);
    let frames = reader.drain_frames(false)?;
    let fmt = reader
        .format()
        .ok_or_else(|| format!("Could not detect atomistic trajectory format for '{filename}'."))?;
    if frames.is_empty() {
        return Err(format!(
            "Trajectory '{filename}' ({}) contained 0 complete frames.",
            fmt.label()
        ));
    }
    Ok((fmt, frames))
}

/// Parse a complete structure or trajectory file on disk (optionally merging a LAMMPS `log.lammps` file).
pub fn parse_atomistic_file(
    path: &Path,
    thermo_path: Option<&Path>,
) -> Result<(AtomisticFormat, Vec<ParsedAtomisticFrame>), String> {
    let bytes = std::fs::read(path)
        .map_err(|e| format!("Failed reading trajectory file '{}': {e}", path.display()))?;
    let fname = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("trajectory");
    let mut reader = IncrementalTrajectoryReader::new_streaming(fname);
    let thermo_opt = if let Some(tp) = thermo_path {
        let t_text = std::fs::read_to_string(tp)
            .map_err(|e| format!("Failed reading thermo log '{}': {e}", tp.display()))?;
        let parsed = parse_lammps_thermo_log(&t_text);
        reader.set_lammps_type_map(parsed.type_to_z.clone());
        Some(parsed)
    } else {
        None
    };
    reader.push_bytes(&bytes);
    let mut frames = reader.drain_frames(false)?;
    let fmt = reader.format().ok_or_else(|| {
        format!(
            "Could not detect atomistic trajectory format for '{}'.",
            path.display()
        )
    })?;
    if frames.is_empty() {
        return Err(format!(
            "Trajectory '{}' ({}) contained 0 complete frames.",
            path.display(),
            fmt.label()
        ));
    }
    if let Some(ref thermo) = thermo_opt {
        merge_lammps_thermo_into_frames(&mut frames, thermo);
    }
    Ok((fmt, frames))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extxyz_stress_and_virial_convert_to_gpa_accurately() {
        let extxyz = "\
2
Lattice=\"10.0 0.0 0.0 0.0 10.0 0.0 0.0 0.0 10.0\" Properties=species:S:1:pos:R:3:forces:R:3 energy=-10.5 stress=\"0.1 -0.2 0.3 0.01 0.02 0.03\" pbc=\"T T T\"
Si 0.0 0.0 0.0 0.1 -0.1 0.0
C  1.89 0.0 0.0 -0.1 0.1 0.0
2
Lattice=\"10.0 0.0 0.0 0.0 10.0 0.0 0.0 0.0 10.0\" Properties=species:S:1:pos:R:3 virial=\"100.0 200.0 300.0 0.0 0.0 0.0\" pbc=\"T T T\"
Si 0.0 0.0 0.0
C  1.89 0.0 0.0
";
        let (fmt, frames) = parse_atomistic_bytes("sic.extxyz", extxyz.as_bytes()).unwrap();
        assert_eq!(fmt, AtomisticFormat::ExtendedXyz);
        assert_eq!(frames.len(), 2);

        let s0 = frames[0].stress_gpa_voigt6.unwrap();
        assert!((s0[0] - 0.1 * EV_PER_A3_TO_GPA).abs() < 1e-6);
        assert!((s0[1] - (-0.2 * EV_PER_A3_TO_GPA)).abs() < 1e-6);
        assert!((s0[5] - 0.03 * EV_PER_A3_TO_GPA).abs() < 1e-6);

        // V = 1000 A^3 -> virial 100 eV / 1000 A^3 = 0.1 eV/A^3 -> 16.021766 GPa
        let s1 = frames[1].stress_gpa_voigt6.unwrap();
        assert!((s1[0] - 0.1 * EV_PER_A3_TO_GPA).abs() < 1e-6);
        assert!((s1[2] - 0.3 * EV_PER_A3_TO_GPA).abs() < 1e-6);
    }

    #[test]
    fn incremental_reader_holds_back_partial_frames_across_chunks() {
        let full = "\
2
Lattice=\"8.0 0.0 0.0 0.0 8.0 0.0 0.0 0.0 8.0\" Properties=species:S:1:pos:R:3 energy=-5.0
H 0.0 0.0 0.0
H 0.74 0.0 0.0
2
Lattice=\"8.0 0.0 0.0 0.0 8.0 0.0 0.0 0.0 8.0\" Properties=species:S:1:pos:R:3 energy=-4.95
H 0.01 0.0 0.0
H 0.75 0.0 0.0"; // Note: last line intentionally missing trailing '\n'!

        let mut reader = IncrementalTrajectoryReader::new_streaming("live.extxyz");
        // Feed first 40 bytes (incomplete frame 0):
        reader.push_bytes(&full.as_bytes()[..40]);
        assert!(reader.drain_frames(true).unwrap().is_empty());

        // Feed rest of string (frame 0 complete, frame 1 missing final '\n'):
        reader.push_bytes(&full.as_bytes()[40..]);
        let batch1 = reader.drain_frames(true).unwrap();
        assert_eq!(batch1.len(), 1);
        assert_eq!(batch1[0].step, 0);

        // Flush final '\n':
        reader.push_bytes(b"\n");
        let batch2 = reader.drain_frames(true).unwrap();
        assert_eq!(batch2.len(), 1);
        assert_eq!(batch2[0].step, 1);
    }
}
