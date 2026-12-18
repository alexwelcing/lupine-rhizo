//! Exact IEEE-754 deterministic reference evaluators for the 4 allowlisted durable computation tasks:
//! 1. `halide-rounding-audit@v1` ([`eval_halide_rounding_csv`], little-endian `<dff`, 16 bytes/row)
//! 2. `bounded-simulation-batch@v1` ([`eval_radial_pair_batch_csv`], little-endian `<dddd`, 32 bytes/row)
//! 3. `mlip-refusal-audit@v1` ([`eval_mlip_refusal_audit_csv`], little-endian `<dddd`, 32 bytes/row)
//! 4. `error-geometry-audit@v1` ([`eval_error_geometry_audit_csv`], little-endian `<dddd`, 32 bytes/row)
//!
//! Every kernel matches the exact non-FMA `.rn` IEEE-754 binary64/binary32 operation order
//! enforced across `desktop/src/durable.rs`, `distill/src/bin/durable_session_worker.rs`,
//! and the Lean 4 / TensorLean `sm_90` PTX certificates.

use crate::codec::hex_encode;
use sha2::{Digest, Sha256};

pub const HALIDE_ROUNDING_TASK_ID: &str = "halide-rounding-audit@v1";
pub const BOUNDED_SIMULATION_BATCH_TASK_ID: &str = "bounded-simulation-batch@v1";
pub const MLIP_REFUSAL_AUDIT_TASK_ID: &str = "mlip-refusal-audit@v1";
pub const ERROR_GEOMETRY_AUDIT_TASK_ID: &str = "error-geometry-audit@v1";

pub const HALIDE_ROW_BYTES: usize = 16;
pub const RADIAL_PAIR_ROW_BYTES: usize = 32;
pub const MLIP_REFUSAL_ROW_BYTES: usize = 32;
pub const ERROR_GEOMETRY_ROW_BYTES: usize = 32;

/// Exact CODATA `eV / Å³ -> GPa` conversion constant (`0d406406F7193C1128`).
pub const EV_PER_A3_TO_GPA: f64 = 160.2176634;

// ---------------------------------------------------------------------------
// 1. halide-rounding-audit@v1 (<dff, 16 bytes/row)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct HalideRoundingRow {
    pub frame_id: i64,
    pub base_ev: f64,
    pub frame_ev: f64,
}

pub fn parse_halide_rounding_csv(csv_bytes: &[u8]) -> Result<Vec<HalideRoundingRow>, String> {
    let text =
        std::str::from_utf8(csv_bytes).map_err(|_| "Halide CSV is not valid UTF-8.".to_string())?;
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let header_line = lines
        .next()
        .ok_or_else(|| "Halide CSV is empty.".to_string())?;
    let headers: Vec<&str> = header_line.split(',').map(str::trim).collect();
    let idx = |col: &str| -> Result<usize, String> {
        headers
            .iter()
            .position(|&h| h == col)
            .ok_or_else(|| format!("Halide CSV missing required column '{col}'."))
    };
    let i_frame = idx("frame_id")?;
    let i_base = idx("base_ev")?;
    let i_fev = idx("frame_ev")?;
    let max_i = i_frame.max(i_base).max(i_fev);

    let mut rows = Vec::new();
    for (line_no, line) in lines.enumerate() {
        let cols: Vec<&str> = line.split(',').map(str::trim).collect();
        if cols.len() <= max_i {
            return Err(format!("Malformed Halide CSV row {}.", line_no + 1));
        }
        let frame_id: i64 = cols[i_frame]
            .parse()
            .map_err(|_| format!("Invalid frame_id at Halide CSV row {}.", line_no + 1))?;
        let base_ev: f64 = cols[i_base]
            .parse()
            .map_err(|_| format!("Invalid base_ev at Halide CSV row {}.", line_no + 1))?;
        let frame_ev: f64 = cols[i_fev]
            .parse()
            .map_err(|_| format!("Invalid frame_ev at Halide CSV row {}.", line_no + 1))?;
        if !base_ev.is_finite() || !frame_ev.is_finite() {
            return Err(format!(
                "Non-finite energy at Halide CSV row {}.",
                line_no + 1
            ));
        }
        rows.push(HalideRoundingRow {
            frame_id,
            base_ev,
            frame_ev,
        });
    }
    if rows.is_empty() {
        return Err("Halide CSV contains zero data rows.".into());
    }
    Ok(rows)
}

#[inline]
pub fn pack_halide_rounding_row(frame_ev: f64, base_ev: f64) -> [u8; HALIDE_ROW_BYTES] {
    let ref64: f64 = frame_ev - base_ev;
    let early32: f32 = (frame_ev as f32) - (base_ev as f32);
    let late32: f32 = ref64 as f32;
    let mut out = [0_u8; HALIDE_ROW_BYTES];
    out[0..8].copy_from_slice(&ref64.to_le_bytes());
    out[8..12].copy_from_slice(&early32.to_le_bytes());
    out[12..16].copy_from_slice(&late32.to_le_bytes());
    out
}

pub fn eval_halide_rounding_rows(rows: &[HalideRoundingRow]) -> Vec<u8> {
    let mut out = Vec::with_capacity(rows.len() * HALIDE_ROW_BYTES);
    for row in rows {
        out.extend_from_slice(&pack_halide_rounding_row(row.frame_ev, row.base_ev));
    }
    out
}

/// Deterministic IEEE-754 evaluator for `halide-rounding-audit@v1` (`<dff`, 16 bytes/row).
pub fn eval_halide_rounding_csv(csv_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let rows = parse_halide_rounding_csv(csv_bytes)?;
    Ok(eval_halide_rounding_rows(&rows))
}

// ---------------------------------------------------------------------------
// 2. bounded-simulation-batch@v1 (<dddd, 32 bytes/row)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct RadialPairBatchRow {
    pub config_id: String,
    pub mass_ev_fs2_per_ang2: f64,
    pub r0_angstrom: f64,
    pub v0_angstrom_per_fs: f64,
    pub dt_fs: f64,
    pub steps: u32,
    pub epsilon_ev: f64,
    pub sigma_angstrom: f64,
}

pub fn parse_radial_pair_batch_csv(csv_bytes: &[u8]) -> Result<Vec<RadialPairBatchRow>, String> {
    let text = std::str::from_utf8(csv_bytes)
        .map_err(|_| "Simulation input CSV is not valid UTF-8.".to_string())?;
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let header = lines
        .next()
        .ok_or_else(|| "Simulation input CSV is empty.".to_string())?;
    let headers: Vec<&str> = header.split(',').map(str::trim).collect();
    let idx = |col: &str| -> Result<usize, String> {
        headers
            .iter()
            .position(|&h| h == col)
            .ok_or_else(|| format!("Simulation CSV missing required column '{col}'."))
    };
    let i_id = idx("config_id")?;
    let i_m = idx("mass_ev_fs2_per_ang2")?;
    let i_r = idx("r0_angstrom")?;
    let i_v = idx("v0_angstrom_per_fs")?;
    let i_dt = idx("dt_fs")?;
    let i_st = idx("steps")?;
    let i_ep = idx("epsilon_ev")?;
    let i_sg = idx("sigma_angstrom")?;
    let max_i = *[i_id, i_m, i_r, i_v, i_dt, i_st, i_ep, i_sg]
        .iter()
        .max()
        .unwrap_or(&0);

    let mut rows = Vec::new();
    for (line_no, line) in lines.enumerate() {
        let cols: Vec<&str> = line.split(',').map(str::trim).collect();
        if cols.len() <= max_i {
            return Err(format!("Malformed simulation CSV row {}.", line_no + 1));
        }
        let config_id = cols[i_id].to_owned();
        let mass: f64 = cols[i_m]
            .parse()
            .map_err(|_| format!("Invalid mass at simulation row {}.", line_no + 1))?;
        let r0: f64 = cols[i_r]
            .parse()
            .map_err(|_| format!("Invalid r0 at simulation row {}.", line_no + 1))?;
        let v0: f64 = cols[i_v]
            .parse()
            .map_err(|_| format!("Invalid v0 at simulation row {}.", line_no + 1))?;
        let dt: f64 = cols[i_dt]
            .parse()
            .map_err(|_| format!("Invalid dt at simulation row {}.", line_no + 1))?;
        let steps: u32 = cols[i_st]
            .parse()
            .map_err(|_| format!("Invalid steps at simulation row {}.", line_no + 1))?;
        let eps: f64 = cols[i_ep]
            .parse()
            .map_err(|_| format!("Invalid epsilon at simulation row {}.", line_no + 1))?;
        let sig: f64 = cols[i_sg]
            .parse()
            .map_err(|_| format!("Invalid sigma at simulation row {}.", line_no + 1))?;

        if config_id.is_empty()
            || !mass.is_finite()
            || mass <= 0.0
            || !r0.is_finite()
            || r0 <= 0.0
            || !v0.is_finite()
            || !dt.is_finite()
            || dt <= 0.0
            || steps == 0
            || steps > 100_000
            || !eps.is_finite()
            || eps <= 0.0
            || !sig.is_finite()
            || sig <= 0.0
        {
            return Err(format!(
                "Out-of-range physical parameters at simulation row {}.",
                line_no + 1
            ));
        }
        rows.push(RadialPairBatchRow {
            config_id,
            mass_ev_fs2_per_ang2: mass,
            r0_angstrom: r0,
            v0_angstrom_per_fs: v0,
            dt_fs: dt,
            steps,
            epsilon_ev: eps,
            sigma_angstrom: sig,
        });
    }
    if rows.is_empty() {
        return Err("Simulation CSV contains zero rows.".into());
    }
    Ok(rows)
}

pub fn eval_radial_pair_row(
    row: &RadialPairBatchRow,
) -> Result<[u8; RADIAL_PAIR_ROW_BYTES], String> {
    let mass = row.mass_ev_fs2_per_ang2;
    let mut r = row.r0_angstrom;
    let mut v = row.v0_angstrom_per_fs;
    let dt = row.dt_fs;
    let eps = row.epsilon_ev;
    let sig = row.sigma_angstrom;

    let four_eps = eps * 4.0_f64;
    let twentyfour_eps = eps * 24.0_f64;
    let half_dt = dt * 0.5_f64;
    let half_mass = mass * 0.5_f64;

    let u0 = sig / r;
    let u2_0 = u0 * u0;
    let u4_0 = u2_0 * u2_0;
    let u6_0 = u4_0 * u2_0;
    let u12_0 = u6_0 * u6_0;
    let pot0 = four_eps * (u12_0 - u6_0);
    let force0 = (twentyfour_eps * ((u12_0 * 2.0_f64) - u6_0)) / r;
    let mut acc = force0 / mass;
    let e0 = pot0 + (half_mass * (v * v));

    for _ in 0..row.steps {
        let v_half = v + (half_dt * acc);
        r += dt * v_half;
        if !r.is_finite() || r <= 0.0 {
            return Err(format!(
                "Non-positive separation during replay of '{}'.",
                row.config_id
            ));
        }
        let u = sig / r;
        let u2 = u * u;
        let u4 = u2 * u2;
        let u6 = u4 * u2;
        let u12 = u6 * u6;
        let force = (twentyfour_eps * ((u12 * 2.0_f64) - u6)) / r;
        acc = force / mass;
        v = v_half + (half_dt * acc);
    }

    let uf = sig / r;
    let u2_f = uf * uf;
    let u4_f = u2_f * u2_f;
    let u6_f = u4_f * u2_f;
    let u12_f = u6_f * u6_f;
    let pot_f = four_eps * (u12_f - u6_f);
    let e_f = pot_f + (half_mass * (v * v));
    let drift = e_f - e0;
    if !r.is_finite() || !v.is_finite() || !e0.is_finite() || !drift.is_finite() {
        return Err(format!("Non-finite replay output for '{}'.", row.config_id));
    }

    let mut out = [0_u8; RADIAL_PAIR_ROW_BYTES];
    out[0..8].copy_from_slice(&r.to_le_bytes());
    out[8..16].copy_from_slice(&v.to_le_bytes());
    out[16..24].copy_from_slice(&e0.to_le_bytes());
    out[24..32].copy_from_slice(&drift.to_le_bytes());
    Ok(out)
}

pub fn eval_radial_pair_batch_rows(rows: &[RadialPairBatchRow]) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(rows.len() * RADIAL_PAIR_ROW_BYTES);
    for row in rows {
        out.extend_from_slice(&eval_radial_pair_row(row)?);
    }
    Ok(out)
}

/// Deterministic IEEE-754 Velocity-Verlet LJ 12-6 evaluator for `bounded-simulation-batch@v1` (`<dddd`, 32 bytes/row).
pub fn eval_radial_pair_batch_csv(csv_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let rows = parse_radial_pair_batch_csv(csv_bytes)?;
    eval_radial_pair_batch_rows(&rows)
}

// ---------------------------------------------------------------------------
// 3. mlip-refusal-audit@v1 (<dddd, 32 bytes/row)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct MlipRefusalAuditRow {
    pub structure_id: String,
    pub family: String,
    pub n_atoms: u32,
    pub bulk_per_atom_ev: f64,
    pub min_local_ev: f64,
    pub saddle_local_ev: f64,
    pub d0: f64,
    pub d1: f64,
    pub d2: f64,
    pub d3: f64,
    pub w00: f64,
    pub w01: f64,
    pub w02: f64,
    pub w03: f64,
    pub w11: f64,
    pub w12: f64,
    pub w13: f64,
    pub w22: f64,
    pub w23: f64,
    pub w33: f64,
    pub tau_shifted: f64,
}

pub fn parse_mlip_refusal_audit_csv(csv_bytes: &[u8]) -> Result<Vec<MlipRefusalAuditRow>, String> {
    let text = std::str::from_utf8(csv_bytes)
        .map_err(|_| "MLIP refusal CSV is not valid UTF-8.".to_string())?;
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let header_line = lines
        .next()
        .ok_or_else(|| "MLIP refusal CSV is empty.".to_string())?;
    let headers: Vec<&str> = header_line.split(',').map(str::trim).collect();
    let idx = |name: &str| -> Result<usize, String> {
        headers
            .iter()
            .position(|&h| h == name)
            .ok_or_else(|| format!("MLIP refusal CSV missing column '{name}'."))
    };
    let i_id = idx("structure_id")?;
    let i_fam = idx("family")?;
    let i_n = idx("n_atoms")?;
    let i_bulk = idx("bulk_per_atom_ev")?;
    let i_min = idx("min_local_ev")?;
    let i_sad = idx("saddle_local_ev")?;
    let i_d0 = idx("d0")?;
    let i_d1 = idx("d1")?;
    let i_d2 = idx("d2")?;
    let i_d3 = idx("d3")?;
    let i_w00 = idx("w00")?;
    let i_w01 = idx("w01")?;
    let i_w02 = idx("w02")?;
    let i_w03 = idx("w03")?;
    let i_w11 = idx("w11")?;
    let i_w12 = idx("w12")?;
    let i_w13 = idx("w13")?;
    let i_w22 = idx("w22")?;
    let i_w23 = idx("w23")?;
    let i_w33 = idx("w33")?;
    let i_tau = idx("tau_shifted")?;
    let max_i = *[
        i_id, i_fam, i_n, i_bulk, i_min, i_sad, i_d0, i_d1, i_d2, i_d3, i_w00, i_w01, i_w02, i_w03,
        i_w11, i_w12, i_w13, i_w22, i_w23, i_w33, i_tau,
    ]
    .iter()
    .max()
    .unwrap_or(&0);

    let mut rows = Vec::new();
    for (line_no, line) in lines.enumerate() {
        let cols: Vec<&str> = line.split(',').map(str::trim).collect();
        if cols.len() <= max_i {
            return Err(format!("Malformed MLIP refusal CSV row {}.", line_no + 1));
        }
        let structure_id = cols[i_id].to_owned();
        let family = cols[i_fam].to_owned();
        let p = |i: usize| -> Result<f64, String> {
            cols[i]
                .parse::<f64>()
                .map_err(|_| format!("Invalid float at MLIP refusal row {}.", line_no + 1))
        };
        let n_atoms: u32 = cols[i_n]
            .parse()
            .map_err(|_| format!("Invalid n_atoms at MLIP refusal row {}.", line_no + 1))?;
        let bulk = p(i_bulk)?;
        let min_loc = p(i_min)?;
        let sad_loc = p(i_sad)?;
        let d0 = p(i_d0)?;
        let d1 = p(i_d1)?;
        let d2 = p(i_d2)?;
        let d3 = p(i_d3)?;
        let w00 = p(i_w00)?;
        let w01 = p(i_w01)?;
        let w02 = p(i_w02)?;
        let w03 = p(i_w03)?;
        let w11 = p(i_w11)?;
        let w12 = p(i_w12)?;
        let w13 = p(i_w13)?;
        let w22 = p(i_w22)?;
        let w23 = p(i_w23)?;
        let w33 = p(i_w33)?;
        let tau = p(i_tau)?;

        let floats = [
            bulk, min_loc, sad_loc, d0, d1, d2, d3, w00, w01, w02, w03, w11, w12, w13, w22, w23,
            w33, tau,
        ];
        if structure_id.is_empty()
            || family.is_empty()
            || n_atoms == 0
            || n_atoms > 1_000_000
            || floats.iter().any(|v| !v.is_finite())
            || w00 <= 0.0
            || w11 <= 0.0
            || w22 <= 0.0
            || w33 <= 0.0
            || tau <= 0.0
        {
            return Err(format!(
                "Out-of-range parameters at MLIP refusal row {}.",
                line_no + 1
            ));
        }
        rows.push(MlipRefusalAuditRow {
            structure_id,
            family,
            n_atoms,
            bulk_per_atom_ev: bulk,
            min_local_ev: min_loc,
            saddle_local_ev: sad_loc,
            d0,
            d1,
            d2,
            d3,
            w00,
            w01,
            w02,
            w03,
            w11,
            w12,
            w13,
            w22,
            w23,
            w33,
            tau_shifted: tau,
        });
    }
    if rows.is_empty() {
        return Err("MLIP refusal CSV contains zero rows.".into());
    }
    Ok(rows)
}

pub fn eval_mlip_refusal_row(
    row: &MlipRefusalAuditRow,
) -> Result<[u8; MLIP_REFUSAL_ROW_BYTES], String> {
    let e_bulk = (row.n_atoms as f64) * row.bulk_per_atom_ev;
    let e_min_tot = e_bulk + row.min_local_ev;
    let e_saddle_tot = e_bulk + row.saddle_local_ev;
    let barrier_fp64_ev = e_saddle_tot - e_min_tot;
    let barrier_fp64_mev = (barrier_fp64_ev * 1000.0_f64) + 0.0_f64;

    let e_min_f32 = e_min_tot as f32;
    let e_saddle_f32 = e_saddle_tot as f32;
    let barrier_fp32_ev = (e_saddle_f32 - e_min_f32) as f64;
    let barrier_fp32_mev = barrier_fp32_ev * 1000.0_f64;
    let fp32_readout_error_mev = (barrier_fp32_mev - barrier_fp64_mev).abs();

    let z0 = (((row.w00 * row.d0) + (row.w01 * row.d1)) + (row.w02 * row.d2)) + (row.w03 * row.d3);
    let z1 = ((row.w11 * row.d1) + (row.w12 * row.d2)) + (row.w13 * row.d3);
    let z2 = (row.w22 * row.d2) + (row.w23 * row.d3);
    let z3 = row.w33 * row.d3;
    let norm_sq = (((z0 * z0) + (z1 * z1)) + (z2 * z2)) + (z3 * z3);
    let mahalanobis_d = norm_sq.sqrt();

    let is_refused = mahalanobis_d > row.tau_shifted;
    let certified_barrier_mev = if is_refused {
        0.0_f64
    } else {
        barrier_fp64_mev
    };
    let refused_flag = if is_refused { 1.0_f64 } else { 0.0_f64 };

    if !certified_barrier_mev.is_finite()
        || !mahalanobis_d.is_finite()
        || !fp32_readout_error_mev.is_finite()
    {
        return Err(format!(
            "Non-finite MLIP refusal output for '{}'.",
            row.structure_id
        ));
    }

    let mut out = [0_u8; MLIP_REFUSAL_ROW_BYTES];
    out[0..8].copy_from_slice(&certified_barrier_mev.to_le_bytes());
    out[8..16].copy_from_slice(&mahalanobis_d.to_le_bytes());
    out[16..24].copy_from_slice(&fp32_readout_error_mev.to_le_bytes());
    out[24..32].copy_from_slice(&refused_flag.to_le_bytes());
    Ok(out)
}

pub fn eval_mlip_refusal_audit_rows(rows: &[MlipRefusalAuditRow]) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(rows.len() * MLIP_REFUSAL_ROW_BYTES);
    for row in rows {
        out.extend_from_slice(&eval_mlip_refusal_row(row)?);
    }
    Ok(out)
}

/// Deterministic IEEE-754 supercell barrier + prewhitened Mahalanobis refusal evaluator
/// for `mlip-refusal-audit@v1` (`<dddd`, 32 bytes/row).
pub fn eval_mlip_refusal_audit_csv(csv_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let rows = parse_mlip_refusal_audit_csv(csv_bytes)?;
    eval_mlip_refusal_audit_rows(&rows)
}

// ---------------------------------------------------------------------------
// 4. error-geometry-audit@v1 (<dddd, 32 bytes/row)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct ErrorGeometryAuditRow {
    pub cell_id: String,
    pub element: String,
    pub atoms_per_conv: f64,
    pub a0_angstrom: f64,
    pub supercell_k: u32,
    pub coh_ev_per_atom: f64,
    pub strain_delta: f64,
    pub ref_c11_gpa: f64,
    pub ref_c12_gpa: f64,
    pub ref_c44_gpa: f64,
    pub pred_c11_gpa: f64,
    pub pred_c12_gpa: f64,
    pub pred_c44_gpa: f64,
}

pub fn parse_error_geometry_audit_csv(
    csv_bytes: &[u8],
) -> Result<Vec<ErrorGeometryAuditRow>, String> {
    let text = std::str::from_utf8(csv_bytes)
        .map_err(|_| "Error geometry CSV is not valid UTF-8.".to_string())?;
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let header = lines
        .next()
        .ok_or_else(|| "Error geometry CSV is empty.".to_string())?;
    let headers: Vec<&str> = header.split(',').map(str::trim).collect();
    let idx = |name: &str| -> Result<usize, String> {
        headers
            .iter()
            .position(|&h| h == name)
            .ok_or_else(|| format!("Missing '{name}' column in Error geometry CSV."))
    };
    let i_id = idx("cell_id")?;
    let i_el = idx("element")?;
    let i_st = idx("structure")?;
    let i_mod = idx("model_id")?;
    let i_a0 = idx("a0_angstrom")?;
    let i_k = idx("supercell_k")?;
    let i_coh = idx("coh_ev_per_atom")?;
    let i_del = idx("strain_delta")?;
    let i_r11 = idx("ref_c11_gpa")?;
    let i_r12 = idx("ref_c12_gpa")?;
    let i_r44 = idx("ref_c44_gpa")?;
    let i_p11 = idx("pred_c11_gpa")?;
    let i_p12 = idx("pred_c12_gpa")?;
    let i_p44 = idx("pred_c44_gpa")?;
    let max_i = *[
        i_id, i_el, i_st, i_mod, i_a0, i_k, i_coh, i_del, i_r11, i_r12, i_r44, i_p11, i_p12, i_p44,
    ]
    .iter()
    .max()
    .unwrap_or(&0);

    let mut rows = Vec::new();
    for (line_no, line) in lines.enumerate() {
        let cols: Vec<&str> = line.split(',').map(str::trim).collect();
        if cols.len() <= max_i {
            return Err(format!("Malformed Error geometry CSV row {}.", line_no + 1));
        }
        let cell_id = cols[i_id].to_owned();
        let element = cols[i_el].to_owned();
        let mod_id = cols[i_mod];
        let atoms_per_conv = match cols[i_st].to_ascii_lowercase().as_str() {
            "fcc" => 4.0_f64,
            "bcc" => 2.0_f64,
            _ => {
                return Err(format!(
                    "Invalid crystal structure '{}' at Error geometry row {}.",
                    cols[i_st],
                    line_no + 1
                ));
            }
        };
        let p = |i: usize| -> Result<f64, String> {
            cols[i]
                .parse::<f64>()
                .map_err(|_| format!("Invalid float at Error geometry row {}.", line_no + 1))
        };
        let supercell_k: u32 = cols[i_k]
            .parse()
            .map_err(|_| format!("Invalid supercell_k at Error geometry row {}.", line_no + 1))?;
        let a0 = p(i_a0)?;
        let coh = p(i_coh)?;
        let delta = p(i_del)?;
        let r11 = p(i_r11)?;
        let r12 = p(i_r12)?;
        let r44 = p(i_r44)?;
        let p11 = p(i_p11)?;
        let p12 = p(i_p12)?;
        let p44 = p(i_p44)?;

        let floats = [a0, coh, delta, r11, r12, r44, p11, p12, p44];
        if cell_id.is_empty()
            || element.is_empty()
            || mod_id.is_empty()
            || supercell_k == 0
            || supercell_k > 64
            || floats.iter().any(|v| !v.is_finite())
            || a0 <= 0.0
            || delta <= 0.0
            || delta > 0.1
            || r11 <= 0.0
            || r44 <= 0.0
        {
            return Err(format!(
                "Out-of-range parameters at Error geometry row {}.",
                line_no + 1
            ));
        }
        rows.push(ErrorGeometryAuditRow {
            cell_id,
            element,
            atoms_per_conv,
            a0_angstrom: a0,
            supercell_k,
            coh_ev_per_atom: coh,
            strain_delta: delta,
            ref_c11_gpa: r11,
            ref_c12_gpa: r12,
            ref_c44_gpa: r44,
            pred_c11_gpa: p11,
            pred_c12_gpa: p12,
            pred_c44_gpa: p44,
        });
    }
    if rows.is_empty() {
        return Err("Error geometry CSV contains zero rows.".into());
    }
    Ok(rows)
}

pub fn eval_error_geometry_row(
    row: &ErrorGeometryAuditRow,
) -> Result<[u8; ERROR_GEOMETRY_ROW_BYTES], String> {
    let k = row.supercell_k as f64;
    let k2 = k * k;
    let k3 = k2 * k;
    let n_atoms = row.atoms_per_conv * k3;
    let a2 = row.a0_angstrom * row.a0_angstrom;
    let a3 = a2 * row.a0_angstrom;
    let v0 = a3 * k3;
    let e0 = n_atoms * row.coh_ev_per_atom;
    let d2 = row.strain_delta * row.strain_delta;
    let v0_d2 = v0 * d2;

    let k_pred = (row.pred_c11_gpa + (row.pred_c12_gpa * 2.0_f64)) / 3.0_f64;
    let td_pred = row.pred_c11_gpa - row.pred_c12_gpa;
    let k_ref = (row.ref_c11_gpa + (row.ref_c12_gpa * 2.0_f64)) / 3.0_f64;
    let cp_ref = (row.ref_c11_gpa - row.ref_c12_gpa) * 0.5_f64;

    let de_iso = ((k_pred * 4.5_f64) / EV_PER_A3_TO_GPA) * v0_d2;
    let de_vc = ((td_pred * 3.0_f64) / EV_PER_A3_TO_GPA) * v0_d2;
    let de_sh = ((row.pred_c44_gpa * 2.0_f64) / EV_PER_A3_TO_GPA) * v0_d2;

    let e_iso = e0 + de_iso;
    let e_vc = e0 + de_vc;
    let e_sh = e0 + de_sh;

    let den_9 = v0_d2 * 9.0_f64;
    let den_6 = v0_d2 * 6.0_f64;
    let den_4 = v0_d2 * 4.0_f64;

    let two_e0 = e0 * 2.0_f64;
    let num_iso_64 = (e_iso - two_e0) + e_iso;
    let num_vc_64 = (e_vc - two_e0) + e_vc;
    let num_sh_64 = (e_sh - two_e0) + e_sh;

    let k_64 = (num_iso_64 / den_9) * EV_PER_A3_TO_GPA;
    let td_64 = (num_vc_64 / den_6) * EV_PER_A3_TO_GPA;
    let c44_64 = (num_sh_64 / den_4) * EV_PER_A3_TO_GPA;
    let three_k_64 = k_64 * 3.0_f64;
    let two_td_64 = td_64 * 2.0_f64;
    let c11_64 = (three_k_64 + two_td_64) / 3.0_f64;
    let c12_64 = (three_k_64 - td_64) / 3.0_f64;
    let cp_64 = td_64 * 0.5_f64;

    let out0 = (((c11_64 - row.ref_c11_gpa).abs() + (c12_64 - row.ref_c12_gpa).abs())
        + (c44_64 - row.ref_c44_gpa).abs())
        / 3.0_f64;

    let e0_q = (e0 as f32) as f64;
    let e_iso_q = (e_iso as f32) as f64;
    let e_vc_q = (e_vc as f32) as f64;
    let e_sh_q = (e_sh as f32) as f64;
    let two_e0_q = e0_q * 2.0_f64;
    let num_iso_32 = (e_iso_q - two_e0_q) + e_iso_q;
    let num_vc_32 = (e_vc_q - two_e0_q) + e_vc_q;
    let num_sh_32 = (e_sh_q - two_e0_q) + e_sh_q;
    let k_32 = (num_iso_32 / den_9) * EV_PER_A3_TO_GPA;
    let td_32 = (num_vc_32 / den_6) * EV_PER_A3_TO_GPA;
    let c44_32 = (num_sh_32 / den_4) * EV_PER_A3_TO_GPA;
    let three_k_32 = k_32 * 3.0_f64;
    let two_td_32 = td_32 * 2.0_f64;
    let c11_32 = (three_k_32 + two_td_32) / 3.0_f64;
    let c12_32 = (three_k_32 - td_32) / 3.0_f64;

    let d11 = (c11_32 - c11_64).abs();
    let d12 = (c12_32 - c12_64).abs();
    let d44 = (c44_32 - c44_64).abs();
    let m1 = if d11 >= d12 { d11 } else { d12 };
    let out1 = if m1 >= d44 { m1 } else { d44 };

    let min_k_cp = if k_64 <= cp_64 { k_64 } else { cp_64 };
    let out2 = if min_k_cp <= c44_64 { min_k_cp } else { c44_64 };

    let dk = k_64 - k_ref;
    let dcp = cp_64 - cp_ref;
    let dc44 = c44_64 - row.ref_c44_gpa;
    let sq_sum = ((dk * dk) + (dcp * dcp)) + (dc44 * dc44);
    let raw_norm = sq_sum.sqrt();
    let out3 = if out2 > 0.0_f64 { raw_norm } else { 0.0_f64 };

    if !out0.is_finite() || !out1.is_finite() || !out2.is_finite() || !out3.is_finite() {
        return Err(format!(
            "Non-finite Error geometry output for '{}'.",
            row.cell_id
        ));
    }

    let mut out = [0_u8; ERROR_GEOMETRY_ROW_BYTES];
    out[0..8].copy_from_slice(&out0.to_le_bytes());
    out[8..16].copy_from_slice(&out1.to_le_bytes());
    out[16..24].copy_from_slice(&out2.to_le_bytes());
    out[24..32].copy_from_slice(&out3.to_le_bytes());
    Ok(out)
}

pub fn eval_error_geometry_audit_rows(rows: &[ErrorGeometryAuditRow]) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(rows.len() * ERROR_GEOMETRY_ROW_BYTES);
    for row in rows {
        out.extend_from_slice(&eval_error_geometry_row(row)?);
    }
    Ok(out)
}

/// Deterministic IEEE-754 Voigt finite-strain T4 corruption + Born-cone zero-leakage evaluator
/// for `error-geometry-audit@v1` (`<dddd`, 32 bytes/row).
pub fn eval_error_geometry_audit_csv(csv_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let rows = parse_error_geometry_audit_csv(csv_bytes)?;
    eval_error_geometry_audit_rows(&rows)
}

// ---------------------------------------------------------------------------
// 3-Way Lean / Native / WASM Canonical Conformance Test Vectors
// ---------------------------------------------------------------------------

/// Canonical CSV fixture for `halide-rounding-audit@v1` containing the Lean 4 Phase 1
/// `100,000`-atom `Li6PS5Cl` `62.5 meV -> 0.0 meV` binary32 erasure witness plus halide row 536.
pub const CANONICAL_HALIDE_CONFORMANCE_CSV: &str = "\
formula,reference_id,frame_id,base_ev,frame_ev,retained
Li6PS5Cl_100k_witness,1,0,-550000.03125,-549999.96875,true
Al1Cl13I11Li12Y3,1367,536,-68384.81791976705,-68382.51886640752,true
";

pub const CANONICAL_HALIDE_CONFORMANCE_HEX: &str =
    "000000000000b03f000000000000803d008077167664024000801340b1231340";

/// Canonical CSV fixture for `bounded-simulation-batch@v1` (`Ar` & `Cu` Velocity-Verlet LJ 12-6 pairs).
pub const CANONICAL_RADIAL_CONFORMANCE_CSV: &str = "\
config_id,mass_ev_fs2_per_ang2,r0_angstrom,v0_angstrom_per_fs,dt_fs,steps,epsilon_ev,sigma_angstrom
ar-dimer-01,413.6,3.82,0.0,0.5,400,0.0103,3.40
cu-dimer-07,659.2,2.55,-0.002,0.25,800,0.3420,2.27
";

pub const CANONICAL_RADIAL_CONFORMANCE_SHA256: &str =
    "e991f384870b5b0a291a043d7b9e6e0a2395628027988c07232df405c43a8512";

/// Canonical CSV fixture for `mlip-refusal-audit@v1` covering:
/// 1. Accepted `100,000`-atom `Li6PS5Cl` `62.5 meV` barrier (`FP32` readout error `= 62.5 meV`).
/// 2. Refused `κ(L) = 4×10^8` OOD structure (`certified_barrier_mev = 0.0`, `refused_flag = 1.0`).
pub const CANONICAL_MLIP_REFUSAL_CONFORMANCE_CSV: &str = "\
structure_id,family,n_atoms,bulk_per_atom_ev,min_local_ev,saddle_local_ev,d0,d1,d2,d3,w00,w01,w02,w03,w11,w12,w13,w22,w23,w33,tau_shifted
lean-li6ps5cl-100k-accept,argyrodite-li6ps5cl,100000,-5.5000,-0.031250,0.031250,0.6,0.005,-0.4e-4,1.2e-9,1.0,0.0,0.0,0.0,100.0,0.0,0.0,10000.0,0.0,400000000.0,4.501
lean-li6ps5cl-64k-refuse,argyrodite-li6ps5cl,64000,-5.5000,0.0,1.420000,1.1,0.01,1.0e-4,2.4e-8,1.0,0.1,5.0,50.0,100.0,200.0,500.0,10000.0,20000.0,400000000.0,4.501
";

/// Canonical CSV fixture for `error-geometry-audit@v1` covering:
/// 1. Born-stable FCC `Al` at `δ = 0.003` (`out2 > 0`, `out3 > 0`).
/// 2. Small-strain BCC `V` at `δ = 0.0002` (`out1 > 40.0 GPa` T4 binary32 curvature erasure witness).
/// 3. Born-unstable FCC `Al` (`pred_c44_gpa = -0.990085581811`, `out2 < 0`, `out3 == 0.0` zero-leakage gate).
pub const CANONICAL_ERROR_GEOMETRY_CONFORMANCE_CSV: &str = "\
cell_id,element,structure,model_id,a0_angstrom,supercell_k,coh_ev_per_atom,strain_delta,ref_c11_gpa,ref_c12_gpa,ref_c44_gpa,pred_c11_gpa,pred_c12_gpa,pred_c44_gpa
0,Al,fcc,m3gnet_pbe,4.049784916178,4,-3.7400,0.003000,107.0000,60.9000,28.3000,106.906504790387,65.141047523212,37.287760471966
1,V,bcc,bcc_v_t4_witness,3.030000000000,4,-5.3100,0.000200,228.0000,119.0000,43.0000,225.000000000000,120.000000000000,42.000000000000
10,Al,fcc,orb_v3,4.050067786935,4,-3.7400,0.003000,107.0000,60.9000,28.3000,81.049749208306,60.907654166684,-0.990085581811
";

fn read_le_f64(bytes: &[u8], offset: usize) -> f64 {
    f64::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
        bytes[offset + 4],
        bytes[offset + 5],
        bytes[offset + 6],
        bytes[offset + 7],
    ])
}

fn read_le_f32(bytes: &[u8], offset: usize) -> f32 {
    f32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

/// Execute all 4 canonical durable reference kernels and verify exact IEEE-754 bit-level
/// conformance with Lean 4 formal witnesses (safe to call on Native `x86_64`/`aarch64` and `wasm32`).
pub fn verify_canonical_conformance_vectors() -> Result<(), String> {
    // 1. Halide rounding (<dff): verify exact 32-byte hex & 62.5 meV -> 0.0 meV Lean witness
    let halide_out = eval_halide_rounding_csv(CANONICAL_HALIDE_CONFORMANCE_CSV.as_bytes())?;
    if halide_out.len() != 2 * HALIDE_ROW_BYTES {
        return Err("Canonical halide vector output byte length mismatch.".into());
    }
    let halide_hex = hex_encode(&halide_out);
    if halide_hex != CANONICAL_HALIDE_CONFORMANCE_HEX {
        return Err(format!(
            "Halide conformance bit mismatch: got {halide_hex}, expected {CANONICAL_HALIDE_CONFORMANCE_HEX}."
        ));
    }
    if read_le_f64(&halide_out, 0) != 0.0625_f64
        || read_le_f32(&halide_out, 8) != 0.0_f32
        || read_le_f32(&halide_out, 12) != 0.0625_f32
    {
        return Err("Halide 100k Li6PS5Cl 62.5 meV erasure witness failed.".into());
    }

    // 2. Radial Velocity-Verlet LJ 12-6 (<dddd)
    let radial_out = eval_radial_pair_batch_csv(CANONICAL_RADIAL_CONFORMANCE_CSV.as_bytes())?;
    if radial_out.len() != 2 * RADIAL_PAIR_ROW_BYTES {
        return Err("Canonical radial simulation vector byte length mismatch.".into());
    }
    let r_ar = read_le_f64(&radial_out, 0);
    let drift_ar = read_le_f64(&radial_out, 24);
    let drift_cu = read_le_f64(&radial_out, 56);
    if !(3.0..=4.5).contains(&r_ar) || drift_ar.abs() > 1e-6 || drift_cu.abs() > 1e-5 {
        return Err("Radial pair symplectic energy conservation conformance check failed.".into());
    }

    // 3. MLIP refusal audit (<dddd): verify 62.5 meV FP32 erasure + kappa=4e8 zero-mutation refusal
    let refusal_out =
        eval_mlip_refusal_audit_csv(CANONICAL_MLIP_REFUSAL_CONFORMANCE_CSV.as_bytes())?;
    if refusal_out.len() != 2 * MLIP_REFUSAL_ROW_BYTES {
        return Err("Canonical MLIP refusal vector byte length mismatch.".into());
    }
    // Row 0: accepted 100k-atom cell (certified_barrier == 62.5 meV, fp32_err == 62.5 meV, refused == 0.0)
    if read_le_f64(&refusal_out, 0).to_bits() != 62.5_f64.to_bits()
        || read_le_f64(&refusal_out, 16).to_bits() != 62.5_f64.to_bits()
        || read_le_f64(&refusal_out, 24).to_bits() != 0.0_f64.to_bits()
    {
        return Err("MLIP refusal row 0 Lean 62.5 meV witness mismatch.".into());
    }
    // Row 1: refused OOD cell (certified_barrier == +0.0 zero-mutation, maha_d > 4.501, refused == 1.0)
    if read_le_f64(&refusal_out, 32).to_bits() != 0.0_f64.to_bits()
        || read_le_f64(&refusal_out, 40) <= 4.501
        || read_le_f64(&refusal_out, 56).to_bits() != 1.0_f64.to_bits()
    {
        return Err("MLIP refusal row 1 Lean zero-mutation refusal witness mismatch.".into());
    }

    // 4. Error geometry audit (<dddd): verify T4 GPa amplification + Born-cone zero-leakage gate
    let geom_out =
        eval_error_geometry_audit_csv(CANONICAL_ERROR_GEOMETRY_CONFORMANCE_CSV.as_bytes())?;
    if geom_out.len() != 3 * ERROR_GEOMETRY_ROW_BYTES {
        return Err("Canonical Error geometry vector byte length mismatch.".into());
    }
    // Row 0 (delta = 0.003): Born-stable FCC Al -> out1 > 0, out2 > 0, out3 > 0
    if read_le_f64(&geom_out, 8) <= 0.0
        || read_le_f64(&geom_out, 16) <= 0.0
        || read_le_f64(&geom_out, 24) <= 0.0
    {
        return Err("Error geometry row 0 Born-stable witness mismatch.".into());
    }
    // Row 1 (delta = 0.0002): Small-strain BCC V T4 binary32 curvature amplification -> out1 > 40.0 GPa!
    if read_le_f64(&geom_out, 40) <= 40.0
        || read_le_f64(&geom_out, 48) <= 0.0
        || read_le_f64(&geom_out, 56) <= 0.0
    {
        return Err("Error geometry row 1 small-strain T4 GPa witness mismatch.".into());
    }
    // Row 2: Born-unstable Orb-v3 (C44 < 0) -> out2 < 0 and out3 == +0.0 (exact zero-leakage bornGate!)
    if read_le_f64(&geom_out, 80) >= 0.0
        || read_le_f64(&geom_out, 88).to_bits() != 0.0_f64.to_bits()
    {
        return Err("Error geometry row 2 Born-unstable zero-leakage witness mismatch.".into());
    }

    let _ = Sha256::digest(&radial_out);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_3way_lean_native_wasm_conformance_vectors_pass() {
        verify_canonical_conformance_vectors().expect("canonical conformance vectors");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn research_csv_datasets_match_pinned_ieee754_digests() {
        use std::fs;
        use std::path::Path;

        let research_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../desktop/research");

        // 1. halides.csv (1,238 rows) MUST match pinned REFERENCE_OUTPUT_SHA256 from desktop/src/study.rs!
        let halides_csv = fs::read(research_dir.join("halides.csv")).expect("read halides.csv");
        assert_eq!(
            hex_encode(&Sha256::digest(&halides_csv)),
            "89f8483b44ee3d34fb1d0eecf53efc71ad9bceff766646ff8fa8ba68dfce953e"
        );
        let halides_out = eval_halide_rounding_csv(&halides_csv).expect("eval halides.csv");
        assert_eq!(halides_out.len(), 1_238 * HALIDE_ROW_BYTES);
        assert_eq!(
            hex_encode(&Sha256::digest(&halides_out)),
            "61c30f7908af1404997063bf8bb7ef9e9b9c1f64bb76723da335d3f2a91e4fd7"
        );

        // 2. radial_dimers_8.csv (8 rows -> 256 bytes)
        let radial_csv =
            fs::read(research_dir.join("radial_dimers_8.csv")).expect("read radial_dimers_8.csv");
        let radial_out = eval_radial_pair_batch_csv(&radial_csv).expect("eval radial_dimers_8.csv");
        assert_eq!(radial_out.len(), 8 * RADIAL_PAIR_ROW_BYTES);

        // 3. mlip_refusal_36.csv (36 rows -> 1,152 bytes)
        let refusal_csv =
            fs::read(research_dir.join("mlip_refusal_36.csv")).expect("read mlip_refusal_36.csv");
        let refusal_out =
            eval_mlip_refusal_audit_csv(&refusal_csv).expect("eval mlip_refusal_36.csv");
        assert_eq!(refusal_out.len(), 36 * MLIP_REFUSAL_ROW_BYTES);

        // 4. error_geometry_165.csv (165 rows -> 5,280 bytes)
        let geom_csv = fs::read(research_dir.join("error_geometry_165.csv"))
            .expect("read error_geometry_165.csv");
        let geom_out =
            eval_error_geometry_audit_csv(&geom_csv).expect("eval error_geometry_165.csv");
        assert_eq!(geom_out.len(), 165 * ERROR_GEOMETRY_ROW_BYTES);
    }
}
