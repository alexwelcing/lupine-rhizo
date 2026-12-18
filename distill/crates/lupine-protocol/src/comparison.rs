//! Canonical `dev.lupine.simulator-comparison/v1` schema types, provenance enums, and validation.

use crate::codec::is_lower_hex64;
use crate::privacy::assert_no_raw_coordinates;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Canonical schema identifier for zero-coordinate dual-arm simulator comparison documents.
pub const SIMULATOR_COMPARISON_SCHEMA: &str = "dev.lupine.simulator-comparison/v1";

/// Maximum accepted JSON byte size (2 MiB) for a standalone simulator comparison document.
pub const SIMULATOR_COMPARISON_MAX_BYTES: usize = 2 * 1024 * 1024;

/// Provenance of the active (`WITH LUPINE`) simulator arm.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActiveArmProvenance {
    LiveCoupledSimulator,
    ReEvaluatedFp64Potential,
    CounterfactualKinematicProjection,
    NonePassiveAuditOnly,
}

/// Source of the out-of-distribution (`ood_score` / `CALM γ`) epistemic signal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OodSourceKind {
    NativeGraceCalm,
    PrewhitenedCalmSidecar,
    CorderoZblContactProxy,
}

/// Execution & formal verification provenance of the numeric kernel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PtxAttestationKind {
    VerifiedTensorleanPtx,
    UnverifiedDriverCubin,
    CpuIeee754Fp64,
}

/// Per-step physical & numerical audit invariants for one simulator arm.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SimulatorFrame {
    pub step: usize,
    pub sim_time_fs: f64,
    pub total_energy_ev: f64,
    pub delta_e_fp64_mev: f64,
    pub delta_e_fp32_mev: f64,
    pub t4_erasure_mev: f64,
    pub f_max_ev_per_a: f64,
    pub f_rms_ev_per_a: f64,
    pub work_defect_mev: f64,
    pub symplectic_drift_mev_per_atom: f64,
    pub r_min_a: f64,
    pub born_min_eigen_gpa: f64,
    pub ood_score: f64,
    pub structure_commitment_sha256: String,
    #[serde(default)]
    pub flags: Vec<String>,
    pub action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub virial_stress_margin_gpa: Option<f64>,
}

/// Audited active-guard intervention event along the active simulator arm.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SimulatorIntervention {
    pub step: usize,
    pub kind: String,
    pub taxonomy: String,
    pub trigger_summary: String,
    pub action_taken: String,
    pub metric_before: f64,
    pub metric_after: f64,
}

/// Complete trajectory summary and frame trace for one arm (`"passive"` or `"active"`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SimulatorArm {
    pub mode: String,
    pub precision_policy: String,
    pub converged_or_stable: bool,
    pub termination_reason: String,
    pub steps_executed: usize,
    pub wall_ms: f64,
    pub final_primary_metric: f64,
    pub peak_t4_step_erasure_mev: f64,
    pub t4_erased_step_count: usize,
    pub cumulative_work_defect_mev: f64,
    pub min_pair_distance_a: f64,
    pub born_min_eigen_gpa: f64,
    pub final_structure_commitment_sha256: String,
    pub frames: Vec<SimulatorFrame>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub interventions: Vec<SimulatorIntervention>,
}

/// Top-level comparative improvement metrics across passive vs. active runs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SimulatorSummary {
    pub primary_improvement_ratio: f64,
    pub primary_delta: f64,
    pub steps_saved: usize,
    pub interventions_count: usize,
    pub harmful_interventions: usize,
    pub t4_erasures_prevented: usize,
    pub work_defect_reduction_ratio: f64,
    pub headline: String,
}

/// Canonical `dev.lupine.simulator-comparison/v1` document.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SimulatorComparisonDoc {
    pub schema: String,
    pub comparison_id: String,
    pub simulator: String,
    pub simulator_version: String,
    pub problem_profile: String,
    pub problem_title: String,
    pub system_formula: String,
    pub atom_count: usize,
    pub model_label: String,
    pub second_opinion_label: String,
    pub hardware_label: String,
    pub raw_coordinates_retained_on_site: bool,
    pub initial_structure_commitment_sha256: String,
    pub primary_metric_key: String,
    pub primary_metric_label: String,
    pub primary_metric_unit: String,
    pub target_threshold: f64,
    pub lower_is_better: bool,
    pub passive_run: SimulatorArm,
    pub active_run: SimulatorArm,
    pub summary: SimulatorSummary,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paper_citation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paper_doi_or_arxiv: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scientific_summary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_arm_provenance: Option<ActiveArmProvenance>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ood_source: Option<OodSourceKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub virial_stress_margin_gpa: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ptx_attestation_kind: Option<PtxAttestationKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub executed_ptx_sha256: Option<String>,
}

/// Probe whether raw JSON bytes declare `schema == "dev.lupine.simulator-comparison/v1"`.
pub fn is_simulator_comparison_json(bytes: &[u8]) -> bool {
    #[derive(Deserialize)]
    struct Probe {
        schema: Option<String>,
    }
    serde_json::from_slice::<Probe>(bytes)
        .ok()
        .and_then(|p| p.schema)
        .is_some_and(|s| s == SIMULATOR_COMPARISON_SCHEMA)
}

fn validate_arm(
    arm: &SimulatorArm,
    expected_mode: &str,
    expected_init_sha: &str,
) -> Result<(), String> {
    if arm.mode != expected_mode {
        return Err(format!(
            "Expected simulator arm mode '{expected_mode}', found '{}'.",
            arm.mode
        ));
    }
    if arm.frames.len() < 2 {
        return Err(format!(
            "Simulator '{expected_mode}' trajectory must contain at least 2 frames."
        ));
    }
    if !arm.wall_ms.is_finite()
        || arm.wall_ms < 0.0
        || !arm.final_primary_metric.is_finite()
        || !arm.peak_t4_step_erasure_mev.is_finite()
        || arm.peak_t4_step_erasure_mev < 0.0
        || !arm.cumulative_work_defect_mev.is_finite()
        || arm.cumulative_work_defect_mev < 0.0
        || !arm.min_pair_distance_a.is_finite()
        || arm.min_pair_distance_a <= 0.0
        || !arm.born_min_eigen_gpa.is_finite()
        || !is_lower_hex64(&arm.final_structure_commitment_sha256)
    {
        return Err(format!(
            "Simulator '{expected_mode}' header contains non-finite or malformed summary values."
        ));
    }
    for (idx, f) in arm.frames.iter().enumerate() {
        if !f.sim_time_fs.is_finite()
            || !f.total_energy_ev.is_finite()
            || !f.delta_e_fp64_mev.is_finite()
            || !f.delta_e_fp32_mev.is_finite()
            || !f.t4_erasure_mev.is_finite()
            || f.t4_erasure_mev < 0.0
            || !f.f_max_ev_per_a.is_finite()
            || f.f_max_ev_per_a < 0.0
            || !f.f_rms_ev_per_a.is_finite()
            || f.f_rms_ev_per_a < 0.0
            || !f.work_defect_mev.is_finite()
            || !f.symplectic_drift_mev_per_atom.is_finite()
            || !f.r_min_a.is_finite()
            || f.r_min_a <= 0.0
            || !f.born_min_eigen_gpa.is_finite()
            || !f.ood_score.is_finite()
            || !is_lower_hex64(&f.structure_commitment_sha256)
        {
            return Err(format!(
                "Simulator '{expected_mode}' frame {idx} failed physical sanity or SHA-256 checks."
            ));
        }
        if f.virial_stress_margin_gpa.is_some_and(|m| !m.is_finite()) {
            return Err(format!(
                "Simulator '{expected_mode}' frame {idx} has non-finite virial_stress_margin_gpa."
            ));
        }
        if idx == 0 && f.structure_commitment_sha256 != expected_init_sha {
            return Err(format!(
                "Initial frame SHA-256 commitment in '{expected_mode}' disagrees with initial_structure_commitment_sha256."
            ));
        }
        if idx > 0 && f.step < arm.frames[idx - 1].step {
            return Err(format!(
                "Simulator '{expected_mode}' frame steps are not monotonic at index {idx}."
            ));
        }
    }
    for (idx, iv) in arm.interventions.iter().enumerate() {
        if !iv.metric_before.is_finite() || !iv.metric_after.is_finite() {
            return Err(format!(
                "Simulator '{expected_mode}' intervention {idx} contains non-finite metrics."
            ));
        }
    }
    Ok(())
}

/// Validate a deserialized [`SimulatorComparisonDoc`] against physical, SHA-256,
/// provenance, and zero-coordinate privacy invariants.
pub fn validate_simulator_comparison_doc(doc: &SimulatorComparisonDoc) -> Result<(), String> {
    if doc.schema != SIMULATOR_COMPARISON_SCHEMA {
        return Err(format!(
            "Unsupported simulator comparison schema '{}'.",
            doc.schema
        ));
    }
    if !doc.raw_coordinates_retained_on_site {
        return Err(
            "Simulator comparison must certify raw_coordinates_retained_on_site = true.".into(),
        );
    }
    if doc.comparison_id.trim().is_empty()
        || doc.simulator.trim().is_empty()
        || doc.atom_count == 0
        || !doc.target_threshold.is_finite()
        || !is_lower_hex64(&doc.initial_structure_commitment_sha256)
    {
        return Err(
            "Simulator comparison metadata or initial SHA-256 commitment is invalid.".into(),
        );
    }

    validate_arm(
        &doc.passive_run,
        "passive",
        &doc.initial_structure_commitment_sha256,
    )?;
    validate_arm(
        &doc.active_run,
        "active",
        &doc.initial_structure_commitment_sha256,
    )?;

    if !doc.summary.primary_improvement_ratio.is_finite()
        || doc.summary.primary_improvement_ratio <= 0.0
        || !doc.summary.primary_delta.is_finite()
        || !doc.summary.work_defect_reduction_ratio.is_finite()
        || doc.summary.work_defect_reduction_ratio <= 0.0
        || doc.summary.interventions_count != doc.active_run.interventions.len()
    {
        return Err("Simulator comparison summary disagrees with active interventions.".into());
    }

    if doc.virial_stress_margin_gpa.is_some_and(|m| !m.is_finite()) {
        return Err("Simulator comparison virial_stress_margin_gpa must be finite.".into());
    }
    if doc
        .executed_ptx_sha256
        .as_deref()
        .is_some_and(|ptx_sha| !is_lower_hex64(ptx_sha))
    {
        return Err(
            "Simulator comparison executed_ptx_sha256 must be 64-char lowercase hex.".into(),
        );
    }

    let as_val = serde_json::to_value(doc)
        .map_err(|e| format!("Failed to serialize simulator comparison for privacy audit: {e}"))?;
    assert_no_raw_coordinates(&as_val, "$")?;
    Ok(())
}

/// Parse raw JSON bytes, enforce [`assert_no_raw_coordinates`] on the untyped JSON tree
/// before field projection, deserialize [`SimulatorComparisonDoc`], and validate all invariants.
pub fn parse_and_validate_simulator_comparison_json(
    bytes: &[u8],
) -> Result<SimulatorComparisonDoc, String> {
    if bytes.is_empty() || bytes.len() > SIMULATOR_COMPARISON_MAX_BYTES {
        return Err("Simulator comparison document must be non-empty and at most 2 MiB.".into());
    }
    let raw_val: Value = serde_json::from_slice(bytes)
        .map_err(|e| format!("Invalid simulator comparison JSON: {e}"))?;
    assert_no_raw_coordinates(&raw_val, "$")?;
    let doc: SimulatorComparisonDoc = serde_json::from_value(raw_val)
        .map_err(|e| format!("Malformed simulator comparison schema: {e}"))?;
    validate_simulator_comparison_doc(&doc)?;
    Ok(doc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provenance_and_attestation_enums_serialize_as_snake_case() {
        assert_eq!(
            serde_json::to_string(&ActiveArmProvenance::LiveCoupledSimulator).unwrap(),
            "\"live_coupled_simulator\""
        );
        assert_eq!(
            serde_json::to_string(&ActiveArmProvenance::ReEvaluatedFp64Potential).unwrap(),
            "\"re_evaluated_fp64_potential\""
        );
        assert_eq!(
            serde_json::to_string(&ActiveArmProvenance::CounterfactualKinematicProjection).unwrap(),
            "\"counterfactual_kinematic_projection\""
        );
        assert_eq!(
            serde_json::to_string(&ActiveArmProvenance::NonePassiveAuditOnly).unwrap(),
            "\"none_passive_audit_only\""
        );

        assert_eq!(
            serde_json::to_string(&OodSourceKind::NativeGraceCalm).unwrap(),
            "\"native_grace_calm\""
        );
        assert_eq!(
            serde_json::to_string(&OodSourceKind::PrewhitenedCalmSidecar).unwrap(),
            "\"prewhitened_calm_sidecar\""
        );
        assert_eq!(
            serde_json::to_string(&OodSourceKind::CorderoZblContactProxy).unwrap(),
            "\"cordero_zbl_contact_proxy\""
        );

        assert_eq!(
            serde_json::to_string(&PtxAttestationKind::VerifiedTensorleanPtx).unwrap(),
            "\"verified_tensorlean_ptx\""
        );
        assert_eq!(
            serde_json::to_string(&PtxAttestationKind::UnverifiedDriverCubin).unwrap(),
            "\"unverified_driver_cubin\""
        );
        assert_eq!(
            serde_json::to_string(&PtxAttestationKind::CpuIeee754Fp64).unwrap(),
            "\"cpu_ieee754_fp64\""
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn all_research_simulator_comparison_json_files_parse_and_validate() {
        use std::fs;
        use std::path::Path;

        let research_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../desktop/research");
        let mut count = 0_usize;
        for entry in fs::read_dir(&research_dir).expect("read desktop/research") {
            let entry = entry.expect("dir entry");
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("json") {
                continue;
            }
            let bytes = fs::read(&path).expect("read json");
            if !is_simulator_comparison_json(&bytes) {
                continue;
            }
            let mut doc = parse_and_validate_simulator_comparison_json(&bytes)
                .unwrap_or_else(|e| panic!("failed validating {:?}: {e}", path.file_name()));
            // Verify optional v2 provenance & attestation fields round-trip cleanly
            doc.active_arm_provenance = Some(ActiveArmProvenance::LiveCoupledSimulator);
            doc.ood_source = Some(OodSourceKind::PrewhitenedCalmSidecar);
            doc.virial_stress_margin_gpa = Some(38.25);
            doc.ptx_attestation_kind = Some(PtxAttestationKind::VerifiedTensorleanPtx);
            doc.executed_ptx_sha256 =
                Some("f194ae8e881c5a944d61a2369b9467b92f74293a7e0e83571a9284efac660a0b".into());
            doc.active_run.frames[0].virial_stress_margin_gpa = Some(41.5);
            let encoded = serde_json::to_vec(&doc).expect("re-encode");
            let decoded = parse_and_validate_simulator_comparison_json(&encoded)
                .expect("re-validate with optional v2 fields");
            assert_eq!(decoded, doc);
            count += 1;
        }
        assert!(
            count >= 8,
            "expected >= 8 simulator comparison JSON fixtures, got {count}"
        );
    }
}
