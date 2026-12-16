//! Deterministic parent-material / chemical-system splitters and anti-leakage guards.

use crate::LabError;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SplitRole {
    Development,
    HeldOut,
}

impl SplitRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Development => "development",
            Self::HeldOut => "held_out",
        }
    }

    pub fn parse(s: &str) -> Result<Self, LabError> {
        match s {
            "development" => Ok(Self::Development),
            "held_out" => Ok(Self::HeldOut),
            other => Err(LabError::new(
                "invalid_split_role",
                format!("expected 'development' or 'held_out', got '{other}'"),
            )),
        }
    }
}

/// Deterministic parent-family hash splitter:
/// big-endian u32 prefix of `SHA-256("{salt}:{domain}:{family_key}")` modulo 2.
pub fn assign_family_split(salt: &str, domain: &str, family_key: &str) -> SplitRole {
    let msg = format!("{salt}:{domain}:{family_key}");
    let digest = Sha256::digest(msg.as_bytes());
    let head = u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]]);
    if head % 2 == 0 {
        SplitRole::Development
    } else {
        SplitRole::HeldOut
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FamilySplitItem {
    pub domain: String,
    pub item_id: String,
    pub family: String,
    pub split: SplitRole,
}

pub fn verify_disjoint_family_splits(
    items: &[FamilySplitItem],
) -> Result<BTreeMap<String, (usize, usize)>, LabError> {
    if items.is_empty() {
        return Err(LabError::new(
            "empty_split_items",
            "zero items provided for split audit",
        ));
    }
    let mut dev_fams: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut ho_fams: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut seen_ids: BTreeSet<(&str, &str)> = BTreeSet::new();

    for it in items {
        if !seen_ids.insert((it.domain.as_str(), it.item_id.as_str())) {
            return Err(LabError::new(
                "duplicate_item_id",
                format!("duplicate item '{}' in domain '{}'", it.item_id, it.domain),
            ));
        }
        if it.family.trim().is_empty() {
            return Err(LabError::new(
                "empty_family_key",
                format!("item '{}' has empty parent family key", it.item_id),
            ));
        }
        match it.split {
            SplitRole::Development => {
                dev_fams
                    .entry(it.domain.clone())
                    .or_default()
                    .insert(it.family.clone());
            }
            SplitRole::HeldOut => {
                ho_fams
                    .entry(it.domain.clone())
                    .or_default()
                    .insert(it.family.clone());
            }
        }
    }

    let all_domains: BTreeSet<String> = dev_fams.keys().chain(ho_fams.keys()).cloned().collect();
    let mut counts = BTreeMap::new();
    for dom in all_domains {
        let d = dev_fams.get(&dom).ok_or_else(|| {
            LabError::new(
                "missing_development_split",
                format!("domain '{dom}' has 0 development families"),
            )
        })?;
        let h = ho_fams.get(&dom).ok_or_else(|| {
            LabError::new(
                "missing_held_out_split",
                format!("domain '{dom}' has 0 held-out families"),
            )
        })?;
        let overlap: Vec<&String> = d.intersection(h).collect();
        if !overlap.is_empty() {
            return Err(LabError::new(
                "family_leak_detected",
                format!("domain '{dom}' leaks parent families across splits: {overlap:?}"),
            ));
        }
        counts.insert(dom, (d.len(), h.len()));
    }
    Ok(counts)
}

pub const DEFAULT_FORBIDDEN_POST_DECISION_KEYS: &[&str] = &[
    "resolve_target",
    "harm_target",
    "net_gain_target",
    "e_ticks",
    "f_ticks",
    "regret",
    "cold_regret",
    "cold_range",
    "cold_evals",
    "reference_target",
    "ground_truth",
];

/// Recursively inspects a JSON structure to ensure zero forbidden post-decision
/// or reference target keys survive in pre-decision feature payloads.
pub fn verify_erased_post_decision_keys(
    value: &Value,
    forbidden_keys: &[&str],
) -> Result<(), LabError> {
    let forbidden: BTreeSet<&str> = forbidden_keys.iter().copied().collect();
    fn walk(v: &Value, forbidden: &BTreeSet<&str>, path: &str) -> Result<(), LabError> {
        match v {
            Value::Object(map) => {
                for (k, child) in map {
                    if forbidden.contains(k.as_str()) {
                        return Err(LabError::new(
                            "post_decision_field_leak",
                            format!("forbidden target/post-decision key '{k}' found at {path}"),
                        ));
                    }
                    let next = format!("{path}.{k}");
                    walk(child, forbidden, &next)?;
                }
            }
            Value::Array(arr) => {
                for (i, child) in arr.iter().enumerate() {
                    let next = format!("{path}[{i}]");
                    walk(child, forbidden, &next)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
    walk(value, &forbidden, "$")
}

/// Ensures every record in a GPU training table belongs strictly to `development`.
pub fn verify_development_only_training_rows(
    rows: &[Value],
    domain: &str,
) -> Result<usize, LabError> {
    if rows.is_empty() {
        return Err(LabError::new(
            "empty_training_domain",
            format!("training domain '{domain}' has zero rows"),
        ));
    }
    for (idx, r) in rows.iter().enumerate() {
        let sp = r.get("split").and_then(Value::as_str).ok_or_else(|| {
            LabError::new(
                "missing_split_tag",
                format!("{domain}[{idx}] missing string 'split' field"),
            )
        })?;
        if sp != "development" {
            return Err(LabError::new(
                "held_out_training_leak",
                format!("{domain}[{idx}] has non-development split '{sp}' in training payload"),
            ));
        }
    }
    Ok(rows.len())
}

pub fn verify_zero_negative_control_overlap(
    candidate_digests: &BTreeSet<String>,
    locked_control_digests: &BTreeSet<String>,
) -> Result<(), LabError> {
    if locked_control_digests.is_empty() {
        return Err(LabError::new(
            "empty_negative_controls",
            "locked negative-control digest set cannot be empty",
        ));
    }
    let overlap: Vec<&String> = candidate_digests
        .intersection(locked_control_digests)
        .collect();
    if !overlap.is_empty() {
        return Err(LabError::new(
            "negative_control_overlap",
            format!("study inputs overlap locked negative-control digests: {overlap:?}"),
        ));
    }
    Ok(())
}
