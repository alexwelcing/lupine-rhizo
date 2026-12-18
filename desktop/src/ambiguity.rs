#![forbid(unsafe_code)]
//! Offline verifier and data model for the 3-Domain Ambiguity & Lean-Receipt
//! Workbench (`dev.lupine.ambiguity-campaign-master-receipt/v1` and
//! `dev.lupine.experiment-receipt/v1`).
//!
//! Enforces:
//! - Fail-closed coordinate privacy (`lupine_protocol::assert_no_raw_coordinates`),
//! - Pure-Rust domain ledger & pre-registered falsification gate equations
//!   (`lupine_lab::receipt::verify_master_receipt_json`),
//! - Colab GPU `0.00 CCU/hr` teardown & zero held-out upload assertions,
//! - Bundled Lean 4 certificate SHA-256 & standard axiom footprint
//!   `[propext, Classical.choice, Quot.sound]`,
//! - Live native Lean 4 kernel + forged-verdict / budget-overflow negative-control
//!   execution (`verify_ambiguity_receipt_with_lean`).

use crate::record;
use lupine_lab::{
    lean_receipt::ConcreteDomainLedger,
    receipt::{SUPPORTED_MASTER_RECEIPT_SCHEMAS, verify_master_receipt_json},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

pub const BUNDLED_AMBIGUITY_CAMPAIGN_JSON: &[u8] =
    include_bytes!("../research/ambiguity_campaign_3domain_receipt.json");

const MAX_RECEIPT_BYTES: usize = 2 * 1024 * 1024;
const STANDARD_AXIOM_FOOTPRINT: &str = "[propext, Classical.choice, Quot.sound]";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AmbiguityArmMetrics {
    pub arm_label: String,
    pub total_cases: usize,
    pub abstentions: usize,
    pub admissible_cases: usize,
    pub purchased_cases: usize,
    pub unpurchased_cases: usize,
    #[serde(default)]
    pub reference_calls_spent: Option<usize>,
    #[serde(default)]
    pub usable_validated_results: Option<usize>,
    pub total_consequential_disagreements: usize,
    pub caught_consequential_disagreements: usize,
    pub missed_consequential_disagreements: usize,
    pub harmful_interventions: usize,
    pub helpful_gain_total: f64,
    pub harmful_loss_total: f64,
    pub net_saving_total: f64,
    #[serde(default)]
    pub usable_results_per_reference_call: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DomainFourArms {
    pub policy: AmbiguityArmMetrics,
    pub nearest: AmbiguityArmMetrics,
    pub scale: AmbiguityArmMetrics,
    pub uniform: AmbiguityArmMetrics,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BootstrapComparatorCi {
    pub comparator_id: String,
    pub comparator_label: String,
    pub mean_gain: f64,
    pub ci95_low: f64,
    pub ci95_high: f64,
    pub leave_one_family_out_min: f64,
    #[serde(default)]
    pub most_favorable_family: Option<String>,
    #[serde(default)]
    pub policy_helped_cases: Option<usize>,
    #[serde(default)]
    pub policy_harmed_cases: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PairedBootstrapSummary {
    pub policy_vs_nearest: BootstrapComparatorCi,
    pub policy_vs_scale: BootstrapComparatorCi,
    pub policy_vs_uniform: BootstrapComparatorCi,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DomainColabTrainingTelemetry {
    pub n_dev_admissible: usize,
    pub n_dev_families: usize,
    pub family_cv_oof_corr: f64,
    pub mean_pairwise_top_b_seed_overlap: f64,
    pub min_pairwise_top_b_seed_overlap: f64,
    pub blend_adv: f64,
    pub blend_phys: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AmbiguityDomainView {
    pub domain_id: String,
    pub short_tab_label: String,
    pub display_title: String,
    pub observable_unit: String,
    pub subtitle: String,
    pub verdict: String,
    pub promoted: bool,
    pub ledger: ConcreteDomainLedger,
    pub four_arms: Option<DomainFourArms>,
    pub paired_bootstrap: Option<PairedBootstrapSummary>,
    pub failed_promotion_gates: Vec<String>,
    pub dev_training: Option<DomainColabTrainingTelemetry>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ColabGpuTrainingAudit {
    pub schema: String,
    pub gpu_name: String,
    pub cuda_version: String,
    pub torch_version: String,
    pub elapsed_gpu_seconds: f64,
    pub wall_session_seconds: Option<u64>,
    pub ccu_before: Option<f64>,
    pub ccu_after: Option<f64>,
    pub ccu_spent: f64,
    pub post_teardown_active_runtimes: u64,
    pub post_teardown_burn_rate_ccu_per_hr: f64,
    pub held_out_data_uploaded: bool,
    pub adviser_weights_json_sha256: Option<String>,
    pub teardown_notes: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundledLeanReceiptCert {
    pub generated_lean_file: String,
    pub generated_lean_sha256: String,
    pub lean_stdout: String,
    pub standard_axioms_verified: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AmbiguityCampaign {
    pub filename: String,
    pub is_bundled_3domain: bool,
    pub raw_json: Vec<u8>,
    pub file_sha256: String,
    pub schema: String,
    pub generated_utc: String,
    pub main_head_commit: Option<String>,
    pub domains: Vec<AmbiguityDomainView>,
    pub promoted_domains_count: usize,
    pub total_held_out_cases: usize,
    pub colab_gpu_training: Option<ColabGpuTrainingAudit>,
    pub lean_receipt_certificate: Option<BundledLeanReceiptCert>,
}

fn is_hex64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn domain_sort_rank(id: &str) -> (u8, &str) {
    match id {
        "domain1_electronic" | "electronic_state" => (0, id),
        "domain2_elastic" | "domain2_elasticity" => (1, id),
        "domain3_path" | "domain3_neb_li_ion" => (2, id),
        _ => (3, id),
    }
}

fn domain_display_metadata(
    id: &str,
    ledger: &ConcreteDomainLedger,
) -> (String, String, String, String) {
    match id {
        "domain1_electronic" => (
            format!("Track 1 · Electronic −TS/Spin ({})", ledger.total_cases),
            format!(
                "Track 1: Electronic −TS/Spin Ambiguity ({} held-out cases)",
                ledger.total_cases
            ),
            "cases".to_owned(),
            format!(
                "Electronic occupation & magnetic spin-state triage under strict B = {} reference budget ({} admissible, {} abstained).",
                ledger.budget_cap, ledger.admissible_cases, ledger.abstained_cases
            ),
        ),
        "domain2_elastic" | "domain2_elasticity" => (
            format!("Track 2 · JARVIS 7-NN Elasticity ({})", ledger.total_cases),
            format!(
                "Track 2: JARVIS {}-Crystal 7-NN Elasticity Triage",
                ledger.total_cases
            ),
            "GPa".to_owned(),
            format!(
                "Anisotropic finite-strain curvature triage across {} held-out crystals (budget B = {}, {} admissible, {} abstained).",
                ledger.total_cases,
                ledger.budget_cap,
                ledger.admissible_cases,
                ledger.abstained_cases
            ),
        ),
        "domain3_path" | "domain3_neb_li_ion" => (
            format!("Track 3 · Li-Path NEB Triage ({})", ledger.total_cases),
            format!(
                "Track 3: {}-Case Li-Path NEB Migration Barrier Triage",
                ledger.total_cases
            ),
            "meV".to_owned(),
            format!(
                "Solid-electrolyte Li-ion migration barrier acquisition under B = {} band budget ({} admissible, {} abstained).",
                ledger.budget_cap, ledger.admissible_cases, ledger.abstained_cases
            ),
        ),
        _ => {
            let clean = id.replace('_', " ");
            (
                format!("{clean} ({})", ledger.total_cases),
                format!("Domain '{clean}' ({} held-out cases)", ledger.total_cases),
                "units".to_owned(),
                format!(
                    "Verified domain ledger with budget cap B = {} ({} admissible, {} abstained, {} purchased).",
                    ledger.budget_cap,
                    ledger.admissible_cases,
                    ledger.abstained_cases,
                    ledger.purchased_cases
                ),
            )
        }
    }
}

fn parse_arm_metrics(label: &str, v: &Value) -> Option<AmbiguityArmMetrics> {
    let obj = v.as_object()?;
    let get_usize = |k: &str| obj.get(k).and_then(Value::as_u64).map(|x| x as usize);
    let get_f64 = |k: &str| obj.get(k).and_then(Value::as_f64).filter(|x| x.is_finite());
    Some(AmbiguityArmMetrics {
        arm_label: label.to_owned(),
        total_cases: get_usize("total_cases")?,
        abstentions: get_usize("abstentions")?,
        admissible_cases: get_usize("admissible_cases")?,
        purchased_cases: get_usize("purchased_cases")?,
        unpurchased_cases: get_usize("unpurchased_cases")?,
        reference_calls_spent: get_usize("reference_calls_spent"),
        usable_validated_results: get_usize("usable_validated_results"),
        total_consequential_disagreements: get_usize("total_consequential_disagreements")?,
        caught_consequential_disagreements: get_usize("caught_consequential_disagreements")?,
        missed_consequential_disagreements: get_usize("missed_consequential_disagreements")?,
        harmful_interventions: get_usize("harmful_interventions")?,
        helpful_gain_total: get_f64("helpful_gain_total")?,
        harmful_loss_total: get_f64("harmful_loss_total")?,
        net_saving_total: get_f64("net_saving_total")?,
        usable_results_per_reference_call: get_f64("usable_results_per_reference_call"),
    })
}

fn parse_bootstrap_ci(id: &str, label: &str, v: &Value) -> Option<BootstrapComparatorCi> {
    let obj = v.as_object()?;
    let get_f64 = |k: &str| obj.get(k).and_then(Value::as_f64).filter(|x| x.is_finite());
    Some(BootstrapComparatorCi {
        comparator_id: id.to_owned(),
        comparator_label: label.to_owned(),
        mean_gain: get_f64("mean_gain").unwrap_or(0.0),
        ci95_low: get_f64("ci95_low")?,
        ci95_high: get_f64("ci95_high").unwrap_or_else(|| get_f64("ci95_low").unwrap_or(0.0)),
        leave_one_family_out_min: get_f64("leave_one_family_out_min")?,
        most_favorable_family: obj
            .get("most_favorable_family")
            .and_then(Value::as_str)
            .map(str::to_owned),
        policy_helped_cases: obj
            .get("policy_helped_cases")
            .and_then(Value::as_u64)
            .map(|x| x as usize),
        policy_harmed_cases: obj
            .get("policy_harmed_cases")
            .and_then(Value::as_u64)
            .map(|x| x as usize),
    })
}

fn synthesize_bootstrap_from_ledger(ledger: &ConcreteDomainLedger) -> PairedBootstrapSummary {
    let scale_low = ledger.ci_low_vs_scale_ppm as f64 / 1_000_000.0;
    let nearest_low = ledger.ci_low_vs_nearest_ppm as f64 / 1_000_000.0;
    let uniform_low = ledger.ci_low_vs_uniform_ppm as f64 / 1_000_000.0;
    let loo = ledger.leave_one_out_min_gain_ppm as f64 / 1_000_000.0;
    let mk = |id: &str, lbl: &str, low: f64| BootstrapComparatorCi {
        comparator_id: id.to_owned(),
        comparator_label: lbl.to_owned(),
        mean_gain: low,
        ci95_low: low,
        ci95_high: low,
        leave_one_family_out_min: loo,
        most_favorable_family: None,
        policy_helped_cases: None,
        policy_harmed_cases: None,
    };
    PairedBootstrapSummary {
        policy_vs_nearest: mk(
            "policy_vs_nearest",
            "Policy vs Nearest-Example",
            nearest_low,
        ),
        policy_vs_scale: mk("policy_vs_scale", "Policy vs Simple Scale", scale_low),
        policy_vs_uniform: mk(
            "policy_vs_uniform",
            "Policy vs Fixed-Budget Uniform",
            uniform_low,
        ),
    }
}

fn synthesize_failed_gates_from_ledger(ledger: &ConcreteDomainLedger) -> Vec<String> {
    let mut failed = Vec::new();
    if ledger.ci_low_vs_scale_ppm <= 0 {
        failed.push(format!(
            "ci95_low_vs_simple_scale <= 0 ({:.6})",
            ledger.ci_low_vs_scale_ppm as f64 / 1_000_000.0
        ));
    }
    if ledger.ci_low_vs_nearest_ppm <= 0 {
        failed.push(format!(
            "ci95_low_vs_nearest_example <= 0 ({:.6})",
            ledger.ci_low_vs_nearest_ppm as f64 / 1_000_000.0
        ));
    }
    if ledger.ci_low_vs_uniform_ppm <= 0 {
        failed.push(format!(
            "ci95_low_vs_fixed_budget_uniform <= 0 ({:.6})",
            ledger.ci_low_vs_uniform_ppm as f64 / 1_000_000.0
        ));
    }
    if ledger.harmful_interventions > ledger.min_control_harm + 1 {
        failed.push(format!(
            "harmful_interventions ({}) > min_control_harm + 1 ({})",
            ledger.harmful_interventions,
            ledger.min_control_harm + 1
        ));
    }
    if ledger.leave_one_out_min_gain_ppm <= 0 {
        failed.push(format!(
            "leave_one_family_out_min_gain <= 0 ({:.6})",
            ledger.leave_one_out_min_gain_ppm as f64 / 1_000_000.0
        ));
    }
    failed
}

/// Detect whether a JSON buffer declares a supported `lupine-lab` ambiguity or experiment receipt schema.
pub fn is_ambiguity_receipt_json(bytes: &[u8]) -> bool {
    #[derive(Deserialize)]
    struct Probe {
        schema: Option<String>,
    }
    serde_json::from_slice::<Probe>(bytes)
        .ok()
        .and_then(|p| p.schema)
        .is_some_and(|s| SUPPORTED_MASTER_RECEIPT_SCHEMAS.contains(&s.as_str()))
}

impl AmbiguityCampaign {
    pub fn bundled_3domain() -> Result<Self, String> {
        let mut parsed = Self::from_json_bytes(
            "ambiguity_campaign_3domain_receipt.json",
            BUNDLED_AMBIGUITY_CAMPAIGN_JSON,
        )?;
        parsed.is_bundled_3domain = true;
        Ok(parsed)
    }

    pub fn from_json_bytes(filename: impl Into<String>, bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > MAX_RECEIPT_BYTES {
            return Err("This experiment receipt exceeds the 2 MiB document limit.".into());
        }
        let doc: Value = serde_json::from_slice(bytes)
            .map_err(|e| format!("Malformed experiment receipt JSON: {e}"))?;

        // Fail-closed coordinate privacy invariant across all receipt payloads.
        lupine_protocol::assert_no_raw_coordinates(&doc, "$")?;

        // Pure-Rust algebraic verification of every domain ledger, pre-registered promotion gate,
        // and Colab GPU teardown assertion (`0` active runtimes, `0.00 CCU/hr`, `held_out_data_uploaded == false`).
        let verified = verify_master_receipt_json(bytes, false, None).map_err(|e| e.to_string())?;

        let mut ledger_by_domain: BTreeMap<String, ConcreteDomainLedger> = BTreeMap::new();
        for l in verified.ledgers {
            ledger_by_domain.insert(l.domain.clone(), l);
        }

        let mut dev_telemetry_by_domain: BTreeMap<String, DomainColabTrainingTelemetry> =
            BTreeMap::new();
        let colab_gpu_training = if let Some(gpu) = doc.get("colab_gpu_training") {
            if let Some(doms) = gpu.get("domains").and_then(Value::as_object) {
                for (dk, dv) in doms {
                    if let (
                        Some(n_adm),
                        Some(n_fam),
                        Some(oof),
                        Some(mean_ov),
                        Some(min_ov),
                        Some(b_adv),
                        Some(b_phys),
                    ) = (
                        dv.get("n_dev_admissible").and_then(Value::as_u64),
                        dv.get("n_dev_families").and_then(Value::as_u64),
                        dv.get("family_cv_oof_corr").and_then(Value::as_f64),
                        dv.get("mean_pairwise_top_b_seed_overlap")
                            .and_then(Value::as_f64),
                        dv.get("min_pairwise_top_b_seed_overlap")
                            .and_then(Value::as_f64),
                        dv.get("blend_adv").and_then(Value::as_f64),
                        dv.get("blend_phys").and_then(Value::as_f64),
                    ) {
                        dev_telemetry_by_domain.insert(
                            dk.clone(),
                            DomainColabTrainingTelemetry {
                                n_dev_admissible: n_adm as usize,
                                n_dev_families: n_fam as usize,
                                family_cv_oof_corr: oof,
                                mean_pairwise_top_b_seed_overlap: mean_ov,
                                min_pairwise_top_b_seed_overlap: min_ov,
                                blend_adv: b_adv,
                                blend_phys: b_phys,
                            },
                        );
                    }
                }
            }

            Some(ColabGpuTrainingAudit {
                schema: gpu
                    .get("schema")
                    .and_then(Value::as_str)
                    .unwrap_or("dev.lupine.colab-gpu-training-receipt/v1")
                    .to_owned(),
                gpu_name: gpu
                    .get("gpu_name")
                    .and_then(Value::as_str)
                    .unwrap_or("CUDA GPU")
                    .to_owned(),
                cuda_version: gpu
                    .get("cuda_version")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown")
                    .to_owned(),
                torch_version: gpu
                    .get("torch_version")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown")
                    .to_owned(),
                elapsed_gpu_seconds: gpu
                    .get("elapsed_gpu_seconds")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0),
                wall_session_seconds: gpu.get("wall_session_seconds").and_then(Value::as_u64),
                ccu_before: gpu.get("ccu_before").and_then(Value::as_f64),
                ccu_after: gpu.get("ccu_after").and_then(Value::as_f64),
                ccu_spent: gpu.get("ccu_spent").and_then(Value::as_f64).unwrap_or(0.0),
                post_teardown_active_runtimes: gpu
                    .get("post_teardown_active_runtimes")
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
                post_teardown_burn_rate_ccu_per_hr: gpu
                    .get("post_teardown_burn_rate_ccu_per_hr")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0),
                held_out_data_uploaded: gpu
                    .get("held_out_data_uploaded")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                adviser_weights_json_sha256: gpu
                    .get("adviser_weights_json_sha256")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                teardown_notes: gpu
                    .get("teardown_notes")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            })
        } else {
            None
        };

        let lean_receipt_certificate = if let Some(lc) = doc.get("lean_receipt_certificate") {
            let file_path = lc
                .get("generated_lean_file")
                .and_then(Value::as_str)
                .ok_or("lean_receipt_certificate missing 'generated_lean_file'")?
                .to_owned();
            let sha = lc
                .get("generated_lean_sha256")
                .and_then(Value::as_str)
                .ok_or("lean_receipt_certificate missing 'generated_lean_sha256'")?
                .to_owned();
            if !is_hex64(&sha) {
                return Err(format!(
                    "lean_receipt_certificate carries malformed SHA-256 '{sha}'."
                ));
            }
            let stdout = lc
                .get("lean_stdout")
                .and_then(Value::as_str)
                .ok_or("lean_receipt_certificate missing 'lean_stdout'")?
                .to_owned();
            for forbidden in [
                "sorry",
                "sorryAx",
                "native_decide",
                "ofReduceBool",
                "error:",
            ] {
                if stdout.contains(forbidden) {
                    return Err(format!(
                        "Refused lean_receipt_certificate containing forbidden token '{forbidden}'."
                    ));
                }
            }
            let standard_axioms_verified = stdout.contains(STANDARD_AXIOM_FOOTPRINT);
            if !standard_axioms_verified {
                return Err(format!(
                    "Refused lean_receipt_certificate: expected standard axiom footprint {STANDARD_AXIOM_FOOTPRINT} in lean_stdout."
                ));
            }
            Some(BundledLeanReceiptCert {
                generated_lean_file: file_path,
                generated_lean_sha256: sha,
                lean_stdout: stdout,
                standard_axioms_verified,
            })
        } else {
            None
        };

        let domains_obj = doc
            .get("domains")
            .and_then(Value::as_object)
            .ok_or("Receipt missing 'domains' object.")?;

        let mut domain_keys: Vec<&String> = domains_obj.keys().collect();
        domain_keys.sort_by(|a, b| domain_sort_rank(a).cmp(&domain_sort_rank(b)));

        let mut domains = Vec::with_capacity(domain_keys.len());
        for dom_key in domain_keys {
            let entry = &domains_obj[dom_key];
            let ledger = ledger_by_domain
                .remove(dom_key.as_str())
                .or_else(|| {
                    entry
                        .get("lean_ledger")
                        .and_then(|ll| ll.get("domain"))
                        .and_then(Value::as_str)
                        .and_then(|inner| ledger_by_domain.remove(inner))
                })
                .ok_or_else(|| format!("Missing verified ledger for domain '{dom_key}'."))?;

            let (short_tab_label, display_title, observable_unit, subtitle) =
                domain_display_metadata(dom_key, &ledger);

            let four_arms = match (
                entry
                    .get("policy")
                    .and_then(|v| parse_arm_metrics("Policy (Ambiguity Adviser)", v)),
                entry
                    .get("nearest")
                    .or_else(|| entry.get("nearest_example"))
                    .and_then(|v| parse_arm_metrics("Nearest-Example Control", v)),
                entry
                    .get("scale")
                    .or_else(|| entry.get("simple_scale"))
                    .and_then(|v| parse_arm_metrics("Simple Scale Control", v)),
                entry
                    .get("uniform")
                    .or_else(|| entry.get("fixed_budget_uniform"))
                    .and_then(|v| parse_arm_metrics("Fixed-Budget Uniform", v)),
            ) {
                (Some(policy), Some(nearest), Some(scale), Some(uniform)) => Some(DomainFourArms {
                    policy,
                    nearest,
                    scale,
                    uniform,
                }),
                _ => None,
            };

            let paired_bootstrap = if let Some(boot) = entry.get("paired_bootstrap") {
                match (
                    boot.get("policy_vs_nearest")
                        .or_else(|| boot.get("vs_nearest_example"))
                        .and_then(|v| {
                            parse_bootstrap_ci("policy_vs_nearest", "Policy vs Nearest-Example", v)
                        }),
                    boot.get("policy_vs_scale")
                        .or_else(|| boot.get("vs_simple_scale"))
                        .and_then(|v| {
                            parse_bootstrap_ci("policy_vs_scale", "Policy vs Simple Scale", v)
                        }),
                    boot.get("policy_vs_uniform")
                        .or_else(|| boot.get("vs_fixed_budget_uniform"))
                        .and_then(|v| {
                            parse_bootstrap_ci(
                                "policy_vs_uniform",
                                "Policy vs Fixed-Budget Uniform",
                                v,
                            )
                        }),
                ) {
                    (Some(pvn), Some(pvs), Some(pvu)) => Some(PairedBootstrapSummary {
                        policy_vs_nearest: pvn,
                        policy_vs_scale: pvs,
                        policy_vs_uniform: pvu,
                    }),
                    _ => Some(synthesize_bootstrap_from_ledger(&ledger)),
                }
            } else {
                Some(synthesize_bootstrap_from_ledger(&ledger))
            };

            let mut failed_promotion_gates: Vec<String> = entry
                .get("failed_promotion_gates")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            if !ledger.promoted && failed_promotion_gates.is_empty() {
                failed_promotion_gates = synthesize_failed_gates_from_ledger(&ledger);
            }

            let promoted = ledger.promoted;
            let verdict = entry
                .get("verdict")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .unwrap_or_else(|| {
                    if promoted {
                        "PROMOTED".to_owned()
                    } else {
                        "ARCHIVE_NEGATIVE".to_owned()
                    }
                });

            let dev_training = dev_telemetry_by_domain.remove(dom_key.as_str());

            domains.push(AmbiguityDomainView {
                domain_id: dom_key.clone(),
                short_tab_label,
                display_title,
                observable_unit,
                subtitle,
                verdict,
                promoted,
                ledger,
                four_arms,
                paired_bootstrap,
                failed_promotion_gates,
                dev_training,
            });
        }

        let promoted_domains_count = domains.iter().filter(|d| d.promoted).count();
        let total_held_out_cases = domains.iter().map(|d| d.ledger.total_cases).sum();
        let file_sha256 = record::digest(bytes);

        Ok(Self {
            filename: filename.into(),
            is_bundled_3domain: false,
            raw_json: bytes.to_vec(),
            file_sha256,
            schema: verified.schema,
            generated_utc: verified.generated_utc,
            main_head_commit: doc
                .get("lupine_rhizo_main_head")
                .and_then(Value::as_str)
                .map(str::to_owned),
            domains,
            promoted_domains_count,
            total_held_out_cases,
            colab_gpu_training,
            lean_receipt_certificate,
        })
    }

    pub fn summary_banner_line(&self) -> String {
        format!(
            "Verified {} ({} domains, {}/{} promoted, {} held-out cases, 0 raw coordinates, SHA-256 {}…).",
            self.schema,
            self.domains.len(),
            self.promoted_domains_count,
            self.domains.len(),
            self.total_held_out_cases,
            &self.file_sha256[..16]
        )
    }
}

/// Run live Lean 4 kernel + forged-promotion & budget-overflow negative controls on native Desktop.
#[cfg(not(target_arch = "wasm32"))]
pub fn verify_ambiguity_receipt_with_lean(bytes: &[u8]) -> Result<String, String> {
    let val: Value = serde_json::from_slice(bytes)
        .map_err(|e| format!("Malformed experiment receipt JSON: {e}"))?;
    lupine_protocol::assert_no_raw_coordinates(&val, "$")?;

    match crate::durable::verify_experiment_receipt_offline(bytes, true) {
        Ok(summary) => Ok(summary),
        Err(err) => {
            if err.contains("lean_not_found") || err.contains("Lean 4 binary not found") {
                Err(
                    "Lean 4 compiler (`lean` v4.35.0) was not found on PATH or ~/.elan/bin. Install Lean 4 via elan (`elan toolchain install leanprover/lean4:v4.35.0`) to execute live kernel + negative-control verification; pure-Rust ledger & SHA-256 checks passed offline."
                        .to_owned(),
                )
            } else {
                Err(err)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_3domain_ambiguity_campaign_verifies_all_ledgers_and_teardown() {
        let camp = AmbiguityCampaign::bundled_3domain()
            .expect("bundled 3-domain ambiguity campaign must verify offline");
        assert_eq!(
            camp.schema,
            "dev.lupine.ambiguity-campaign-master-receipt/v1"
        );
        assert_eq!(camp.domains.len(), 3);
        assert_eq!(camp.promoted_domains_count, 0);
        assert_eq!(camp.total_held_out_cases, 139 + 224 + 184);

        assert_eq!(camp.domains[0].domain_id, "domain1_electronic");
        assert_eq!(camp.domains[0].verdict, "ARCHIVE_NEGATIVE");
        assert!(!camp.domains[0].failed_promotion_gates.is_empty());
        let arms1 = camp.domains[0]
            .four_arms
            .as_ref()
            .expect("domain1 four arms");
        assert_eq!(arms1.policy.usable_validated_results, Some(98));
        assert_eq!(arms1.uniform.usable_validated_results, Some(88));

        assert_eq!(camp.domains[1].domain_id, "domain2_elastic");
        assert_eq!(camp.domains[1].ledger.total_cases, 224);
        assert_eq!(camp.domains[1].ledger.harmful_interventions, 9);
        assert_eq!(camp.domains[1].ledger.min_control_harm, 5);

        assert_eq!(camp.domains[2].domain_id, "domain3_path");
        assert_eq!(camp.domains[2].ledger.total_cases, 184);

        let gpu = camp
            .colab_gpu_training
            .as_ref()
            .expect("colab gpu teardown block");
        assert_eq!(gpu.post_teardown_active_runtimes, 0);
        assert_eq!(gpu.post_teardown_burn_rate_ccu_per_hr, 0.0);
        assert!(!gpu.held_out_data_uploaded);

        let cert = camp
            .lean_receipt_certificate
            .as_ref()
            .expect("bundled lean certificate");
        assert!(cert.standard_axioms_verified);
        assert!(
            cert.lean_stdout
                .contains("Lupine.GeneratedReceiptCheck.campaign_receipts_valid")
        );
    }

    #[test]
    fn tampered_promotion_flag_is_refused_fail_closed() {
        let mut doc: Value = serde_json::from_slice(BUNDLED_AMBIGUITY_CAMPAIGN_JSON).unwrap();
        doc["domains"]["domain2_elastic"]["promoted"] = Value::Bool(true);
        let tampered = serde_json::to_vec(&doc).unwrap();
        let err = AmbiguityCampaign::from_json_bytes("tampered.json", &tampered)
            .expect_err("forged promotion flag on archived negative domain must be refused");
        assert!(
            err.contains("promotion") || err.contains("promoted") || err.contains("ledger"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn coordinate_leak_in_experiment_receipt_is_refused_fail_closed() {
        let mut doc: Value = serde_json::from_slice(BUNDLED_AMBIGUITY_CAMPAIGN_JSON).unwrap();
        doc["positions"] = serde_json::json!([[0.0, 0.0, 0.0]]);
        let leaked = serde_json::to_vec(&doc).unwrap();
        let err = AmbiguityCampaign::from_json_bytes("leaked.json", &leaked)
            .expect_err("raw coordinate key inside experiment receipt must fail closed");
        assert!(err.contains("positions"), "unexpected error: {err}");
    }

    #[test]
    fn standalone_minimal_experiment_receipt_v1_parses_cleanly() {
        let minimal = serde_json::json!({
            "schema": "dev.lupine.experiment-receipt/v1",
            "generated_utc": "2026-12-16T00:00:00Z",
            "domains": {
                "electronic_state": {
                    "lean_ledger": {
                        "domain": "electronic_state",
                        "total_cases": 40,
                        "abstained_cases": 4,
                        "admissible_cases": 36,
                        "budget_cap": 12,
                        "purchased_cases": 10,
                        "unpurchased_cases": 26,
                        "total_disagreements": 9,
                        "caught_disagreements": 8,
                        "missed_disagreements": 1,
                        "harmful_interventions": 0,
                        "helpful_gain_ppm": 850000,
                        "harmful_loss_ppm": 0,
                        "net_saving_ppm": 850000,
                        "ci_low_vs_scale_ppm": 120000,
                        "ci_low_vs_nearest_ppm": 95000,
                        "ci_low_vs_uniform_ppm": 140000,
                        "min_control_harm": 2,
                        "leave_one_out_min_gain_ppm": 45000,
                        "promoted": true
                    }
                }
            }
        });
        let raw = serde_json::to_vec(&minimal).unwrap();
        let parsed = AmbiguityCampaign::from_json_bytes("experiment-receipt.json", &raw)
            .expect("minimal experiment-receipt/v1 must parse cleanly");
        assert_eq!(parsed.domains.len(), 1);
        assert_eq!(parsed.promoted_domains_count, 1);
        assert_eq!(parsed.domains[0].verdict, "PROMOTED");
        assert!(parsed.domains[0].four_arms.is_none());
        assert!(parsed.domains[0].paired_bootstrap.is_some());
    }
}
