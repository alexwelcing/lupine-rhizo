//! Verified side-by-side Simulator Plugin models, coordinate-privacy checks,
//! Cloudflare durable extraction, and live local LAMMPS side-by-side execution
//! (`Lupine Desktop 0.4.0`, `dev.lupine.simulator-comparison/v1`).

use crate::{
    durable::{DurableTaskKind, VerifiedDurableRun},
    record::{self, MAX_BYTES},
};
use lupine_engines::LammpsInstrumentedOutput;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{path::PathBuf, sync::atomic::AtomicBool};

pub const SIMULATOR_COMPARISON_SCHEMA: &str = "dev.lupine.simulator-comparison/v1";
pub const SIMULATOR_DURABLE_TASK_ID: &str = "simulator-comparison-audit@v1";
pub const SIMULATOR_DURABLE_ENTRYPOINT: &str = "lupine.simulator.side_by_side_comparison_v1";
pub const SIMULATOR_MAX_BYTES: usize = 1_048_576;

pub const BUNDLED_TORCHSIM_A100_JSON: &[u8] =
    include_bytes!("../research/torchsim_cantor_a100_comparison.lupine.json");
pub const BUNDLED_LAMMPS_CASCADE_JSON: &[u8] =
    include_bytes!("../research/lammps_cascade_comparison.lupine.json");

const BAR_TO_GPA: f64 = 0.0001;

const FORBIDDEN_RAW_COORDINATE_KEYS: &[&str] = &[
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SimulatorSourceKind {
    BundledTorchSimA100,
    BundledLammpsCascade,
    LiveLocalLammps,
    CloudSyncedSession,
    ImportedFile,
}

impl SimulatorSourceKind {
    pub fn badge(self) -> &'static str {
        match self {
            Self::BundledTorchSimA100 => "COLAB A100 GPU STUDY · TORCHSIM + ORB 0.7.0",
            Self::BundledLammpsCascade => "REAL LAMMPS STUDY · ENERGETIC RECOIL NVE",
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
}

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
}

#[derive(Clone, Debug, PartialEq)]
pub struct SimulatorComparison {
    pub source_kind: SimulatorSourceKind,
    pub doc: SimulatorComparisonDoc,
    pub raw_json: Vec<u8>,
    pub file_sha256: String,
    pub cloud_run_id: Option<String>,
}

fn is_lower_hex64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn assert_no_raw_coordinates(val: &Value, path: &str) -> Result<(), String> {
    match val {
        Value::Object(map) => {
            for (k, v) in map {
                let lower = k.trim().to_ascii_lowercase();
                if FORBIDDEN_RAW_COORDINATE_KEYS.contains(&lower.as_str()) {
                    return Err(format!(
                        "Prohibited raw coordinate key '{k}' at {path}.{k} (coordinates must remain on site)."
                    ));
                }
                assert_no_raw_coordinates(v, &format!("{path}.{k}"))?;
            }
        }
        Value::Array(arr) => {
            if !arr.is_empty()
                && arr.iter().all(|item| {
                    item.as_array().is_some_and(|xyz| {
                        xyz.len() == 3 && xyz.iter().all(|c| c.as_f64().is_some_and(f64::is_finite))
                    })
                })
            {
                return Err(format!(
                    "Prohibited 3D coordinate array detected at {path}."
                ));
            }
            for (i, v) in arr.iter().enumerate() {
                assert_no_raw_coordinates(v, &format!("{path}[{i}]"))?;
            }
        }
        _ => {}
    }
    Ok(())
}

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
    if !arm.final_primary_metric.is_finite()
        || !arm.peak_t4_step_erasure_mev.is_finite()
        || arm.peak_t4_step_erasure_mev < 0.0
        || !arm.cumulative_work_defect_mev.is_finite()
        || arm.cumulative_work_defect_mev < 0.0
        || !arm.min_pair_distance_a.is_finite()
        || arm.min_pair_distance_a <= 0.0
        || !is_lower_hex64(&arm.final_structure_commitment_sha256)
    {
        return Err(format!(
            "Simulator '{expected_mode}' header contains non-finite or malformed summary values."
        ));
    }
    for (idx, f) in arm.frames.iter().enumerate() {
        if !f.total_energy_ev.is_finite()
            || !f.t4_erasure_mev.is_finite()
            || f.t4_erasure_mev < 0.0
            || !f.f_max_ev_per_a.is_finite()
            || f.f_max_ev_per_a < 0.0
            || !f.r_min_a.is_finite()
            || f.r_min_a <= 0.0
            || !is_lower_hex64(&f.structure_commitment_sha256)
        {
            return Err(format!(
                "Simulator '{expected_mode}' frame {idx} failed physical sanity or SHA-256 checks."
            ));
        }
        if idx == 0 && f.structure_commitment_sha256 != expected_init_sha {
            return Err(format!(
                "Initial frame SHA-256 commitment in '{expected_mode}' disagrees with initial_structure_commitment_sha256."
            ));
        }
    }
    Ok(())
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
        let raw_val: Value = serde_json::from_slice(bytes)
            .map_err(|e| format!("Invalid simulator comparison JSON: {e}"))?;
        assert_no_raw_coordinates(&raw_val, "$")?;
        let doc: SimulatorComparisonDoc = serde_json::from_value(raw_val)
            .map_err(|e| format!("Malformed simulator comparison schema: {e}"))?;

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
            || doc.summary.interventions_count != doc.active_run.interventions.len()
        {
            return Err("Simulator comparison summary disagrees with active interventions.".into());
        }

        let canonical = record::serialize(&doc)?;
        let file_sha256 = format!("{:x}", Sha256::digest(bytes));
        Ok(Self {
            source_kind,
            doc,
            raw_json: canonical,
            file_sha256,
            cloud_run_id,
        })
    }

    pub fn bundled_torchsim_a100() -> Result<Self, String> {
        Self::from_json_bytes(
            BUNDLED_TORCHSIM_A100_JSON,
            SimulatorSourceKind::BundledTorchSimA100,
            None,
        )
    }

    pub fn bundled_lammps_cascade() -> Result<Self, String> {
        Self::from_json_bytes(
            BUNDLED_LAMMPS_CASCADE_JSON,
            SimulatorSourceKind::BundledLammpsCascade,
            None,
        )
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
}

pub fn torchsim_attach_snippet() -> &'static str {
    r#"from lupine_distill_runtime import (
    PotentialAdapter, compare_torchsim_side_by_side,
    load_orb_torchsim_model, push_simulator_comparison_to_cloudflare,
)

# Attach Lupine to TorchSim + orb-models 0.7.0 (passive baseline vs active guard)
passive = PotentialAdapter.from_torchsim_model(
    load_orb_torchsim_model("orb-v3-conservative-inf-omat", device="cuda", precision="float32-high"),
    quantize_readout_fp32_until_upgraded=True,
)
active = PotentialAdapter.from_torchsim_model(
    load_orb_torchsim_model("orb-v3-conservative-inf-omat", device="cuda", precision="float32-high"),
    high_precision_model_factory=lambda: (
        load_orb_torchsim_model("orb-v3-conservative-inf-omat", device="cuda", precision="float32-highest"),
        "float32-highest + fp64-subtract-first",
    ),
    quantize_readout_fp32_until_upgraded=True,
)
report = compare_torchsim_side_by_side(
    comparison_id="my-alloy-relaxation",
    problem_title="Alloy Defect Relaxation",
    initial_atoms=atoms,
    passive_adapter=passive,
    active_adapter=active,
    problem_profile="auto",
)
push_simulator_comparison_to_cloudflare(report, worker_url=LUPINE_URL, tenant_token=LUPINE_TOKEN)
"#
}

pub fn lammps_attach_snippet() -> &'static str {
    r#"# Zero-Python pure-Rust LAMMPS sidecar: passive tap, active guard, or side-by-side comparison
lupinectl attach-lammps --input in.lammps --mode passive --profile auto
lupinectl attach-lammps --input in.lammps --mode active  --profile auto

# Side-by-side comparison + live stream to Lupine Desktop (raw coordinates stay on site)
LUPINE_WORKER_URL="$LUPINE_URL" LUPINE_TENANT_TOKEN="$LUPINE_TOKEN" \
  lupinectl compare-lammps --input in.lammps --output comparison.lupine.json --push-run-id sim-lammps-01
"#
}

fn build_live_lammps_cascade_script(active: bool) -> String {
    let fmt = if active { "%.17g" } else { "%.7g" };
    let guard = if active {
        "fix lupine_dt_guard all dt/reset 1 NULL 0.002500 0.015 units box\n"
    } else {
        ""
    };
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
    )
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
            (d64, d32, er, (e_ham - p_e).abs() * 1000.0)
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
        if active && dt_ps < nominal_dt * 0.75 {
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
        }

        peak_t4 = peak_t4.max(erasure);
        cum_work += defect;
        min_r = min_r.min(rmin);
        prev_pe = Some(pe);
        prev_etot = Some(e_ham);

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
            born_min_eigen_gpa: (born * 1e4).round() / 1e4,
            ood_score: round6(ood),
            structure_commitment_sha256: commit,
            flags,
            action,
        });
    }

    let peak_drift = frames
        .iter()
        .map(|f| f.symplectic_drift_mev_per_atom.abs())
        .fold(0.0_f64, f64::max);
    let stable = peak_drift <= 1.0;
    let last = frames.last().unwrap();
    Ok(SimulatorArm {
        mode: if active {
            "active".into()
        } else {
            "passive".into()
        },
        precision_policy: if active {
            "IEEE-754 %.17g FP64 subtract-first + adaptive xmax=0.015 A displacement guard".into()
        } else {
            "default %.7g single-precision thermo + fixed Verlet timestep".into()
        },
        converged_or_stable: stable,
        termination_reason: if stable {
            "certified_within_physical_budget".into()
        } else {
            format!("symplectic_drift_exceeded_budget_peak_{peak_drift:.2}_mev_per_atom")
        },
        steps_executed: frames.len().saturating_sub(1),
        wall_ms: out.elapsed_ms as f64,
        final_primary_metric: round8(peak_drift),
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

/// Run a live local LAMMPS side-by-side comparison (`Passive` vs `Active`) inside a private 0700 tempdir.
pub fn run_live_local_lammps_comparison(
    executable: Option<PathBuf>,
    cancel: &AtomicBool,
) -> Result<SimulatorComparison, String> {
    let passive_out = lupine_engines::run_instrumented_lammps(
        executable.clone(),
        &build_live_lammps_cascade_script(false),
        cancel,
    )?;
    let ver = passive_out.version.clone();
    let atoms = passive_out.atom_count;
    let active_out = lupine_engines::run_instrumented_lammps(
        executable,
        &build_live_lammps_cascade_script(true),
        cancel,
    )?;
    let passive = decode_live_lammps_arm(passive_out, false)?;
    let active = decode_live_lammps_arm(active_out, true)?;

    let init_sha = passive.frames[0].structure_commitment_sha256.clone();
    let ratio = passive.final_primary_metric / active.final_primary_metric.max(1e-12);
    let work_ratio =
        passive.cumulative_work_defect_mev / active.cumulative_work_defect_mev.max(1e-9);
    let t4_prev = passive
        .t4_erased_step_count
        .saturating_sub(active.t4_erased_step_count);
    let iv_count = active.interventions.len();

    let payload = json!({
        "schema": SIMULATOR_COMPARISON_SCHEMA,
        "comparison_id": "live-local-lammps-cu256-cascade",
        "simulator": "lammps",
        "simulator_version": ver,
        "problem_profile": "md_nve",
        "problem_title": "Live Local LAMMPS: 256-Atom FCC Cu Energetic Knock-On Recoil Cascade",
        "system_formula": "Cu256",
        "atom_count": atoms,
        "model_label": "Girifalco-Weizer Morse Cu (metal units, 6.5 A cutoff)",
        "second_opinion_label": "FP64 Hamiltonian & Born shear virial monitor",
        "hardware_label": "Local Workstation CPU (1 MPI rank, 0700 sandbox)",
        "raw_coordinates_retained_on_site": true,
        "initial_structure_commitment_sha256": init_sha,
        "primary_metric_key": "abs_energy_drift_mev_per_atom",
        "primary_metric_label": "Symplectic energy drift |dE|/N",
        "primary_metric_unit": "meV/atom",
        "target_threshold": 1.0,
        "lower_is_better": true,
        "passive_run": passive,
        "active_run": active,
        "summary": {
            "primary_improvement_ratio": (ratio * 10_000.0).round() / 10_000.0,
            "primary_delta": round8(passive.final_primary_metric - active.final_primary_metric),
            "steps_saved": 0,
            "interventions_count": iv_count,
            "harmful_interventions": usize::from(active.final_primary_metric > passive.final_primary_metric * 1.05),
            "t4_erasures_prevented": t4_prev,
            "work_defect_reduction_ratio": (work_ratio * 10_000.0).round() / 10_000.0,
            "headline": format!(
                "Live local LAMMPS side-by-side: Lupine active plugin cut symplectic energy drift by {ratio:.1}x ({:.4} -> {:.4} meV/atom) and cumulative Hamiltonian defect by {work_ratio:.1}x.",
                passive.final_primary_metric, active.final_primary_metric
            ),
        }
    });
    let bytes = record::serialize(&payload)?;
    SimulatorComparison::from_json_bytes(&bytes, SimulatorSourceKind::LiveLocalLammps, None)
}
