#![forbid(unsafe_code)]
//! Multi-model cubic & general $6\times 6$ Kelvin anisotropic elastic Error Geometry,
//! 4-Tier First-Principles Paired-DFT Baseline Switcher (`PAW-PBE`, `PAW-r²SCAN`,
//! `Elk FP-LAPW All-Electron`, `300 K Ultrasonic`), Ribbon/Consensus Decoupling,
//! Mouhat–Coudert Born mechanical-stability screening, Taxonomy Type T4 finite-strain
//! second-difference precision analysis, and Partner Lab CSV / JSON workflows.

use crate::durable::EV_PER_A3_TO_GPA;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

pub const ERROR_GEOMETRY_CSV: &str = include_str!("../research/error_geometry_165.csv");
pub const ERROR_GEOMETRY_SHA256: &str =
    "011618c445a1c3a1e8d1a790e1c1cbaeb395c1150d0ea9fff9cef6a029f5040c";

pub const PAIRED_DFT_ANCHOR_JSON: &str =
    include_str!("../research/paired_dft_pbe_r2scan_15metal_elastic_anchor.json");

pub const LAB_EXAMPLE_CSV: &str = include_str!("../research/lab_geometry_try.csv");

/// Non-cubic $6\times 6$ Kelvin anisotropic elasticity partner-lab template (`12` cells across
/// `Ti` HCP, `ZrO2` tetragonal, and `LiFePO4` orthorhombic × 4 MLIPs, with `11/12` Mouhat–Coudert
/// Born-stable and `1` shear-unstable `ZrO2` checkpoint refused fail-closed).
pub const LAB_KELVIN_6X6_TEMPLATE_CSV: &str = "\
cell_id,element,structure,model_id,architecture,functional,cohort,a0_angstrom,supercell_k,coh_ev_per_atom,ref_c11_gpa,ref_c12_gpa,ref_c13_gpa,ref_c22_gpa,ref_c23_gpa,ref_c33_gpa,ref_c44_gpa,ref_c55_gpa,ref_c66_gpa,pred_c11_gpa,pred_c12_gpa,pred_c13_gpa,pred_c22_gpa,pred_c23_gpa,pred_c33_gpa,pred_c44_gpa,pred_c55_gpa,pred_c66_gpa
1,Ti,hcp,grace_2l_pbe,GRACE-2L,PBE,factorial_4x2,2.95,3,-5.42,162.4,92.0,69.0,162.4,69.0,180.7,46.7,46.7,35.2,171.2,86.4,68.2,171.2,68.2,188.5,43.8,43.8,42.4
2,Ti,hcp,grace_2l_r2scan,GRACE-2L,r2SCAN,factorial_4x2,2.95,3,-5.42,162.4,92.0,69.0,162.4,69.0,180.7,46.7,46.7,35.2,167.8,89.2,69.6,167.8,69.6,185.1,45.6,45.6,39.3
3,Ti,hcp,mace_mpa_0,MACE,PBE,factorial_4x2,2.95,3,-5.42,162.4,92.0,69.0,162.4,69.0,180.7,46.7,46.7,35.2,173.5,85.0,67.9,173.5,67.9,190.2,42.9,42.9,44.25
4,Ti,hcp,mace_matpes_r2scan,MACE,r2SCAN,factorial_4x2,2.95,3,-5.42,162.4,92.0,69.0,162.4,69.0,180.7,46.7,46.7,35.2,166.4,90.4,69.4,166.4,69.4,184.0,46.1,46.1,38.0
5,ZrO2,tetragonal,grace_2l_pbe,GRACE-2L,PBE,factorial_4x2,3.64,3,-9.18,327.0,100.0,62.0,327.0,62.0,264.0,59.0,59.0,64.0,312.0,106.0,65.5,312.0,65.5,251.0,52.0,52.0,60.5
6,ZrO2,tetragonal,grace_2l_r2scan,GRACE-2L,r2SCAN,factorial_4x2,3.64,3,-9.18,327.0,100.0,62.0,327.0,62.0,264.0,59.0,59.0,64.0,334.0,98.0,60.5,334.0,60.5,271.0,63.5,63.5,67.0
7,ZrO2,tetragonal,mace_mpa_0,MACE,PBE,factorial_4x2,3.64,3,-9.18,327.0,100.0,62.0,327.0,62.0,264.0,59.0,59.0,64.0,295.0,114.0,70.0,295.0,70.0,236.0,-8.5,-8.5,58.0
8,ZrO2,tetragonal,mace_matpes_r2scan,MACE,r2SCAN,factorial_4x2,3.64,3,-9.18,327.0,100.0,62.0,327.0,62.0,264.0,59.0,59.0,64.0,338.0,96.5,59.8,338.0,59.8,274.5,65.0,65.0,68.2
9,LiFePO4,orthorhombic,grace_2l_pbe,GRACE-2L,PBE,factorial_4x2,4.69,2,-6.85,138.8,72.8,52.5,198.0,45.8,173.0,36.8,47.6,49.6,129.4,75.2,54.1,186.5,47.2,164.0,33.5,44.2,46.1
10,LiFePO4,orthorhombic,grace_2l_r2scan,GRACE-2L,r2SCAN,factorial_4x2,4.69,2,-6.85,138.8,72.8,52.5,198.0,45.8,173.0,36.8,47.6,49.6,143.2,71.0,51.6,203.4,44.9,177.5,38.4,49.1,51.2
11,LiFePO4,orthorhombic,mace_mpa_0,MACE,PBE,factorial_4x2,4.69,2,-6.85,138.8,72.8,52.5,198.0,45.8,173.0,36.8,47.6,49.6,131.0,74.6,53.8,189.0,46.9,165.8,34.2,45.0,47.0
12,LiFePO4,orthorhombic,mace_matpes_r2scan,MACE,r2SCAN,factorial_4x2,4.69,2,-6.85,138.8,72.8,52.5,198.0,45.8,173.0,36.8,47.6,49.6,145.0,70.4,51.2,205.1,44.5,179.0,39.0,49.8,51.9
";

pub const GEOMETRY_STUDY_FORMAT: &str = "dev.lupine.error-geometry-study/v1";
const MAX_CUSTOM_CSV_BYTES: usize = 512 * 1024;
const MAX_CUSTOM_ROWS: usize = 4_096;

pub const STRAIN_DELTAS: [f64; 3] = [0.003, 0.001, 0.0005];
pub const GEOM_OFFSETS_EV: [i32; 3] = [0, -1_000, -10_000];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GeometryGauge {
    RelativeToRef,
    AbsoluteGpa,
    EigenStiffnessGpa,
}

impl GeometryGauge {
    pub const ALL: [Self; 3] = [
        Self::RelativeToRef,
        Self::AbsoluteGpa,
        Self::EigenStiffnessGpa,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::RelativeToRef => "Relative (ΔC / C_ref)",
            Self::AbsoluteGpa => "Voigt GPa (ΔC_ij)",
            Self::EigenStiffnessGpa => "Eigen GPa (ΔK / Kelvin λ)",
        }
    }

    pub fn axis_names(self) -> [&'static str; 3] {
        match self {
            Self::RelativeToRef => ["ΔC₁₁/C₁₁", "ΔC₁₂/C₁₂", "ΔC₄₄/C₄₄"],
            Self::AbsoluteGpa => ["ΔC₁₁ (GPa)", "ΔC₁₂ (GPa)", "ΔC₄₄ (GPa)"],
            Self::EigenStiffnessGpa => {
                ["ΔK bulk (GPa)", "ΔC′ tetragonal (GPa)", "ΔC₄₄ shear (GPa)"]
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GeometryCohort {
    All11,
    Factorial4x2,
    PbeOnly,
    R2ScanOnly,
}

impl GeometryCohort {
    pub const ALL: [Self; 4] = [
        Self::All11,
        Self::Factorial4x2,
        Self::PbeOnly,
        Self::R2ScanOnly,
    ];

    pub fn label(self, is_bundled_165: bool) -> &'static str {
        match (self, is_bundled_165) {
            (Self::All11, true) => "All 11 MLIPs",
            (Self::All11, false) => "All models",
            (Self::Factorial4x2, true) => "4×2 Factorial",
            (Self::Factorial4x2, false) => "Paired factorial",
            (Self::PbeOnly, true) => "PBE only (7)",
            (Self::PbeOnly, false) => "PBE only",
            (Self::R2ScanOnly, true) => "r²SCAN only (4)",
            (Self::R2ScanOnly, false) => "r²SCAN only",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CurvaturePrecision {
    Fp64SubtractFirst,
    Fp32RoundFirst,
}

impl CurvaturePrecision {
    pub fn label(self) -> &'static str {
        match self {
            Self::Fp64SubtractFirst => "64-bit curvature",
            Self::Fp32RoundFirst => "32-bit round-first",
        }
    }
}

/// First-principles / experimental reference baseline anchor for the 15-metal benchmark.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GeometryReferenceAnchor {
    #[default]
    UltrasonicExp300K,
    GpawPawPbe0K,
    GpawPawR2Scan0K,
    ElkFpLapwAllElectronPbe0K,
}

impl GeometryReferenceAnchor {
    pub const ALL: [Self; 4] = [
        Self::UltrasonicExp300K,
        Self::GpawPawPbe0K,
        Self::GpawPawR2Scan0K,
        Self::ElkFpLapwAllElectronPbe0K,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::UltrasonicExp300K => "300 K Ultrasonic Exp (15)",
            Self::GpawPawPbe0K => "0 K GPAW PAW-PBE (15)",
            Self::GpawPawR2Scan0K => "0 K GPAW PAW-r²SCAN (15)",
            Self::ElkFpLapwAllElectronPbe0K => "0 K Elk FP-LAPW AE (5)",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct GeometrySettings {
    pub gauge: GeometryGauge,
    pub cohort: GeometryCohort,
    pub precision: CurvaturePrecision,
    pub strain_delta: f64,
    pub energy_offset_ev: i32,
    #[serde(default)]
    pub reference_anchor: GeometryReferenceAnchor,
}

impl Default for GeometrySettings {
    fn default() -> Self {
        Self {
            gauge: GeometryGauge::RelativeToRef,
            cohort: GeometryCohort::All11,
            precision: CurvaturePrecision::Fp64SubtractFirst,
            strain_delta: 0.003,
            energy_offset_ev: 0,
            reference_anchor: GeometryReferenceAnchor::UltrasonicExp300K,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GeometrySourceKind {
    BundledBenchmark165,
    LabExample12,
    CustomLabCsv,
}

/// Paired reference & predicted $6\times 6$ symmetric Voigt stiffness matrices (in GPa) for
/// anisotropic non-cubic crystals (`hcp`, `tetragonal`, `orthorhombic`, `trigonal`, `monoclinic`, `triclinic`).
#[derive(Clone, Debug, PartialEq)]
pub struct AnisotropicVoigtPair {
    pub ref_voigt: [[f64; 6]; 6],
    pub pred_voigt: [[f64; 6]; 6],
}

#[derive(Clone, Debug, PartialEq)]
pub struct RawElasticCell {
    pub cell_id: usize,
    pub element: String,
    pub structure: String,
    pub model_id: String,
    pub architecture: String,
    pub functional: String,
    pub is_factorial_4x2: bool,
    pub a0_angstrom: f64,
    pub supercell_k: u32,
    pub coh_ev_per_atom: f64,
    pub ref_c11_gpa: f64,
    pub ref_c12_gpa: f64,
    pub ref_c44_gpa: f64,
    pub pred_c11_gpa: f64,
    pub pred_c12_gpa: f64,
    pub pred_c44_gpa: f64,
    pub anisotropic_voigt: Option<AnisotropicVoigtPair>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EvaluatedCell {
    pub raw: RawElasticCell,
    pub eval_c11_gpa: f64,
    pub eval_c12_gpa: f64,
    pub eval_c44_gpa: f64,
    pub eval_k_gpa: f64,
    pub eval_cprime_gpa: f64,
    pub fp64_mae_gpa: f64,
    pub fp32_t4_corruption_gpa: f64,
    pub born_min_eigen_gpa: f64,
    /// `c11 > 0 && c44 > 0 && c11 > |c12|` for cubic crystals, or Mouhat–Coudert
    /// `min_m lambda_m(K_6x6) > 0` for non-cubic anisotropic crystals.
    pub tier1_born_stable: bool,
    /// Full Voigt/Kelvin positive-definiteness (`K > 0 && C' > 0 && C44 > 0` for cubic;
    /// `min_m lambda_m(K_6x6) > 0` for anisotropic).
    pub voigt_born_stable: bool,
    pub residual_vec: [f64; 3],
    pub residual_vec_nd: Vec<f64>,
    pub kelvin_eigenvalues_gpa: Option<[f64; 6]>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ElementDiagnosis {
    pub regime_badge: String,
    pub dominant_mode: String,
    pub stability_note: String,
    pub lab_action: String,
}

/// 4-Tier First-Principles Paired-DFT epistemic attribution cell matching Lean's
/// `EpistemicFourTierDftAnchorCell` (`T4` FP32 numerical error -> `T2` MLIP vs matched DFT ->
/// `T1` XC shift PBE to r²SCAN -> 0 K r²SCAN to 300 K experiment + Elk FP-LAPW all-electron delta).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FourTierDftDecomposition {
    pub element: String,
    pub t4_fp32_error_gpa: f64,
    pub mlip_vs_matched_dft_gpa: f64,
    pub dft_xc_shift_pbe_to_r2scan_gpa: f64,
    pub dft_r2scan_to_exp_offset_gpa: f64,
    pub pbe_c11_gpa: f64,
    pub pbe_c12_gpa: f64,
    pub pbe_c44_gpa: f64,
    pub pbe_cprime_gpa: f64,
    pub r2scan_c11_gpa: f64,
    pub r2scan_c12_gpa: f64,
    pub r2scan_c44_gpa: f64,
    pub r2scan_cprime_gpa: f64,
    pub exp_cprime_gpa: f64,
    pub ae_fplapw_cprime_gpa: Option<f64>,
    pub ae_fplapw_minus_paw_cprime_gpa: Option<f64>,
    pub ae_fplapw_minus_paw_c44_gpa: Option<f64>,
    pub kgrid: [u32; 3],
    pub spin_protocol: String,
    pub pbe_magmom_mu_b: f64,
    pub r2scan_magmom_mu_b: f64,
    pub converged_magmom_mu_b: f64,
    pub spin_jump_note: Option<String>,
    pub coarse_kgrid_note: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ElementGeometryRow {
    pub element: String,
    pub structure: String,
    pub ref_c11_gpa: f64,
    pub ref_c12_gpa: f64,
    pub ref_c44_gpa: f64,
    pub ref_k_gpa: f64,
    pub ref_cprime_gpa: f64,
    pub total_models_in_cohort: usize,
    pub born_stable_models: usize,
    pub born_refused_models: usize,
    pub eigenvalues: [f64; 3],
    pub dominant_axis: [f64; 3],
    pub active_component_count: usize,
    pub kelvin_ref_eigenvalues_gpa: Option<[f64; 6]>,
    pub rank1_share: f64,
    pub participation_ratio: f64,
    pub mean_pairwise_cosine: f64,
    /// High rank-1 confinement (`>= 0.72`) alongside low/negative sign consensus (`< 0.50`).
    pub decoupled_ribbon: bool,
    pub mean_mae_gpa: f64,
    pub max_t4_corruption_gpa: f64,
    /// Mean `r2SCAN - PBE` C44 relative shift across paired models for this element.
    pub r2scan_minus_pbe_c44_rel: Option<f64>,
    pub four_tier_dft: Option<FourTierDftDecomposition>,
    pub diagnosis: ElementDiagnosis,
    pub cells: Vec<EvaluatedCell>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FactorialSummary {
    pub available: bool,
    pub label: String,
    pub s_functional: f64,
    pub s_architecture: f64,
    pub perm_p: Option<f64>,
    pub elements_used: usize,
    pub au_pc_delta: f64,
    pub pt_pc_delta: f64,
    pub ag_pc_delta: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GeometryStudy {
    pub source_kind: GeometrySourceKind,
    pub input_csv: String,
    pub input_sha256: String,
    pub settings: GeometrySettings,
    pub elements: Vec<ElementGeometryRow>,
    pub factorial: FactorialSummary,
    pub total_cells: usize,
    pub active_cohort_cells: usize,
    pub born_stable_cells: usize,
    pub born_refused_cells: usize,
    pub max_t4_corruption_gpa: f64,
    pub median_pr: f64,
    pub median_rank1_share: f64,
    pub decoupled_elements_count: usize,
}

fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

// ---------------------------------------------------------------------------
// 4-Tier Paired-DFT Anchor Schema & Lookup (`paired_dft_pbe_r2scan_15metal_elastic_anchor.json`)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Deserialize)]
struct PairedDftPawRow {
    element: String,
    #[serde(rename = "C11")]
    c11: f64,
    #[serde(rename = "C12")]
    c12: f64,
    #[serde(rename = "C44")]
    c44: f64,
    #[serde(rename = "Cprime")]
    cprime: f64,
    kgrid: [u32; 3],
    spin_protocol: String,
    #[serde(rename = "converged_magmom_muB")]
    converged_magmom_mu_b: f64,
}

#[derive(Clone, Debug, Deserialize)]
struct PairedDftPawBlock {
    results: Vec<PairedDftPawRow>,
}

#[derive(Clone, Debug, Deserialize)]
struct ElkAeRow {
    element: String,
    #[serde(rename = "C11")]
    c11: f64,
    #[serde(rename = "C12")]
    c12: f64,
    #[serde(rename = "C44")]
    c44: f64,
    #[serde(rename = "Cprime")]
    cprime: f64,
}

#[derive(Clone, Debug, Deserialize)]
struct ElkAeBlock {
    results: Vec<ElkAeRow>,
}

#[derive(Clone, Debug, Deserialize)]
struct ExpRefRow {
    #[serde(rename = "C11")]
    c11: f64,
    #[serde(rename = "C12")]
    c12: f64,
    #[serde(rename = "C44")]
    c44: f64,
}

#[derive(Clone, Debug, Deserialize)]
struct AeVsPawDiffRow {
    element: String,
    c44_diff_gpa: f64,
    cprime_diff_gpa: f64,
}

#[derive(Clone, Debug, Deserialize)]
struct AeVsPawBlock {
    per_element: Vec<AeVsPawDiffRow>,
}

#[derive(Clone, Debug, Deserialize)]
struct R2bClosureBlock {
    all_electron_fplapw_vs_paw_crosscheck: AeVsPawBlock,
}

#[derive(Clone, Debug, Deserialize)]
struct KgridAuditRow {
    element: String,
    functional: String,
    coarse_kgrid: [u32; 3],
    #[serde(rename = "coarse_C44_gpa")]
    coarse_c44_gpa: f64,
    converged_kgrid: [u32; 3],
    #[serde(rename = "converged_C44_gpa")]
    converged_c44_gpa: f64,
}

#[derive(Clone, Debug, Deserialize)]
struct PairedDftAnchorDoc {
    schema: String,
    dft_paw_pbe: PairedDftPawBlock,
    dft_paw_r2scan: PairedDftPawBlock,
    all_electron_fplapw_pbe_crosscheck: ElkAeBlock,
    experimental_reference_simmons_wang_gpa: BTreeMap<String, ExpRefRow>,
    r2b_and_four_tier_closure: R2bClosureBlock,
    sp_and_kohn_kgrid_convergence_audit: Vec<KgridAuditRow>,
}

fn parse_paired_dft_anchor_doc() -> Result<PairedDftAnchorDoc, String> {
    let doc: PairedDftAnchorDoc = serde_json::from_str(PAIRED_DFT_ANCHOR_JSON)
        .map_err(|e| format!("Invalid bundled paired-DFT 15-metal anchor JSON: {e}"))?;
    if doc.schema != "dev.lupine.paired-dft-pbe-r2scan-15metal-elastic-anchor/v1" {
        return Err(format!(
            "Unexpected paired-DFT anchor schema '{}'.",
            doc.schema
        ));
    }
    Ok(doc)
}

// ---------------------------------------------------------------------------
// General Pure-Rust Symmetric Jacobi Eigensolver (`1 <= n <= 21`) & 6x6 Kelvin Tensor
// ---------------------------------------------------------------------------

/// Pure-Rust `#![forbid(unsafe_code)]` cyclic Jacobi symmetric $n\times n$ eigensolver
/// (`1 <= n <= 21`), returning `(eigenvalues, eigenvectors)` sorted descending by signed
/// eigenvalue (`λ_0 >= λ_1 >= ... >= λ_{n-1}`).
///
/// Unlike covariance-only helpers, signed negative eigenvalues are preserved un-clamped so
/// Mouhat–Coudert general Born mechanical instabilities (`min_m λ_m <= 0`) are detected exactly.
pub fn eigen_sym_nxn(matrix: &[f64], n: usize) -> (Vec<f64>, Vec<Vec<f64>>) {
    assert!(
        (1..=21).contains(&n) && matrix.len() == n * n,
        "eigen_sym_nxn requires 1 <= n <= 21 and matrix.len() == n * n"
    );
    if n == 1 {
        return (vec![matrix[0]], vec![vec![1.0]]);
    }

    let mut a = vec![0.0_f64; n * n];
    for i in 0..n {
        a[i * n + i] = matrix[i * n + i];
        for j in (i + 1)..n {
            let sym = 0.5 * (matrix[i * n + j] + matrix[j * n + i]);
            a[i * n + j] = sym;
            a[j * n + i] = sym;
        }
    }

    let mut v = vec![0.0_f64; n * n];
    for i in 0..n {
        v[i * n + i] = 1.0;
    }

    for _sweep in 0..64 {
        let mut max_off = 0.0_f64;
        for p in 0..n {
            for q in (p + 1)..n {
                let apq = a[p * n + q];
                let abs_apq = apq.abs();
                if abs_apq > max_off {
                    max_off = abs_apq;
                }
                let thresh = 1e-16 * (a[p * n + p].abs() + a[q * n + q].abs()).max(1e-30);
                if abs_apq <= thresh {
                    a[p * n + q] = 0.0;
                    a[q * n + p] = 0.0;
                    continue;
                }
                let tau = (a[q * n + q] - a[p * n + p]) / (2.0 * apq);
                let t = if tau >= 0.0 {
                    1.0 / (tau + (1.0 + tau * tau).sqrt())
                } else {
                    -1.0 / (-tau + (1.0 + tau * tau).sqrt())
                };
                let c = 1.0 / (1.0 + t * t).sqrt();
                let s = t * c;

                a[p * n + p] -= t * apq;
                a[q * n + q] += t * apq;
                a[p * n + q] = 0.0;
                a[q * n + p] = 0.0;

                for r in 0..n {
                    if r != p && r != q {
                        let arp = a[r * n + p];
                        let arq = a[r * n + q];
                        let new_rp = c * arp - s * arq;
                        let new_rq = s * arp + c * arq;
                        a[r * n + p] = new_rp;
                        a[p * n + r] = new_rp;
                        a[r * n + q] = new_rq;
                        a[q * n + r] = new_rq;
                    }
                }

                for r in 0..n {
                    let vrp = v[r * n + p];
                    let vrq = v[r * n + q];
                    v[r * n + p] = c * vrp - s * vrq;
                    v[r * n + q] = s * vrp + c * vrq;
                }
            }
        }
        if max_off <= 1e-15 {
            break;
        }
    }

    let mut pairs: Vec<(f64, Vec<f64>)> = (0..n)
        .map(|col| {
            let eig = a[col * n + col];
            let vec_col = (0..n).map(|row| v[row * n + col]).collect();
            (eig, vec_col)
        })
        .collect();
    pairs.sort_by(|x, y| y.0.total_cmp(&x.0));

    let eigenvalues = pairs.iter().map(|(e, _)| *e).collect();
    let eigenvectors = pairs.into_iter().map(|(_, vec_col)| vec_col).collect();
    (eigenvalues, eigenvectors)
}

/// Construct the true $6\times 6$ Kelvin stiffness tensor $K_{ij} = w_i w_j C_{ij}$
/// ($w = [1, 1, 1, \sqrt{2}, \sqrt{2}, \sqrt{2}]$) whose eigenvalues are 4th-rank coordinate-frame
/// rotation invariants in GPa.
pub fn build_kelvin_6x6(voigt: &[[f64; 6]; 6]) -> [f64; 36] {
    let s2 = std::f64::consts::SQRT_2;
    let w = [1.0, 1.0, 1.0, s2, s2, s2];
    let mut kelvin = [0.0_f64; 36];
    for i in 0..6 {
        for j in 0..6 {
            kelvin[i * 6 + j] = w[i] * w[j] * voigt[i][j];
        }
    }
    kelvin
}

/// Compute the 6 sorted Kelvin stiffness eigenvalues (`λ_0 >= ... >= λ_5` in GPa) for a $6\times 6$
/// Voigt matrix. Mouhat–Coudert general Born mechanical stability holds iff `λ_5 > 0`.
pub fn kelvin_6x6_eigenvalues_gpa(voigt: &[[f64; 6]; 6]) -> [f64; 6] {
    let k = build_kelvin_6x6(voigt);
    let (eigs, _) = eigen_sym_nxn(&k, 6);
    [eigs[0], eigs[1], eigs[2], eigs[3], eigs[4], eigs[5]]
}

fn is_non_cubic_structure(structure: &str) -> bool {
    matches!(
        structure,
        "hcp" | "tetragonal" | "orthorhombic" | "trigonal" | "monoclinic" | "triclinic"
    )
}

/// Active independent Voigt `(row, col, label)` stiffness components for a non-cubic crystal class.
pub fn independent_voigt_components(
    structure: &str,
    voigt: &[[f64; 6]; 6],
) -> Vec<(usize, usize, &'static str)> {
    match structure {
        "hcp" => vec![
            (0, 0, "C₁₁"),
            (0, 1, "C₁₂"),
            (0, 2, "C₁₃"),
            (2, 2, "C₃₃"),
            (3, 3, "C₄₄"),
        ],
        "tetragonal" => {
            let mut v = vec![
                (0, 0, "C₁₁"),
                (0, 1, "C₁₂"),
                (0, 2, "C₁₃"),
                (2, 2, "C₃₃"),
                (3, 3, "C₄₄"),
                (5, 5, "C₆₆"),
            ];
            if voigt[0][5].abs() > 1e-9 {
                v.push((0, 5, "C₁₆"));
            }
            v
        }
        "trigonal" => {
            let mut v = vec![
                (0, 0, "C₁₁"),
                (0, 1, "C₁₂"),
                (0, 2, "C₁₃"),
                (2, 2, "C₃₃"),
                (3, 3, "C₄₄"),
                (0, 3, "C₁₄"),
            ];
            if voigt[0][4].abs() > 1e-9 {
                v.push((0, 4, "C₁₅"));
            }
            v
        }
        "orthorhombic" => vec![
            (0, 0, "C₁₁"),
            (1, 1, "C₂₂"),
            (2, 2, "C₃₃"),
            (0, 1, "C₁₂"),
            (0, 2, "C₁₃"),
            (1, 2, "C₂₃"),
            (3, 3, "C₄₄"),
            (4, 4, "C₅₅"),
            (5, 5, "C₆₆"),
        ],
        "monoclinic" => vec![
            (0, 0, "C₁₁"),
            (1, 1, "C₂₂"),
            (2, 2, "C₃₃"),
            (0, 1, "C₁₂"),
            (0, 2, "C₁₃"),
            (1, 2, "C₂₃"),
            (3, 3, "C₄₄"),
            (4, 4, "C₅₅"),
            (5, 5, "C₆₆"),
            (0, 4, "C₁₅"),
            (1, 4, "C₂₅"),
            (2, 4, "C₃₅"),
            (3, 5, "C₄₆"),
        ],
        _ => {
            // Triclinic: all 21 upper-triangular stiffness components.
            const LABELS: [[&str; 6]; 6] = [
                ["C₁₁", "C₁₂", "C₁₃", "C₁₄", "C₁₅", "C₁₆"],
                ["C₁₂", "C₂₂", "C₂₃", "C₂₄", "C₂₅", "C₂₆"],
                ["C₁₃", "C₂₃", "C₃₃", "C₃₄", "C₃₅", "C₃₆"],
                ["C₁₄", "C₂₄", "C₃₄", "C₄₄", "C₄₅", "C₄₆"],
                ["C₁₅", "C₂₅", "C₃₅", "C₄₅", "C₅₅", "C₅₆"],
                ["C₁₆", "C₂₆", "C₃₆", "C₄₆", "C₅₆", "C₆₆"],
            ];
            let mut v = Vec::with_capacity(21);
            for (i, row) in LABELS.iter().enumerate() {
                for (j, &lbl) in row.iter().enumerate().skip(i) {
                    v.push((i, j, lbl));
                }
            }
            v
        }
    }
}

/// Detect whether raw bytes look like a cubic or $6\times 6$ Kelvin elastic error-geometry CSV
/// (rather than a 2-column energy-pair CSV).
pub fn is_geometry_csv(bytes: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    let Some(first_line) = text.lines().find(|l| {
        let t = l.trim();
        !t.is_empty() && !t.starts_with('#')
    }) else {
        return false;
    };
    let cols: Vec<String> = first_line
        .split(',')
        .map(|s| s.trim().to_ascii_lowercase())
        .collect();
    let has_ref = cols.iter().any(|c| c == "ref_c11_gpa" || c == "ref_c11");
    let has_pred = cols.iter().any(|c| c == "pred_c11_gpa" || c == "pred_c11");
    has_ref && has_pred
}

/// Detect whether raw bytes look like a saved `dev.lupine.error-geometry-study/v1` JSON file.
pub fn is_geometry_study_json(bytes: &[u8]) -> bool {
    let Ok(val) = serde_json::from_slice::<serde_json::Value>(bytes) else {
        return false;
    };
    val.get("format").and_then(|v| v.as_str()) == Some(GEOMETRY_STUDY_FORMAT)
}

fn infer_functional(explicit: Option<&str>, model_id: &str) -> String {
    if let Some(f) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
        let low = f.to_ascii_lowercase();
        if low == "pbe" {
            return "PBE".into();
        }
        if low == "r2scan" || low == "r²scan" {
            return "r2SCAN".into();
        }
        return f.to_owned();
    }
    let low = model_id.to_ascii_lowercase();
    if low.contains("r2scan") {
        "r2SCAN".into()
    } else if low.contains("pbe") {
        "PBE".into()
    } else {
        "unspecified".into()
    }
}

const OFF_DIAG_TAGS: [(usize, usize, &str, &str); 12] = [
    (0, 3, "ref_c14_gpa", "pred_c14_gpa"),
    (0, 4, "ref_c15_gpa", "pred_c15_gpa"),
    (0, 5, "ref_c16_gpa", "pred_c16_gpa"),
    (1, 3, "ref_c24_gpa", "pred_c24_gpa"),
    (1, 4, "ref_c25_gpa", "pred_c25_gpa"),
    (1, 5, "ref_c26_gpa", "pred_c26_gpa"),
    (2, 3, "ref_c34_gpa", "pred_c34_gpa"),
    (2, 4, "ref_c35_gpa", "pred_c35_gpa"),
    (2, 5, "ref_c36_gpa", "pred_c36_gpa"),
    (3, 4, "ref_c45_gpa", "pred_c45_gpa"),
    (3, 5, "ref_c46_gpa", "pred_c46_gpa"),
    (4, 5, "ref_c56_gpa", "pred_c56_gpa"),
];

pub fn parse_cells_from_csv(csv_text: &str) -> Result<Vec<RawElasticCell>, String> {
    if csv_text.len() > MAX_CUSTOM_CSV_BYTES {
        return Err("Elastic geometry CSV exceeds the 512 KiB limit.".into());
    }
    let mut lines = csv_text.lines().filter(|l| {
        let t = l.trim();
        !t.is_empty() && !t.starts_with('#')
    });
    let header = lines
        .next()
        .ok_or_else(|| "Elastic geometry CSV is empty.".to_string())?;
    let cols: Vec<String> = header
        .split(',')
        .map(|s| s.trim().to_ascii_lowercase())
        .collect();

    let find_any = |names: &[&str]| -> Option<usize> {
        names
            .iter()
            .find_map(|&target| cols.iter().position(|h| h == target))
    };
    let req_any = |names: &[&str], label: &str| -> Result<usize, String> {
        find_any(names).ok_or_else(|| {
            format!(
                "Missing '{label}' column in elastic CSV. Required columns: element (or material), model_id, ref_c11_gpa, ref_c12_gpa, ref_c44_gpa, pred_c11_gpa, pred_c12_gpa, pred_c44_gpa."
            )
        })
    };

    let i_id = find_any(&["cell_id", "id"]);
    let i_el = req_any(&["element", "material", "phase", "system"], "element")?;
    let i_st = find_any(&["structure", "lattice", "crystal"]);
    let i_mod = req_any(&["model_id", "model", "checkpoint"], "model_id")?;
    let i_arch = find_any(&["architecture", "arch", "family"]);
    let i_func = find_any(&["functional", "xc", "reference_functional"]);
    let i_coh_kind = find_any(&["cohort", "group"]);
    let i_a0 = find_any(&["a0_angstrom", "a0"]);
    let i_k = find_any(&["supercell_k", "k_supercell"]);
    let i_coh = find_any(&["coh_ev_per_atom", "e_per_atom_ev"]);
    let i_r11 = req_any(&["ref_c11_gpa", "ref_c11"], "ref_c11_gpa")?;
    let i_r12 = req_any(&["ref_c12_gpa", "ref_c12"], "ref_c12_gpa")?;
    let i_r44 = req_any(&["ref_c44_gpa", "ref_c44"], "ref_c44_gpa")?;
    let i_p11 = req_any(&["pred_c11_gpa", "pred_c11"], "pred_c11_gpa")?;
    let i_p12 = req_any(&["pred_c12_gpa", "pred_c12"], "pred_c12_gpa")?;
    let i_p44 = req_any(&["pred_c44_gpa", "pred_c44"], "pred_c44_gpa")?;

    // Optional 6x6 anisotropic Voigt columns
    let i_r13 = find_any(&["ref_c13_gpa", "ref_c13"]);
    let i_r22 = find_any(&["ref_c22_gpa", "ref_c22"]);
    let i_r23 = find_any(&["ref_c23_gpa", "ref_c23"]);
    let i_r33 = find_any(&["ref_c33_gpa", "ref_c33"]);
    let i_r55 = find_any(&["ref_c55_gpa", "ref_c55"]);
    let i_r66 = find_any(&["ref_c66_gpa", "ref_c66"]);

    let i_p13 = find_any(&["pred_c13_gpa", "pred_c13"]);
    let i_p22 = find_any(&["pred_c22_gpa", "pred_c22"]);
    let i_p23 = find_any(&["pred_c23_gpa", "pred_c23"]);
    let i_p33 = find_any(&["pred_c33_gpa", "pred_c33"]);
    let i_p55 = find_any(&["pred_c55_gpa", "pred_c55"]);
    let i_p66 = find_any(&["pred_c66_gpa", "pred_c66"]);

    let off_diag_cols: Vec<(usize, usize, Option<usize>, Option<usize>)> = OFF_DIAG_TAGS
        .iter()
        .map(|&(r, c, r_tag, p_tag)| {
            let r_short = r_tag.trim_end_matches("_gpa");
            let p_short = p_tag.trim_end_matches("_gpa");
            (
                r,
                c,
                find_any(&[r_tag, r_short]),
                find_any(&[p_tag, p_short]),
            )
        })
        .collect();

    let has_aniso_columns = [
        i_r13, i_r22, i_r23, i_r33, i_r55, i_r66, i_p13, i_p22, i_p23, i_p33, i_p55, i_p66,
    ]
    .into_iter()
    .any(|o| o.is_some())
        || off_diag_cols
            .iter()
            .any(|&(_, _, ro, po)| ro.is_some() || po.is_some());

    let min_cols = *[i_el, i_mod, i_r11, i_r12, i_r44, i_p11, i_p12, i_p44]
        .iter()
        .max()
        .unwrap()
        + 1;

    let mut out = Vec::new();
    for (row_no, line) in lines.enumerate() {
        if out.len() >= MAX_CUSTOM_ROWS {
            return Err(format!(
                "Elastic geometry CSV exceeds the {MAX_CUSTOM_ROWS}-row limit."
            ));
        }
        let parts: Vec<&str> = line.split(',').map(str::trim).collect();
        if parts.len() < min_cols {
            return Err(format!(
                "Malformed row {} in elastic CSV (expected at least {min_cols} columns, got {}).",
                row_no + 1,
                parts.len()
            ));
        }
        let pf = |i: usize, name: &str| -> Result<f64, String> {
            let v = parts[i]
                .parse::<f64>()
                .map_err(|_| format!("Invalid number for '{name}' at row {}.", row_no + 1))?;
            if !v.is_finite() {
                return Err(format!(
                    "Non-finite number for '{name}' at row {}.",
                    row_no + 1
                ));
            }
            Ok(v)
        };
        let get_opt = |opt_i: Option<usize>| -> Option<&str> {
            opt_i
                .and_then(|i| parts.get(i).copied())
                .filter(|s| !s.is_empty())
        };
        let pf_opt = |opt_i: Option<usize>, name: &str| -> Result<Option<f64>, String> {
            match get_opt(opt_i) {
                Some(s) => {
                    let v = s.parse::<f64>().map_err(|_| {
                        format!("Invalid number for '{name}' at row {}.", row_no + 1)
                    })?;
                    if !v.is_finite() {
                        return Err(format!(
                            "Non-finite number for '{name}' at row {}.",
                            row_no + 1
                        ));
                    }
                    Ok(Some(v))
                }
                None => Ok(None),
            }
        };

        let cell_id = match get_opt(i_id) {
            Some(s) => s
                .parse::<usize>()
                .map_err(|_| format!("Invalid integer cell_id at row {}.", row_no + 1))?,
            None => row_no + 1,
        };
        let element = parts[i_el].to_owned();
        let model_id = parts[i_mod].to_owned();
        if element.is_empty() || element.len() > 24 {
            return Err(format!(
                "Material name at row {} must be 1..24 characters.",
                row_no + 1
            ));
        }
        if model_id.is_empty() || model_id.len() > 40 {
            return Err(format!(
                "Model identifier at row {} must be 1..40 characters.",
                row_no + 1
            ));
        }
        let structure = match get_opt(i_st).map(|s| s.to_ascii_lowercase()) {
            Some(s)
                if matches!(
                    s.as_str(),
                    "fcc"
                        | "bcc"
                        | "hcp"
                        | "tetragonal"
                        | "orthorhombic"
                        | "trigonal"
                        | "monoclinic"
                        | "triclinic"
                ) =>
            {
                s
            }
            Some(other) => {
                return Err(format!(
                    "Unsupported crystal structure '{other}' at row {} (use fcc, bcc, hcp, tetragonal, orthorhombic, trigonal, monoclinic, or triclinic).",
                    row_no + 1
                ));
            }
            None => {
                if has_aniso_columns {
                    "orthorhombic".into()
                } else {
                    "fcc".into()
                }
            }
        };
        let architecture = get_opt(i_arch).unwrap_or(&model_id).to_owned();
        let functional = infer_functional(get_opt(i_func), &model_id);
        let explicit_factorial = get_opt(i_coh_kind).map(|c| c == "factorial_4x2");

        let a0_angstrom = match i_a0.and_then(|i| parts.get(i)).filter(|s| !s.is_empty()) {
            Some(_) => pf(i_a0.unwrap(), "a0_angstrom")?,
            None => 3.60,
        };
        let supercell_k = match get_opt(i_k) {
            Some(s) => s
                .parse::<u32>()
                .map_err(|_| format!("Invalid supercell_k integer at row {}.", row_no + 1))?,
            None => 3,
        };
        let coh_ev_per_atom = match i_coh.and_then(|i| parts.get(i)).filter(|s| !s.is_empty()) {
            Some(_) => pf(i_coh.unwrap(), "coh_ev_per_atom")?,
            None => -4.50,
        };
        if !(0.5..=30.0).contains(&a0_angstrom) || supercell_k == 0 || supercell_k > 64 {
            return Err(format!(
                "Out-of-range supercell parameters (a0_angstrom in 0.5..30, supercell_k in 1..64) at row {}.",
                row_no + 1
            ));
        }

        let ref_c11_gpa = pf(i_r11, "ref_c11_gpa")?;
        let ref_c12_gpa = pf(i_r12, "ref_c12_gpa")?;
        let ref_c44_gpa = pf(i_r44, "ref_c44_gpa")?;
        let pred_c11_gpa = pf(i_p11, "pred_c11_gpa")?;
        let pred_c12_gpa = pf(i_p12, "pred_c12_gpa")?;
        let pred_c44_gpa = pf(i_p44, "pred_c44_gpa")?;

        let is_aniso = is_non_cubic_structure(&structure) || has_aniso_columns;
        let anisotropic_voigt = if is_aniso {
            let is_hex_like = matches!(structure.as_str(), "hcp" | "trigonal");
            let r13 = pf_opt(i_r13, "ref_c13_gpa")?.unwrap_or(ref_c12_gpa);
            let r22 = pf_opt(i_r22, "ref_c22_gpa")?.unwrap_or(ref_c11_gpa);
            let r23 = pf_opt(i_r23, "ref_c23_gpa")?.unwrap_or(r13);
            let r33 = pf_opt(i_r33, "ref_c33_gpa")?.unwrap_or(ref_c11_gpa);
            let r55 = pf_opt(i_r55, "ref_c55_gpa")?.unwrap_or(ref_c44_gpa);
            let r66 = pf_opt(i_r66, "ref_c66_gpa")?.unwrap_or(if is_hex_like {
                0.5 * (ref_c11_gpa - ref_c12_gpa)
            } else {
                ref_c44_gpa
            });

            let p13 = pf_opt(i_p13, "pred_c13_gpa")?.unwrap_or(pred_c12_gpa);
            let p22 = pf_opt(i_p22, "pred_c22_gpa")?.unwrap_or(pred_c11_gpa);
            let p23 = pf_opt(i_p23, "pred_c23_gpa")?.unwrap_or(p13);
            let p33 = pf_opt(i_p33, "pred_c33_gpa")?.unwrap_or(pred_c11_gpa);
            let p55 = pf_opt(i_p55, "pred_c55_gpa")?.unwrap_or(pred_c44_gpa);
            let p66 = pf_opt(i_p66, "pred_c66_gpa")?.unwrap_or(if is_hex_like {
                0.5 * (pred_c11_gpa - pred_c12_gpa)
            } else {
                pred_c44_gpa
            });

            let mut ref_v = [[0.0_f64; 6]; 6];
            let mut pred_v = [[0.0_f64; 6]; 6];
            let set_sym = |m: &mut [[f64; 6]; 6], i: usize, j: usize, val: f64| {
                m[i][j] = val;
                m[j][i] = val;
            };
            set_sym(&mut ref_v, 0, 0, ref_c11_gpa);
            set_sym(&mut ref_v, 1, 1, r22);
            set_sym(&mut ref_v, 2, 2, r33);
            set_sym(&mut ref_v, 3, 3, ref_c44_gpa);
            set_sym(&mut ref_v, 4, 4, r55);
            set_sym(&mut ref_v, 5, 5, r66);
            set_sym(&mut ref_v, 0, 1, ref_c12_gpa);
            set_sym(&mut ref_v, 0, 2, r13);
            set_sym(&mut ref_v, 1, 2, r23);

            set_sym(&mut pred_v, 0, 0, pred_c11_gpa);
            set_sym(&mut pred_v, 1, 1, p22);
            set_sym(&mut pred_v, 2, 2, p33);
            set_sym(&mut pred_v, 3, 3, pred_c44_gpa);
            set_sym(&mut pred_v, 4, 4, p55);
            set_sym(&mut pred_v, 5, 5, p66);
            set_sym(&mut pred_v, 0, 1, pred_c12_gpa);
            set_sym(&mut pred_v, 0, 2, p13);
            set_sym(&mut pred_v, 1, 2, p23);

            for &(r, c, ro, po) in &off_diag_cols {
                if let Some(rv) = pf_opt(ro, "ref_off_diag")? {
                    set_sym(&mut ref_v, r, c, rv);
                }
                if let Some(pv) = pf_opt(po, "pred_off_diag")? {
                    set_sym(&mut pred_v, r, c, pv);
                }
            }
            if structure == "trigonal" {
                let rc14 = ref_v[0][3];
                if get_opt(off_diag_cols[3].2).is_none() && rc14 != 0.0 {
                    set_sym(&mut ref_v, 1, 3, -rc14);
                }
                if get_opt(off_diag_cols[11].2).is_none() && rc14 != 0.0 {
                    set_sym(&mut ref_v, 4, 5, rc14);
                }
                let pc14 = pred_v[0][3];
                if get_opt(off_diag_cols[3].3).is_none() && pc14 != 0.0 {
                    set_sym(&mut pred_v, 1, 3, -pc14);
                }
                if get_opt(off_diag_cols[11].3).is_none() && pc14 != 0.0 {
                    set_sym(&mut pred_v, 4, 5, pc14);
                }
            }

            let ref_eigs = kelvin_6x6_eigenvalues_gpa(&ref_v);
            if ref_eigs[5] <= 0.0 {
                return Err(format!(
                    "Reference 6x6 Kelvin stiffness for '{element}' ({structure}) at row {} violates Mouhat-Coudert Born stability (min Kelvin eigenvalue {:.2} GPa <= 0).",
                    row_no + 1,
                    ref_eigs[5]
                ));
            }
            Some(AnisotropicVoigtPair {
                ref_voigt: ref_v,
                pred_voigt: pred_v,
            })
        } else {
            let ref_k = (ref_c11_gpa + 2.0 * ref_c12_gpa) / 3.0;
            let ref_cp = (ref_c11_gpa - ref_c12_gpa) * 0.5;
            if ref_k <= 0.0 || ref_cp <= 0.0 || ref_c44_gpa <= 0.0 {
                return Err(format!(
                    "Reference stiffness for '{element}' at row {} violates cubic Born mechanical stability (K={ref_k:.1}, C'={ref_cp:.1}, C44={ref_c44_gpa:.1} GPa must all be > 0).",
                    row_no + 1
                ));
            }
            None
        };

        out.push(RawElasticCell {
            cell_id,
            element,
            structure,
            model_id,
            architecture,
            functional,
            is_factorial_4x2: explicit_factorial.unwrap_or(false),
            a0_angstrom,
            supercell_k,
            coh_ev_per_atom,
            ref_c11_gpa,
            ref_c12_gpa,
            ref_c44_gpa,
            pred_c11_gpa,
            pred_c12_gpa,
            pred_c44_gpa,
            anisotropic_voigt,
        });
    }

    if out.is_empty() {
        return Err("Elastic geometry CSV contains zero data rows.".into());
    }

    if out.iter().all(|c| !c.is_factorial_4x2) {
        let mut arch_funcs: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for c in &out {
            if c.functional != "unspecified" {
                arch_funcs
                    .entry(c.architecture.clone())
                    .or_default()
                    .insert(c.functional.clone());
            }
        }
        for c in &mut out {
            if arch_funcs
                .get(&c.architecture)
                .is_some_and(|fs| fs.len() >= 2)
            {
                c.is_factorial_4x2 = true;
            }
        }
    }

    Ok(out)
}

pub fn parse_bundled_cells() -> Result<Vec<RawElasticCell>, String> {
    let actual_sha = sha256_hex(ERROR_GEOMETRY_CSV.as_bytes());
    if actual_sha != ERROR_GEOMETRY_SHA256 {
        return Err(format!(
            "Bundled error_geometry_165.csv SHA-256 mismatch (expected {ERROR_GEOMETRY_SHA256}, got {actual_sha})."
        ));
    }
    parse_cells_from_csv(ERROR_GEOMETRY_CSV)
}

fn evaluate_anisotropic_cell(
    raw: &RawElasticCell,
    aniso: &AnisotropicVoigtPair,
    settings: GeometrySettings,
) -> EvaluatedCell {
    let apc = match raw.structure.as_str() {
        "hcp" => 2.0,
        "orthorhombic" => 8.0,
        _ => 4.0,
    };
    let k = raw.supercell_k as f64;
    let k3 = k * k * k;
    let n_atoms = apc * k3;
    let v0 = raw.a0_angstrom.powi(3) * k3;
    let e0 = (n_atoms * raw.coh_ev_per_atom) + f64::from(settings.energy_offset_ev);
    let delta = settings.strain_delta;
    let v0_d2 = v0 * delta * delta;
    let den_4 = v0_d2 * 4.0;
    let two_e0 = e0 * 2.0;
    let e0_q = (e0 as f32) as f64;
    let two_e0_q = e0_q * 2.0;

    let mut eval_v = [[0.0_f64; 6]; 6];
    let mut fp32_t4_corruption_gpa = 0.0_f64;
    #[allow(clippy::needless_range_loop)]
    for i in 0..6 {
        for j in i..6 {
            let cij = aniso.pred_voigt[i][j];
            let de = ((cij * 2.0) / EV_PER_A3_TO_GPA) * v0_d2;
            let e_s = e0 + de;
            let c64 = (((e_s - two_e0) + e_s) / den_4) * EV_PER_A3_TO_GPA;
            let es_q = (e_s as f32) as f64;
            let c32 = (((es_q - two_e0_q) + es_q) / den_4) * EV_PER_A3_TO_GPA;
            fp32_t4_corruption_gpa = fp32_t4_corruption_gpa.max((c32 - c64).abs());
            let chosen = match settings.precision {
                CurvaturePrecision::Fp64SubtractFirst => {
                    if settings.energy_offset_ev == 0
                        && (settings.strain_delta - 0.003).abs() < 1e-12
                    {
                        cij
                    } else {
                        c64
                    }
                }
                CurvaturePrecision::Fp32RoundFirst => c32,
            };
            eval_v[i][j] = chosen;
            eval_v[j][i] = chosen;
        }
    }
    if matches!(raw.structure.as_str(), "hcp" | "trigonal") {
        let c66 = 0.5 * (eval_v[0][0] - eval_v[0][1]);
        eval_v[5][5] = c66;
    }

    let eval_eigs = kelvin_6x6_eigenvalues_gpa(&eval_v);
    let ref_eigs = kelvin_6x6_eigenvalues_gpa(&aniso.ref_voigt);
    let born_min_eigen_gpa = eval_eigs[5];
    let mouhat_coudert_stable = born_min_eigen_gpa > 0.0;

    let comps = independent_voigt_components(&raw.structure, &aniso.ref_voigt);
    let mut residual_vec_nd = Vec::with_capacity(comps.len().max(6));
    match settings.gauge {
        GeometryGauge::RelativeToRef => {
            for &(r, c, _) in &comps {
                let rv = aniso.ref_voigt[r][c];
                let ev = eval_v[r][c];
                residual_vec_nd.push((ev - rv) / rv.abs().max(1.0));
            }
        }
        GeometryGauge::AbsoluteGpa => {
            for &(r, c, _) in &comps {
                residual_vec_nd.push(eval_v[r][c] - aniso.ref_voigt[r][c]);
            }
        }
        GeometryGauge::EigenStiffnessGpa => {
            for m in 0..6 {
                residual_vec_nd.push(eval_eigs[m] - ref_eigs[m]);
            }
        }
    }

    let mut abs_sum = 0.0_f64;
    for &(r, c, _) in &comps {
        abs_sum += (eval_v[r][c] - aniso.ref_voigt[r][c]).abs();
    }
    let fp64_mae_gpa = abs_sum / (comps.len().max(1) as f64);

    let eval_c11 = eval_v[0][0];
    let eval_c12 = eval_v[0][1];
    let eval_c44 = eval_v[3][3];
    // Voigt bulk modulus B_V = ((C11+C22+C33) + 2*(C12+C13+C23)) / 9
    let eval_k = ((eval_v[0][0] + eval_v[1][1] + eval_v[2][2])
        + 2.0 * (eval_v[0][1] + eval_v[0][2] + eval_v[1][2]))
        / 9.0;
    let eval_cprime = 0.5 * (eval_c11 - eval_c12);
    let residual_vec = [
        residual_vec_nd.first().copied().unwrap_or(0.0),
        residual_vec_nd.get(1).copied().unwrap_or(0.0),
        residual_vec_nd.get(2).copied().unwrap_or(0.0),
    ];

    EvaluatedCell {
        raw: raw.clone(),
        eval_c11_gpa: eval_c11,
        eval_c12_gpa: eval_c12,
        eval_c44_gpa: eval_c44,
        eval_k_gpa: eval_k,
        eval_cprime_gpa: eval_cprime,
        fp64_mae_gpa,
        fp32_t4_corruption_gpa,
        born_min_eigen_gpa,
        tier1_born_stable: mouhat_coudert_stable,
        voigt_born_stable: mouhat_coudert_stable,
        residual_vec,
        residual_vec_nd,
        kelvin_eigenvalues_gpa: Some(eval_eigs),
    }
}

fn evaluate_cell(raw: &RawElasticCell, settings: GeometrySettings) -> EvaluatedCell {
    if let Some(ref aniso) = raw.anisotropic_voigt {
        return evaluate_anisotropic_cell(raw, aniso, settings);
    }

    let apc = if raw.structure == "fcc" { 4.0 } else { 2.0 };
    let k = raw.supercell_k as f64;
    let k3 = (k * k) * k;
    let n_atoms = apc * k3;
    let v0 = ((raw.a0_angstrom * raw.a0_angstrom) * raw.a0_angstrom) * k3;
    let e0 = (n_atoms * raw.coh_ev_per_atom) + f64::from(settings.energy_offset_ev);
    let delta = settings.strain_delta;
    let v0_d2 = v0 * (delta * delta);

    let k_pred = (raw.pred_c11_gpa + (raw.pred_c12_gpa * 2.0)) / 3.0;
    let td_pred = raw.pred_c11_gpa - raw.pred_c12_gpa;

    let de_iso = ((k_pred * 4.5) / EV_PER_A3_TO_GPA) * v0_d2;
    let de_vc = ((td_pred * 3.0) / EV_PER_A3_TO_GPA) * v0_d2;
    let de_sh = ((raw.pred_c44_gpa * 2.0) / EV_PER_A3_TO_GPA) * v0_d2;

    let e_iso = e0 + de_iso;
    let e_vc = e0 + de_vc;
    let e_sh = e0 + de_sh;

    let den_9 = v0_d2 * 9.0;
    let den_6 = v0_d2 * 6.0;
    let den_4 = v0_d2 * 4.0;

    let two_e0 = e0 * 2.0;
    let k_64 = (((e_iso - two_e0) + e_iso) / den_9) * EV_PER_A3_TO_GPA;
    let td_64 = (((e_vc - two_e0) + e_vc) / den_6) * EV_PER_A3_TO_GPA;
    let c44_64 = (((e_sh - two_e0) + e_sh) / den_4) * EV_PER_A3_TO_GPA;
    let c11_64 = ((k_64 * 3.0) + (td_64 * 2.0)) / 3.0;
    let c12_64 = ((k_64 * 3.0) - td_64) / 3.0;

    let e0_q = (e0 as f32) as f64;
    let e_iso_q = (e_iso as f32) as f64;
    let e_vc_q = (e_vc as f32) as f64;
    let e_sh_q = (e_sh as f32) as f64;
    let two_e0_q = e0_q * 2.0;
    let k_32 = (((e_iso_q - two_e0_q) + e_iso_q) / den_9) * EV_PER_A3_TO_GPA;
    let td_32 = (((e_vc_q - two_e0_q) + e_vc_q) / den_6) * EV_PER_A3_TO_GPA;
    let c44_32 = (((e_sh_q - two_e0_q) + e_sh_q) / den_4) * EV_PER_A3_TO_GPA;
    let c11_32 = ((k_32 * 3.0) + (td_32 * 2.0)) / 3.0;
    let c12_32 = ((k_32 * 3.0) - td_32) / 3.0;

    let fp32_t4_corruption_gpa = (c11_32 - c11_64)
        .abs()
        .max((c12_32 - c12_64).abs())
        .max((c44_32 - c44_64).abs());

    let (eval_c11, eval_c12, eval_c44) = match settings.precision {
        CurvaturePrecision::Fp64SubtractFirst => {
            if settings.energy_offset_ev == 0 && (settings.strain_delta - 0.003).abs() < 1e-12 {
                (raw.pred_c11_gpa, raw.pred_c12_gpa, raw.pred_c44_gpa)
            } else {
                (c11_64, c12_64, c44_64)
            }
        }
        CurvaturePrecision::Fp32RoundFirst => (c11_32, c12_32, c44_32),
    };

    let eval_k = (eval_c11 + 2.0 * eval_c12) / 3.0;
    let eval_cprime = (eval_c11 - eval_c12) * 0.5;
    let born_min_eigen_gpa = eval_k.min(eval_cprime).min(eval_c44);
    let voigt_born_stable = born_min_eigen_gpa > 0.0;
    let tier1_born_stable = eval_c11 > 0.0 && eval_c44 > 0.0 && eval_c11 > eval_c12.abs();

    let ref_k = (raw.ref_c11_gpa + 2.0 * raw.ref_c12_gpa) / 3.0;
    let ref_cprime = (raw.ref_c11_gpa - raw.ref_c12_gpa) * 0.5;

    let rel_comp = |ev: f64, rv: f64| -> f64 {
        if rv > 0.0 {
            ev / rv - 1.0
        } else {
            (ev - rv) / rv.abs().max(1.0)
        }
    };

    let residual_vec = match settings.gauge {
        GeometryGauge::RelativeToRef => [
            rel_comp(eval_c11, raw.ref_c11_gpa),
            rel_comp(eval_c12, raw.ref_c12_gpa),
            rel_comp(eval_c44, raw.ref_c44_gpa),
        ],
        GeometryGauge::AbsoluteGpa => [
            eval_c11 - raw.ref_c11_gpa,
            eval_c12 - raw.ref_c12_gpa,
            eval_c44 - raw.ref_c44_gpa,
        ],
        GeometryGauge::EigenStiffnessGpa => [
            eval_k - ref_k,
            eval_cprime - ref_cprime,
            eval_c44 - raw.ref_c44_gpa,
        ],
    };

    let fp64_mae_gpa = ((eval_c11 - raw.ref_c11_gpa).abs()
        + (eval_c12 - raw.ref_c12_gpa).abs()
        + (eval_c44 - raw.ref_c44_gpa).abs())
        / 3.0;

    EvaluatedCell {
        raw: raw.clone(),
        eval_c11_gpa: eval_c11,
        eval_c12_gpa: eval_c12,
        eval_c44_gpa: eval_c44,
        eval_k_gpa: eval_k,
        eval_cprime_gpa: eval_cprime,
        fp64_mae_gpa,
        fp32_t4_corruption_gpa,
        born_min_eigen_gpa,
        tier1_born_stable,
        voigt_born_stable,
        residual_vec,
        residual_vec_nd: residual_vec.to_vec(),
        kelvin_eigenvalues_gpa: None,
    }
}

/// Cyclic Jacobi symmetric 3×3 eigensolver returning sorted `(eigenvalues, dominant_eigenvector)`
/// with `λ₁ ≥ λ₂ ≥ λ₃ ≥ 0`.
pub fn eigen_sym_3x3(mut a: [[f64; 3]; 3]) -> ([f64; 3], [f64; 3]) {
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..32 {
        for &(p, q) in &[(0_usize, 1_usize), (0, 2), (1, 2)] {
            let apq = a[p][q];
            if apq.abs() <= 1e-18 * (a[p][p].abs() + a[q][q].abs()).max(1e-30) {
                a[p][q] = 0.0;
                a[q][p] = 0.0;
                continue;
            }
            let tau = (a[q][q] - a[p][p]) / (2.0 * apq);
            let t = if tau >= 0.0 {
                1.0 / (tau + (1.0 + tau * tau).sqrt())
            } else {
                -1.0 / (-tau + (1.0 + tau * tau).sqrt())
            };
            let c = 1.0 / (1.0 + t * t).sqrt();
            let s = t * c;
            let app = a[p][p] - t * apq;
            let aqq = a[q][q] + t * apq;
            a[p][p] = app;
            a[q][q] = aqq;
            a[p][q] = 0.0;
            a[q][p] = 0.0;
            let r = 3 - p - q;
            let apr = a[p][r];
            let aqr = a[q][r];
            a[p][r] = c * apr - s * aqr;
            a[r][p] = a[p][r];
            a[q][r] = s * apr + c * aqr;
            a[r][q] = a[q][r];
            for row_v in &mut v {
                let vpr = row_v[p];
                let vqr = row_v[q];
                row_v[p] = c * vpr - s * vqr;
                row_v[q] = s * vpr + c * vqr;
            }
        }
    }
    let mut pairs = [
        (a[0][0].max(0.0), [v[0][0], v[1][0], v[2][0]]),
        (a[1][1].max(0.0), [v[0][1], v[1][1], v[2][1]]),
        (a[2][2].max(0.0), [v[0][2], v[1][2], v[2][2]]),
    ];
    pairs.sort_by(|x, y| y.0.total_cmp(&x.0));
    ([pairs[0].0, pairs[1].0, pairs[2].0], pairs[0].1)
}

pub fn eigenvalues_sym_3x3(a: [[f64; 3]; 3]) -> [f64; 3] {
    eigen_sym_3x3(a).0
}

fn cosine_nd(u: &[f64], v: &[f64]) -> Option<f64> {
    if u.len() != v.len() || u.is_empty() {
        return None;
    }
    let mut dot = 0.0_f64;
    let mut nu2 = 0.0_f64;
    let mut nv2 = 0.0_f64;
    for (&ui, &vi) in u.iter().zip(v.iter()) {
        dot += ui * vi;
        nu2 += ui * ui;
        nv2 += vi * vi;
    }
    let denom = (nu2 * nv2).sqrt();
    if denom <= 1e-18 || !denom.is_finite() {
        None
    } else {
        Some((dot / denom).clamp(-1.0, 1.0))
    }
}

fn in_cohort(cell: &RawElasticCell, cohort: GeometryCohort) -> bool {
    match cohort {
        GeometryCohort::All11 => true,
        GeometryCohort::Factorial4x2 => cell.is_factorial_4x2,
        GeometryCohort::PbeOnly => cell.functional == "PBE",
        GeometryCohort::R2ScanOnly => cell.functional == "r2SCAN",
    }
}

fn compute_bundled_factorial_summary(
    all_evaluated: &[EvaluatedCell],
    anchor: GeometryReferenceAnchor,
) -> FactorialSummary {
    const FACTORIAL_MODELS: [&str; 8] = [
        "chgnet_matpes_pbe",
        "chgnet_matpes_r2scan",
        "m3gnet_pbe",
        "m3gnet_r2scan",
        "qet_pbe",
        "qet_r2scan",
        "tensornet_pbe",
        "tensornet_r2scan",
    ];
    const FCC_SORTED: [&str; 8] = ["Ag", "Al", "Au", "Cu", "Ni", "Pb", "Pd", "Pt"];

    let lookup = |el: &str, mid: &str| -> Option<&EvaluatedCell> {
        all_evaluated.iter().find(|c| {
            c.raw.is_factorial_4x2
                && c.tier1_born_stable
                && c.raw.element == el
                && c.raw.model_id == mid
        })
    };

    let mut valid_fcc: Vec<&str> = Vec::new();
    for &el in &FCC_SORTED {
        let count = FACTORIAL_MODELS
            .iter()
            .filter(|&&m| lookup(el, m).is_some())
            .count();
        if count >= 4 {
            valid_fcc.push(el);
        }
    }

    let cluster_stat = |group_of: &dyn Fn(usize) -> usize| -> f64 {
        let mut ws = Vec::new();
        let mut bs = Vec::new();
        for &el in &valid_fcc {
            let present: Vec<(usize, &[f64])> = FACTORIAL_MODELS
                .iter()
                .enumerate()
                .filter_map(|(idx, &m)| lookup(el, m).map(|c| (idx, c.residual_vec.as_slice())))
                .collect();
            let mut w_el = Vec::new();
            let mut b_el = Vec::new();
            for i in 0..present.len() {
                for j in (i + 1)..present.len() {
                    if let Some(cv) = cosine_nd(present[i].1, present[j].1) {
                        if group_of(present[i].0) == group_of(present[j].0) {
                            w_el.push(cv);
                        } else {
                            b_el.push(cv);
                        }
                    }
                }
            }
            if !w_el.is_empty() {
                ws.push(w_el.iter().sum::<f64>() / (w_el.len() as f64));
            }
            if !b_el.is_empty() {
                bs.push(b_el.iter().sum::<f64>() / (b_el.len() as f64));
            }
        }
        if ws.is_empty() || bs.is_empty() {
            0.0
        } else {
            (ws.iter().sum::<f64>() / (ws.len() as f64))
                - (bs.iter().sum::<f64>() / (bs.len() as f64))
        }
    };

    let s_functional = cluster_stat(&|idx| idx % 2);
    let s_architecture = cluster_stat(&|idx| idx / 2);

    let mut ge_count = 0_usize;
    let mut total_perms = 0_usize;
    for mask in 0_u16..256 {
        if mask.count_ones() == 4 {
            total_perms += 1;
            let s = cluster_stat(&|idx| usize::from((mask >> idx) & 1 != 0));
            if s >= s_functional - 1e-12 {
                ge_count += 1;
            }
        }
    }
    let perm_p = if total_perms > 0 {
        Some((ge_count as f64) / (total_perms as f64))
    } else {
        None
    };

    let pc_delta_for = |el: &str| -> f64 {
        let mut pbe_vals = Vec::new();
        let mut r2s_vals = Vec::new();
        for (idx, &m) in FACTORIAL_MODELS.iter().enumerate() {
            if let Some(c) = lookup(el, m) {
                let c44_rel = c.eval_c44_gpa / c.raw.ref_c44_gpa.abs().max(1.0) - 1.0;
                if idx % 2 == 0 {
                    pbe_vals.push(c44_rel);
                } else {
                    r2s_vals.push(c44_rel);
                }
            }
        }
        if pbe_vals.is_empty() || r2s_vals.is_empty() {
            0.0
        } else {
            (r2s_vals.iter().sum::<f64>() / (r2s_vals.len() as f64))
                - (pbe_vals.iter().sum::<f64>() / (pbe_vals.len() as f64))
        }
    };

    let label = if anchor == GeometryReferenceAnchor::UltrasonicExp300K {
        format!(
            "4×2 MatPES FCC contrast ({} metals)  ·  exact permutation p = {:.4}",
            valid_fcc.len(),
            perm_p.unwrap_or(1.0)
        )
    } else {
        format!(
            "4×2 MatPES FCC contrast vs {} ({} FCC metals)  ·  permutation p = {:.4}",
            anchor.label(),
            valid_fcc.len(),
            perm_p.unwrap_or(1.0)
        )
    };

    FactorialSummary {
        available: true,
        label,
        s_functional,
        s_architecture,
        perm_p,
        elements_used: valid_fcc.len(),
        au_pc_delta: pc_delta_for("Au"),
        pt_pc_delta: pc_delta_for("Pt"),
        ag_pc_delta: pc_delta_for("Ag"),
    }
}

fn compute_custom_group_summary(
    elements_order: &[String],
    all_evaluated: &[EvaluatedCell],
) -> FactorialSummary {
    let distinct_funcs: BTreeSet<&str> = all_evaluated
        .iter()
        .filter(|c| c.tier1_born_stable && c.raw.functional != "unspecified")
        .map(|c| c.raw.functional.as_str())
        .collect();
    let distinct_archs: BTreeSet<&str> = all_evaluated
        .iter()
        .filter(|c| c.tier1_born_stable)
        .map(|c| c.raw.architecture.as_str())
        .collect();

    if distinct_funcs.len() < 2 {
        return FactorialSummary {
            available: false,
            label: "Add a 'functional' column (e.g. PBE vs r2SCAN) to measure reference vs architecture clustering.".into(),
            s_functional: 0.0,
            s_architecture: 0.0,
            perm_p: None,
            elements_used: elements_order.len(),
            au_pc_delta: 0.0,
            pt_pc_delta: 0.0,
            ag_pc_delta: 0.0,
        };
    }

    let mut f_within = Vec::new();
    let mut f_between = Vec::new();
    let mut a_within = Vec::new();
    let mut a_between = Vec::new();
    let mut used = 0_usize;

    for el in elements_order {
        let cells: Vec<&EvaluatedCell> = all_evaluated
            .iter()
            .filter(|c| &c.raw.element == el && c.tier1_born_stable)
            .collect();
        if cells.len() < 2 {
            continue;
        }
        used += 1;
        let (mut fw, mut fb, mut aw, mut ab) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for i in 0..cells.len() {
            for j in (i + 1)..cells.len() {
                if let Some(cv) = cosine_nd(&cells[i].residual_vec_nd, &cells[j].residual_vec_nd) {
                    if cells[i].raw.functional == cells[j].raw.functional {
                        fw.push(cv);
                    } else {
                        fb.push(cv);
                    }
                    if cells[i].raw.architecture == cells[j].raw.architecture {
                        aw.push(cv);
                    } else {
                        ab.push(cv);
                    }
                }
            }
        }
        if !fw.is_empty() {
            f_within.push(fw.iter().sum::<f64>() / fw.len() as f64);
        }
        if !fb.is_empty() {
            f_between.push(fb.iter().sum::<f64>() / fb.len() as f64);
        }
        if !aw.is_empty() {
            a_within.push(aw.iter().sum::<f64>() / aw.len() as f64);
        }
        if !ab.is_empty() {
            a_between.push(ab.iter().sum::<f64>() / ab.len() as f64);
        }
    }

    let s_func = if !f_within.is_empty() && !f_between.is_empty() {
        (f_within.iter().sum::<f64>() / f_within.len() as f64)
            - (f_between.iter().sum::<f64>() / f_between.len() as f64)
    } else {
        0.0
    };
    let s_arch = if distinct_archs.len() >= 2 && !a_within.is_empty() && !a_between.is_empty() {
        (a_within.iter().sum::<f64>() / a_within.len() as f64)
            - (a_between.iter().sum::<f64>() / a_between.len() as f64)
    } else {
        0.0
    };

    FactorialSummary {
        available: true,
        label: format!(
            "Your cohort contrast ({used} phases · {} functionals × {} architectures)",
            distinct_funcs.len(),
            distinct_archs.len()
        ),
        s_functional: s_func,
        s_architecture: s_arch,
        perm_p: None,
        elements_used: used,
        au_pc_delta: 0.0,
        pt_pc_delta: 0.0,
        ag_pc_delta: 0.0,
    }
}

#[allow(clippy::too_many_arguments)]
fn build_diagnosis(
    element: &str,
    structure: &str,
    is_anisotropic: bool,
    axis_labels: &[String],
    n_total: usize,
    n_stable: usize,
    dominant_vec: &[f64],
    rank1_share: f64,
    mean_cosine: f64,
    decoupled_ribbon: bool,
    max_t4_gpa: f64,
    r2scan_shift: Option<f64>,
    cells: &[EvaluatedCell],
) -> ElementDiagnosis {
    let weights: Vec<f64> = dominant_vec.iter().map(|&x| x * x).collect();
    let (dom_idx, &dom_w) = weights
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .unwrap_or((0, &1.0));
    let dom_name = axis_labels
        .get(dom_idx)
        .map(String::as_str)
        .unwrap_or("ΔC₄₄");
    let dominant_mode = if n_stable == 0 {
        "No mechanically stable predictions in active filter".to_owned()
    } else if dom_w >= 0.62 || weights.len() < 2 {
        format!("{dom_name} ({:.0}% of leading axis)", dom_w * 100.0)
    } else {
        let mut idx_sorted: Vec<usize> = (0..weights.len()).collect();
        idx_sorted.sort_by(|&i, &j| weights[j].total_cmp(&weights[i]));
        let n0 = axis_labels
            .get(idx_sorted[0])
            .map(String::as_str)
            .unwrap_or("mode 1");
        let n1 = axis_labels
            .get(idx_sorted[1])
            .map(String::as_str)
            .unwrap_or("mode 2");
        format!(
            "Coupled {n0} + {n1} ({:.0}% / {:.0}%)",
            weights[idx_sorted[0]] * 100.0,
            weights[idx_sorted[1]] * 100.0
        )
    };

    let refused_names: Vec<String> = cells
        .iter()
        .filter(|c| !(c.tier1_born_stable && c.voigt_born_stable))
        .map(|c| {
            let mode = if is_anisotropic {
                format!("Kelvin λ_min={:.1} GPa ≤ 0", c.born_min_eigen_gpa)
            } else if c.eval_k_gpa <= 0.0 {
                "K ≤ 0".to_owned()
            } else if c.eval_cprime_gpa <= 0.0 {
                "C′ ≤ 0".to_owned()
            } else {
                "C₄₄ ≤ 0".to_owned()
            };
            format!("{} ({mode})", c.raw.model_id)
        })
        .collect();

    let stability_note = if refused_names.is_empty() {
        if is_anisotropic {
            format!(
                "All {n_total} models satisfy Mouhat–Coudert 6×6 Kelvin Born mechanical stability ({structure}, all λ_1..λ_6 > 0)."
            )
        } else {
            format!(
                "All {n_total} models satisfy cubic Born mechanical stability (K > 0, C′ > 0, C₄₄ > 0)."
            )
        }
    } else {
        let preview = if refused_names.len() <= 2 {
            refused_names.join(", ")
        } else {
            format!(
                "{}, {} (+{} more)",
                refused_names[0],
                refused_names[1],
                refused_names.len() - 2
            )
        };
        format!(
            "{} of {n_total} models refused fail-closed for Born instability: {preview}. Do not run MD or phonons with refused checkpoints on {element}.",
            refused_names.len()
        )
    };

    let t4_clause = if max_t4_gpa >= 2.0 {
        format!(
            " Single-precision total-energy rounding adds up to {max_t4_gpa:.1} GPa artificial curvature noise here — accumulate energies in float64 or widen strain δ."
        )
    } else {
        String::new()
    };

    let (regime_badge, mut lab_action) = if n_stable == 0 {
        (
            "All models Born-refused".to_owned(),
            format!(
                "Every evaluated checkpoint predicts a mechanically unstable {element} lattice. Add strained ground-state DFT configurations around equilibrium before running dynamics."
            ),
        )
    } else if decoupled_ribbon {
        (
            "Decoupled ribbon · opposing signs".to_owned(),
            format!(
                "Residuals confine tightly to one axis ({:.0}% rank-1), but models flip sign (mean cosine {:+.2}). Avoid blind ensemble averaging — opposing errors cancel artificially while masking soft-mode risk. Rank individual checkpoints with one targeted strain check along {dom_name}.",
                rank1_share * 100.0,
                mean_cosine
            ),
        )
    } else if rank1_share >= 0.72 {
        let shift_hint = match r2scan_shift {
            Some(d) if d.abs() >= 0.08 => {
                format!(" Switching PBE → r²SCAN shifts C₄₄ by {:+.1}%.", d * 100.0)
            }
            _ => String::new(),
        };
        (
            "Consensus ribbon · shared bias".to_owned(),
            format!(
                "Models miss along the same stiffness direction with aligned sign ({:.0}% rank-1, cosine {:+.2}). Changing GNN architecture alone rarely fixes a consensus ribbon — audit your DFT functional/pseudopotential reference or calibrate a 1-parameter correction on {dom_name}.{shift_hint}",
                rank1_share * 100.0,
                mean_cosine
            ),
        )
    } else {
        (
            "Multi-axis residual · spread modes".to_owned(),
            format!(
                "Errors distribute across multiple stiffness eigenvalues (rank-1 share {:.0}%). A scalar or 1D rank-1 delta-shift cannot correct bulk and shear simultaneously; include isotropic + orthorhombic + monoclinic strained frames in fine-tuning.",
                rank1_share * 100.0
            ),
        )
    };

    lab_action.push_str(&t4_clause);

    ElementDiagnosis {
        regime_badge,
        dominant_mode,
        stability_note,
        lab_action,
    }
}

fn median(mut vals: Vec<f64>) -> f64 {
    if vals.is_empty() {
        return 0.0;
    }
    vals.sort_by(|a, b| a.total_cmp(b));
    let mid = vals.len() / 2;
    if vals.len().is_multiple_of(2) {
        0.5 * (vals[mid - 1] + vals[mid])
    } else {
        vals[mid]
    }
}

fn build_four_tier_decomposition(
    el: &str,
    dft_doc: &PairedDftAnchorDoc,
    cohort_cells: &[EvaluatedCell],
    el_max_t4: f64,
    anchor: GeometryReferenceAnchor,
) -> Option<FourTierDftDecomposition> {
    let pbe = dft_doc
        .dft_paw_pbe
        .results
        .iter()
        .find(|r| r.element == el)?;
    let r2s = dft_doc
        .dft_paw_r2scan
        .results
        .iter()
        .find(|r| r.element == el)?;
    let exp = dft_doc.experimental_reference_simmons_wang_gpa.get(el)?;
    let ae = dft_doc
        .all_electron_fplapw_pbe_crosscheck
        .results
        .iter()
        .find(|r| r.element == el);
    let ae_diff = dft_doc
        .r2b_and_four_tier_closure
        .all_electron_fplapw_vs_paw_crosscheck
        .per_element
        .iter()
        .find(|r| r.element == el);

    let mut matched_maes = Vec::new();
    for cell in cohort_cells.iter().filter(|c| c.tier1_born_stable) {
        let (rc11, rc12, rc44) = if cell.raw.functional == "r2SCAN" {
            (r2s.c11, r2s.c12, r2s.c44)
        } else {
            (pbe.c11, pbe.c12, pbe.c44)
        };
        let mae = ((cell.eval_c11_gpa - rc11).abs()
            + (cell.eval_c12_gpa - rc12).abs()
            + (cell.eval_c44_gpa - rc44).abs())
            / 3.0;
        matched_maes.push(mae);
    }
    let mlip_vs_matched_dft_gpa = if matched_maes.is_empty() {
        0.0
    } else {
        matched_maes.iter().sum::<f64>() / (matched_maes.len() as f64)
    };

    let dft_xc_shift_pbe_to_r2scan_gpa =
        ((r2s.c11 - pbe.c11).abs() + (r2s.c12 - pbe.c12).abs() + (r2s.c44 - pbe.c44).abs()) / 3.0;
    let dft_r2scan_to_exp_offset_gpa =
        ((exp.c11 - r2s.c11).abs() + (exp.c12 - r2s.c12).abs() + (exp.c44 - r2s.c44).abs()) / 3.0;
    let exp_cprime_gpa = 0.5 * (exp.c11 - exp.c12);

    let active_dft = match anchor {
        GeometryReferenceAnchor::GpawPawR2Scan0K => r2s,
        _ => pbe,
    };

    let spin_jump_note = if el == "Cr" {
        Some(format!(
            "AFM-B2 sublattice spin protocol required (vs NM collapse): μ = {:.2} μB (PAW-PBE) → {:.2} μB (PAW-r²SCAN meta-GGA moment jump, C₁₁ {:.0} → {:.0} GPa).",
            pbe.converged_magmom_mu_b, r2s.converged_magmom_mu_b, pbe.c11, r2s.c11
        ))
    } else if active_dft.spin_protocol != "nm" {
        Some(format!(
            "Spin-polarized {} ground state: μ = {:.2} μB (PBE) / {:.2} μB (r²SCAN).",
            active_dft.spin_protocol.to_uppercase(),
            pbe.converged_magmom_mu_b,
            r2s.converged_magmom_mu_b
        ))
    } else {
        None
    };

    let kgrid_audits: Vec<&KgridAuditRow> = dft_doc
        .sp_and_kohn_kgrid_convergence_audit
        .iter()
        .filter(|a| a.element == el)
        .collect();
    let coarse_kgrid_note = if kgrid_audits.is_empty() {
        None
    } else {
        let parts: Vec<String> = kgrid_audits
            .iter()
            .map(|a| {
                format!(
                    "{} {}³→{}³ resolves false C₄₄ {:.1} → +{:.1} GPa",
                    a.functional.to_uppercase(),
                    a.coarse_kgrid[0],
                    a.converged_kgrid[0],
                    a.coarse_c44_gpa,
                    a.converged_c44_gpa
                )
            })
            .collect();
        Some(format!(
            "Fermi-surface / Kohn k-mesh convergence: {}.",
            parts.join("; ")
        ))
    };

    Some(FourTierDftDecomposition {
        element: el.to_owned(),
        t4_fp32_error_gpa: el_max_t4,
        mlip_vs_matched_dft_gpa,
        dft_xc_shift_pbe_to_r2scan_gpa,
        dft_r2scan_to_exp_offset_gpa,
        pbe_c11_gpa: pbe.c11,
        pbe_c12_gpa: pbe.c12,
        pbe_c44_gpa: pbe.c44,
        pbe_cprime_gpa: pbe.cprime,
        r2scan_c11_gpa: r2s.c11,
        r2scan_c12_gpa: r2s.c12,
        r2scan_c44_gpa: r2s.c44,
        r2scan_cprime_gpa: r2s.cprime,
        exp_cprime_gpa,
        ae_fplapw_cprime_gpa: ae.map(|r| r.cprime),
        ae_fplapw_minus_paw_cprime_gpa: ae_diff.map(|d| d.cprime_diff_gpa),
        ae_fplapw_minus_paw_c44_gpa: ae_diff.map(|d| d.c44_diff_gpa),
        kgrid: active_dft.kgrid,
        spin_protocol: active_dft.spin_protocol.clone(),
        pbe_magmom_mu_b: pbe.converged_magmom_mu_b,
        r2scan_magmom_mu_b: r2s.converged_magmom_mu_b,
        converged_magmom_mu_b: active_dft.converged_magmom_mu_b,
        spin_jump_note,
        coarse_kgrid_note,
    })
}

#[derive(Serialize, Deserialize)]
struct SavedGeometryElementSummary {
    element: String,
    structure: String,
    total_models: usize,
    born_stable_models: usize,
    born_refused_models: usize,
    rank1_share: f64,
    participation_ratio: f64,
    mean_pairwise_cosine: f64,
    decoupled_ribbon: bool,
    dominant_mode: String,
}

#[derive(Serialize, Deserialize)]
struct SavedGeometryDocument {
    format: String,
    app_version: String,
    source_kind: GeometrySourceKind,
    input_sha256: String,
    selected_element: String,
    settings: GeometrySettings,
    total_cells: usize,
    active_cohort_cells: usize,
    born_stable_cells: usize,
    born_refused_cells: usize,
    factorial: FactorialSummary,
    elements: Vec<SavedGeometryElementSummary>,
    input_csv: String,
}

impl GeometryStudy {
    pub fn evaluate(settings: GeometrySettings) -> Result<Self, String> {
        let mut raw_cells = parse_bundled_cells()?;
        let dft_doc = parse_paired_dft_anchor_doc()?;

        if settings.reference_anchor != GeometryReferenceAnchor::UltrasonicExp300K {
            let mut filtered = Vec::with_capacity(raw_cells.len());
            for mut cell in raw_cells {
                let replacement = match settings.reference_anchor {
                    GeometryReferenceAnchor::UltrasonicExp300K => unreachable!(),
                    GeometryReferenceAnchor::GpawPawPbe0K => dft_doc
                        .dft_paw_pbe
                        .results
                        .iter()
                        .find(|r| r.element == cell.element)
                        .map(|r| (r.c11, r.c12, r.c44)),
                    GeometryReferenceAnchor::GpawPawR2Scan0K => dft_doc
                        .dft_paw_r2scan
                        .results
                        .iter()
                        .find(|r| r.element == cell.element)
                        .map(|r| (r.c11, r.c12, r.c44)),
                    GeometryReferenceAnchor::ElkFpLapwAllElectronPbe0K => dft_doc
                        .all_electron_fplapw_pbe_crosscheck
                        .results
                        .iter()
                        .find(|r| r.element == cell.element)
                        .map(|r| (r.c11, r.c12, r.c44)),
                };
                if let Some((c11, c12, c44)) = replacement {
                    cell.ref_c11_gpa = c11;
                    cell.ref_c12_gpa = c12;
                    cell.ref_c44_gpa = c44;
                    filtered.push(cell);
                }
            }
            raw_cells = filtered;
        }

        Self::build(
            GeometrySourceKind::BundledBenchmark165,
            ERROR_GEOMETRY_CSV.to_owned(),
            ERROR_GEOMETRY_SHA256.to_owned(),
            raw_cells,
            settings,
            Some(&dft_doc),
        )
    }

    pub fn lab_example(settings: GeometrySettings) -> Result<Self, String> {
        let normalized = LAB_EXAMPLE_CSV.replace("\r\n", "\n");
        let sha = sha256_hex(normalized.as_bytes());
        let raw_cells = parse_cells_from_csv(&normalized)?;
        Self::build(
            GeometrySourceKind::LabExample12,
            normalized,
            sha,
            raw_cells,
            settings,
            None,
        )
    }

    pub fn kelvin_example(settings: GeometrySettings) -> Result<Self, String> {
        Self::from_csv_bytes(LAB_KELVIN_6X6_TEMPLATE_CSV.as_bytes(), settings)
    }

    pub fn from_csv_bytes(bytes: &[u8], settings: GeometrySettings) -> Result<Self, String> {
        let text = std::str::from_utf8(bytes)
            .map_err(|_| "Elastic geometry CSV must be valid UTF-8.".to_string())?;
        let normalized = text.replace("\r\n", "\n");
        let sha = sha256_hex(normalized.as_bytes());
        if sha == ERROR_GEOMETRY_SHA256 {
            return Self::evaluate(settings);
        }
        let lab_norm = LAB_EXAMPLE_CSV.replace("\r\n", "\n");
        let kind = if sha == sha256_hex(lab_norm.as_bytes()) {
            GeometrySourceKind::LabExample12
        } else {
            GeometrySourceKind::CustomLabCsv
        };
        let raw_cells = parse_cells_from_csv(&normalized)?;
        Self::build(kind, normalized, sha, raw_cells, settings, None)
    }

    pub fn reconfigure(&self, settings: GeometrySettings) -> Result<Self, String> {
        match self.source_kind {
            GeometrySourceKind::BundledBenchmark165 => Self::evaluate(settings),
            GeometrySourceKind::LabExample12 => Self::lab_example(settings),
            GeometrySourceKind::CustomLabCsv => {
                let raw_cells = parse_cells_from_csv(&self.input_csv)?;
                Self::build(
                    GeometrySourceKind::CustomLabCsv,
                    self.input_csv.clone(),
                    self.input_sha256.clone(),
                    raw_cells,
                    settings,
                    None,
                )
            }
        }
    }

    pub fn is_bundled_165(&self) -> bool {
        self.source_kind == GeometrySourceKind::BundledBenchmark165
    }

    pub fn has_anisotropic_kelvin(&self) -> bool {
        self.elements
            .iter()
            .any(|e| e.kelvin_ref_eigenvalues_gpa.is_some())
    }

    fn build(
        source_kind: GeometrySourceKind,
        input_csv: String,
        input_sha256: String,
        raw_cells: Vec<RawElasticCell>,
        settings: GeometrySettings,
        dft_doc: Option<&PairedDftAnchorDoc>,
    ) -> Result<Self, String> {
        let all_evaluated: Vec<EvaluatedCell> = raw_cells
            .iter()
            .map(|r| evaluate_cell(r, settings))
            .collect();

        let element_order: Vec<String> = if source_kind == GeometrySourceKind::BundledBenchmark165 {
            [
                "Al", "Cu", "Ni", "Ag", "Au", "Pt", "Pd", "Pb", "Fe", "Cr", "Mo", "W", "V", "Nb",
                "Ta",
            ]
            .into_iter()
            .filter(|&sym| raw_cells.iter().any(|c| c.element == sym))
            .map(str::to_owned)
            .collect()
        } else {
            let mut seen = Vec::new();
            for c in &raw_cells {
                if !seen.contains(&c.element) {
                    seen.push(c.element.clone());
                }
            }
            seen
        };

        if !all_evaluated
            .iter()
            .any(|c| in_cohort(&c.raw, settings.cohort))
        {
            return Err(
                "No models in this dataset match that cohort filter. Choose 'All models' or tag a 'functional' column (PBE, r2SCAN)."
                    .into(),
            );
        }

        let factorial = if source_kind == GeometrySourceKind::BundledBenchmark165 {
            compute_bundled_factorial_summary(&all_evaluated, settings.reference_anchor)
        } else {
            compute_custom_group_summary(&element_order, &all_evaluated)
        };

        let mut elements = Vec::with_capacity(element_order.len());
        let mut active_cohort_cells = 0_usize;
        let mut born_stable_cells = 0_usize;
        let mut born_refused_cells = 0_usize;
        let mut max_t4_corruption_gpa = 0.0_f64;

        for el in &element_order {
            let all_el_cells: Vec<&EvaluatedCell> = all_evaluated
                .iter()
                .filter(|c| &c.raw.element == el)
                .collect();
            let first_any = all_el_cells
                .first()
                .ok_or_else(|| format!("Missing cells for '{el}'"))?;
            let ref_c11 = first_any.raw.ref_c11_gpa;
            let ref_c12 = first_any.raw.ref_c12_gpa;
            let ref_c44 = first_any.raw.ref_c44_gpa;
            let ref_k = (ref_c11 + 2.0 * ref_c12) / 3.0;
            let ref_cprime = (ref_c11 - ref_c12) * 0.5;
            let structure = first_any.raw.structure.clone();
            let kelvin_ref_eigenvalues_gpa = first_any
                .raw
                .anisotropic_voigt
                .as_ref()
                .map(|a| kelvin_6x6_eigenvalues_gpa(&a.ref_voigt));

            let cohort_cells: Vec<EvaluatedCell> = all_el_cells
                .iter()
                .filter(|c| in_cohort(&c.raw, settings.cohort))
                .map(|&c| c.clone())
                .collect();
            if cohort_cells.is_empty() {
                continue;
            }

            active_cohort_cells += cohort_cells.len();
            let is_aniso = kelvin_ref_eigenvalues_gpa.is_some();
            let n_stable = cohort_cells.iter().filter(|c| c.tier1_born_stable).count();
            let n_refused = cohort_cells.len() - n_stable;
            born_stable_cells += n_stable;
            born_refused_cells += n_refused;

            let (
                eigs,
                dominant_axis,
                dominant_vec_nd,
                axis_labels,
                rank1_share,
                participation_ratio,
                mean_pairwise_cosine,
            ) = if !is_aniso {
                // Exact 3x3 cubic path (100% bit-for-bit identical to v0.8!).
                let stable_vecs: Vec<[f64; 3]> = cohort_cells
                    .iter()
                    .filter(|c| c.tier1_born_stable)
                    .map(|c| c.residual_vec)
                    .collect();
                let mut m = [[0.0_f64; 3]; 3];
                if !stable_vecs.is_empty() {
                    let inv_n = 1.0 / (stable_vecs.len() as f64);
                    for v in &stable_vecs {
                        for r in 0..3 {
                            for c in 0..3 {
                                m[r][c] += v[r] * v[c] * inv_n;
                            }
                        }
                    }
                }
                let (eigs3, dom3) = eigen_sym_3x3(m);
                let tr = eigs3[0] + eigs3[1] + eigs3[2];
                let tr_sq = eigs3[0] * eigs3[0] + eigs3[1] * eigs3[1] + eigs3[2] * eigs3[2];
                let r1 = if tr > 1e-24 { eigs3[0] / tr } else { 0.0 };
                let pr = if tr_sq > 1e-36 {
                    ((tr * tr) / tr_sq).clamp(1.0, 3.0)
                } else {
                    1.0
                };
                let mut cosines = Vec::new();
                for i in 0..stable_vecs.len() {
                    for j in (i + 1)..stable_vecs.len() {
                        if let Some(cv) = cosine_nd(&stable_vecs[i], &stable_vecs[j]) {
                            cosines.push(cv);
                        }
                    }
                }
                let mean_cos = if cosines.is_empty() {
                    0.0
                } else {
                    cosines.iter().sum::<f64>() / (cosines.len() as f64)
                };
                let labels: Vec<String> = settings
                    .gauge
                    .axis_names()
                    .into_iter()
                    .map(str::to_owned)
                    .collect();
                (eigs3, dom3, dom3.to_vec(), labels, r1, pr, mean_cos)
            } else {
                // Generalized d x d residual covariance SVD via eigen_sym_nxn!
                let stable_vecs: Vec<&[f64]> = cohort_cells
                    .iter()
                    .filter(|c| c.tier1_born_stable)
                    .map(|c| c.residual_vec_nd.as_slice())
                    .collect();
                let dim = cohort_cells[0].residual_vec_nd.len().clamp(1, 21);
                let mut m_flat = vec![0.0_f64; dim * dim];
                if !stable_vecs.is_empty() {
                    let inv_n = 1.0 / (stable_vecs.len() as f64);
                    for v in &stable_vecs {
                        for r in 0..dim {
                            for c in 0..dim {
                                m_flat[r * dim + c] += v[r] * v[c] * inv_n;
                            }
                        }
                    }
                }
                let (raw_eigs, eig_vecs) = eigen_sym_nxn(&m_flat, dim);
                let psd_eigs: Vec<f64> = raw_eigs.into_iter().map(|e| e.max(0.0)).collect();
                let tr: f64 = psd_eigs.iter().sum();
                let tr_sq: f64 = psd_eigs.iter().map(|e| e * e).sum();
                let r1 = if tr > 1e-24 { psd_eigs[0] / tr } else { 0.0 };
                let pr = if tr_sq > 1e-36 {
                    ((tr * tr) / tr_sq).clamp(1.0, dim as f64)
                } else {
                    1.0
                };
                let mut cosines = Vec::new();
                for i in 0..stable_vecs.len() {
                    for j in (i + 1)..stable_vecs.len() {
                        if let Some(cv) = cosine_nd(stable_vecs[i], stable_vecs[j]) {
                            cosines.push(cv);
                        }
                    }
                }
                let mean_cos = if cosines.is_empty() {
                    0.0
                } else {
                    cosines.iter().sum::<f64>() / (cosines.len() as f64)
                };
                let dom_nd = eig_vecs
                    .into_iter()
                    .next()
                    .unwrap_or_else(|| vec![1.0; dim]);
                let eigs3 = [
                    psd_eigs.first().copied().unwrap_or(0.0),
                    psd_eigs.get(1).copied().unwrap_or(0.0),
                    psd_eigs.get(2).copied().unwrap_or(0.0),
                ];
                let dom3 = [
                    dom_nd.first().copied().unwrap_or(0.0),
                    dom_nd.get(1).copied().unwrap_or(0.0),
                    dom_nd.get(2).copied().unwrap_or(0.0),
                ];
                let labels: Vec<String> = match settings.gauge {
                    GeometryGauge::EigenStiffnessGpa => {
                        (1..=6).map(|m| format!("Δλ_{m} Kelvin (GPa)")).collect()
                    }
                    GeometryGauge::RelativeToRef => {
                        let aniso = first_any.raw.anisotropic_voigt.as_ref().unwrap();
                        independent_voigt_components(&structure, &aniso.ref_voigt)
                            .into_iter()
                            .map(|(_, _, lbl)| format!("Δ{lbl}/{lbl}"))
                            .collect()
                    }
                    GeometryGauge::AbsoluteGpa => {
                        let aniso = first_any.raw.anisotropic_voigt.as_ref().unwrap();
                        independent_voigt_components(&structure, &aniso.ref_voigt)
                            .into_iter()
                            .map(|(_, _, lbl)| format!("Δ{lbl} (GPa)"))
                            .collect()
                    }
                };
                (eigs3, dom3, dom_nd, labels, r1, pr, mean_cos)
            };

            let decoupled_ribbon =
                n_stable >= 2 && rank1_share >= 0.72 && mean_pairwise_cosine < 0.50;
            let mean_mae_gpa = cohort_cells.iter().map(|c| c.fp64_mae_gpa).sum::<f64>()
                / (cohort_cells.len().max(1) as f64);
            let el_max_t4 = cohort_cells
                .iter()
                .map(|c| c.fp32_t4_corruption_gpa)
                .fold(0.0_f64, f64::max);
            if el_max_t4 > max_t4_corruption_gpa {
                max_t4_corruption_gpa = el_max_t4;
            }

            let pbe_c44: Vec<f64> = all_el_cells
                .iter()
                .filter(|c| {
                    c.raw.is_factorial_4x2 && c.tier1_born_stable && c.raw.functional == "PBE"
                })
                .map(|c| c.eval_c44_gpa / c.raw.ref_c44_gpa.abs().max(1.0) - 1.0)
                .collect();
            let r2s_c44: Vec<f64> = all_el_cells
                .iter()
                .filter(|c| {
                    c.raw.is_factorial_4x2 && c.tier1_born_stable && c.raw.functional == "r2SCAN"
                })
                .map(|c| c.eval_c44_gpa / c.raw.ref_c44_gpa.abs().max(1.0) - 1.0)
                .collect();
            let r2scan_minus_pbe_c44_rel = if !pbe_c44.is_empty() && !r2s_c44.is_empty() {
                Some(
                    (r2s_c44.iter().sum::<f64>() / (r2s_c44.len() as f64))
                        - (pbe_c44.iter().sum::<f64>() / (pbe_c44.len() as f64)),
                )
            } else {
                None
            };

            let four_tier_dft = dft_doc.and_then(|doc| {
                build_four_tier_decomposition(
                    el,
                    doc,
                    &cohort_cells,
                    el_max_t4,
                    settings.reference_anchor,
                )
            });

            let active_component_count = dominant_vec_nd.len();
            let diagnosis = build_diagnosis(
                el,
                &structure,
                is_aniso,
                &axis_labels,
                cohort_cells.len(),
                n_stable,
                &dominant_vec_nd,
                rank1_share,
                mean_pairwise_cosine,
                decoupled_ribbon,
                el_max_t4,
                r2scan_minus_pbe_c44_rel,
                &cohort_cells,
            );

            elements.push(ElementGeometryRow {
                element: el.clone(),
                structure,
                ref_c11_gpa: ref_c11,
                ref_c12_gpa: ref_c12,
                ref_c44_gpa: ref_c44,
                ref_k_gpa: ref_k,
                ref_cprime_gpa: ref_cprime,
                total_models_in_cohort: cohort_cells.len(),
                born_stable_models: n_stable,
                born_refused_models: n_refused,
                eigenvalues: eigs,
                dominant_axis,
                active_component_count,
                kelvin_ref_eigenvalues_gpa,
                rank1_share,
                participation_ratio,
                mean_pairwise_cosine,
                decoupled_ribbon,
                mean_mae_gpa,
                max_t4_corruption_gpa: el_max_t4,
                r2scan_minus_pbe_c44_rel,
                four_tier_dft,
                diagnosis,
                cells: cohort_cells,
            });
        }

        let median_pr = median(elements.iter().map(|e| e.participation_ratio).collect());
        let median_rank1_share = median(elements.iter().map(|e| e.rank1_share).collect());
        let decoupled_elements_count = elements.iter().filter(|e| e.decoupled_ribbon).count();

        Ok(Self {
            source_kind,
            input_csv,
            input_sha256,
            settings,
            elements,
            factorial,
            total_cells: all_evaluated.len(),
            active_cohort_cells,
            born_stable_cells,
            born_refused_cells,
            max_t4_corruption_gpa,
            median_pr,
            median_rank1_share,
            decoupled_elements_count,
        })
    }

    pub fn index_of_element(&self, symbol: &str) -> Option<usize> {
        self.elements.iter().position(|e| e.element == symbol)
    }

    /// Normalize the active cubic dataset into canonical 17-column `error-geometry-audit@v1` CSV UTF-8.
    pub fn to_canonical_gpu_csv(&self) -> Result<String, String> {
        if self.has_anisotropic_kelvin() {
            return Err(
                "Remote 17-column cubic GPU kernel expects cubic (fcc/bcc) phases; save or verify 6x6 Kelvin anisotropic studies locally via 'Save study' / '--verify'."
                    .into(),
            );
        }
        if self.is_bundled_165()
            && self.settings.reference_anchor == GeometryReferenceAnchor::UltrasonicExp300K
            && (self.settings.strain_delta - 0.003).abs() < 1e-12
            && self.settings.energy_offset_ev == 0
        {
            return Ok(ERROR_GEOMETRY_CSV.replace("\r\n", "\n"));
        }
        let mut buf = String::from(
            "cell_id,element,structure,model_id,architecture,functional,cohort,a0_angstrom,supercell_k,coh_ev_per_atom,strain_delta,ref_c11_gpa,ref_c12_gpa,ref_c44_gpa,pred_c11_gpa,pred_c12_gpa,pred_c44_gpa\n",
        );
        for el_row in &self.elements {
            for cell in &el_row.cells {
                let c = &cell.raw;
                let cohort_tag = if c.is_factorial_4x2 {
                    "factorial_4x2"
                } else {
                    "custom"
                };
                let apc = if c.structure == "fcc" { 4.0 } else { 2.0 };
                let n_atoms = apc * (c.supercell_k as f64).powi(3);
                let shifted_coh =
                    c.coh_ev_per_atom + (f64::from(self.settings.energy_offset_ev) / n_atoms);
                buf.push_str(&format!(
                    "{},{},{},{},{},{},{},{},{},{:.8},{},{},{},{},{},{},{}\n",
                    c.cell_id,
                    c.element,
                    c.structure,
                    c.model_id,
                    c.architecture,
                    c.functional,
                    cohort_tag,
                    c.a0_angstrom,
                    c.supercell_k,
                    shifted_coh,
                    self.settings.strain_delta,
                    c.ref_c11_gpa,
                    c.ref_c12_gpa,
                    c.ref_c44_gpa,
                    c.pred_c11_gpa,
                    c.pred_c12_gpa,
                    c.pred_c44_gpa,
                ));
            }
        }
        Ok(buf)
    }

    pub fn to_document_bytes(&self, selected_index: usize) -> Result<Vec<u8>, String> {
        let sel_idx = selected_index.min(self.elements.len().saturating_sub(1));
        let selected_element = self
            .elements
            .get(sel_idx)
            .map(|e| e.element.clone())
            .unwrap_or_default();
        let doc = SavedGeometryDocument {
            format: GEOMETRY_STUDY_FORMAT.to_owned(),
            app_version: env!("CARGO_PKG_VERSION").to_owned(),
            source_kind: self.source_kind,
            input_sha256: self.input_sha256.clone(),
            selected_element,
            settings: self.settings,
            total_cells: self.total_cells,
            active_cohort_cells: self.active_cohort_cells,
            born_stable_cells: self.born_stable_cells,
            born_refused_cells: self.born_refused_cells,
            factorial: self.factorial.clone(),
            elements: self
                .elements
                .iter()
                .map(|e| SavedGeometryElementSummary {
                    element: e.element.clone(),
                    structure: e.structure.clone(),
                    total_models: e.total_models_in_cohort,
                    born_stable_models: e.born_stable_models,
                    born_refused_models: e.born_refused_models,
                    rank1_share: e.rank1_share,
                    participation_ratio: e.participation_ratio,
                    mean_pairwise_cosine: e.mean_pairwise_cosine,
                    decoupled_ribbon: e.decoupled_ribbon,
                    dominant_mode: e.diagnosis.dominant_mode.clone(),
                })
                .collect(),
            input_csv: self.input_csv.clone(),
        };
        let mut bytes = serde_json::to_vec_pretty(&doc)
            .map_err(|e| format!("Failed to serialize geometry study: {e}"))?;
        bytes.push(b'\n');
        Ok(bytes)
    }

    pub fn replay_document(bytes: &[u8]) -> Result<(Self, usize, String), String> {
        if bytes.len() > 2 * 1024 * 1024 {
            return Err("Saved error-geometry study exceeds the 2 MiB limit.".into());
        }
        let doc: SavedGeometryDocument = serde_json::from_slice(bytes)
            .map_err(|e| format!("Invalid error-geometry study JSON: {e}"))?;
        if doc.format != GEOMETRY_STUDY_FORMAT {
            return Err(format!(
                "Unsupported error-geometry study format '{}'.",
                doc.format
            ));
        }
        let actual_csv_sha = sha256_hex(doc.input_csv.as_bytes());
        if actual_csv_sha != doc.input_sha256 {
            return Err(
                "Replay mismatch: embedded input_csv SHA-256 disagrees with recorded input_sha256."
                    .into(),
            );
        }
        let fresh = Self::from_csv_bytes(doc.input_csv.as_bytes(), doc.settings)?;
        if fresh.total_cells != doc.total_cells
            || fresh.active_cohort_cells != doc.active_cohort_cells
            || fresh.born_stable_cells != doc.born_stable_cells
            || fresh.born_refused_cells != doc.born_refused_cells
            || fresh.elements.len() != doc.elements.len()
        {
            return Err(
                "Replay mismatch: recomputed cell or Born-stability counts differ from saved study."
                    .into(),
            );
        }
        for (a, b) in fresh.elements.iter().zip(doc.elements.iter()) {
            if a.element != b.element
                || a.born_stable_models != b.born_stable_models
                || a.born_refused_models != b.born_refused_models
                || (a.rank1_share - b.rank1_share).abs() > 1e-11
                || (a.mean_pairwise_cosine - b.mean_pairwise_cosine).abs() > 1e-11
            {
                return Err(format!(
                    "Replay mismatch on element '{}': recomputed spectral geometry disagrees with saved record.",
                    a.element
                ));
            }
        }
        let sel = fresh.index_of_element(&doc.selected_element).unwrap_or(0);
        Ok((fresh, sel, sha256_hex(bytes)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reproduces_tier1_factorial_permutation_and_rank1_shares() {
        let study = GeometryStudy::evaluate(GeometrySettings::default()).expect("evaluate default");
        assert_eq!(study.total_cells, 165);
        assert_eq!(study.born_stable_cells, 154);
        assert_eq!(study.born_refused_cells, 11);

        assert!((study.factorial.s_functional - 0.316708540975).abs() < 1e-8);
        assert!((study.factorial.s_architecture - (-0.092794536306)).abs() < 1e-8);
        assert!((study.factorial.perm_p.unwrap() - (2.0 / 70.0)).abs() < 1e-12);
        assert!((study.factorial.au_pc_delta - 0.25775821167).abs() < 1e-8);
        assert!((study.factorial.pt_pc_delta - 0.15426398511).abs() < 1e-8);
        assert!((study.factorial.ag_pc_delta - (-0.020216579035)).abs() < 1e-8);

        let check_r1 = |sym: &str, expected: f64| {
            let idx = study.index_of_element(sym).unwrap();
            let got = study.elements[idx].rank1_share;
            assert!(
                (got - expected).abs() < 1e-8,
                "{sym} rank1_share got {got}, expected {expected}"
            );
        };
        check_r1("Au", 0.878893922373);
        check_r1("Pt", 0.940549437867);
        check_r1("Cr", 0.932256869271);
        check_r1("Ta", 0.916435112599);
        check_r1("Pb", 0.563696964583);

        let au = &study.elements[study.index_of_element("Au").unwrap()];
        let pt = &study.elements[study.index_of_element("Pt").unwrap()];
        let nb = &study.elements[study.index_of_element("Nb").unwrap()];
        let v = &study.elements[study.index_of_element("V").unwrap()];
        assert!(au.rank1_share > 0.85 && au.mean_pairwise_cosine > 0.65 && !au.decoupled_ribbon);
        assert!(au.diagnosis.dominant_mode.contains("ΔC₄₄"));
        assert!(pt.rank1_share > 0.93 && pt.mean_pairwise_cosine > 0.88 && !pt.decoupled_ribbon);
        assert!(nb.rank1_share > 0.84 && nb.mean_pairwise_cosine < 0.15 && nb.decoupled_ribbon);
        assert!(
            v.rank1_share > 0.80
                && v.mean_pairwise_cosine < 0.15
                && v.decoupled_ribbon
                && v.born_refused_models == 3
        );
    }

    #[test]
    fn fp32_round_first_amplifies_t4_second_difference_elastic_corruption() {
        let noisy = GeometryStudy::evaluate(GeometrySettings {
            precision: CurvaturePrecision::Fp32RoundFirst,
            strain_delta: 0.001,
            energy_offset_ev: -10_000,
            ..GeometrySettings::default()
        })
        .expect("evaluate noisy fp32");
        assert!(
            noisy.max_t4_corruption_gpa > 20.0,
            "expected >20 GPa T4 finite-strain corruption at delta=0.001 & -10,000 eV, got {}",
            noisy.max_t4_corruption_gpa
        );
    }

    #[test]
    fn lab_example_and_minimal_custom_csv_import_and_saved_study_replay_verify_offline() {
        let lab = GeometryStudy::lab_example(GeometrySettings::default()).expect("lab example");
        assert_eq!(lab.source_kind, GeometrySourceKind::LabExample12);
        assert_eq!(lab.total_cells, 12);
        assert_eq!(lab.born_stable_cells, 11);
        assert_eq!(lab.born_refused_cells, 1);
        assert!(lab.factorial.available);
        assert!(lab.factorial.s_functional > 0.10);

        let licl = &lab.elements[lab.index_of_element("LiCl").unwrap()];
        let vcrti = &lab.elements[lab.index_of_element("VCrTi").unwrap()];
        let cuau = &lab.elements[lab.index_of_element("CuAu").unwrap()];
        assert!(!licl.decoupled_ribbon && licl.rank1_share > 0.85);
        assert!(vcrti.decoupled_ribbon && vcrti.born_refused_models == 1);
        assert!(cuau.rank1_share < 0.72);

        let saved = lab.to_document_bytes(1).expect("serialize geometry study");
        assert!(is_geometry_study_json(&saved));
        let (replayed, sel_idx, _) =
            GeometryStudy::replay_document(&saved).expect("replay geometry study");
        assert_eq!(sel_idx, 1);
        assert_eq!(replayed.born_stable_cells, 11);

        let tampered = String::from_utf8(saved).unwrap().replacen(
            "\"born_stable_cells\": 11",
            "\"born_stable_cells\": 12",
            1,
        );
        assert!(GeometryStudy::replay_document(tampered.as_bytes()).is_err());

        let minimal_csv = "\
material,model_id,ref_c11_gpa,ref_c12_gpa,ref_c44_gpa,pred_c11_gpa,pred_c12_gpa,pred_c44_gpa
MgO,mace_pbe,297.0,95.0,156.0,281.0,94.0,145.0
MgO,nequip_pbe,297.0,95.0,156.0,278.0,93.5,143.0
";
        assert!(is_geometry_csv(minimal_csv.as_bytes()));
        let custom =
            GeometryStudy::from_csv_bytes(minimal_csv.as_bytes(), GeometrySettings::default())
                .expect("minimal 8-col CSV");
        assert_eq!(custom.source_kind, GeometrySourceKind::CustomLabCsv);
        assert_eq!(custom.total_cells, 2);
        let gpu_csv = custom.to_canonical_gpu_csv().expect("canonical gpu csv");
        assert!(gpu_csv.lines().count() == 3);
    }

    #[test]
    fn four_tier_paired_dft_baseline_switcher_and_epistemic_attribution_verified() {
        for anchor in GeometryReferenceAnchor::ALL {
            let st = GeometryStudy::evaluate(GeometrySettings {
                reference_anchor: anchor,
                ..GeometrySettings::default()
            })
            .unwrap_or_else(|e| panic!("anchor {anchor:?} failed: {e}"));

            if anchor == GeometryReferenceAnchor::ElkFpLapwAllElectronPbe0K {
                assert_eq!(st.elements.len(), 5);
                assert_eq!(st.total_cells, 55);
                let v_row = &st.elements[st.index_of_element("V").unwrap()];
                assert!((v_row.ref_c11_gpa - 251.323).abs() < 1e-6);
                let dft = v_row.four_tier_dft.as_ref().expect("4-tier populated");
                assert!(dft.ae_fplapw_minus_paw_cprime_gpa.is_some());
                assert!(dft.ae_fplapw_minus_paw_c44_gpa.is_some());
                assert!(dft.coarse_kgrid_note.as_ref().unwrap().contains("13³"));
            } else {
                assert_eq!(st.elements.len(), 15);
                assert_eq!(st.total_cells, 165);
                let cr_row = &st.elements[st.index_of_element("Cr").unwrap()];
                let cr_dft = cr_row.four_tier_dft.as_ref().expect("Cr 4-tier");
                assert_eq!(cr_dft.spin_protocol, "afm_b2");
                assert!(cr_dft.spin_jump_note.as_ref().unwrap().contains("AFM-B2"));
                assert!((cr_dft.pbe_magmom_mu_b - 1.09).abs() < 1e-3);
                assert!((cr_dft.r2scan_magmom_mu_b - 2.22).abs() < 1e-3);

                let al_row = &st.elements[st.index_of_element("Al").unwrap()];
                let al_dft = al_row.four_tier_dft.as_ref().unwrap();
                assert!(al_dft.coarse_kgrid_note.as_ref().unwrap().contains("15³"));
            }
        }
    }

    #[test]
    fn kelvin_6x6_mouhat_coudert_anisotropic_crystals_and_jacobi_nxn_verified() {
        // Verify eigen_sym_nxn preserves signed negative eigenvalues and orthogonality up to n=21.
        let mat6 = [
            10.0, 2.0, 0.0, 0.0, 0.0, 0.0, //
            2.0, 10.0, 0.0, 0.0, 0.0, 0.0, //
            0.0, 0.0, 8.0, 0.0, 0.0, 0.0, //
            0.0, 0.0, 0.0, 6.0, 0.0, 0.0, //
            0.0, 0.0, 0.0, 0.0, 4.0, 0.0, //
            0.0, 0.0, 0.0, 0.0, 0.0, -3.5, //
        ];
        let (eigs, vecs) = eigen_sym_nxn(&mat6, 6);
        assert!((eigs[0] - 12.0).abs() < 1e-12);
        assert!((eigs[1] - 8.0).abs() < 1e-12);
        assert!((eigs[2] - 8.0).abs() < 1e-12);
        assert!((eigs[5] - (-3.5)).abs() < 1e-12);
        assert_eq!(vecs.len(), 6);

        // Verify bundled 12-row 6x6 Kelvin template (Ti HCP, ZrO2 tetragonal, LiFePO4 orthorhombic):
        assert!(is_geometry_csv(LAB_KELVIN_6X6_TEMPLATE_CSV.as_bytes()));
        let kelvin_study = GeometryStudy::kelvin_example(GeometrySettings::default())
            .expect("kelvin 6x6 template");
        assert!(kelvin_study.has_anisotropic_kelvin());
        assert_eq!(kelvin_study.elements.len(), 3);
        assert_eq!(kelvin_study.total_cells, 12);
        assert_eq!(kelvin_study.born_stable_cells, 11);
        assert_eq!(kelvin_study.born_refused_cells, 1);

        let ti = &kelvin_study.elements[kelvin_study.index_of_element("Ti").unwrap()];
        assert_eq!(ti.structure, "hcp");
        assert_eq!(ti.active_component_count, 5);
        assert_eq!(ti.born_stable_models, 4);
        assert!(ti.kelvin_ref_eigenvalues_gpa.unwrap()[5] > 0.0);

        let zro2 = &kelvin_study.elements[kelvin_study.index_of_element("ZrO2").unwrap()];
        assert_eq!(zro2.structure, "tetragonal");
        assert_eq!(zro2.active_component_count, 6);
        assert_eq!(zro2.born_stable_models, 3);
        assert_eq!(zro2.born_refused_models, 1);

        let lfp = &kelvin_study.elements[kelvin_study.index_of_element("LiFePO4").unwrap()];
        assert_eq!(lfp.structure, "orthorhombic");
        assert_eq!(lfp.active_component_count, 9);
        assert_eq!(lfp.born_stable_models, 4);

        // Round-trip save & offline replay + negative control tamper refusal!
        let saved = kelvin_study
            .to_document_bytes(1)
            .expect("save kelvin study");
        let (replayed, sel, _) = GeometryStudy::replay_document(&saved).expect("replay kelvin");
        assert_eq!(sel, 1);
        assert_eq!(replayed.born_stable_cells, 11);
        let tampered = String::from_utf8(saved).unwrap().replacen(
            "\"born_stable_cells\": 11",
            "\"born_stable_cells\": 12",
            1,
        );
        assert!(GeometryStudy::replay_document(tampered.as_bytes()).is_err());

        // Also test HCP shorthand CSV omitting c22/c23/c55/c66!
        let hcp_shorthand = "\
element,structure,model_id,ref_c11_gpa,ref_c12_gpa,ref_c13_gpa,ref_c33_gpa,ref_c44_gpa,pred_c11_gpa,pred_c12_gpa,pred_c13_gpa,pred_c33_gpa,pred_c44_gpa
Mg,hcp,grace_pbe,63.5,25.9,21.7,66.5,18.4,61.0,26.5,22.0,64.8,17.9
Mg,hcp,mace_pbe,63.5,25.9,21.7,66.5,18.4,62.2,26.1,21.9,65.2,18.1
";
        let mg =
            GeometryStudy::from_csv_bytes(hcp_shorthand.as_bytes(), GeometrySettings::default())
                .expect("HCP shorthand CSV");
        assert_eq!(mg.born_stable_cells, 2);
        assert_eq!(mg.elements[0].active_component_count, 5);
    }
}
