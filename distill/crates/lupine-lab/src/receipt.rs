//! Offline verification of standalone experiment master receipts and full
//! working-lab study directories without invoking Python.

use crate::{
    bootstrap::quantize_ppm_ties_even,
    lean_receipt::{verify_lean_ledgers, ConcreteDomainLedger, LeanVerificationCertificate},
    manifest::{verify_chronological_stages, verify_complete_inventory, VerifiedStage},
    splits::{
        verify_development_only_training_rows, verify_disjoint_family_splits,
        verify_erased_post_decision_keys, FamilySplitItem, SplitRole,
        DEFAULT_FORBIDDEN_POST_DECISION_KEYS,
    },
    LabError,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

pub const SUPPORTED_MASTER_RECEIPT_SCHEMAS: &[&str] = &[
    "dev.lupine.experiment-receipt/v1",
    "dev.lupine.ambiguity-campaign-master-receipt/v1",
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifiedMasterReceipt {
    pub schema: String,
    pub generated_utc: String,
    pub ledgers: Vec<ConcreteDomainLedger>,
    pub colab_teardown_verified: bool,
    pub lean_certificate: Option<LeanVerificationCertificate>,
}

fn req_u64(obj: &Value, key: &str, ctx: &str) -> Result<usize, LabError> {
    obj.get(key)
        .and_then(Value::as_u64)
        .map(|v| v as usize)
        .ok_or_else(|| {
            LabError::new(
                "missing_receipt_field",
                format!("{ctx}: missing u64 '{key}'"),
            )
        })
}

fn req_f64(obj: &Value, key: &str, ctx: &str) -> Result<f64, LabError> {
    let v = obj.get(key).and_then(Value::as_f64).ok_or_else(|| {
        LabError::new(
            "missing_receipt_field",
            format!("{ctx}: missing f64 '{key}'"),
        )
    })?;
    if !v.is_finite() {
        return Err(LabError::new(
            "non_finite_receipt_float",
            format!("{ctx}: non-finite '{key}'"),
        ));
    }
    Ok(v)
}

fn extract_ledger_from_domain_entry(
    domain: &str,
    entry: &Value,
) -> Result<ConcreteDomainLedger, LabError> {
    // If explicit `lean_ledger` object is already embedded (`dev.lupine.experiment-receipt/v1`), parse directly.
    if let Some(ll) = entry.get("lean_ledger") {
        let parsed: ConcreteDomainLedger = serde_json::from_value(ll.clone()).map_err(|e| {
            LabError::new(
                "invalid_lean_ledger",
                format!("domain '{domain}' invalid lean_ledger: {e}"),
            )
        })?;
        parsed.verify_in_rust()?;
        return Ok(parsed);
    }

    // Otherwise reconstruct exact `ConcreteDomainLedger` from master receipt domain summary.
    let promoted = entry
        .get("promoted")
        .and_then(Value::as_bool)
        .ok_or_else(|| {
            LabError::new("missing_promoted", format!("{domain}: missing 'promoted'"))
        })?;
    let budget_cap = req_u64(entry, "held_out_budget", domain)
        .or_else(|_| req_u64(entry, "budget_cap", domain))?;

    let pol = entry
        .get("policy")
        .ok_or_else(|| LabError::new("missing_policy", format!("{domain}: missing 'policy'")))?;
    let sca = entry
        .get("scale")
        .or_else(|| entry.get("simple_scale"))
        .ok_or_else(|| LabError::new("missing_scale", format!("{domain}: missing 'scale'")))?;
    let nea = entry
        .get("nearest")
        .or_else(|| entry.get("nearest_example"))
        .ok_or_else(|| LabError::new("missing_nearest", format!("{domain}: missing 'nearest'")))?;

    let boot = entry.get("paired_bootstrap").ok_or_else(|| {
        LabError::new(
            "missing_bootstrap",
            format!("{domain}: missing 'paired_bootstrap'"),
        )
    })?;

    let get_comp = |k1: &str, k2: &str| -> Result<&Value, LabError> {
        boot.get(k1).or_else(|| boot.get(k2)).ok_or_else(|| {
            LabError::new(
                "missing_bootstrap_arm",
                format!("{domain}: missing '{k1}'/'{k2}'"),
            )
        })
    };
    let b_sca = get_comp("policy_vs_scale", "vs_simple_scale")?;
    let b_nea = get_comp("policy_vs_nearest", "vs_nearest_example")?;
    let b_uni = get_comp("policy_vs_uniform", "vs_fixed_budget_uniform")?;

    let helpful_ppm = quantize_ppm_ties_even(req_f64(pol, "helpful_gain_total", domain)?)?;
    let harmful_ppm = quantize_ppm_ties_even(req_f64(pol, "harmful_loss_total", domain)?)?;
    let net_ppm = helpful_ppm - harmful_ppm;

    let loo_min_ppm = [
        quantize_ppm_ties_even(req_f64(b_sca, "leave_one_family_out_min", domain)?)?,
        quantize_ppm_ties_even(req_f64(b_nea, "leave_one_family_out_min", domain)?)?,
        quantize_ppm_ties_even(req_f64(b_uni, "leave_one_family_out_min", domain)?)?,
    ]
    .into_iter()
    .min()
    .unwrap_or(0);

    let min_ctrl_harm = req_u64(sca, "harmful_interventions", domain)?.min(req_u64(
        nea,
        "harmful_interventions",
        domain,
    )?);

    let ledger = ConcreteDomainLedger {
        domain: domain.to_string(),
        total_cases: req_u64(pol, "total_cases", domain)?,
        abstained_cases: req_u64(pol, "abstentions", domain)?,
        admissible_cases: req_u64(pol, "admissible_cases", domain)?,
        budget_cap,
        purchased_cases: req_u64(pol, "purchased_cases", domain)?,
        unpurchased_cases: req_u64(pol, "unpurchased_cases", domain)?,
        total_disagreements: req_u64(pol, "total_consequential_disagreements", domain)?,
        caught_disagreements: req_u64(pol, "caught_consequential_disagreements", domain)?,
        missed_disagreements: req_u64(pol, "missed_consequential_disagreements", domain)?,
        harmful_interventions: req_u64(pol, "harmful_interventions", domain)?,
        helpful_gain_ppm: helpful_ppm,
        harmful_loss_ppm: harmful_ppm,
        net_saving_ppm: net_ppm,
        ci_low_vs_scale_ppm: quantize_ppm_ties_even(req_f64(b_sca, "ci95_low", domain)?)?,
        ci_low_vs_nearest_ppm: quantize_ppm_ties_even(req_f64(b_nea, "ci95_low", domain)?)?,
        ci_low_vs_uniform_ppm: quantize_ppm_ties_even(req_f64(b_uni, "ci95_low", domain)?)?,
        min_control_harm: min_ctrl_harm,
        leave_one_out_min_gain_ppm: loo_min_ppm,
        promoted,
    };
    ledger.verify_in_rust()?;
    Ok(ledger)
}

pub fn verify_master_receipt_json(
    bytes: &[u8],
    run_lean: bool,
    lean_bin_override: Option<&Path>,
) -> Result<VerifiedMasterReceipt, LabError> {
    let doc: Value = serde_json::from_slice(bytes).map_err(|e| {
        LabError::new(
            "invalid_receipt_json",
            format!("malformed receipt JSON: {e}"),
        )
    })?;
    let schema = doc
        .get("schema")
        .and_then(Value::as_str)
        .ok_or_else(|| LabError::new("missing_schema", "receipt missing 'schema' string"))?;
    if !SUPPORTED_MASTER_RECEIPT_SCHEMAS.contains(&schema) {
        return Err(LabError::new(
            "unsupported_receipt_schema",
            format!("unsupported receipt schema '{schema}'"),
        ));
    }
    let generated_utc = doc
        .get("generated_utc")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    let mut colab_teardown_verified = false;
    if let Some(gpu) = doc.get("colab_gpu_training") {
        let active = gpu
            .get("post_teardown_active_runtimes")
            .and_then(Value::as_u64)
            .ok_or_else(|| {
                LabError::new(
                    "missing_teardown_count",
                    "colab_gpu_training missing post_teardown_active_runtimes",
                )
            })?;
        let burn = gpu
            .get("post_teardown_burn_rate_ccu_per_hr")
            .and_then(Value::as_f64)
            .ok_or_else(|| {
                LabError::new(
                    "missing_burn_rate",
                    "colab_gpu_training missing post_teardown_burn_rate_ccu_per_hr",
                )
            })?;
        let ho_up = gpu
            .get("held_out_data_uploaded")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if active != 0 || burn != 0.0 {
            return Err(LabError::new(
                "gpu_teardown_unverified",
                format!("Colab teardown incomplete in receipt: active={active}, burn={burn}"),
            ));
        }
        if ho_up {
            return Err(LabError::new(
                "held_out_uploaded_to_gpu",
                "receipt indicates held-out data was uploaded during GPU training",
            ));
        }
        colab_teardown_verified = true;
    }

    let domains_obj = doc
        .get("domains")
        .and_then(Value::as_object)
        .ok_or_else(|| LabError::new("missing_domains", "receipt missing 'domains' object"))?;
    if domains_obj.is_empty() {
        return Err(LabError::new(
            "empty_domains",
            "receipt contains zero domains",
        ));
    }

    let mut ledgers = Vec::with_capacity(domains_obj.len());
    for (dom, entry) in domains_obj {
        ledgers.push(extract_ledger_from_domain_entry(dom, entry)?);
    }

    let lean_certificate = if run_lean {
        Some(verify_lean_ledgers(&ledgers, lean_bin_override)?)
    } else {
        None
    };

    Ok(VerifiedMasterReceipt {
        schema: schema.to_string(),
        generated_utc,
        ledgers,
        colab_teardown_verified,
        lean_certificate,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedStudyDirectory {
    pub files_verified: usize,
    pub stages: Vec<VerifiedStage>,
    pub domain_family_counts: BTreeMap<String, (usize, usize)>,
    pub master_receipt: VerifiedMasterReceipt,
}

/// Full pure-Rust study directory audit replacing Python `verify.py`:
/// 1. `SHA256SUMS` 1-to-1 inventory check (rejecting symlinks & untracked files).
/// 2. Chronological stage commitments (`design -> trained -> outcome` or `design -> outcome`).
/// 3. Disjoint parent-family split audit + post-decision target erasure + dev-only GPU upload check.
/// 4. Master receipt ledger audit + optional Lean 4 proof & negative-control verification.
pub fn verify_campaign_study_dir(
    root: &Path,
    run_lean: bool,
    lean_bin_override: Option<&Path>,
) -> Result<VerifiedStudyDirectory, LabError> {
    let files_verified = verify_complete_inventory(root)?;

    let stage_names: &[&str] = if root.join("checks/trained.sha256").is_file() {
        &["design", "trained", "outcome"]
    } else {
        &["design", "outcome"]
    };
    let stages = verify_chronological_stages(root, stage_names)?;

    // Check pre-decision features JSON if present
    let mut domain_family_counts = BTreeMap::new();
    let feats_json_path = root.join("inputs/campaign_features_only.json");
    if feats_json_path.is_file() {
        let feats_val: Value = serde_json::from_slice(
            &fs::read(&feats_json_path).map_err(|e| LabError::new("io_error", e.to_string()))?,
        )
        .map_err(|e| LabError::new("invalid_features_json", e.to_string()))?;
        verify_erased_post_decision_keys(&feats_val, DEFAULT_FORBIDDEN_POST_DECISION_KEYS)?;
        if let Some(items_arr) = feats_val.get("items").and_then(Value::as_array) {
            let mut split_items = Vec::with_capacity(items_arr.len());
            for row in items_arr {
                let dom = row.get("domain").and_then(Value::as_str).ok_or_else(|| {
                    LabError::new("missing_domain", "feature item missing domain")
                })?;
                let id = row.get("item_id").and_then(Value::as_str).ok_or_else(|| {
                    LabError::new("missing_item_id", "feature item missing item_id")
                })?;
                let fam = row.get("family").and_then(Value::as_str).ok_or_else(|| {
                    LabError::new("missing_family", "feature item missing family")
                })?;
                let sp = SplitRole::parse(row.get("split").and_then(Value::as_str).ok_or_else(
                    || LabError::new("missing_split", "feature item missing split"),
                )?)?;
                split_items.push(FamilySplitItem {
                    domain: dom.to_string(),
                    item_id: id.to_string(),
                    family: fam.to_string(),
                    split: sp,
                });
            }
            domain_family_counts = verify_disjoint_family_splits(&split_items)?;
        }
    }

    let dev_train_path = root.join("inputs/development_training.json");
    if dev_train_path.is_file() {
        let dev_val: Value = serde_json::from_slice(
            &fs::read(&dev_train_path).map_err(|e| LabError::new("io_error", e.to_string()))?,
        )
        .map_err(|e| LabError::new("invalid_dev_train_json", e.to_string()))?;
        if let Some(doms) = dev_val.get("domains").and_then(Value::as_object) {
            for (dom, rows_v) in doms {
                let arr = rows_v.as_array().ok_or_else(|| {
                    LabError::new("invalid_dev_train_domain", format!("{dom} must be array"))
                })?;
                verify_development_only_training_rows(arr, dom)?;
            }
        }
    }

    let receipt_path = if root.join("receipts/campaign_master_receipt.json").is_file() {
        root.join("receipts/campaign_master_receipt.json")
    } else {
        root.join("receipts/experiment_receipt.json")
    };
    let receipt_bytes = fs::read(&receipt_path).map_err(|e| {
        LabError::new(
            "missing_master_receipt",
            format!("cannot read {}: {e}", receipt_path.display()),
        )
    })?;
    let master_receipt = verify_master_receipt_json(&receipt_bytes, run_lean, lean_bin_override)?;

    Ok(VerifiedStudyDirectory {
        files_verified,
        stages,
        domain_family_counts,
        master_receipt,
    })
}
