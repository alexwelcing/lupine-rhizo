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
pub const ALLOWLISTED_TASK_ID: &str = "halide-rounding-audit@v1";
pub const ALLOWLISTED_ENTRYPOINT: &str = "lupine.pipeline_checks.halide_rounding_audit_v1";
pub const BYTES_PER_ROW: usize = 16;
pub const BUNDLED_RUN_JSON: &[u8] = include_bytes!("../research/recovered-run.lupine.json");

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
    pub expected_runner_revision: String,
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
    pub accepted_device: Option<DurableDeviceProvenance>,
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
    if bundle.category != PIPELINE_CATEGORY || !bundle.outside_mlip_release_gate {
        return Err(
            "Durable halide arithmetic runs must be labeled category='pipeline_check' with outside_mlip_release_gate=true."
                .into(),
        );
    }
    if bundle.run.task_id != ALLOWLISTED_TASK_ID || bundle.run.entrypoint != ALLOWLISTED_ENTRYPOINT
    {
        return Err(format!(
            "Unallowlisted durable task '{}' / '{}'.",
            bundle.run.task_id, bundle.run.entrypoint
        ));
    }
    if !is_lower_hex64(&bundle.run.spec_sha256) || !is_lower_hex64(&bundle.run.input_sha256) {
        return Err("Run specification or input SHA-256 is malformed.".into());
    }
    if bundle.run.input_sha256 != DATA_SHA256 {
        return Err(format!(
            "Input SHA-256 mismatch: expected bundled halides.csv {DATA_SHA256}, got {}.",
            bundle.run.input_sha256
        ));
    }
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

    let study = Analysis::evaluate(Settings::default())?;
    study.reference_check()?;
    let total_rows = study.rows.len();

    let mut seen_part_ids = HashSet::new();
    let mut cursor_row = 0_usize;
    let mut verified_parts = Vec::with_capacity(bundle.parts.len());
    let mut all_verified = true;
    let mut combined = Vec::new();
    let mut verified_parts_count = 0_usize;
    let mut cuda_verified_parts_count = 0_usize;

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
        if part.expected_bytes != slice_rows * BYTES_PER_ROW {
            return Err(format!(
                "Part '{}' expected_bytes {} disagrees with {} rows * 16 bytes.",
                part.part_id, part.expected_bytes, slice_rows
            ));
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
            let b64 = part.verified_bytes_base64.as_deref().ok_or_else(|| {
                format!(
                    "Verified part '{}' lacks verified_bytes_base64.",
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
                    || att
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

            let decoded = decode_base64(b64)?;
            if decoded.len() != part.expected_bytes || part.byte_length != Some(part.expected_bytes)
            {
                return Err(format!(
                    "Verified part '{}' byte length mismatch (expected {}, got {}).",
                    part.part_id,
                    part.expected_bytes,
                    decoded.len()
                ));
            }
            let actual_sha = sha256_hex(&decoded);
            if actual_sha != expected_sha {
                return Err(format!(
                    "Verified part '{}' SHA-256 mismatch (expected {expected_sha}, got {actual_sha}).",
                    part.part_id
                ));
            }

            // Bit-for-bit integer-significand IEEE-754 verification across every row in the slice.
            let mut early_outside = 0_usize;
            let mut late_outside = 0_usize;
            let mut lost_early = Vec::new();
            let mut lost_late = Vec::new();

            for (local_i, row_idx) in (part.start_row..part.end_row).enumerate() {
                let row = &study.rows[row_idx];
                let expected_row_bytes = exact_row_packed_ev(row.pair.frame_ev, row.pair.base_ev);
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

            combined.extend_from_slice(&decoded);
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
                accepted_device: Some(att.device.clone()),
                raw_bytes: Some(decoded),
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
                accepted_device: None,
                raw_bytes: None,
            });
        }
    }

    if cursor_row != total_rows {
        return Err(format!(
            "Parts cover {cursor_row} rows instead of all {total_rows} halide pairs."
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
        let actual_combined_sha = sha256_hex(&combined);
        if bundle.run.combined_byte_length != Some(combined.len()) {
            return Err(
                "run.combined_byte_length disagrees with concatenated verified bytes.".into(),
            );
        }
        if bundle.run.combined_sha256.as_deref() != Some(actual_combined_sha.as_str()) {
            return Err("run.combined_sha256 disagrees with concatenated verified bytes.".into());
        }
        Some(combined)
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
}
