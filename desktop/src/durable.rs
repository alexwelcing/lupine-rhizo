//! Offline verification and local replay extraction for exported durable
//! experiment runs (`dev.lupine.durable-run/v1`).
//!
//! Every verified part's packed `<dff` bytes are checked bit-for-bit against
//! the integer-significand IEEE-754 implementation in [`crate::exact`]. No
//! network request or external engine runs here. The halide arithmetic fixture
//! is strictly labeled a `pipeline_check` and stays outside the MLIP release
//! gate.

use crate::{
    exact::exact_row_packed_ev,
    record::{self, MAX_BYTES},
    study::{Analysis, DATA_SHA256, Settings},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};

pub const FORMAT: &str = "dev.lupine.durable-run/v1";
pub const PIPELINE_CATEGORY: &str = "pipeline_check";
pub const SCIENTIFIC_BATCH_CATEGORY: &str = "scientific_batch";
pub const PARTNER_SUMMARY_CATEGORY: &str = "partner_on_site_summary";

pub const ALLOWLISTED_TASK_ID: &str = "halide-rounding-audit@v1";
pub const ALLOWLISTED_ENTRYPOINT: &str = "lupine.pipeline_checks.halide_rounding_audit_v1";
pub const BYTES_PER_ROW: usize = 16;

pub const SIM_BATCH_TASK_ID: &str = "bounded-simulation-batch@v1";
pub const SIM_BATCH_ENTRYPOINT: &str = "lupine.batches.radial_pair_dynamics_v1";
pub const SIM_BATCH_BYTES_PER_ROW: usize = 32;

pub const MLIP_REFUSAL_TASK_ID: &str = "mlip-refusal-audit@v1";
pub const MLIP_REFUSAL_ENTRYPOINT: &str = "lupine.mlip.refusal_audit_v1";
pub const MLIP_REFUSAL_BYTES_PER_ROW: usize = 32;

pub const ERROR_GEOMETRY_TASK_ID: &str = "error-geometry-audit@v1";
pub const ERROR_GEOMETRY_ENTRYPOINT: &str = "lupine.mlip.error_geometry_audit_v1";
pub const ERROR_GEOMETRY_BYTES_PER_ROW: usize = 32;
pub const EV_PER_A3_TO_GPA: f64 = 160.2176634;

pub const PARTNER_SUMMARY_TASK_ID: &str = "partner-summary-evaluation@v1";
pub const PARTNER_SUMMARY_ENTRYPOINT: &str = "lupine.partner.on_site_summary_v1";
pub const PARTNER_MAX_SUMMARY_BYTES: usize = 262_144;

pub const TRAJECTORY_ARCHIVE_TASK_ID: &str = "trajectory-archive-stage@v1";
pub const TRAJECTORY_ARCHIVE_ENTRYPOINT: &str = "lupine.trajectories.content_addressed_archive_v1";
pub const TRAJECTORY_MAX_PART_BYTES: usize = 536_870_912;

pub const SIMULATOR_COMPARISON_TASK_ID: &str = "simulator-comparison-audit@v1";
pub const SIMULATOR_COMPARISON_ENTRYPOINT: &str = "lupine.simulator.side_by_side_comparison_v1";
pub const SIMULATOR_COMPARISON_MAX_PART_BYTES: usize = 1_048_576;

pub const BUNDLED_RUN_JSON: &[u8] = include_bytes!("../research/recovered-run.lupine.json");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DurableTaskKind {
    HalideRoundingAudit,
    BoundedSimulationBatch,
    MlipRefusalAudit,
    ErrorGeometryAudit,
    PartnerSummaryEvaluation,
    TrajectoryArchiveStage,
    SimulatorComparisonAudit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PartPayloadDetail {
    Halide,
    SimulationBatch {
        configs: usize,
        max_abs_drift_display: String,
    },
    MlipRefusalAudit {
        structures: usize,
        accepted: usize,
        refused_ood: usize,
        max_fp32_error_display: String,
        max_mahalanobis_display: String,
    },
    ErrorGeometryAudit {
        cells: usize,
        born_stable: usize,
        born_refused: usize,
        mean_fp64_mae_display: String,
        max_fp32_t4_display: String,
    },
    PartnerSummary {
        evaluated_records: usize,
        keep_baseline: usize,
        intervene: usize,
        abstain: usize,
        harmful_interventions: usize,
        mean_baseline_loss_display: String,
        mean_policy_loss_display: String,
    },
    TrajectoryArchive {
        artifact_id: String,
        verified_bytes: usize,
        delivery_mode: String,
    },
    SimulatorComparison {
        simulator: String,
        problem_profile: String,
        atom_count: usize,
        improvement_display: String,
        interventions_count: usize,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DurableDeviceProvenance {
    pub runtime: Option<String>,
    pub device_kind: Option<String>,
    pub cuda_used: bool,
    pub gpu_name: Option<String>,
    pub compute_capability: Option<String>,
    pub cuda_driver_version: Option<i64>,
    pub vram_mib: Option<u64>,
    pub ptx_sha256: Option<String>,
    pub kernel_elapsed_us: Option<u64>,
    pub dtype_assertions: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DurableRunHeader {
    pub run_id: String,
    pub task_id: String,
    pub entrypoint: String,
    pub fixture_id: String,
    pub source_commit: String,
    pub spec_sha256: String,
    pub input_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verified_input_base64: Option<String>,
    pub expected_runner_revision: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transformation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dependency_lock_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<i64>,
    pub precision: String,
    pub packing: String,
    pub units: String,
    pub split: String,
    pub max_concurrent_claims: usize,
    pub total_parts_count: usize,
    pub status: String,
    pub rollback_active: bool,
    pub can_claim_success: bool,
    pub is_complete_and_verified: bool,
    pub combined_sha256: Option<String>,
    pub combined_byte_length: Option<usize>,
    pub created_at: String,
    pub updated_at: String,
    pub finished_at: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DurablePartEntry {
    pub part_id: String,
    pub part_index: usize,
    pub start_row: usize,
    pub end_row: usize,
    pub expected_bytes: usize,
    pub input_sha256: String,
    pub status: String,
    pub verified: bool,
    pub attempt_count: usize,
    pub replacement_authorized_generation: usize,
    pub accepted_attempt_id: Option<String>,
    pub accepted_receipt_id: Option<String>,
    pub output_sha256: Option<String>,
    pub byte_length: Option<usize>,
    pub verified_bytes_base64: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DurableAttemptEntry {
    pub attempt_id: String,
    pub part_id: String,
    pub generation: usize,
    pub session_id: String,
    pub runner_revision: String,
    pub environment_digest: String,
    pub status: String,
    pub claimed_at: String,
    pub heartbeat_at: String,
    pub lease_expires_at: String,
    pub receipt_id: Option<String>,
    pub close_reason: Option<String>,
    pub device: DurableDeviceProvenance,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DurableDecisionEntry {
    pub seq: u64,
    pub decision_id: String,
    pub part_id: Option<String>,
    pub attempt_id: Option<String>,
    pub actor_kind: String,
    pub decision: String,
    pub reason_code: String,
    pub created_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DurableRunBundle {
    pub format: String,
    pub category: String,
    pub outside_mlip_release_gate: bool,
    pub run: DurableRunHeader,
    pub parts: Vec<DurablePartEntry>,
    pub attempts: Vec<DurableAttemptEntry>,
    pub decisions: Vec<DurableDecisionEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedPartReplay {
    pub part_id: String,
    pub part_index: usize,
    pub start_row: usize,
    pub end_row: usize,
    pub expected_bytes: usize,
    pub status: String,
    pub verified: bool,
    pub attempt_count: usize,
    pub replacement_authorized_generation: usize,
    pub accepted_attempt_id: Option<String>,
    pub accepted_receipt_id: Option<String>,
    pub output_sha256: Option<String>,
    pub early_outside_1_5_mev: usize,
    pub late_outside_1_5_mev: usize,
    pub lost_frame_ids_early: Vec<u32>,
    pub lost_frame_ids_late: Vec<u32>,
    pub payload_detail: PartPayloadDetail,
    pub accepted_device: Option<DurableDeviceProvenance>,
    pub ptx_attestation: Option<crate::simulator::RuntimePtxAttestation>,
    pub raw_bytes: Option<Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefusedSubmission {
    pub seq: u64,
    pub part_id: String,
    pub attempt_id: Option<String>,
    pub decision: String,
    pub reason_code: String,
    pub created_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedDurableRun {
    pub task_kind: DurableTaskKind,
    pub bundle: DurableRunBundle,
    pub raw_document: Vec<u8>,
    pub file_sha256: String,
    pub parts: Vec<VerifiedPartReplay>,
    pub combined_bytes: Option<Vec<u8>>,
    pub total_rows: usize,
    pub verified_parts_count: usize,
    pub interrupted_holds_count: usize,
    pub replacements_authorized_count: usize,
    pub refused_submissions: Vec<RefusedSubmission>,
    pub cuda_verified_parts_count: usize,
    pub attested_ptx_parts_count: usize,
}

fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn is_lower_hex64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Strict canonical RFC-4648 Base64 decoder (zero external crate dependency).
pub fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    let bytes = input.as_bytes();
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    if !bytes.len().is_multiple_of(4) {
        return Err("Invalid base64 byte payload length.".into());
    }
    let val = |b: u8| -> Result<u8, String> {
        match b {
            b'A'..=b'Z' => Ok(b - b'A'),
            b'a'..=b'z' => Ok(b - b'a' + 26),
            b'0'..=b'9' => Ok(b - b'0' + 52),
            b'+' => Ok(62),
            b'/' => Ok(63),
            _ => Err("Invalid base64 character in verified part bytes.".into()),
        }
    };

    let mut out = Vec::with_capacity((bytes.len() / 4) * 3);
    let (chunks_slice, _) = bytes.as_chunks::<4>();
    let chunks = chunks_slice.len();
    for (idx, chunk) in chunks_slice.iter().enumerate() {
        let last = idx + 1 == chunks;
        let pad = if chunk[3] == b'=' {
            if !last {
                return Err("Unexpected base64 padding before final block.".into());
            }
            if chunk[2] == b'=' { 2 } else { 1 }
        } else {
            if chunk[2] == b'=' {
                return Err("Malformed base64 padding.".into());
            }
            0
        };
        if chunk[0] == b'=' || chunk[1] == b'=' {
            return Err("Malformed base64 leading padding.".into());
        }
        let a = val(chunk[0])?;
        let b = val(chunk[1])?;
        out.push((a << 2) | (b >> 4));
        if pad == 2 {
            if (b & 0x0f) != 0 {
                return Err("Non-canonical base64 trailing bits.".into());
            }
            break;
        }
        let c = val(chunk[2])?;
        out.push((b << 4) | (c >> 2));
        if pad == 1 {
            if (c & 0x03) != 0 {
                return Err("Non-canonical base64 trailing bits.".into());
            }
            break;
        }
        let d = val(chunk[3])?;
        out.push((c << 6) | d);
    }
    Ok(out)
}

#[cfg(test)]
fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0];
        let b1 = if chunk.len() > 1 { chunk[1] } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] } else { 0 };
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(b2 & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Detect whether a JSON buffer declares the `dev.lupine.durable-run/v1` format
/// so `Open` routes durable run exports separately from precision studies.
pub fn is_durable_run_json(bytes: &[u8]) -> bool {
    #[derive(Deserialize)]
    struct Probe {
        format: Option<String>,
    }
    serde_json::from_slice::<Probe>(bytes)
        .ok()
        .and_then(|p| p.format)
        .is_some_and(|fmt| fmt == FORMAT)
}

/// Detect whether a JSON buffer declares a `lupine-lab` experiment receipt schema.
pub fn is_experiment_receipt_json(bytes: &[u8]) -> bool {
    #[derive(Deserialize)]
    struct Probe {
        schema: Option<String>,
    }
    serde_json::from_slice::<Probe>(bytes)
        .ok()
        .and_then(|p| p.schema)
        .is_some_and(|s| {
            lupine_lab::receipt::SUPPORTED_MASTER_RECEIPT_SCHEMAS.contains(&s.as_str())
        })
}

/// Independently verify a standalone `lupine-lab` master experiment receipt offline.
pub fn verify_experiment_receipt_offline(bytes: &[u8], check_lean: bool) -> Result<String, String> {
    if bytes.len() as u64 > MAX_BYTES {
        return Err("This experiment receipt exceeds the 2 MiB document limit.".into());
    }
    let raw_val: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|e| format!("malformed receipt JSON: {e}"))?;
    lupine_protocol::assert_no_raw_coordinates(&raw_val, "$")?;
    let receipt = lupine_lab::receipt::verify_master_receipt_json(bytes, check_lean, None)
        .map_err(|e| e.to_string())?;
    let promoted_count = receipt.ledgers.iter().filter(|l| l.promoted).count();
    let total_cases: usize = receipt.ledgers.iter().map(|l| l.total_cases).sum();
    let lean_status = match &receipt.lean_certificate {
        Some(cert) => format!(
            "true ({} negative controls rejected)",
            cert.negative_controls_rejected
        ),
        None => "skipped".to_owned(),
    };
    let digest = record::digest(bytes);
    Ok(format!(
        "PASS  Experiment receipt ({}, {} domains, {}/{} promoted, {} held-out cases, Lean={lean_status}). SHA-256 {}",
        receipt.schema,
        receipt.ledgers.len(),
        promoted_count,
        receipt.ledgers.len(),
        total_cases,
        digest
    ))
}

#[derive(Debug, Clone)]
struct RadialSimRow {
    config_id: String,
    mass: f64,
    r0: f64,
    v0: f64,
    dt: f64,
    steps: u32,
    eps: f64,
    sig: f64,
}

fn parse_radial_sim_csv(bytes: &[u8]) -> Result<Vec<RadialSimRow>, String> {
    let text = std::str::from_utf8(bytes)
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
        .unwrap();

    let mut rows = Vec::new();
    for (line_no, line) in lines.enumerate() {
        let cols: Vec<&str> = line.split(',').map(str::trim).collect();
        if cols.len() <= max_i {
            return Err(format!("Malformed simulation CSV row {}.", line_no + 1));
        }
        let config_id = cols[i_id].to_owned();
        let mass: f64 = cols[i_m]
            .parse()
            .map_err(|_| format!("Invalid mass at row {}.", line_no + 1))?;
        let r0: f64 = cols[i_r]
            .parse()
            .map_err(|_| format!("Invalid r0 at row {}.", line_no + 1))?;
        let v0: f64 = cols[i_v]
            .parse()
            .map_err(|_| format!("Invalid v0 at row {}.", line_no + 1))?;
        let dt: f64 = cols[i_dt]
            .parse()
            .map_err(|_| format!("Invalid dt at row {}.", line_no + 1))?;
        let steps: u32 = cols[i_st]
            .parse()
            .map_err(|_| format!("Invalid steps at row {}.", line_no + 1))?;
        let eps: f64 = cols[i_ep]
            .parse()
            .map_err(|_| format!("Invalid epsilon at row {}.", line_no + 1))?;
        let sig: f64 = cols[i_sg]
            .parse()
            .map_err(|_| format!("Invalid sigma at row {}.", line_no + 1))?;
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
        rows.push(RadialSimRow {
            config_id,
            mass,
            r0,
            v0,
            dt,
            steps,
            eps,
            sig,
        });
    }
    if rows.is_empty() {
        return Err("Simulation CSV contains zero rows.".into());
    }
    Ok(rows)
}

fn exact_radial_sim_row_packed(row: &RadialSimRow) -> Result<([u8; 32], f64), String> {
    let mass = row.mass;
    let mut r = row.r0;
    let mut v = row.v0;
    let dt = row.dt;
    let eps = row.eps;
    let sig = row.sig;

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

    let mut out = [0_u8; 32];
    out[0..8].copy_from_slice(&r.to_le_bytes());
    out[8..16].copy_from_slice(&v.to_le_bytes());
    out[16..24].copy_from_slice(&e0.to_le_bytes());
    out[24..32].copy_from_slice(&drift.to_le_bytes());
    Ok((out, drift.abs()))
}

struct MlipRefusalRow {
    structure_id: String,
    n_atoms: u32,
    bulk_per_atom_ev: f64,
    min_local_ev: f64,
    saddle_local_ev: f64,
    d0: f64,
    d1: f64,
    d2: f64,
    d3: f64,
    w00: f64,
    w01: f64,
    w02: f64,
    w03: f64,
    w11: f64,
    w12: f64,
    w13: f64,
    w22: f64,
    w23: f64,
    w33: f64,
    tau_shifted: f64,
}

fn parse_mlip_refusal_csv(bytes: &[u8]) -> Result<Vec<MlipRefusalRow>, String> {
    let text = std::str::from_utf8(bytes)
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
    .unwrap();

    let mut rows = Vec::new();
    for (line_no, line) in lines.enumerate() {
        let cols: Vec<&str> = line.split(',').map(str::trim).collect();
        if cols.len() <= max_i {
            return Err(format!("Malformed MLIP refusal CSV row {}.", line_no + 1));
        }
        let structure_id = cols[i_id].to_owned();
        let family = cols[i_fam];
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
        rows.push(MlipRefusalRow {
            structure_id,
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

fn exact_mlip_refusal_row_packed(
    row: &MlipRefusalRow,
) -> Result<([u8; 32], f64, f64, bool), String> {
    let e_bulk = (row.n_atoms as f64) * row.bulk_per_atom_ev;
    let e_min_tot = e_bulk + row.min_local_ev;
    let e_saddle_tot = e_bulk + row.saddle_local_ev;
    let barrier_fp64_ev = e_saddle_tot - e_min_tot;
    let barrier_fp64_mev = (barrier_fp64_ev * 1000.0_f64) + 0.0_f64;

    let e_min_f32 = e_min_tot as f32;
    let e_saddle_f32 = e_saddle_tot as f32;
    let barrier_fp32_ev = (e_saddle_f32 - e_min_f32) as f64;
    let barrier_fp32_mev = barrier_fp32_ev * 1000.0_f64;
    let fp32_err_mev = (barrier_fp32_mev - barrier_fp64_mev).abs();

    let z0 = (((row.w00 * row.d0) + (row.w01 * row.d1)) + (row.w02 * row.d2)) + (row.w03 * row.d3);
    let z1 = ((row.w11 * row.d1) + (row.w12 * row.d2)) + (row.w13 * row.d3);
    let z2 = (row.w22 * row.d2) + (row.w23 * row.d3);
    let z3 = row.w33 * row.d3;
    let norm_sq = (((z0 * z0) + (z1 * z1)) + (z2 * z2)) + (z3 * z3);
    let maha_d = norm_sq.sqrt();

    let is_refused = maha_d > row.tau_shifted;
    let cert_bar = if is_refused {
        0.0_f64
    } else {
        barrier_fp64_mev
    };
    let ref_flag = if is_refused { 1.0_f64 } else { 0.0_f64 };
    if !cert_bar.is_finite() || !maha_d.is_finite() || !fp32_err_mev.is_finite() {
        return Err(format!(
            "Non-finite replay output for '{}'.",
            row.structure_id
        ));
    }

    let mut out = [0_u8; 32];
    out[0..8].copy_from_slice(&cert_bar.to_le_bytes());
    out[8..16].copy_from_slice(&maha_d.to_le_bytes());
    out[16..24].copy_from_slice(&fp32_err_mev.to_le_bytes());
    out[24..32].copy_from_slice(&ref_flag.to_le_bytes());
    Ok((out, fp32_err_mev, maha_d, is_refused))
}

#[derive(Clone, Debug)]
struct ErrorGeometryRow {
    cell_id: String,
    atoms_per_conv: f64,
    a0_angstrom: f64,
    supercell_k: u32,
    coh_ev_per_atom: f64,
    strain_delta: f64,
    ref_c11_gpa: f64,
    ref_c12_gpa: f64,
    ref_c44_gpa: f64,
    pred_c11_gpa: f64,
    pred_c12_gpa: f64,
    pred_c44_gpa: f64,
}

fn parse_error_geometry_csv(bytes: &[u8]) -> Result<Vec<ErrorGeometryRow>, String> {
    let text = std::str::from_utf8(bytes)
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
    .unwrap();

    let mut rows = Vec::new();
    for (line_no, line) in lines.enumerate() {
        let cols: Vec<&str> = line.split(',').map(str::trim).collect();
        if cols.len() <= max_i {
            return Err(format!("Malformed Error geometry CSV row {}.", line_no + 1));
        }
        let cell_id = cols[i_id].to_owned();
        let el = cols[i_el];
        let mod_id = cols[i_mod];
        let atoms_per_conv = match cols[i_st].to_ascii_lowercase().as_str() {
            "fcc" => 4.0_f64,
            "bcc" => 2.0_f64,
            _ => {
                return Err(format!(
                    "Invalid crystal structure at Error geometry row {}.",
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
            || el.is_empty()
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
        rows.push(ErrorGeometryRow {
            cell_id,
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

fn exact_error_geometry_row_packed(
    row: &ErrorGeometryRow,
) -> Result<([u8; 32], f64, f64, bool), String> {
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
    let is_born_stable = out2 > 0.0_f64;
    let out3 = if is_born_stable { raw_norm } else { 0.0_f64 };

    if !out0.is_finite() || !out1.is_finite() || !out2.is_finite() || !out3.is_finite() {
        return Err(format!("Non-finite replay output for '{}'.", row.cell_id));
    }

    let mut out = [0_u8; 32];
    out[0..8].copy_from_slice(&out0.to_le_bytes());
    out[8..16].copy_from_slice(&out1.to_le_bytes());
    out[16..24].copy_from_slice(&out2.to_le_bytes());
    out[24..32].copy_from_slice(&out3.to_le_bytes());
    Ok((out, out0, out1, is_born_stable))
}

fn assert_no_raw_coordinates(val: &serde_json::Value, path: &str) -> Result<(), String> {
    const FORBIDDEN: &[&str] = &[
        "positions",
        "coords",
        "coordinates",
        "coordinates_xyz",
        "xyz",
        "atomic_positions",
        "cartesian",
        "frac_coords",
        "fractional_coordinates",
        "lattice",
        "cell",
        "cell_vectors",
        "species",
        "atomic_numbers",
        "trajectory",
        "poscar",
        "cif",
    ];
    match val {
        serde_json::Value::Null | serde_json::Value::Bool(_) | serde_json::Value::Number(_) => {
            Ok(())
        }
        serde_json::Value::String(s) => {
            for line in s.lines() {
                let toks: Vec<&str> = line.split_whitespace().collect();
                if toks.len() == 4 {
                    let el = toks[0];
                    let ok_el = !el.is_empty()
                        && el.len() <= 2
                        && el.as_bytes()[0].is_ascii_uppercase()
                        && el.bytes().skip(1).all(|b| b.is_ascii_lowercase());
                    if ok_el
                        && toks[1].parse::<f64>().is_ok()
                        && toks[2].parse::<f64>().is_ok()
                        && toks[3].parse::<f64>().is_ok()
                    {
                        return Err(format!(
                            "Prohibited raw XYZ coordinates detected at '{path}'."
                        ));
                    }
                }
            }
            Ok(())
        }
        serde_json::Value::Array(items) => {
            if !items.is_empty()
                && items.iter().all(|it| {
                    it.as_array().is_some_and(|arr| {
                        arr.len() == 3 && arr.iter().all(|c| c.as_f64().is_some())
                    })
                })
            {
                return Err(format!(
                    "Prohibited 3D coordinate array detected at '{path}'."
                ));
            }
            for (idx, it) in items.iter().enumerate() {
                assert_no_raw_coordinates(it, &format!("{path}[{idx}]"))?;
            }
            Ok(())
        }
        serde_json::Value::Object(map) => {
            for (k, v) in map {
                let norm = k.trim().to_ascii_lowercase().replace('-', "_");
                if FORBIDDEN.contains(&norm.as_str()) {
                    return Err(format!(
                        "Prohibited raw coordinate key '{k}' detected at '{path}'."
                    ));
                }
                assert_no_raw_coordinates(v, &format!("{path}.{k}"))?;
            }
            Ok(())
        }
    }
}

#[derive(Deserialize)]
struct PartnerManifestRecord {
    record_id: String,
    raw_coordinates_sha256: String,
}

#[derive(Deserialize)]
struct PartnerManifest {
    schema: String,
    records: Vec<PartnerManifestRecord>,
}

#[derive(Deserialize)]
struct PartnerPartCounts {
    keep_baseline: usize,
    intervene: usize,
    abstain: usize,
    harmful_interventions: usize,
    ambiguous_resolved_or_abstained: usize,
}

#[derive(Deserialize)]
struct PartnerPartMetrics {
    baseline_total_loss: f64,
    policy_total_loss: f64,
    mean_baseline_loss: f64,
    mean_policy_loss: f64,
}

#[derive(Deserialize)]
struct PartnerPartSummaryDoc {
    schema: String,
    part_id: String,
    start_row: usize,
    end_row: usize,
    evaluated_records: usize,
    raw_coordinates_retained_on_site: bool,
    verified_coordinates_commitment_sha256: String,
    counts: PartnerPartCounts,
    metrics: PartnerPartMetrics,
}

#[derive(Deserialize)]
struct TrajectoryArtifactSpec {
    artifact_id: String,
    expected_bytes: usize,
    expected_sha256: String,
}

#[derive(Deserialize)]
struct TrajectoryArchiveManifest {
    schema: String,
    study_id: String,
    artifacts: Vec<TrajectoryArtifactSpec>,
}

#[derive(Deserialize)]
struct SimulatorComparisonManifestRecord {
    comparison_id: String,
    simulator: String,
    problem_profile: String,
    atom_count: usize,
    initial_structure_commitment_sha256: String,
}

#[derive(Deserialize)]
struct SimulatorComparisonManifest {
    schema: String,
    records: Vec<SimulatorComparisonManifestRecord>,
}

pub fn bundled() -> Result<VerifiedDurableRun, String> {
    replay(BUNDLED_RUN_JSON)
}

/// Independently verify an exported durable run bundle offline against the
/// pinned halide study, integer-significand IEEE-754 arithmetic, and durable
/// lifecycle invariants.
pub fn replay(bytes: &[u8]) -> Result<VerifiedDurableRun, String> {
    if bytes.len() as u64 > MAX_BYTES {
        return Err("This durable run exceeds the 2 MiB document limit.".into());
    }
    let bundle: DurableRunBundle = serde_json::from_slice(bytes)
        .map_err(|err| format!("Invalid durable run JSON document: {err}"))?;

    if bundle.format != FORMAT {
        return Err(format!(
            "Unsupported durable run format '{}'; expected '{FORMAT}'.",
            bundle.format
        ));
    }
    let task_kind = match (bundle.run.task_id.as_str(), bundle.run.entrypoint.as_str()) {
        (ALLOWLISTED_TASK_ID, ALLOWLISTED_ENTRYPOINT) => {
            if bundle.category != PIPELINE_CATEGORY || !bundle.outside_mlip_release_gate {
                return Err(
                    "Durable halide arithmetic runs must be labeled category='pipeline_check' with outside_mlip_release_gate=true."
                        .into(),
                );
            }
            DurableTaskKind::HalideRoundingAudit
        }
        (SIM_BATCH_TASK_ID, SIM_BATCH_ENTRYPOINT) => {
            if bundle.category != SCIENTIFIC_BATCH_CATEGORY || bundle.outside_mlip_release_gate {
                return Err(
                    "Durable simulation batch runs must be labeled category='scientific_batch' with outside_mlip_release_gate=false."
                        .into(),
                );
            }
            DurableTaskKind::BoundedSimulationBatch
        }
        (MLIP_REFUSAL_TASK_ID, MLIP_REFUSAL_ENTRYPOINT) => {
            if bundle.category != SCIENTIFIC_BATCH_CATEGORY || bundle.outside_mlip_release_gate {
                return Err(
                    "Durable MLIP refusal audit runs must be labeled category='scientific_batch' with outside_mlip_release_gate=false."
                        .into(),
                );
            }
            DurableTaskKind::MlipRefusalAudit
        }
        (PARTNER_SUMMARY_TASK_ID, PARTNER_SUMMARY_ENTRYPOINT) => {
            if bundle.category != PARTNER_SUMMARY_CATEGORY || bundle.outside_mlip_release_gate {
                return Err(
                    "Partner summary runs must be labeled category='partner_on_site_summary' with outside_mlip_release_gate=false."
                        .into(),
                );
            }
            DurableTaskKind::PartnerSummaryEvaluation
        }
        (TRAJECTORY_ARCHIVE_TASK_ID, TRAJECTORY_ARCHIVE_ENTRYPOINT) => {
            if bundle.category != SCIENTIFIC_BATCH_CATEGORY || bundle.outside_mlip_release_gate {
                return Err(
                    "Trajectory archive runs must be labeled category='scientific_batch' with outside_mlip_release_gate=false."
                        .into(),
                );
            }
            DurableTaskKind::TrajectoryArchiveStage
        }
        (ERROR_GEOMETRY_TASK_ID, ERROR_GEOMETRY_ENTRYPOINT) => {
            if bundle.category != SCIENTIFIC_BATCH_CATEGORY || bundle.outside_mlip_release_gate {
                return Err(
                    "Error geometry audit runs must be labeled category='scientific_batch' with outside_mlip_release_gate=false."
                        .into(),
                );
            }
            DurableTaskKind::ErrorGeometryAudit
        }
        (SIMULATOR_COMPARISON_TASK_ID, SIMULATOR_COMPARISON_ENTRYPOINT) => {
            if bundle.category != SCIENTIFIC_BATCH_CATEGORY || bundle.outside_mlip_release_gate {
                return Err(
                    "Simulator comparison runs must be labeled category='scientific_batch' with outside_mlip_release_gate=false."
                        .into(),
                );
            }
            DurableTaskKind::SimulatorComparisonAudit
        }
        _ => {
            return Err(format!(
                "Unallowlisted durable task '{}' / '{}'.",
                bundle.run.task_id, bundle.run.entrypoint
            ));
        }
    };
    if !is_lower_hex64(&bundle.run.spec_sha256) || !is_lower_hex64(&bundle.run.input_sha256) {
        return Err("Run specification or input SHA-256 is malformed.".into());
    }

    let decoded_input_opt = match &bundle.run.verified_input_base64 {
        Some(b64) => {
            let raw = decode_base64(b64)?;
            let actual_in_sha = sha256_hex(&raw);
            if actual_in_sha != bundle.run.input_sha256 {
                return Err(format!(
                    "verified_input_base64 SHA-256 mismatch: expected {}, got {actual_in_sha}.",
                    bundle.run.input_sha256
                ));
            }
            Some(raw)
        }
        None => None,
    };

    if bundle.run.total_parts_count == 0 || bundle.parts.len() != bundle.run.total_parts_count {
        return Err("Part count disagrees with run.total_parts_count.".into());
    }

    // Verify strictly increasing append-only decision sequence numbers.
    let mut prev_seq = 0_u64;
    let mut finish_decisions = 0_usize;
    let mut replacements_authorized = 0_usize;
    let mut refused_submissions = Vec::new();
    for dec in &bundle.decisions {
        if dec.seq <= prev_seq {
            return Err("Decision log sequence numbers must be strictly increasing.".into());
        }
        prev_seq = dec.seq;
        if dec.decision == "run_completed" {
            finish_decisions += 1;
        }
        if dec.decision == "replacement_authorized" {
            replacements_authorized += 1;
        }
        if dec.decision.ends_with("_rejected") {
            refused_submissions.push(RefusedSubmission {
                seq: dec.seq,
                part_id: dec.part_id.clone().unwrap_or_else(|| "—".into()),
                attempt_id: dec.attempt_id.clone(),
                decision: dec.decision.clone(),
                reason_code: dec.reason_code.clone(),
                created_at: dec.created_at.clone(),
            });
        }
    }

    // Index attempts and enforce at most one completed attempt per part.
    let mut attempt_by_id: HashMap<&str, &DurableAttemptEntry> = HashMap::new();
    let mut completed_attempts_per_part: HashMap<&str, usize> = HashMap::new();
    let mut interrupted_holds_count = 0_usize;
    for att in &bundle.attempts {
        if attempt_by_id.insert(att.attempt_id.as_str(), att).is_some() {
            return Err(format!("Duplicate attempt_id '{}'.", att.attempt_id));
        }
        if att.status == "completed" {
            let count = completed_attempts_per_part
                .entry(att.part_id.as_str())
                .or_insert(0);
            *count += 1;
            if *count > 1 {
                return Err(format!(
                    "Part '{}' has multiple completed attempts in the ledger.",
                    att.part_id
                ));
            }
        }
        if att.status == "expired_hold" || att.status == "closed_rollback" {
            interrupted_holds_count += 1;
        }
    }

    let mut halide_study: Option<Analysis> = None;
    let mut radial_rows: Option<Vec<RadialSimRow>> = None;
    let mut mlip_refusal_rows: Option<Vec<MlipRefusalRow>> = None;
    let mut error_geometry_rows: Option<Vec<ErrorGeometryRow>> = None;
    let mut partner_manifest: Option<PartnerManifest> = None;
    let mut trajectory_manifest: Option<TrajectoryArchiveManifest> = None;
    let mut simulator_manifest: Option<SimulatorComparisonManifest> = None;

    let total_rows = match task_kind {
        DurableTaskKind::HalideRoundingAudit => {
            let s = if bundle.run.input_sha256 == DATA_SHA256 {
                let s = Analysis::evaluate(Settings::default())?;
                s.reference_check()?;
                s
            } else if let Some(ref csv_bytes) = decoded_input_opt {
                Analysis::from_csv(csv_bytes, Settings::default())?
            } else {
                return Err(format!(
                    "Input SHA-256 {} differs from bundled halides.csv and no verified_input_base64 was provided.",
                    bundle.run.input_sha256
                ));
            };
            let n = s.rows.len();
            halide_study = Some(s);
            n
        }
        DurableTaskKind::BoundedSimulationBatch => {
            let csv_bytes = decoded_input_opt.as_ref().ok_or_else(|| {
                "Simulation batch bundle requires verified_input_base64 for offline trajectory replay.".to_string()
            })?;
            let rows = parse_radial_sim_csv(csv_bytes)?;
            let n = rows.len();
            radial_rows = Some(rows);
            n
        }
        DurableTaskKind::MlipRefusalAudit => {
            let csv_bytes = decoded_input_opt.as_ref().ok_or_else(|| {
                "MLIP refusal audit bundle requires verified_input_base64 for offline supercell & Mahalanobis replay.".to_string()
            })?;
            let rows = parse_mlip_refusal_csv(csv_bytes)?;
            let n = rows.len();
            mlip_refusal_rows = Some(rows);
            n
        }
        DurableTaskKind::ErrorGeometryAudit => {
            let csv_bytes = decoded_input_opt.as_ref().ok_or_else(|| {
                "Error geometry audit bundle requires verified_input_base64 for offline Voigt finite-strain & Born-cone replay.".to_string()
            })?;
            let rows = parse_error_geometry_csv(csv_bytes)?;
            let n = rows.len();
            error_geometry_rows = Some(rows);
            n
        }
        DurableTaskKind::PartnerSummaryEvaluation => {
            let manifest_bytes = decoded_input_opt.as_ref().ok_or_else(|| {
                "Partner summary bundle requires verified_input_base64 manifest for commitment verification.".to_string()
            })?;
            let val: serde_json::Value = serde_json::from_slice(manifest_bytes)
                .map_err(|e| format!("Invalid partner manifest JSON: {e}"))?;
            assert_no_raw_coordinates(&val, "$")?;
            let pm: PartnerManifest = serde_json::from_value(val)
                .map_err(|e| format!("Malformed partner manifest schema: {e}"))?;
            if pm.schema != "dev.lupine.partner-eval-manifest/v1" || pm.records.is_empty() {
                return Err("Invalid partner manifest schema or empty record list.".into());
            }
            for rec in &pm.records {
                if rec.record_id.trim().is_empty() || !is_lower_hex64(&rec.raw_coordinates_sha256) {
                    return Err("Malformed record commitment in partner manifest.".into());
                }
            }
            let n = pm.records.len();
            partner_manifest = Some(pm);
            n
        }
        DurableTaskKind::TrajectoryArchiveStage => {
            let manifest_bytes = decoded_input_opt.as_ref().ok_or_else(|| {
                "Trajectory archive bundle requires verified_input_base64 manifest for content-addressed SHA-256 verification.".to_string()
            })?;
            let tm: TrajectoryArchiveManifest = serde_json::from_slice(manifest_bytes)
                .map_err(|e| format!("Malformed trajectory archive manifest JSON: {e}"))?;
            if tm.schema != "dev.lupine.trajectory-stage-manifest/v1"
                || tm.study_id.trim().is_empty()
                || tm.artifacts.is_empty()
            {
                return Err(
                    "Invalid trajectory archive manifest schema or empty artifact list.".into(),
                );
            }
            let mut seen_artifacts = HashSet::new();
            for art in &tm.artifacts {
                if art.artifact_id.trim().is_empty()
                    || !seen_artifacts.insert(art.artifact_id.as_str())
                    || art.expected_bytes == 0
                    || art.expected_bytes > TRAJECTORY_MAX_PART_BYTES
                    || !is_lower_hex64(&art.expected_sha256)
                {
                    return Err(
                        "Malformed artifact specification in trajectory archive manifest.".into(),
                    );
                }
            }
            let n = tm.artifacts.len();
            trajectory_manifest = Some(tm);
            n
        }
        DurableTaskKind::SimulatorComparisonAudit => {
            let manifest_bytes = decoded_input_opt.as_ref().ok_or_else(|| {
                "Simulator comparison bundle requires verified_input_base64 manifest.".to_string()
            })?;
            let val: serde_json::Value = serde_json::from_slice(manifest_bytes)
                .map_err(|e| format!("Invalid simulator manifest JSON: {e}"))?;
            assert_no_raw_coordinates(&val, "$")?;
            let sm: SimulatorComparisonManifest = serde_json::from_value(val)
                .map_err(|e| format!("Malformed simulator manifest schema: {e}"))?;
            if sm.schema != "dev.lupine.simulator-comparison-manifest/v1" || sm.records.is_empty() {
                return Err("Invalid simulator manifest schema or empty records.".into());
            }
            for rec in &sm.records {
                if rec.comparison_id.trim().is_empty()
                    || rec.simulator.trim().is_empty()
                    || rec.problem_profile.trim().is_empty()
                    || rec.atom_count == 0
                    || !is_lower_hex64(&rec.initial_structure_commitment_sha256)
                {
                    return Err("Malformed simulator comparison manifest record.".into());
                }
            }
            let n = sm.records.len();
            simulator_manifest = Some(sm);
            n
        }
    };

    let mut seen_part_ids = HashSet::new();
    let mut cursor_row = 0_usize;
    let mut verified_parts = Vec::with_capacity(bundle.parts.len());
    let mut all_verified = true;
    let mut all_inline_bytes_present = true;
    let mut verified_total_byte_length = 0_usize;
    let mut combined = Vec::new();
    let mut verified_parts_count = 0_usize;
    let mut cuda_verified_parts_count = 0_usize;
    let mut attested_ptx_parts_count = 0_usize;

    for (expected_idx, part) in bundle.parts.iter().enumerate() {
        if part.part_index != expected_idx {
            return Err(format!(
                "Part '{}' out of part_index order (expected {expected_idx}, got {}).",
                part.part_id, part.part_index
            ));
        }
        if !seen_part_ids.insert(part.part_id.as_str()) {
            return Err(format!("Duplicate part_id '{}'.", part.part_id));
        }
        if part.input_sha256 != bundle.run.input_sha256 {
            return Err(format!(
                "Part '{}' input_sha256 disagrees with run input_sha256.",
                part.part_id
            ));
        }
        if part.start_row != cursor_row
            || part.start_row >= part.end_row
            || part.end_row > total_rows
        {
            return Err(format!(
                "Part '{}' row slice [{}..{}) does not contiguously partition 0..{total_rows}.",
                part.part_id, part.start_row, part.end_row
            ));
        }
        cursor_row = part.end_row;
        let slice_rows = part.end_row - part.start_row;
        match task_kind {
            DurableTaskKind::HalideRoundingAudit => {
                if part.expected_bytes != slice_rows * BYTES_PER_ROW {
                    return Err(format!(
                        "Part '{}' expected_bytes {} disagrees with {} rows * 16 bytes.",
                        part.part_id, part.expected_bytes, slice_rows
                    ));
                }
            }
            DurableTaskKind::BoundedSimulationBatch
            | DurableTaskKind::MlipRefusalAudit
            | DurableTaskKind::ErrorGeometryAudit => {
                if part.expected_bytes != slice_rows * SIM_BATCH_BYTES_PER_ROW {
                    return Err(format!(
                        "Part '{}' expected_bytes {} disagrees with {} rows * 32 bytes.",
                        part.part_id, part.expected_bytes, slice_rows
                    ));
                }
            }
            DurableTaskKind::PartnerSummaryEvaluation => {
                if part.expected_bytes != 0 {
                    return Err(format!(
                        "Partner summary part '{}' expected_bytes must be 0, got {}.",
                        part.part_id, part.expected_bytes
                    ));
                }
            }
            DurableTaskKind::TrajectoryArchiveStage => {
                if slice_rows != 1 || part.expected_bytes != 0 {
                    return Err(format!(
                        "Trajectory archive part '{}' must map 1 artifact row with expected_bytes=0.",
                        part.part_id
                    ));
                }
            }
            DurableTaskKind::SimulatorComparisonAudit => {
                if slice_rows != 1 || part.expected_bytes != 0 {
                    return Err(format!(
                        "Simulator comparison part '{}' must map 1 record row with expected_bytes=0.",
                        part.part_id
                    ));
                }
            }
        }

        if part.verified {
            if part.status != "completed" {
                return Err(format!(
                    "Verified part '{}' must have status 'completed', got '{}'.",
                    part.part_id, part.status
                ));
            }
            let att_id = part.accepted_attempt_id.as_deref().ok_or_else(|| {
                format!(
                    "Verified part '{}' lacks accepted_attempt_id.",
                    part.part_id
                )
            })?;
            let _rcpt = part
                .accepted_receipt_id
                .as_deref()
                .filter(|r| !r.is_empty())
                .ok_or_else(|| {
                    format!(
                        "Verified part '{}' lacks accepted_receipt_id.",
                        part.part_id
                    )
                })?;
            let expected_sha = part
                .output_sha256
                .as_deref()
                .filter(|s| is_lower_hex64(s))
                .ok_or_else(|| {
                    format!(
                        "Verified part '{}' lacks valid output_sha256.",
                        part.part_id
                    )
                })?;

            let att = attempt_by_id.get(att_id).copied().ok_or_else(|| {
                format!(
                    "Verified part '{}' references missing attempt '{}'.",
                    part.part_id, att_id
                )
            })?;
            if att.part_id != part.part_id || att.status != "completed" {
                return Err(format!(
                    "Accepted attempt '{}' for part '{}' is not marked completed for that part.",
                    att_id, part.part_id
                ));
            }
            if att.runner_revision != bundle.run.expected_runner_revision {
                return Err(format!(
                    "Accepted attempt '{}' runner_revision '{}' mismatches expected '{}'.",
                    att_id, att.runner_revision, bundle.run.expected_runner_revision
                ));
            }
            let mut ptx_attestation = None;
            if att.device.cuda_used {
                if att
                    .device
                    .gpu_name
                    .as_deref()
                    .unwrap_or_default()
                    .is_empty()
                    || att
                        .device
                        .compute_capability
                        .as_deref()
                        .unwrap_or_default()
                        .is_empty()
                {
                    return Err(format!(
                        "Attempt '{}' claims cuda_used=true without physical GPU name and compute capability.",
                        att_id
                    ));
                }
                if task_kind != DurableTaskKind::SimulatorComparisonAudit
                    && att
                        .device
                        .ptx_sha256
                        .as_deref()
                        .is_none_or(|h| !is_lower_hex64(h))
                {
                    return Err(format!(
                        "Attempt '{}' claims cuda_used=true without physical GPU name, compute capability, and PTX digest.",
                        att_id
                    ));
                }
                cuda_verified_parts_count += 1;
            }
            if let Some(ref digest) = att.device.ptx_sha256 {
                let att_res = crate::simulator::attest_runtime_ptx_digest(digest, None)?;
                if matches!(
                    att_res,
                    crate::simulator::RuntimePtxAttestation::VerifiedTensorLean { .. }
                ) {
                    attested_ptx_parts_count += 1;
                }
                ptx_attestation = Some(att_res);
            } else if att.device.cuda_used {
                ptx_attestation =
                    Some(crate::simulator::RuntimePtxAttestation::UnattestedLegacyOrDriverCubin);
            }

            let decoded_opt = match &part.verified_bytes_base64 {
                Some(b64) => Some(decode_base64(b64)?),
                None => {
                    if task_kind != DurableTaskKind::TrajectoryArchiveStage {
                        return Err(format!(
                            "Verified part '{}' lacks verified_bytes_base64.",
                            part.part_id
                        ));
                    }
                    None
                }
            };

            let part_byte_len = part
                .byte_length
                .ok_or_else(|| format!("Verified part '{}' lacks byte_length.", part.part_id))?;

            if let Some(ref decoded) = decoded_opt {
                if decoded.len() != part_byte_len {
                    return Err(format!(
                        "Verified part '{}' byte_length {} disagrees with decoded payload {} B.",
                        part.part_id,
                        part_byte_len,
                        decoded.len()
                    ));
                }
                let actual_sha = sha256_hex(decoded);
                if actual_sha != expected_sha {
                    return Err(format!(
                        "Verified part '{}' SHA-256 mismatch (expected {expected_sha}, got {actual_sha}).",
                        part.part_id
                    ));
                }
            } else {
                all_inline_bytes_present = false;
            }

            match task_kind {
                DurableTaskKind::HalideRoundingAudit
                | DurableTaskKind::BoundedSimulationBatch
                | DurableTaskKind::MlipRefusalAudit
                | DurableTaskKind::ErrorGeometryAudit => {
                    if part_byte_len != part.expected_bytes {
                        return Err(format!(
                            "Verified part '{}' byte length mismatch (expected {}, got {}).",
                            part.part_id, part.expected_bytes, part_byte_len
                        ));
                    }
                }
                DurableTaskKind::PartnerSummaryEvaluation => {
                    if part_byte_len == 0 || part_byte_len > PARTNER_MAX_SUMMARY_BYTES {
                        return Err(format!(
                            "Verified partner summary part '{}' invalid byte length {}.",
                            part.part_id, part_byte_len
                        ));
                    }
                }
                DurableTaskKind::SimulatorComparisonAudit => {
                    if part_byte_len == 0 || part_byte_len > SIMULATOR_COMPARISON_MAX_PART_BYTES {
                        return Err(format!(
                            "Verified simulator comparison part '{}' invalid byte length {}.",
                            part.part_id, part_byte_len
                        ));
                    }
                }
                DurableTaskKind::TrajectoryArchiveStage => {
                    let tm = trajectory_manifest.as_ref().unwrap();
                    let art = &tm.artifacts[part.start_row];
                    if part_byte_len != art.expected_bytes || expected_sha != art.expected_sha256 {
                        return Err(format!(
                            "Verified trajectory part '{}' disagrees with manifest artifact '{}' (bytes {}/{}, sha {}/{}).",
                            part.part_id,
                            art.artifact_id,
                            part_byte_len,
                            art.expected_bytes,
                            expected_sha,
                            art.expected_sha256
                        ));
                    }
                }
            }
            verified_total_byte_length = verified_total_byte_length
                .checked_add(part_byte_len)
                .ok_or_else(|| "Total verified byte length overflowed usize.".to_string())?;

            let mut early_outside = 0_usize;
            let mut late_outside = 0_usize;
            let mut lost_early = Vec::new();
            let mut lost_late = Vec::new();

            let payload_detail = match task_kind {
                DurableTaskKind::HalideRoundingAudit => {
                    let decoded = decoded_opt.as_ref().unwrap();
                    let study = halide_study.as_ref().unwrap();
                    for (local_i, row_idx) in (part.start_row..part.end_row).enumerate() {
                        let row = &study.rows[row_idx];
                        let expected_row_bytes =
                            exact_row_packed_ev(row.pair.frame_ev, row.pair.base_ev);
                        let offset = local_i * BYTES_PER_ROW;
                        let actual_row_bytes = &decoded[offset..offset + BYTES_PER_ROW];
                        if actual_row_bytes != expected_row_bytes {
                            return Err(format!(
                                "Replay mismatch in part '{}' at CSV row {} (frame {}): packed <dff bytes disagree with exact IEEE-754 calculation.",
                                part.part_id,
                                row_idx + 1,
                                row.pair.frame_id
                            ));
                        }
                        if row.round_first.error_mev.abs() > 1.5 {
                            early_outside += 1;
                        }
                        if row.subtract_first.error_mev.abs() > 1.5 {
                            late_outside += 1;
                        }
                        if row.reference_gap_mev != 0.0 && row.round_first.gap_mev == 0.0 {
                            lost_early.push(row.pair.frame_id);
                        }
                        if row.reference_gap_mev != 0.0 && row.subtract_first.gap_mev == 0.0 {
                            lost_late.push(row.pair.frame_id);
                        }
                    }
                    PartPayloadDetail::Halide
                }
                DurableTaskKind::BoundedSimulationBatch => {
                    let decoded = decoded_opt.as_ref().unwrap();
                    let rows = radial_rows.as_ref().unwrap();
                    let mut max_drift = 0.0_f64;
                    for (local_i, row_idx) in (part.start_row..part.end_row).enumerate() {
                        let row = &rows[row_idx];
                        let (expected_row_bytes, abs_drift) = exact_radial_sim_row_packed(row)?;
                        let offset = local_i * SIM_BATCH_BYTES_PER_ROW;
                        let actual_row_bytes = &decoded[offset..offset + SIM_BATCH_BYTES_PER_ROW];
                        if actual_row_bytes != expected_row_bytes {
                            return Err(format!(
                                "Simulation replay mismatch in part '{}' at row {} ('{}'): packed <dddd bytes disagree with Velocity-Verlet IEEE-754 trajectory.",
                                part.part_id,
                                row_idx + 1,
                                row.config_id
                            ));
                        }
                        if abs_drift > max_drift {
                            max_drift = abs_drift;
                        }
                    }
                    PartPayloadDetail::SimulationBatch {
                        configs: slice_rows,
                        max_abs_drift_display: format!("{max_drift:.3e} eV"),
                    }
                }
                DurableTaskKind::MlipRefusalAudit => {
                    let decoded = decoded_opt.as_ref().unwrap();
                    let rows = mlip_refusal_rows.as_ref().unwrap();
                    let mut accepted = 0_usize;
                    let mut refused_ood = 0_usize;
                    let mut max_fp32_err = 0.0_f64;
                    let mut max_maha = 0.0_f64;
                    for (local_i, row_idx) in (part.start_row..part.end_row).enumerate() {
                        let row = &rows[row_idx];
                        let (expected_row_bytes, fp32_err, maha_d, is_ref) =
                            exact_mlip_refusal_row_packed(row)?;
                        let offset = local_i * MLIP_REFUSAL_BYTES_PER_ROW;
                        let actual_row_bytes =
                            &decoded[offset..offset + MLIP_REFUSAL_BYTES_PER_ROW];
                        if actual_row_bytes != expected_row_bytes {
                            return Err(format!(
                                "MLIP refusal replay mismatch in part '{}' at row {} ('{}'): packed <dddd bytes disagree with IEEE-754 supercell & prewhitened Mahalanobis calculation.",
                                part.part_id,
                                row_idx + 1,
                                row.structure_id
                            ));
                        }
                        if is_ref {
                            refused_ood += 1;
                        } else {
                            accepted += 1;
                        }
                        if fp32_err > max_fp32_err {
                            max_fp32_err = fp32_err;
                        }
                        if maha_d > max_maha {
                            max_maha = maha_d;
                        }
                    }
                    PartPayloadDetail::MlipRefusalAudit {
                        structures: slice_rows,
                        accepted,
                        refused_ood,
                        max_fp32_error_display: format!("{max_fp32_err:.3} meV"),
                        max_mahalanobis_display: format!("{max_maha:.3} σ"),
                    }
                }
                DurableTaskKind::ErrorGeometryAudit => {
                    let decoded = decoded_opt.as_ref().unwrap();
                    let rows = error_geometry_rows.as_ref().unwrap();
                    let mut born_stable = 0_usize;
                    let mut born_refused = 0_usize;
                    let mut sum_mae = 0.0_f64;
                    let mut max_t4 = 0.0_f64;
                    for (local_i, row_idx) in (part.start_row..part.end_row).enumerate() {
                        let row = &rows[row_idx];
                        let (expected_row_bytes, fp64_mae, fp32_t4, is_stable) =
                            exact_error_geometry_row_packed(row)?;
                        let offset = local_i * ERROR_GEOMETRY_BYTES_PER_ROW;
                        let actual_row_bytes =
                            &decoded[offset..offset + ERROR_GEOMETRY_BYTES_PER_ROW];
                        if actual_row_bytes != expected_row_bytes {
                            return Err(format!(
                                "Error geometry replay mismatch in part '{}' at row {} ('{}'): packed <dddd bytes disagree with IEEE-754 Voigt finite-strain & Born-cone calculation.",
                                part.part_id,
                                row_idx + 1,
                                row.cell_id
                            ));
                        }
                        if is_stable {
                            born_stable += 1;
                        } else {
                            born_refused += 1;
                        }
                        sum_mae += fp64_mae;
                        if fp32_t4 > max_t4 {
                            max_t4 = fp32_t4;
                        }
                    }
                    let mean_mae = sum_mae / (slice_rows.max(1) as f64);
                    PartPayloadDetail::ErrorGeometryAudit {
                        cells: slice_rows,
                        born_stable,
                        born_refused,
                        mean_fp64_mae_display: format!("{mean_mae:.2} GPa"),
                        max_fp32_t4_display: format!("{max_t4:.3} GPa"),
                    }
                }
                DurableTaskKind::PartnerSummaryEvaluation => {
                    let decoded = decoded_opt.as_ref().unwrap();
                    let pm = partner_manifest.as_ref().unwrap();
                    let val: serde_json::Value = serde_json::from_slice(decoded)
                        .map_err(|e| format!("Invalid partner summary JSON: {e}"))?;
                    assert_no_raw_coordinates(&val, "$")?;
                    let doc: PartnerPartSummaryDoc = serde_json::from_value(val)
                        .map_err(|e| format!("Malformed partner summary schema: {e}"))?;
                    if doc.schema != "dev.lupine.partner-part-summary/v1"
                        || !doc.raw_coordinates_retained_on_site
                        || doc.part_id != part.part_id
                        || doc.start_row != part.start_row
                        || doc.end_row != part.end_row
                        || doc.evaluated_records != slice_rows
                    {
                        return Err(format!(
                            "Partner summary header mismatch for part '{}'.",
                            part.part_id
                        ));
                    }
                    if doc.counts.keep_baseline + doc.counts.intervene + doc.counts.abstain
                        != slice_rows
                        || doc.counts.harmful_interventions > doc.counts.intervene
                        || doc.counts.ambiguous_resolved_or_abstained > slice_rows
                    {
                        return Err(format!(
                            "Partner summary counts failed conservation in part '{}'.",
                            part.part_id
                        ));
                    }
                    if !doc.metrics.baseline_total_loss.is_finite()
                        || doc.metrics.baseline_total_loss < 0.0
                        || !doc.metrics.policy_total_loss.is_finite()
                        || doc.metrics.policy_total_loss < 0.0
                        || (doc.metrics.mean_baseline_loss
                            - doc.metrics.baseline_total_loss / (slice_rows as f64))
                            .abs()
                            > 1e-9
                        || (doc.metrics.mean_policy_loss
                            - doc.metrics.policy_total_loss / (slice_rows as f64))
                            .abs()
                            > 1e-9
                    {
                        return Err(format!(
                            "Partner summary metrics failed consistency in part '{}'.",
                            part.part_id
                        ));
                    }
                    let expected_commit = sha256_hex(
                        pm.records[part.start_row..part.end_row]
                            .iter()
                            .map(|r| r.raw_coordinates_sha256.as_str())
                            .collect::<Vec<_>>()
                            .join("\n")
                            .as_bytes(),
                    );
                    if doc.verified_coordinates_commitment_sha256 != expected_commit {
                        return Err(format!(
                            "On-site coordinate commitment mismatch in part '{}'.",
                            part.part_id
                        ));
                    }
                    PartPayloadDetail::PartnerSummary {
                        evaluated_records: doc.evaluated_records,
                        keep_baseline: doc.counts.keep_baseline,
                        intervene: doc.counts.intervene,
                        abstain: doc.counts.abstain,
                        harmful_interventions: doc.counts.harmful_interventions,
                        mean_baseline_loss_display: format!(
                            "{:.4}",
                            doc.metrics.mean_baseline_loss
                        ),
                        mean_policy_loss_display: format!("{:.4}", doc.metrics.mean_policy_loss),
                    }
                }
                DurableTaskKind::TrajectoryArchiveStage => {
                    let tm = trajectory_manifest.as_ref().unwrap();
                    let art = &tm.artifacts[part.start_row];
                    PartPayloadDetail::TrajectoryArchive {
                        artifact_id: art.artifact_id.clone(),
                        verified_bytes: part_byte_len,
                        delivery_mode: if decoded_opt.is_some() {
                            "inline verified bytes".to_owned()
                        } else {
                            "R2 multipart streaming SHA-256".to_owned()
                        },
                    }
                }
                DurableTaskKind::SimulatorComparisonAudit => {
                    let decoded = decoded_opt.as_ref().unwrap();
                    let sm = simulator_manifest.as_ref().unwrap();
                    let expected = &sm.records[part.start_row];
                    let comp = crate::simulator::SimulatorComparison::from_json_bytes(
                        decoded,
                        crate::simulator::SimulatorSourceKind::CloudSyncedSession,
                        Some(bundle.run.run_id.clone()),
                    )?;
                    if comp.doc.comparison_id != expected.comparison_id
                        || comp.doc.simulator != expected.simulator
                        || comp.doc.atom_count != expected.atom_count
                        || comp.doc.initial_structure_commitment_sha256
                            != expected.initial_structure_commitment_sha256
                    {
                        return Err(format!(
                            "Simulator comparison part '{}' disagrees with pinned manifest record '{}'.",
                            part.part_id, expected.comparison_id
                        ));
                    }
                    PartPayloadDetail::SimulatorComparison {
                        simulator: comp.doc.simulator.clone(),
                        problem_profile: comp.doc.problem_profile.clone(),
                        atom_count: comp.doc.atom_count,
                        improvement_display: format!(
                            "{:.2}x ({:.4} -> {:.4} {})",
                            comp.doc.summary.primary_improvement_ratio,
                            comp.doc.passive_run.final_primary_metric,
                            comp.doc.active_run.final_primary_metric,
                            comp.doc.primary_metric_unit
                        ),
                        interventions_count: comp.doc.summary.interventions_count,
                    }
                }
            };

            if let Some(ref decoded) = decoded_opt {
                combined.extend_from_slice(decoded);
            }
            verified_parts_count += 1;
            verified_parts.push(VerifiedPartReplay {
                part_id: part.part_id.clone(),
                part_index: part.part_index,
                start_row: part.start_row,
                end_row: part.end_row,
                expected_bytes: part.expected_bytes,
                status: part.status.clone(),
                verified: true,
                attempt_count: part.attempt_count,
                replacement_authorized_generation: part.replacement_authorized_generation,
                accepted_attempt_id: part.accepted_attempt_id.clone(),
                accepted_receipt_id: part.accepted_receipt_id.clone(),
                output_sha256: part.output_sha256.clone(),
                early_outside_1_5_mev: early_outside,
                late_outside_1_5_mev: late_outside,
                lost_frame_ids_early: lost_early,
                lost_frame_ids_late: lost_late,
                payload_detail,
                accepted_device: Some(att.device.clone()),
                ptx_attestation,
                raw_bytes: decoded_opt,
            });
        } else {
            all_verified = false;
            if part.status == "completed" {
                return Err(format!(
                    "Unverified part '{}' cannot report status 'completed'.",
                    part.part_id
                ));
            }
            if part.verified_bytes_base64.is_some() || part.byte_length.is_some() {
                return Err(format!(
                    "Unverified part '{}' must not expose uncommitted bytes.",
                    part.part_id
                ));
            }
            verified_parts.push(VerifiedPartReplay {
                part_id: part.part_id.clone(),
                part_index: part.part_index,
                start_row: part.start_row,
                end_row: part.end_row,
                expected_bytes: part.expected_bytes,
                status: part.status.clone(),
                verified: false,
                attempt_count: part.attempt_count,
                replacement_authorized_generation: part.replacement_authorized_generation,
                accepted_attempt_id: None,
                accepted_receipt_id: None,
                output_sha256: None,
                early_outside_1_5_mev: 0,
                late_outside_1_5_mev: 0,
                lost_frame_ids_early: Vec::new(),
                lost_frame_ids_late: Vec::new(),
                payload_detail: PartPayloadDetail::Halide,
                accepted_device: None,
                ptx_attestation: None,
                raw_bytes: None,
            });
        }
    }

    if cursor_row != total_rows {
        return Err(format!(
            "Parts cover {cursor_row} rows instead of all {total_rows} records."
        ));
    }

    let expected_success = all_verified
        && bundle.run.status == "completed"
        && !bundle.run.rollback_active
        && finish_decisions == 1;

    if bundle.run.is_complete_and_verified != all_verified {
        return Err("run.is_complete_and_verified disagrees with verified part state.".into());
    }
    if bundle.run.can_claim_success != expected_success {
        return Err("run.can_claim_success disagrees with verified D1/R2 completion rules.".into());
    }
    if bundle.run.status == "completed" && !expected_success {
        return Err(
            "Run claims status='completed' without all parts verified, rollback inactive, and exactly one finish decision."
                .into(),
        );
    }

    let combined_bytes = if expected_success {
        if bundle.run.combined_byte_length != Some(verified_total_byte_length) {
            return Err(
                "run.combined_byte_length disagrees with total verified part bytes.".into(),
            );
        }
        if all_inline_bytes_present {
            let actual_combined_sha = sha256_hex(&combined);
            if bundle.run.combined_sha256.as_deref() != Some(actual_combined_sha.as_str()) {
                return Err(
                    "run.combined_sha256 disagrees with concatenated verified bytes.".into(),
                );
            }
            Some(combined)
        } else {
            let combined_sha = bundle
                .run
                .combined_sha256
                .as_deref()
                .filter(|h| is_lower_hex64(h))
                .ok_or_else(|| {
                    "Completed R2-streamed trajectory run lacks valid combined_sha256.".to_string()
                })?;
            if bundle.parts.len() == 1
                && bundle.parts[0].output_sha256.as_deref() != Some(combined_sha)
            {
                return Err(
                    "Single-part R2-streamed trajectory run combined_sha256 disagrees with part output_sha256."
                        .into(),
                );
            }
            None
        }
    } else {
        if bundle.run.combined_sha256.is_some() || bundle.run.combined_byte_length.is_some() {
            return Err(
                "Incomplete, held, or rolled-back run must not publish a combined verified digest."
                    .into(),
            );
        }
        None
    };

    Ok(VerifiedDurableRun {
        task_kind,
        bundle,
        raw_document: bytes.to_vec(),
        file_sha256: record::digest(bytes),
        parts: verified_parts,
        combined_bytes,
        total_rows,
        verified_parts_count,
        interrupted_holds_count,
        replacements_authorized_count: replacements_authorized,
        refused_submissions,
        cuda_verified_parts_count,
        attested_ptx_parts_count,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_stage3_gpu_run_replays_offline_and_matches_exact_bytes() {
        assert!(is_durable_run_json(BUNDLED_RUN_JSON));
        let verified = bundled().expect("bundled Stage 3 Tesla T4 run must verify offline");
        assert_eq!(verified.bundle.category, "pipeline_check");
        assert!(verified.bundle.outside_mlip_release_gate);
        assert_eq!(verified.total_rows, 1238);
        assert_eq!(verified.verified_parts_count, 2);
        assert_eq!(verified.cuda_verified_parts_count, 2);
        assert_eq!(verified.bundle.attempts.len(), 3);
        assert_eq!(verified.interrupted_holds_count, 1);
        assert_eq!(verified.replacements_authorized_count, 1);
        assert_eq!(verified.refused_submissions.len(), 2);
        assert_eq!(
            verified.refused_submissions[0].reason_code,
            "stale_or_expired_attempt"
        );
        assert_eq!(
            verified.refused_submissions[1].reason_code,
            "part_already_accepted"
        );

        let a = &verified.parts[0];
        let b = &verified.parts[1];
        assert_eq!(a.early_outside_1_5_mev, 137);
        assert_eq!(a.late_outside_1_5_mev, 0);
        assert_eq!(a.lost_frame_ids_early, vec![24]);
        assert!(a.lost_frame_ids_late.is_empty());

        assert_eq!(b.early_outside_1_5_mev, 37);
        assert_eq!(b.late_outside_1_5_mev, 0);
        assert!(b.lost_frame_ids_early.is_empty());
        assert!(b.lost_frame_ids_late.is_empty());

        let combined = verified
            .combined_bytes
            .as_ref()
            .expect("combined 19808 bytes");
        assert_eq!(combined.len(), 19808);
        assert_eq!(
            sha256_hex(combined),
            "61c30f7908af1404997063bf8bb7ef9e9b9c1f64bb76723da335d3f2a91e4fd7"
        );
    }

    #[test]
    fn bit_flipped_swapped_mislabeled_and_falsely_completed_runs_are_rejected() {
        let base: DurableRunBundle = serde_json::from_slice(BUNDLED_RUN_JSON).unwrap();

        // 1. Flipping 1 bit in Part B bytes (even if attacker recomputes output_sha256!) is caught by exact_row_packed_ev.
        let mut flipped = base.clone();
        let mut b_bytes =
            decode_base64(flipped.parts[1].verified_bytes_base64.as_deref().unwrap()).unwrap();
        b_bytes[17] ^= 0x01;
        flipped.parts[1].output_sha256 = Some(sha256_hex(&b_bytes));
        flipped.parts[1].verified_bytes_base64 = Some(encode_base64(&b_bytes));
        assert!(replay(&serde_json::to_vec(&flipped).unwrap()).is_err());

        // 2. Swapping Part A and Part B bytes is rejected.
        let mut swapped = base.clone();
        let part_a_b64 = swapped.parts[0].verified_bytes_base64.clone();
        let part_a_sha = swapped.parts[0].output_sha256.clone();
        swapped.parts[0].verified_bytes_base64 = swapped.parts[1].verified_bytes_base64.clone();
        swapped.parts[0].output_sha256 = swapped.parts[1].output_sha256.clone();
        swapped.parts[1].verified_bytes_base64 = part_a_b64;
        swapped.parts[1].output_sha256 = part_a_sha;
        assert!(replay(&serde_json::to_vec(&swapped).unwrap()).is_err());

        // 3. Relabeling outside_mlip_release_gate=false or category!="pipeline_check" is rejected.
        let mut gate_spoof = base.clone();
        gate_spoof.outside_mlip_release_gate = false;
        assert!(replay(&serde_json::to_vec(&gate_spoof).unwrap()).is_err());

        // 4. Held run with Part A verified and Part B on_hold is valid ONLY when can_claim_success=false.
        let mut held = base;
        held.run.status = "on_hold".into();
        held.run.can_claim_success = false;
        held.run.is_complete_and_verified = false;
        held.run.combined_sha256 = None;
        held.run.combined_byte_length = None;
        held.run.finished_at = None;
        held.parts[1].status = "on_hold".into();
        held.parts[1].verified = false;
        held.parts[1].accepted_attempt_id = None;
        held.parts[1].accepted_receipt_id = None;
        held.parts[1].output_sha256 = None;
        held.parts[1].byte_length = None;
        held.parts[1].verified_bytes_base64 = None;
        held.attempts
            .retain(|a| !(a.part_id == "B" && a.generation == 2));
        held.decisions.retain(|d| d.decision != "run_completed");
        let verified_held =
            replay(&serde_json::to_vec(&held).unwrap()).expect("honest held run must load offline");
        assert!(!verified_held.bundle.run.can_claim_success);
        assert_eq!(verified_held.verified_parts_count, 1);
        assert!(verified_held.parts[0].raw_bytes.is_some());
        assert!(verified_held.parts[1].raw_bytes.is_none());

        let mut dishonest_held = held;
        dishonest_held.run.can_claim_success = true;
        assert!(replay(&serde_json::to_vec(&dishonest_held).unwrap()).is_err());
    }

    #[test]
    fn simulation_batch_and_partner_summary_bundles_verify_offline_and_reject_leaks() {
        let base: DurableRunBundle = serde_json::from_slice(BUNDLED_RUN_JSON).unwrap();

        // 1. Simulation batch bundle
        let sim_csv = b"config_id,mass_ev_fs2_per_ang2,r0_angstrom,v0_angstrom_per_fs,dt_fs,steps,epsilon_ev,sigma_angstrom\nar-1,103.64269,3.82,0.0005,0.5,120,0.0103,3.405\nkr-1,217.12,4.05,-0.0003,0.5,120,0.0140,3.633\n";
        let sim_rows = parse_radial_sim_csv(sim_csv).unwrap();
        let (r0_bytes, _) = exact_radial_sim_row_packed(&sim_rows[0]).unwrap();
        let (r1_bytes, _) = exact_radial_sim_row_packed(&sim_rows[1]).unwrap();
        let mut combined_sim = Vec::new();
        combined_sim.extend_from_slice(&r0_bytes);
        combined_sim.extend_from_slice(&r1_bytes);

        let mut sim_bundle = base.clone();
        sim_bundle.category = SCIENTIFIC_BATCH_CATEGORY.into();
        sim_bundle.outside_mlip_release_gate = false;
        sim_bundle.run.task_id = SIM_BATCH_TASK_ID.into();
        sim_bundle.run.entrypoint = SIM_BATCH_ENTRYPOINT.into();
        sim_bundle.run.input_sha256 = sha256_hex(sim_csv);
        sim_bundle.run.verified_input_base64 = Some(encode_base64(sim_csv));
        sim_bundle.run.combined_byte_length = Some(64);
        sim_bundle.run.combined_sha256 = Some(sha256_hex(&combined_sim));
        sim_bundle.parts[0].start_row = 0;
        sim_bundle.parts[0].end_row = 1;
        sim_bundle.parts[0].expected_bytes = 32;
        sim_bundle.parts[0].input_sha256 = sim_bundle.run.input_sha256.clone();
        sim_bundle.parts[0].byte_length = Some(32);
        sim_bundle.parts[0].output_sha256 = Some(sha256_hex(&r0_bytes));
        sim_bundle.parts[0].verified_bytes_base64 = Some(encode_base64(&r0_bytes));
        sim_bundle.parts[1].start_row = 1;
        sim_bundle.parts[1].end_row = 2;
        sim_bundle.parts[1].expected_bytes = 32;
        sim_bundle.parts[1].input_sha256 = sim_bundle.run.input_sha256.clone();
        sim_bundle.parts[1].byte_length = Some(32);
        sim_bundle.parts[1].output_sha256 = Some(sha256_hex(&r1_bytes));
        sim_bundle.parts[1].verified_bytes_base64 = Some(encode_base64(&r1_bytes));

        let checked_sim =
            replay(&serde_json::to_vec(&sim_bundle).unwrap()).expect("sim batch replay");
        assert_eq!(
            checked_sim.task_kind,
            DurableTaskKind::BoundedSimulationBatch
        );
        assert_eq!(checked_sim.verified_parts_count, 2);

        // Mutating 1 bit in <dddd trajectory must fail
        let mut bad_sim = sim_bundle.clone();
        let mut tampered_r1 = r1_bytes;
        tampered_r1[3] ^= 0x04;
        bad_sim.parts[1].output_sha256 = Some(sha256_hex(&tampered_r1));
        bad_sim.parts[1].verified_bytes_base64 = Some(encode_base64(&tampered_r1));
        assert!(replay(&serde_json::to_vec(&bad_sim).unwrap()).is_err());

        // 2. Partner summary bundle + coordinate leak refusal
        let h1 = sha256_hex(b"Fe 0 0 0\nO 1.98 0 0\n");
        let h2 = sha256_hex(b"Ni 0 0 0\nO 2.08 0 0\n");
        let manifest_json = serde_json::to_vec(&serde_json::json!({
            "schema": "dev.lupine.partner-eval-manifest/v1",
            "study_id": "p1",
            "policy_id": "sel1",
            "act_threshold": 0.4,
            "abstain_threshold": 0.7,
            "records": [
                {"record_id": "c1", "domain": "e", "parent_family_id": "f1", "raw_coordinates_sha256": h1},
                {"record_id": "c2", "domain": "e", "parent_family_id": "f2", "raw_coordinates_sha256": h2}
            ]
        }))
        .unwrap();
        let sum_a = serde_json::to_vec(&serde_json::json!({
            "schema": "dev.lupine.partner-part-summary/v1",
            "part_id": "A",
            "start_row": 0,
            "end_row": 1,
            "evaluated_records": 1,
            "raw_coordinates_retained_on_site": true,
            "verified_coordinates_commitment_sha256": sha256_hex(h1.as_bytes()),
            "counts": {"keep_baseline": 0, "intervene": 1, "abstain": 0, "harmful_interventions": 0, "ambiguous_resolved_or_abstained": 1},
            "metrics": {"baseline_total_loss": 0.8, "policy_total_loss": 0.1, "mean_baseline_loss": 0.8, "mean_policy_loss": 0.1}
        }))
        .unwrap();
        let sum_b = serde_json::to_vec(&serde_json::json!({
            "schema": "dev.lupine.partner-part-summary/v1",
            "part_id": "B",
            "start_row": 1,
            "end_row": 2,
            "evaluated_records": 1,
            "raw_coordinates_retained_on_site": true,
            "verified_coordinates_commitment_sha256": sha256_hex(h2.as_bytes()),
            "counts": {"keep_baseline": 0, "intervene": 0, "abstain": 1, "harmful_interventions": 0, "ambiguous_resolved_or_abstained": 1},
            "metrics": {"baseline_total_loss": 1.2, "policy_total_loss": 0.0, "mean_baseline_loss": 1.2, "mean_policy_loss": 0.0}
        }))
        .unwrap();
        let mut combined_p = Vec::new();
        combined_p.extend_from_slice(&sum_a);
        combined_p.extend_from_slice(&sum_b);

        let mut p_bundle = sim_bundle;
        p_bundle.category = PARTNER_SUMMARY_CATEGORY.into();
        p_bundle.outside_mlip_release_gate = false;
        p_bundle.run.task_id = PARTNER_SUMMARY_TASK_ID.into();
        p_bundle.run.entrypoint = PARTNER_SUMMARY_ENTRYPOINT.into();
        p_bundle.run.input_sha256 = sha256_hex(&manifest_json);
        p_bundle.run.verified_input_base64 = Some(encode_base64(&manifest_json));
        p_bundle.run.combined_byte_length = Some(combined_p.len());
        p_bundle.run.combined_sha256 = Some(sha256_hex(&combined_p));
        p_bundle.parts[0].expected_bytes = 0;
        p_bundle.parts[0].input_sha256 = p_bundle.run.input_sha256.clone();
        p_bundle.parts[0].byte_length = Some(sum_a.len());
        p_bundle.parts[0].output_sha256 = Some(sha256_hex(&sum_a));
        p_bundle.parts[0].verified_bytes_base64 = Some(encode_base64(&sum_a));
        p_bundle.parts[1].expected_bytes = 0;
        p_bundle.parts[1].input_sha256 = p_bundle.run.input_sha256.clone();
        p_bundle.parts[1].byte_length = Some(sum_b.len());
        p_bundle.parts[1].output_sha256 = Some(sha256_hex(&sum_b));
        p_bundle.parts[1].verified_bytes_base64 = Some(encode_base64(&sum_b));

        let checked_p =
            replay(&serde_json::to_vec(&p_bundle).unwrap()).expect("partner summary replay");
        assert_eq!(
            checked_p.task_kind,
            DurableTaskKind::PartnerSummaryEvaluation
        );

        // Injecting raw coordinates into summary A must be rejected offline!
        let leaked_a = serde_json::to_vec(&serde_json::json!({
            "schema": "dev.lupine.partner-part-summary/v1",
            "part_id": "A",
            "start_row": 0,
            "end_row": 1,
            "evaluated_records": 1,
            "raw_coordinates_retained_on_site": true,
            "verified_coordinates_commitment_sha256": sha256_hex(h1.as_bytes()),
            "positions": [[0.0, 0.0, 0.0], [1.98, 0.0, 0.0]],
            "counts": {"keep_baseline": 0, "intervene": 1, "abstain": 0, "harmful_interventions": 0, "ambiguous_resolved_or_abstained": 1},
            "metrics": {"baseline_total_loss": 0.8, "policy_total_loss": 0.1, "mean_baseline_loss": 0.8, "mean_policy_loss": 0.1}
        }))
        .unwrap();
        let mut leaked_bundle = p_bundle.clone();
        leaked_bundle.parts[0].byte_length = Some(leaked_a.len());
        leaked_bundle.parts[0].output_sha256 = Some(sha256_hex(&leaked_a));
        leaked_bundle.parts[0].verified_bytes_base64 = Some(encode_base64(&leaked_a));
        assert!(replay(&serde_json::to_vec(&leaked_bundle).unwrap()).is_err());

        // 3. MLIP Refusal Audit (`mlip-refusal-audit@v1`) offline replay & OOD zero-leakage gate
        let mlip_csv = "\
structure_id,family,n_atoms,bulk_per_atom_ev,min_local_ev,saddle_local_ev,d0,d1,d2,d3,w00,w01,w02,w03,w11,w12,w13,w22,w23,w33,tau_shifted
argy-100k,argyrodite-sulfide,100000,-5.5,0.0,0.038,0.8,0.0,0.0,2.0e-9,1.0,0.0,0.0,0.0,100.0,0.0,0.0,10000.0,0.0,400000000.0,4.501
ood-shock,ood-cascade-shock,64000,-6.25,0.0,1.850,1.0,0.0,0.0,2.5e-8,1.0,0.0,0.0,0.0,100.0,0.0,0.0,10000.0,0.0,400000000.0,4.501
";
        let mlip_rows = parse_mlip_refusal_csv(mlip_csv.as_bytes()).unwrap();
        let (m_row_a, _, _, is_ref_a) = exact_mlip_refusal_row_packed(&mlip_rows[0]).unwrap();
        let (m_row_b, _, _, is_ref_b) = exact_mlip_refusal_row_packed(&mlip_rows[1]).unwrap();
        assert!(!is_ref_a && is_ref_b);
        let mut combined_m = Vec::with_capacity(64);
        combined_m.extend_from_slice(&m_row_a);
        combined_m.extend_from_slice(&m_row_b);

        let mut m_bundle = p_bundle;
        m_bundle.category = SCIENTIFIC_BATCH_CATEGORY.into();
        m_bundle.outside_mlip_release_gate = false;
        m_bundle.run.task_id = MLIP_REFUSAL_TASK_ID.into();
        m_bundle.run.entrypoint = MLIP_REFUSAL_ENTRYPOINT.into();
        m_bundle.run.input_sha256 = sha256_hex(mlip_csv.as_bytes());
        m_bundle.run.verified_input_base64 = Some(encode_base64(mlip_csv.as_bytes()));
        m_bundle.run.combined_byte_length = Some(64);
        m_bundle.run.combined_sha256 = Some(sha256_hex(&combined_m));
        m_bundle.parts[0].expected_bytes = 32;
        m_bundle.parts[0].input_sha256 = m_bundle.run.input_sha256.clone();
        m_bundle.parts[0].byte_length = Some(32);
        m_bundle.parts[0].output_sha256 = Some(sha256_hex(&m_row_a));
        m_bundle.parts[0].verified_bytes_base64 = Some(encode_base64(&m_row_a));
        m_bundle.parts[1].expected_bytes = 32;
        m_bundle.parts[1].input_sha256 = m_bundle.run.input_sha256.clone();
        m_bundle.parts[1].byte_length = Some(32);
        m_bundle.parts[1].output_sha256 = Some(sha256_hex(&m_row_b));
        m_bundle.parts[1].verified_bytes_base64 = Some(encode_base64(&m_row_b));

        let checked_m =
            replay(&serde_json::to_vec(&m_bundle).unwrap()).expect("mlip refusal replay");
        assert_eq!(checked_m.task_kind, DurableTaskKind::MlipRefusalAudit);

        // Verify compact R2-streamed (>8 MiB, verified_bytes_base64 = None) trajectory archive bundle
        let traj_sha_a = "11".repeat(32);
        let traj_sha_b = "22".repeat(32);
        let traj_manifest = format!(
            r#"{{"schema":"dev.lupine.trajectory-stage-manifest/v1","study_id":"traj-30mib-test","artifacts":[{{"artifact_id":"slab-A","expected_bytes":16777216,"expected_sha256":"{traj_sha_a}"}},{{"artifact_id":"slab-B","expected_bytes":14680064,"expected_sha256":"{traj_sha_b}"}}]}}"#
        );
        let mut t_bundle = m_bundle.clone();
        t_bundle.run.task_id = TRAJECTORY_ARCHIVE_TASK_ID.into();
        t_bundle.run.entrypoint = TRAJECTORY_ARCHIVE_ENTRYPOINT.into();
        t_bundle.run.input_sha256 = sha256_hex(traj_manifest.as_bytes());
        t_bundle.run.verified_input_base64 = Some(encode_base64(traj_manifest.as_bytes()));
        t_bundle.run.combined_byte_length = Some(31_457_280);
        t_bundle.run.combined_sha256 = Some("33".repeat(32));
        t_bundle.parts[0].expected_bytes = 0;
        t_bundle.parts[0].input_sha256 = t_bundle.run.input_sha256.clone();
        t_bundle.parts[0].byte_length = Some(16_777_216);
        t_bundle.parts[0].output_sha256 = Some(traj_sha_a);
        t_bundle.parts[0].verified_bytes_base64 = None;
        t_bundle.parts[1].expected_bytes = 0;
        t_bundle.parts[1].input_sha256 = t_bundle.run.input_sha256.clone();
        t_bundle.parts[1].byte_length = Some(14_680_064);
        t_bundle.parts[1].output_sha256 = Some(traj_sha_b);
        t_bundle.parts[1].verified_bytes_base64 = None;
        let checked_t =
            replay(&serde_json::to_vec(&t_bundle).unwrap()).expect("trajectory archive replay");
        assert_eq!(checked_t.task_kind, DurableTaskKind::TrajectoryArchiveStage);
        assert!(checked_t.combined_bytes.is_none());

        // Leaking a non-zero barrier on refused OOD part B must fail closed!
        let mut leaked_m_row_b = m_row_b;
        leaked_m_row_b[0..8].copy_from_slice(&1850.0_f64.to_le_bytes());
        let mut bad_m_bundle = m_bundle.clone();
        bad_m_bundle.parts[1].output_sha256 = Some(sha256_hex(&leaked_m_row_b));
        bad_m_bundle.parts[1].verified_bytes_base64 = Some(encode_base64(&leaked_m_row_b));
        assert!(replay(&serde_json::to_vec(&bad_m_bundle).unwrap()).is_err());

        // 4. Error Geometry Audit (`error-geometry-audit@v1`) offline replay & Born-cone zero-leakage gate
        let eg_csv = "\
cell_id,element,structure,model_id,architecture,functional,cohort,a0_angstrom,supercell_k,coh_ev_per_atom,strain_delta,ref_c11_gpa,ref_c12_gpa,ref_c44_gpa,pred_c11_gpa,pred_c12_gpa,pred_c44_gpa
1,Au,fcc,chgnet_matpes_pbe,CHGNet,PBE,factorial_4x2,4.17,3,-3.22,0.003,144.61,134.81,27.08,149.70,136.40,18.90
2,Cr,bcc,m3gnet_pbe,M3GNet,PBE,factorial_4x2,2.85,3,-9.51,0.003,477.10,136.07,100.38,240.00,265.00,68.00
";
        let eg_rows = parse_error_geometry_csv(eg_csv.as_bytes()).unwrap();
        let (eg_a, _, _, is_stable_a) = exact_error_geometry_row_packed(&eg_rows[0]).unwrap();
        let (eg_b, _, _, is_stable_b) = exact_error_geometry_row_packed(&eg_rows[1]).unwrap();
        assert!(is_stable_a && !is_stable_b);
        let mut combined_eg = Vec::with_capacity(64);
        combined_eg.extend_from_slice(&eg_a);
        combined_eg.extend_from_slice(&eg_b);

        let mut eg_bundle = m_bundle;
        eg_bundle.run.task_id = ERROR_GEOMETRY_TASK_ID.into();
        eg_bundle.run.entrypoint = ERROR_GEOMETRY_ENTRYPOINT.into();
        eg_bundle.run.input_sha256 = sha256_hex(eg_csv.as_bytes());
        eg_bundle.run.verified_input_base64 = Some(encode_base64(eg_csv.as_bytes()));
        eg_bundle.run.combined_byte_length = Some(64);
        eg_bundle.run.combined_sha256 = Some(sha256_hex(&combined_eg));
        eg_bundle.parts[0].expected_bytes = 32;
        eg_bundle.parts[0].input_sha256 = eg_bundle.run.input_sha256.clone();
        eg_bundle.parts[0].byte_length = Some(32);
        eg_bundle.parts[0].output_sha256 = Some(sha256_hex(&eg_a));
        eg_bundle.parts[0].verified_bytes_base64 = Some(encode_base64(&eg_a));
        eg_bundle.parts[1].expected_bytes = 32;
        eg_bundle.parts[1].input_sha256 = eg_bundle.run.input_sha256.clone();
        eg_bundle.parts[1].byte_length = Some(32);
        eg_bundle.parts[1].output_sha256 = Some(sha256_hex(&eg_b));
        eg_bundle.parts[1].verified_bytes_base64 = Some(encode_base64(&eg_b));

        let checked_eg =
            replay(&serde_json::to_vec(&eg_bundle).unwrap()).expect("error geometry replay");
        assert_eq!(checked_eg.task_kind, DurableTaskKind::ErrorGeometryAudit);

        // Leaking a non-zero gated_eigen_err_norm_gpa on Born-unstable part B must fail closed!
        let mut leaked_eg_b = eg_b;
        leaked_eg_b[24..32].copy_from_slice(&42.5_f64.to_le_bytes());
        let mut bad_eg_bundle = eg_bundle.clone();
        bad_eg_bundle.parts[1].output_sha256 = Some(sha256_hex(&leaked_eg_b));
        bad_eg_bundle.parts[1].verified_bytes_base64 = Some(encode_base64(&leaked_eg_b));
        assert!(replay(&serde_json::to_vec(&bad_eg_bundle).unwrap()).is_err());

        // 5. Runtime PTX attestation: historical recovered-run replays as UnattestedLegacyOrDriverCubin,
        //    VERIFIED_PTX increments attested_ptx_parts_count, REFUTED_COUNTEREXAMPLE rejects fail-closed,
        //    and SimulatorComparisonAudit allows cuda_used=true with ptx_sha256=None.
        assert_eq!(checked_eg.attested_ptx_parts_count, 0);
        assert_eq!(
            checked_eg.parts[0].ptx_attestation,
            Some(crate::simulator::RuntimePtxAttestation::UnattestedLegacyOrDriverCubin)
        );

        let mut verified_ptx_bundle = eg_bundle.clone();
        verified_ptx_bundle.attempts[0].device.ptx_sha256 =
            Some("f194ae8e881c5a944d61a2369b9467b92f74293a7e0e83571a9284efac660a0b".to_owned());
        let checked_ptx = replay(&serde_json::to_vec(&verified_ptx_bundle).unwrap())
            .expect("VERIFIED_PTX digest must pass");
        assert_eq!(checked_ptx.attested_ptx_parts_count, 1);
        assert!(matches!(
            checked_ptx.parts[0].ptx_attestation,
            Some(crate::simulator::RuntimePtxAttestation::VerifiedTensorLean { ref kernel_id, .. })
            if kernel_id == "mlip_supercell_tree_readout_fp64"
        ));

        let mut refuted_ptx_bundle = eg_bundle;
        refuted_ptx_bundle.attempts[0].device.ptx_sha256 =
            Some("1e29247ffb58d1fd9e474db3df3e2882ebd691af9f8f43b9b977bc071203600f".to_owned());
        let err_refuted = replay(&serde_json::to_vec(&refuted_ptx_bundle).unwrap())
            .expect_err("REFUTED_COUNTEREXAMPLE PTX digest must fail closed");
        assert!(err_refuted.contains("Refuted counterexample PTX kernel digest"));
    }
}
