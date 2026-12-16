//! Live Cloud Durable Control Plane & Datacenter GPU dispatch client for Lupine Desktop 0.3.0.
//!
//! Uses Native Shell's cross-platform `fetch` (`nsh_core::prelude::fetch`) so the
//! exact same Rust verification & dispatch flow runs in Cloudflare WebAssembly
//! (`nsh-platform-web`, hitting same-origin `/api/cloud-durable`) and on native
//! Desktop when pointed at an operator proxy endpoint.

use crate::durable::{
    self, MLIP_REFUSAL_ENTRYPOINT, MLIP_REFUSAL_TASK_ID, SCIENTIFIC_BATCH_CATEGORY,
    SIM_BATCH_ENTRYPOINT, SIM_BATCH_TASK_ID, VerifiedDurableRun,
};
use nsh_core::{
    platform::HttpCache,
    prelude::{HttpRequest, fetch},
};
use serde::Deserialize;
use sha2::{Digest, Sha256};

pub const DEFAULT_CLOUD_API_BASE: &str = "/api/cloud-durable";

const MLIP_REFUSAL_36_CSV: &str = include_str!("../research/mlip_refusal_36.csv");
const RADIAL_DIMERS_8_CSV: &str = include_str!("../research/radial_dimers_8.csv");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloudGpuWorkload {
    MlipRefusalAudit36,
    VelocityVerletDimers8,
}

impl CloudGpuWorkload {
    pub fn label(self) -> &'static str {
        match self {
            Self::MlipRefusalAudit36 => "MLIP refusal audit (36 supercells)",
            Self::VelocityVerletDimers8 => "Velocity-Verlet dynamics (8 dimers)",
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct CloudRunListItem {
    pub run_id: String,
    pub task_id: String,
    pub status: String,
    pub completed_parts_count: usize,
    pub total_parts_count: usize,
}

#[derive(Clone, Debug, Deserialize)]
struct CloudRunsListResponse {
    runs: Vec<CloudRunListItem>,
}

fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn normalize_base(base: &str) -> String {
    let trimmed = base.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        DEFAULT_CLOUD_API_BASE.to_owned()
    } else {
        trimmed.to_owned()
    }
}

pub async fn list_recent_runs(api_base: &str) -> Result<Vec<CloudRunListItem>, String> {
    let base = normalize_base(api_base);
    let url = format!("{base}?limit=10");
    let resp = fetch(HttpRequest::get(url).cache(HttpCache::NoCache)).await?;
    if !resp.ok() {
        return Err(format!(
            "Cloud control plane returned HTTP {}: {}",
            resp.status(),
            resp.text().trim()
        ));
    }
    let parsed: CloudRunsListResponse = serde_json::from_slice(&resp.body)
        .map_err(|e| format!("Invalid cloud run list JSON: {e}"))?;
    Ok(parsed.runs)
}

pub async fn fetch_and_verify_run(
    api_base: &str,
    run_id: &str,
) -> Result<VerifiedDurableRun, String> {
    let base = normalize_base(api_base);
    let url = format!("{base}/{run_id}/export");
    let resp = fetch(HttpRequest::get(url).cache(HttpCache::NoCache)).await?;
    if !resp.ok() {
        return Err(format!(
            "Cloud export for '{run_id}' returned HTTP {}: {}",
            resp.status(),
            resp.text().trim()
        ));
    }
    durable::replay(&resp.body)
}

pub async fn submit_cloud_gpu_workload(
    api_base: &str,
    workload: CloudGpuWorkload,
    unix_ms: u64,
) -> Result<String, String> {
    let base = normalize_base(api_base);
    let (
        run_prefix,
        task_id,
        entrypoint,
        fixture_id,
        csv_text,
        total_rows,
        transformation,
        packing,
        units,
        precision,
    ) = match workload {
        CloudGpuWorkload::MlipRefusalAudit36 => (
            "cloud-desktop-mlip",
            MLIP_REFUSAL_TASK_ID,
            MLIP_REFUSAL_ENTRYPOINT,
            "cloud-desktop-v0.3.0-heldout-36-supercells",
            MLIP_REFUSAL_36_CSV,
            36_usize,
            "fp64_supercell_barrier_and_prewhitened_mahalanobis_refusal_v1",
            "little endian <dddd (certified_barrier_mev, mahalanobis_distance, fp32_readout_error_mev, refused_flag), no header, CSV order",
            "meV_and_whitened_sigma",
            "ieee754-binary64-rn",
        ),
        CloudGpuWorkload::VelocityVerletDimers8 => (
            "cloud-desktop-verlet",
            SIM_BATCH_TASK_ID,
            SIM_BATCH_ENTRYPOINT,
            "cloud-desktop-v0.3.0-verlet-8-dimers",
            RADIAL_DIMERS_8_CSV,
            8_usize,
            "velocity_verlet_lennard_jones_radial_pair_v1",
            "little endian <dddd (final_r_angstrom, final_v_angstrom_per_fs, initial_energy_ev, energy_drift_ev), no header, CSV order",
            "eV_angstrom_fs",
            "ieee754-binary64",
        ),
    };

    let mid = total_rows / 2;
    let normalized_csv = csv_text.replace("\r\n", "\n");
    let input_sha = sha256_hex(normalized_csv.as_bytes());
    let run_id = format!("{run_prefix}-{unix_ms}");

    let payload = serde_json::json!({
        "run_id": run_id,
        "max_concurrent_claims": 2,
        "input_utf8": normalized_csv,
        "spec": {
            "task_id": task_id,
            "entrypoint": entrypoint,
            "category": SCIENTIFIC_BATCH_CATEGORY,
            "fixture_id": fixture_id,
            "source_commit": "desktop-v0.3.0",
            "input_sha256": input_sha,
            "transformation": transformation,
            "packing": packing,
            "units": units,
            "code_version": "lupine-v0.3.0-musl-cuda",
            "dependency_lock_sha256": "0000000000000000000000000000000000000000000000000000000000000300",
            "precision": precision,
            "split": "2-parts",
            "seed": 0,
            "parts": [
                { "part_id": "A", "part_index": 0, "start_row": 0, "end_row": mid },
                { "part_id": "B", "part_index": 1, "start_row": mid, "end_row": total_rows }
            ]
        }
    });

    let body = serde_json::to_vec(&payload).map_err(|e| format!("JSON encode error: {e}"))?;
    let resp = fetch(
        HttpRequest::post(base, body)
            .header("Content-Type", "application/json; charset=utf-8")
            .cache(HttpCache::NoCache),
    )
    .await?;
    if !resp.ok() {
        return Err(format!(
            "Cloud GPU run submission failed (HTTP {}): {}",
            resp.status(),
            resp.text().trim()
        ));
    }
    Ok(run_id)
}
