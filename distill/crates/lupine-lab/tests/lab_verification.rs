//! Integration tests for `lupine-lab`: inventory, stage commitments, parent-family
//! leak guards, cluster-stratified bootstrap scoring, and Lean 4 receipt verification.

use lupine_lab::{
    bootstrap::{evaluate_domain_campaign, ItemDecisionTruth, ResampleMode},
    lean_receipt::{discover_lean_binary, verify_lean_ledgers},
    manifest::{
        seal_stage_commitment, verify_chronological_stages, verify_complete_inventory,
        write_sha256_manifest,
    },
    receipt::verify_campaign_study_dir,
    splits::{
        assign_family_split, verify_development_only_training_rows, verify_disjoint_family_splits,
        verify_erased_post_decision_keys, FamilySplitItem, SplitRole,
        DEFAULT_FORBIDDEN_POST_DECISION_KEYS,
    },
};
use serde_json::json;
use std::env;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let p = env::temp_dir().join(format!(
            "lupine-lab-test-{tag}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&p).unwrap();
        Self(p)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn family_splits_and_target_erasure_reject_leaks() {
    let r1 = assign_family_split("salt-v1", "elastic", "Cr-Fe");
    let r2 = assign_family_split("salt-v1", "elastic", "Cr-Fe");
    assert_eq!(r1, r2);

    let valid = vec![
        FamilySplitItem {
            domain: "elastic".into(),
            item_id: "m1".into(),
            family: "Cr-Fe".into(),
            split: SplitRole::Development,
        },
        FamilySplitItem {
            domain: "elastic".into(),
            item_id: "m2".into(),
            family: "Li-O-Ti".into(),
            split: SplitRole::HeldOut,
        },
    ];
    let counts = verify_disjoint_family_splits(&valid).unwrap();
    assert_eq!(counts.get("elastic"), Some(&(1, 1)));

    let mut leaked = valid.clone();
    leaked.push(FamilySplitItem {
        domain: "elastic".into(),
        item_id: "m3".into(),
        family: "Cr-Fe".into(),
        split: SplitRole::HeldOut,
    });
    assert_eq!(
        verify_disjoint_family_splits(&leaked).unwrap_err().code,
        "family_leak_detected"
    );

    let clean_features = json!({
        "items": [{"item_id": "m1", "features": [0.1, 0.2]}]
    });
    verify_erased_post_decision_keys(&clean_features, DEFAULT_FORBIDDEN_POST_DECISION_KEYS)
        .unwrap();

    let dirty_features = json!({
        "items": [{"item_id": "m1", "nested": {"cold_regret": 0.42}}]
    });
    assert_eq!(
        verify_erased_post_decision_keys(&dirty_features, DEFAULT_FORBIDDEN_POST_DECISION_KEYS)
            .unwrap_err()
            .code,
        "post_decision_field_leak"
    );

    let bad_train = vec![
        json!({"item_id": "a", "split": "development"}),
        json!({"item_id": "b", "split": "held_out"}),
    ];
    assert_eq!(
        verify_development_only_training_rows(&bad_train, "elastic")
            .unwrap_err()
            .code,
        "held_out_training_leak"
    );
}

#[test]
fn bootstrap_promotes_genuine_family_win_and_archives_negative_control() {
    let mut win_items = Vec::new();
    // 12 disjoint held-out chemical families: policy selects all 6 true consequential improvements,
    // controls miss them and pick 0-gain or slightly harmful families.
    for idx in 0..12usize {
        let is_good = idx < 6;
        win_items.push(ItemDecisionTruth {
            item_id: format!("item-{idx:02}"),
            family: format!("fam-{idx:02}"),
            admissible: true,
            consequential_disagreement: is_good,
            harm_if_purchased: !is_good,
            valid_when_purchased: true,
            gain_if_purchased: if is_good { 12.0 } else { -1.5 },
            loss_if_purchased: if is_good { 2.0 } else { 8.5 },
            loss_if_unpurchased: if is_good { 14.0 } else { 7.0 },
            selected_by_policy: is_good,
            selected_by_scale: idx % 2 == 1,
            selected_by_nearest: !is_good,
            selected_by_uniform: idx >= 6,
        });
    }
    // Add one shared abstention
    win_items.push(ItemDecisionTruth {
        item_id: "bad-scf".into(),
        family: "fam-abstain".into(),
        admissible: false,
        consequential_disagreement: false,
        harm_if_purchased: true,
        valid_when_purchased: false,
        gain_if_purchased: 0.0,
        loss_if_purchased: 0.0,
        loss_if_unpurchased: 0.0,
        selected_by_policy: false,
        selected_by_scale: false,
        selected_by_nearest: false,
        selected_by_uniform: false,
    });

    let eval_win = evaluate_domain_campaign(
        "synthetic_win",
        6,
        &win_items,
        ResampleMode::WholeFamilyCluster,
        2000,
        20261215,
    )
    .unwrap();
    assert!(eval_win.promoted);
    assert_eq!(eval_win.verdict, "PROMOTE");
    assert_eq!(eval_win.policy.abstentions, 1);
    assert_eq!(eval_win.policy.missed_consequential_disagreements, 0);
    assert_eq!(eval_win.policy.harmful_interventions, 0);
    eval_win.lean_ledger.verify_in_rust().unwrap();

    // Forged promotion flag must fail Rust ledger check immediately
    let mut forged = eval_win.lean_ledger.clone();
    forged.promoted = false;
    assert_eq!(
        forged.verify_in_rust().unwrap_err().code,
        "forged_promotion_verdict"
    );

    // Tie against simple_scale must archive as negative
    let mut tie_items = win_items.clone();
    for it in &mut tie_items {
        it.selected_by_scale = it.selected_by_policy;
    }
    let eval_tie = evaluate_domain_campaign(
        "synthetic_tie",
        6,
        &tie_items,
        ResampleMode::WholeFamilyCluster,
        2000,
        20261215,
    )
    .unwrap();
    assert!(!eval_tie.promoted);
    assert_eq!(eval_tie.verdict, "ARCHIVE_NEGATIVE");

    // If Lean 4 is installed on this host, verify both ledgers + negative controls in Lean!
    if let Some(lean_bin) = discover_lean_binary() {
        let cert = verify_lean_ledgers(
            &[eval_win.lean_ledger, eval_tie.lean_ledger],
            Some(&lean_bin),
        )
        .unwrap();
        assert_eq!(cert.domains_verified, 2);
        assert_eq!(cert.negative_controls_rejected, 2);
    }
}

#[test]
fn full_study_directory_lifecycle_and_tamper_detection() {
    let tmp = TempDir::new("study-lifecycle");
    let root = &tmp.0;
    fs::create_dir_all(root.join("inputs")).unwrap();
    fs::create_dir_all(root.join("receipts")).unwrap();

    fs::write(
        root.join("inputs/campaign_features_only.json"),
        serde_json::to_vec_pretty(&json!({
            "items": [
                {"domain": "d1", "item_id": "a", "family": "Cr", "split": "development", "features": [1.0]},
                {"domain": "d1", "item_id": "b", "family": "Ti", "split": "held_out", "features": [2.0]}
            ]
        }))
        .unwrap(),
    )
    .unwrap();
    fs::write(
        root.join("inputs/development_training.json"),
        serde_json::to_vec_pretty(&json!({
            "domains": {
                "d1": [{"item_id": "a", "split": "development"}]
            }
        }))
        .unwrap(),
    )
    .unwrap();

    seal_stage_commitment(
        root,
        "design",
        "2026-12-15T05:00:00Z",
        &[
            "inputs/campaign_features_only.json".into(),
            "inputs/development_training.json".into(),
        ],
    )
    .unwrap();

    let items = vec![
        ItemDecisionTruth {
            item_id: "b1".into(),
            family: "Ti".into(),
            admissible: true,
            consequential_disagreement: true,
            harm_if_purchased: false,
            valid_when_purchased: true,
            gain_if_purchased: 5.0,
            loss_if_purchased: 1.0,
            loss_if_unpurchased: 6.0,
            selected_by_policy: true,
            selected_by_scale: true,
            selected_by_nearest: true,
            selected_by_uniform: false,
        },
        ItemDecisionTruth {
            item_id: "b2".into(),
            family: "Zr".into(),
            admissible: true,
            consequential_disagreement: false,
            harm_if_purchased: true,
            valid_when_purchased: true,
            gain_if_purchased: -2.0,
            loss_if_purchased: 4.0,
            loss_if_unpurchased: 2.0,
            selected_by_policy: false,
            selected_by_scale: false,
            selected_by_nearest: false,
            selected_by_uniform: true,
        },
    ];
    let eval = evaluate_domain_campaign("d1", 1, &items, ResampleMode::WholeFamilyCluster, 500, 42)
        .unwrap();

    fs::write(
        root.join("receipts/experiment_receipt.json"),
        serde_json::to_vec_pretty(&json!({
            "schema": "dev.lupine.experiment-receipt/v1",
            "generated_utc": "2026-12-15T05:10:00Z",
            "domains": {
                "d1": eval
            }
        }))
        .unwrap(),
    )
    .unwrap();

    seal_stage_commitment(
        root,
        "outcome",
        "2026-12-15T05:10:00Z",
        &[
            "checks/design.sha256".into(),
            "receipts/experiment_receipt.json".into(),
        ],
    )
    .unwrap();
    write_sha256_manifest(root).unwrap();

    let verified = verify_campaign_study_dir(root, false, None).unwrap();
    assert_eq!(verified.stages.len(), 2);
    assert_eq!(verified.master_receipt.ledgers.len(), 1);
    assert!(verify_complete_inventory(root).is_ok());

    // Tamper check 1: creating an untracked file fails inventory check
    fs::write(root.join("untracked.txt"), b"rogue").unwrap();
    assert_eq!(
        verify_complete_inventory(root).unwrap_err().code,
        "inventory_mismatch"
    );
    fs::remove_file(root.join("untracked.txt")).unwrap();

    // Tamper check 2: non-monotonic stage clock fails stage chronology check
    fs::write(root.join("checks/outcome.utc"), "2026-12-15T04:59:59Z\n").unwrap();
    assert_eq!(
        verify_chronological_stages(root, &["design", "outcome"])
            .unwrap_err()
            .code,
        "stage_chronology_violation"
    );
}
