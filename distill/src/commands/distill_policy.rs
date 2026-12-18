//! Versioned Lupine Distill ribbon policy engine.
//!
//! Python MLIP runners can keep owning ASE/backend integration, but the
//! canonical Distill decision surface lives here: a stable ribbon version,
//! deterministic guard/correction rules, and an auditable decision packet.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use clap::Args;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

use crate::policy::RuntimeContractCertificate;

pub(crate) const DEFAULT_RIBBON_VERSION: &str = "hyperribbon-v1";
const FIELD_DOMAIN_REFUSAL_THEOREM: &str = "OpenDistillationFactory.Materials.Theory.\
SorptionStability.FieldDomain.refusal_has_witness";

const DEFAULT_DIRECTION_GATE_CAP_VERSION: &str = "round4-v2";
const ROUND3_FROZEN_CAP_VERSION: &str = "round3-frozen";
const ROUND4_V1_CAP_VERSION: &str = "round4-v1";
const DEFAULT_DIRECTION_GATE_CLASS_LABEL: &str = "default";
const MIN_DIRECTION_GATE_CALIBRATION_MEMBERS: usize = 2;

const ABSTAIN_INSUFFICIENT_CALIBRATION: &str = "insufficient_calibration";
const ABSTAIN_DIRECTION: &str = "direction";
const ABSTAIN_THEOREM_CAP: &str = "theorem_cap";

const THEOREM_WRONG_DIRECTION_INFLATION: &str =
    "Shapes.Certificates wrong_direction_inflation_worsens";
const THEOREM_WRONG_DIRECTION_DEFLATION: &str =
    "Shapes.Certificates wrong_direction_deflation_worsens";
const THEOREM_CAPPED_INHULL_INFLATION: &str =
    "Shapes.Certificates capped_inhull_correction_helps_inflation";
const THEOREM_CAPPED_INHULL_DEFLATION: &str =
    "Shapes.Certificates capped_inhull_correction_helps_deflation";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub(crate) struct PolicyLimits {
    pub(crate) max_energy_bias_ev_per_atom: f64,
    #[serde(default)]
    pub(crate) max_energy_zero_point_shift_ev_per_atom: f64,
    #[serde(default = "default_min_energy_zero_point_support_lift_fraction")]
    pub(crate) min_energy_zero_point_support_lift_fraction: f64,
    pub(crate) max_stress_bias_gpa: f64,
    pub(crate) max_force_bias_ev_per_angstrom: f64,
    pub(crate) max_force_norm_ev_per_angstrom: f64,
    pub(crate) max_stress_abs_gpa: f64,
    #[serde(default = "default_correction_scale")]
    pub(crate) energy_correction_scale: f64,
    #[serde(default = "default_correction_scale")]
    pub(crate) stress_correction_scale: f64,
    #[serde(default = "default_correction_scale")]
    pub(crate) force_correction_scale: f64,
    #[serde(default = "default_min_support_lift_fraction")]
    pub(crate) min_support_lift_fraction: f64,
    #[serde(default = "default_max_support_eval_distance_proxy")]
    pub(crate) max_support_eval_distance_proxy: f64,
    #[serde(default = "default_max_ribbon_feature_distance_proxy")]
    pub(crate) max_ribbon_feature_distance_proxy: f64,
    #[serde(default)]
    pub(crate) min_ribbon_support_error_before: f64,
    #[serde(default = "default_max_stiff_axis_drift_fraction")]
    pub(crate) max_stiff_axis_drift_fraction: f64,
    #[serde(default)]
    pub(crate) min_complement_residual_fraction: f64,
    #[serde(default = "default_max_projection_distance_proxy")]
    pub(crate) max_projection_distance_proxy: f64,
    #[serde(default = "default_min_projected_support_lift_fraction")]
    pub(crate) min_projected_support_lift_fraction: f64,
    #[serde(default)]
    pub(crate) require_material_root_overlap: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) row_policy_overrides: BTreeMap<String, PolicyLimitOverride>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub(crate) struct PolicyLimitOverride {
    #[serde(default)]
    pub(crate) max_energy_bias_ev_per_atom: Option<f64>,
    #[serde(default)]
    pub(crate) max_energy_zero_point_shift_ev_per_atom: Option<f64>,
    #[serde(default)]
    pub(crate) min_energy_zero_point_support_lift_fraction: Option<f64>,
    #[serde(default)]
    pub(crate) max_stress_bias_gpa: Option<f64>,
    #[serde(default)]
    pub(crate) max_force_bias_ev_per_angstrom: Option<f64>,
    #[serde(default)]
    pub(crate) max_force_norm_ev_per_angstrom: Option<f64>,
    #[serde(default)]
    pub(crate) max_stress_abs_gpa: Option<f64>,
    #[serde(default)]
    pub(crate) energy_correction_scale: Option<f64>,
    #[serde(default)]
    pub(crate) stress_correction_scale: Option<f64>,
    #[serde(default)]
    pub(crate) force_correction_scale: Option<f64>,
    #[serde(default)]
    pub(crate) min_support_lift_fraction: Option<f64>,
    #[serde(default)]
    pub(crate) max_support_eval_distance_proxy: Option<f64>,
    #[serde(default)]
    pub(crate) max_ribbon_feature_distance_proxy: Option<f64>,
    #[serde(default)]
    pub(crate) min_ribbon_support_error_before: Option<f64>,
    #[serde(default)]
    pub(crate) max_stiff_axis_drift_fraction: Option<f64>,
    #[serde(default)]
    pub(crate) min_complement_residual_fraction: Option<f64>,
    #[serde(default)]
    pub(crate) max_projection_distance_proxy: Option<f64>,
    #[serde(default)]
    pub(crate) min_projected_support_lift_fraction: Option<f64>,
    #[serde(default)]
    pub(crate) require_material_root_overlap: Option<bool>,
}

impl Default for PolicyLimits {
    fn default() -> Self {
        Self {
            max_energy_bias_ev_per_atom: 0.5,
            max_energy_zero_point_shift_ev_per_atom: 0.0,
            min_energy_zero_point_support_lift_fraction:
                default_min_energy_zero_point_support_lift_fraction(),
            max_stress_bias_gpa: 25.0,
            max_force_bias_ev_per_angstrom: 1.0,
            max_force_norm_ev_per_angstrom: 200.0,
            max_stress_abs_gpa: 5000.0,
            energy_correction_scale: 1.0,
            stress_correction_scale: 1.0,
            force_correction_scale: 1.0,
            min_support_lift_fraction: 0.02,
            max_support_eval_distance_proxy: 1.0,
            max_ribbon_feature_distance_proxy: 1.0e9,
            min_ribbon_support_error_before: 0.0,
            max_stiff_axis_drift_fraction: default_max_stiff_axis_drift_fraction(),
            min_complement_residual_fraction: 0.0,
            max_projection_distance_proxy: default_max_projection_distance_proxy(),
            min_projected_support_lift_fraction: default_min_projected_support_lift_fraction(),
            require_material_root_overlap: false,
            row_policy_overrides: BTreeMap::new(),
        }
    }
}

impl PolicyLimits {
    pub(crate) fn validate(&self) -> Result<()> {
        let fields = [
            (
                "max_energy_bias_ev_per_atom",
                self.max_energy_bias_ev_per_atom,
            ),
            ("max_stress_bias_gpa", self.max_stress_bias_gpa),
            (
                "max_force_bias_ev_per_angstrom",
                self.max_force_bias_ev_per_angstrom,
            ),
            (
                "max_force_norm_ev_per_angstrom",
                self.max_force_norm_ev_per_angstrom,
            ),
            ("max_stress_abs_gpa", self.max_stress_abs_gpa),
        ];
        for (field, value) in fields {
            if !value.is_finite() || value <= 0.0 {
                bail!("policy limit {field} must be positive and finite");
            }
        }
        for (field, value) in [
            ("energy_correction_scale", self.energy_correction_scale),
            ("stress_correction_scale", self.stress_correction_scale),
            ("force_correction_scale", self.force_correction_scale),
        ] {
            if !value.is_finite() || !(-2.0..=2.0).contains(&value) {
                bail!("policy scale {field} must be finite and between -2 and 2");
            }
        }
        if !self.min_support_lift_fraction.is_finite()
            || !(0.0..=1.0).contains(&self.min_support_lift_fraction)
        {
            bail!("min_support_lift_fraction must be finite and between 0 and 1");
        }
        if !self.max_energy_zero_point_shift_ev_per_atom.is_finite()
            || self.max_energy_zero_point_shift_ev_per_atom < 0.0
        {
            bail!("max_energy_zero_point_shift_ev_per_atom must be non-negative and finite");
        }
        if !self.min_energy_zero_point_support_lift_fraction.is_finite()
            || !(0.0..=1.0).contains(&self.min_energy_zero_point_support_lift_fraction)
        {
            bail!("min_energy_zero_point_support_lift_fraction must be finite and between 0 and 1");
        }
        if !self.max_support_eval_distance_proxy.is_finite()
            || self.max_support_eval_distance_proxy < 0.0
        {
            bail!("max_support_eval_distance_proxy must be non-negative and finite");
        }
        if !self.max_ribbon_feature_distance_proxy.is_finite()
            || self.max_ribbon_feature_distance_proxy < 0.0
        {
            bail!("max_ribbon_feature_distance_proxy must be non-negative and finite");
        }
        if !self.min_ribbon_support_error_before.is_finite()
            || self.min_ribbon_support_error_before < 0.0
        {
            bail!("min_ribbon_support_error_before must be non-negative and finite");
        }
        if !self.max_stiff_axis_drift_fraction.is_finite()
            || !(0.0..=1.0).contains(&self.max_stiff_axis_drift_fraction)
        {
            bail!("max_stiff_axis_drift_fraction must be finite and between 0 and 1");
        }
        if !self.min_complement_residual_fraction.is_finite()
            || !(0.0..=1.0).contains(&self.min_complement_residual_fraction)
        {
            bail!("min_complement_residual_fraction must be finite and between 0 and 1");
        }
        if !self.max_projection_distance_proxy.is_finite()
            || self.max_projection_distance_proxy < 0.0
        {
            bail!("max_projection_distance_proxy must be non-negative and finite");
        }
        if !self.min_projected_support_lift_fraction.is_finite()
            || !(0.0..=1.0).contains(&self.min_projected_support_lift_fraction)
        {
            bail!("min_projected_support_lift_fraction must be finite and between 0 and 1");
        }
        for (row_id, limits_override) in &self.row_policy_overrides {
            if row_id.trim().is_empty() {
                bail!("row_policy_overrides row ids must be non-empty");
            }
            let mut row_limits = self.clone();
            row_limits.row_policy_overrides.clear();
            row_limits.apply_override(limits_override);
            row_limits
                .validate()
                .with_context(|| format!("invalid row_policy_overrides[{row_id}]"))?;
        }
        Ok(())
    }

    pub(crate) fn for_row(&self, row_id: &str) -> Result<Self> {
        let mut limits = self.clone();
        limits.row_policy_overrides.clear();
        if let Some(limits_override) = self.row_policy_overrides.get(row_id) {
            limits.apply_override(limits_override);
            limits
                .validate()
                .with_context(|| format!("invalid active policy limits for row {row_id}"))?;
        }
        Ok(limits)
    }

    fn apply_override(&mut self, limits_override: &PolicyLimitOverride) {
        if let Some(value) = limits_override.max_energy_bias_ev_per_atom {
            self.max_energy_bias_ev_per_atom = value;
        }
        if let Some(value) = limits_override.max_energy_zero_point_shift_ev_per_atom {
            self.max_energy_zero_point_shift_ev_per_atom = value;
        }
        if let Some(value) = limits_override.min_energy_zero_point_support_lift_fraction {
            self.min_energy_zero_point_support_lift_fraction = value;
        }
        if let Some(value) = limits_override.max_stress_bias_gpa {
            self.max_stress_bias_gpa = value;
        }
        if let Some(value) = limits_override.max_force_bias_ev_per_angstrom {
            self.max_force_bias_ev_per_angstrom = value;
        }
        if let Some(value) = limits_override.max_force_norm_ev_per_angstrom {
            self.max_force_norm_ev_per_angstrom = value;
        }
        if let Some(value) = limits_override.max_stress_abs_gpa {
            self.max_stress_abs_gpa = value;
        }
        if let Some(value) = limits_override.energy_correction_scale {
            self.energy_correction_scale = value;
        }
        if let Some(value) = limits_override.stress_correction_scale {
            self.stress_correction_scale = value;
        }
        if let Some(value) = limits_override.force_correction_scale {
            self.force_correction_scale = value;
        }
        if let Some(value) = limits_override.min_support_lift_fraction {
            self.min_support_lift_fraction = value;
        }
        if let Some(value) = limits_override.max_support_eval_distance_proxy {
            self.max_support_eval_distance_proxy = value;
        }
        if let Some(value) = limits_override.max_ribbon_feature_distance_proxy {
            self.max_ribbon_feature_distance_proxy = value;
        }
        if let Some(value) = limits_override.min_ribbon_support_error_before {
            self.min_ribbon_support_error_before = value;
        }
        if let Some(value) = limits_override.max_stiff_axis_drift_fraction {
            self.max_stiff_axis_drift_fraction = value;
        }
        if let Some(value) = limits_override.min_complement_residual_fraction {
            self.min_complement_residual_fraction = value;
        }
        if let Some(value) = limits_override.max_projection_distance_proxy {
            self.max_projection_distance_proxy = value;
        }
        if let Some(value) = limits_override.min_projected_support_lift_fraction {
            self.min_projected_support_lift_fraction = value;
        }
        if let Some(value) = limits_override.require_material_root_overlap {
            self.require_material_root_overlap = value;
        }
    }
}

fn default_correction_scale() -> f64 {
    1.0
}

fn default_min_support_lift_fraction() -> f64 {
    0.02
}

fn default_min_energy_zero_point_support_lift_fraction() -> f64 {
    0.95
}

fn default_max_support_eval_distance_proxy() -> f64 {
    1.0
}

fn default_max_ribbon_feature_distance_proxy() -> f64 {
    1.0e9
}

fn default_max_stiff_axis_drift_fraction() -> f64 {
    0.05
}

fn default_max_projection_distance_proxy() -> f64 {
    1.0e9
}

fn default_min_projected_support_lift_fraction() -> f64 {
    0.02
}

#[derive(Debug, Clone, Args)]
pub struct DistillPolicyArgs {
    /// JSON policy request emitted by an MLIP runner or local harness.
    #[arg(long)]
    pub request: Option<PathBuf>,
    /// JSONL policy requests for one runner cell. One request per line.
    #[arg(long)]
    pub request_jsonl: Option<PathBuf>,
    /// Optional decision output. Single requests write pretty JSON; JSONL
    /// requests write one compact decision per line. If omitted, writes to
    /// stdout.
    #[arg(long)]
    pub output: Option<PathBuf>,
    /// Canonical ribbon version to enforce when request omits one.
    #[arg(long, default_value = DEFAULT_RIBBON_VERSION)]
    pub ribbon_version: String,
    /// Optional JSON object containing PolicyLimits from a hill-climb report.
    #[arg(long)]
    pub policy_limits: Option<PathBuf>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct PolicyRequest {
    #[serde(default)]
    pub(crate) schema: Option<String>,
    #[serde(default)]
    pub(crate) ribbon_version: Option<String>,
    pub(crate) row_id: String,
    #[serde(default)]
    pub(crate) mlip_id: Option<String>,
    pub(crate) prediction: Value,
    #[serde(default)]
    pub(crate) support: Option<SupportEvidence>,
    #[serde(default)]
    pub(crate) context: Option<Value>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct SupportEvidence {
    #[serde(default)]
    pub(crate) correction: Option<Value>,
    #[serde(default)]
    pub(crate) diagnostics: Option<Value>,
}

#[derive(Debug, Clone, Deserialize)]
struct RibbonResidualCorrection {
    #[serde(default)]
    schema: Option<String>,
    field: String,
    feature_names: Vec<String>,
    feature_mean: Vec<f64>,
    feature_scale: Vec<f64>,
    coefficients: Vec<Vec<f64>>,
    intercept: Vec<f64>,
    #[serde(default)]
    support_lift_fraction: Option<f64>,
    #[serde(default)]
    support_error_before: Option<f64>,
    #[serde(default)]
    support_eval_distance_proxy: Option<f64>,
    #[serde(default)]
    matrix_rank: Option<usize>,
    #[serde(default)]
    sample_count: Option<usize>,
    #[serde(default)]
    participation_ratio: Option<f64>,
}

#[derive(Debug, Clone, Deserialize)]
struct RibbonProjectedResidualCorrection {
    #[serde(default)]
    schema: Option<String>,
    field: String,
    feature_names: Vec<String>,
    feature_mean: Vec<f64>,
    feature_scale: Vec<f64>,
    coefficients: Vec<Vec<f64>>,
    intercept: Vec<f64>,
    #[serde(default)]
    stiff_axis_basis: Vec<Vec<f64>>,
    #[serde(default)]
    complement_basis: Vec<Vec<f64>>,
    #[serde(default)]
    support_lift_fraction: Option<f64>,
    #[serde(default)]
    projected_support_lift_fraction: Option<f64>,
    #[serde(default)]
    complement_residual_fraction: Option<f64>,
    #[serde(default)]
    stiff_axis_drift_fraction: Option<f64>,
    #[serde(default)]
    projection_distance_proxy: Option<f64>,
    #[serde(default)]
    support_error_before: Option<f64>,
    #[serde(default)]
    support_eval_distance_proxy: Option<f64>,
    #[serde(default)]
    matrix_rank: Option<usize>,
    #[serde(default)]
    sample_count: Option<usize>,
    #[serde(default)]
    participation_ratio: Option<f64>,
    #[serde(default)]
    singular_values: Vec<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct PolicyDecision {
    pub(crate) schema: String,
    pub(crate) ribbon_version: String,
    pub(crate) decision_id: String,
    pub(crate) row_id: String,
    pub(crate) mlip_id: Option<String>,
    pub(crate) decision: String,
    pub(crate) actions: Vec<PolicyAction>,
    pub(crate) corrected_prediction: Value,
    pub(crate) applied_corrections: Map<String, Value>,
    pub(crate) refused: bool,
    pub(crate) theorem_hooks: Value,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct PolicyAction {
    pub(crate) action: String,
    pub(crate) reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) theorem_ref: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) field: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) value: Option<Value>,
    #[serde(flatten)]
    pub(crate) extra: Map<String, Value>,
}

impl PolicyAction {
    fn accept(reason: &str) -> Self {
        Self {
            action: "accept".to_string(),
            reason: reason.to_string(),
            kind: None,
            theorem_ref: None,
            field: None,
            value: None,
            extra: Map::new(),
        }
    }

    fn refuse(reason: &str, field: &str) -> Self {
        Self {
            action: "refuse".to_string(),
            reason: reason.to_string(),
            kind: None,
            theorem_ref: None,
            field: Some(field.to_string()),
            value: None,
            extra: Map::new(),
        }
    }

    fn tighten(reason: &str, field: &str) -> Self {
        Self {
            action: "tighten".to_string(),
            reason: reason.to_string(),
            kind: None,
            theorem_ref: None,
            field: Some(field.to_string()),
            value: None,
            extra: Map::new(),
        }
    }

    fn delta(field: &str, value: Value) -> Self {
        Self {
            action: "delta_correct".to_string(),
            reason: "support_gate_passed".to_string(),
            kind: None,
            theorem_ref: None,
            field: Some(field.to_string()),
            value: Some(value),
            extra: Map::new(),
        }
    }

    fn blocked(field: &str, reason: &str, value: Value) -> Self {
        Self {
            action: "delta_correct_blocked".to_string(),
            reason: reason.to_string(),
            kind: None,
            theorem_ref: None,
            field: Some(field.to_string()),
            value: Some(value),
            extra: Map::new(),
        }
    }

    fn skip_correction(kind: &str, reason: &str, theorem_ref: Option<&str>, value: Value) -> Self {
        Self {
            action: "skip_correction".to_string(),
            reason: reason.to_string(),
            kind: Some(kind.to_string()),
            theorem_ref: theorem_ref.map(str::to_owned),
            field: None,
            value: Some(value),
            extra: Map::new(),
        }
    }

    fn direction_gate_scale_correct(
        field: &str,
        class_label: &str,
        cell: &DirectionGatedCell,
    ) -> Self {
        let mut extra = Map::new();
        extra.insert("gate".to_string(), json!("direction_gate"));
        extra.insert("applied".to_string(), json!(true));
        extra.insert("class".to_string(), json!(class_label));
        extra.insert("b".to_string(), json!(cell.b));
        extra.insert("s".to_string(), json!(cell.s));
        extra.insert("n_calibration".to_string(), json!(cell.n_calibration));
        extra.insert("abstain_reason".to_string(), Value::Null);
        extra.insert("cap_version".to_string(), json!(cell.cap_version));
        extra.insert("theorem_refs".to_string(), json!(cell.theorem_refs));
        Self {
            action: "scale_correct".to_string(),
            reason: "direction_gate_passed".to_string(),
            kind: Some("direction_gate".to_string()),
            theorem_ref: cell.theorem_refs.first().cloned(),
            field: Some(field.to_string()),
            value: None,
            extra,
        }
    }

    fn direction_gate_skip_correction(
        field: &str,
        class_label: &str,
        cell: &DirectionGatedCell,
    ) -> Self {
        let abstain_reason = cell.abstain_reason.as_deref().unwrap_or("zero_bias");
        let mut extra = Map::new();
        extra.insert("gate".to_string(), json!("direction_gate"));
        extra.insert("applied".to_string(), json!(false));
        extra.insert("class".to_string(), json!(class_label));
        extra.insert("abstain_reason".to_string(), json!(abstain_reason));
        extra.insert("b".to_string(), json!(cell.b));
        extra.insert("s".to_string(), json!(cell.s));
        extra.insert("n_calibration".to_string(), json!(cell.n_calibration));
        extra.insert("cap_version".to_string(), json!(cell.cap_version));
        extra.insert("theorem_refs".to_string(), json!(cell.theorem_refs));
        Self {
            action: "skip_correction".to_string(),
            reason: format!("direction_gate_abstain: {abstain_reason}"),
            kind: Some("direction_gate".to_string()),
            theorem_ref: cell.theorem_refs.first().cloned(),
            field: Some(field.to_string()),
            value: None,
            extra,
        }
    }
}

pub fn run(args: DistillPolicyArgs) -> Result<()> {
    let limits = load_policy_limits(args.policy_limits.as_deref())?;
    match (args.request.as_ref(), args.request_jsonl.as_ref()) {
        (Some(_), Some(_)) => bail!("use either --request or --request-jsonl, not both"),
        (Some(path), None) => {
            run_single(path, args.output.as_deref(), &args.ribbon_version, &limits)
        }
        (None, Some(path)) => {
            run_jsonl(path, args.output.as_deref(), &args.ribbon_version, &limits)
        }
        (None, None) => bail!("missing --request or --request-jsonl"),
    }
}

fn load_policy_limits(path: Option<&Path>) -> Result<PolicyLimits> {
    let Some(path) = path else {
        return Ok(PolicyLimits::default());
    };
    let text = fs::read_to_string(path)
        .with_context(|| format!("read policy limits {}", path.display()))?;
    let limits: PolicyLimits = serde_json::from_str(&text).context("parse policy limits JSON")?;
    limits.validate()?;
    Ok(limits)
}

fn run_single(
    request_path: &Path,
    output_path: Option<&Path>,
    ribbon_version: &str,
    limits: &PolicyLimits,
) -> Result<()> {
    let request_text = fs::read_to_string(request_path)
        .with_context(|| format!("read request {}", request_path.display()))?;
    let request: PolicyRequest =
        serde_json::from_str(&request_text).context("parse distill policy request JSON")?;
    let decision = decide_with_limits(&request, ribbon_version, limits)?;
    write_output(output_path, &serde_json::to_string_pretty(&decision)?, true)
}

fn run_jsonl(
    request_path: &Path,
    output_path: Option<&Path>,
    ribbon_version: &str,
    limits: &PolicyLimits,
) -> Result<()> {
    let request_text = fs::read_to_string(request_path)
        .with_context(|| format!("read request JSONL {}", request_path.display()))?;
    let mut decisions = Vec::new();
    for (idx, line) in request_text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let request: PolicyRequest = serde_json::from_str(trimmed)
            .with_context(|| format!("parse distill policy request JSONL line {}", idx + 1))?;
        decisions.push(decide_with_limits(&request, ribbon_version, limits)?);
    }
    let mut output = String::new();
    for decision in decisions {
        output.push_str(&serde_json::to_string(&decision)?);
        output.push('\n');
    }
    write_output(output_path, &output, false)
}

fn write_output(output_path: Option<&Path>, output: &str, ensure_newline: bool) -> Result<()> {
    if let Some(path) = output_path {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, output)?;
    } else if ensure_newline {
        println!("{output}");
    } else {
        print!("{output}");
    }
    Ok(())
}

pub(crate) fn decide(
    request: &PolicyRequest,
    fallback_ribbon_version: &str,
) -> Result<PolicyDecision> {
    decide_with_limits(request, fallback_ribbon_version, &PolicyLimits::default())
}

pub(crate) fn decide_with_limits(
    request: &PolicyRequest,
    fallback_ribbon_version: &str,
    limits: &PolicyLimits,
) -> Result<PolicyDecision> {
    if let Some(schema) = &request.schema {
        if schema != "lupine.distill.policy_request.v1" {
            bail!("unsupported policy request schema: {schema}");
        }
    }
    if !request.prediction.is_object() {
        bail!("prediction must be a JSON object");
    }

    let ribbon_version = request
        .ribbon_version
        .as_deref()
        .unwrap_or(fallback_ribbon_version)
        .to_string();
    let mut corrected = request.prediction.clone();
    let mut actions = Vec::new();
    let mut applied = Map::new();
    let row_limits = limits.for_row(&request.row_id)?;
    let domain_action = field_domain_action(request);
    let (runtime_contract_action, runtime_contract_hook) = runtime_contract_authorization(request);
    let correction_blocked = domain_action.is_some() || runtime_contract_action.is_some();
    actions.extend(domain_action.clone());
    actions.extend(runtime_contract_action);

    if !correction_blocked {
        apply_support_corrections(
            request,
            &mut corrected,
            &mut actions,
            &mut applied,
            &row_limits,
        )?;
    }
    actions.extend(guard_prediction(&request.row_id, &corrected, &row_limits));
    if !actions.iter().any(|action| action.action == "accept")
        && !actions.iter().any(|action| action.action == "refuse")
        && !actions.iter().any(|action| action.action == "tighten")
    {
        actions.push(PolicyAction::accept("runtime_guards_passed"));
    }
    if actions
        .iter()
        .all(|action| action.action == "delta_correct" || action.action == "delta_correct_blocked")
    {
        actions.push(PolicyAction::accept("runtime_guards_passed"));
    }

    let refused = actions.iter().any(|action| action.action == "refuse");
    let decision = if refused {
        "refuse"
    } else if actions.iter().any(|action| action.action == "tighten") {
        "tighten"
    } else {
        "accept"
    };
    let base_policy_limits_id = policy_limits_id(limits)?;
    let active_policy_limits_id = policy_limits_id(&row_limits)?;
    let theorem_hooks = json!({
        "schema": "lupine.distill.theorem_hooks.v1",
        "ribbon_version": ribbon_version,
        "policy_limits_id": active_policy_limits_id,
        "base_policy_limits_id": base_policy_limits_id,
        "policy_limits": row_limits,
        "bridge": "outer_loop_proxy",
        "layerwise_exact": false,
        "support_diagnostics_present": request.support.as_ref().and_then(|s| s.diagnostics.as_ref()).is_some(),
        "policy_engine": "distill",
        "field_domain_certificate": domain_action,
        "runtime_contract_certificate": runtime_contract_hook,
        "theorem_development_lanes": [
            {
                "lane": "stiff_axis_preservation",
                "status": if applied.contains_key("ribbon_projected_residual_correction_v1") { "measured" } else { "not_applied" },
                "runtime_proxy": "feature_space_projection"
            },
            {
                "lane": "orthogonal_complement_lift",
                "status": if applied.contains_key("ribbon_projected_residual_correction_v1") { "measured" } else { "not_applied" },
                "runtime_proxy": "projected_support_lift_fraction"
            },
            {
                "lane": "projection_tube_refusal",
                "status": "policy_gate",
                "runtime_proxy": "projection_distance_proxy"
            },
            {
                "lane": "vandermonde_decay",
                "status": "diagnostic",
                "runtime_proxy": "singular_values_and_participation_ratio"
            }
        ],
    });
    let decision_id = decision_id(
        &ribbon_version,
        &request.row_id,
        request.mlip_id.as_deref(),
        &corrected,
        &actions,
        &row_limits,
    )?;

    Ok(PolicyDecision {
        schema: "lupine.distill.policy_decision.v1".to_string(),
        ribbon_version,
        decision_id,
        row_id: request.row_id.clone(),
        mlip_id: request.mlip_id.clone(),
        decision: decision.to_string(),
        actions,
        corrected_prediction: corrected,
        applied_corrections: applied,
        refused,
        theorem_hooks,
    })
}

fn field_domain_action(request: &PolicyRequest) -> Option<PolicyAction> {
    let coordinates = request
        .prediction
        .get("first_shell_coordinations")
        .or_else(|| {
            request
                .context
                .as_ref()
                .and_then(|context| context.get("first_shell_coordinations"))
        })?
        .as_array()?;
    let values = coordinates
        .iter()
        .map(Value::as_i64)
        .collect::<Option<Vec<_>>>()?;
    if values.is_empty() {
        return None;
    }
    let witnesses = values
        .iter()
        .enumerate()
        .filter(|&(_, coordination)| !(4..=12).contains(coordination))
        .map(|(index, coordination)| json!([index, coordination]))
        .collect::<Vec<_>>();
    if witnesses.is_empty() {
        return None;
    }
    let listed = witnesses
        .iter()
        .map(|witness| {
            format!(
                "atom {} (c={})",
                witness[0].as_u64().unwrap_or_default(),
                witness[1].as_i64().unwrap_or_default()
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    Some(PolicyAction::skip_correction(
        "field_domain",
        &format!(
            "lean_certificate_refusal: out of measured domain [4, 12]: {listed} - \
escalate to explicit electronic-structure treatment"
        ),
        Some(FIELD_DOMAIN_REFUSAL_THEOREM),
        json!({
            "cmin": 4,
            "cmax": 12,
            "witnesses": witnesses,
        }),
    ))
}

fn runtime_contract_authorization(
    request: &PolicyRequest,
) -> (Option<PolicyAction>, Option<Value>) {
    let Some(raw) = request
        .context
        .as_ref()
        .and_then(|context| context.get("runtime_contract_certificate"))
    else {
        return (None, None);
    };
    let certificate: RuntimeContractCertificate = match serde_json::from_value(raw.clone()) {
        Ok(certificate) => certificate,
        Err(error) => {
            return (
                Some(PolicyAction::skip_correction(
                    "runtime_contract",
                    "invalid_runtime_contract_certificate",
                    None,
                    json!({"validation_error": error.to_string()}),
                )),
                Some(json!({"valid": false, "authorized": false})),
            )
        }
    };
    if let Err(error) = certificate.verify() {
        return (
            Some(PolicyAction::skip_correction(
                "runtime_contract",
                "invalid_runtime_contract_certificate",
                None,
                json!({"validation_error": error.to_string()}),
            )),
            Some(json!({"valid": false, "authorized": false})),
        );
    }
    let hook = json!({
        "valid": true,
        "authorized": certificate.correction_allowed,
        "certificate": certificate,
    });
    if certificate.correction_allowed {
        (None, Some(hook))
    } else {
        (
            Some(PolicyAction::skip_correction(
                "runtime_contract",
                "runtime_contract_not_authorized",
                certificate.theorem_references.first().map(String::as_str),
                json!({"theorem_references": certificate.theorem_references}),
            )),
            Some(hook),
        )
    }
}

fn apply_support_corrections(
    request: &PolicyRequest,
    corrected: &mut Value,
    actions: &mut Vec<PolicyAction>,
    applied: &mut Map<String, Value>,
    limits: &PolicyLimits,
) -> Result<()> {
    let Some(correction) = request
        .support
        .as_ref()
        .and_then(|support| support.correction.as_ref())
    else {
        return Ok(());
    };

    if let Some(gate_value) = correction
        .get("direction_gated_correction_v1")
        .or_else(|| correction.get("direction_gated_correction"))
    {
        apply_direction_gated_correction(request, gate_value, corrected, actions, applied)?;
        return Ok(());
    }

    let ribbon_fields =
        apply_ribbon_residual_correction(request, correction, corrected, actions, applied, limits);

    if request.row_id == "energy_volume"
        && !ribbon_fields
            .iter()
            .any(|field| field == "energy_ev_per_atom")
    {
        if let Some(bias) = number_field(correction, "energy_bias_ev_per_atom") {
            let scaled_bias = bias * limits.energy_correction_scale;
            if let Some(blocked) =
                support_gate_action(request, "energy_ev_per_atom", json!(scaled_bias), limits)
            {
                actions.push(blocked);
            } else if limits.energy_correction_scale == 0.0 {
                actions.push(PolicyAction::blocked(
                    "energy_ev_per_atom",
                    "blocked_zero_correction_scale",
                    json!(bias),
                ));
            } else if scaled_bias.abs()
                <= max_correction_for_request_field(request, "energy_ev_per_atom", limits)
            {
                if let Some(current) = number_field(corrected, "energy_ev_per_atom") {
                    let value = json!(current + scaled_bias);
                    set_field(corrected, "energy_ev_per_atom", value.clone())?;
                    applied.insert("energy_bias_ev_per_atom".to_string(), json!(scaled_bias));
                    actions.push(PolicyAction::delta(
                        "energy_ev_per_atom",
                        json!(scaled_bias),
                    ));
                }
            } else {
                actions.push(PolicyAction::blocked(
                    "energy_ev_per_atom",
                    "blocked_large_bias",
                    json!(scaled_bias),
                ));
            }
        }
    }

    if request.row_id == "relaxation_stability"
        && !ribbon_fields
            .iter()
            .any(|field| field == "relaxed_energy_ev_per_atom")
    {
        if let Some(bias) = number_field(correction, "relaxed_energy_bias_ev_per_atom") {
            let scaled_bias = bias * limits.energy_correction_scale;
            if let Some(blocked) = support_gate_action(
                request,
                "relaxed_energy_ev_per_atom",
                json!(scaled_bias),
                limits,
            ) {
                actions.push(blocked);
            } else if limits.energy_correction_scale == 0.0 {
                actions.push(PolicyAction::blocked(
                    "relaxed_energy_ev_per_atom",
                    "blocked_zero_correction_scale",
                    json!(bias),
                ));
            } else if scaled_bias.abs()
                <= max_correction_for_request_field(request, "relaxed_energy_ev_per_atom", limits)
            {
                if let Some(current) = number_field(corrected, "relaxed_energy_ev_per_atom") {
                    let value = json!(current + scaled_bias);
                    set_field(corrected, "relaxed_energy_ev_per_atom", value.clone())?;
                    applied.insert(
                        "relaxed_energy_bias_ev_per_atom".to_string(),
                        json!(scaled_bias),
                    );
                    actions.push(PolicyAction::delta(
                        "relaxed_energy_ev_per_atom",
                        json!(scaled_bias),
                    ));
                }
            } else {
                actions.push(PolicyAction::blocked(
                    "relaxed_energy_ev_per_atom",
                    "blocked_large_bias",
                    json!(scaled_bias),
                ));
            }
        }
    }

    if (request.row_id == "stress" || request.row_id == "elastic_constants")
        && !ribbon_fields.iter().any(|field| field == "stress_gpa")
    {
        if let Some(bias) = numeric_array_field(correction, "stress_bias_gpa") {
            let scaled_bias: Vec<f64> = bias
                .iter()
                .map(|value| value * limits.stress_correction_scale)
                .collect();
            let max_abs = scaled_bias
                .iter()
                .map(|value| value.abs())
                .fold(0.0, f64::max);
            if max_abs <= limits.max_stress_bias_gpa {
                if let Some(blocked) =
                    support_gate_action(request, "stress_gpa", json!(scaled_bias), limits)
                {
                    actions.push(blocked);
                } else if limits.stress_correction_scale == 0.0 {
                    actions.push(PolicyAction::blocked(
                        "stress_gpa",
                        "blocked_zero_correction_scale",
                        json!(bias),
                    ));
                } else if let Some(stress) = numeric_array_field(corrected, "stress_gpa") {
                    if stress.len() == bias.len() {
                        if let Some(current) = corrected.get("stress_gpa").cloned() {
                            let delta = same_shape_from_flat(&current, &scaled_bias)
                                .unwrap_or_else(|| json!(scaled_bias));
                            if let Some(value) = add_same_shape(&current, &delta) {
                                set_field(corrected, "stress_gpa", value)?;
                                applied.insert("stress_bias_gpa".to_string(), json!(scaled_bias));
                                actions.push(PolicyAction::delta("stress_gpa", json!(scaled_bias)));
                            }
                        }
                    }
                }
            } else {
                actions.push(PolicyAction::blocked(
                    "stress_gpa",
                    "blocked_large_bias",
                    json!(scaled_bias),
                ));
            }
        }
    }

    if request.row_id == "forces"
        && !ribbon_fields
            .iter()
            .any(|field| field == "forces_ev_per_angstrom")
    {
        if let Some(bias) = numeric_array_field(correction, "force_bias_ev_per_angstrom") {
            let scaled_bias: Vec<f64> = bias
                .iter()
                .map(|value| value * limits.force_correction_scale)
                .collect();
            let max_abs = scaled_bias
                .iter()
                .map(|value| value.abs())
                .fold(0.0, f64::max);
            if max_abs <= limits.max_force_bias_ev_per_angstrom {
                if let Some(blocked) = support_gate_action(
                    request,
                    "forces_ev_per_angstrom",
                    json!(scaled_bias),
                    limits,
                ) {
                    actions.push(blocked);
                } else if limits.force_correction_scale == 0.0 {
                    actions.push(PolicyAction::blocked(
                        "forces_ev_per_angstrom",
                        "blocked_zero_correction_scale",
                        json!(bias),
                    ));
                } else if let Some(forces) =
                    numeric_array_field(corrected, "forces_ev_per_angstrom")
                {
                    if forces.len() == bias.len() || (bias.len() == 3 && forces.len() % 3 == 0) {
                        if let Some(current) = corrected.get("forces_ev_per_angstrom").cloned() {
                            let delta = if bias.len() == 3 && forces.len() % 3 == 0 {
                                json!(scaled_bias)
                            } else {
                                same_shape_from_flat(&current, &scaled_bias)
                                    .unwrap_or_else(|| json!(scaled_bias))
                            };
                            if let Some(value) = add_force_bias(&current, &delta) {
                                set_field(corrected, "forces_ev_per_angstrom", value)?;
                                applied.insert(
                                    "force_bias_ev_per_angstrom".to_string(),
                                    json!(scaled_bias),
                                );
                                actions.push(PolicyAction::delta(
                                    "forces_ev_per_angstrom",
                                    json!(scaled_bias),
                                ));
                            }
                        }
                    }
                }
            } else {
                actions.push(PolicyAction::blocked(
                    "forces_ev_per_angstrom",
                    "blocked_large_bias",
                    json!(scaled_bias),
                ));
            }
        }
    }
    Ok(())
}

fn apply_ribbon_residual_correction(
    request: &PolicyRequest,
    correction: &Value,
    corrected: &mut Value,
    actions: &mut Vec<PolicyAction>,
    applied: &mut Map<String, Value>,
    limits: &PolicyLimits,
) -> Vec<String> {
    if projected_ribbon_enabled(request) {
        if let Some(model_value) = correction.get("ribbon_projected_residual_correction_v1") {
            let Some(mut blocked) = try_apply_projected_ribbon_residual_correction(
                request,
                model_value,
                corrected,
                actions,
                applied,
                limits,
            ) else {
                return Vec::new();
            };
            if blocked.reason.is_empty() {
                return blocked
                    .field
                    .take()
                    .map(|field| vec![field])
                    .unwrap_or_default();
            }
            let field = blocked
                .field
                .clone()
                .unwrap_or_else(|| "unknown".to_string());
            actions.push(blocked);
            return vec![field];
        }
    }
    let Some(model_value) = correction.get("ribbon_residual_correction_v1") else {
        return Vec::new();
    };
    let Some(mut blocked) = try_apply_ribbon_residual_correction(
        request,
        model_value,
        corrected,
        actions,
        applied,
        limits,
    ) else {
        return Vec::new();
    };
    if blocked.reason.is_empty() {
        return blocked
            .field
            .take()
            .map(|field| vec![field])
            .unwrap_or_default();
    }
    let field = blocked
        .field
        .clone()
        .unwrap_or_else(|| "unknown".to_string());
    actions.push(blocked);
    vec![field]
}

fn projected_ribbon_enabled(request: &PolicyRequest) -> bool {
    request
        .ribbon_version
        .as_deref()
        .is_some_and(|version| version.contains("spectral"))
        || request
            .context
            .as_ref()
            .and_then(|context| context.get("projected_ribbon_enabled"))
            .and_then(Value::as_bool)
            .unwrap_or(false)
}

fn try_apply_projected_ribbon_residual_correction(
    request: &PolicyRequest,
    model_value: &Value,
    corrected: &mut Value,
    actions: &mut Vec<PolicyAction>,
    applied: &mut Map<String, Value>,
    limits: &PolicyLimits,
) -> Option<PolicyAction> {
    let model: RibbonProjectedResidualCorrection = match serde_json::from_value(model_value.clone())
    {
        Ok(model) => model,
        Err(_) => {
            return Some(PolicyAction::blocked(
                "ribbon_projected_residual_correction_v1",
                "blocked_invalid_projected_ribbon_model",
                model_value.clone(),
            ))
        }
    };
    if model
        .schema
        .as_deref()
        .is_some_and(|schema| schema != "lupine.distill.ribbon_projected_residual_correction.v1")
    {
        return Some(PolicyAction::blocked(
            &model.field,
            "blocked_unsupported_projected_ribbon_schema",
            model_value.clone(),
        ));
    }
    let Some(current) = corrected.get(&model.field).cloned() else {
        return Some(PolicyAction::blocked(
            &model.field,
            "blocked_missing_prediction_field",
            model_value.clone(),
        ));
    };
    let current_values = numeric_values(&current);
    let force_broadcast = model.field == "forces_ev_per_angstrom"
        && model.intercept.len() == 3
        && current_values.len().is_multiple_of(3);
    if current_values.is_empty()
        || (!force_broadcast && current_values.len() != model.intercept.len())
    {
        return Some(PolicyAction::blocked(
            &model.field,
            "blocked_projected_ribbon_output_shape_mismatch",
            json!({
                "field": model.field,
                "prediction_dim": current_values.len(),
                "model_dim": model.intercept.len(),
            }),
        ));
    }
    if model.feature_names.len() != model.feature_mean.len()
        || model.feature_names.len() != model.feature_scale.len()
        || model.coefficients.len() != model.intercept.len()
        || model
            .coefficients
            .iter()
            .any(|row| row.len() != model.feature_names.len())
    {
        return Some(PolicyAction::blocked(
            &model.field,
            "blocked_invalid_projected_ribbon_dimensions",
            model_value.clone(),
        ));
    }
    if normalized_basis(&model.complement_basis, model.feature_names.len()).is_empty() {
        return Some(PolicyAction::blocked(
            &model.field,
            "blocked_missing_complement_basis",
            model_value.clone(),
        ));
    }
    if let Some(blocked) = projected_ribbon_gate_action(request, &model, limits) {
        return Some(blocked);
    }
    let scale = correction_scale_for_field(&model.field, limits);
    if scale == 0.0 {
        return Some(PolicyAction::blocked(
            &model.field,
            "blocked_zero_correction_scale",
            json!({"field": model.field}),
        ));
    }

    let mut features = Vec::with_capacity(model.feature_names.len());
    for (idx, name) in model.feature_names.iter().enumerate() {
        let Some(value) = feature_value(name, corrected) else {
            return Some(PolicyAction::blocked(
                &model.field,
                "blocked_missing_projected_ribbon_feature",
                json!({"feature": name}),
            ));
        };
        let divisor = if model.feature_scale[idx].abs() < 1e-12 {
            1.0
        } else {
            model.feature_scale[idx]
        };
        features.push((value - model.feature_mean[idx]) / divisor);
    }

    let complement_features = project_onto_basis(&features, &model.complement_basis)?;
    let stiff_features = project_onto_basis(&features, &model.stiff_axis_basis)
        .unwrap_or_else(|| vec![0.0; features.len()]);
    let full_response = matrix_vector(&model.coefficients, &features);
    let stiff_response = matrix_vector(&model.coefficients, &stiff_features);
    let stiff_axis_signal_fraction =
        vector_norm(&stiff_response) / vector_norm(&full_response).max(1e-12);
    if stiff_axis_signal_fraction > limits.max_stiff_axis_drift_fraction {
        return Some(PolicyAction::blocked(
            &model.field,
            "blocked_stiff_axis_signal",
            json!({
                "stiff_axis_signal_fraction": stiff_axis_signal_fraction,
                "max_stiff_axis_drift_fraction": limits.max_stiff_axis_drift_fraction,
            }),
        ));
    }

    let mut delta = Vec::with_capacity(model.intercept.len());
    for (row_idx, intercept) in model.intercept.iter().enumerate() {
        let correction = model.coefficients[row_idx]
            .iter()
            .zip(complement_features.iter())
            .fold(*intercept, |sum, (coef, value)| sum + coef * value)
            * scale;
        delta.push(correction);
    }
    let projected_stiff = project_onto_basis(&delta, &model.stiff_axis_basis).unwrap_or_default();
    let stiff_axis_drift_fraction = vector_norm(&projected_stiff) / vector_norm(&delta).max(1e-12);
    if stiff_axis_drift_fraction > limits.max_stiff_axis_drift_fraction {
        return Some(PolicyAction::blocked(
            &model.field,
            "blocked_stiff_axis_drift",
            json!({
                "stiff_axis_drift_fraction": stiff_axis_drift_fraction,
                "max_stiff_axis_drift_fraction": limits.max_stiff_axis_drift_fraction,
            }),
        ));
    }

    let max_abs = delta.iter().map(|value| value.abs()).fold(0.0, f64::max);
    let max_allowed = max_ribbon_correction_for_field(
        request,
        &model.field,
        model
            .projected_support_lift_fraction
            .or(model.support_lift_fraction),
        limits,
    );
    if max_abs > max_allowed {
        return Some(PolicyAction::blocked(
            &model.field,
            "blocked_large_projected_ribbon_correction",
            json!(delta),
        ));
    }
    let delta_value = same_shape_from_flat(&current, &delta).unwrap_or_else(|| json!(delta));
    let next_value = if model.field == "forces_ev_per_angstrom" {
        add_force_bias(&current, &delta_value)
    } else {
        add_same_shape(&current, &delta_value)
    };
    let Some(value) = next_value else {
        return Some(PolicyAction::blocked(
            &model.field,
            "blocked_projected_ribbon_delta_shape_mismatch",
            json!(delta),
        ));
    };
    if set_field(corrected, &model.field, value).is_err() {
        return Some(PolicyAction::blocked(
            &model.field,
            "blocked_invalid_prediction_object",
            json!(delta),
        ));
    }
    applied.insert(
        "ribbon_projected_residual_correction_v1".to_string(),
        json!({
            "field": model.field,
            "delta": delta,
            "scale": scale,
            "basis_space": "feature",
            "stiff_axis_signal_fraction": stiff_axis_signal_fraction,
            "stiff_axis_drift_fraction": stiff_axis_drift_fraction,
            "complement_residual_fraction": model.complement_residual_fraction,
            "projected_support_lift_fraction": model.projected_support_lift_fraction,
            "projection_distance_proxy": model.projection_distance_proxy,
            "matrix_rank": model.matrix_rank,
            "sample_count": model.sample_count,
            "participation_ratio": model.participation_ratio,
            "singular_values": model.singular_values,
            "correction_mode": "orthogonal_complement_projected_ribbon",
        }),
    );
    actions.push(PolicyAction::delta(&model.field, json!(delta)));
    Some(PolicyAction {
        action: "handled".to_string(),
        reason: String::new(),
        kind: None,
        theorem_ref: None,
        field: Some(model.field),
        value: None,
        extra: Map::new(),
    })
}

fn try_apply_ribbon_residual_correction(
    request: &PolicyRequest,
    model_value: &Value,
    corrected: &mut Value,
    actions: &mut Vec<PolicyAction>,
    applied: &mut Map<String, Value>,
    limits: &PolicyLimits,
) -> Option<PolicyAction> {
    let model: RibbonResidualCorrection = match serde_json::from_value(model_value.clone()) {
        Ok(model) => model,
        Err(_) => {
            return Some(PolicyAction::blocked(
                "ribbon_residual_correction_v1",
                "blocked_invalid_ribbon_model",
                model_value.clone(),
            ))
        }
    };
    if model
        .schema
        .as_deref()
        .is_some_and(|schema| schema != "lupine.distill.ribbon_residual_correction.v1")
    {
        return Some(PolicyAction::blocked(
            &model.field,
            "blocked_unsupported_ribbon_model_schema",
            model_value.clone(),
        ));
    }
    let Some(current) = corrected.get(&model.field).cloned() else {
        return Some(PolicyAction::blocked(
            &model.field,
            "blocked_missing_prediction_field",
            model_value.clone(),
        ));
    };
    let current_values = numeric_values(&current);
    let force_broadcast = model.field == "forces_ev_per_angstrom"
        && model.intercept.len() == 3
        && current_values.len().is_multiple_of(3);
    if current_values.is_empty()
        || (!force_broadcast && current_values.len() != model.intercept.len())
    {
        return Some(PolicyAction::blocked(
            &model.field,
            "blocked_ribbon_output_shape_mismatch",
            json!({
                "field": model.field,
                "prediction_dim": current_values.len(),
                "model_dim": model.intercept.len(),
            }),
        ));
    }
    if model.feature_names.len() != model.feature_mean.len()
        || model.feature_names.len() != model.feature_scale.len()
        || model.coefficients.len() != model.intercept.len()
        || model
            .coefficients
            .iter()
            .any(|row| row.len() != model.feature_names.len())
    {
        return Some(PolicyAction::blocked(
            &model.field,
            "blocked_invalid_ribbon_dimensions",
            model_value.clone(),
        ));
    }
    if let Some(blocked) = ribbon_gate_action(request, &model, limits) {
        return Some(blocked);
    }
    let scale = correction_scale_for_field(&model.field, limits);
    if scale == 0.0 {
        return Some(PolicyAction::blocked(
            &model.field,
            "blocked_zero_correction_scale",
            json!({"field": model.field}),
        ));
    }

    let mut features = Vec::with_capacity(model.feature_names.len());
    for (idx, name) in model.feature_names.iter().enumerate() {
        let Some(value) = feature_value(name, corrected) else {
            return Some(PolicyAction::blocked(
                &model.field,
                "blocked_missing_ribbon_feature",
                json!({"feature": name}),
            ));
        };
        let divisor = if model.feature_scale[idx].abs() < 1e-12 {
            1.0
        } else {
            model.feature_scale[idx]
        };
        features.push((value - model.feature_mean[idx]) / divisor);
    }

    let mut delta = Vec::with_capacity(model.intercept.len());
    for (row_idx, intercept) in model.intercept.iter().enumerate() {
        let correction = model.coefficients[row_idx]
            .iter()
            .zip(features.iter())
            .fold(*intercept, |sum, (coef, value)| sum + coef * value)
            * scale;
        delta.push(correction);
    }
    let max_abs = delta.iter().map(|value| value.abs()).fold(0.0, f64::max);
    let max_allowed =
        max_ribbon_correction_for_field(request, &model.field, model.support_lift_fraction, limits);
    if max_abs > max_allowed {
        return Some(PolicyAction::blocked(
            &model.field,
            "blocked_large_ribbon_correction",
            json!(delta),
        ));
    }
    let delta_value = same_shape_from_flat(&current, &delta).unwrap_or_else(|| json!(delta));
    let next_value = if model.field == "forces_ev_per_angstrom" {
        add_force_bias(&current, &delta_value)
    } else {
        add_same_shape(&current, &delta_value)
    };
    let Some(value) = next_value else {
        return Some(PolicyAction::blocked(
            &model.field,
            "blocked_ribbon_delta_shape_mismatch",
            json!(delta),
        ));
    };
    if set_field(corrected, &model.field, value).is_err() {
        return Some(PolicyAction::blocked(
            &model.field,
            "blocked_invalid_prediction_object",
            json!(delta),
        ));
    }
    applied.insert(
        "ribbon_residual_correction_v1".to_string(),
        json!({
            "field": model.field,
            "delta": delta,
            "scale": scale,
            "matrix_rank": model.matrix_rank,
            "sample_count": model.sample_count,
            "participation_ratio": model.participation_ratio,
            "correction_mode": correction_mode_for_applied_correction(
                request,
                &model.field,
                model.support_lift_fraction,
                limits
            ),
        }),
    );
    actions.push(PolicyAction::delta(&model.field, json!(delta)));
    Some(PolicyAction {
        action: "handled".to_string(),
        reason: String::new(),
        kind: None,
        theorem_ref: None,
        field: Some(model.field),
        value: None,
        extra: Map::new(),
    })
}

fn support_gate_action(
    request: &PolicyRequest,
    field: &str,
    value: Value,
    limits: &PolicyLimits,
) -> Option<PolicyAction> {
    let diagnostics = request
        .support
        .as_ref()
        .and_then(|support| support.diagnostics.as_ref())?;
    if diagnostics
        .get("applicability_gate")
        .and_then(Value::as_str)
        .is_some_and(|gate| gate.starts_with("blocked"))
    {
        return Some(PolicyAction::blocked(
            field,
            "blocked_support_applicability_gate",
            value,
        ));
    }
    if let Some(distance) = diagnostic_number(diagnostics, "support_eval_distance_proxy") {
        if distance > limits.max_support_eval_distance_proxy {
            return Some(PolicyAction::blocked(
                field,
                "blocked_support_eval_distance",
                json!(distance),
            ));
        }
    }
    if let Some(action) = material_root_overlap_action(field, diagnostics, limits) {
        return Some(action);
    }
    if let Some(lift) = support_lift_fraction(field, diagnostics) {
        if lift <= 0.0 {
            return Some(PolicyAction::blocked(
                field,
                "blocked_nonpositive_support_lift",
                json!(lift),
            ));
        }
        if lift < limits.min_support_lift_fraction {
            return Some(PolicyAction::blocked(
                field,
                "blocked_insufficient_support_lift",
                json!(lift),
            ));
        }
    }
    None
}

fn ribbon_gate_action(
    request: &PolicyRequest,
    model: &RibbonResidualCorrection,
    limits: &PolicyLimits,
) -> Option<PolicyAction> {
    if let Some(diagnostics) = request
        .support
        .as_ref()
        .and_then(|support| support.diagnostics.as_ref())
    {
        if diagnostics
            .get("applicability_gate")
            .and_then(Value::as_str)
            .is_some_and(|gate| gate.starts_with("blocked"))
        {
            return Some(PolicyAction::blocked(
                &model.field,
                "blocked_support_applicability_gate",
                json!({"field": model.field}),
            ));
        }
        if let Some(distance) = diagnostic_number(diagnostics, "support_eval_distance_proxy") {
            if distance > limits.max_support_eval_distance_proxy {
                return Some(PolicyAction::blocked(
                    &model.field,
                    "blocked_support_eval_distance",
                    json!(distance),
                ));
            }
        }
        if let Some(action) = material_root_overlap_action(&model.field, diagnostics, limits) {
            return Some(action);
        }
    }
    if let Some(distance) = model.support_eval_distance_proxy {
        if distance > limits.max_support_eval_distance_proxy {
            return Some(PolicyAction::blocked(
                &model.field,
                "blocked_support_eval_distance",
                json!(distance),
            ));
        }
    }
    if let Some(distance) = request
        .context
        .as_ref()
        .and_then(|context| diagnostic_number(context, "ribbon_feature_distance_proxy"))
    {
        if distance > limits.max_ribbon_feature_distance_proxy {
            return Some(PolicyAction::blocked(
                &model.field,
                "blocked_ribbon_feature_distance",
                json!(distance),
            ));
        }
    }
    if let Some(before) = model.support_error_before {
        if before < limits.min_ribbon_support_error_before {
            return Some(PolicyAction::blocked(
                &model.field,
                "blocked_ribbon_support_error_floor",
                json!({
                    "support_error_before": before,
                    "min_ribbon_support_error_before": limits.min_ribbon_support_error_before,
                }),
            ));
        }
    }
    if let Some(lift) = model.support_lift_fraction {
        if lift <= 0.0 {
            return Some(PolicyAction::blocked(
                &model.field,
                "blocked_nonpositive_support_lift",
                json!(lift),
            ));
        }
        if lift < limits.min_support_lift_fraction {
            return Some(PolicyAction::blocked(
                &model.field,
                "blocked_insufficient_support_lift",
                json!(lift),
            ));
        }
    }
    None
}

fn projected_ribbon_gate_action(
    request: &PolicyRequest,
    model: &RibbonProjectedResidualCorrection,
    limits: &PolicyLimits,
) -> Option<PolicyAction> {
    if let Some(diagnostics) = request
        .support
        .as_ref()
        .and_then(|support| support.diagnostics.as_ref())
    {
        if diagnostics
            .get("applicability_gate")
            .and_then(Value::as_str)
            .is_some_and(|gate| gate.starts_with("blocked"))
        {
            return Some(PolicyAction::blocked(
                &model.field,
                "blocked_support_applicability_gate",
                json!({"field": model.field}),
            ));
        }
        if let Some(distance) = diagnostic_number(diagnostics, "support_eval_distance_proxy") {
            if distance > limits.max_support_eval_distance_proxy {
                return Some(PolicyAction::blocked(
                    &model.field,
                    "blocked_support_eval_distance",
                    json!(distance),
                ));
            }
        }
        if let Some(action) = material_root_overlap_action(&model.field, diagnostics, limits) {
            return Some(action);
        }
    }
    if let Some(distance) = model.support_eval_distance_proxy {
        if distance > limits.max_support_eval_distance_proxy {
            return Some(PolicyAction::blocked(
                &model.field,
                "blocked_support_eval_distance",
                json!(distance),
            ));
        }
    }
    let projection_distance = request
        .context
        .as_ref()
        .and_then(|context| diagnostic_number(context, "projection_distance_proxy"))
        .or(model.projection_distance_proxy);
    if let Some(distance) = projection_distance {
        if distance > limits.max_projection_distance_proxy {
            return Some(PolicyAction::blocked(
                &model.field,
                "blocked_projection_distance",
                json!({
                    "projection_distance_proxy": distance,
                    "max_projection_distance_proxy": limits.max_projection_distance_proxy,
                }),
            ));
        }
    }
    if let Some(before) = model.support_error_before {
        if before < limits.min_ribbon_support_error_before {
            return Some(PolicyAction::blocked(
                &model.field,
                "blocked_ribbon_support_error_floor",
                json!({
                    "support_error_before": before,
                    "min_ribbon_support_error_before": limits.min_ribbon_support_error_before,
                }),
            ));
        }
    }
    if let Some(fraction) = model.complement_residual_fraction {
        if fraction < limits.min_complement_residual_fraction {
            return Some(PolicyAction::blocked(
                &model.field,
                "blocked_insufficient_complement_residual_fraction",
                json!({
                    "complement_residual_fraction": fraction,
                    "min_complement_residual_fraction": limits.min_complement_residual_fraction,
                }),
            ));
        }
    }
    if let Some(fraction) = model.stiff_axis_drift_fraction {
        if fraction > limits.max_stiff_axis_drift_fraction {
            return Some(PolicyAction::blocked(
                &model.field,
                "blocked_stiff_axis_drift",
                json!({
                    "stiff_axis_drift_fraction": fraction,
                    "max_stiff_axis_drift_fraction": limits.max_stiff_axis_drift_fraction,
                }),
            ));
        }
    }
    let lift = model
        .projected_support_lift_fraction
        .or(model.support_lift_fraction);
    if let Some(lift) = lift {
        if lift <= 0.0 {
            return Some(PolicyAction::blocked(
                &model.field,
                "blocked_nonpositive_projected_support_lift",
                json!(lift),
            ));
        }
        if lift < limits.min_projected_support_lift_fraction {
            return Some(PolicyAction::blocked(
                &model.field,
                "blocked_insufficient_projected_support_lift",
                json!({
                    "projected_support_lift_fraction": lift,
                    "min_projected_support_lift_fraction": limits.min_projected_support_lift_fraction,
                }),
            ));
        }
    }
    None
}

fn support_lift_fraction(field: &str, diagnostics: &Value) -> Option<f64> {
    if let Some(value) = diagnostic_number(diagnostics, "support_lift_fraction") {
        return Some(value);
    }
    let (before_key, after_key) = match field {
        "energy_ev_per_atom" => ("energy_support_mae_before", "energy_support_mae_after"),
        "relaxed_energy_ev_per_atom" => (
            "relaxation_energy_support_mae_before",
            "relaxation_energy_support_mae_after",
        ),
        "stress_gpa" => (
            "stress_support_mae_before_gpa",
            "stress_support_mae_after_gpa",
        ),
        "forces_ev_per_angstrom" => ("force_support_rmse_before", "force_support_rmse_after"),
        _ => return None,
    };
    let before = diagnostic_number(diagnostics, before_key)?;
    let after = diagnostic_number(diagnostics, after_key)?;
    if before <= 1e-12 {
        return None;
    }
    Some(((before - after) / before).max(0.0))
}

fn material_root_overlap_action(
    field: &str,
    diagnostics: &Value,
    limits: &PolicyLimits,
) -> Option<PolicyAction> {
    if !limits.require_material_root_overlap {
        return None;
    }
    let eval_roots = diagnostic_string_array(diagnostics, "eval_material_roots");
    let support_roots = diagnostic_string_array(diagnostics, "support_material_roots");
    if eval_roots.is_empty() || support_roots.is_empty() {
        return Some(PolicyAction::blocked(
            field,
            "blocked_missing_material_root_diagnostics",
            json!({
                "eval_material_roots": eval_roots,
                "support_material_roots": support_roots,
            }),
        ));
    }
    let overlaps = eval_roots
        .iter()
        .any(|eval| support_roots.iter().any(|support| support == eval));
    if overlaps {
        None
    } else {
        Some(PolicyAction::blocked(
            field,
            "blocked_no_material_root_overlap",
            json!({
                "eval_material_roots": eval_roots,
                "support_material_roots": support_roots,
            }),
        ))
    }
}

fn diagnostic_string_array(diagnostics: &Value, key: &str) -> Vec<String> {
    diagnostics
        .get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(|item| item.trim().to_ascii_lowercase())
                .filter(|item| !item.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

fn diagnostic_number(diagnostics: &Value, key: &str) -> Option<f64> {
    diagnostics
        .get(key)
        .and_then(Value::as_f64)
        .filter(|value| value.is_finite())
}

fn correction_scale_for_field(field: &str, limits: &PolicyLimits) -> f64 {
    match field {
        "energy_ev_per_atom" | "relaxed_energy_ev_per_atom" => limits.energy_correction_scale,
        "stress_gpa" | "elastic_constants_gpa" => limits.stress_correction_scale,
        "forces_ev_per_angstrom" => limits.force_correction_scale,
        _ => 1.0,
    }
}

fn max_correction_for_request_field(
    request: &PolicyRequest,
    field: &str,
    limits: &PolicyLimits,
) -> f64 {
    let base = max_correction_for_field(field, limits);
    if !is_energy_zero_point_field(field) {
        return base;
    }
    let lift = request
        .support
        .as_ref()
        .and_then(|support| support.diagnostics.as_ref())
        .and_then(|diagnostics| support_lift_fraction(field, diagnostics));
    if energy_zero_point_shift_allowed(request, field, lift, limits) {
        base.max(limits.max_energy_zero_point_shift_ev_per_atom)
    } else {
        base
    }
}

fn max_ribbon_correction_for_field(
    request: &PolicyRequest,
    field: &str,
    support_lift: Option<f64>,
    limits: &PolicyLimits,
) -> f64 {
    let base = max_correction_for_field(field, limits);
    if energy_zero_point_shift_allowed(request, field, support_lift, limits) {
        base.max(limits.max_energy_zero_point_shift_ev_per_atom)
    } else {
        base
    }
}

fn correction_mode_for_applied_correction(
    request: &PolicyRequest,
    field: &str,
    support_lift: Option<f64>,
    limits: &PolicyLimits,
) -> &'static str {
    if energy_zero_point_shift_allowed(request, field, support_lift, limits) {
        "material_family_zero_point"
    } else {
        "residual_ribbon"
    }
}

fn max_correction_for_field(field: &str, limits: &PolicyLimits) -> f64 {
    match field {
        "energy_ev_per_atom" | "relaxed_energy_ev_per_atom" => limits.max_energy_bias_ev_per_atom,
        "stress_gpa" | "elastic_constants_gpa" => limits.max_stress_bias_gpa,
        "forces_ev_per_angstrom" => limits.max_force_bias_ev_per_angstrom,
        _ => f64::INFINITY,
    }
}

fn energy_zero_point_shift_allowed(
    request: &PolicyRequest,
    field: &str,
    support_lift: Option<f64>,
    limits: &PolicyLimits,
) -> bool {
    if !is_energy_zero_point_field(field)
        || limits.max_energy_zero_point_shift_ev_per_atom <= limits.max_energy_bias_ev_per_atom
        || !matches!(
            request.row_id.as_str(),
            "energy_volume" | "relaxation_stability"
        )
    {
        return false;
    }
    let Some(diagnostics) = request
        .support
        .as_ref()
        .and_then(|support| support.diagnostics.as_ref())
    else {
        return false;
    };
    if diagnostics
        .get("applicability_gate")
        .and_then(Value::as_str)
        .is_some_and(|gate| gate.starts_with("blocked"))
    {
        return false;
    }
    if let Some(distance) = diagnostic_number(diagnostics, "support_eval_distance_proxy") {
        if distance > limits.max_support_eval_distance_proxy {
            return false;
        }
    }
    if material_root_overlap_action(field, diagnostics, limits).is_some() {
        return false;
    }
    if let Some(distance) = request
        .context
        .as_ref()
        .and_then(|context| diagnostic_number(context, "ribbon_feature_distance_proxy"))
    {
        if distance > limits.max_ribbon_feature_distance_proxy {
            return false;
        }
    }
    let lift = support_lift
        .or_else(|| support_lift_fraction(field, diagnostics))
        .unwrap_or(0.0);
    lift >= limits.min_energy_zero_point_support_lift_fraction
}

fn is_energy_zero_point_field(field: &str) -> bool {
    matches!(field, "energy_ev_per_atom" | "relaxed_energy_ev_per_atom")
}

fn guard_prediction(row_id: &str, prediction: &Value, limits: &PolicyLimits) -> Vec<PolicyAction> {
    let mut actions = Vec::new();
    for field in ["energy_ev_per_atom", "relaxed_energy_ev_per_atom"] {
        if let Some(value) = number_field(prediction, field) {
            if !value.is_finite() {
                actions.push(PolicyAction::refuse(&format!("nonfinite_{field}"), field));
            }
        }
    }
    if (row_id == "forces" || row_id == "relaxation_stability")
        && prediction.get("forces_ev_per_angstrom").is_some()
    {
        let forces = vector_norms(
            prediction
                .get("forces_ev_per_angstrom")
                .unwrap_or(&Value::Null),
        );
        if forces.iter().any(|value| !value.is_finite()) {
            actions.push(PolicyAction::refuse(
                "nonfinite_forces",
                "forces_ev_per_angstrom",
            ));
        } else if forces.iter().copied().fold(0.0, f64::max) > limits.max_force_norm_ev_per_angstrom
        {
            actions.push(PolicyAction::refuse(
                "force_norm_explosion",
                "forces_ev_per_angstrom",
            ));
        }
    }
    if prediction.get("stress_gpa").is_some() {
        let stress = numeric_values(prediction.get("stress_gpa").unwrap_or(&Value::Null));
        if stress.iter().any(|value| !value.is_finite()) {
            actions.push(PolicyAction::refuse("nonfinite_stress", "stress_gpa"));
        } else if stress.iter().map(|value| value.abs()).fold(0.0, f64::max)
            > limits.max_stress_abs_gpa
        {
            actions.push(PolicyAction::refuse("stress_explosion", "stress_gpa"));
        }
    }
    if row_id == "relaxation_stability"
        && prediction
            .get("relaxation_converged")
            .and_then(Value::as_bool)
            == Some(false)
    {
        actions.push(PolicyAction::tighten(
            "relaxation_not_converged",
            "relaxation_converged",
        ));
    }
    if !actions
        .iter()
        .any(|action| action.action == "refuse" || action.action == "tighten")
    {
        actions.push(PolicyAction::accept("runtime_guards_passed"));
    }
    actions
}

fn number_field(value: &Value, key: &str) -> Option<f64> {
    value.get(key).and_then(Value::as_f64)
}

fn numeric_array_field(value: &Value, key: &str) -> Option<Vec<f64>> {
    let values = numeric_values(value.get(key)?);
    if values.is_empty() {
        None
    } else {
        Some(values)
    }
}

fn numeric_values(value: &Value) -> Vec<f64> {
    match value {
        Value::Number(number) => number.as_f64().into_iter().collect(),
        Value::Array(items) => items.iter().flat_map(numeric_values).collect(),
        _ => Vec::new(),
    }
}

fn vector_norm(values: &[f64]) -> f64 {
    values.iter().map(|value| value * value).sum::<f64>().sqrt()
}

fn matrix_vector(matrix: &[Vec<f64>], vector: &[f64]) -> Vec<f64> {
    matrix
        .iter()
        .map(|row| {
            row.iter()
                .zip(vector.iter())
                .map(|(coef, value)| coef * value)
                .sum()
        })
        .collect()
}

fn normalized_basis(basis: &[Vec<f64>], dim: usize) -> Vec<Vec<f64>> {
    basis
        .iter()
        .filter(|axis| axis.len() == dim)
        .filter_map(|axis| {
            let norm = vector_norm(axis);
            if norm <= 1e-12 || !norm.is_finite() {
                None
            } else {
                Some(axis.iter().map(|value| value / norm).collect())
            }
        })
        .collect()
}

fn project_onto_basis(vector: &[f64], basis: &[Vec<f64>]) -> Option<Vec<f64>> {
    let axes = normalized_basis(basis, vector.len());
    if axes.is_empty() {
        return None;
    }
    let mut out = vec![0.0; vector.len()];
    for axis in axes {
        let dot = vector
            .iter()
            .zip(axis.iter())
            .map(|(value, axis_value)| value * axis_value)
            .sum::<f64>();
        for (idx, axis_value) in axis.iter().enumerate() {
            out[idx] += dot * axis_value;
        }
    }
    Some(out)
}

fn same_shape_from_flat(template: &Value, flat: &[f64]) -> Option<Value> {
    let mut idx = 0usize;
    let value = same_shape_from_flat_inner(template, flat, &mut idx)?;
    if idx == flat.len() {
        Some(value)
    } else {
        None
    }
}

fn same_shape_from_flat_inner(template: &Value, flat: &[f64], idx: &mut usize) -> Option<Value> {
    match template {
        Value::Number(_) => {
            let value = *flat.get(*idx)?;
            *idx += 1;
            Some(json!(value))
        }
        Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(same_shape_from_flat_inner(item, flat, idx)?);
            }
            Some(Value::Array(out))
        }
        _ => None,
    }
}

fn feature_value(name: &str, prediction: &Value) -> Option<f64> {
    if name == "n_atoms" {
        return prediction
            .get("symbols")
            .and_then(Value::as_array)
            .map(|items| items.len() as f64)
            .or_else(|| {
                prediction
                    .get("forces_ev_per_angstrom")
                    .and_then(Value::as_array)
                    .map(|items| items.len() as f64)
            });
    }
    if let Some(field) = name.strip_prefix("scalar:") {
        return number_field(prediction, field);
    }
    if let Some(rest) = name.strip_prefix("component:") {
        let (field, index) = rest.rsplit_once(':')?;
        let index = index.parse::<usize>().ok()?;
        return numeric_values(prediction.get(field)?).get(index).copied();
    }
    if let Some(rest) = name.strip_prefix("force_mean:") {
        let axis = rest.parse::<usize>().ok()?;
        if axis >= 3 {
            return None;
        }
        let values = numeric_values(prediction.get("forces_ev_per_angstrom")?);
        if values.len() < 3 || !values.len().is_multiple_of(3) {
            return None;
        }
        let mut sum = 0.0;
        let mut count = 0usize;
        for chunk in values.chunks(3) {
            sum += chunk[axis];
            count += 1;
        }
        return Some(sum / count as f64);
    }
    if name == "force_rms" {
        let values = numeric_values(prediction.get("forces_ev_per_angstrom")?);
        if values.is_empty() {
            return None;
        }
        let mean_square =
            values.iter().map(|value| value * value).sum::<f64>() / values.len() as f64;
        return Some(mean_square.sqrt());
    }
    if name == "force_max_norm" {
        return vector_norms(prediction.get("forces_ev_per_angstrom")?)
            .into_iter()
            .reduce(f64::max);
    }
    number_field(prediction, name)
}

fn vector_norms(value: &Value) -> Vec<f64> {
    match value {
        Value::Array(items) if items.len() == 3 && items.iter().all(Value::is_number) => {
            let sum = items
                .iter()
                .filter_map(Value::as_f64)
                .map(|value| value * value)
                .sum::<f64>();
            vec![sum.sqrt()]
        }
        Value::Array(items) => items.iter().flat_map(vector_norms).collect(),
        Value::Number(number) => number.as_f64().into_iter().collect(),
        _ => Vec::new(),
    }
}

fn set_field(value: &mut Value, key: &str, field_value: Value) -> Result<()> {
    let Some(object) = value.as_object_mut() else {
        bail!("prediction must be a JSON object");
    };
    object.insert(key.to_string(), field_value);
    Ok(())
}

fn add_same_shape(value: &Value, delta: &Value) -> Option<Value> {
    match (value, delta) {
        (Value::Number(a), Value::Number(b)) => Some(json!(a.as_f64()? + b.as_f64()?)),
        (Value::Array(values), Value::Array(deltas)) if values.len() == deltas.len() => {
            let mut out = Vec::with_capacity(values.len());
            for (item, correction) in values.iter().zip(deltas.iter()) {
                out.push(add_same_shape(item, correction)?);
            }
            Some(Value::Array(out))
        }
        _ => None,
    }
}

fn divide_same_shape(value: &Value, divisor: f64) -> Option<Value> {
    if !divisor.is_finite() || divisor == 0.0 {
        return None;
    }
    match value {
        Value::Number(number) => {
            let current = number.as_f64()?;
            if !current.is_finite() {
                return None;
            }
            Some(json!(current / divisor))
        }
        Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(divide_same_shape(item, divisor)?);
            }
            Some(Value::Array(out))
        }
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct DirectionGatedCell {
    pub(crate) applied: bool,
    pub(crate) b: Option<f64>,
    pub(crate) s: Option<f64>,
    pub(crate) n_calibration: usize,
    pub(crate) abstain_reason: Option<String>,
    pub(crate) theorem_refs: Vec<String>,
    pub(crate) cap_version: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DirectionSide {
    Inflation,
    Deflation,
}

fn validate_direction_gate_cap_version(cap_version: &str) -> Result<()> {
    match cap_version {
        DEFAULT_DIRECTION_GATE_CAP_VERSION | ROUND3_FROZEN_CAP_VERSION | ROUND4_V1_CAP_VERSION => {
            Ok(())
        }
        _ => bail!("unsupported direction-gate cap_version: {cap_version}"),
    }
}

fn direction_abstain_refs(b: f64) -> Vec<String> {
    if b > 1.0 {
        vec![THEOREM_WRONG_DIRECTION_INFLATION.to_string()]
    } else if b < 1.0 {
        vec![THEOREM_WRONG_DIRECTION_DEFLATION.to_string()]
    } else {
        vec![
            THEOREM_WRONG_DIRECTION_INFLATION.to_string(),
            THEOREM_WRONG_DIRECTION_DEFLATION.to_string(),
        ]
    }
}

fn check_direction_gate_cap(
    cap_version: &str,
    side: DirectionSide,
    b: f64,
    s: f64,
) -> Result<(bool, Vec<String>)> {
    match cap_version {
        ROUND3_FROZEN_CAP_VERSION | ROUND4_V1_CAP_VERSION => Ok(((b - 1.0).abs() > s, Vec::new())),
        DEFAULT_DIRECTION_GATE_CAP_VERSION => match side {
            DirectionSide::Inflation => Ok((
                (b - 1.0) > 2.0 * s,
                vec![THEOREM_CAPPED_INHULL_INFLATION.to_string()],
            )),
            DirectionSide::Deflation => Ok((
                (1.0 - b) > 3.0 * s && b >= 0.5,
                vec![THEOREM_CAPPED_INHULL_DEFLATION.to_string()],
            )),
        },
        _ => bail!("unsupported direction-gate cap_version: {cap_version}"),
    }
}

pub(crate) fn direction_gated_correction(
    ratios: &[f64],
    cap_version: &str,
    min_members: usize,
) -> Result<DirectionGatedCell> {
    validate_direction_gate_cap_version(cap_version)?;
    let mut values: Vec<f64> = ratios
        .iter()
        .copied()
        .filter(|ratio| ratio.is_finite())
        .collect();
    let n = values.len();
    if n < min_members {
        return Ok(DirectionGatedCell {
            applied: false,
            b: None,
            s: None,
            n_calibration: n,
            abstain_reason: Some(ABSTAIN_INSUFFICIENT_CALIBRATION.to_string()),
            theorem_refs: Vec::new(),
            cap_version: cap_version.to_string(),
        });
    }
    values.sort_by(f64::total_cmp);
    let b = if n % 2 == 1 {
        values[n / 2]
    } else {
        (values[n / 2 - 1] + values[n / 2]) / 2.0
    };
    let s = values[n - 1] - values[0];
    let side = if values.iter().all(|&ratio| ratio > 1.0) {
        DirectionSide::Inflation
    } else if values.iter().all(|&ratio| ratio < 1.0) {
        DirectionSide::Deflation
    } else {
        return Ok(DirectionGatedCell {
            applied: false,
            b: Some(b),
            s: Some(s),
            n_calibration: n,
            abstain_reason: Some(ABSTAIN_DIRECTION.to_string()),
            theorem_refs: direction_abstain_refs(b),
            cap_version: cap_version.to_string(),
        });
    };
    let (licensed, cap_refs) = check_direction_gate_cap(cap_version, side, b, s)?;
    if !licensed {
        return Ok(DirectionGatedCell {
            applied: false,
            b: Some(b),
            s: Some(s),
            n_calibration: n,
            abstain_reason: Some(ABSTAIN_THEOREM_CAP.to_string()),
            theorem_refs: cap_refs,
            cap_version: cap_version.to_string(),
        });
    }
    Ok(DirectionGatedCell {
        applied: true,
        b: Some(b),
        s: Some(s),
        n_calibration: n,
        abstain_reason: None,
        theorem_refs: Vec::new(),
        cap_version: cap_version.to_string(),
    })
}

fn prediction_class_label(prediction: &Value) -> String {
    for key in ["class", "group"] {
        if let Some(raw) = prediction.get(key).and_then(Value::as_str) {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    DEFAULT_DIRECTION_GATE_CLASS_LABEL.to_string()
}

fn default_gated_field_for_row(row_id: &str) -> Option<&'static str> {
    match row_id {
        "energy_volume" => Some("energy_ev_per_atom"),
        "relaxation_stability" => Some("relaxed_energy_ev_per_atom"),
        "stress" | "elastic_constants" => Some("stress_gpa"),
        "forces" => Some("forces_ev_per_angstrom"),
        _ => None,
    }
}

fn normalize_gated_field_name(raw: &str, row_id: &str, prediction: &Value) -> String {
    if prediction.get(raw).is_some() {
        return raw.to_string();
    }
    match raw {
        "energy" => default_gated_field_for_row(row_id)
            .filter(|field| field.contains("energy"))
            .unwrap_or("energy_ev_per_atom")
            .to_string(),
        "relaxed_energy" => "relaxed_energy_ev_per_atom".to_string(),
        "stress" => "stress_gpa".to_string(),
        "force" | "forces" => "forces_ev_per_angstrom".to_string(),
        _ => raw.to_string(),
    }
}

fn is_known_gated_field_name(name: &str, prediction: &Value) -> bool {
    prediction.get(name).is_some()
        || matches!(
            name,
            "energy_ev_per_atom"
                | "relaxed_energy_ev_per_atom"
                | "stress_gpa"
                | "forces_ev_per_angstrom"
                | "energy"
                | "relaxed_energy"
                | "stress"
                | "force"
                | "forces"
        )
}

fn is_direction_gate_cell_value(value: &Value) -> bool {
    match value {
        Value::Array(_) => true,
        Value::Object(map) => {
            map.get("applied").is_some_and(Value::is_boolean)
                || map
                    .get("b")
                    .is_some_and(|item| item.is_number() || item.is_null())
                || map.get("n_calibration").is_some_and(Value::is_number)
                || map
                    .get("abstain_reason")
                    .is_some_and(|item| item.is_string() || item.is_null())
                || map.get("ratios").is_some_and(Value::is_array)
                || map.get("calibration_ratios").is_some_and(Value::is_array)
        }
        _ => false,
    }
}

fn parse_direction_gate_min_members(value: Option<&Value>, default_value: usize) -> Result<usize> {
    let Some(value) = value else {
        return Ok(default_value);
    };
    let parsed = value
        .as_u64()
        .context("direction gate min_members must be a positive integer")?
        as usize;
    if parsed == 0 {
        bail!("direction gate min_members must be at least 1");
    }
    Ok(parsed)
}

fn parse_direction_gate_ratios(items: &[Value]) -> Result<Vec<f64>> {
    let mut ratios = Vec::with_capacity(items.len());
    for item in items {
        match item {
            Value::Null => {}
            Value::Number(number) => {
                if let Some(value) = number.as_f64().filter(|val| val.is_finite()) {
                    ratios.push(value);
                }
            }
            Value::String(text) => {
                let parsed: f64 = text
                    .parse()
                    .with_context(|| format!("invalid direction gate ratio: {text}"))?;
                if parsed.is_finite() {
                    ratios.push(parsed);
                }
            }
            _ => bail!("direction gate ratio entries must be numbers"),
        }
    }
    Ok(ratios)
}

fn parse_and_verify_direction_gate_cell(
    cell_value: &Value,
    default_cap_version: &str,
    default_min_members: usize,
) -> Result<DirectionGatedCell> {
    if let Value::Array(items) = cell_value {
        let ratios = parse_direction_gate_ratios(items)?;
        return direction_gated_correction(&ratios, default_cap_version, default_min_members);
    }
    let map = cell_value
        .as_object()
        .context("direction gate cell must be a JSON object or ratio array")?;
    let cap_version = map
        .get("cap_version")
        .and_then(Value::as_str)
        .unwrap_or(default_cap_version);
    validate_direction_gate_cap_version(cap_version)?;
    let min_members =
        parse_direction_gate_min_members(map.get("min_members"), default_min_members)?;

    if let Some(ratios_val) = map.get("ratios").or_else(|| map.get("calibration_ratios")) {
        let items = ratios_val
            .as_array()
            .context("direction gate cell 'ratios' must be a JSON array")?;
        let ratios = parse_direction_gate_ratios(items)?;
        return direction_gated_correction(&ratios, cap_version, min_members);
    }

    let raw_applied = map.get("applied").and_then(Value::as_bool).unwrap_or(false);
    let raw_b = match map.get("b") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_f64()
                .filter(|val| val.is_finite())
                .context("direction gate cell 'b' must be a finite number or null")?,
        ),
    };
    let raw_s = match map.get("s") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_f64()
                .filter(|val| val.is_finite() && *val >= 0.0)
                .context("direction gate cell 's' must be a non-negative finite number or null")?,
        ),
    };
    let n_calibration = match map.get("n_calibration") {
        None => 0usize,
        Some(value) => value
            .as_u64()
            .context("direction gate cell 'n_calibration' must be a non-negative integer")?
            as usize,
    };
    let raw_abstain = match map.get("abstain_reason") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_str()
                .context("direction gate cell 'abstain_reason' must be a string or null")?
                .to_string(),
        ),
    };
    let mut theorem_refs = match map.get("theorem_refs") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| {
                item.as_str()
                    .map(str::to_owned)
                    .context("direction gate 'theorem_refs' entries must be strings")
            })
            .collect::<Result<Vec<_>>>()?,
        Some(_) => bail!("direction gate cell 'theorem_refs' must be a JSON array"),
    };

    if n_calibration < min_members {
        return Ok(DirectionGatedCell {
            applied: false,
            b: None,
            s: None,
            n_calibration,
            abstain_reason: Some(ABSTAIN_INSUFFICIENT_CALIBRATION.to_string()),
            theorem_refs: Vec::new(),
            cap_version: cap_version.to_string(),
        });
    }

    if !raw_applied {
        if theorem_refs.is_empty() {
            if let Some(b_val) = raw_b {
                match raw_abstain.as_deref() {
                    Some(ABSTAIN_DIRECTION) => {
                        theorem_refs = direction_abstain_refs(b_val);
                    }
                    Some(ABSTAIN_THEOREM_CAP)
                        if cap_version == DEFAULT_DIRECTION_GATE_CAP_VERSION =>
                    {
                        if b_val > 1.0 {
                            theorem_refs.push(THEOREM_CAPPED_INHULL_INFLATION.to_string());
                        } else if b_val < 1.0 {
                            theorem_refs.push(THEOREM_CAPPED_INHULL_DEFLATION.to_string());
                        }
                    }
                    _ => {}
                }
            }
        }
        return Ok(DirectionGatedCell {
            applied: false,
            b: raw_b,
            s: raw_s,
            n_calibration,
            abstain_reason: raw_abstain,
            theorem_refs,
            cap_version: cap_version.to_string(),
        });
    }

    // Fail-closed re-verification of pre-computed applied cells: a cell
    // claiming applied=true must still satisfy the strict one-sided median
    // and selected cap_version theorem cap.
    let Some(b_val) = raw_b else {
        return Ok(DirectionGatedCell {
            applied: false,
            b: None,
            s: raw_s,
            n_calibration,
            abstain_reason: raw_abstain,
            theorem_refs,
            cap_version: cap_version.to_string(),
        });
    };
    if b_val == 0.0 {
        return Ok(DirectionGatedCell {
            applied: false,
            b: Some(0.0),
            s: raw_s,
            n_calibration,
            abstain_reason: raw_abstain,
            theorem_refs,
            cap_version: cap_version.to_string(),
        });
    }
    if (b_val - 1.0).abs() == 0.0 {
        return Ok(DirectionGatedCell {
            applied: false,
            b: Some(b_val),
            s: raw_s,
            n_calibration,
            abstain_reason: Some(ABSTAIN_DIRECTION.to_string()),
            theorem_refs: direction_abstain_refs(b_val),
            cap_version: cap_version.to_string(),
        });
    }
    let Some(s_val) = raw_s else {
        let fallback_refs = if cap_version == DEFAULT_DIRECTION_GATE_CAP_VERSION {
            if b_val > 1.0 {
                vec![THEOREM_CAPPED_INHULL_INFLATION.to_string()]
            } else {
                vec![THEOREM_CAPPED_INHULL_DEFLATION.to_string()]
            }
        } else {
            Vec::new()
        };
        return Ok(DirectionGatedCell {
            applied: false,
            b: Some(b_val),
            s: None,
            n_calibration,
            abstain_reason: Some(ABSTAIN_THEOREM_CAP.to_string()),
            theorem_refs: fallback_refs,
            cap_version: cap_version.to_string(),
        });
    };
    let side = if b_val > 1.0 {
        DirectionSide::Inflation
    } else {
        DirectionSide::Deflation
    };
    let (licensed, cap_refs) = check_direction_gate_cap(cap_version, side, b_val, s_val)?;
    if !licensed {
        return Ok(DirectionGatedCell {
            applied: false,
            b: Some(b_val),
            s: Some(s_val),
            n_calibration,
            abstain_reason: Some(ABSTAIN_THEOREM_CAP.to_string()),
            theorem_refs: cap_refs,
            cap_version: cap_version.to_string(),
        });
    }

    Ok(DirectionGatedCell {
        applied: true,
        b: Some(b_val),
        s: Some(s_val),
        n_calibration,
        abstain_reason: None,
        theorem_refs: Vec::new(),
        cap_version: cap_version.to_string(),
    })
}

fn parse_direction_gate_cells(
    request: &PolicyRequest,
    gate_obj: &Map<String, Value>,
    prediction: &Value,
    block_cap_version: &str,
    block_min_members: usize,
) -> Result<BTreeMap<String, BTreeMap<String, DirectionGatedCell>>> {
    let mut out: BTreeMap<String, BTreeMap<String, DirectionGatedCell>> = BTreeMap::new();

    let Some(cells_value) = gate_obj.get("cells") else {
        if is_direction_gate_cell_value(&Value::Object(gate_obj.clone())) {
            let field = gate_obj
                .get("field")
                .and_then(Value::as_str)
                .map(|raw| normalize_gated_field_name(raw, &request.row_id, prediction))
                .or_else(|| default_gated_field_for_row(&request.row_id).map(str::to_owned))
                .context("direction gate single-cell block requires 'field' or a known row_id")?;
            let class_label = gate_obj
                .get("class")
                .or_else(|| gate_obj.get("class_label"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|label| !label.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| prediction_class_label(prediction));
            let cell = parse_and_verify_direction_gate_cell(
                &Value::Object(gate_obj.clone()),
                block_cap_version,
                block_min_members,
            )?;
            out.entry(field).or_default().insert(class_label, cell);
        }
        return Ok(out);
    };

    let cells_map = cells_value
        .as_object()
        .context("direction_gated_correction_v1 'cells' must be a JSON object")?;

    for (outer_key, outer_val) in cells_map {
        if is_direction_gate_cell_value(outer_val) {
            let (field, class_label) =
                if let Some((raw_field, raw_label)) = outer_key.split_once(':') {
                    let normalized_field =
                        normalize_gated_field_name(raw_field.trim(), &request.row_id, prediction);
                    let label = if raw_label.trim().is_empty() {
                        DEFAULT_DIRECTION_GATE_CLASS_LABEL.to_string()
                    } else {
                        raw_label.trim().to_string()
                    };
                    (normalized_field, label)
                } else if is_known_gated_field_name(outer_key, prediction) {
                    (
                        normalize_gated_field_name(outer_key, &request.row_id, prediction),
                        DEFAULT_DIRECTION_GATE_CLASS_LABEL.to_string(),
                    )
                } else {
                    let field = default_gated_field_for_row(&request.row_id)
                        .unwrap_or(outer_key.as_str())
                        .to_string();
                    (field, outer_key.trim().to_string())
                };
            let cell = parse_and_verify_direction_gate_cell(
                outer_val,
                block_cap_version,
                block_min_members,
            )?;
            out.entry(field).or_default().insert(class_label, cell);
        } else {
            let by_class = outer_val.as_object().with_context(|| {
                format!("direction gate cells[{outer_key}] must be a class map or cell object")
            })?;
            let field = normalize_gated_field_name(outer_key, &request.row_id, prediction);
            let field_entry = out.entry(field).or_default();
            for (class_label, cell_val) in by_class {
                let cell = parse_and_verify_direction_gate_cell(
                    cell_val,
                    block_cap_version,
                    block_min_members,
                )?;
                field_entry.insert(class_label.trim().to_string(), cell);
            }
        }
    }

    Ok(out)
}

fn apply_direction_gated_correction(
    request: &PolicyRequest,
    gate_value: &Value,
    corrected: &mut Value,
    actions: &mut Vec<PolicyAction>,
    applied: &mut Map<String, Value>,
) -> Result<()> {
    let gate_obj = gate_value
        .as_object()
        .context("direction_gated_correction_v1 must be a JSON object")?;
    if let Some(schema) = gate_obj.get("schema").and_then(Value::as_str) {
        if !matches!(
            schema,
            "lupine.distill.direction_gate.v1" | "lupine.distill.direction_gated_correction.v1"
        ) {
            bail!("unsupported direction gate schema: {schema}");
        }
    }
    let block_cap_version = gate_obj
        .get("cap_version")
        .and_then(Value::as_str)
        .unwrap_or(DEFAULT_DIRECTION_GATE_CAP_VERSION);
    validate_direction_gate_cap_version(block_cap_version)?;
    let block_min_members = parse_direction_gate_min_members(
        gate_obj.get("min_members"),
        MIN_DIRECTION_GATE_CALIBRATION_MEMBERS,
    )?;

    let cells = parse_direction_gate_cells(
        request,
        gate_obj,
        corrected,
        block_cap_version,
        block_min_members,
    )?;
    let label = prediction_class_label(corrected);
    let mut applied_fields = Map::new();

    for (correction_field, field_cells) in &cells {
        let Some(current_value) = corrected.get(correction_field).cloned() else {
            continue;
        };
        if current_value.is_null() {
            continue;
        }
        let empty_cell;
        let cell = if let Some(existing) = field_cells.get(&label) {
            existing
        } else {
            empty_cell = direction_gated_correction(&[], block_cap_version, block_min_members)?;
            &empty_cell
        };
        if cell.applied {
            if let Some(b_val) = cell.b.filter(|&b| b.is_finite() && b != 0.0) {
                if let Some(scaled_value) = divide_same_shape(&current_value, b_val) {
                    set_field(corrected, correction_field, scaled_value)?;
                    applied_fields.insert(
                        correction_field.clone(),
                        json!({
                            "applied": true,
                            "class": label,
                            "b": b_val,
                            "s": cell.s,
                            "n_calibration": cell.n_calibration,
                            "cap_version": cell.cap_version,
                        }),
                    );
                    actions.push(PolicyAction::direction_gate_scale_correct(
                        correction_field,
                        &label,
                        cell,
                    ));
                    continue;
                }
            }
        }
        actions.push(PolicyAction::direction_gate_skip_correction(
            correction_field,
            &label,
            cell,
        ));
    }

    if !applied_fields.is_empty() {
        applied.insert(
            "direction_gated_correction_v1".to_string(),
            json!({
                "schema": "lupine.distill.direction_gate.v1",
                "cap_version": block_cap_version,
                "fields": applied_fields,
            }),
        );
    }

    Ok(())
}

fn add_force_bias(value: &Value, delta: &Value) -> Option<Value> {
    if let Some(corrected) = add_same_shape(value, delta) {
        return Some(corrected);
    }
    let bias = vector3(delta)?;
    let Value::Array(vectors) = value else {
        return None;
    };
    let mut out = Vec::with_capacity(vectors.len());
    for vector in vectors {
        let current = vector3(vector)?;
        out.push(json!([
            current[0] + bias[0],
            current[1] + bias[1],
            current[2] + bias[2]
        ]));
    }
    Some(Value::Array(out))
}

fn vector3(value: &Value) -> Option<[f64; 3]> {
    let Value::Array(items) = value else {
        return None;
    };
    if items.len() != 3 || !items.iter().all(Value::is_number) {
        return None;
    }
    Some([items[0].as_f64()?, items[1].as_f64()?, items[2].as_f64()?])
}

fn decision_id(
    ribbon_version: &str,
    row_id: &str,
    mlip_id: Option<&str>,
    corrected: &Value,
    actions: &[PolicyAction],
    limits: &PolicyLimits,
) -> Result<String> {
    let payload = json!({
        "ribbon_version": ribbon_version,
        "row_id": row_id,
        "mlip_id": mlip_id,
        "corrected_prediction": corrected,
        "actions": actions,
        "policy_limits": limits,
    });
    let bytes = serde_json::to_vec(&payload)?;
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    Ok(format!("sha256:{:x}", hasher.finalize()))
}

fn policy_limits_id(limits: &PolicyLimits) -> Result<String> {
    let bytes = serde_json::to_vec(limits)?;
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let hex = format!("{:x}", hasher.finalize());
    Ok(format!("ribbon-{}", &hex[..16]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(row_id: &str, prediction: Value, correction: Value) -> PolicyRequest {
        PolicyRequest {
            schema: Some("lupine.distill.policy_request.v1".to_string()),
            ribbon_version: Some("hyperribbon-v1".to_string()),
            row_id: row_id.to_string(),
            mlip_id: Some("chgnet".to_string()),
            prediction,
            support: Some(SupportEvidence {
                correction: Some(correction),
                diagnostics: None,
            }),
            context: None,
        }
    }

    fn request_with_diagnostics(
        row_id: &str,
        prediction: Value,
        correction: Value,
        diagnostics: Value,
    ) -> PolicyRequest {
        let mut req = request(row_id, prediction, correction);
        req.support.as_mut().unwrap().diagnostics = Some(diagnostics);
        req
    }

    #[test]
    fn applies_small_energy_bias() {
        let req = request(
            "energy_volume",
            json!({"energy_ev_per_atom": 1.0}),
            json!({"energy_bias_ev_per_atom": -0.1}),
        );
        let decision = decide(&req, DEFAULT_RIBBON_VERSION).unwrap();
        assert_eq!(decision.ribbon_version, "hyperribbon-v1");
        assert_eq!(decision.decision, "accept");
        assert_eq!(
            decision.corrected_prediction["energy_ev_per_atom"],
            json!(0.9)
        );
        assert!(decision
            .actions
            .iter()
            .any(|action| action.action == "delta_correct"));
    }

    #[test]
    fn first_shell_domain_refusal_blocks_correction() {
        let mut req = request(
            "energy_volume",
            json!({
                "energy_ev_per_atom": 1.0,
                "first_shell_coordinations": [8, 3, 8]
            }),
            json!({"energy_bias_ev_per_atom": -0.1}),
        );
        req.context = Some(json!({"first_shell_coordinations": [8, 3, 8]}));

        let decision = decide(&req, DEFAULT_RIBBON_VERSION).unwrap();
        let actions = serde_json::to_value(&decision.actions).unwrap();

        assert_eq!(
            decision.corrected_prediction["energy_ev_per_atom"],
            json!(1.0)
        );
        assert!(actions.as_array().unwrap().iter().any(|action| {
            action["action"] == "skip_correction"
                && action["kind"] == "field_domain"
                && action["theorem_ref"]
                    == "OpenDistillationFactory.Materials.Theory.SorptionStability.\
FieldDomain.refusal_has_witness"
        }));
    }

    #[test]
    fn non_admit_runtime_contract_certificate_blocks_correction() {
        use crate::policy::{
            certify_runtime_contract, ArtifactId, DescriptorId, FixedEnvelope, FixedMeasurement,
            MolecularContext, NumericContract, RoundingConvention, RuntimePolicy, ScopeIdentity,
        };

        let artifact = |name: &str| ArtifactId {
            name: name.to_owned(),
            version: "1".to_owned(),
            digest: format!("sha256:{name}"),
        };
        let scope = ScopeIdentity {
            model: artifact("model"),
            reference: artifact("reference"),
            observable: "total-energy".to_owned(),
            context: MolecularContext {
                species: vec!["Ni".to_owned()],
                charge: 0,
                spin_convention: "nonmagnetic".to_owned(),
                boundary_conditions: "periodic".to_owned(),
            },
            descriptor: DescriptorId {
                artifact: artifact("descriptor"),
                metric_convention: "discrete-v1".to_owned(),
            },
            units: "eV".to_owned(),
            numeric_semantics: "exact-fixed-point-v1".to_owned(),
        };
        let numeric = NumericContract {
            schema_version: 1,
            scale: 1000,
            units: "eV".to_owned(),
            semantics: "exact-fixed-point-v1".to_owned(),
            rounding: RoundingConvention::Outward,
        };
        let certificate = certify_runtime_contract(
            RuntimePolicy {
                scope: scope.clone(),
                numeric: numeric.clone(),
                tolerance: 5,
            },
            FixedMeasurement {
                scope,
                numeric,
                envelope: FixedEnvelope {
                    lower: 100,
                    upper: 110,
                },
            },
        );
        let mut req = request(
            "energy_volume",
            json!({"energy_ev_per_atom": 1.0}),
            json!({"energy_bias_ev_per_atom": -0.1}),
        );
        req.context = Some(json!({"runtime_contract_certificate": certificate}));

        let decision = decide(&req, DEFAULT_RIBBON_VERSION).unwrap();

        assert_eq!(
            decision.corrected_prediction["energy_ev_per_atom"],
            json!(1.0)
        );
        assert!(decision.actions.iter().any(|action| {
            action.action == "skip_correction" && action.reason == "runtime_contract_not_authorized"
        }));
    }

    #[test]
    fn blocks_large_energy_bias_without_refusing_raw_prediction() {
        let req = request(
            "energy_volume",
            json!({"energy_ev_per_atom": 1.0}),
            json!({"energy_bias_ev_per_atom": -1.4}),
        );
        let decision = decide(&req, DEFAULT_RIBBON_VERSION).unwrap();
        assert_eq!(decision.decision, "accept");
        assert_eq!(
            decision.corrected_prediction["energy_ev_per_atom"],
            json!(1.0)
        );
        assert!(decision.applied_corrections.is_empty());
        assert!(decision
            .actions
            .iter()
            .any(|action| action.action == "delta_correct_blocked"));
    }

    #[test]
    fn selected_policy_limits_can_open_energy_gate() {
        let req = request(
            "energy_volume",
            json!({"energy_ev_per_atom": 1.0}),
            json!({"energy_bias_ev_per_atom": -0.65}),
        );
        let default_decision = decide(&req, DEFAULT_RIBBON_VERSION).unwrap();
        assert_eq!(
            default_decision.corrected_prediction["energy_ev_per_atom"],
            json!(1.0)
        );

        let mut limits = PolicyLimits::default();
        limits.max_energy_bias_ev_per_atom = 0.75;
        let selected_decision = decide_with_limits(&req, DEFAULT_RIBBON_VERSION, &limits).unwrap();
        assert_eq!(
            selected_decision.corrected_prediction["energy_ev_per_atom"],
            json!(0.35)
        );
        assert_eq!(
            selected_decision.theorem_hooks["policy_limits_id"],
            json!(policy_limits_id(&limits).unwrap())
        );
    }

    #[test]
    fn zero_point_gate_opens_large_energy_bias_only_with_material_support() {
        let req = request_with_diagnostics(
            "energy_volume",
            json!({"energy_ev_per_atom": 1.0}),
            json!({"energy_bias_ev_per_atom": -1.2}),
            json!({
                "applicability_gate": "passed",
                "support_eval_distance_proxy": 0.0,
                "eval_material_roots": ["ni-fcc"],
                "support_material_roots": ["ni-fcc"],
                "energy_support_mae_before": 1.2,
                "energy_support_mae_after": 0.01
            }),
        );
        let mut limits = PolicyLimits::default();
        limits.max_energy_zero_point_shift_ev_per_atom = 1.5;
        limits.require_material_root_overlap = true;

        let decision = decide_with_limits(&req, DEFAULT_RIBBON_VERSION, &limits).unwrap();

        assert_eq!(
            decision.corrected_prediction["energy_ev_per_atom"],
            json!(-0.19999999999999996)
        );
        assert!(decision
            .actions
            .iter()
            .any(|action| action.action == "delta_correct"));
    }

    #[test]
    fn zero_point_gate_still_blocks_cross_material_large_energy_bias() {
        let req = request_with_diagnostics(
            "energy_volume",
            json!({"energy_ev_per_atom": 1.0}),
            json!({"energy_bias_ev_per_atom": -1.2}),
            json!({
                "applicability_gate": "passed",
                "support_eval_distance_proxy": 0.0,
                "eval_material_roots": ["ni-fcc"],
                "support_material_roots": ["al"],
                "energy_support_mae_before": 1.2,
                "energy_support_mae_after": 0.01
            }),
        );
        let mut limits = PolicyLimits::default();
        limits.max_energy_zero_point_shift_ev_per_atom = 1.5;
        limits.require_material_root_overlap = true;

        let decision = decide_with_limits(&req, DEFAULT_RIBBON_VERSION, &limits).unwrap();

        assert_eq!(
            decision.corrected_prediction["energy_ev_per_atom"],
            json!(1.0)
        );
        assert!(decision.actions.iter().any(|action| {
            action.action == "delta_correct_blocked"
                && action.reason == "blocked_no_material_root_overlap"
        }));
    }

    #[test]
    fn row_policy_overrides_disable_correction_only_for_target_row() {
        let elastic_req = request(
            "elastic_constants",
            json!({"stress_gpa": [1.0, 2.0]}),
            json!({"stress_bias_gpa": [0.2, -0.2]}),
        );
        let stress_req = request(
            "stress",
            json!({"stress_gpa": [1.0, 2.0]}),
            json!({"stress_bias_gpa": [0.2, -0.2]}),
        );
        let mut limits = PolicyLimits::default();
        limits.row_policy_overrides.insert(
            "elastic_constants".to_string(),
            PolicyLimitOverride {
                stress_correction_scale: Some(0.0),
                ..PolicyLimitOverride::default()
            },
        );

        let elastic_decision =
            decide_with_limits(&elastic_req, DEFAULT_RIBBON_VERSION, &limits).unwrap();
        let stress_decision =
            decide_with_limits(&stress_req, DEFAULT_RIBBON_VERSION, &limits).unwrap();

        assert_eq!(
            elastic_decision.corrected_prediction["stress_gpa"],
            json!([1.0, 2.0])
        );
        assert_eq!(
            stress_decision.corrected_prediction["stress_gpa"],
            json!([1.2, 1.8])
        );
        assert!(elastic_decision.actions.iter().any(|action| {
            action.action == "delta_correct_blocked"
                && action.reason == "blocked_zero_correction_scale"
        }));
        assert_eq!(
            elastic_decision.theorem_hooks["base_policy_limits_id"],
            json!(policy_limits_id(&limits).unwrap())
        );
        assert_ne!(
            elastic_decision.theorem_hooks["policy_limits_id"],
            stress_decision.theorem_hooks["policy_limits_id"]
        );
    }

    #[test]
    fn refuses_force_explosion() {
        let req = request(
            "forces",
            json!({"forces_ev_per_angstrom": [[201.0, 0.0, 0.0]]}),
            json!({}),
        );
        let decision = decide(&req, DEFAULT_RIBBON_VERSION).unwrap();
        assert_eq!(decision.decision, "refuse");
        assert!(decision.refused);
    }

    #[test]
    fn preserves_force_shape_when_applying_bias() {
        let req = request(
            "forces",
            json!({"forces_ev_per_angstrom": [[1.0, 2.0, 3.0]]}),
            json!({"force_bias_ev_per_angstrom": [[0.1, -0.1, 0.0]]}),
        );
        let decision = decide(&req, DEFAULT_RIBBON_VERSION).unwrap();
        assert_eq!(
            decision.corrected_prediction["forces_ev_per_angstrom"],
            json!([[1.1, 1.9, 3.0]])
        );
    }

    #[test]
    fn broadcasts_vector_force_bias_to_all_atoms() {
        let req = request(
            "forces",
            json!({"forces_ev_per_angstrom": [[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]]}),
            json!({"force_bias_ev_per_angstrom": [0.1, -0.1, 0.0]}),
        );
        let decision = decide(&req, DEFAULT_RIBBON_VERSION).unwrap();
        assert_eq!(
            decision.corrected_prediction["forces_ev_per_angstrom"],
            json!([[1.1, 1.9, 3.0], [4.1, 4.9, 6.0]])
        );
        assert!(decision
            .actions
            .iter()
            .any(|action| action.action == "delta_correct"));
    }

    #[test]
    fn applies_ribbon_residual_correction_from_feature_model() {
        let req = request(
            "stress",
            json!({"energy_ev_per_atom": 2.0, "stress_gpa": [1.0, 2.0]}),
            json!({
                "ribbon_residual_correction_v1": {
                    "schema": "lupine.distill.ribbon_residual_correction.v1",
                    "field": "stress_gpa",
                    "feature_names": ["scalar:energy_ev_per_atom"],
                    "feature_mean": [1.0],
                    "feature_scale": [1.0],
                    "intercept": [0.1, -0.1],
                    "coefficients": [[0.2], [-0.2]],
                    "support_lift_fraction": 0.5,
                    "support_eval_distance_proxy": 0.0,
                    "matrix_rank": 1,
                    "sample_count": 4,
                    "participation_ratio": 1.0
                }
            }),
        );

        let decision = decide(&req, DEFAULT_RIBBON_VERSION).unwrap();

        assert_eq!(
            decision.corrected_prediction["stress_gpa"],
            json!([1.3, 1.7])
        );
        assert!(decision
            .applied_corrections
            .get("ribbon_residual_correction_v1")
            .is_some());
    }

    #[test]
    fn applies_projected_ribbon_from_orthogonal_complement_when_spectral() {
        let mut req = request(
            "energy_volume",
            json!({"energy_ev_per_atom": 1.0, "x": 10.0, "y": 2.0}),
            json!({
                "ribbon_projected_residual_correction_v1": {
                    "schema": "lupine.distill.ribbon_projected_residual_correction.v1",
                    "field": "energy_ev_per_atom",
                    "feature_names": ["x", "y"],
                    "feature_mean": [0.0, 0.0],
                    "feature_scale": [1.0, 1.0],
                    "intercept": [0.0],
                    "coefficients": [[0.0, 0.2]],
                    "stiff_axis_basis": [[1.0, 0.0]],
                    "complement_basis": [[0.0, 1.0]],
                    "projected_support_lift_fraction": 0.5,
                    "complement_residual_fraction": 1.0,
                    "stiff_axis_drift_fraction": 0.0,
                    "projection_distance_proxy": 0.0
                }
            }),
        );
        req.ribbon_version = Some("hyperribbon-mptrj-spectral-v4".to_string());

        let decision = decide(&req, "fallback").unwrap();

        assert_eq!(
            decision.corrected_prediction["energy_ev_per_atom"]
                .as_f64()
                .unwrap(),
            1.4
        );
        assert!(decision
            .applied_corrections
            .contains_key("ribbon_projected_residual_correction_v1"));
        assert_eq!(decision.actions[0].action, "delta_correct");
    }

    #[test]
    fn projected_ribbon_blocks_when_stiff_axis_signal_dominates() {
        let mut req = request(
            "energy_volume",
            json!({"energy_ev_per_atom": 1.0, "x": 10.0, "y": 2.0}),
            json!({
                "ribbon_projected_residual_correction_v1": {
                    "schema": "lupine.distill.ribbon_projected_residual_correction.v1",
                    "field": "energy_ev_per_atom",
                    "feature_names": ["x", "y"],
                    "feature_mean": [0.0, 0.0],
                    "feature_scale": [1.0, 1.0],
                    "intercept": [0.0],
                    "coefficients": [[0.2, 0.01]],
                    "stiff_axis_basis": [[1.0, 0.0]],
                    "complement_basis": [[0.0, 1.0]],
                    "projected_support_lift_fraction": 0.5,
                    "complement_residual_fraction": 1.0,
                    "stiff_axis_drift_fraction": 0.0,
                    "projection_distance_proxy": 0.0
                }
            }),
        );
        req.ribbon_version = Some("hyperribbon-mptrj-spectral-v4".to_string());

        let decision = decide(&req, "fallback").unwrap();

        assert_eq!(
            decision.corrected_prediction["energy_ev_per_atom"]
                .as_f64()
                .unwrap(),
            1.0
        );
        assert!(decision.actions.iter().any(|action| {
            action.action == "delta_correct_blocked" && action.reason == "blocked_stiff_axis_signal"
        }));
    }

    #[test]
    fn projected_ribbon_is_ignored_for_legacy_ribbon_versions() {
        let req = request(
            "energy_volume",
            json!({"energy_ev_per_atom": 1.0, "x": 10.0, "y": 2.0}),
            json!({
                "ribbon_projected_residual_correction_v1": {
                    "schema": "lupine.distill.ribbon_projected_residual_correction.v1",
                    "field": "energy_ev_per_atom",
                    "feature_names": ["x", "y"],
                    "feature_mean": [0.0, 0.0],
                    "feature_scale": [1.0, 1.0],
                    "intercept": [0.0],
                    "coefficients": [[0.0, 0.2]],
                    "stiff_axis_basis": [[1.0, 0.0]],
                    "complement_basis": [[0.0, 1.0]],
                    "projected_support_lift_fraction": 0.5,
                    "complement_residual_fraction": 1.0
                },
                "ribbon_residual_correction_v1": {
                    "schema": "lupine.distill.ribbon_residual_correction.v1",
                    "field": "energy_ev_per_atom",
                    "feature_names": ["x"],
                    "feature_mean": [0.0],
                    "feature_scale": [1.0],
                    "intercept": [0.0],
                    "coefficients": [[0.01]],
                    "support_lift_fraction": 0.5
                }
            }),
        );

        let decision = decide(&req, "fallback").unwrap();

        assert_eq!(
            decision.corrected_prediction["energy_ev_per_atom"]
                .as_f64()
                .unwrap(),
            1.1
        );
        assert!(decision
            .applied_corrections
            .contains_key("ribbon_residual_correction_v1"));
        assert!(!decision
            .applied_corrections
            .contains_key("ribbon_projected_residual_correction_v1"));
    }

    #[test]
    fn applies_signed_ribbon_orientation_scale() {
        let req = request(
            "energy_volume",
            json!({"energy_ev_per_atom": 2.0}),
            json!({
                "ribbon_residual_correction_v1": {
                    "schema": "lupine.distill.ribbon_residual_correction.v1",
                    "field": "energy_ev_per_atom",
                    "feature_names": ["scalar:energy_ev_per_atom"],
                    "feature_mean": [1.0],
                    "feature_scale": [1.0],
                    "intercept": [0.1],
                    "coefficients": [[0.2]],
                    "support_lift_fraction": 0.5,
                    "support_eval_distance_proxy": 0.0,
                    "matrix_rank": 1,
                    "sample_count": 4,
                    "participation_ratio": 1.0
                }
            }),
        );
        let mut limits = PolicyLimits::default();
        limits.energy_correction_scale = -0.5;

        let decision = decide_with_limits(&req, DEFAULT_RIBBON_VERSION, &limits).unwrap();

        assert_eq!(
            decision.corrected_prediction["energy_ev_per_atom"],
            json!(1.85)
        );
        assert_eq!(
            decision.applied_corrections["ribbon_residual_correction_v1"]["scale"],
            json!(-0.5)
        );
    }

    #[test]
    fn zero_point_gate_opens_large_energy_ribbon_with_high_support_lift() {
        let req = request_with_diagnostics(
            "energy_volume",
            json!({"energy_ev_per_atom": 1.0}),
            json!({
                "ribbon_residual_correction_v1": {
                    "schema": "lupine.distill.ribbon_residual_correction.v1",
                    "field": "energy_ev_per_atom",
                    "feature_names": ["scalar:energy_ev_per_atom"],
                    "feature_mean": [1.0],
                    "feature_scale": [1.0],
                    "intercept": [-0.96],
                    "coefficients": [[0.0]],
                    "support_lift_fraction": 0.99,
                    "support_eval_distance_proxy": 0.0,
                    "matrix_rank": 1,
                    "sample_count": 8,
                    "participation_ratio": 1.0
                }
            }),
            json!({
                "applicability_gate": "passed",
                "support_eval_distance_proxy": 0.0,
                "eval_material_roots": ["ni-fcc"],
                "support_material_roots": ["ni-fcc"]
            }),
        );
        let mut limits = PolicyLimits::default();
        limits.max_energy_zero_point_shift_ev_per_atom = 1.5;
        limits.require_material_root_overlap = true;

        let decision = decide_with_limits(&req, DEFAULT_RIBBON_VERSION, &limits).unwrap();

        assert_eq!(
            decision.corrected_prediction["energy_ev_per_atom"],
            json!(0.040000000000000036)
        );
        assert_eq!(
            decision.applied_corrections["ribbon_residual_correction_v1"]["correction_mode"],
            json!("material_family_zero_point")
        );
    }

    #[test]
    fn blocks_ribbon_residual_correction_without_support_lift() {
        let req = request(
            "stress",
            json!({"energy_ev_per_atom": 2.0, "stress_gpa": [1.0, 2.0]}),
            json!({
                "ribbon_residual_correction_v1": {
                    "schema": "lupine.distill.ribbon_residual_correction.v1",
                    "field": "stress_gpa",
                    "feature_names": ["scalar:energy_ev_per_atom"],
                    "feature_mean": [1.0],
                    "feature_scale": [1.0],
                    "intercept": [0.1, -0.1],
                    "coefficients": [[0.2], [-0.2]],
                    "support_lift_fraction": 0.0,
                    "support_eval_distance_proxy": 0.0
                }
            }),
        );

        let decision = decide(&req, DEFAULT_RIBBON_VERSION).unwrap();

        assert_eq!(
            decision.corrected_prediction["stress_gpa"],
            json!([1.0, 2.0])
        );
        assert!(decision.actions.iter().any(|action| {
            action.action == "delta_correct_blocked"
                && action.reason == "blocked_nonpositive_support_lift"
        }));
    }

    #[test]
    fn blocks_ribbon_residual_correction_outside_feature_domain() {
        let mut req = request(
            "stress",
            json!({"energy_ev_per_atom": 2.0, "stress_gpa": [1.0, 2.0]}),
            json!({
                "ribbon_residual_correction_v1": {
                    "schema": "lupine.distill.ribbon_residual_correction.v1",
                    "field": "stress_gpa",
                    "feature_names": ["scalar:energy_ev_per_atom"],
                    "feature_mean": [1.0],
                    "feature_scale": [1.0],
                    "intercept": [0.1, -0.1],
                    "coefficients": [[0.2], [-0.2]],
                    "support_lift_fraction": 0.5,
                    "support_eval_distance_proxy": 0.0
                }
            }),
        );
        req.context = Some(json!({"ribbon_feature_distance_proxy": 1.5}));
        let mut limits = PolicyLimits::default();
        limits.max_ribbon_feature_distance_proxy = 1.0;

        let decision = decide_with_limits(&req, DEFAULT_RIBBON_VERSION, &limits).unwrap();

        assert_eq!(
            decision.corrected_prediction["stress_gpa"],
            json!([1.0, 2.0])
        );
        assert!(decision.actions.iter().any(|action| {
            action.action == "delta_correct_blocked"
                && action.reason == "blocked_ribbon_feature_distance"
        }));
    }

    #[test]
    fn blocks_ribbon_residual_correction_below_support_error_floor() {
        let req = request(
            "energy_volume",
            json!({"energy_ev_per_atom": -5.0}),
            json!({
                "ribbon_residual_correction_v1": {
                    "schema": "lupine.distill.ribbon_residual_correction.v1",
                    "field": "energy_ev_per_atom",
                    "feature_names": ["scalar:energy_ev_per_atom"],
                    "feature_mean": [-5.0],
                    "feature_scale": [1.0],
                    "intercept": [0.02],
                    "coefficients": [[0.01]],
                    "support_lift_fraction": 0.99,
                    "support_error_before": 0.017,
                    "support_eval_distance_proxy": 0.0
                }
            }),
        );
        let mut limits = PolicyLimits::default();
        limits.min_ribbon_support_error_before = 0.05;

        let decision = decide_with_limits(&req, DEFAULT_RIBBON_VERSION, &limits).unwrap();

        assert_eq!(
            decision.corrected_prediction["energy_ev_per_atom"],
            json!(-5.0)
        );
        assert!(decision.actions.iter().any(|action| {
            action.action == "delta_correct_blocked"
                && action.reason == "blocked_ribbon_support_error_floor"
        }));
    }

    #[test]
    fn blocks_ribbon_residual_correction_without_material_root_overlap_when_required() {
        let mut req = request(
            "energy_volume",
            json!({"energy_ev_per_atom": -5.0}),
            json!({
                "ribbon_residual_correction_v1": {
                    "schema": "lupine.distill.ribbon_residual_correction.v1",
                    "field": "energy_ev_per_atom",
                    "feature_names": ["scalar:energy_ev_per_atom"],
                    "feature_mean": [-5.0],
                    "feature_scale": [1.0],
                    "intercept": [-0.1],
                    "coefficients": [[0.2]],
                    "support_lift_fraction": 0.5,
                    "support_eval_distance_proxy": 0.0
                }
            }),
        );
        req.support.as_mut().unwrap().diagnostics = Some(json!({
            "eval_material_roots": ["ni", "ni-fcc"],
            "support_material_roots": ["al-o", "f-li-ni-o"],
            "energy_support_mae_before": 1.0,
            "energy_support_mae_after": 0.2
        }));
        let mut limits = PolicyLimits::default();
        limits.require_material_root_overlap = true;

        let decision = decide_with_limits(&req, DEFAULT_RIBBON_VERSION, &limits).unwrap();

        assert_eq!(
            decision.corrected_prediction["energy_ev_per_atom"],
            json!(-5.0)
        );
        assert!(decision.actions.iter().any(|action| {
            action.action == "delta_correct_blocked"
                && action.reason == "blocked_no_material_root_overlap"
        }));
    }

    #[test]
    fn blocks_zero_support_lift_even_when_limits_are_open() {
        let req = request(
            "stress",
            json!({"energy_ev_per_atom": 2.0, "stress_gpa": [1.0, 2.0]}),
            json!({
                "ribbon_residual_correction_v1": {
                    "schema": "lupine.distill.ribbon_residual_correction.v1",
                    "field": "stress_gpa",
                    "feature_names": ["scalar:energy_ev_per_atom"],
                    "feature_mean": [1.0],
                    "feature_scale": [1.0],
                    "intercept": [0.1, -0.1],
                    "coefficients": [[0.2], [-0.2]],
                    "support_lift_fraction": 0.0,
                    "support_eval_distance_proxy": 0.0
                }
            }),
        );
        let mut limits = PolicyLimits::default();
        limits.min_support_lift_fraction = 0.0;

        let decision = decide_with_limits(&req, DEFAULT_RIBBON_VERSION, &limits).unwrap();

        assert_eq!(
            decision.corrected_prediction["stress_gpa"],
            json!([1.0, 2.0])
        );
        assert!(decision.actions.iter().any(|action| {
            action.action == "delta_correct_blocked"
                && action.reason == "blocked_nonpositive_support_lift"
        }));
    }

    #[test]
    fn tightens_failed_relaxation() {
        let req = request(
            "relaxation_stability",
            json!({"relaxation_converged": false, "forces_ev_per_angstrom": [[1.0, 0.0, 0.0]]}),
            json!({}),
        );
        let decision = decide(&req, DEFAULT_RIBBON_VERSION).unwrap();
        assert_eq!(decision.decision, "tighten");
    }

    #[test]
    fn applies_relaxation_energy_bias() {
        let req = request(
            "relaxation_stability",
            json!({"relaxation_converged": true, "relaxed_energy_ev_per_atom": 1.0}),
            json!({"relaxed_energy_bias_ev_per_atom": -0.1}),
        );
        let decision = decide(&req, DEFAULT_RIBBON_VERSION).unwrap();
        assert_eq!(
            decision.corrected_prediction["relaxed_energy_ev_per_atom"],
            json!(0.9)
        );
        assert!(decision
            .actions
            .iter()
            .any(|action| action.action == "delta_correct"));
    }

    #[test]
    fn direction_gate_round4_v2_caps_and_theorem_refs_match_spec() {
        // Inflation admitted: b = 1.35, s = 0.1 -> b - 1 = 0.35 > 2s = 0.2
        let inflation_ok = direction_gated_correction(&[1.3, 1.4], "round4-v2", 2).unwrap();
        assert!(inflation_ok.applied);
        assert!((inflation_ok.b.unwrap() - 1.35).abs() < 1e-12);
        assert!((inflation_ok.s.unwrap() - 0.1).abs() < 1e-12);
        assert_eq!(inflation_ok.abstain_reason, None);
        assert!(inflation_ok.theorem_refs.is_empty());

        // Inflation wide-spread refused: b = 1.15, s = 0.1 -> 0.15 <= 0.2
        let inflation_cap = direction_gated_correction(&[1.1, 1.2], "round4-v2", 2).unwrap();
        assert!(!inflation_cap.applied);
        assert_eq!(inflation_cap.abstain_reason.as_deref(), Some("theorem_cap"));
        assert_eq!(
            inflation_cap.theorem_refs,
            vec![THEOREM_CAPPED_INHULL_INFLATION.to_string()]
        );

        // Deflation admitted: b = 0.525, s = 0.05 -> 1 - b = 0.475 > 3s = 0.15, b >= 0.5
        let deflation_ok = direction_gated_correction(&[0.5, 0.55], "round4-v2", 2).unwrap();
        assert!(deflation_ok.applied);
        assert!((deflation_ok.b.unwrap() - 0.525).abs() < 1e-12);
        assert_eq!(deflation_ok.abstain_reason, None);
        assert!(deflation_ok.theorem_refs.is_empty());

        // Deflation wide-spread refused: b = 0.75, s = 0.1 -> 0.25 <= 0.3
        let deflation_cap = direction_gated_correction(&[0.7, 0.8], "round4-v2", 2).unwrap();
        assert!(!deflation_cap.applied);
        assert_eq!(deflation_cap.abstain_reason.as_deref(), Some("theorem_cap"));
        assert_eq!(
            deflation_cap.theorem_refs,
            vec![THEOREM_CAPPED_INHULL_DEFLATION.to_string()]
        );

        // Deflation below 0.5 floor refused: b = 0.31 < 0.5
        let deflation_floor = direction_gated_correction(&[0.3, 0.32], "round4-v2", 2).unwrap();
        assert!(!deflation_floor.applied);
        assert_eq!(
            deflation_floor.abstain_reason.as_deref(),
            Some("theorem_cap")
        );
        assert_eq!(
            deflation_floor.theorem_refs,
            vec![THEOREM_CAPPED_INHULL_DEFLATION.to_string()]
        );

        // Mixed-sign refused: theorem refs follow sign of median b
        let mixed_hi = direction_gated_correction(&[1.2, 0.9], "round4-v2", 2).unwrap();
        assert!(!mixed_hi.applied);
        assert_eq!(mixed_hi.abstain_reason.as_deref(), Some("direction"));
        assert_eq!(
            mixed_hi.theorem_refs,
            vec![THEOREM_WRONG_DIRECTION_INFLATION.to_string()]
        );

        let mixed_lo = direction_gated_correction(&[0.8, 1.05], "round4-v2", 2).unwrap();
        assert!(!mixed_lo.applied);
        assert_eq!(mixed_lo.abstain_reason.as_deref(), Some("direction"));
        assert_eq!(
            mixed_lo.theorem_refs,
            vec![THEOREM_WRONG_DIRECTION_DEFLATION.to_string()]
        );

        let mixed_eq = direction_gated_correction(&[0.9, 1.1], "round4-v2", 2).unwrap();
        assert!(!mixed_eq.applied);
        assert_eq!(mixed_eq.abstain_reason.as_deref(), Some("direction"));
        assert_eq!(
            mixed_eq.theorem_refs,
            vec![
                THEOREM_WRONG_DIRECTION_INFLATION.to_string(),
                THEOREM_WRONG_DIRECTION_DEFLATION.to_string()
            ]
        );

        // Non-strict boundary ratio == 1.0 refused as direction
        let boundary_one = direction_gated_correction(&[1.0, 1.2], "round4-v2", 2).unwrap();
        assert!(!boundary_one.applied);
        assert_eq!(boundary_one.abstain_reason.as_deref(), Some("direction"));

        // Insufficient calibration (< 2 finite ratios)
        let insufficient =
            direction_gated_correction(&[1.5, f64::NAN, f64::INFINITY], "round4-v2", 2).unwrap();
        assert!(!insufficient.applied);
        assert_eq!(
            insufficient.abstain_reason.as_deref(),
            Some("insufficient_calibration")
        );
        assert_eq!(insufficient.b, None);
        assert_eq!(insufficient.s, None);
        assert_eq!(insufficient.n_calibration, 1);
    }

    #[test]
    fn direction_gate_cap_version_variants_and_rejection() {
        // b = 1.2, s = 0.1 -> |b - 1| = 0.2 > 0.1 passes 1s cap, fails 2s cap (0.2 <= 0.2)
        let frozen = direction_gated_correction(&[1.15, 1.25], "round3-frozen", 2).unwrap();
        let v1 = direction_gated_correction(&[1.15, 1.25], "round4-v1", 2).unwrap();
        let v2 = direction_gated_correction(&[1.15, 1.25], "round4-v2", 2).unwrap();
        assert!(frozen.applied);
        assert!(frozen.theorem_refs.is_empty());
        assert!(v1.applied);
        assert!(v1.theorem_refs.is_empty());
        assert!(!v2.applied);
        assert_eq!(v2.abstain_reason.as_deref(), Some("theorem_cap"));

        assert!(direction_gated_correction(&[1.5, 1.6], "round9", 2).is_err());
    }

    #[test]
    fn decide_applies_and_abstains_direction_gated_correction_v1_cells() {
        let gate_correction = json!({
            "direction_gated_correction_v1": {
                "schema": "lupine.distill.direction_gate.v1",
                "cap_version": "round4-v2",
                "cells": {
                    "energy_ev_per_atom": {
                        "A": {
                            "applied": true,
                            "b": 1.55,
                            "s": 0.1,
                            "n_calibration": 2,
                            "abstain_reason": null,
                            "theorem_refs": [],
                            "cap_version": "round4-v2"
                        },
                        "B": {
                            "applied": false,
                            "b": 1.15,
                            "s": 0.1,
                            "n_calibration": 2,
                            "abstain_reason": "theorem_cap",
                            "theorem_refs": [THEOREM_CAPPED_INHULL_INFLATION],
                            "cap_version": "round4-v2"
                        },
                        "D": {
                            "ratios": [0.5, 0.55]
                        }
                    }
                }
            },
            "ribbon_residual_correction_v1": {
                "schema": "lupine.distill.ribbon_residual_correction.v1",
                "field": "energy_ev_per_atom",
                "feature_names": ["scalar:energy_ev_per_atom"],
                "feature_mean": [0.0],
                "feature_scale": [1.0],
                "intercept": [0.25],
                "coefficients": [[0.0]],
                "support_lift_fraction": 0.9
            }
        });

        // Class A: multiplicative 7.75 / 1.55 = 5.0 (superseding ribbon_residual_correction_v1)
        let req_a = request(
            "energy_volume",
            json!({"structure_id": "e1", "class": "A", "energy_ev_per_atom": 7.75}),
            gate_correction.clone(),
        );
        let dec_a = decide(&req_a, DEFAULT_RIBBON_VERSION).unwrap();
        let val_a = dec_a.corrected_prediction["energy_ev_per_atom"]
            .as_f64()
            .unwrap();
        assert!((val_a - 5.0).abs() < 1e-12);
        assert!(dec_a
            .applied_corrections
            .contains_key("direction_gated_correction_v1"));
        assert!(!dec_a
            .applied_corrections
            .contains_key("ribbon_residual_correction_v1"));
        let action_a = serde_json::to_value(&dec_a.actions[0]).unwrap();
        assert_eq!(action_a["action"], json!("scale_correct"));
        assert_eq!(action_a["gate"], json!("direction_gate"));
        assert_eq!(action_a["applied"], json!(true));
        assert_eq!(action_a["class"], json!("A"));

        // Class B: abstains with theorem_cap and theorem_ref
        let req_b = request(
            "energy_volume",
            json!({"structure_id": "e2", "class": "B", "energy_ev_per_atom": 5.0}),
            gate_correction.clone(),
        );
        let dec_b = decide(&req_b, DEFAULT_RIBBON_VERSION).unwrap();
        assert_eq!(dec_b.corrected_prediction["energy_ev_per_atom"], json!(5.0));
        assert!(dec_b.applied_corrections.is_empty());
        let action_b = serde_json::to_value(&dec_b.actions[0]).unwrap();
        assert_eq!(action_b["action"], json!("skip_correction"));
        assert_eq!(action_b["gate"], json!("direction_gate"));
        assert_eq!(action_b["applied"], json!(false));
        assert_eq!(action_b["abstain_reason"], json!("theorem_cap"));
        assert_eq!(
            action_b["theorem_ref"],
            json!(THEOREM_CAPPED_INHULL_INFLATION)
        );
        assert_eq!(
            action_b["theorem_refs"],
            json!([THEOREM_CAPPED_INHULL_INFLATION])
        );

        // Class D (raw deflation ratios [0.5, 0.55] -> b = 0.525): 5.25 / 0.525 = 10.0
        let req_d = request(
            "energy_volume",
            json!({"structure_id": "e3", "group": "D", "energy_ev_per_atom": 5.25}),
            gate_correction.clone(),
        );
        let dec_d = decide(&req_d, DEFAULT_RIBBON_VERSION).unwrap();
        let val_d = dec_d.corrected_prediction["energy_ev_per_atom"]
            .as_f64()
            .unwrap();
        assert!((val_d - 10.0).abs() < 1e-12);

        // Unknown class Z: fail-closed insufficient_calibration
        let req_z = request(
            "energy_volume",
            json!({"structure_id": "e4", "class": "Z", "energy_ev_per_atom": 5.0}),
            gate_correction,
        );
        let dec_z = decide(&req_z, DEFAULT_RIBBON_VERSION).unwrap();
        assert_eq!(dec_z.corrected_prediction["energy_ev_per_atom"], json!(5.0));
        let action_z = serde_json::to_value(&dec_z.actions[0]).unwrap();
        assert_eq!(action_z["action"], json!("skip_correction"));
        assert_eq!(
            action_z["abstain_reason"],
            json!("insufficient_calibration")
        );
        assert_eq!(action_z["n_calibration"], json!(0));
        assert!(action_z["b"].is_null());
    }

    #[test]
    fn decide_re_verifies_forged_applied_cell_and_scales_colon_and_tensor_cells() {
        // Forged cell claims applied=true with b=1.15, s=0.1 under round4-v2 (0.15 <= 0.2)
        let forged = request(
            "energy_volume",
            json!({"energy_ev_per_atom": 5.0}),
            json!({
                "direction_gated_correction": {
                    "schema": "lupine.distill.direction_gate.v1",
                    "cap_version": "round4-v2",
                    "cells": {
                        "energy:default": {
                            "applied": true,
                            "b": 1.15,
                            "s": 0.1,
                            "n_calibration": 3
                        }
                    }
                }
            }),
        );
        let forged_dec = decide(&forged, DEFAULT_RIBBON_VERSION).unwrap();
        assert_eq!(
            forged_dec.corrected_prediction["energy_ev_per_atom"],
            json!(5.0)
        );
        let forged_action = serde_json::to_value(&forged_dec.actions[0]).unwrap();
        assert_eq!(forged_action["action"], json!("skip_correction"));
        assert_eq!(forged_action["abstain_reason"], json!("theorem_cap"));

        // Valid tensor scaling on 2D forces array
        let forces_req = request(
            "forces",
            json!({"class": "fcc", "forces_ev_per_angstrom": [[1.5, -3.0, 4.5]]}),
            json!({
                "direction_gated_correction_v1": {
                    "schema": "lupine.distill.direction_gate.v1",
                    "cells": {
                        "forces_ev_per_angstrom": {
                            "fcc": {"ratios": [1.5, 1.5, 1.5]}
                        }
                    }
                }
            }),
        );
        let forces_dec = decide(&forces_req, DEFAULT_RIBBON_VERSION).unwrap();
        assert_eq!(
            forces_dec.corrected_prediction["forces_ev_per_angstrom"],
            json!([[1.0, -2.0, 3.0]])
        );
    }
}
