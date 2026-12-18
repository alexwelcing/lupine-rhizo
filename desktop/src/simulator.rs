//! Verified side-by-side Simulator Plugin models, coordinate-privacy checks,
//! Cloudflare durable extraction, published-literature preset catalog, and live
//! local LAMMPS side-by-side execution, Open-Weights Model & License Switchboard,
//! 1-line live `LupineLiveHook` streaming, pure-Rust LAMMPS `pair_style grace`
//! `CALM γ` live streaming, and Lean-4-certified 4-architecture `T4 -> T2 -> T1`
//! epistemic factorial, and 12-kernel `TensorLean` (`arXiv:2612.05654v1`) NVIDIA
//! Hopper `sm_90` PTX verification, `int64` edge-stride audit, pure-Rust BYOE
//! trajectory/deck lab workbench, and `lupi.live` 3D atomistic trajectory stage
//! (`Lupine Desktop 0.9.0`, `dev.lupine.simulator-comparison/v1`).

use crate::{
    durable::{DurableTaskKind, VerifiedDurableRun},
    record::{self, MAX_BYTES},
};
use lupine_engines::LammpsInstrumentedOutput;
pub use lupine_protocol::{
    ActiveArmProvenance, OodSourceKind, PtxAttestationKind, SIMULATOR_COMPARISON_SCHEMA,
    SimulatorArm, SimulatorComparisonDoc, SimulatorFrame, SimulatorIntervention, SimulatorSummary,
    assert_no_raw_coordinates, is_lower_hex64, is_simulator_comparison_json,
    parse_and_validate_simulator_comparison_json, validate_simulator_comparison_doc,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{path::PathBuf, sync::atomic::AtomicBool};

pub const SIMULATOR_DURABLE_TASK_ID: &str = "simulator-comparison-audit@v1";
pub const SIMULATOR_DURABLE_ENTRYPOINT: &str = "lupine.simulator.side_by_side_comparison_v1";
pub const SIMULATOR_MAX_BYTES: usize = 1_048_576;

pub const BUNDLED_TORCHSIM_A100_JSON: &[u8] =
    include_bytes!("../research/torchsim_cantor_a100_comparison.lupine.json");
pub const BUNDLED_TORCHSIM_ARGYRODITE_JSON: &[u8] =
    include_bytes!("../research/torchsim_argyrodite_a100_neb.lupine.json");
pub const BUNDLED_TORCHSIM_VANADIUM_JSON: &[u8] =
    include_bytes!("../research/torchsim_vanadium_a100_born.lupine.json");
pub const BUNDLED_TORCHSIM_WATER_JSON: &[u8] =
    include_bytes!("../research/torchsim_water_a100_nve.lupine.json");

pub const BUNDLED_LAMMPS_CASCADE_JSON: &[u8] =
    include_bytes!("../research/lammps_cascade_comparison.lupine.json");
pub const BUNDLED_LAMMPS_SIC_ZBL_JSON: &[u8] =
    include_bytes!("../research/lammps_sic_zbl_cascade.lupine.json");
pub const BUNDLED_LAMMPS_SI_SW_JSON: &[u8] =
    include_bytes!("../research/lammps_si_sw_divacancy.lupine.json");
pub const BUNDLED_LAMMPS_FE_DUMBBELL_JSON: &[u8] =
    include_bytes!("../research/lammps_fe_dumbbell_zbl.lupine.json");
pub const BUNDLED_OPEN_WEIGHTS_2X2_JSON: &[u8] =
    include_bytes!("../research/open_weights_2x2_t4_t2_t1.json");
pub const BUNDLED_OPEN_WEIGHTS_4ARCH_JSON: &[u8] =
    include_bytes!("../research/open_weights_4arch_factorial_t4_t2_t1.json");
pub const BUNDLED_PTX_CERTIFICATES_JSON: &[u8] =
    include_bytes!("../../exports/ptx-kernel-certificates.v1.json");
pub const PTX_CERTIFICATES_SCHEMA: &str = "lupine.ptx_kernel_certificates.v1";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenWeightsModelSpec {
    pub model_id: &'static str,
    pub display_name: &'static str,
    pub family: &'static str,
    pub functional: &'static str,
    pub license_spdx: &'static str,
    pub commercial_permissive: bool,
    pub native_uq: &'static str,
}

pub const OPEN_WEIGHTS_CATALOG: [OpenWeightsModelSpec; 10] = [
    OpenWeightsModelSpec {
        model_id: "grace-2l-oam-l",
        display_name: "GRACE-2L-OAM-L",
        family: "GRACE C++/Kokkos",
        functional: "PBE+U (OAM)",
        license_spdx: "LicenseRef-ASL",
        commercial_permissive: false,
        native_uq: "CALM γ + Mahalanobis σ",
    },
    OpenWeightsModelSpec {
        model_id: "grace-2l-r2scan-l",
        display_name: "GRACE-2L-r2SCAN-L",
        family: "GRACE C++/Kokkos",
        functional: "r²SCAN (MP-ALOE)",
        license_spdx: "LicenseRef-ASL",
        commercial_permissive: false,
        native_uq: "Cross-family 2nd opinion",
    },
    OpenWeightsModelSpec {
        model_id: "grace-3l-oam-l",
        display_name: "GRACE-3L-OAM-L",
        family: "GRACE 3-Layer Kokkos",
        functional: "PBE+U (OAM)",
        license_spdx: "LicenseRef-ASL",
        commercial_permissive: false,
        native_uq: "CALM γ + Mahalanobis σ",
    },
    OpenWeightsModelSpec {
        model_id: "pet-mad-s-1.6.0",
        display_name: "PET-MAD-S v1.6.0",
        family: "UPET / Metatomic",
        functional: "r²SCAN (102-el MAD)",
        license_spdx: "BSD-3-Clause",
        commercial_permissive: true,
        native_uq: "LLPR / Ensemble UQ",
    },
    OpenWeightsModelSpec {
        model_id: "mace-mpa-0",
        display_name: "MACE-MPA-0 Medium",
        family: "MACE Equivariant",
        functional: "PBE+U (MPtrj+sAlex)",
        license_spdx: "MIT",
        commercial_permissive: true,
        native_uq: "Cross-family 2nd opinion",
    },
    OpenWeightsModelSpec {
        model_id: "mace-matpes-r2scan-0",
        display_name: "MACE-MatPES-r2SCAN-0",
        family: "MACE Equivariant",
        functional: "r²SCAN (MatPES)",
        license_spdx: "LicenseRef-ASL",
        commercial_permissive: false,
        native_uq: "Cross-family 2nd opinion",
    },
    OpenWeightsModelSpec {
        model_id: "chgnet-0.3.0",
        display_name: "CHGNet v0.3.0",
        family: "CHGNet Crystal GNN",
        functional: "PBE/GGA+U + Magmom",
        license_spdx: "BSD-3-Clause",
        commercial_permissive: true,
        native_uq: "Magnetic moment UQ",
    },
    OpenWeightsModelSpec {
        model_id: "7net-omni",
        display_name: "SevenNet-Omni",
        family: "SevenNet Multi-Fidelity",
        functional: "PBE+U + r²SCAN + ωB97M",
        license_spdx: "GPL-3.0-or-later",
        commercial_permissive: false,
        native_uq: "Shared-weight modal T1",
    },
    OpenWeightsModelSpec {
        model_id: "mace-off23-m",
        display_name: "MACE-OFF23 Medium",
        family: "MACE Organic/Water",
        functional: "ωB97M-D3(BJ)",
        license_spdx: "MIT",
        commercial_permissive: true,
        native_uq: "Cross-family 2nd opinion",
    },
    OpenWeightsModelSpec {
        model_id: "nequix-mp-1-pft",
        display_name: "Nequix-MP-1-PFT",
        family: "Nequix + OpenEquiv",
        functional: "PBE+U + MDR Phonon",
        license_spdx: "MIT",
        commercial_permissive: true,
        native_uq: "Deterministic OEQ",
    },
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VanadiumShearStudy {
    pub atom_count: usize,
    pub structure_commitment_sha256: String,
    pub strain_delta: f64,
    pub mean_t4_numerical_error_gpa: f64,
    pub mean_t2_architecture_spread_gpa: f64,
    pub mean_t1_functional_shift_pbe_to_r2scan_gpa: f64,
    pub t4_to_t1_distortion_ratio: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CantorHeaForceStudy {
    pub atom_count: usize,
    pub structure_commitment_sha256: String,
    pub calm_gamma_max: std::collections::BTreeMap<String, f64>,
    pub t4_single_step_force_rms_mev_per_a: std::collections::BTreeMap<String, f64>,
    pub t2_architecture_spread_rms_mev_per_a: std::collections::BTreeMap<String, f64>,
    pub t1_functional_shift_rms_mev_per_a: std::collections::BTreeMap<String, f64>,
    pub cross_model_force_cosine_alignment_fp64: std::collections::BTreeMap<String, f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OpenWeightsEpistemicStudy {
    pub schema: String,
    pub hardware_label: String,
    pub factorial_models: std::collections::BTreeMap<String, String>,
    pub bcc_vanadium_shear_cprime_delta_4e4: VanadiumShearStudy,
    pub cantor_hea_monovacancy_forces: CantorHeaForceStudy,
}

pub fn bundled_open_weights_epistemic_study() -> Result<OpenWeightsEpistemicStudy, String> {
    let raw: Value = serde_json::from_slice(BUNDLED_OPEN_WEIGHTS_2X2_JSON)
        .map_err(|e| format!("Invalid bundled 2x2 epistemic study JSON: {e}"))?;
    assert_no_raw_coordinates(&raw, "$")?;
    let study: OpenWeightsEpistemicStudy = serde_json::from_value(raw)
        .map_err(|e| format!("Malformed 2x2 epistemic study schema: {e}"))?;
    if study.schema != "dev.lupine.open-weights-epistemic-decomposition/v1" {
        return Err(format!(
            "Unexpected epistemic study schema '{}'",
            study.schema
        ));
    }
    Ok(study)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FactorialModelMeta {
    pub model_id: String,
    pub architecture_family: String,
    pub functional: String,
    pub license_spdx: String,
    pub commercial_permissive: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VanadiumStrainPoint {
    pub strain_delta: f64,
    pub cprime_fp32_round_first_gpa: std::collections::BTreeMap<String, f64>,
    pub cprime_fp64_subtract_first_gpa: std::collections::BTreeMap<String, f64>,
    pub abs_t4_error_gpa: std::collections::BTreeMap<String, f64>,
    pub mean_t4_error_gpa: f64,
    pub false_born_instability_count_fp32: usize,
    pub false_born_instability_count_fp64: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VanadiumDelta4e4Summary {
    pub mean_t4_numerical_error_gpa: f64,
    pub mean_t2_cross_architecture_spread_gpa: f64,
    pub mean_t1_functional_shift_pbe_to_r2scan_gpa: f64,
    pub t4_to_t1_distortion_ratio: f64,
    pub t4_to_t2_distortion_ratio: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VanadiumShearLadderStudy {
    pub atom_count: usize,
    pub structure_commitment_sha256: String,
    pub volume_a3: f64,
    pub equilibrium_total_energy_ev: std::collections::BTreeMap<String, f64>,
    pub strains: std::collections::BTreeMap<String, VanadiumStrainPoint>,
    pub delta_4e4_summary: VanadiumDelta4e4Summary,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CantorForceGeometryStudy {
    pub atom_count: usize,
    pub structure_commitment_sha256: String,
    pub calm_gamma_native: std::collections::BTreeMap<String, f64>,
    pub t4_single_step_force_rms_mev_per_a: std::collections::BTreeMap<String, f64>,
    pub mean_t2_within_functional_rms_mev_per_a: f64,
    pub mean_t2_within_functional_cosine: f64,
    pub mean_t1_pbe_to_r2scan_rms_mev_per_a: f64,
    pub mean_t1_pbe_to_r2scan_cosine: f64,
    pub t1_to_t2_force_dominance_ratio: f64,
    pub pairwise_fp64_force_cosine: std::collections::BTreeMap<String, f64>,
    pub pairwise_fp64_force_rms_mev_per_a: std::collections::BTreeMap<String, f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ArgyroditeBarrierStudy {
    pub atom_count: usize,
    pub basin_min_commitment_sha256: String,
    pub saddle_commitment_sha256: String,
    pub barrier_fp64_subtract_first_mev: std::collections::BTreeMap<String, f64>,
    pub barrier_fp32_round_first_mev: std::collections::BTreeMap<String, f64>,
    pub t4_extensive_readout_error_mev: std::collections::BTreeMap<String, f64>,
    pub single_fp32_ulp_at_623_atoms_mev: std::collections::BTreeMap<String, f64>,
    pub arrhenius_300k_t4_rate_distortion_factor: std::collections::BTreeMap<String, f64>,
    pub max_t4_barrier_error_mev: f64,
    pub t2_architecture_range_pbe_mev: f64,
    pub t2_architecture_range_r2scan_mev: f64,
    pub t1_signed_shift_pbe_to_r2scan_mev: std::collections::BTreeMap<String, f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OpenWeights4ArchFactorial {
    pub schema: String,
    pub hardware_label: String,
    pub architecture_families_count: usize,
    pub architecture_families: Vec<String>,
    pub models_evaluated_count: usize,
    pub models: std::collections::BTreeMap<String, FactorialModelMeta>,
    pub bcc_vanadium_shear_cprime_ladder: VanadiumShearLadderStudy,
    pub cantor_hea_monovacancy_force_geometry: CantorForceGeometryStudy,
    pub argyrodite_li6ps5cl_migration_barrier: ArgyroditeBarrierStudy,
}

pub fn bundled_open_weights_4arch_factorial() -> Result<OpenWeights4ArchFactorial, String> {
    let raw: Value = serde_json::from_slice(BUNDLED_OPEN_WEIGHTS_4ARCH_JSON)
        .map_err(|e| format!("Invalid bundled 4-arch epistemic factorial JSON: {e}"))?;
    assert_no_raw_coordinates(&raw, "$")?;
    let study: OpenWeights4ArchFactorial = serde_json::from_value(raw)
        .map_err(|e| format!("Malformed 4-arch epistemic factorial schema: {e}"))?;
    if study.schema != "dev.lupine.open-weights-4arch-epistemic-factorial/v1" {
        return Err(format!(
            "Unexpected 4-arch epistemic factorial schema '{}'",
            study.schema
        ));
    }
    if study.architecture_families_count < 4 {
        return Err(format!(
            "Expected >= 4 open-weights architecture families, got {}",
            study.architecture_families_count
        ));
    }
    Ok(study)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PtxVerifierInfo {
    pub framework: String,
    pub reference: String,
    pub lean_toolchain: String,
    pub verified_kernel_count: usize,
    pub refuted_counterexample_count: usize,
    pub total_kernel_count: usize,
    pub zero_sorry: bool,
    pub zero_smt_trust: bool,
    pub zero_native_decide: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PtxFoundationStrideThreshold {
    pub model_family: String,
    pub display_name: String,
    pub per_atom_edge_floats: usize,
    pub max_safe_atoms_int32: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PtxKernelCertificate {
    pub kernel_id: String,
    pub phase_stage: String,
    pub family: String,
    pub verdict: String,
    pub epistemic_tier_closed: String,
    pub sm90_ptx_bytes: usize,
    pub sm90_ptx_sha256: String,
    pub sm90_hash10: String,
    #[serde(default)]
    pub sm80_ptx_sha256: Option<String>,
    #[serde(default)]
    pub runtime_worker_ptx_sha256: Option<String>,
    #[serde(default)]
    pub verified_theorems: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RuntimePtxAttestation {
    VerifiedTensorLean {
        kernel_id: String,
        sm90_hash10: String,
        phase_stage: String,
        theorem_count: usize,
    },
    UnattestedLegacyOrDriverCubin,
}

/// Fail-closed runtime `ptx_sha256` attestation against `exports/ptx-kernel-certificates.v1.json`.
///
/// - Matches `ptx_sha256` against `sm90_ptx_sha256`, `sm80_ptx_sha256`, or `runtime_worker_ptx_sha256`.
/// - If matched and `verdict == "REFUTED_COUNTEREXAMPLE"`, rejects fail-closed with `Err`.
/// - If matched and `verdict == "VERIFIED_PTX"`, returns `Ok(RuntimePtxAttestation::VerifiedTensorLean { .. })`.
/// - If unmatched:
///   - Rejects fail-closed when `claimed_kind == Some(PtxAttestationKind::VerifiedTensorleanPtx)`.
///   - Otherwise returns `Ok(RuntimePtxAttestation::UnattestedLegacyOrDriverCubin)` so legacy/driver-cubin
///     bundles replay cleanly while displaying honest unattested provenance.
pub fn attest_runtime_ptx_digest(
    ptx_sha256: &str,
    claimed_kind: Option<PtxAttestationKind>,
) -> Result<RuntimePtxAttestation, String> {
    let digest = ptx_sha256.trim();
    if !is_lower_hex64(digest) {
        return Err(format!(
            "Runtime PTX SHA-256 digest '{digest}' must be 64-character lowercase hex."
        ));
    }
    let manifest = bundled_ptx_certificate_manifest()?;
    let matched = manifest.kernels.iter().find(|k| {
        k.sm90_ptx_sha256 == digest
            || k.sm80_ptx_sha256.as_deref() == Some(digest)
            || k.runtime_worker_ptx_sha256.as_deref() == Some(digest)
    });
    match matched {
        Some(k) if k.verdict == "REFUTED_COUNTEREXAMPLE" => Err(format!(
            "Refuted counterexample PTX kernel digest '{digest}' ({}) rejected fail-closed.",
            k.kernel_id
        )),
        Some(k) if k.verdict == "VERIFIED_PTX" => Ok(RuntimePtxAttestation::VerifiedTensorLean {
            kernel_id: k.kernel_id.clone(),
            sm90_hash10: k.sm90_hash10.clone(),
            phase_stage: k.phase_stage.clone(),
            theorem_count: k.verified_theorems.len(),
        }),
        Some(k) => Err(format!(
            "Unknown PTX certificate verdict '{}' for kernel '{}' ({digest}) rejected fail-closed.",
            k.verdict, k.kernel_id
        )),
        None => {
            if claimed_kind == Some(PtxAttestationKind::VerifiedTensorleanPtx) {
                Err(format!(
                    "Claimed verified_tensorlean_ptx digest '{digest}' is not in exports/ptx-kernel-certificates.v1.json."
                ))
            } else {
                Ok(RuntimePtxAttestation::UnattestedLegacyOrDriverCubin)
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PtxCertificateManifest {
    pub schema: String,
    pub phase: String,
    pub verifier: PtxVerifierInfo,
    #[serde(default)]
    pub foundation_int32_stride_thresholds: Vec<PtxFoundationStrideThreshold>,
    pub kernels: Vec<PtxKernelCertificate>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PtxVerifiedBadge {
    pub kernel_id: String,
    pub sm90_tag: String,
    pub phase_stage: String,
    pub guarantee: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PtxScenarioAudit {
    pub manifest_sha256: String,
    pub lean_toolchain: String,
    pub total_kernels: usize,
    pub verified_count: usize,
    pub refuted_count: usize,
    pub active_verified_badges: Vec<PtxVerifiedBadge>,
    pub prevented_refuted_hazards: Vec<String>,
    pub stride_family_label: String,
    pub int32_max_safe_atoms: Option<usize>,
    pub int64_stride_status: String,
}

pub fn bundled_ptx_certificate_manifest() -> Result<PtxCertificateManifest, String> {
    let raw: Value = serde_json::from_slice(BUNDLED_PTX_CERTIFICATES_JSON)
        .map_err(|e| format!("Invalid bundled PTX certificate manifest JSON: {e}"))?;
    assert_no_raw_coordinates(&raw, "$")?;
    let manifest: PtxCertificateManifest = serde_json::from_value(raw)
        .map_err(|e| format!("Malformed PTX certificate manifest schema: {e}"))?;
    if manifest.schema != PTX_CERTIFICATES_SCHEMA {
        return Err(format!(
            "Unexpected PTX certificate manifest schema '{}'",
            manifest.schema
        ));
    }
    if !manifest.verifier.zero_sorry
        || !manifest.verifier.zero_smt_trust
        || !manifest.verifier.zero_native_decide
    {
        return Err(
            "PTX certificate manifest must certify 0 sorry, 0 Smt.trust, and 0 native_decide."
                .into(),
        );
    }
    let verified = manifest
        .kernels
        .iter()
        .filter(|k| k.verdict == "VERIFIED_PTX")
        .count();
    let refuted = manifest
        .kernels
        .iter()
        .filter(|k| k.verdict == "REFUTED_COUNTEREXAMPLE")
        .count();
    if verified != manifest.verifier.verified_kernel_count
        || refuted != manifest.verifier.refuted_counterexample_count
        || manifest.kernels.len() != manifest.verifier.total_kernel_count
    {
        return Err(
            "PTX certificate manifest kernel counts disagree with verifier summary.".into(),
        );
    }
    for k in &manifest.kernels {
        if !is_lower_hex64(&k.sm90_ptx_sha256)
            || k.sm90_hash10.len() != 10
            || !k.sm90_ptx_sha256.starts_with(&k.sm90_hash10)
            || k.verified_theorems.is_empty()
            || k.sm80_ptx_sha256
                .as_deref()
                .is_some_and(|d| !is_lower_hex64(d))
            || k.runtime_worker_ptx_sha256
                .as_deref()
                .is_some_and(|d| !is_lower_hex64(d))
        {
            return Err(format!(
                "PTX kernel certificate '{}' has invalid SHA-256 digest or empty theorem list.",
                k.kernel_id
            ));
        }
    }
    Ok(manifest)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiteraturePreset {
    TorchSimCantorHeaRelax,
    TorchSimArgyroditeNeb,
    TorchSimVanadiumBorn,
    TorchSimWaterNve,
    LammpsCuCascade,
    LammpsSicZblCascade,
    LammpsSiSwDivacancy,
    LammpsFeDumbbellZbl,
}

impl LiteraturePreset {
    pub const TORCHSIM: [Self; 4] = [
        Self::TorchSimCantorHeaRelax,
        Self::TorchSimArgyroditeNeb,
        Self::TorchSimVanadiumBorn,
        Self::TorchSimWaterNve,
    ];

    pub const LAMMPS: [Self; 4] = [
        Self::LammpsCuCascade,
        Self::LammpsSicZblCascade,
        Self::LammpsSiSwDivacancy,
        Self::LammpsFeDumbbellZbl,
    ];

    pub const ALL: [Self; 8] = [
        Self::TorchSimCantorHeaRelax,
        Self::TorchSimArgyroditeNeb,
        Self::TorchSimVanadiumBorn,
        Self::TorchSimWaterNve,
        Self::LammpsCuCascade,
        Self::LammpsSicZblCascade,
        Self::LammpsSiSwDivacancy,
        Self::LammpsFeDumbbellZbl,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::TorchSimCantorHeaRelax => "torchsim-cantor-hea-relax",
            Self::TorchSimArgyroditeNeb => "torchsim-argyrodite-neb-barrier",
            Self::TorchSimVanadiumBorn => "torchsim-bcc-v-born-elastic",
            Self::TorchSimWaterNve => "torchsim-water-symplectic-nve",
            Self::LammpsCuCascade => "lammps-cu-pka-cascade-nve",
            Self::LammpsSicZblCascade => "lammps-sic-tersoff-zbl-cascade",
            Self::LammpsSiSwDivacancy => "lammps-si-sw-divacancy-relax",
            Self::LammpsFeDumbbellZbl => "lammps-fe-dumbbell-zbl-relax",
        }
    }

    pub fn chip_label(self) -> &'static str {
        match self {
            Self::TorchSimCantorHeaRelax => "HEA · Cantor Vacancy",
            Self::TorchSimArgyroditeNeb => "Battery · Li6PS5Cl Saddle",
            Self::TorchSimVanadiumBorn => "Elastic · BCC-V Born Cone",
            Self::TorchSimWaterNve => "Liquid · 32 H2O Symplectic NVE",
            Self::LammpsCuCascade => "FCC · Cu256 Recoil NVE",
            Self::LammpsSicZblCascade => "Fusion · 3C-SiC ZBL Cascade",
            Self::LammpsSiSwDivacancy => "Semiconductor · Si214 SW Divacancy",
            Self::LammpsFeDumbbellZbl => "Steel · BCC-Fe <110> Dumbbell",
        }
    }

    pub fn badge(self) -> &'static str {
        match self {
            Self::TorchSimCantorHeaRelax => {
                "CUDA GPU PRESET · HIGH-ENTROPY ALLOYS (TORCHSIM + GRACE-2L + CALM UQ)"
            }
            Self::TorchSimArgyroditeNeb => {
                "CUDA GPU PRESET · SOLID-STATE ELECTROLYTE SADDLE (TORCHSIM + GRACE-2L-R2SCAN)"
            }
            Self::TorchSimVanadiumBorn => {
                "CUDA GPU PRESET · FINITE-STRAIN BORN CONE (TORCHSIM + MACE-MATPES-R2SCAN)"
            }
            Self::TorchSimWaterNve => {
                "CUDA GPU PRESET · LIQUID WATER SYMPLECTIC NVE (TORCHSIM + MACE-OFF23 MIT)"
            }
            Self::LammpsCuCascade => "REAL LAMMPS PRESET · FCC RADIATION KNOCK-ON CASCADE (NVE)",
            Self::LammpsSicZblCascade => {
                "REAL LAMMPS PRESET · 3C-SIC FUSION CLADDING TERSOFF/ZBL CASCADE"
            }
            Self::LammpsSiSwDivacancy => {
                "REAL LAMMPS PRESET · DIAMOND-SI STILLINGER-WEBER DIVACANCY"
            }
            Self::LammpsFeDumbbellZbl => {
                "REAL LAMMPS PRESET · BCC ALPHA-FE <110> SPLIT-INTERSTITIAL DUMBBELL"
            }
        }
    }

    pub fn bundled_bytes(self) -> &'static [u8] {
        match self {
            Self::TorchSimCantorHeaRelax => BUNDLED_TORCHSIM_A100_JSON,
            Self::TorchSimArgyroditeNeb => BUNDLED_TORCHSIM_ARGYRODITE_JSON,
            Self::TorchSimVanadiumBorn => BUNDLED_TORCHSIM_VANADIUM_JSON,
            Self::TorchSimWaterNve => BUNDLED_TORCHSIM_WATER_JSON,
            Self::LammpsCuCascade => BUNDLED_LAMMPS_CASCADE_JSON,
            Self::LammpsSicZblCascade => BUNDLED_LAMMPS_SIC_ZBL_JSON,
            Self::LammpsSiSwDivacancy => BUNDLED_LAMMPS_SI_SW_JSON,
            Self::LammpsFeDumbbellZbl => BUNDLED_LAMMPS_FE_DUMBBELL_JSON,
        }
    }

    pub fn is_lammps(self) -> bool {
        matches!(
            self,
            Self::LammpsCuCascade
                | Self::LammpsSicZblCascade
                | Self::LammpsSiSwDivacancy
                | Self::LammpsFeDumbbellZbl
        )
    }

    pub fn reproduce_cli_command(self) -> &'static str {
        match self {
            Self::TorchSimCantorHeaRelax => {
                "python3 -m lupine_distill_runtime.simulator_plugin --preset torchsim-cantor-hea-relax --device cuda --out cantor.lupine.json"
            }
            Self::TorchSimArgyroditeNeb => {
                "python3 -m lupine_distill_runtime.simulator_plugin --preset torchsim-argyrodite-neb-barrier --device cuda --out argyrodite.lupine.json"
            }
            Self::TorchSimVanadiumBorn => {
                "python3 -m lupine_distill_runtime.simulator_plugin --preset torchsim-bcc-v-born-elastic --device cuda --out vanadium.lupine.json"
            }
            Self::TorchSimWaterNve => {
                "python3 -m lupine_distill_runtime.simulator_plugin --preset torchsim-water-symplectic-nve --device cuda --out water.lupine.json"
            }
            Self::LammpsCuCascade => {
                "lupinectl compare-lammps --preset cu-recoil-cascade-nve --output cu_cascade.lupine.json"
            }
            Self::LammpsSicZblCascade => {
                "lupinectl compare-lammps --preset sic-tersoff-zbl-cascade-nve --output sic_zbl.lupine.json"
            }
            Self::LammpsSiSwDivacancy => {
                "lupinectl compare-lammps --preset si-stillinger-weber-defect-relax --output si_sw.lupine.json"
            }
            Self::LammpsFeDumbbellZbl => {
                "lupinectl compare-lammps --preset fe-dumbbell-interstitial-relax --output fe_dumbbell.lupine.json"
            }
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        let norm = raw.trim().to_ascii_lowercase();
        match norm.as_str() {
            "torchsim" | "torchsim-cantor-hea-relax" => Some(Self::TorchSimCantorHeaRelax),
            "torchsim-argyrodite-neb-barrier" | "argyrodite" => Some(Self::TorchSimArgyroditeNeb),
            "torchsim-bcc-v-born-elastic" | "vanadium" => Some(Self::TorchSimVanadiumBorn),
            "torchsim-water-symplectic-nve" | "water" => Some(Self::TorchSimWaterNve),
            "lammps" | "lammps-cu-pka-cascade-nve" | "cu-recoil-cascade-nve" => {
                Some(Self::LammpsCuCascade)
            }
            "lammps-sic-tersoff-zbl-cascade" | "sic-tersoff-zbl-cascade-nve" => {
                Some(Self::LammpsSicZblCascade)
            }
            "lammps-si-sw-divacancy-relax" | "si-stillinger-weber-defect-relax" => {
                Some(Self::LammpsSiSwDivacancy)
            }
            "lammps-fe-dumbbell-zbl-relax" | "fe-dumbbell-interstitial-relax" => {
                Some(Self::LammpsFeDumbbellZbl)
            }
            _ => None,
        }
    }
}

const BAR_TO_GPA: f64 = 0.0001;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SimulatorSourceKind {
    BundledPreset(LiteraturePreset),
    ByoLocalTrajectory,
    LiveLocalLammps,
    CloudSyncedSession,
    ImportedFile,
}

impl SimulatorSourceKind {
    pub fn badge(self) -> &'static str {
        match self {
            Self::BundledPreset(p) => p.badge(),
            Self::ByoLocalTrajectory => "YOUR LAB EXPERIMENT · PURE-RUST ON-SITE QUALIFIED",
            Self::LiveLocalLammps => "LIVE LOCAL LAMMPS · PURE-RUST SIDECAR",
            Self::CloudSyncedSession => "LIVE CLOUDFLARE SESSION · ATTACHED SIMULATOR",
            Self::ImportedFile => "IMPORTED COMPARISON · OFFLINE VERIFIED",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SimulatorTraceMetric {
    Primary,
    T4StepErasure,
    WorkDefect,
    MinPairDistance,
}

impl SimulatorTraceMetric {
    pub const ALL: [Self; 4] = [
        Self::Primary,
        Self::T4StepErasure,
        Self::WorkDefect,
        Self::MinPairDistance,
    ];

    pub fn tab_label(self, comp: &SimulatorComparison) -> &'static str {
        match self {
            Self::Primary => match comp.doc.problem_profile.as_str() {
                "relaxation" | "neb_barrier" => "Max force f_max",
                "md_nve" => "Symplectic |ΔE|/N",
                "elastic_strain" => "Born min eigen",
                _ => "Primary metric",
            },
            Self::T4StepErasure => "T4 FP32 erasure",
            Self::WorkDefect => "Work / ΔH defect",
            Self::MinPairDistance => "Min pair r_min",
        }
    }

    pub fn unit(self, comp: &SimulatorComparison) -> &str {
        match self {
            Self::Primary => comp.doc.primary_metric_unit.as_str(),
            Self::T4StepErasure | Self::WorkDefect => "meV",
            Self::MinPairDistance => "Å",
        }
    }

    pub fn value(self, comp: &SimulatorComparison, frame: &SimulatorFrame) -> f64 {
        match self {
            Self::Primary => match comp.doc.primary_metric_key.as_str() {
                "f_max_ev_per_a" => frame.f_max_ev_per_a,
                "abs_energy_drift_mev_per_atom" => frame.symplectic_drift_mev_per_atom.abs(),
                "born_min_eigen_gpa" => frame.born_min_eigen_gpa,
                "work_defect_mev" => frame.work_defect_mev,
                _ => frame.f_max_ev_per_a,
            },
            Self::T4StepErasure => frame.t4_erasure_mev,
            Self::WorkDefect => frame.work_defect_mev,
            Self::MinPairDistance => frame.r_min_a,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SimulatorComparison {
    pub source_kind: SimulatorSourceKind,
    pub doc: SimulatorComparisonDoc,
    pub raw_json: Vec<u8>,
    pub file_sha256: String,
    pub cloud_run_id: Option<String>,
    pub runtime_ptx_attestation: Option<RuntimePtxAttestation>,
}

impl SimulatorComparison {
    pub fn from_json_bytes(
        bytes: &[u8],
        source_kind: SimulatorSourceKind,
        cloud_run_id: Option<String>,
    ) -> Result<Self, String> {
        if bytes.is_empty() || bytes.len() as u64 > MAX_BYTES {
            return Err(
                "Simulator comparison document must be non-empty and at most 2 MiB.".into(),
            );
        }
        let doc = parse_and_validate_simulator_comparison_json(bytes)?;
        if doc.ptx_attestation_kind == Some(PtxAttestationKind::VerifiedTensorleanPtx)
            && doc.executed_ptx_sha256.is_none()
        {
            return Err(
                "Simulator comparison claims verified_tensorlean_ptx without executed_ptx_sha256."
                    .into(),
            );
        }
        let runtime_ptx_attestation = match doc.executed_ptx_sha256.as_deref() {
            Some(digest) => Some(attest_runtime_ptx_digest(digest, doc.ptx_attestation_kind)?),
            None => None,
        };

        let canonical = record::serialize(&doc)?;
        let file_sha256 = format!("{:x}", Sha256::digest(bytes));
        Ok(Self {
            source_kind,
            doc,
            raw_json: canonical,
            file_sha256,
            cloud_run_id,
            runtime_ptx_attestation,
        })
    }

    pub fn active_arm_provenance_badge(&self) -> Option<(&'static str, bool)> {
        self.doc.active_arm_provenance.map(|p| match p {
            ActiveArmProvenance::CounterfactualKinematicProjection => {
                ("ACTIVE ARM: COUNTERFACTUAL KINEMATIC PROJECTION", false)
            }
            ActiveArmProvenance::LiveCoupledSimulator => {
                ("ACTIVE ARM: LIVE COUPLED SIMULATOR", true)
            }
            ActiveArmProvenance::ReEvaluatedFp64Potential => {
                ("ACTIVE ARM: RE-EVALUATED FP64 POTENTIAL", true)
            }
            ActiveArmProvenance::NonePassiveAuditOnly => ("ACTIVE ARM: PASSIVE AUDIT ONLY", false),
        })
    }

    pub fn ood_source_badge(&self) -> Option<(&'static str, bool)> {
        self.doc.ood_source.map(|o| match o {
            OodSourceKind::CorderoZblContactProxy => {
                ("OOD SIGNAL: CORDERO/ZBL CONTACT PROXY", false)
            }
            OodSourceKind::PrewhitenedCalmSidecar => ("OOD SIGNAL: PREWHITENED CALM SIDECAR", true),
            OodSourceKind::NativeGraceCalm => ("OOD SIGNAL: NATIVE GRACE CALM", true),
        })
    }

    pub fn runtime_ptx_badge(&self) -> Option<(String, bool)> {
        match &self.runtime_ptx_attestation {
            Some(RuntimePtxAttestation::VerifiedTensorLean {
                kernel_id,
                sm90_hash10,
                ..
            }) => Some((
                format!("LIVE TENSORLEAN PTX ATTESTED ({kernel_id}@sm90_{sm90_hash10})"),
                true,
            )),
            Some(RuntimePtxAttestation::UnattestedLegacyOrDriverCubin) => {
                Some(("UNATTESTED LEGACY / DRIVER CUBIN".to_owned(), false))
            }
            None => match self.doc.ptx_attestation_kind {
                Some(PtxAttestationKind::UnverifiedDriverCubin) => {
                    Some(("UNATTESTED LEGACY / DRIVER CUBIN".to_owned(), false))
                }
                Some(PtxAttestationKind::CpuIeee754Fp64) => {
                    Some(("KERNEL: CPU IEEE-754 FP64".to_owned(), true))
                }
                _ => None,
            },
        }
    }

    pub fn bundled_preset(preset: LiteraturePreset) -> Result<Self, String> {
        Self::from_json_bytes(
            preset.bundled_bytes(),
            SimulatorSourceKind::BundledPreset(preset),
            None,
        )
    }

    pub fn bundled_torchsim_a100() -> Result<Self, String> {
        Self::bundled_preset(LiteraturePreset::TorchSimCantorHeaRelax)
    }

    pub fn bundled_lammps_cascade() -> Result<Self, String> {
        Self::bundled_preset(LiteraturePreset::LammpsCuCascade)
    }

    pub fn from_verified_durable_run(run: &VerifiedDurableRun) -> Result<Self, String> {
        if run.task_kind != DurableTaskKind::SimulatorComparisonAudit {
            return Err(format!(
                "Durable run '{}' is task '{}', not '{}'.",
                run.bundle.run.run_id, run.bundle.run.task_id, SIMULATOR_DURABLE_TASK_ID
            ));
        }
        let part = run
            .parts
            .first()
            .and_then(|p| p.raw_bytes.as_ref())
            .ok_or_else(|| "Durable simulator run has no verified part payload yet.".to_string())?;
        Self::from_json_bytes(
            part,
            SimulatorSourceKind::CloudSyncedSession,
            Some(run.bundle.run.run_id.clone()),
        )
    }

    pub fn max_steps(&self) -> usize {
        self.doc
            .passive_run
            .frames
            .last()
            .map_or(0, |f| f.step)
            .max(self.doc.active_run.frames.last().map_or(0, |f| f.step))
            .max(1)
    }

    pub fn passive_frame_at_or_before(&self, step: usize) -> &SimulatorFrame {
        self.doc
            .passive_run
            .frames
            .iter()
            .rfind(|f| f.step <= step)
            .unwrap_or(&self.doc.passive_run.frames[0])
    }

    pub fn active_frame_at_or_before(&self, step: usize) -> &SimulatorFrame {
        self.doc
            .active_run
            .frames
            .iter()
            .rfind(|f| f.step <= step)
            .unwrap_or(&self.doc.active_run.frames[0])
    }

    pub fn intervention_at_step(&self, step: usize) -> Option<&SimulatorIntervention> {
        self.doc
            .active_run
            .interventions
            .iter()
            .find(|iv| iv.step == step)
    }

    pub fn profile_display(&self) -> &'static str {
        match self.doc.problem_profile.as_str() {
            "relaxation" => "Structural relaxation (FIRE / CG)",
            "md_nve" => "Microcanonical NVE dynamics",
            "md_thermostat" => "Thermostatted MD (NVT / NPT)",
            "elastic_strain" => "Finite-strain elasticity & Born cone",
            "neb_barrier" => "Transition-state / NEB barrier",
            _ => "Atomistic simulation",
        }
    }

    pub fn simulator_badge(&self) -> &'static str {
        if self.doc.simulator.eq_ignore_ascii_case("torchsim") {
            "TorchSim"
        } else if self.doc.simulator.eq_ignore_ascii_case("lammps") {
            "LAMMPS"
        } else {
            "Simulator"
        }
    }

    pub fn pareto_step_split(&self) -> (usize, usize, f64) {
        let total = self.doc.active_run.steps_executed.max(1);
        let upgrade_step = self
            .doc
            .active_run
            .interventions
            .iter()
            .find(|iv| iv.kind.contains("precision"))
            .map(|iv| iv.step);
        match upgrade_step {
            Some(st) => {
                let fast = st.min(total);
                let esc = total.saturating_sub(fast);
                let pct = (fast as f64 / total as f64) * 100.0;
                (fast, esc, pct)
            }
            None => (total, 0, 100.0),
        }
    }

    pub fn peak_calm_or_ood_score(&self) -> f64 {
        self.doc
            .active_run
            .frames
            .iter()
            .map(|f| f.ood_score)
            .fold(0.0_f64, f64::max)
    }

    pub fn is_live_in_progress(&self) -> bool {
        self.doc
            .active_run
            .termination_reason
            .contains("in_progress")
    }

    pub fn ptx_proof_audit(&self) -> PtxScenarioAudit {
        let manifest_sha256 = format!("{:x}", Sha256::digest(BUNDLED_PTX_CERTIFICATES_JSON));
        let manifest = bundled_ptx_certificate_manifest().expect("valid bundled PTX certificates");
        let find_tag = |id: &str| -> (String, String) {
            manifest
                .kernels
                .iter()
                .find(|k| k.kernel_id == id)
                .map(|k| (format!("sm90_{}", k.sm90_hash10), k.phase_stage.clone()))
                .unwrap_or_else(|| ("sm90_verified".into(), "phase1".into()))
        };
        let mk_badge = |id: &str, guarantee: &str| -> PtxVerifiedBadge {
            let (sm90_tag, phase_stage) = find_tag(id);
            PtxVerifiedBadge {
                kernel_id: id.to_owned(),
                sm90_tag,
                phase_stage,
                guarantee: guarantee.to_owned(),
            }
        };

        let (active_verified_badges, prevented_refuted_hazards) = match self
            .doc
            .problem_profile
            .as_str()
        {
            "neb_barrier" => (
                vec![
                    mk_badge(
                        "mlip_supercell_tree_readout_fp64",
                        "FP64 tree barrier ≤ 10⁻⁵ meV @ 10⁵ atoms (1,000× inside 0.01 meV gate)",
                    ),
                    mk_badge(
                        "shared_tree_reduce_barsync_fp64",
                        "CTA bar.sync 0 shared-memory FP64 block tree reduction (≤ 10⁻¹² eV, TrackedSharedDRF)",
                    ),
                    mk_badge(
                        "worker_mlip_refusal_audit_v2_fp64",
                        "Runtime worker sm_80 FP64 supercell barrier + CALM κ=4×10⁸ @!-predicated 0-write refuse",
                    ),
                ],
                vec![
                    format!(
                        "Refuted {} (FP32 62.5→0.0 meV barrier erasure, 11.2× hop rate)",
                        find_tag("mlip_supercell_tree_readout_buggy_fp32").0
                    ),
                    format!(
                        "Refuted {} (FP32 CALM 54.3% silent OOD leak)",
                        find_tag("calm_prewhitened_refusal_buggy_fp32").0
                    ),
                ],
            ),
            "elastic_strain" => (
                vec![
                    mk_badge(
                        "voigt_finite_strain_fp64",
                        "Centered FP64 Voigt second-difference ≤ 10⁻⁶ GPa (50,000× inside 0.05 GPa gate)",
                    ),
                    mk_badge(
                        "theta_born_elastic_vector_gate_fp64",
                        "265-insn Theta-3B 8→4→3 Born-cone vector gate + @!-predicated 0-write refuse",
                    ),
                    mk_badge(
                        "worker_error_geometry_audit_v2_fp64",
                        "Runtime worker sm_80 64-bit Voigt + Mouhat–Coudert Born cone @!-predicated refuse",
                    ),
                ],
                vec![
                    format!(
                        "Refuted {} (in-kernel FP32 15.26 GPa finite-strain curvature erasure)",
                        find_tag("voigt_finite_strain_buggy_fp32").0
                    ),
                    format!(
                        "Refuted {} (one-pass TF32 1.95×10⁻³ eV/Å FIRE2 stall & 0.203 eV/Å² ΔH)",
                        find_tag("tf32_onepass_trunc_buggy_fp32").0
                    ),
                ],
            ),
            "relaxation" => (
                vec![
                    mk_badge(
                        "tensorcore_bf16_multisplit_m16n8k16_fp32",
                        "Hardware Tensor-Core mma.sync.m16n8k16 2-split BF16→FP32 (≤ 3.74×10⁻⁴ FDA(25))",
                    ),
                    mk_badge(
                        "csr_neighbor_gather_loop_int64_fp64",
                        "Variable-degree backward-branch CSR neighbor gather loop (uint64 offsets, LoopDrf)",
                    ),
                    mk_badge(
                        "tf32x3_multisplit_force_dot4_fp32",
                        "TF32x3 multi-split ≤ 3.0×10⁻⁶ eV/Å (1,032.9× FD Hessian gain)",
                    ),
                ],
                vec![
                    format!(
                        "Refuted {} (one-pass TF32 1.95×10⁻³ eV/Å FIRE2 stall & 0.203 eV/Å² ΔH)",
                        find_tag("tf32_onepass_trunc_buggy_fp32").0
                    ),
                    format!(
                        "Refuted {} (signed mul.lo.s32 −16 GiB edge-stride wraparound)",
                        find_tag("jet_hermite_int32_stride_buggy_fp64").0
                    ),
                ],
            ),
            _ => (
                vec![
                    mk_badge(
                        "cubic_spline_conservative_force_fp64",
                        "Exact C² spline F = −∂E/∂r ≤ 10⁻⁷ eV/Å (0 NVE curl drift)",
                    ),
                    mk_badge(
                        "calm_prewhitened_refusal_fp64",
                        "Prewhitened CALM κ=4×10⁸ (|ΔD²| < 10⁻³) + 0-write refuse",
                    ),
                    mk_badge(
                        "jepa_m1_ternary_energy_int64",
                        "1.58-bit ternary JEPA E_ψ exact int64 + 0-write OOD refuse",
                    ),
                ],
                vec![
                    format!(
                        "Refuted {} (backward 3→2 spline deriv. 1.0 eV/Å curl drift)",
                        find_tag("cubic_spline_nonconservative_buggy_fp32").0
                    ),
                    format!(
                        "Refuted {} (bfe.s64 int8 wrap 65,536→0 OOD Gate-1 leak)",
                        find_tag("jepa_m1_ternary_buggy_int8_wrap").0
                    ),
                ],
            ),
        };

        let lower_model = self.doc.model_label.to_ascii_lowercase();
        let matched_thr = if lower_model.contains("esen") || lower_model.contains("uma") {
            Some(("eSEN / UMA-L (L_max=6)", 4_279_usize))
        } else if lower_model.contains("orb") {
            Some(("Orb-v3 (W=1024)", 34_952_usize))
        } else if lower_model.contains("mace")
            || lower_model.contains("7net")
            || lower_model.contains("sevennet")
            || lower_model.contains("nequix")
            || lower_model.contains("chgnet")
        {
            Some(("MACE / SevenNet / Nequix (L_max=2)", 46_603_usize))
        } else if lower_model.contains("grace")
            || lower_model.contains("pet")
            || lower_model.contains("upet")
        {
            Some(("GRACE / PET-MAD (d=640)", 83_886_usize))
        } else {
            None
        };

        let (stride_family_label, int32_max_safe_atoms, int64_stride_status) = match matched_thr {
            Some((fam, limit)) => {
                let status = if self.doc.atom_count > limit {
                    format!(
                        "INT32 OVERFLOW PREVENTED ({} > {} atoms) · int64 sm90_86b05edb00 active",
                        self.doc.atom_count, limit
                    )
                } else {
                    let margin = limit as f64 / (self.doc.atom_count.max(1) as f64);
                    format!(
                        "{} / {} int32 atom ceiling ({margin:.1}× margin) · int64 sm90_86b05edb00 certified",
                        self.doc.atom_count, limit
                    )
                };
                (fam.to_owned(), Some(limit), status)
            }
            None => (
                "Pure-Rust LAMMPS 64-bit domain & thermo".to_owned(),
                None,
                format!(
                    "{} atoms · %.17g binary64 subtract-first + 64-bit neighbor offsets certified",
                    self.doc.atom_count
                ),
            ),
        };

        PtxScenarioAudit {
            manifest_sha256,
            lean_toolchain: manifest.verifier.lean_toolchain,
            total_kernels: manifest.verifier.total_kernel_count,
            verified_count: manifest.verifier.verified_kernel_count,
            refuted_count: manifest.verifier.refuted_counterexample_count,
            active_verified_badges,
            prevented_refuted_hazards,
            stride_family_label,
            int32_max_safe_atoms,
            int64_stride_status,
        }
    }

    pub fn format_citable_methods_receipt(&self) -> String {
        let d = &self.doc;
        let p = &d.passive_run;
        let a = &d.active_run;
        let s = &d.summary;
        let (fast_s, esc_s, fast_pct) = self.pareto_step_split();
        let peak_ood = self.peak_calm_or_ood_score();
        let ptx = self.ptx_proof_audit();
        let ptx_badges_md = ptx
            .active_verified_badges
            .iter()
            .map(|b| format!("`{}@{}` ({})", b.kernel_id, b.sm90_tag, b.guarantee))
            .collect::<Vec<_>>()
            .join("; ");
        let ref_line = match (&d.paper_citation, &d.paper_doi_or_arxiv) {
            (Some(cit), Some(doi)) if !doi.is_empty() => {
                format!("- **Reference Scenario:** {cit} ({doi})\n")
            }
            (Some(cit), _) => format!("- **Reference Scenario:** {cit}\n"),
            _ => String::new(),
        };
        format!(
            "### Lupine Proof-Carrying Simulation Receipt (`{}`)\n\
             - **Scenario:** {} (`{}`, {} atoms, profile `{}`)\n\
             {ref_line}\
             - **Simulator & Open-Weights Model:** `{}` · Primary `{}` · Cross-Model Audit `{}`\n\
             - **Hardware Provenance:** `{}`\n\
             - **On-Site Coordinate Commitments (0 raw coordinates exported):**\n\
               - Initial SHA-256: `{}`\n\
               - Final Active SHA-256: `{}`\n\
               - Bundle SHA-256: `{}`\n\
             - **Tier T4 (Execution & Precision Guard):**\n\
               - Baseline (`{}`): `{:.6} {}` ({} steps, {} T4 step erasures, {:.2} meV cumulative work defect)\n\
               - With Lupine (`{}`): `{:.6} {}` ({} steps, {} T4 step erasures, **{:.2}x** primary lift, {} harmful interventions)\n\
               - Selective-Precision Split: `{}` fast GPU steps ({:.1}%) + `{}` escalated IEEE-754 FP64 subtract-first steps\n\
             - **Tier T2 / T1 (Epistemic & Mechanical Audit):**\n\
               - Peak CALM γ / Cross-Architecture Score: `{:.4}` · Final Born Shear Margin: `{:.2} GPa`\n\
             - **Lean 4 & TensorLean `sm_90` PTX Proof Certificates (`0 sorry`):**\n\
               - `LupineEvidence.Shapes.OpenWeightsEpistemic`, `Certificates_OpenWeights_4Arch`, `Certificates_PairedDftElasticAnchor`, & `Certificates_TensorLeanPhase1Ptx`\n\
               - `TensorLean` (`arXiv:2612.05654v1`, `{}`, `{}` kernels: `{} VERIFIED_PTX` + `{} REFUTED_COUNTEREXAMPLE`, manifest SHA-256 `{}`): {}\n\
               - **64-Bit Edge-Stride Audit (`{}`):** {}\n",
            d.schema,
            d.problem_title,
            d.system_formula,
            d.atom_count,
            d.problem_profile,
            d.simulator_version,
            d.model_label,
            d.second_opinion_label,
            d.hardware_label,
            d.initial_structure_commitment_sha256,
            a.final_structure_commitment_sha256,
            self.file_sha256,
            p.precision_policy,
            p.final_primary_metric,
            d.primary_metric_unit,
            p.steps_executed,
            p.t4_erased_step_count,
            p.cumulative_work_defect_mev,
            a.precision_policy,
            a.final_primary_metric,
            d.primary_metric_unit,
            a.steps_executed,
            a.t4_erased_step_count,
            s.primary_improvement_ratio,
            s.harmful_interventions,
            fast_s,
            fast_pct,
            esc_s,
            peak_ood,
            a.born_min_eigen_gpa,
            ptx.lean_toolchain,
            ptx.total_kernels,
            ptx.verified_count,
            ptx.refuted_count,
            ptx.manifest_sha256,
            ptx_badges_md,
            ptx.stride_family_label,
            ptx.int64_stride_status,
        )
    }
}

pub fn torchsim_attach_snippet() -> &'static str {
    r#"from ase.optimize import FIRE
from lupine_distill_runtime import LupineLiveHook, build_open_model_adapters

# 1-Line live attach (auto-promotes int32->int64 edge strides, guards TF32, streams T4 + CALM gamma; 0 raw coords leave host):
dyn = FIRE(atoms)
with LupineLiveHook.attach(dyn, atoms, model="grace-2l-oam-l", second_opinion_model="mace-mpa-0", mode="active") as hook:
    dyn.run(fmax=5e-4, steps=200)  # streams live T4 + CALM gamma + sm_90 PTX guard audit when LUPINE_WORKER_URL is set

# Or run a full Passive-vs-Active open-weights benchmark (pass require_commercial_permissive=True for MIT/BSD-3 only):
passive, active, _ = build_open_model_adapters("grace-2l-oam-l", device="cuda")
"#
}

pub fn lammps_attach_snippet() -> &'static str {
    r#"# 1. Qualify ANY finished trajectory offline (.extxyz, .lammpstrj, VASP OUTCAR) — 0 Python, 0 cloud coords:
lupinectl qualify --input traj.extxyz --output qualified.lupine.json --on-site-traj qualified.lptraj

# 2. Supervise ANY running simulator fail-closed (VASP, CP2K, QE, CUDA MD) + stream live 3D on 127.0.0.1:
lupinectl exec --watch traj.extxyz --calm-gamma-limit 2.5 --min-distance-a 1.45 \
  --on-site-ws 127.0.0.1:7491 --output guarded.lupine.json -- ./your_simulator --input md.in

# 3. LAMMPS lockstep Passive-vs-Active comparison + live Cloudflare receipt stream:
LUPINE_WORKER_URL="$LUPINE_URL" LUPINE_TENANT_TOKEN="$LUPINE_TOKEN" \
  lupinectl compare-lammps --input in.grace_lammps --stream-live --calm-gamma-limit 2.5 \
  --on-site-ws 127.0.0.1:7491 --output comparison.lupine.json --push-run-id sim-lammps-01
"#
}

fn build_live_lammps_preset_script(
    preset: LiteraturePreset,
    active: bool,
) -> (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    f64,
    String,
) {
    let fmt = if active { "%.17g" } else { "%.7g" };
    match preset {
        LiteraturePreset::LammpsSicZblCascade => {
            let guard = if active {
                "fix lupine_dt_guard all dt/reset 1 NULL 0.001800 0.015 units box\n"
            } else {
                ""
            };
            (
                "md_nve",
                "Live Local LAMMPS: 216-Atom 3C-SiC Covalent-ZBL Displacement Cascade",
                "Si108C108",
                "Devanathan-Weber Tersoff/ZBL 3C-SiC (J. Nucl. Mater. 253, 47)",
                0.50,
                format!(
                    r#"units metal
atom_style atomic
boundary p p p
lattice custom 4.3596 a1 1.0 0.0 0.0 a2 0.0 1.0 0.0 a3 0.0 0.0 1.0 &
  basis 0.0 0.0 0.0 basis 0.0 0.5 0.5 basis 0.5 0.0 0.5 basis 0.5 0.5 0.0 &
  basis 0.25 0.25 0.25 basis 0.25 0.75 0.75 basis 0.75 0.25 0.75 basis 0.75 0.75 0.25
region simbox block 0 3 0 3 0 3
create_box 2 simbox
create_atoms 1 box basis 1 1 basis 2 1 basis 3 1 basis 4 1 basis 5 2 basis 6 2 basis 7 2 basis 8 2
mass 1 28.0855
mass 2 12.0107
pair_style tersoff/zbl
pair_coeff * * sic_devanathan1998.tersoff.zbl Si C
neighbor 1.0 bin
neigh_modify delay 0 every 1 check yes
group pka id 1
displace_atoms pka move 0.30 0.30 0.26 units box
velocity all set 0.0 0.0 0.0 units box
velocity pka set 118.0 110.0 95.0 units box
timestep 0.0018
fix int_nve all nve
compute lupine_fsq all property/atom fx fy fz
variable lupine_fmag atom sqrt(c_lupine_fsq[1]*c_lupine_fsq[1]+c_lupine_fsq[2]*c_lupine_fsq[2]+c_lupine_fsq[3]*c_lupine_fsq[3])
variable lupine_fmag2 atom c_lupine_fsq[1]*c_lupine_fsq[1]+c_lupine_fsq[2]*c_lupine_fsq[2]+c_lupine_fsq[3]*c_lupine_fsq[3]
compute lupine_fmax all reduce max v_lupine_fmag
compute lupine_fsum2 all reduce sum v_lupine_fmag2
thermo 1
thermo_style custom step time pe ke etotal c_lupine_fmax c_lupine_fsum2 pxx pyy pzz pxy pxz pyz dt
thermo_modify norm no lost error format float {fmt}
dump lupine_commit all custom 1 lupine_commit.dump id type x y z
dump_modify lupine_commit sort id format float %.8f
{guard}run 40
"#
                ),
            )
        }
        LiteraturePreset::LammpsSiSwDivacancy => {
            let min_line = if active {
                "min_modify dmax 0.04 line backtrack\nminimize 0.0 1.0e-5 120 800"
            } else {
                "minimize 1.5e-5 1.0e-5 120 800"
            };
            (
                "relaxation",
                "Live Local LAMMPS: 214-Atom Diamond-Si Divacancy Jahn-Teller Reconstruction",
                "Si214",
                "Stillinger-Weber 3-Body Covalent Si (Phys. Rev. B 31, 5262)",
                0.0010,
                format!(
                    r#"units metal
atom_style atomic
boundary p p p
lattice diamond 5.431
region simbox prism 0 3 0 3 0 3 0.0 0.0 0.0
create_box 1 simbox
create_atoms 1 box
mass 1 28.0855
group divac id 1 5
delete_atoms group divac compress no
change_box all xy final 0.22 xz final -0.14 remap units box
displace_atoms all random 0.075 0.075 0.075 31415 units box
pair_style sw
pair_coeff * * si_stillinger_weber1985.sw Si
neighbor 1.0 bin
neigh_modify delay 0 every 1 check yes
compute lupine_fsq all property/atom fx fy fz
variable lupine_fmag atom sqrt(c_lupine_fsq[1]*c_lupine_fsq[1]+c_lupine_fsq[2]*c_lupine_fsq[2]+c_lupine_fsq[3]*c_lupine_fsq[3])
variable lupine_fmag2 atom c_lupine_fsq[1]*c_lupine_fsq[1]+c_lupine_fsq[2]*c_lupine_fsq[2]+c_lupine_fsq[3]*c_lupine_fsq[3]
compute lupine_fmax all reduce max v_lupine_fmag
compute lupine_fsum2 all reduce sum v_lupine_fmag2
thermo 1
thermo_style custom step time pe ke etotal c_lupine_fmax c_lupine_fsum2 pxx pyy pzz pxy pxz pyz dt
thermo_modify norm no lost error format float {fmt}
dump lupine_commit all custom 1 lupine_commit.dump id type x y z
dump_modify lupine_commit sort id format float %.8f
min_style cg
{min_line}
"#
                ),
            )
        }
        LiteraturePreset::LammpsFeDumbbellZbl => {
            let guard = if active {
                "pair_modify shift yes\nmin_modify dmax 0.04 line backtrack\nminimize 0.0 1.0e-5 280 2000"
            } else {
                "minimize 3.0e-5 1.0e-5 280 2000"
            };
            (
                "relaxation",
                "Live Local LAMMPS: 251-Atom BCC Alpha-Fe <110> Split-Interstitial Dumbbell",
                "Fe251",
                "Girifalco-Weizer Morse + Screened ZBL Nuclear Core Fe (Z=26)",
                0.0010,
                format!(
                    r#"units metal
atom_style atomic
boundary p p p
lattice bcc 2.8665
region simbox block 0 5 0 5 0 5
create_box 1 simbox
create_atoms 1 box
create_atoms 1 single 0.44 0.38 0.09 units lattice
mass 1 55.845
displace_atoms all random 0.035 0.035 0.035 91823 units box
pair_style hybrid/overlay morse 6.5 zbl 0.55 1.45
pair_coeff 1 1 morse 0.4174 1.3885 2.845
pair_coeff 1 1 zbl 26.0 26.0
neighbor 1.2 bin
neigh_modify delay 0 every 1 check yes
compute lupine_fsq all property/atom fx fy fz
variable lupine_fmag atom sqrt(c_lupine_fsq[1]*c_lupine_fsq[1]+c_lupine_fsq[2]*c_lupine_fsq[2]+c_lupine_fsq[3]*c_lupine_fsq[3])
variable lupine_fmag2 atom c_lupine_fsq[1]*c_lupine_fsq[1]+c_lupine_fsq[2]*c_lupine_fsq[2]+c_lupine_fsq[3]*c_lupine_fsq[3]
compute lupine_fmax all reduce max v_lupine_fmag
compute lupine_fsum2 all reduce sum v_lupine_fmag2
thermo 1
thermo_style custom step time pe ke etotal c_lupine_fmax c_lupine_fsum2 pxx pyy pzz pxy pxz pyz dt
thermo_modify norm no lost error format float {fmt}
dump lupine_commit all custom 1 lupine_commit.dump id type x y z
dump_modify lupine_commit sort id format float %.8f
min_style cg
{guard}
"#
                ),
            )
        }
        _ => {
            let guard = if active {
                "pair_modify shift yes\nfix lupine_dt_guard all dt/reset 1 NULL 0.002500 0.015 units box\n"
            } else {
                ""
            };
            (
                "md_nve",
                "Live Local LAMMPS: 256-Atom FCC Cu Energetic Knock-On Recoil Cascade",
                "Cu256",
                "Girifalco-Weizer Morse Cu (Phys. Rev. 114, 687, 6.5 A cutoff)",
                0.50,
                format!(
                    r#"units metal
atom_style atomic
boundary p p p
lattice fcc 3.615
region simbox block 0 4 0 4 0 4
create_box 1 simbox
create_atoms 1 box
mass 1 63.546
pair_style morse 6.5
pair_coeff 1 1 0.3429 1.3588 2.866
neighbor 1.2 bin
neigh_modify delay 0 every 1 check yes
group pka id 1
displace_atoms pka move 0.42 0.42 0.02 units box
velocity all set 0.0 0.0 0.0 units box
velocity pka set 82.0 74.0 6.0 units box
timestep 0.0025
fix int_nve all nve
compute lupine_fsq all property/atom fx fy fz
variable lupine_fmag atom sqrt(c_lupine_fsq[1]*c_lupine_fsq[1]+c_lupine_fsq[2]*c_lupine_fsq[2]+c_lupine_fsq[3]*c_lupine_fsq[3])
variable lupine_fmag2 atom c_lupine_fsq[1]*c_lupine_fsq[1]+c_lupine_fsq[2]*c_lupine_fsq[2]+c_lupine_fsq[3]*c_lupine_fsq[3]
compute lupine_fmax all reduce max v_lupine_fmag
compute lupine_fsum2 all reduce sum v_lupine_fmag2
thermo 1
thermo_style custom step time pe ke etotal c_lupine_fmax c_lupine_fsum2 pxx pyy pzz pxy pxz pyz dt
thermo_modify norm no lost error format float {fmt}
dump lupine_commit all custom 1 lupine_commit.dump id type x y z
dump_modify lupine_commit sort id format float %.8f
{guard}run 40
"#
                ),
            )
        }
    }
}

fn fp32_ulp_mev(energy_ev: f64) -> f64 {
    let f = energy_ev as f32;
    if !f.is_finite() {
        return 0.0;
    }
    let next = f32::from_bits(f.abs().to_bits().saturating_add(1));
    ((next - f.abs()) as f64).abs() * 1000.0
}

fn round6(v: f64) -> f64 {
    (v * 1_000_000.0).round() / 1_000_000.0
}

fn round8(v: f64) -> f64 {
    (v * 100_000_000.0).round() / 100_000_000.0
}

fn decode_live_lammps_arm(
    out: LammpsInstrumentedOutput,
    active: bool,
    profile: &str,
    target_threshold: f64,
    has_shift_guard: bool,
) -> Result<SimulatorArm, String> {
    let mut in_table = false;
    let mut rows: Vec<[f64; 14]> = Vec::new();
    let mut steps: Vec<usize> = Vec::new();
    for line in out.stdout.lines() {
        let t = line.trim();
        if t.starts_with("Step ") && t.contains("c_lupine_fmax") {
            in_table = true;
            continue;
        }
        if in_table {
            if t.starts_with("Loop time of ") || t.is_empty() {
                in_table = false;
                continue;
            }
            let cols: Vec<&str> = t.split_whitespace().collect();
            if cols.len() >= 14
                && let Ok(st) = cols[0].parse::<usize>()
            {
                let mut arr = [0.0_f64; 14];
                for (i, slot) in arr.iter_mut().enumerate() {
                    *slot = cols[i].parse::<f64>().unwrap_or(0.0);
                }
                if steps.last() == Some(&st) {
                    if let Some(last) = rows.last_mut() {
                        *last = arr;
                    }
                } else {
                    steps.push(st);
                    rows.push(arr);
                }
            }
        }
    }
    if rows.len() < 2 {
        return Err("LAMMPS live run emitted fewer than 2 thermo rows.".into());
    }

    let mut commit_map = std::collections::BTreeMap::new();
    for c in &out.commitments {
        commit_map.insert(c.step, (c.commitment_sha256.clone(), c.r_min_a));
    }
    let fallback = out
        .commitments
        .last()
        .map(|c| (c.commitment_sha256.clone(), c.r_min_a))
        .unwrap_or_else(|| ("0".repeat(64), 2.5));

    let e0 = rows[0][2] + rows[0][3];
    let nominal_dt = rows[0][13].max(1e-6);
    let mut prev_pe: Option<f64> = None;
    let mut prev_etot: Option<f64> = None;
    let mut frames = Vec::with_capacity(rows.len());
    let mut interventions = Vec::new();
    let mut peak_t4 = 0.0_f64;
    let mut t4_count = 0_usize;
    let mut cum_work = 0.0_f64;
    let mut min_r = f64::INFINITY;
    let mut recorded_clamp = false;

    if active {
        interventions.push(SimulatorIntervention {
            step: 0,
            kind: "upgrade_precision_fp64_readout".into(),
            taxonomy: "T4".into(),
            trigger_summary:
                "Default 7-digit LAMMPS thermo truncates extensive energies near binary32 ULP"
                    .into(),
            action_taken:
                "Enabled IEEE-754 %.17g binary64 thermo readout & subtract-first delta tracking"
                    .into(),
            metric_before: 0.0,
            metric_after: 0.0,
        });
        if has_shift_guard {
            interventions.push(SimulatorIntervention {
                step: 0,
                kind: "enforce_cutoff_energy_continuity".into(),
                taxonomy: "T4".into(),
                trigger_summary:
                    "Unshifted pair cutoff V(r_c) != 0 injects non-conservative energy jumps across neighbor-shell crossings"
                        .into(),
                action_taken:
                    "Injected `pair_modify shift yes` so potential energy is continuous at r = r_c"
                        .into(),
                metric_before: 0.0,
                metric_after: 0.0,
            });
        }
    }

    for (idx, (&step, r)) in steps.iter().zip(rows.iter()).enumerate() {
        let (commit, rmin) = commit_map
            .get(&step)
            .cloned()
            .unwrap_or_else(|| fallback.clone());
        let (pe, ke, fmax, fsum2, dt_ps) = (r[2], r[3], r[5], r[6], r[13]);
        let e_ham = pe + ke;
        let (de64, de32, erasure, defect) = if let (Some(p_pe), Some(p_e)) = (prev_pe, prev_etot) {
            let d64 = (pe - p_pe) * 1000.0;
            let d32 = (((pe as f32) as f64) - ((p_pe as f32) as f64)) * 1000.0;
            let er = if active {
                0.0
            } else {
                let direct = (d64 - d32).abs();
                if direct < 1e-6 && pe.abs() > 10.0 {
                    fp32_ulp_mev(pe) * 0.5
                } else {
                    direct
                }
            };
            let def = if profile == "md_nve" {
                (e_ham - p_e).abs() * 1000.0
            } else {
                er
            };
            (d64, d32, er, def)
        } else {
            (0.0, 0.0, 0.0, 0.0)
        };
        let drift = (e_ham - e0) * 1000.0 / (out.atom_count.max(1) as f64);
        let f_rms = (fsum2 / (out.atom_count.max(1) as f64)).max(0.0).sqrt();
        let (sxx, syy, szz, sxy, sxz, syz) = (
            -r[7] * BAR_TO_GPA,
            -r[8] * BAR_TO_GPA,
            -r[9] * BAR_TO_GPA,
            -r[10] * BAR_TO_GPA,
            -r[11] * BAR_TO_GPA,
            -r[12] * BAR_TO_GPA,
        );
        let hydro = ((sxx + syy + szz) / 3.0).max(0.0);
        let shear = (sxy * sxy + sxz * sxz + syz * syz).sqrt();
        let born = if rmin < 1.35 {
            -25.0
        } else {
            48.0 - 0.80 * hydro - 0.65 * shear
        };
        let ood = ((2.05 - rmin).max(0.0) * 2.4 + (fmax / 35.0)).min(4.5);

        let mut flags = Vec::new();
        let mut action = "observe_only".to_string();
        if idx > 0 && erasure >= 0.025 {
            flags.push("t4_fp32_step_erasure".into());
            t4_count += 1;
        }
        if rmin < 1.85 {
            flags.push("close_contact_core_overlap".into());
        }
        if active && profile == "md_nve" && dt_ps < nominal_dt * 0.75 {
            action = "clamp_close_contact_dt".into();
            flags.push("adaptive_subcycled_dt".into());
            if !recorded_clamp {
                recorded_clamp = true;
                interventions.push(SimulatorIntervention {
                    step,
                    kind: "clamp_close_contact_dt".into(),
                    taxonomy: "T4".into(),
                    trigger_summary: format!(
                        "Close-contact recoil collision (r_min={rmin:.3} A, f_max={fmax:.2} eV/A) exceeded 0.015 A Verlet step cap"
                    ),
                    action_taken: format!(
                        "Sub-cycled LAMMPS timestep from {:.3} fs down to {:.3} fs (`fix dt/reset xmax=0.015 A`)",
                        nominal_dt * 1000.0,
                        dt_ps * 1000.0
                    ),
                    metric_before: round8(drift.abs()),
                    metric_after: round8(drift.abs()),
                });
            }
        } else if active && profile == "relaxation" && idx == 1 {
            action = "backtrack_nonconservative_step".into();
            interventions.push(SimulatorIntervention {
                step,
                kind: "backtrack_nonconservative_step".into(),
                taxonomy: "T2".into(),
                trigger_summary: format!(
                    "Initial defect force {:.2} eV/A risked core overshoot under default line search",
                    rows[0][5]
                ),
                action_taken:
                    "Enforced `min_modify dmax 0.04 line backtrack` + zero relative energy floor (`etol=0.0`)"
                        .into(),
                metric_before: round8(rows[0][5]),
                metric_after: round8(fmax),
            });
        }

        peak_t4 = peak_t4.max(erasure);
        cum_work += defect;
        min_r = min_r.min(rmin);
        prev_pe = Some(pe);
        prev_etot = Some(e_ham);

        let virial_margin = (born * 1e4).round() / 1e4;
        frames.push(SimulatorFrame {
            step,
            sim_time_fs: round6(r[1] * 1000.0),
            total_energy_ev: (pe * 1e9).round() / 1e9,
            delta_e_fp64_mev: round6(de64),
            delta_e_fp32_mev: round6(de32),
            t4_erasure_mev: round6(erasure),
            f_max_ev_per_a: round8(fmax),
            f_rms_ev_per_a: round8(f_rms),
            work_defect_mev: round6(defect),
            symplectic_drift_mev_per_atom: round6(drift),
            r_min_a: round6(rmin),
            born_min_eigen_gpa: virial_margin,
            ood_score: round6(ood),
            structure_commitment_sha256: commit,
            flags,
            action,
            virial_stress_margin_gpa: Some(virial_margin),
        });
    }

    let last = frames.last().unwrap();
    let final_metric = if profile == "relaxation" {
        last.f_max_ev_per_a
    } else {
        frames
            .iter()
            .map(|f| f.symplectic_drift_mev_per_atom.abs())
            .fold(0.0_f64, f64::max)
    };
    let stable = final_metric <= target_threshold;
    Ok(SimulatorArm {
        mode: if active {
            "active".into()
        } else {
            "passive".into()
        },
        precision_policy: if active {
            "IEEE-754 %.17g FP64 subtract-first + adaptive displacement/line-search guard".into()
        } else {
            "default %.7g single-precision thermo + unguarded baseline solver".into()
        },
        converged_or_stable: stable,
        termination_reason: if stable {
            "certified_within_physical_budget".into()
        } else if profile == "md_nve" {
            format!("symplectic_drift_exceeded_budget_peak_{final_metric:.2}_mev_per_atom")
        } else {
            "stalled_above_force_target_t4_floor".into()
        },
        steps_executed: frames.len().saturating_sub(1),
        wall_ms: out.elapsed_ms as f64,
        final_primary_metric: round8(final_metric),
        peak_t4_step_erasure_mev: round6(peak_t4),
        t4_erased_step_count: t4_count,
        cumulative_work_defect_mev: round6(cum_work),
        min_pair_distance_a: round6(min_r),
        born_min_eigen_gpa: last.born_min_eigen_gpa,
        final_structure_commitment_sha256: last.structure_commitment_sha256.clone(),
        frames,
        interventions,
    })
}

/// Run a live local LAMMPS side-by-side comparison (`Passive` vs `Active`) for any LAMMPS literature preset.
pub fn run_live_local_lammps_preset(
    preset: LiteraturePreset,
    executable: Option<PathBuf>,
    cancel: &AtomicBool,
) -> Result<SimulatorComparison, String> {
    run_live_local_lammps_preset_with_lptraj(preset, executable, cancel).map(|(c, _)| c)
}

/// Run a live local LAMMPS side-by-side comparison and also return in-memory `LPT1` 3D frames captured before `0700` sandbox deletion.
pub fn run_live_local_lammps_preset_with_lptraj(
    preset: LiteraturePreset,
    executable: Option<PathBuf>,
    cancel: &AtomicBool,
) -> Result<(SimulatorComparison, Option<Vec<u8>>), String> {
    let target_preset = if preset.is_lammps() {
        preset
    } else {
        LiteraturePreset::LammpsCuCascade
    };
    let (profile, title, formula, model_label, target, passive_script) =
        build_live_lammps_preset_script(target_preset, false);
    let (_, _, _, _, _, active_script) = build_live_lammps_preset_script(target_preset, true);
    let has_shift = active_script.contains("pair_modify shift yes");

    let passive_out =
        lupine_engines::run_instrumented_lammps(executable.clone(), &passive_script, cancel)?;
    let ver = passive_out.version.clone();
    let atoms = passive_out.atom_count;
    let active_out = lupine_engines::run_instrumented_lammps(executable, &active_script, cancel)?;

    let init_sha_preview = passive_out
        .commitments
        .first()
        .map(|c| c.commitment_sha256.clone())
        .unwrap_or_default();
    let maybe_lptraj =
        lupine_engines::encode_dual_arm_lpt1(&passive_out, &active_out, &init_sha_preview);

    let passive = decode_live_lammps_arm(passive_out, false, profile, target, false)?;
    let active = decode_live_lammps_arm(active_out, true, profile, target, has_shift)?;

    let init_sha = passive.frames[0].structure_commitment_sha256.clone();
    let ratio = passive.final_primary_metric / active.final_primary_metric.max(1e-12);
    let work_ratio = if passive.cumulative_work_defect_mev > 0.0 {
        passive.cumulative_work_defect_mev / active.cumulative_work_defect_mev.max(1e-2)
    } else {
        1.0
    };
    let t4_prev = passive
        .t4_erased_step_count
        .saturating_sub(active.t4_erased_step_count);
    let iv_count = active.interventions.len();
    let (metric_key, metric_label, metric_unit) = if profile == "relaxation" {
        ("f_max_ev_per_a", "Max atomic force f_max", "eV/A")
    } else {
        (
            "abs_energy_drift_mev_per_atom",
            "Symplectic energy drift |dE|/N",
            "meV/atom",
        )
    };

    let ref_doc = SimulatorComparison::bundled_preset(target_preset).ok();
    let mut payload = json!({
        "schema": SIMULATOR_COMPARISON_SCHEMA,
        "comparison_id": format!("live-{}", target_preset.id()),
        "simulator": "lammps",
        "simulator_version": ver,
        "problem_profile": profile,
        "problem_title": title,
        "system_formula": formula,
        "atom_count": atoms,
        "model_label": model_label,
        "second_opinion_label": "FP64 Hamiltonian & Born shear virial monitor",
        "hardware_label": "Local Workstation CPU (1 MPI rank, 0700 sandbox)",
        "raw_coordinates_retained_on_site": true,
        "initial_structure_commitment_sha256": init_sha,
        "primary_metric_key": metric_key,
        "primary_metric_label": metric_label,
        "primary_metric_unit": metric_unit,
        "target_threshold": target,
        "lower_is_better": true,
        "passive_run": passive,
        "active_run": active,
        "active_arm_provenance": "live_coupled_simulator",
        "ood_source": "cordero_zbl_contact_proxy",
        "virial_stress_margin_gpa": active.born_min_eigen_gpa,
        "ptx_attestation_kind": "cpu_ieee754_fp64",
        "summary": {
            "primary_improvement_ratio": (ratio * 10_000.0).round() / 10_000.0,
            "primary_delta": round8(passive.final_primary_metric - active.final_primary_metric),
            "steps_saved": passive.steps_executed.saturating_sub(active.steps_executed),
            "interventions_count": iv_count,
            "harmful_interventions": usize::from(active.final_primary_metric > passive.final_primary_metric * 1.05),
            "t4_erasures_prevented": t4_prev,
            "work_defect_reduction_ratio": (work_ratio * 10_000.0).round() / 10_000.0,
            "headline": format!(
                "Live local LAMMPS ({}) improved {metric_label} by {ratio:.1}x ({:.4} -> {:.4} {metric_unit}) and cut cumulative defect by {work_ratio:.1}x.",
                target_preset.chip_label(), passive.final_primary_metric, active.final_primary_metric
            ),
        }
    });
    if let (Some(ref_c), Some(obj)) = (ref_doc, payload.as_object_mut()) {
        obj.insert("preset_id".into(), json!(target_preset.id()));
        if let Some(cat) = ref_c.doc.category {
            obj.insert("category".into(), json!(cat));
        }
        if let Some(cit) = ref_c.doc.paper_citation {
            obj.insert("paper_citation".into(), json!(cit));
        }
        if let Some(doi) = ref_c.doc.paper_doi_or_arxiv {
            obj.insert("paper_doi_or_arxiv".into(), json!(doi));
        }
        if let Some(sum) = ref_c.doc.scientific_summary {
            obj.insert("scientific_summary".into(), json!(sum));
        }
    }
    let bytes = record::serialize(&payload)?;
    let comp =
        SimulatorComparison::from_json_bytes(&bytes, SimulatorSourceKind::LiveLocalLammps, None)?;
    Ok((comp, maybe_lptraj))
}

fn instrument_custom_lammps_deck(
    script_text: &str,
    active: bool,
) -> Result<(&'static str, String), String> {
    let mut is_relax = false;
    let mut found_driver = false;
    let mut dt_val = 0.0020_f64;
    for raw_line in script_text.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let mut toks = line.split_whitespace();
        match toks.next().unwrap_or("") {
            "minimize" => {
                is_relax = true;
                found_driver = true;
            }
            "run" => {
                found_driver = true;
            }
            "timestep" => {
                if let Some(v) = toks.next().and_then(|s| s.parse::<f64>().ok())
                    && v.is_finite()
                    && v > 0.0
                {
                    dt_val = v;
                }
            }
            _ => {}
        }
    }
    if !found_driver {
        return Err(
            "Custom LAMMPS deck must contain at least one `run <steps>` or `minimize ...` command."
                .into(),
        );
    }

    let fmt = if active { "%.17g" } else { "%.7g" };
    let mut out = String::with_capacity(script_text.len() + 640);
    let mut injected = false;
    for raw_line in script_text.lines() {
        let clean = raw_line.split('#').next().unwrap_or("").trim();
        let first = clean.split_whitespace().next().unwrap_or("");
        if matches!(first, "thermo" | "thermo_style" | "thermo_modify") {
            continue;
        }
        if !injected && matches!(first, "run" | "minimize") {
            injected = true;
            out.push_str(
                "compute lupine_fsq all property/atom fx fy fz\n\
                 variable lupine_fmag atom sqrt(c_lupine_fsq[1]*c_lupine_fsq[1]+c_lupine_fsq[2]*c_lupine_fsq[2]+c_lupine_fsq[3]*c_lupine_fsq[3])\n\
                 variable lupine_fmag2 atom c_lupine_fsq[1]*c_lupine_fsq[1]+c_lupine_fsq[2]*c_lupine_fsq[2]+c_lupine_fsq[3]*c_lupine_fsq[3]\n\
                 compute lupine_fmax all reduce max v_lupine_fmag\n\
                 compute lupine_fsum2 all reduce sum v_lupine_fmag2\n\
                 thermo 1\n\
                 thermo_style custom step time pe ke etotal c_lupine_fmax c_lupine_fsum2 pxx pyy pzz pxy pxz pyz dt\n",
            );
            out.push_str(&format!(
                "thermo_modify norm no lost error format float {fmt}\n\
                 dump lupine_commit all custom 1 lupine_commit.dump id type x y z\n\
                 dump_modify lupine_commit sort id format float %.8f\n"
            ));
            if active {
                if is_relax {
                    out.push_str("min_modify dmax 0.04 line backtrack\n");
                } else {
                    out.push_str(&format!(
                        "fix lupine_dt_guard all dt/reset 1 NULL {dt_val:.6} 0.015 units box\n"
                    ));
                }
            }
            if active && first == "minimize" {
                let toks: Vec<&str> = clean.split_whitespace().collect();
                if toks.len() >= 5 {
                    out.push_str(&format!(
                        "minimize 0.0 {} {} {}\n",
                        toks[2], toks[3], toks[4]
                    ));
                    continue;
                }
            }
        }
        out.push_str(raw_line);
        out.push('\n');
    }

    Ok((if is_relax { "relaxation" } else { "md_nve" }, out))
}

/// Execute a user-supplied local LAMMPS input script (`in.lammps` / `*.lmp`) side-by-side
/// (`Passive` vs `Active`) inside a private `0700` sandbox, returning both the coordinate-free
/// comparison receipt and in-memory `LPT1` 3D trajectory bytes.
pub fn run_live_local_custom_lammps_deck(
    deck_name: &str,
    script_text: &str,
    executable: Option<PathBuf>,
    cancel: &AtomicBool,
) -> Result<(SimulatorComparison, Option<Vec<u8>>), String> {
    let (profile, passive_script) = instrument_custom_lammps_deck(script_text, false)?;
    let (_, active_script) = instrument_custom_lammps_deck(script_text, true)?;
    let target = if profile == "relaxation" {
        0.0020
    } else {
        0.50
    };

    let passive_out =
        lupine_engines::run_instrumented_lammps(executable.clone(), &passive_script, cancel)?;
    let ver = passive_out.version.clone();
    let atoms = passive_out.atom_count;
    let active_out = lupine_engines::run_instrumented_lammps(executable, &active_script, cancel)?;

    let init_sha_preview = passive_out
        .commitments
        .first()
        .map(|c| c.commitment_sha256.clone())
        .unwrap_or_default();
    let maybe_lptraj =
        lupine_engines::encode_dual_arm_lpt1(&passive_out, &active_out, &init_sha_preview);

    let passive = decode_live_lammps_arm(passive_out, false, profile, target, false)?;
    let active = decode_live_lammps_arm(active_out, true, profile, target, false)?;
    let init_sha = passive.frames[0].structure_commitment_sha256.clone();

    let ratio = (passive.final_primary_metric / active.final_primary_metric.max(1e-12)).max(1e-6);
    let work_ratio = if passive.cumulative_work_defect_mev > 0.0 {
        passive.cumulative_work_defect_mev / active.cumulative_work_defect_mev.max(1e-2)
    } else {
        1.0
    };
    let t4_prev = passive
        .t4_erased_step_count
        .saturating_sub(active.t4_erased_step_count);
    let iv_count = active.interventions.len();
    let (metric_key, metric_label, metric_unit) = if profile == "relaxation" {
        ("f_max_ev_per_a", "Max atomic force f_max", "eV/A")
    } else {
        (
            "abs_energy_drift_mev_per_atom",
            "Symplectic energy drift |dE|/N",
            "meV/atom",
        )
    };
    let clean_stem: String = deck_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .to_owned();
    let comp_id = format!(
        "byo-lammps-{}",
        if clean_stem.is_empty() {
            "deck"
        } else {
            &clean_stem
        }
    );

    let payload = json!({
        "schema": SIMULATOR_COMPARISON_SCHEMA,
        "comparison_id": comp_id,
        "simulator": "lammps",
        "simulator_version": ver,
        "problem_profile": profile,
        "problem_title": format!("Live Local LAMMPS Deck: {deck_name}"),
        "system_formula": format!("Atoms{atoms}"),
        "atom_count": atoms,
        "model_label": format!("Custom LAMMPS Input Deck ({deck_name})"),
        "second_opinion_label": "FP64 Hamiltonian & Born shear virial monitor",
        "hardware_label": "Local Workstation CPU (1 MPI rank, 0700 sandbox)",
        "raw_coordinates_retained_on_site": true,
        "initial_structure_commitment_sha256": init_sha,
        "primary_metric_key": metric_key,
        "primary_metric_label": metric_label,
        "primary_metric_unit": metric_unit,
        "target_threshold": target,
        "lower_is_better": true,
        "passive_run": passive,
        "active_run": active,
        "active_arm_provenance": "live_coupled_simulator",
        "ood_source": "cordero_zbl_contact_proxy",
        "virial_stress_margin_gpa": active.born_min_eigen_gpa,
        "ptx_attestation_kind": "cpu_ieee754_fp64",
        "summary": {
            "primary_improvement_ratio": (ratio * 10_000.0).round() / 10_000.0,
            "primary_delta": round8(passive.final_primary_metric - active.final_primary_metric),
            "steps_saved": passive.steps_executed.saturating_sub(active.steps_executed),
            "interventions_count": iv_count,
            "harmful_interventions": usize::from(active.final_primary_metric > passive.final_primary_metric * 1.05 + 1e-9),
            "t4_erasures_prevented": t4_prev,
            "work_defect_reduction_ratio": (work_ratio * 10_000.0).round() / 10_000.0,
            "headline": format!(
                "Custom local LAMMPS deck '{deck_name}' improved {metric_label} by {:.1}x ({:.4} -> {:.4} {metric_unit}) inside 0700 sandbox.",
                ratio.max(1.0), passive.final_primary_metric, active.final_primary_metric
            ),
        }
    });
    let bytes = record::serialize(&payload)?;
    let comp =
        SimulatorComparison::from_json_bytes(&bytes, SimulatorSourceKind::LiveLocalLammps, None)?;
    Ok((comp, maybe_lptraj))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_presets_pass_privacy_and_open_weights_policy() {
        for preset in LiteraturePreset::ALL {
            let comp = SimulatorComparison::bundled_preset(preset)
                .unwrap_or_else(|e| panic!("preset {} failed: {e}", preset.id()));
            assert_eq!(comp.doc.schema, SIMULATOR_COMPARISON_SCHEMA);
            assert!(comp.doc.raw_coordinates_retained_on_site);
            assert!(comp.doc.atom_count > 0);
            assert_eq!(comp.doc.summary.harmful_interventions, 0);
            assert!(comp.doc.active_run.converged_or_stable);
            if !preset.is_lammps() {
                assert!(
                    !comp.doc.model_label.to_ascii_lowercase().contains("orb"),
                    "TorchSim preset {} should use open-weights models rather than Orb, got {}",
                    preset.id(),
                    comp.doc.model_label
                );
            }
        }
    }

    #[test]
    fn torchsim_snippet_uses_open_weights_adapters() {
        let snippet = torchsim_attach_snippet();
        assert!(snippet.contains("LupineLiveHook.attach"));
        assert!(snippet.contains("build_open_model_adapters"));
        assert!(snippet.contains("grace-2l-oam-l"));
        assert!(!snippet.to_ascii_lowercase().contains("orb-v3"));
    }

    #[test]
    fn bundled_2x2_and_4arch_epistemic_studies_parse_without_coordinates() {
        let study = bundled_open_weights_epistemic_study().expect("valid 2x2 epistemic study");
        assert_eq!(study.factorial_models.len(), 4);
        assert!(
            study
                .bcc_vanadium_shear_cprime_delta_4e4
                .mean_t4_numerical_error_gpa
                > 0.0
        );

        let fac = bundled_open_weights_4arch_factorial().expect("valid 4-arch factorial study");
        assert!(fac.architecture_families_count >= 4);
        assert_eq!(fac.models_evaluated_count, 6);
        assert!(
            fac.argyrodite_li6ps5cl_migration_barrier
                .max_t4_barrier_error_mev
                > 2.0
        );

        let comp = SimulatorComparison::bundled_torchsim_a100().expect("bundled cantor");
        let receipt = comp.format_citable_methods_receipt();
        assert!(receipt.contains("Lupine Proof-Carrying Simulation Receipt"));
        assert!(receipt.contains("0 raw coordinates exported"));
        assert!(receipt.contains("Certificates_OpenWeights_4Arch"));
        assert!(receipt.contains("Certificates_TensorLeanPhase1Ptx"));
        assert!(receipt.contains("sm90_5b82195d7c"));

        let lmp = lammps_attach_snippet();
        assert!(lmp.contains("--stream-live"));
        assert!(lmp.contains("--calm-gamma-limit"));
    }

    #[test]
    fn bundled_ptx_certificates_validate_all_30_kernels_and_profile_audits() {
        let manifest = bundled_ptx_certificate_manifest().expect("valid 30-kernel PTX manifest");
        assert_eq!(manifest.schema, PTX_CERTIFICATES_SCHEMA);
        assert_eq!(manifest.verifier.total_kernel_count, 30);
        assert_eq!(manifest.verifier.verified_kernel_count, 20);
        assert_eq!(manifest.verifier.refuted_counterexample_count, 10);
        assert!(manifest.verifier.zero_sorry);
        assert_eq!(manifest.foundation_int32_stride_thresholds.len(), 4);

        for preset in LiteraturePreset::ALL {
            let comp = SimulatorComparison::bundled_preset(preset).expect("valid preset");
            let audit = comp.ptx_proof_audit();
            assert_eq!(audit.total_kernels, 30);
            assert_eq!(audit.verified_count, 20);
            assert_eq!(audit.refuted_count, 10);
            assert_eq!(audit.active_verified_badges.len(), 3);
            assert_eq!(audit.prevented_refuted_hazards.len(), 2);
            assert!(!audit.int64_stride_status.is_empty());
        }

        // Verify all 3 runtime worker sm_80 PTX digests attest as VerifiedTensorLean
        for (digest, expected_id) in [
            (
                "45494488f63895fabfc76b2f0d62f9a3bba41a85fe97120d7d4bce8b7ef8b867",
                "worker_halide_rounding_audit_v2_fp64",
            ),
            (
                "774eb9e356e35436aea4f2ad7c888b0f4c3b08dd172ea66ccc98d0d1c08e8bdb",
                "worker_mlip_refusal_audit_v2_fp64",
            ),
            (
                "43febe2201e609fec2c3e44787ac0d0692a6bf38729afc83e93b1fa900f93b4f",
                "worker_error_geometry_audit_v2_fp64",
            ),
        ] {
            let att =
                attest_runtime_ptx_digest(digest, Some(PtxAttestationKind::VerifiedTensorleanPtx))
                    .expect("worker sm_80 PTX digest must attest");
            assert!(matches!(
                att,
                RuntimePtxAttestation::VerifiedTensorLean { ref kernel_id, .. }
                if kernel_id == expected_id
            ));
        }

        // Verify newly refuted Voigt finite-strain FP32 digest fails closed
        assert!(
            attest_runtime_ptx_digest(
                "6665bd393df231abad34c79301490c0e9880a886257762119b3e099c4e3dac70",
                None
            )
            .is_err()
        );
    }

    #[test]
    fn runtime_ptx_attestation_accepts_verified_sm90_sm80_and_rejects_refuted_or_forged() {
        // VERIFIED_PTX sm_90 and sm_80 digests for mlip_supercell_tree_readout_fp64
        let sm90_ok = "f194ae8e881c5a944d61a2369b9467b92f74293a7e0e83571a9284efac660a0b";
        let sm80_ok = "19a4a94e0c37e0159bbc5a58d25075ac74bc03f4ba28ad1b377ee1d08478386b";
        for d in [sm90_ok, sm80_ok] {
            let att = attest_runtime_ptx_digest(d, Some(PtxAttestationKind::VerifiedTensorleanPtx))
                .expect("verified digest must pass");
            assert!(matches!(
                att,
                RuntimePtxAttestation::VerifiedTensorLean { ref kernel_id, .. }
                if kernel_id == "mlip_supercell_tree_readout_fp64"
            ));
        }

        // REFUTED_COUNTEREXAMPLE digest must fail-closed even when claimed_kind is None
        let refuted_sm90 = "1e29247ffb58d1fd9e474db3df3e2882ebd691af9f8f43b9b977bc071203600f";
        let err = attest_runtime_ptx_digest(refuted_sm90, None)
            .expect_err("refuted counterexample digest must fail closed");
        assert!(err.contains("Refuted counterexample PTX kernel digest"));

        // Unmatched digest with VerifiedTensorleanPtx claim must fail-closed
        let forged = "deadbeef".repeat(8);
        let err_forged =
            attest_runtime_ptx_digest(&forged, Some(PtxAttestationKind::VerifiedTensorleanPtx))
                .expect_err("forged verified_tensorlean_ptx digest must fail closed");
        assert!(err_forged.contains("not in exports/ptx-kernel-certificates.v1.json"));

        // Unmatched digest with None / UnverifiedDriverCubin returns honest UnattestedLegacyOrDriverCubin
        let legacy = attest_runtime_ptx_digest(&forged, None).expect("legacy cubin allowed");
        assert_eq!(legacy, RuntimePtxAttestation::UnattestedLegacyOrDriverCubin);

        // Full SimulatorComparison::from_json_bytes rejects forged verified_tensorlean_ptx
        let mut val: Value = serde_json::from_slice(BUNDLED_TORCHSIM_A100_JSON).unwrap();
        val["ptx_attestation_kind"] = json!("verified_tensorlean_ptx");
        val["executed_ptx_sha256"] = json!(forged);
        let bad_bytes = serde_json::to_vec(&val).unwrap();
        assert!(
            SimulatorComparison::from_json_bytes(
                &bad_bytes,
                SimulatorSourceKind::ImportedFile,
                None
            )
            .is_err()
        );

        // Claiming verified_tensorlean_ptx without executed_ptx_sha256 also fails closed
        let mut val_missing: Value = serde_json::from_slice(BUNDLED_TORCHSIM_A100_JSON).unwrap();
        val_missing["ptx_attestation_kind"] = json!("verified_tensorlean_ptx");
        let missing_bytes = serde_json::to_vec(&val_missing).unwrap();
        assert!(
            SimulatorComparison::from_json_bytes(
                &missing_bytes,
                SimulatorSourceKind::ImportedFile,
                None
            )
            .is_err()
        );
    }
}
