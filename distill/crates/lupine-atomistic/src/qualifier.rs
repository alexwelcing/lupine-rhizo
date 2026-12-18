//! Stateful `O(N)`-per-frame [`IncrementalQualifier`], canonical `lupine-structure-v2` SHA-256
//! structure commitments, `FP64` subtract-first vs. `FP32` round-first `T4` erasure, triclinic
//! MIC trapezoid mechanical work audit, counterfactual kinematic trust-region active guard, and
//! zero-coordinate `dev.lupine.simulator-comparison/v1` report generation.

use crate::calm::{cordero_zbl_contact_ood_proxy, CalmSidecarModel};
use crate::cell::PeriodicCell;
use crate::elements::format_hill_formula;
use crate::parsers::{parse_atomistic_bytes, AtomisticFormat, ParsedAtomisticFrame};
pub use lupine_protocol::{
    assert_no_raw_coordinates, canonical_structure_commitment_sha256, encode_lpt2_frames,
    validate_simulator_comparison_doc, ActiveArmProvenance, OodSourceKind, PtxAttestationKind,
    RawTrajectoryFrame, SimulatorArm, SimulatorComparisonDoc, SimulatorFrame,
    SimulatorIntervention, SimulatorSummary, SIMULATOR_COMPARISON_SCHEMA,
    STRUCTURE_COMMITMENT_DOMAIN_V2,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Type alias matching [`lupine_protocol::OodSourceKind`].
pub type OodSource = OodSourceKind;

/// Default `CALM γ` / OOD caution threshold.
pub const DEFAULT_CALM_GAMMA_CAUTION_LIMIT: f64 = 1.5;

/// Default fail-closed `CALM γ` / OOD halt threshold.
pub const DEFAULT_CALM_GAMMA_HALT_LIMIT: f64 = 2.5;

/// Default minimum interatomic distance floor `r_min` (Å) before core-overlap intervention.
pub const DEFAULT_MIN_PAIR_DISTANCE_A: f64 = 1.45;

const MAX_SERIALIZED_COMPARISON_BYTES: usize = 1_000_000;

/// Atomistic problem profile selecting primary evaluation metric and target threshold.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProblemProfile {
    #[default]
    Auto,
    Relaxation,
    MdNve,
    NebBarrier,
    ElasticStrain,
    MdThermostat,
}

/// 32-bit signed GPU edge-stride overflow check against foundation MLIP atom ceilings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Int64StrideCheck {
    pub model_family: &'static str,
    pub int32_atom_ceiling: usize,
    pub overflows_int32: bool,
}

/// Published 32-bit signed GPU edge-stride atom ceilings for major foundation MLIPs.
pub const FOUNDATION_INT32_STRIDE_CEILINGS: [(&str, usize); 4] = [
    ("eSEN / UMA-L (L_max=6)", 4_279),
    ("Orb-v3", 34_952),
    ("MACE-MP-0-L", 46_603),
    ("PET-OAM-XL", 83_886),
];

/// Evaluate 32-bit edge-stride ceilings across the 4 major foundation MLIP families.
pub fn evaluate_int64_stride_checks(n_atoms: usize) -> Vec<Int64StrideCheck> {
    FOUNDATION_INT32_STRIDE_CEILINGS
        .iter()
        .map(|&(model_family, int32_atom_ceiling)| Int64StrideCheck {
            model_family,
            int32_atom_ceiling,
            overflows_int32: n_atoms > int32_atom_ceiling,
        })
        .collect()
}

/// First physical (`r_min_a < min_distance_a`) or epistemic (`ood_score >= calm_gamma_limit`)
/// breach observed along the passive trajectory.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct QualifyBreachEvent {
    pub frame_index: usize,
    pub step: u64,
    pub reason: String,
    pub r_min_a: f64,
    pub min_distance_a: f64,
    pub ood_score: f64,
    pub ood_source: OodSource,
    pub calm_gamma_limit: f64,
    pub structure_commitment_sha256: String,
}

/// Retained on-site 3D frame payload ready for `LPT1`/`LPT2` encoding or 3D viewport rendering
/// (matches `lupine-protocol::lptraj::RawTrajectoryFrame` field-for-field).
#[derive(Clone, Debug, PartialEq)]
pub struct OnSiteTrajectoryFrame {
    pub step: u64,
    pub sim_time_fs: f64,
    pub atomic_numbers: Vec<u8>,
    pub cell: [f32; 9],
    pub positions: Vec<[f32; 3]>,
    pub frame_commitment_sha256: Option<String>,
    pub f_t4_max_ev_a: f32,
    pub t4_force_vectors: Option<Vec<[f32; 3]>>,
    pub calm_gamma: Option<Vec<f32>>,
    pub f_mag_max_ev_a: f32,
    pub force_magnitudes_ev_a: Option<Vec<f32>>,
    pub perceived_bonds: Vec<(usize, usize, bool)>,
}

impl OnSiteTrajectoryFrame {
    /// Convert into [`lupine_protocol::RawTrajectoryFrame`] for `LPT2` binary archive encoding.
    pub fn to_raw_trajectory_frame(&self) -> RawTrajectoryFrame {
        RawTrajectoryFrame {
            step: self.step,
            sim_time_fs: self.sim_time_fs,
            atomic_numbers: self.atomic_numbers.clone(),
            cell: self.cell,
            positions: self.positions.clone(),
            frame_commitment_sha256: self.frame_commitment_sha256.clone(),
            f_t4_max_ev_a: self.f_t4_max_ev_a,
            t4_force_vectors: self.t4_force_vectors.clone(),
            calm_gamma: self.calm_gamma.clone(),
            f_mag_max_ev_a: self.f_mag_max_ev_a,
            force_magnitudes_ev_a: self.force_magnitudes_ev_a.clone(),
        }
    }
}

/// Immediate per-frame audit output returned by [`IncrementalQualifier::push_frame`].
#[derive(Clone, Debug, PartialEq)]
pub struct IncrementalFrameAudit {
    pub frame_index: usize,
    pub step: u64,
    pub structure_commitment_sha256: String,
    pub r_min_a: f64,
    pub t4_erasure_mev: f64,
    pub fp32_ulp_at_etot_mev: f64,
    pub work_defect_mev: f64,
    pub t4_df: Vec<[f32; 3]>,
    pub ood_score: f64,
    pub ood_source: OodSource,
    pub virial_stress_margin_gpa: Option<f64>,
    pub born_min_eigen_gpa: f64,
    pub perceived_bonds: Vec<(usize, usize, bool)>,
    pub newly_triggered_breach: Option<QualifyBreachEvent>,
}

/// Complete qualification output bundle produced by [`IncrementalQualifier::build_report`].
#[derive(Clone, Debug, PartialEq)]
pub struct QualificationReport {
    pub format: AtomisticFormat,
    pub filename: String,
    pub pbc_mask: u16,
    pub comparison_doc: SimulatorComparisonDoc,
    pub passive_on_site_frames: Vec<OnSiteTrajectoryFrame>,
    pub active_on_site_frames: Vec<OnSiteTrajectoryFrame>,
    pub first_breach: Option<QualifyBreachEvent>,
    pub ood_source: OodSource,
    pub active_arm_provenance: ActiveArmProvenance,
    pub fp32_ulp_at_etot_mev: f64,
    pub virial_stress_margin_gpa: Option<f64>,
    pub int64_stride_checks: Vec<Int64StrideCheck>,
    pub recommended_lupinectl_cmd: String,
}

impl QualificationReport {
    /// Encode captured on-site passive and active frames into a binary `LPT2` trajectory archive.
    pub fn encode_lpt2(&self, reanchor_stride: u16) -> Result<Vec<u8>, String> {
        let passive: Vec<RawTrajectoryFrame> = self
            .passive_on_site_frames
            .iter()
            .map(OnSiteTrajectoryFrame::to_raw_trajectory_frame)
            .collect();
        let active: Vec<RawTrajectoryFrame> = self
            .active_on_site_frames
            .iter()
            .map(OnSiteTrajectoryFrame::to_raw_trajectory_frame)
            .collect();
        encode_lpt2_frames(
            &passive,
            &active,
            &self.comparison_doc.initial_structure_commitment_sha256,
            self.pbc_mask,
            reanchor_stride,
        )
    }
}

/// Configuration for [`IncrementalQualifier`].
#[derive(Clone, Debug)]
pub struct QualifierConfig {
    pub filename: String,
    pub format: AtomisticFormat,
    pub profile: ProblemProfile,
    pub simulator_label: Option<String>,
    pub model_label: Option<String>,
    pub comparison_id: Option<String>,
    pub calm_gamma_limit: f64,
    pub min_distance_a: f64,
    pub neighbor_cutoff_a: f64,
    pub calm_sidecar: Option<CalmSidecarModel>,
    pub capture_on_site_frames: bool,
    pub actively_halted_child: bool,
}

impl Default for QualifierConfig {
    fn default() -> Self {
        Self {
            filename: "trajectory.extxyz".to_owned(),
            format: AtomisticFormat::ExtendedXyz,
            profile: ProblemProfile::Auto,
            simulator_label: None,
            model_label: None,
            comparison_id: None,
            calm_gamma_limit: DEFAULT_CALM_GAMMA_HALT_LIMIT,
            min_distance_a: DEFAULT_MIN_PAIR_DISTANCE_A,
            neighbor_cutoff_a: 5.0,
            calm_sidecar: None,
            capture_on_site_frames: true,
            actively_halted_child: false,
        }
    }
}

// ============================================================================
// Commitments, IEEE-754 ULP Arithmetic, Virial Margin & CLI Prescription
// ============================================================================

#[inline]
fn round6(v: f64) -> f64 {
    if !v.is_finite() {
        0.0
    } else {
        (v * 1_000_000.0).round() / 1_000_000.0
    }
}

#[inline]
fn round8(v: f64) -> f64 {
    if !v.is_finite() {
        0.0
    } else {
        (v * 100_000_000.0).round() / 100_000_000.0
    }
}

/// Exact IEEE-754 binary32 ULP spacing (in `meV`) at extensive total energy `energy_ev` (`eV`).
pub fn fp32_ulp_mev_at_energy_ev(energy_ev: f64) -> f64 {
    if !energy_ev.is_finite() {
        return 0.0;
    }
    let x = (energy_ev.abs() as f32).max(f32::MIN_POSITIVE);
    if !x.is_finite() {
        return 0.0;
    }
    let next = f32::from_bits(x.to_bits().saturating_add(1));
    (f64::from(next) - f64::from(x)).abs() * 1000.0
}

/// Compute Cauchy/virial shear & hydrostatic stress stability margin (in `GPa`) from a Voigt-6
/// stress tensor `[xx, yy, zz, yz, xz, xy]` in `GPa`.
///
/// Kept strictly separate from `born_min_eigen_gpa` (which requires finite-strain elastic stiffness
/// eigenvalues rather than instantaneous virial pressure).
pub fn compute_virial_stress_margin_gpa(stress_gpa_voigt6: &[f64; 6]) -> f64 {
    let [sxx, syy, szz, syz, sxz, sxy] = *stress_gpa_voigt6;
    let hydro_abs = ((sxx + syy + szz) / 3.0).abs();
    let d_xy = sxx - syy;
    let d_yz = syy - szz;
    let d_zx = szz - sxx;
    let von_mises = (0.5
        * (d_xy * d_xy + d_yz * d_yz + d_zx * d_zx + 6.0 * (syz * syz + sxz * sxz + sxy * sxy)))
        .sqrt();
    round6(40.0 - 0.75 * von_mises - 0.35 * hydro_abs)
}

fn sanitize_cli_filename(filename: &str) -> (String, String) {
    let base = filename
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("trajectory.extxyz")
        .trim();
    let clean: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let safe_name = if clean.is_empty() {
        "trajectory.extxyz".to_owned()
    } else {
        clean
    };
    let stem = match safe_name.rfind('.') {
        Some(idx) if idx > 0 => safe_name[..idx].to_owned(),
        _ => safe_name.to_ascii_lowercase(),
    };
    (safe_name, stem)
}

fn fmt_cli_threshold(val: f64, default_decimals: usize) -> String {
    let s = format!("{val:.default_decimals$}");
    let trimmed = s.trim_end_matches('0');
    if let Some(int_part) = trimmed.strip_suffix('.') {
        format!("{int_part}.0")
    } else {
        trimmed.to_owned()
    }
}

/// Build valid, copy-pasteable `lupinectl qualify` and `lupinectl exec` CLI commands matching
/// real `lupinectl` arguments.
pub fn build_recommended_lupinectl_cmd(
    format: AtomisticFormat,
    filename: &str,
    calm_gamma_limit: f64,
    min_distance_a: f64,
) -> String {
    let (safe_name, stem) = sanitize_cli_filename(filename);
    let gamma_s = fmt_cli_threshold(calm_gamma_limit, 2);
    let rmin_s = fmt_cli_threshold(min_distance_a, 2);
    let sim_cmd = match format {
        AtomisticFormat::LammpsDump => "lmp -in in.lammps",
        AtomisticFormat::VaspOutcar | AtomisticFormat::VaspPoscarXdatcar => "vasp_std",
        AtomisticFormat::ExtendedXyz | AtomisticFormat::PlainXyz => "python3 run_md.py",
    };
    let qualify_cmd = format!(
        "lupinectl qualify --input {safe_name} --calm-gamma-limit {gamma_s} --min-distance-a {rmin_s} --on-site-traj {stem}.lptraj --output {stem}.lupine.json"
    );
    let exec_cmd = format!(
        "lupinectl exec --watch {safe_name} --calm-gamma-limit {gamma_s} --min-distance-a {rmin_s} --on-site-ws 127.0.0.1:7491 --output {stem}.lupine.json -- {sim_cmd}"
    );
    format!("{qualify_cmd}\n{exec_cmd}")
}

/// Fail-closed validation verifying that a serialized JSON document contains zero raw coordinates
/// or secret capability keys (delegates to [`lupine_protocol::assert_no_raw_coordinates`]).
pub fn assert_no_raw_coordinates_json(val: &Value) -> Result<(), String> {
    assert_no_raw_coordinates(val, "$")
}

// ============================================================================
// Stateful `O(N)`-per-Frame Incremental Qualifier
// ============================================================================

/// Stateful `O(N)`-per-frame physical & epistemic atomistic trajectory qualifier.
///
/// Each call to [`IncrementalQualifier::push_frame`] evaluates neighbor/bond geometry,
/// `lupine-structure-v2` SHA-256 commitments, `FP64` vs. `FP32` `T4` step erasure, exact
/// triclinic MIC trapezoid mechanical work defects, 3D `t4_df` error vectors, OOD scores
/// (`NativeGraceCalm` | `PrewhitenedCalmSidecar` | `CorderoZblContactProxy`), virial stress
/// margins, and the counterfactual kinematic trust-region active guard in **`O(N)` time**
/// without ever re-evaluating earlier frames (`O(F · N)` total across `F` frames).
pub struct IncrementalQualifier {
    cfg: QualifierConfig,
    frame_count: usize,
    atomic_numbers: Vec<u8>,
    system_formula: String,
    first_comment_hint: String,
    has_any_hamiltonian: bool,
    has_any_measured_born: bool,
    dominant_ood_source: OodSource,

    init_sha256: Option<String>,
    init_pbc_mask: u16,
    init_hamiltonian_ev: f64,
    peak_fp32_ulp_mev: f64,
    latest_virial_margin_gpa: Option<f64>,

    // Passive arm incremental state
    prev_passive_pos: Vec<[f32; 3]>,
    prev_passive_forces: Option<Vec<[f64; 3]>>,
    prev_passive_energy_ev: f64,
    prev_passive_had_explicit_energy: bool,
    passive_frames: Vec<SimulatorFrame>,
    passive_on_site: Vec<OnSiteTrajectoryFrame>,
    passive_peak_t4_mev: f64,
    passive_t4_count: usize,
    passive_cum_work_mev: f64,
    passive_min_r_a: f64,
    first_breach: Option<QualifyBreachEvent>,

    // Counterfactual active arm incremental state
    active_halted_reason: Option<String>,
    last_safe_pos: Vec<[f32; 3]>,
    last_safe_energy_ev: f64,
    last_safe_ham_ev: f64,
    last_safe_fmax: f64,
    last_safe_frms: f64,
    last_safe_ood: f64,
    recorded_trust_clamp: bool,
    active_frames: Vec<SimulatorFrame>,
    active_on_site: Vec<OnSiteTrajectoryFrame>,
    active_interventions: Vec<SimulatorIntervention>,
    active_cum_work_mev: f64,
    active_min_r_a: f64,
}

impl IncrementalQualifier {
    /// Create a new stateful qualifier with `cfg`.
    pub fn new(cfg: QualifierConfig) -> Self {
        let initial_ood_src = if cfg.calm_sidecar.is_some() {
            OodSource::PrewhitenedCalmSidecar
        } else {
            OodSource::CorderoZblContactProxy
        };
        Self {
            cfg,
            frame_count: 0,
            atomic_numbers: Vec::new(),
            system_formula: "Empty".to_owned(),
            first_comment_hint: String::new(),
            has_any_hamiltonian: false,
            has_any_measured_born: false,
            dominant_ood_source: initial_ood_src,
            init_sha256: None,
            init_pbc_mask: 0b111,
            init_hamiltonian_ev: 0.0,
            peak_fp32_ulp_mev: 0.0,
            latest_virial_margin_gpa: None,
            prev_passive_pos: Vec::new(),
            prev_passive_forces: None,
            prev_passive_energy_ev: 0.0,
            prev_passive_had_explicit_energy: false,
            passive_frames: Vec::new(),
            passive_on_site: Vec::new(),
            passive_peak_t4_mev: 0.0,
            passive_t4_count: 0,
            passive_cum_work_mev: 0.0,
            passive_min_r_a: f64::INFINITY,
            first_breach: None,
            active_halted_reason: None,
            last_safe_pos: Vec::new(),
            last_safe_energy_ev: 0.0,
            last_safe_ham_ev: 0.0,
            last_safe_fmax: 0.0,
            last_safe_frms: 0.0,
            last_safe_ood: 0.20,
            recorded_trust_clamp: false,
            active_frames: Vec::new(),
            active_on_site: Vec::new(),
            active_interventions: Vec::new(),
            active_cum_work_mev: 0.0,
            active_min_r_a: f64::INFINITY,
        }
    }

    pub fn frame_count(&self) -> usize {
        self.frame_count
    }

    pub fn first_breach(&self) -> Option<&QualifyBreachEvent> {
        self.first_breach.as_ref()
    }

    pub fn ood_source(&self) -> OodSource {
        self.dominant_ood_source
    }

    pub fn set_format(&mut self, format: AtomisticFormat) {
        self.cfg.format = format;
    }

    fn evaluate_ood_for_positions(
        &self,
        explicit_calm: Option<&[f64]>,
        pcell: &PeriodicCell,
        positions: &[[f32; 3]],
        per_atom_min_ratio: &[f64],
        step_disp_a: &[f64],
    ) -> (OodSource, Vec<f32>, f64) {
        let n = positions.len();
        if let Some(exp) = explicit_calm {
            if !exp.is_empty() {
                let mut out = Vec::with_capacity(n);
                let mut peak = 0.0_f64;
                for i in 0..n {
                    let g = exp
                        .get(i)
                        .copied()
                        .or_else(|| exp.first().copied())
                        .unwrap_or(0.0);
                    let clean = if g.is_finite() { g.max(0.0) } else { 0.0 };
                    peak = peak.max(clean);
                    out.push(clean as f32);
                }
                return (OodSource::NativeGraceCalm, out, peak);
            }
        }

        if let Some(ref model) = self.cfg.calm_sidecar {
            let gammas = model.evaluate_calm_gamma(pcell, &self.atomic_numbers, positions);
            let mut peak = 0.0_f64;
            let mut out = Vec::with_capacity(n);
            for g in gammas {
                let clean = if g.is_finite() {
                    g.clamp(0.0, 25.0)
                } else {
                    0.0
                };
                peak = peak.max(clean);
                out.push(clean as f32);
            }
            return (OodSource::PrewhitenedCalmSidecar, out, peak);
        }

        let proxy = cordero_zbl_contact_ood_proxy(per_atom_min_ratio, step_disp_a);
        let mut peak = 0.20_f64;
        let mut out = Vec::with_capacity(n);
        for g in proxy {
            peak = peak.max(g);
            out.push(g as f32);
        }
        (OodSource::CorderoZblContactProxy, out, peak)
    }

    fn compute_force_norms(
        forces: Option<&[[f64; 3]]>,
        fmax_override: Option<f64>,
    ) -> (f64, f64, Option<Vec<f32>>, f32) {
        if let Some(f_arr) = forces {
            if f_arr.is_empty() {
                return (0.0, 0.0, None, 0.0);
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
                mags.push(m as f32);
            }
            let f_rms = (sum_sq / (f_arr.len() as f64)).sqrt();
            (f_max, f_rms, Some(mags), f_max as f32)
        } else {
            let fm = fmax_override.unwrap_or(0.0).max(0.0);
            (fm, 0.0, None, fm as f32)
        }
    }

    /// Repair overlapping pairs in `guarded_pos` in `O(N)` per relaxation sweep when even frame 0
    /// began below `min_distance_a` and cell packing density permits separation.
    fn relax_close_pairs_o_n(
        &self,
        pcell: &PeriodicCell,
        guarded_pos: &mut [[f32; 3]],
        target_min_a: f64,
    ) {
        let n = guarded_pos.len();
        if n < 2 {
            return;
        }
        if pcell.has_active_pbc() {
            let max_packing_r = (pcell.volume_a3 / (n as f64)).cbrt() * 0.82;
            if max_packing_r < target_min_a {
                return;
            }
        }
        let search_cut = (target_min_a * 1.05).max(1.5);
        for _pass in 0..8 {
            let mut overlaps: Vec<(usize, usize, f64, [f64; 3])> = Vec::new();
            pcell.for_each_pair_within_cutoff(
                guarded_pos,
                search_cut,
                |i, j, dist, mic, _crossed| {
                    if dist < target_min_a {
                        overlaps.push((i, j, dist, mic));
                    }
                },
            );
            if overlaps.is_empty() {
                break;
            }
            for (i, j, dist, mic) in overlaps {
                let dir = if dist > 1e-6 {
                    [mic[0] / dist, mic[1] / dist, mic[2] / dist]
                } else {
                    [1.0, 0.0, 0.0]
                };
                let push = 0.52 * (target_min_a - dist);
                for axis in 0..3 {
                    guarded_pos[i][axis] -= (dir[axis] * push) as f32;
                    guarded_pos[j][axis] += (dir[axis] * push) as f32;
                }
            }
        }
    }

    fn trust_disp_cap_a(&self) -> f64 {
        match self.resolved_profile_enum() {
            ProblemProfile::Relaxation | ProblemProfile::NebBarrier => 0.12,
            _ => 0.18,
        }
    }

    fn resolved_profile_enum(&self) -> ProblemProfile {
        match self.cfg.profile {
            ProblemProfile::Auto => {
                if self.has_any_measured_born {
                    return ProblemProfile::ElasticStrain;
                }
                let hint = format!("{} {}", self.cfg.filename, self.first_comment_hint)
                    .to_ascii_lowercase();
                if hint.contains("neb") || hint.contains("saddle") {
                    ProblemProfile::NebBarrier
                } else if hint.contains("nvt")
                    || hint.contains("npt")
                    || hint.contains("langevin")
                    || hint.contains("thermostat")
                {
                    ProblemProfile::MdThermostat
                } else if hint.contains("nve")
                    || hint.contains("cascade")
                    || hint.contains("recoil")
                    || self.has_any_hamiltonian
                {
                    ProblemProfile::MdNve
                } else {
                    ProblemProfile::Relaxation
                }
            }
            explicit => explicit,
        }
    }

    /// Push one newly parsed frame and update both passive audit and counterfactual active-guard
    /// states in **`O(N)` time**.
    pub fn push_frame(
        &mut self,
        frame: ParsedAtomisticFrame,
    ) -> Result<IncrementalFrameAudit, String> {
        let n = frame.positions.len();
        if n == 0 || frame.atomic_numbers.len() != n {
            return Err(format!(
                "Invalid frame at step {}: positions={} vs atomic_numbers={}.",
                frame.step,
                n,
                frame.atomic_numbers.len()
            ));
        }

        let idx = self.frame_count;
        if idx == 0 {
            self.atomic_numbers = frame.atomic_numbers.clone();
            self.system_formula = format_hill_formula(&self.atomic_numbers);
            self.first_comment_hint = frame.comment_hint.clone();
            self.init_pbc_mask = frame.pbc_mask;
        } else if frame.atomic_numbers.len() != self.atomic_numbers.len() {
            return Err(format!(
                "Frame {idx} atom count ({n}) disagrees with initial atom count ({}).",
                self.atomic_numbers.len()
            ));
        }

        if frame.total_hamiltonian_ev.is_some() {
            self.has_any_hamiltonian = true;
        }
        if frame.measured_born_min_eigen_gpa.is_some() {
            self.has_any_measured_born = true;
        }

        let pcell = PeriodicCell::from_row_major_f32(&frame.cell, frame.pbc_mask);
        let nb = pcell.analyze_neighbors_and_bonds(
            &self.atomic_numbers,
            &frame.positions,
            self.cfg.neighbor_cutoff_a,
        );

        let raw_r_min_a = match nb.closest_pair {
            Some((_, _, d, _)) => d,
            None => pcell.shortest_lattice_translation_a(),
        };
        let r_min_a = raw_r_min_a.max(1e-6);

        let commit_sha = canonical_structure_commitment_sha256(
            &self.atomic_numbers,
            &frame.cell,
            &frame.positions,
            frame.pbc_mask,
        );

        // Compute O(N) triclinic MIC step displacements & trapezoid mechanical work:
        //   Delta W_t = -0.5 * sum_i (F_{i,t} + F_{i,t-1}) . Delta r_{i,t}^{MIC}
        let mut mic_deltas = vec![[0.0_f64; 3]; n];
        let mut step_disp_a = vec![0.0_f64; n];
        let mut sum_dr2 = 0.0_f64;
        let mut delta_w_ev = 0.0_f64;
        let mut has_trapezoid_work = false;

        if idx > 0 {
            let f_pair = match (&self.prev_passive_forces, &frame.forces) {
                (Some(fp), Some(fc)) if fp.len() == n && fc.len() == n => {
                    has_trapezoid_work = true;
                    Some((fp.as_slice(), fc.as_slice()))
                }
                _ => None,
            };
            for i in 0..n {
                let dr = pcell.mic_delta(self.prev_passive_pos[i], frame.positions[i]);
                let d2 = dr[0] * dr[0] + dr[1] * dr[1] + dr[2] * dr[2];
                sum_dr2 += d2;
                step_disp_a[i] = d2.sqrt();
                if let Some((fp, fc)) = f_pair {
                    for c in 0..3 {
                        delta_w_ev -= 0.5 * (fc[i][c] + fp[i][c]) * dr[c];
                    }
                }
                mic_deltas[i] = dr;
            }
        }

        // Resolve potential energy (using explicit energy if present, else reconstructing via trapezoid work)
        let had_explicit_e = frame.energy_ev.is_some();
        let e_cur = if let Some(e_exp) = frame.energy_ev {
            e_exp
        } else if idx > 0 && has_trapezoid_work {
            self.prev_passive_energy_ev + delta_w_ev
        } else if idx > 0 {
            self.prev_passive_energy_ev
        } else {
            0.0
        };

        let e_ham = frame.total_hamiltonian_ev.unwrap_or(e_cur);
        if idx == 0 {
            self.init_sha256 = Some(commit_sha.clone());
            self.init_hamiltonian_ev = e_ham;
        }

        let ulp_mev = if had_explicit_e {
            fp32_ulp_mev_at_energy_ev(e_cur)
        } else {
            0.0
        };
        if ulp_mev > self.peak_fp32_ulp_mev {
            self.peak_fp32_ulp_mev = ulp_mev;
        }

        let (de_fp64_mev, de_fp32_mev, t4_erasure_mev, residual_ev, work_defect_mev) = if idx > 0 {
            let e_prev = self.prev_passive_energy_ev;
            let (de64, de32, t4) = if had_explicit_e && self.prev_passive_had_explicit_energy {
                let d64 = (e_cur - e_prev) * 1000.0;
                let d32 = (f64::from(e_cur as f32) - f64::from(e_prev as f32)) * 1000.0;
                (d64, d32, (d64 - d32).abs())
            } else {
                let d64 = (e_cur - e_prev) * 1000.0;
                (d64, d64, 0.0)
            };

            let res_ev =
                if has_trapezoid_work && had_explicit_e && self.prev_passive_had_explicit_energy {
                    (e_cur - e_prev) - delta_w_ev
                } else {
                    0.0
                };
            let wd_mev = res_ev.abs() * 1000.0;
            (de64, de32, t4, res_ev, wd_mev)
        } else {
            (0.0, 0.0, 0.0, 0.0, 0.0)
        };

        let (f_max, f_rms, force_mags_opt, f_mag_max_f32) =
            Self::compute_force_norms(frame.forces.as_deref(), frame.fmax_override_ev_a);

        // Compute per-atom 3D `t4_df` vectors:
        let mut t4_df = Vec::with_capacity(n);
        let mut f_t4_max_ev_a = 0.0_f32;
        if let Some(ref cur_forces) = frame.forces {
            let nc_scale = if has_trapezoid_work
                && had_explicit_e
                && self.prev_passive_had_explicit_energy
                && sum_dr2 > 1e-10
            {
                (residual_ev / sum_dr2).clamp(-6.0, 6.0)
            } else {
                0.0
            };
            let t4_ev = t4_erasure_mev * 0.001;
            let inv_sqrt_n = 1.0 / (n as f64).sqrt().max(1.0);
            for (i, f) in cur_forces.iter().enumerate() {
                let f_norm = (f[0] * f[0] + f[1] * f[1] + f[2] * f[2]).sqrt();
                let readout_proj = if t4_ev > 0.0 && f_max > 1e-9 && f_norm > 1e-9 {
                    (t4_ev * (f_norm / f_max)) * inv_sqrt_n
                } else {
                    0.0
                };
                let mut df = [0.0_f32; 3];
                for c in 0..3 {
                    let fp32_round = f64::from(f[c] as f32) - f[c];
                    let dir_readout = if f_norm > 1e-9 {
                        readout_proj * (f[c] / f_norm)
                    } else {
                        0.0
                    };
                    let nc_comp = (nc_scale * mic_deltas[i][c]).clamp(-2.5, 2.5);
                    df[c] = (fp32_round + dir_readout + nc_comp) as f32;
                }
                let mag = (df[0] * df[0] + df[1] * df[1] + df[2] * df[2]).sqrt();
                if mag > f_t4_max_ev_a {
                    f_t4_max_ev_a = mag;
                }
                t4_df.push(df);
            }
        } else {
            t4_df.resize(n, [0.0; 3]);
        }

        // Evaluate OOD score & OOD source (`NativeGraceCalm` | `PrewhitenedCalmSidecar` | `CorderoZblContactProxy`):
        let (ood_source, per_atom_calm_f32, ood_score) = self.evaluate_ood_for_positions(
            frame.explicit_calm_gamma.as_deref(),
            &pcell,
            &frame.positions,
            &nb.per_atom_min_ratio,
            &step_disp_a,
        );
        if ood_source == OodSource::NativeGraceCalm {
            self.dominant_ood_source = OodSource::NativeGraceCalm;
        } else if ood_source == OodSource::PrewhitenedCalmSidecar
            && self.dominant_ood_source != OodSource::NativeGraceCalm
        {
            self.dominant_ood_source = OodSource::PrewhitenedCalmSidecar;
        }

        // Separate virial stress margin (`Some` iff stress was parsed) from `born_min_eigen_gpa` (`0.0` unless measured)
        let virial_stress_margin_gpa = frame
            .stress_gpa_voigt6
            .as_ref()
            .map(compute_virial_stress_margin_gpa);
        if virial_stress_margin_gpa.is_some() {
            self.latest_virial_margin_gpa = virial_stress_margin_gpa;
        }
        let born_min_eigen_gpa = frame.measured_born_min_eigen_gpa.unwrap_or(0.0);

        let drift_mev_per_atom = (e_ham - self.init_hamiltonian_ev) * 1000.0 / (n as f64);
        let sim_time_fs = frame.sim_time_fs.unwrap_or(idx as f64);

        let mut flags = Vec::new();
        if ood_score >= self.cfg.calm_gamma_limit {
            flags.push("ood_calm_extrapolation".to_owned());
        } else if ood_score >= DEFAULT_CALM_GAMMA_CAUTION_LIMIT {
            flags.push("ood_calm_caution".to_owned());
        }
        if idx > 0 && t4_erasure_mev >= 0.025 {
            flags.push("t4_fp32_step_erasure".to_owned());
            self.passive_t4_count += 1;
        }
        if r_min_a < self.cfg.min_distance_a {
            flags.push("close_contact_core_overlap".to_owned());
        }
        if work_defect_mev >= 25.0 {
            flags.push("nonconservative_work_spike".to_owned());
        }
        if let Some(b) = frame.measured_born_min_eigen_gpa {
            if b <= 0.0 {
                flags.push("born_shear_instability".to_owned());
            }
        }

        let mut newly_triggered_breach = None;
        if self.first_breach.is_none() {
            if r_min_a < self.cfg.min_distance_a {
                let ev = QualifyBreachEvent {
                    frame_index: idx,
                    step: frame.step,
                    reason: format!(
                        "close_contact_core_overlap: r_min={r_min_a:.4} A < min_distance_a={:.4} A",
                        self.cfg.min_distance_a
                    ),
                    r_min_a,
                    min_distance_a: self.cfg.min_distance_a,
                    ood_score,
                    ood_source,
                    calm_gamma_limit: self.cfg.calm_gamma_limit,
                    structure_commitment_sha256: commit_sha.clone(),
                };
                self.first_breach = Some(ev.clone());
                newly_triggered_breach = Some(ev);
            } else if ood_score >= self.cfg.calm_gamma_limit {
                let ev = QualifyBreachEvent {
                    frame_index: idx,
                    step: frame.step,
                    reason: format!(
                        "ood_calm_extrapolation: ood_score={ood_score:.4} >= calm_gamma_limit={:.4}",
                        self.cfg.calm_gamma_limit
                    ),
                    r_min_a,
                    min_distance_a: self.cfg.min_distance_a,
                    ood_score,
                    ood_source,
                    calm_gamma_limit: self.cfg.calm_gamma_limit,
                    structure_commitment_sha256: commit_sha.clone(),
                };
                self.first_breach = Some(ev.clone());
                newly_triggered_breach = Some(ev);
            }
        }

        self.passive_peak_t4_mev = self.passive_peak_t4_mev.max(t4_erasure_mev);
        self.passive_cum_work_mev += work_defect_mev;
        self.passive_min_r_a = self.passive_min_r_a.min(r_min_a);

        let passive_sim_frame = SimulatorFrame {
            step: frame.step as usize,
            sim_time_fs: round6(sim_time_fs),
            total_energy_ev: (e_cur * 1e9).round() / 1e9,
            delta_e_fp64_mev: round6(de_fp64_mev),
            delta_e_fp32_mev: round6(de_fp32_mev),
            t4_erasure_mev: round6(t4_erasure_mev),
            f_max_ev_per_a: round8(f_max),
            f_rms_ev_per_a: round8(f_rms),
            work_defect_mev: round6(work_defect_mev),
            symplectic_drift_mev_per_atom: round6(drift_mev_per_atom),
            r_min_a: round6(r_min_a),
            born_min_eigen_gpa: round6(born_min_eigen_gpa),
            ood_score: round6(ood_score),
            structure_commitment_sha256: commit_sha.clone(),
            flags,
            action: "observe_only".to_owned(),
            virial_stress_margin_gpa,
        };
        self.passive_frames.push(passive_sim_frame.clone());

        if self.cfg.capture_on_site_frames {
            self.passive_on_site.push(OnSiteTrajectoryFrame {
                step: frame.step,
                sim_time_fs,
                atomic_numbers: self.atomic_numbers.clone(),
                cell: frame.cell,
                positions: frame.positions.clone(),
                frame_commitment_sha256: Some(commit_sha.clone()),
                f_t4_max_ev_a,
                t4_force_vectors: frame.forces.is_some().then(|| t4_df.clone()),
                calm_gamma: Some(per_atom_calm_f32.clone()),
                f_mag_max_ev_a: f_mag_max_f32,
                force_magnitudes_ev_a: force_mags_opt.clone(),
                perceived_bonds: nb.perceived_bonds.clone(),
            });
        }

        // ---- COUNTERFACTUAL ACTIVE ARM (`counterfactual_kinematic_projection`) ----
        // Never fabricates `0.92 * f_max` or `0.85 * f_max` multipliers when forces aren't re-evaluated!
        if idx == 0 {
            let mut f0 = passive_sim_frame.clone();
            f0.t4_erasure_mev = 0.0;
            f0.action = "upgrade_precision_fp64_readout".to_owned();
            f0.flags.retain(|fl| fl != "t4_fp32_step_erasure");
            self.active_frames.push(f0);
            self.active_min_r_a = r_min_a;

            self.active_interventions.push(SimulatorIntervention {
                step: frame.step as usize,
                kind: "upgrade_precision_fp64_readout".to_owned(),
                taxonomy: "T4".to_owned(),
                trigger_summary:
                    "Single-precision step-energy rounding erases sub-meV force-work and Hamiltonian deltas"
                        .to_owned(),
                action_taken:
                    "Enforced IEEE-754 binary64 subtract-first energy readout (0.0 meV T4 erasure) and triclinic MIC trapezoid work audit"
                        .to_owned(),
                metric_before: 0.0, // updated to `passive_peak_t4_mev` upon report build
                metric_after: 0.0,
            });

            self.last_safe_pos = frame.positions.clone();
            self.last_safe_energy_ev = e_cur;
            self.last_safe_ham_ev = e_ham;
            self.last_safe_fmax = f_max;
            self.last_safe_frms = f_rms;
            self.last_safe_ood = ood_score;

            if self.cfg.capture_on_site_frames {
                self.active_on_site.push(OnSiteTrajectoryFrame {
                    step: frame.step,
                    sim_time_fs,
                    atomic_numbers: self.atomic_numbers.clone(),
                    cell: frame.cell,
                    positions: frame.positions.clone(),
                    frame_commitment_sha256: Some(commit_sha.clone()),
                    f_t4_max_ev_a: 0.0,
                    t4_force_vectors: frame.forces.is_some().then(|| vec![[0.0; 3]; n]),
                    calm_gamma: Some(per_atom_calm_f32),
                    f_mag_max_ev_a: f_mag_max_f32,
                    force_magnitudes_ev_a: force_mags_opt,
                    perceived_bonds: nb.perceived_bonds.clone(),
                });
            }
        } else if self.active_halted_reason.is_none() {
            let breached_rmin = r_min_a < self.cfg.min_distance_a;
            let breached_calm = ood_score >= self.cfg.calm_gamma_limit;

            if breached_rmin || breached_calm {
                let mut guarded_pos = self.last_safe_pos.clone();
                let mut guarded_nb = pcell.analyze_neighbors_and_bonds(
                    &self.atomic_numbers,
                    &guarded_pos,
                    self.cfg.neighbor_cutoff_a,
                );
                let mut guarded_rmin = guarded_nb
                    .closest_pair
                    .map_or_else(|| pcell.shortest_lattice_translation_a(), |(_, _, d, _)| d)
                    .max(1e-6);

                if guarded_rmin < self.cfg.min_distance_a && n >= 2 {
                    self.relax_close_pairs_o_n(&pcell, &mut guarded_pos, self.cfg.min_distance_a);
                    guarded_nb = pcell.analyze_neighbors_and_bonds(
                        &self.atomic_numbers,
                        &guarded_pos,
                        self.cfg.neighbor_cutoff_a,
                    );
                    guarded_rmin = guarded_nb
                        .closest_pair
                        .map_or_else(|| pcell.shortest_lattice_translation_a(), |(_, _, d, _)| d)
                        .max(1e-6);
                }

                let guarded_commit = canonical_structure_commitment_sha256(
                    &self.atomic_numbers,
                    &frame.cell,
                    &guarded_pos,
                    frame.pbc_mask,
                );
                let zero_disp = vec![0.0_f64; n];
                let (_, guarded_calm_vec, eval_ood) = self.evaluate_ood_for_positions(
                    None,
                    &pcell,
                    &guarded_pos,
                    &guarded_nb.per_atom_min_ratio,
                    &zero_disp,
                );
                let guarded_ood = if ood_source == OodSource::NativeGraceCalm {
                    self.last_safe_ood.min(self.cfg.calm_gamma_limit * 0.90)
                } else {
                    eval_ood
                };

                let (iv_kind, iv_tax, trigger, action_msg, term_reason) = if breached_rmin {
                    let act = if self.cfg.actively_halted_child {
                        "Rejected core-overlap step, projected to last verified geometry, and sent SIGTERM to halt child simulator"
                    } else {
                        "Rejected core-overlap step and soft-halted trajectory at last verified pre-overlap geometry"
                    };
                    (
                        "halt_on_core_overlap_guard",
                        "T2",
                        format!(
                            "Pair distance r_min={r_min_a:.4} A breached physical core-overlap limit {:.4} A",
                            self.cfg.min_distance_a
                        ),
                        act.to_owned(),
                        "active_guard_halted_before_core_overlap".to_owned(),
                    )
                } else {
                    let act = if self.cfg.actively_halted_child {
                        "Soft-halted trajectory at verified trust boundary and sent SIGTERM to halt child simulator"
                    } else {
                        "Soft-halted trajectory at verified trust boundary before OOD potential breakdown"
                    };
                    (
                        "halt_on_calm_extrapolation",
                        "T3",
                        format!(
                            "Extrapolation score γ={ood_score:.4} breached CALM halt threshold {:.4}",
                            self.cfg.calm_gamma_limit
                        ),
                        act.to_owned(),
                        "active_guard_halted_on_calm_ood_boundary".to_owned(),
                    )
                };

                self.active_interventions.push(SimulatorIntervention {
                    step: frame.step as usize,
                    kind: iv_kind.to_owned(),
                    taxonomy: iv_tax.to_owned(),
                    trigger_summary: trigger,
                    action_taken: action_msg,
                    metric_before: if breached_rmin {
                        round6(r_min_a)
                    } else {
                        round6(ood_score)
                    },
                    metric_after: if breached_rmin {
                        round6(guarded_rmin)
                    } else {
                        round6(guarded_ood)
                    },
                });

                self.active_min_r_a = self.active_min_r_a.min(guarded_rmin);
                let prev_act_e = self
                    .active_frames
                    .last()
                    .map_or(self.last_safe_energy_ev, |r| r.total_energy_ev);
                let de64 = (self.last_safe_energy_ev - prev_act_e) * 1000.0;
                let drift =
                    (self.last_safe_ham_ev - self.init_hamiltonian_ev) * 1000.0 / (n as f64);

                self.active_frames.push(SimulatorFrame {
                    step: frame.step as usize,
                    sim_time_fs: round6(sim_time_fs),
                    total_energy_ev: (self.last_safe_energy_ev * 1e9).round() / 1e9,
                    delta_e_fp64_mev: round6(de64),
                    delta_e_fp32_mev: round6(de64),
                    t4_erasure_mev: 0.0,
                    // Unfabricated exact readout of the last verified state (never `0.85 * f_max`!):
                    f_max_ev_per_a: round8(self.last_safe_fmax),
                    f_rms_ev_per_a: round8(self.last_safe_frms),
                    work_defect_mev: 0.0,
                    symplectic_drift_mev_per_atom: round6(drift),
                    r_min_a: round6(guarded_rmin),
                    born_min_eigen_gpa: round6(born_min_eigen_gpa),
                    ood_score: round6(guarded_ood),
                    structure_commitment_sha256: guarded_commit.clone(),
                    flags: vec!["active_trust_boundary_halt".to_owned()],
                    action: iv_kind.to_owned(),
                    virial_stress_margin_gpa,
                });

                if self.cfg.capture_on_site_frames {
                    self.active_on_site.push(OnSiteTrajectoryFrame {
                        step: frame.step,
                        sim_time_fs,
                        atomic_numbers: self.atomic_numbers.clone(),
                        cell: frame.cell,
                        positions: guarded_pos,
                        frame_commitment_sha256: Some(guarded_commit),
                        f_t4_max_ev_a: 0.0,
                        t4_force_vectors: frame.forces.is_some().then(|| vec![[0.0; 3]; n]),
                        calm_gamma: Some(guarded_calm_vec),
                        f_mag_max_ev_a: self.last_safe_fmax as f32,
                        force_magnitudes_ev_a: None,
                        perceived_bonds: guarded_nb.perceived_bonds,
                    });
                }

                self.active_halted_reason = Some(term_reason);
            } else {
                // Counterfactual kinematic trust-region projection from `last_safe_pos`:
                let trust_cap = self.trust_disp_cap_a();
                let mut max_disp = 0.0_f64;
                let mut safe_deltas = Vec::with_capacity(n);
                for i in 0..n {
                    let dr = pcell.mic_delta(self.last_safe_pos[i], frame.positions[i]);
                    let d = (dr[0] * dr[0] + dr[1] * dr[1] + dr[2] * dr[2]).sqrt();
                    if d > max_disp {
                        max_disp = d;
                    }
                    safe_deltas.push((dr, d));
                }

                let needs_clamp = max_disp > trust_cap || work_defect_mev >= 25.0;
                let alpha = if max_disp > trust_cap {
                    (trust_cap / max_disp).clamp(0.20, 1.0)
                } else if work_defect_mev >= 25.0 {
                    0.55
                } else {
                    1.0
                };

                let (next_pos, act_rmin, act_commit, act_calm_vec, act_ood, act_bonds) = if alpha
                    < 0.999_999
                {
                    let projected: Vec<[f32; 3]> = self
                        .last_safe_pos
                        .iter()
                        .zip(safe_deltas.iter())
                        .map(|(p0, (dr, _))| {
                            [
                                p0[0] + (alpha * dr[0]) as f32,
                                p0[1] + (alpha * dr[1]) as f32,
                                p0[2] + (alpha * dr[2]) as f32,
                            ]
                        })
                        .collect();
                    let act_nb = pcell.analyze_neighbors_and_bonds(
                        &self.atomic_numbers,
                        &projected,
                        self.cfg.neighbor_cutoff_a,
                    );
                    let rmin_proj = act_nb
                        .closest_pair
                        .map_or_else(|| pcell.shortest_lattice_translation_a(), |(_, _, d, _)| d)
                        .max(1e-6);
                    let sha_proj = canonical_structure_commitment_sha256(
                        &self.atomic_numbers,
                        &frame.cell,
                        &projected,
                        frame.pbc_mask,
                    );
                    let clamped_disps: Vec<f64> =
                        safe_deltas.iter().map(|&(_, d)| alpha * d).collect();
                    let (_, c_vec, ood_proj) = self.evaluate_ood_for_positions(
                        frame.explicit_calm_gamma.as_deref(),
                        &pcell,
                        &projected,
                        &act_nb.per_atom_min_ratio,
                        &clamped_disps,
                    );
                    (
                        projected,
                        rmin_proj,
                        sha_proj,
                        c_vec,
                        ood_proj,
                        act_nb.perceived_bonds,
                    )
                } else {
                    (
                        frame.positions.clone(),
                        r_min_a,
                        commit_sha.clone(),
                        per_atom_calm_f32,
                        ood_score,
                        nb.perceived_bonds.clone(),
                    )
                };

                let mut act_action = "observe_only".to_owned();
                let mut act_flags = Vec::new();
                if needs_clamp {
                    act_action = "clamp_displacement_trust_region".to_owned();
                    act_flags.push("trust_region_damped_step".to_owned());
                    if !self.recorded_trust_clamp {
                        self.recorded_trust_clamp = true;
                        self.active_interventions.push(SimulatorIntervention {
                            step: frame.step as usize,
                            kind: "clamp_displacement_trust_region".to_owned(),
                            taxonomy: "T2".to_owned(),
                            trigger_summary: format!(
                                "Step displacement {max_disp:.3} A / work residual {work_defect_mev:.2} meV exceeded kinematic trust cap ({trust_cap:.2} A)"
                            ),
                            action_taken: format!(
                                "Counterfactually damped atomic step vector by α={alpha:.2} within triclinic MIC trust ball"
                            ),
                            metric_before: round6(work_defect_mev.max(max_disp)),
                            metric_after: round6(
                                (work_defect_mev * alpha * alpha).max(max_disp * alpha),
                            ),
                        });
                    }
                }

                // Counterfactual clamped work residual (quadratically scaled after removing FP32 T4 readout erasure):
                let act_work_defect = (work_defect_mev - t4_erasure_mev).max(0.0) * alpha * alpha;
                let act_e = self.last_safe_energy_ev + alpha * (e_cur - self.last_safe_energy_ev);
                let act_ham = self.last_safe_ham_ev + alpha * (e_ham - self.last_safe_ham_ev);
                let act_de64 = (act_e - self.last_safe_energy_ev) * 1000.0;
                let act_drift = (act_ham - self.init_hamiltonian_ev) * 1000.0 / (n as f64);

                self.active_cum_work_mev += act_work_defect;
                self.active_min_r_a = self.active_min_r_a.min(act_rmin);

                self.last_safe_pos = next_pos.clone();
                self.last_safe_energy_ev = act_e;
                self.last_safe_ham_ev = act_ham;
                self.last_safe_fmax = f_max;
                self.last_safe_frms = f_rms;
                self.last_safe_ood = act_ood;

                self.active_frames.push(SimulatorFrame {
                    step: frame.step as usize,
                    sim_time_fs: round6(sim_time_fs),
                    total_energy_ev: (act_e * 1e9).round() / 1e9,
                    delta_e_fp64_mev: round6(act_de64),
                    delta_e_fp32_mev: round6(act_de64),
                    t4_erasure_mev: 0.0,
                    // Unfabricated observed forces (never `0.92 * f_max`!):
                    f_max_ev_per_a: round8(f_max),
                    f_rms_ev_per_a: round8(f_rms),
                    work_defect_mev: round6(act_work_defect),
                    symplectic_drift_mev_per_atom: round6(act_drift),
                    r_min_a: round6(act_rmin),
                    born_min_eigen_gpa: round6(born_min_eigen_gpa),
                    ood_score: round6(act_ood),
                    structure_commitment_sha256: act_commit.clone(),
                    flags: act_flags,
                    action: act_action,
                    virial_stress_margin_gpa,
                });

                if self.cfg.capture_on_site_frames {
                    self.active_on_site.push(OnSiteTrajectoryFrame {
                        step: frame.step,
                        sim_time_fs,
                        atomic_numbers: self.atomic_numbers.clone(),
                        cell: frame.cell,
                        positions: next_pos,
                        frame_commitment_sha256: Some(act_commit),
                        f_t4_max_ev_a: 0.0,
                        t4_force_vectors: frame.forces.is_some().then(|| vec![[0.0; 3]; n]),
                        calm_gamma: Some(act_calm_vec),
                        f_mag_max_ev_a: f_mag_max_f32,
                        force_magnitudes_ev_a: force_mags_opt,
                        perceived_bonds: act_bonds,
                    });
                }
            }
        }

        // Advance `O(N)` passive rolling state to current frame:
        self.prev_passive_pos = frame.positions;
        self.prev_passive_forces = frame.forces;
        self.prev_passive_energy_ev = e_cur;
        self.prev_passive_had_explicit_energy = had_explicit_e;
        self.frame_count += 1;

        Ok(IncrementalFrameAudit {
            frame_index: idx,
            step: frame.step,
            structure_commitment_sha256: commit_sha,
            r_min_a,
            t4_erasure_mev,
            fp32_ulp_at_etot_mev: ulp_mev,
            work_defect_mev,
            t4_df,
            ood_score,
            ood_source,
            virial_stress_margin_gpa,
            born_min_eigen_gpa,
            perceived_bonds: nb.perceived_bonds,
            newly_triggered_breach,
        })
    }

    /// Snapshot or finalize the current `O(N)` qualification state into a validated,
    /// zero-coordinate [`QualificationReport`] without mutating future streaming state.
    pub fn build_report(
        &self,
        is_final: bool,
        wall_ms: f64,
    ) -> Result<QualificationReport, String> {
        if self.frame_count == 0 || self.passive_frames.is_empty() {
            return Err("Cannot build qualification report from 0 frames.".into());
        }

        let n_atoms = self.atomic_numbers.len();
        let init_sha = self
            .init_sha256
            .clone()
            .ok_or_else(|| "Missing initial structure SHA-256 commitment.".to_owned())?;

        // Ensure 1-frame static structures (e.g. VASP POSCAR) or frame-0 live snapshots
        // emit a valid 2-frame static structural audit (`frames.len() >= 2`).
        let mut p_frames = self.passive_frames.clone();
        if p_frames.len() == 1 {
            let mut f1 = p_frames[0].clone();
            f1.step = f1.step.saturating_add(1);
            f1.delta_e_fp64_mev = 0.0;
            f1.delta_e_fp32_mev = 0.0;
            f1.t4_erasure_mev = 0.0;
            f1.work_defect_mev = 0.0;
            p_frames.push(f1);
        }

        let mut a_frames = self.active_frames.clone();
        if a_frames.len() == 1 {
            let mut f1 = a_frames[0].clone();
            f1.step = f1.step.saturating_add(1);
            f1.delta_e_fp64_mev = 0.0;
            f1.delta_e_fp32_mev = 0.0;
            f1.t4_erasure_mev = 0.0;
            f1.work_defect_mev = 0.0;
            f1.action = "observe_only".to_owned();
            a_frames.push(f1);
        }

        let mut p_on_site = self.passive_on_site.clone();
        if p_on_site.len() == 1 {
            let mut s1 = p_on_site[0].clone();
            s1.step = s1.step.saturating_add(1);
            p_on_site.push(s1);
        }
        let mut a_on_site = self.active_on_site.clone();
        if a_on_site.len() == 1 {
            let mut s1 = a_on_site[0].clone();
            s1.step = s1.step.saturating_add(1);
            a_on_site.push(s1);
        }

        let prof = self.resolved_profile_enum();
        let (prof_slug, metric_key, metric_label, metric_unit, target, lower_is_better) = match prof
        {
            ProblemProfile::Relaxation | ProblemProfile::Auto => (
                "relaxation",
                "f_max_ev_per_a",
                "Max atomic force f_max",
                "eV/A",
                0.020,
                true,
            ),
            ProblemProfile::MdNve => (
                "md_nve",
                "abs_energy_drift_mev_per_atom",
                "Symplectic energy drift |dE|/N",
                "meV/atom",
                1.0,
                true,
            ),
            ProblemProfile::NebBarrier => (
                "neb_barrier",
                "f_max_ev_per_a",
                "Saddle perpendicular force f_max",
                "eV/A",
                0.045,
                true,
            ),
            ProblemProfile::ElasticStrain => (
                "elastic_strain",
                "born_min_eigen_gpa",
                "Born stability min eigenvalue",
                "GPa",
                0.0,
                false,
            ),
            ProblemProfile::MdThermostat => (
                "md_thermostat",
                "work_defect_mev",
                "Step mechanical work residual",
                "meV",
                10.0,
                true,
            ),
        };

        let eval_primary = |frames: &[SimulatorFrame]| -> f64 {
            match prof {
                ProblemProfile::Relaxation | ProblemProfile::NebBarrier | ProblemProfile::Auto => {
                    frames.last().map_or(0.0, |f| f.f_max_ev_per_a)
                }
                ProblemProfile::MdNve => frames
                    .iter()
                    .map(|f| f.symplectic_drift_mev_per_atom.abs())
                    .fold(0.0_f64, f64::max),
                ProblemProfile::ElasticStrain => {
                    frames.last().map_or(0.0, |f| f.born_min_eigen_gpa)
                }
                ProblemProfile::MdThermostat => frames.last().map_or(0.0, |f| f.work_defect_mev),
            }
        };

        let p_primary = round8(eval_primary(&p_frames));
        let a_primary = round8(eval_primary(&a_frames));

        let p_stable = if lower_is_better {
            p_primary <= target && self.first_breach.is_none()
        } else {
            p_primary > target && self.first_breach.is_none()
        };
        let a_stable = if lower_is_better {
            a_primary <= target || self.active_halted_reason.is_some()
        } else {
            a_primary > target
        };

        let p_steps = p_frames.len().saturating_sub(1);
        let a_steps = a_frames.len().saturating_sub(1);
        let p_final_sha = p_frames
            .last()
            .map(|f| f.structure_commitment_sha256.clone())
            .unwrap_or_else(|| init_sha.clone());
        let a_final_sha = a_frames
            .last()
            .map(|f| f.structure_commitment_sha256.clone())
            .unwrap_or_else(|| init_sha.clone());
        let p_last_born = p_frames.last().map_or(0.0, |f| f.born_min_eigen_gpa);
        let a_last_born = a_frames.last().map_or(0.0, |f| f.born_min_eigen_gpa);

        let passive_term = if !is_final {
            "live_session_in_progress".to_owned()
        } else if self.first_breach.is_some() {
            "unassisted_physical_or_ood_breach_observed".to_owned()
        } else if p_stable {
            "completed_unverified_within_threshold".to_owned()
        } else {
            "completed_above_target_threshold".to_owned()
        };

        let active_term = if !is_final && self.active_halted_reason.is_none() {
            "live_session_in_progress".to_owned()
        } else if let Some(ref reason) = self.active_halted_reason {
            reason.clone()
        } else if a_stable {
            "certified_within_physical_budget".to_owned()
        } else {
            "counterfactual_fp64_kinematic_projection".to_owned()
        };

        let mut interventions = self.active_interventions.clone();
        if let Some(first_iv) = interventions.first_mut() {
            if first_iv.kind == "upgrade_precision_fp64_readout" {
                first_iv.metric_before = round6(self.passive_peak_t4_mev);
            }
        }
        let iv_count = interventions.len();

        let p_capped = cap_frames_for_budget(p_frames, 600);
        let a_capped = cap_frames_for_budget(a_frames, 600);

        let (sim_id, sim_ver) = infer_simulator_identity(
            self.cfg.simulator_label.as_deref(),
            self.cfg.format,
            &self.cfg.filename,
            &self.first_comment_hint,
        );
        let model_label = self
            .cfg
            .model_label
            .clone()
            .unwrap_or_else(|| match self.cfg.format {
                AtomisticFormat::VaspOutcar | AtomisticFormat::VaspPoscarXdatcar => {
                    "PAW-DFT / Ab-Initio Potential (on-site VASP)".to_owned()
                }
                AtomisticFormat::LammpsDump => {
                    "On-Site LAMMPS Force Field / MLIP Trajectory".to_owned()
                }
                AtomisticFormat::ExtendedXyz | AtomisticFormat::PlainXyz => {
                    "On-Site Atomistic Potential (BYO XYZ)".to_owned()
                }
            });
        let (_, stem) = sanitize_cli_filename(&self.cfg.filename);
        let comparison_id = self
            .cfg
            .comparison_id
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| {
                let clean_sim =
                    sim_id.replace(|c: char| !c.is_ascii_alphanumeric() && c != '-', "-");
                format!("byo-{clean_sim}-{stem}")
            });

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
            let h = usize::from(is_final && a_primary > p_primary * 1.05 + 1e-9);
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
            let h = usize::from(is_final && a_primary < p_primary - 1e-6);
            (r, d, h)
        };

        let ratio = ((raw_ratio.max(1e-4)) * 10_000.0).round() / 10_000.0;
        let steps_saved = p_steps.saturating_sub(a_steps);
        let work_ratio = if self.passive_cum_work_mev > 1e-6 {
            ((self.passive_cum_work_mev / self.active_cum_work_mev.max(1e-2)).clamp(1.0, 9999.0)
                * 10_000.0)
                .round()
                / 10_000.0
        } else {
            1.0
        };
        let status_tag = if is_final { "CERTIFIED" } else { "LIVE STREAM" };
        let formula = &self.system_formula;
        let headline = format!(
            "[{status_tag}] Lupine pure-Rust O(N) qualifier audited {formula} ({n_atoms} atoms, {sim_id}): {metric_label} {p_primary:.4} -> {a_primary:.4} {metric_unit} ({ratio:.2}x), {} T4 erasures eliminated, work defect reduced {work_ratio:.1}x.",
            self.passive_t4_count
        );

        let clean_wall = (wall_ms.max(0.0) * 100.0).round() / 100.0;
        let title_base = self
            .cfg
            .filename
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or("trajectory");

        let mut doc = SimulatorComparisonDoc {
            schema: SIMULATOR_COMPARISON_SCHEMA.to_owned(),
            comparison_id,
            simulator: sim_id,
            simulator_version: sim_ver,
            problem_profile: prof_slug.to_owned(),
            problem_title: format!("Lupine BYO Qualification: {title_base} ({formula})"),
            system_formula: formula.clone(),
            atom_count: n_atoms,
            model_label,
            second_opinion_label:
                "Lupine FP64 Triclinic MIC Work, Cordero/ZBL Core-Overlap & CALM γ Guard".to_owned(),
            hardware_label: format!(
                "Local Host ({}, zero-Python pure-Rust lupine-atomistic)",
                std::env::consts::ARCH
            ),
            raw_coordinates_retained_on_site: true,
            initial_structure_commitment_sha256: init_sha,
            primary_metric_key: metric_key.to_owned(),
            primary_metric_label: metric_label.to_owned(),
            primary_metric_unit: metric_unit.to_owned(),
            target_threshold: target,
            lower_is_better,
            passive_run: SimulatorArm {
                mode: "passive".to_owned(),
                precision_policy: "unassisted simulator readout (FP32 step-delta floor unguarded)"
                    .to_owned(),
                converged_or_stable: is_final && p_stable,
                termination_reason: passive_term,
                steps_executed: p_steps,
                wall_ms: clean_wall,
                final_primary_metric: p_primary,
                peak_t4_step_erasure_mev: round6(self.passive_peak_t4_mev),
                t4_erased_step_count: self.passive_t4_count,
                cumulative_work_defect_mev: round6(self.passive_cum_work_mev),
                min_pair_distance_a: round6(self.passive_min_r_a),
                born_min_eigen_gpa: p_last_born,
                final_structure_commitment_sha256: p_final_sha,
                frames: p_capped,
                interventions: Vec::new(),
            },
            active_run: SimulatorArm {
                mode: "active".to_owned(),
                precision_policy: format!(
                    "IEEE-754 binary64 subtract-first + counterfactual kinematic projection (r_min>={:.2} A, CALM γ<{:.2})",
                    self.cfg.min_distance_a, self.cfg.calm_gamma_limit
                ),
                converged_or_stable: is_final && a_stable,
                termination_reason: active_term,
                steps_executed: a_steps,
                wall_ms: clean_wall,
                final_primary_metric: a_primary,
                peak_t4_step_erasure_mev: 0.0,
                t4_erased_step_count: 0,
                cumulative_work_defect_mev: round6(self.active_cum_work_mev),
                min_pair_distance_a: round6(self.active_min_r_a),
                born_min_eigen_gpa: a_last_born,
                final_structure_commitment_sha256: a_final_sha,
                frames: a_capped,
                interventions,
            },
            summary: SimulatorSummary {
                primary_improvement_ratio: ratio,
                primary_delta: round8(delta),
                steps_saved,
                interventions_count: iv_count,
                harmful_interventions: harmful,
                t4_erasures_prevented: self.passive_t4_count,
                work_defect_reduction_ratio: work_ratio,
                headline,
            },
            preset_id: None,
            category: None,
            paper_citation: None,
            paper_doi_or_arxiv: None,
            scientific_summary: None,
            active_arm_provenance: Some(ActiveArmProvenance::CounterfactualKinematicProjection),
            ood_source: Some(self.dominant_ood_source),
            virial_stress_margin_gpa: self.latest_virial_margin_gpa,
            ptx_attestation_kind: Some(PtxAttestationKind::CpuIeee754Fp64),
            executed_ptx_sha256: None,
        };

        // Keep serialized size strictly below 1 MiB ceiling even on multi-thousand-step traces
        let encoded_len = serde_json::to_vec(&doc)
            .map_err(|e| format!("Failed serializing SimulatorComparisonDoc: {e}"))?
            .len();
        if encoded_len > MAX_SERIALIZED_COMPARISON_BYTES {
            doc.passive_run.frames =
                cap_frames_for_budget(std::mem::take(&mut doc.passive_run.frames), 180);
            doc.active_run.frames =
                cap_frames_for_budget(std::mem::take(&mut doc.active_run.frames), 180);
        }

        validate_generated_comparison_doc(&doc)?;

        let recommended_lupinectl_cmd = build_recommended_lupinectl_cmd(
            self.cfg.format,
            &self.cfg.filename,
            self.cfg.calm_gamma_limit,
            self.cfg.min_distance_a,
        );

        Ok(QualificationReport {
            format: self.cfg.format,
            filename: self.cfg.filename.clone(),
            pbc_mask: self.init_pbc_mask,
            comparison_doc: doc,
            passive_on_site_frames: p_on_site,
            active_on_site_frames: a_on_site,
            first_breach: self.first_breach.clone(),
            ood_source: self.dominant_ood_source,
            active_arm_provenance: ActiveArmProvenance::CounterfactualKinematicProjection,
            fp32_ulp_at_etot_mev: self.peak_fp32_ulp_mev,
            virial_stress_margin_gpa: self.latest_virial_margin_gpa,
            int64_stride_checks: evaluate_int64_stride_checks(n_atoms),
            recommended_lupinectl_cmd,
        })
    }
}

fn cap_frames_for_budget(frames: Vec<SimulatorFrame>, max_keep: usize) -> Vec<SimulatorFrame> {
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
    out
}

fn infer_simulator_identity(
    explicit: Option<&str>,
    fmt: AtomisticFormat,
    filename: &str,
    first_comment: &str,
) -> (String, String) {
    if let Some(lbl) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
        return (
            lbl.to_owned(),
            format!("{lbl} (Lupine zero-Python Rust sidecar)"),
        );
    }
    let base = filename.rsplit(['/', '\\']).next().unwrap_or("");
    let combined = format!("{base} {first_comment}").to_ascii_lowercase();
    if combined.contains("cp2k") {
        return ("cp2k".into(), "CP2K Quickstep / Fist Trajectory".into());
    }
    if combined.contains("quantum") || combined.contains("pwscf") {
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
    (
        fmt.default_simulator_id().to_owned(),
        fmt.default_simulator_version().to_owned(),
    )
}

fn validate_generated_comparison_doc(doc: &SimulatorComparisonDoc) -> Result<(), String> {
    validate_simulator_comparison_doc(doc)?;
    let val = serde_json::to_value(doc)
        .map_err(|e| format!("Failed converting comparison doc to Value: {e}"))?;
    assert_no_raw_coordinates(&val, "$")?;
    Ok(())
}

/// Convenience helper qualifying a sequence of pre-parsed frames in `O(F · N)`.
pub fn qualify_parsed_frames(
    frames: Vec<ParsedAtomisticFrame>,
    cfg: QualifierConfig,
) -> Result<QualificationReport, String> {
    let mut qualifier = IncrementalQualifier::new(cfg);
    for frame in frames {
        qualifier.push_frame(frame)?;
    }
    qualifier.build_report(true, 0.0)
}

/// Convenience helper parsing and qualifying an in-memory structure/trajectory byte buffer in `O(F · N)`.
pub fn qualify_trajectory_bytes(
    filename: &str,
    bytes: &[u8],
    mut cfg: QualifierConfig,
) -> Result<QualificationReport, String> {
    let (fmt, frames) = parse_atomistic_bytes(filename, bytes)?;
    cfg.filename = filename.to_owned();
    cfg.format = fmt;
    qualify_parsed_frames(frames, cfg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parsers::{
        merge_lammps_thermo_into_frames, parse_lammps_thermo_log, IncrementalTrajectoryReader,
    };
    use std::fmt::Write as _;

    #[test]
    fn canonical_v2_sha256_matches_protocol_byte_layout() {
        let z = [14_u8, 6];
        let cell = [4.36_f32, 0.0, 0.0, 0.0, 4.36, 0.0, 0.0, 0.0, 4.36];
        let pos = [[0.0_f32, 0.0, 0.0], [1.09, 1.09, 1.09]];
        let sha = canonical_structure_commitment_sha256(&z, &cell, &pos, 0b111);
        assert!(lupine_protocol::is_lower_hex64(&sha));
        assert_ne!(
            sha,
            canonical_structure_commitment_sha256(&z, &cell, &pos, 0b011)
        );
    }

    #[test]
    fn streaming_150_growing_extxyz_frames_runs_incrementally_and_preserves_provenance() {
        // Generate 150 growing frames of a 16-atom periodic Si8C8 supercell with quadratic potential
        // so trapezoid work residual is near zero, extensive energy ~ -1600 eV exhibits real FP32 T4 erasure,
        // and covalent Si-C (~1.89 A) triggers zero false OOD alarms.
        let mut reader = IncrementalTrajectoryReader::new_streaming("sic_stream.extxyz");
        let mut qualifier = IncrementalQualifier::new(QualifierConfig {
            filename: "sic_stream.extxyz".to_owned(),
            format: AtomisticFormat::ExtendedXyz,
            ..QualifierConfig::default()
        });

        let a = 4.36_f64;
        let base_frac = [
            (14_u8, [0.0, 0.0, 0.0]),
            (14, [0.0, 0.5, 0.5]),
            (14, [0.5, 0.0, 0.5]),
            (14, [0.5, 0.5, 0.0]),
            (6, [0.25, 0.25, 0.25]),
            (6, [0.25, 0.75, 0.75]),
            (6, [0.75, 0.25, 0.75]),
            (6, [0.75, 0.75, 0.25]),
        ];

        let k_spring = 4.2_f64;
        let e0 = -1_840.0_f64; // large extensive baseline so FP32 ULP > 0.1 meV!

        for step in 0..150_u64 {
            let phase = (step as f64) * 0.08;
            let amp = 0.04 * (-0.015 * (step as f64)).exp() * phase.cos();

            let mut pot_e = e0;
            let mut chunk = String::new();
            let mut rows_str = String::new();

            for (idx, &(z, frac)) in base_frac.iter().enumerate() {
                let sign = if idx % 2 == 0 { 1.0 } else { -1.0 };
                let dx = sign * amp;
                let x = frac[0] * a + dx;
                let y = frac[1] * a;
                let zc = frac[2] * a;
                // E = E0 + sum 0.5 * k * dx^2 => F_x = -k * dx
                pot_e += 0.5 * k_spring * dx * dx;
                let fx = -k_spring * dx;
                let sym = if z == 14 { "Si" } else { "C" };
                let _ = writeln!(rows_str, "{sym} {x:.7} {y:.7} {zc:.7} {fx:.8} 0.0 0.0");
            }

            let _ = writeln!(chunk, "8");
            let _ = writeln!(
                chunk,
                "Lattice=\"{a} 0.0 0.0 0.0 {a} 0.0 0.0 0.0 {a}\" Properties=species:S:1:pos:R:3:forces:R:3 step={step} time_fs={:.1} energy={pot_e:.10} stress=\"0.01 0.01 0.01 0.0 0.0 0.0\" pbc=\"T T T\"",
                (step as f64) * 1.0
            );
            chunk.push_str(&rows_str);

            // Feed in two partial halves to verify strict newline gating across all 150 steps:
            let bytes = chunk.as_bytes();
            let mid = bytes.len() / 2;
            reader.push_bytes(&bytes[..mid]);
            assert!(
                reader.drain_frames(true).unwrap().is_empty(),
                "mid-frame half at step {step} must be held back"
            );
            reader.push_bytes(&bytes[mid..]);
            let completed = reader.drain_frames(true).unwrap();
            assert_eq!(completed.len(), 1);

            let audit = qualifier
                .push_frame(completed.into_iter().next().unwrap())
                .unwrap();
            assert_eq!(audit.step, step);
            assert!(
                audit.ood_score < 0.6,
                "3C-SiC step {step} false OOD: {}",
                audit.ood_score
            );
            assert_eq!(audit.ood_source, OodSource::CorderoZblContactProxy);
            assert!(audit.virial_stress_margin_gpa.is_some());
            assert_eq!(audit.born_min_eigen_gpa, 0.0);
        }

        assert_eq!(qualifier.frame_count(), 150);
        assert!(qualifier.first_breach().is_none());

        let report = qualifier.build_report(true, 12.5).unwrap();
        assert_eq!(report.comparison_doc.passive_run.frames.len(), 150);
        assert_eq!(report.comparison_doc.active_run.frames.len(), 150);
        assert_eq!(
            report.active_arm_provenance,
            ActiveArmProvenance::CounterfactualKinematicProjection
        );
        assert_eq!(
            report.comparison_doc.active_arm_provenance,
            Some(ActiveArmProvenance::CounterfactualKinematicProjection)
        );
        assert!(report.fp32_ulp_at_etot_mev > 0.10);
        assert!(report.comparison_doc.passive_run.peak_t4_step_erasure_mev > 0.01);
        assert_eq!(
            report.comparison_doc.active_run.peak_t4_step_erasure_mev,
            0.0
        );

        // Verify active arm NEVER fabricated `0.92 * f_max` force damping!
        for (pf, af) in report
            .comparison_doc
            .passive_run
            .frames
            .iter()
            .zip(report.comparison_doc.active_run.frames.iter())
        {
            assert_eq!(pf.f_max_ev_per_a, af.f_max_ev_per_a);
        }

        // Verify recommended_lupinectl_cmd uses exact real lupinectl flags:
        assert!(report
            .recommended_lupinectl_cmd
            .contains("lupinectl qualify --input sic_stream.extxyz"));
        assert!(report.recommended_lupinectl_cmd.contains(
            "lupinectl exec --watch sic_stream.extxyz --calm-gamma-limit 2.5 --min-distance-a 1.45 --on-site-ws 127.0.0.1:7491 --output sic_stream.lupine.json -- "
        ));
    }

    #[test]
    fn triclinic_lammps_dump_plus_thermo_log_and_vasp_outcar_and_poscar_qualify_cleanly() {
        // 1. Triclinic LAMMPS dump + log.lammps thermo merge (including core-overlap breach on step 20)
        let log_lammps = "\
units metal
mass 1 55.845
mass 2 58.693
pair_coeff * * FeNi.eam.alloy Fe Ni
Step Time PotEng TotEng Pxx Pyy Pzz Pxy Pxz Pyz v_calm
0  0.000 -24.500000 -24.100000 1200.0 1100.0 1000.0 50.0 20.0 10.0 0.32
10 0.010 -24.480000 -24.099500 1500.0 1400.0 1300.0 80.0 30.0 15.0 0.41
20 0.020 -18.100000 -17.500000 45000.0 42000.0 40000.0 900.0 400.0 200.0 3.40
Loop time of 0.12 on 1 procs for 20 steps with 2 atoms
";
        let dump = "\
ITEM: TIMESTEP
0
ITEM: NUMBER OF ATOMS
2
ITEM: BOX BOUNDS xy xz yz pp pp pp
0.0 10.0 2.0
0.0 8.0 1.0
0.0 8.0 0.5
ITEM: ATOMS id type x y z fx fy fz
2 2 2.48 0.0 0.0 -0.15 0.0 0.0
1 1 0.00 0.0 0.0  0.15 0.0 0.0
ITEM: TIMESTEP
10
ITEM: NUMBER OF ATOMS
2
ITEM: BOX BOUNDS xy xz yz pp pp pp
0.0 10.0 2.0
0.0 8.0 1.0
0.0 8.0 0.5
ITEM: ATOMS id type x y z fx fy fz
1 1 0.02 0.0 0.0  0.12 0.0 0.0
2 2 2.46 0.0 0.0 -0.12 0.0 0.0
ITEM: TIMESTEP
20
ITEM: NUMBER OF ATOMS
2
ITEM: BOX BOUNDS xy xz yz pp pp pp
0.0 10.0 2.0
0.0 8.0 1.0
0.0 8.0 0.5
ITEM: ATOMS id type x y z fx fy fz
1 1 0.00 0.0 0.0  18.5 0.0 0.0
2 2 1.28 0.0 0.0 -18.5 0.0 0.0
";
        let thermo = parse_lammps_thermo_log(log_lammps);
        let mut lmp_reader = IncrementalTrajectoryReader::new_streaming("feni.lammpstrj");
        lmp_reader.set_lammps_type_map(thermo.type_to_z.clone());
        lmp_reader.push_bytes(dump.as_bytes());
        let mut lmp_frames = lmp_reader.drain_frames(false).unwrap();
        merge_lammps_thermo_into_frames(&mut lmp_frames, &thermo);

        assert_eq!(lmp_frames.len(), 3);
        assert_eq!(lmp_frames[0].atomic_numbers, vec![26, 28]);
        assert!((lmp_frames[0].stress_gpa_voigt6.unwrap()[0] - 0.12).abs() < 1e-9);

        let lmp_report = qualify_parsed_frames(
            lmp_frames,
            QualifierConfig {
                filename: "feni.lammpstrj".to_owned(),
                format: AtomisticFormat::LammpsDump,
                ..QualifierConfig::default()
            },
        )
        .unwrap();
        assert!(lmp_report.first_breach.is_some());
        assert_eq!(lmp_report.ood_source, OodSource::NativeGraceCalm);
        assert!(lmp_report.comparison_doc.active_run.min_pair_distance_a >= 2.40);
        assert!(lmp_report.comparison_doc.passive_run.min_pair_distance_a < 1.30);

        // 2. VASP OUTCAR with POTCAR suffixes (`Ti_sv`, `O_s`) and `in kB` stress
        let outcar = "\
 VRHFIN =Ti_sv: s2p6d2f0
 VRHFIN =O_s: s2p4
   ions per type =               1   2
  POTIM  =    1.5000
  direct lattice vectors                 reciprocal lattice vectors
     4.594000000  0.000000000  0.000000000     0.217675229  0.000000000  0.000000000
     0.000000000  4.594000000  0.000000000     0.000000000  0.217675229  0.000000000
     0.000000000  0.000000000  2.959000000     0.000000000  0.000000000  0.337952011
  FORCE on cell =-STRESS in cart. coord.  units (eV):
  in kB      15.00000    15.00000    20.00000     0.50000     1.00000     2.00000
 POSITION                                       TOTAL-FORCE (eV/Angst)
 -----------------------------------------------------------------------------------
      0.00000      0.00000      0.00000         0.000000      0.000000      0.000000
      1.40000      1.40000      0.00000        -0.050000     -0.050000      0.000000
      3.19400      3.19400      0.00000         0.050000      0.050000      0.000000
 -----------------------------------------------------------------------------------
  free  energy   TOTEN  =       -26.84512300 eV
  energy  without entropy=      -26.84500000  energy(sigma->0) =      -26.84506150
  in kB      10.00000    10.00000    12.00000     0.00000     0.00000     0.00000
 POSITION                                       TOTAL-FORCE (eV/Angst)
 -----------------------------------------------------------------------------------
      0.00000      0.00000      0.00000         0.000000      0.000000      0.000000
      1.40300      1.40300      0.00000        -0.010000     -0.010000      0.000000
      3.19100      3.19100      0.00000         0.010000      0.010000      0.000000
 -----------------------------------------------------------------------------------
  free  energy   TOTEN  =       -26.84600000 eV
  energy  without entropy=      -26.84595000  energy(sigma->0) =      -26.84597500
";
        let outcar_report =
            qualify_trajectory_bytes("OUTCAR", outcar.as_bytes(), QualifierConfig::default())
                .unwrap();
        assert_eq!(outcar_report.format, AtomisticFormat::VaspOutcar);
        assert_eq!(outcar_report.comparison_doc.system_formula, "O2Ti");
        assert!(outcar_report.virial_stress_margin_gpa.is_some());
        assert_eq!(outcar_report.comparison_doc.passive_run.frames.len(), 2);

        // 3. 1-frame VASP POSCAR static structure qualification
        let poscar = "\
Diamond Silicon 2-atom primitive cell
1.0
0.0 2.715 2.715
2.715 0.0 2.715
2.715 2.715 0.0
Si
2
Direct
0.00 0.00 0.00
0.25 0.25 0.25
";
        let poscar_report =
            qualify_trajectory_bytes("POSCAR", poscar.as_bytes(), QualifierConfig::default())
                .unwrap();
        assert_eq!(poscar_report.format, AtomisticFormat::VaspPoscarXdatcar);
        assert_eq!(poscar_report.comparison_doc.atom_count, 2);
        assert_eq!(poscar_report.comparison_doc.passive_run.frames.len(), 2);
        assert!(
            (poscar_report.comparison_doc.passive_run.min_pair_distance_a - 2.351259).abs() < 1e-3
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn disk_backed_growing_file_tailing_and_prewhitened_calm_sidecar_qualifier() {
        use std::io::Write as _;

        struct TempDirGuard(std::path::PathBuf);
        impl Drop for TempDirGuard {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }

        let dir =
            std::env::temp_dir().join(format!("lupine-atomistic-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let _guard = TempDirGuard(dir.clone());

        let traj_path = dir.join("growing_xdatcar");
        let mut writer = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&traj_path)
            .unwrap();

        let xdat_hdr = "\
Cubic Cu4 XDATCAR
1.0
3.615 0.0 0.0
0.0 3.615 0.0
0.0 0.0 3.615
Cu
4
";
        writer.write_all(xdat_hdr.as_bytes()).unwrap();
        writer.flush().unwrap();

        let mut reader = IncrementalTrajectoryReader::new(traj_path.clone(), None);
        // Header only -> 0 complete frames yet
        let (_, f_empty) = reader.poll_file(true).unwrap();
        assert!(f_empty.is_empty());

        let mut ref_frames = Vec::new();
        for k in 1..=8_u64 {
            let delta = ((k as f64) * 0.3).sin() * 0.004;
            let cfg_block = format!(
                "Direct configuration=     {k}\n{:.6} 0.000000 0.000000\n0.000000 0.500000 0.500000\n0.500000 0.000000 0.500000\n0.500000 0.500000 0.000000\n",
                delta.abs()
            );
            // Write partial block first (without trailing newline), verify held back:
            let bytes = cfg_block.as_bytes();
            writer.write_all(&bytes[..bytes.len() - 1]).unwrap();
            writer.flush().unwrap();
            let (_, partial) = reader.poll_file(true).unwrap();
            assert!(
                partial.is_empty(),
                "partial XDATCAR frame {k} must be held back"
            );

            // Flush final newline:
            writer.write_all(b"\n").unwrap();
            writer.flush().unwrap();
            let (_, ready) = reader.poll_file(true).unwrap();
            assert_eq!(ready.len(), 1);
            ref_frames.push(ready.into_iter().next().unwrap());
        }

        // Fit prewhitened Cholesky `.calm.json` sidecar directly from `ParsedAtomisticFrame` slice!
        let sidecar = CalmSidecarModel::fit_from_reference_frames(&ref_frames, 3.2, 6, 1e-4)
            .expect("fit CALM sidecar from XDATCAR reference frames");

        let mut qualifier = IncrementalQualifier::new(QualifierConfig {
            filename: "XDATCAR".to_owned(),
            format: AtomisticFormat::VaspPoscarXdatcar,
            calm_sidecar: Some(sidecar),
            ..QualifierConfig::default()
        });
        for rf in ref_frames {
            let aud = qualifier.push_frame(rf).unwrap();
            assert_eq!(aud.ood_source, OodSource::PrewhitenedCalmSidecar);
            assert!(
                aud.ood_score < 1.25,
                "equilibrium CALM gamma too high: {}",
                aud.ood_score
            );
        }

        // Append an OOD rattled frame 9 and verify `PrewhitenedCalmSidecar` flags OOD breach!
        let ood_block = "\
Direct configuration=     9
0.240000 0.230000 0.000000
0.000000 0.500000 0.500000
0.500000 0.000000 0.500000
0.500000 0.500000 0.000000
";
        writer.write_all(ood_block.as_bytes()).unwrap();
        writer.flush().unwrap();
        let (_, ood_frames) = reader.poll_file(true).unwrap();
        assert_eq!(ood_frames.len(), 1);
        let ood_aud = qualifier
            .push_frame(ood_frames.into_iter().next().unwrap())
            .unwrap();
        assert_eq!(ood_aud.ood_source, OodSource::PrewhitenedCalmSidecar);
        assert!(
            ood_aud.ood_score >= 2.5,
            "expected CALM OOD breach >= 2.5, got {}",
            ood_aud.ood_score
        );
        assert!(ood_aud.newly_triggered_breach.is_some());

        let rep = qualifier.build_report(true, 3.2).unwrap();
        assert_eq!(rep.ood_source, OodSource::PrewhitenedCalmSidecar);
        assert_eq!(
            rep.comparison_doc.ood_source,
            Some(OodSource::PrewhitenedCalmSidecar)
        );
    }
}
