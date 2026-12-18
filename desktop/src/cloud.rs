//! Live Cloud Durable Control Plane & Datacenter GPU dispatch client for Lupine Desktop 0.7.0.
//!
//! Uses Native Shell's cross-platform `fetch` (`nsh_core::prelude::fetch`) so the
//! exact same Rust verification & dispatch flow runs in Cloudflare WebAssembly
//! (`nsh-platform-web`, hitting same-origin `/api/cloud-durable`) and on native
//! Desktop when pointed at an operator proxy endpoint.

use crate::{
    durable::{
        self, ERROR_GEOMETRY_ENTRYPOINT, ERROR_GEOMETRY_TASK_ID, MLIP_REFUSAL_ENTRYPOINT,
        MLIP_REFUSAL_TASK_ID, SCIENTIFIC_BATCH_CATEGORY, SIM_BATCH_ENTRYPOINT, SIM_BATCH_TASK_ID,
        VerifiedDurableRun,
    },
    geometry::GeometryStudy,
};
use nsh_core::{
    platform::HttpCache,
    prelude::{HttpRequest, fetch},
};
use serde::Deserialize;
use sha2::{Digest, Sha256};

pub const DEFAULT_CLOUD_API_BASE: &str = "/api/cloud-durable";

const ERROR_GEOMETRY_165_CSV: &str = include_str!("../research/error_geometry_165.csv");
const MLIP_REFUSAL_36_CSV: &str = include_str!("../research/mlip_refusal_36.csv");
const RADIAL_DIMERS_8_CSV: &str = include_str!("../research/radial_dimers_8.csv");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloudGpuWorkload {
    ErrorGeometryAudit165,
    MlipRefusalAudit36,
    VelocityVerletDimers8,
}

impl CloudGpuWorkload {
    pub fn label(self) -> &'static str {
        match self {
            Self::ErrorGeometryAudit165 => "Error-geometry & Born audit (165 cells)",
            Self::MlipRefusalAudit36 => "MLIP refusal audit (36 supercells)",
            Self::VelocityVerletDimers8 => "Velocity-Verlet dynamics (8 dimers)",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct CloudRunListItem {
    pub run_id: String,
    pub task_id: String,
    pub status: String,
    pub completed_parts_count: usize,
    pub total_parts_count: usize,
    #[serde(default)]
    pub expected_runner_revision: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
}

pub fn filter_recent_simulator_runs(runs: &[CloudRunListItem]) -> Vec<CloudRunListItem> {
    runs.iter()
        .filter(|r| {
            r.task_id == crate::durable::SIMULATOR_COMPARISON_TASK_ID && r.status == "completed"
        })
        .take(6)
        .cloned()
        .collect()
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
    let url = format!("{base}?limit=25");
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

#[allow(clippy::too_many_arguments)]
async fn submit_csv_durable_batch(
    api_base: &str,
    run_prefix: &str,
    task_id: &str,
    entrypoint: &str,
    fixture_id: &str,
    csv_text: &str,
    total_rows: usize,
    num_parts: usize,
    transformation: &str,
    packing: &str,
    units: &str,
    precision: &str,
    unix_ms: u64,
) -> Result<String, String> {
    let base = normalize_base(api_base);
    let normalized_csv = csv_text.replace("\r\n", "\n");
    let input_sha = sha256_hex(normalized_csv.as_bytes());
    let run_id = format!("{run_prefix}-{unix_ms}");

    let num_parts = num_parts.clamp(1, total_rows.max(1)).min(4);
    let part_names = ["A", "B", "C", "D"];
    let mut parts_json = Vec::with_capacity(num_parts);
    for (idx, &part_name) in part_names.iter().enumerate().take(num_parts) {
        let start_row = (total_rows * idx) / num_parts;
        let end_row = (total_rows * (idx + 1)) / num_parts;
        parts_json.push(serde_json::json!({
            "part_id": part_name,
            "part_index": idx,
            "start_row": start_row,
            "end_row": end_row,
        }));
    }

    let payload = serde_json::json!({
        "run_id": run_id,
        "max_concurrent_claims": num_parts,
        "input_utf8": normalized_csv,
        "spec": {
            "task_id": task_id,
            "entrypoint": entrypoint,
            "category": SCIENTIFIC_BATCH_CATEGORY,
            "fixture_id": fixture_id,
            "source_commit": "desktop-v0.7.0",
            "input_sha256": input_sha,
            "transformation": transformation,
            "packing": packing,
            "units": units,
            "code_version": "lupine-v0.7.0-musl-cuda",
            "dependency_lock_sha256": "0000000000000000000000000000000000000000000000000000000000000301",
            "precision": precision,
            "split": format!("{num_parts}-parts"),
            "seed": 0,
            "parts": parts_json,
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

pub async fn submit_active_geometry_gpu_workload(
    api_base: &str,
    study: &GeometryStudy,
    unix_ms: u64,
) -> Result<String, String> {
    let canonical_csv = study.to_canonical_gpu_csv()?;
    let total_rows = study.total_cells;
    let num_parts = if total_rows >= 3 {
        3
    } else {
        total_rows.max(1)
    };
    let fixture_id = if study.is_bundled_165() {
        "cloud-desktop-v0.7.0-error-geometry-165-cells"
    } else {
        "cloud-desktop-v0.7.0-partner-lab-error-geometry"
    };
    submit_csv_durable_batch(
        api_base,
        "cloud-desktop-errgeom",
        ERROR_GEOMETRY_TASK_ID,
        ERROR_GEOMETRY_ENTRYPOINT,
        fixture_id,
        &canonical_csv,
        total_rows,
        num_parts,
        "cubic_voigt_finite_strain_t4_and_born_cone_eigen_gate_v1",
        "little endian <dddd (fp64_mae_gpa, fp32_t4_corruption_gpa, born_min_eigen_gpa, gated_eigen_err_norm_gpa), no header, CSV order",
        "GPa",
        "ieee754-binary64-rn",
        unix_ms,
    )
    .await
}

pub async fn submit_cloud_gpu_workload(
    api_base: &str,
    workload: CloudGpuWorkload,
    unix_ms: u64,
) -> Result<String, String> {
    let (
        run_prefix,
        task_id,
        entrypoint,
        fixture_id,
        csv_text,
        total_rows,
        num_parts,
        transformation,
        packing,
        units,
        precision,
    ) = match workload {
        CloudGpuWorkload::ErrorGeometryAudit165 => (
            "cloud-desktop-errgeom",
            ERROR_GEOMETRY_TASK_ID,
            ERROR_GEOMETRY_ENTRYPOINT,
            "cloud-desktop-v0.7.0-error-geometry-165-cells",
            ERROR_GEOMETRY_165_CSV,
            165_usize,
            3_usize,
            "cubic_voigt_finite_strain_t4_and_born_cone_eigen_gate_v1",
            "little endian <dddd (fp64_mae_gpa, fp32_t4_corruption_gpa, born_min_eigen_gpa, gated_eigen_err_norm_gpa), no header, CSV order",
            "GPa",
            "ieee754-binary64-rn",
        ),
        CloudGpuWorkload::MlipRefusalAudit36 => (
            "cloud-desktop-mlip",
            MLIP_REFUSAL_TASK_ID,
            MLIP_REFUSAL_ENTRYPOINT,
            "cloud-desktop-v0.7.0-heldout-36-supercells",
            MLIP_REFUSAL_36_CSV,
            36_usize,
            2_usize,
            "fp64_supercell_barrier_and_prewhitened_mahalanobis_refusal_v1",
            "little endian <dddd (certified_barrier_mev, mahalanobis_distance, fp32_readout_error_mev, refused_flag), no header, CSV order",
            "meV_and_whitened_sigma",
            "ieee754-binary64-rn",
        ),
        CloudGpuWorkload::VelocityVerletDimers8 => (
            "cloud-desktop-verlet",
            SIM_BATCH_TASK_ID,
            SIM_BATCH_ENTRYPOINT,
            "cloud-desktop-v0.7.0-verlet-8-dimers",
            RADIAL_DIMERS_8_CSV,
            8_usize,
            2_usize,
            "velocity_verlet_lennard_jones_radial_pair_v1",
            "little endian <dddd (final_r_angstrom, final_v_angstrom_per_fs, initial_energy_ev, energy_drift_ev), no header, CSV order",
            "eV_angstrom_fs",
            "ieee754-binary64",
        ),
    };

    submit_csv_durable_batch(
        api_base,
        run_prefix,
        task_id,
        entrypoint,
        fixture_id,
        csv_text,
        total_rows,
        num_parts,
        transformation,
        packing,
        units,
        precision,
        unix_ms,
    )
    .await
}
