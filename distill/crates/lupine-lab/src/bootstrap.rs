//! Deterministic fixed-budget outcome scorer, `SplitMix64` cluster-stratified
//! bootstrap confidence intervals, leave-one-family-out robustness diagnostics,
//! and 4-part prespecified promotion gate (`PROMOTE` vs `ARCHIVE_NEGATIVE`).

use crate::lean_receipt::ConcreteDomainLedger;
use crate::LabError;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Exact parts-per-million (`10^6`) integer rounding with ties-to-even.
pub fn quantize_ppm_ties_even(x: f64) -> Result<i64, LabError> {
    let scaled = x * 1_000_000.0;
    if !scaled.is_finite() || scaled.abs() > 4.0e15 {
        return Err(LabError::new(
            "ppm_overflow",
            format!("value cannot be represented in i64 ppm: {x}"),
        ));
    }
    Ok(scaled.round_ties_even() as i64)
}

/// Portable, deterministic 64-bit `SplitMix64` PRNG with unbiased bounded draws.
#[derive(Clone, Debug)]
pub struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }

    pub fn gen_range(&mut self, upper_exclusive: usize) -> usize {
        assert!(upper_exclusive > 0, "upper_exclusive must be > 0");
        let n = upper_exclusive as u64;
        let threshold = n.wrapping_neg() % n;
        loop {
            let r = self.next_u64();
            let prod = (r as u128) * (n as u128);
            if (prod as u64) >= threshold {
                return (prod >> 64) as usize;
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResampleMode {
    /// Resample entire parent chemical-system / family clusters with replacement.
    WholeFamilyCluster,
    /// Resample items within `stratum:` prefix strata (`stratum:unique_family`).
    StratifiedByPrefix,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ItemDecisionTruth {
    pub item_id: String,
    pub family: String,
    pub admissible: bool,
    pub consequential_disagreement: bool,
    pub harm_if_purchased: bool,
    pub valid_when_purchased: bool,
    pub gain_if_purchased: f64,
    pub loss_if_purchased: f64,
    pub loss_if_unpurchased: f64,
    pub selected_by_policy: bool,
    pub selected_by_scale: bool,
    pub selected_by_nearest: bool,
    pub selected_by_uniform: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MethodOutcomeSummary {
    pub total_cases: usize,
    pub abstentions: usize,
    pub admissible_cases: usize,
    pub purchased_cases: usize,
    pub unpurchased_cases: usize,
    pub total_consequential_disagreements: usize,
    pub caught_consequential_disagreements: usize,
    pub missed_consequential_disagreements: usize,
    pub harmful_interventions: usize,
    pub reference_calls_spent: usize,
    pub usable_validated_results: usize,
    pub usable_results_per_reference_call: f64,
    pub mean_primary_loss: f64,
    pub mean_saving_over_no_purchase: f64,
    pub helpful_gain_total: f64,
    pub harmful_loss_total: f64,
    pub net_saving_total: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PairedControlComparison {
    pub mean_gain: f64,
    pub ci95_low: f64,
    pub ci95_high: f64,
    pub leave_one_family_out_min: f64,
    pub most_favorable_family: String,
    pub policy_helped_cases: usize,
    pub policy_harmed_cases: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DomainCampaignEvaluation {
    pub domain: String,
    pub verdict: String,
    pub promoted: bool,
    pub budget_cap: usize,
    pub policy: MethodOutcomeSummary,
    pub simple_scale: MethodOutcomeSummary,
    pub nearest_example: MethodOutcomeSummary,
    pub fixed_budget_uniform: MethodOutcomeSummary,
    pub vs_simple_scale: PairedControlComparison,
    pub vs_nearest_example: PairedControlComparison,
    pub vs_fixed_budget_uniform: PairedControlComparison,
    pub vs_uniform_expectation_mean_gain: f64,
    pub by_family_policy: BTreeMap<String, MethodOutcomeSummary>,
    pub failed_promotion_gates: Vec<String>,
    pub lean_ledger: ConcreteDomainLedger,
}

#[derive(Clone, Copy)]
enum Arm {
    Policy,
    Scale,
    Nearest,
    Uniform,
}

impl ItemDecisionTruth {
    fn selected(&self, arm: Arm) -> bool {
        match arm {
            Arm::Policy => self.selected_by_policy,
            Arm::Scale => self.selected_by_scale,
            Arm::Nearest => self.selected_by_nearest,
            Arm::Uniform => self.selected_by_uniform,
        }
    }
}

fn summarize_arm(items: &[ItemDecisionTruth], arm: Arm) -> Result<MethodOutcomeSummary, LabError> {
    let total_cases = items.len();
    let mut abstentions = 0usize;
    let mut admissible_cases = 0usize;
    let mut purchased_cases = 0usize;
    let mut unpurchased_cases = 0usize;
    let mut total_dis = 0usize;
    let mut caught_dis = 0usize;
    let mut missed_dis = 0usize;
    let mut harmful = 0usize;
    let mut failed_purchased = 0usize;
    let mut helpful_gain = 0.0f64;
    let mut harmful_loss = 0.0f64;
    let mut net_saving = 0.0f64;
    let mut loss_sum = 0.0f64;

    for it in items {
        if !it.gain_if_purchased.is_finite()
            || !it.loss_if_purchased.is_finite()
            || !it.loss_if_unpurchased.is_finite()
        {
            return Err(LabError::new(
                "non_finite_truth",
                format!("item '{}' contains non-finite outcome scalar", it.item_id),
            ));
        }
        if !it.admissible {
            if it.selected(arm) {
                return Err(LabError::new(
                    "inadmissible_item_selected",
                    format!(
                        "inadmissible item '{}' was selected instead of Abstained",
                        it.item_id
                    ),
                ));
            }
            abstentions += 1;
            continue;
        }
        admissible_cases += 1;
        if it.consequential_disagreement {
            total_dis += 1;
        }
        if it.selected(arm) {
            purchased_cases += 1;
            if it.consequential_disagreement {
                caught_dis += 1;
            }
            if it.harm_if_purchased {
                harmful += 1;
            }
            if !it.valid_when_purchased {
                failed_purchased += 1;
            }
            let g = it.gain_if_purchased;
            if g > 0.0 {
                helpful_gain += g;
            } else if g < 0.0 {
                harmful_loss += -g;
            }
            net_saving += g;
            loss_sum += it.loss_if_purchased;
        } else {
            unpurchased_cases += 1;
            if it.consequential_disagreement {
                missed_dis += 1;
            }
            loss_sum += it.loss_if_unpurchased;
        }
    }

    let ref_calls = total_cases + purchased_cases;
    // Usable validated items: admissible items that neither missed a consequential disagreement
    // nor suffered a harmful/failed purchased intervention.
    let bad_purchased = harmful.max(failed_purchased);
    let usable = admissible_cases.saturating_sub(missed_dis + bad_purchased);

    Ok(MethodOutcomeSummary {
        total_cases,
        abstentions,
        admissible_cases,
        purchased_cases,
        unpurchased_cases,
        total_consequential_disagreements: total_dis,
        caught_consequential_disagreements: caught_dis,
        missed_consequential_disagreements: missed_dis,
        harmful_interventions: harmful,
        reference_calls_spent: ref_calls,
        usable_validated_results: usable,
        usable_results_per_reference_call: (usable as f64) / (ref_calls.max(1) as f64),
        mean_primary_loss: loss_sum / (admissible_cases.max(1) as f64),
        mean_saving_over_no_purchase: net_saving / (admissible_cases.max(1) as f64),
        helpful_gain_total: helpful_gain,
        harmful_loss_total: harmful_loss,
        net_saving_total: net_saving,
    })
}

fn linear_quantile(sorted: &[f64], q: f64) -> f64 {
    assert!(!sorted.is_empty());
    if sorted.len() == 1 {
        return sorted[0];
    }
    let pos = q.clamp(0.0, 1.0) * ((sorted.len() - 1) as f64);
    let lo = pos.floor() as usize;
    let hi = pos.ceil() as usize;
    let frac = pos - (lo as f64);
    sorted[lo] * (1.0 - frac) + sorted[hi] * frac
}

pub fn evaluate_domain_campaign(
    domain: &str,
    budget_cap: usize,
    items: &[ItemDecisionTruth],
    resample_mode: ResampleMode,
    n_draws: usize,
    seed: u64,
) -> Result<DomainCampaignEvaluation, LabError> {
    if items.is_empty() {
        return Err(LabError::new("empty_items", "cannot evaluate empty domain"));
    }
    if n_draws < 100 {
        return Err(LabError::new(
            "too_few_bootstrap_draws",
            "n_draws must be >= 100",
        ));
    }

    let pol = summarize_arm(items, Arm::Policy)?;
    let sca = summarize_arm(items, Arm::Scale)?;
    let nea = summarize_arm(items, Arm::Nearest)?;
    let uni = summarize_arm(items, Arm::Uniform)?;

    for (label, s) in [
        ("policy", &pol),
        ("scale", &sca),
        ("nearest", &nea),
        ("uniform", &uni),
    ] {
        if s.purchased_cases > budget_cap {
            return Err(LabError::new(
                "budget_cap_exceeded",
                format!(
                    "{domain}/{label}: purchased {} > budget_cap {budget_cap}",
                    s.purchased_cases
                ),
            ));
        }
        if s.abstentions != pol.abstentions {
            return Err(LabError::new(
                "abstention_mismatch",
                format!("{domain}/{label}: abstention count differs from policy"),
            ));
        }
    }

    let adm: Vec<&ItemDecisionTruth> = items.iter().filter(|r| r.admissible).collect();
    if adm.is_empty() {
        return Err(LabError::new(
            "zero_admissible",
            format!("{domain} has 0 admissible cases"),
        ));
    }
    let n_adm = adm.len();

    let arm_vec = |arm: Arm| -> Vec<f64> {
        adm.iter()
            .map(|r| {
                if r.selected(arm) {
                    r.gain_if_purchased
                } else {
                    0.0
                }
            })
            .collect()
    };
    let g_pol = arm_vec(Arm::Policy);
    let g_sca = arm_vec(Arm::Scale);
    let g_nea = arm_vec(Arm::Nearest);
    let g_uni = arm_vec(Arm::Uniform);

    let mut rng = SplitMix64::new(seed);
    let mut boot_pol = vec![0.0f64; n_draws];
    let mut boot_sca = vec![0.0f64; n_draws];
    let mut boot_nea = vec![0.0f64; n_draws];
    let mut boot_uni = vec![0.0f64; n_draws];

    match resample_mode {
        ResampleMode::StratifiedByPrefix => {
            let mut strata: BTreeMap<String, Vec<usize>> = BTreeMap::new();
            for (i, r) in adm.iter().enumerate() {
                let st = r.family.split(':').next().unwrap_or(&r.family).to_string();
                strata.entry(st).or_default().push(i);
            }
            for idxs in strata.values() {
                let m = idxs.len();
                for d in 0..n_draws {
                    for _ in 0..m {
                        let pick = idxs[rng.gen_range(m)];
                        boot_pol[d] += g_pol[pick];
                        boot_sca[d] += g_sca[pick];
                        boot_nea[d] += g_nea[pick];
                        boot_uni[d] += g_uni[pick];
                    }
                }
            }
            for d in 0..n_draws {
                let den = n_adm as f64;
                boot_pol[d] /= den;
                boot_sca[d] /= den;
                boot_nea[d] /= den;
                boot_uni[d] /= den;
            }
        }
        ResampleMode::WholeFamilyCluster => {
            let mut clusters: BTreeMap<String, Vec<usize>> = BTreeMap::new();
            for (i, r) in adm.iter().enumerate() {
                clusters.entry(r.family.clone()).or_default().push(i);
            }
            let fam_list: Vec<(&String, &Vec<usize>)> = clusters.iter().collect();
            let k_fams = fam_list.len();
            let c_cnt: Vec<f64> = fam_list.iter().map(|(_, ix)| ix.len() as f64).collect();
            let sum_cluster = |v: &[f64]| -> Vec<f64> {
                fam_list
                    .iter()
                    .map(|(_, ix)| ix.iter().map(|&i| v[i]).sum())
                    .collect()
            };
            let cp = sum_cluster(&g_pol);
            let cs = sum_cluster(&g_sca);
            let cn = sum_cluster(&g_nea);
            let cu = sum_cluster(&g_uni);

            for d in 0..n_draws {
                let mut denom = 0.0f64;
                let mut sp = 0.0f64;
                let mut ss = 0.0f64;
                let mut sn = 0.0f64;
                let mut su = 0.0f64;
                for _ in 0..k_fams {
                    let pick = rng.gen_range(k_fams);
                    denom += c_cnt[pick];
                    sp += cp[pick];
                    ss += cs[pick];
                    sn += cn[pick];
                    su += cu[pick];
                }
                let den = denom.max(1.0);
                boot_pol[d] = sp / den;
                boot_sca[d] = ss / den;
                boot_nea[d] = sn / den;
                boot_uni[d] = su / den;
            }
        }
    }

    let build_comp = |g_ctrl: &[f64], b_ctrl: &[f64]| -> PairedControlComparison {
        let diffs: Vec<f64> = g_pol
            .iter()
            .zip(g_ctrl.iter())
            .map(|(&p, &c)| p - c)
            .collect();
        let mean_gain = diffs.iter().sum::<f64>() / (n_adm as f64);
        let mut b_diffs: Vec<f64> = boot_pol
            .iter()
            .zip(b_ctrl.iter())
            .map(|(&p, &c)| p - c)
            .collect();
        b_diffs.sort_by(|a, b| a.total_cmp(b));
        let ci95_low = linear_quantile(&b_diffs, 0.025);
        let ci95_high = linear_quantile(&b_diffs, 0.975);

        let total_diff: f64 = diffs.iter().sum();
        let mut loo_min = mean_gain;
        let mut most_fav = String::from("none");
        match resample_mode {
            ResampleMode::StratifiedByPrefix => {
                if n_adm > 1 {
                    loo_min = f64::INFINITY;
                    for (i, r) in adm.iter().enumerate() {
                        let val = (total_diff - diffs[i]) / ((n_adm - 1) as f64);
                        if val < loo_min {
                            loo_min = val;
                            most_fav = r.item_id.clone();
                        }
                    }
                }
            }
            ResampleMode::WholeFamilyCluster => {
                let mut by_fam: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
                for (i, r) in adm.iter().enumerate() {
                    by_fam.entry(r.family.as_str()).or_default().push(i);
                }
                if by_fam.len() > 1 {
                    loo_min = f64::INFINITY;
                    for (fam, ix) in by_fam {
                        let rem = n_adm - ix.len();
                        if rem > 0 {
                            let fam_sum: f64 = ix.iter().map(|&i| diffs[i]).sum();
                            let val = (total_diff - fam_sum) / (rem as f64);
                            if val < loo_min {
                                loo_min = val;
                                most_fav = fam.to_string();
                            }
                        }
                    }
                }
            }
        }
        PairedControlComparison {
            mean_gain,
            ci95_low,
            ci95_high,
            leave_one_family_out_min: loo_min,
            most_favorable_family: most_fav,
            policy_helped_cases: diffs.iter().filter(|&&d| d > 1e-9).count(),
            policy_harmed_cases: diffs.iter().filter(|&&d| d < -1e-9).count(),
        }
    };

    let vs_sca = build_comp(&g_sca, &boot_sca);
    let vs_nea = build_comp(&g_nea, &boot_nea);
    let vs_uni = build_comp(&g_uni, &boot_uni);

    let frac_bought = (pol.purchased_cases as f64) / (n_adm as f64);
    let uni_exp_gain: f64 = g_pol
        .iter()
        .zip(adm.iter())
        .map(|(&gp, r)| gp - frac_bought * r.gain_if_purchased)
        .sum::<f64>()
        / (n_adm as f64);

    let mut by_fam_items: BTreeMap<String, Vec<ItemDecisionTruth>> = BTreeMap::new();
    for it in items {
        let key = match resample_mode {
            ResampleMode::StratifiedByPrefix => it
                .family
                .split(':')
                .next()
                .unwrap_or(&it.family)
                .to_string(),
            ResampleMode::WholeFamilyCluster => it.family.clone(),
        };
        by_fam_items.entry(key).or_default().push(it.clone());
    }
    let mut by_family_policy = BTreeMap::new();
    for (fam, f_items) in by_fam_items {
        by_family_policy.insert(fam, summarize_arm(&f_items, Arm::Policy)?);
    }

    let helpful_ppm = quantize_ppm_ties_even(pol.helpful_gain_total)?;
    let harmful_ppm = quantize_ppm_ties_even(pol.harmful_loss_total)?;
    let net_ppm = helpful_ppm - harmful_ppm;
    let ci_sca_ppm = quantize_ppm_ties_even(vs_sca.ci95_low)?;
    let ci_nea_ppm = quantize_ppm_ties_even(vs_nea.ci95_low)?;
    let ci_uni_ppm = quantize_ppm_ties_even(vs_uni.ci95_low)?;
    let loo_min_ppm = [
        quantize_ppm_ties_even(vs_sca.leave_one_family_out_min)?,
        quantize_ppm_ties_even(vs_nea.leave_one_family_out_min)?,
        quantize_ppm_ties_even(vs_uni.leave_one_family_out_min)?,
    ]
    .into_iter()
    .min()
    .unwrap_or(0);
    let min_ctrl_harm = sca.harmful_interventions.min(nea.harmful_interventions);

    let promoted = ci_sca_ppm > 0
        && ci_nea_ppm > 0
        && ci_uni_ppm > 0
        && pol.harmful_interventions <= min_ctrl_harm + 1
        && loo_min_ppm > 0;

    let mut failed_gates = Vec::new();
    if ci_sca_ppm <= 0 {
        failed_gates.push(format!(
            "ci95_low_vs_simple_scale <= 0 ({:.6})",
            vs_sca.ci95_low
        ));
    }
    if ci_nea_ppm <= 0 {
        failed_gates.push(format!(
            "ci95_low_vs_nearest_example <= 0 ({:.6})",
            vs_nea.ci95_low
        ));
    }
    if ci_uni_ppm <= 0 {
        failed_gates.push(format!(
            "ci95_low_vs_fixed_budget_uniform <= 0 ({:.6})",
            vs_uni.ci95_low
        ));
    }
    if pol.harmful_interventions > min_ctrl_harm + 1 {
        failed_gates.push(format!(
            "harmful_interventions ({}) > min_control_harm + 1 ({})",
            pol.harmful_interventions,
            min_ctrl_harm + 1
        ));
    }
    if loo_min_ppm <= 0 {
        failed_gates.push(format!(
            "leave_one_family_out_min_gain <= 0 ({:.6})",
            (loo_min_ppm as f64) / 1e6
        ));
    }

    let lean_ledger = ConcreteDomainLedger {
        domain: domain.to_string(),
        total_cases: pol.total_cases,
        abstained_cases: pol.abstentions,
        admissible_cases: pol.admissible_cases,
        budget_cap,
        purchased_cases: pol.purchased_cases,
        unpurchased_cases: pol.unpurchased_cases,
        total_disagreements: pol.total_consequential_disagreements,
        caught_disagreements: pol.caught_consequential_disagreements,
        missed_disagreements: pol.missed_consequential_disagreements,
        harmful_interventions: pol.harmful_interventions,
        helpful_gain_ppm: helpful_ppm,
        harmful_loss_ppm: harmful_ppm,
        net_saving_ppm: net_ppm,
        ci_low_vs_scale_ppm: ci_sca_ppm,
        ci_low_vs_nearest_ppm: ci_nea_ppm,
        ci_low_vs_uniform_ppm: ci_uni_ppm,
        min_control_harm: min_ctrl_harm,
        leave_one_out_min_gain_ppm: loo_min_ppm,
        promoted,
    };
    lean_ledger.verify_in_rust()?;

    Ok(DomainCampaignEvaluation {
        domain: domain.to_string(),
        verdict: if promoted {
            "PROMOTE".to_string()
        } else {
            "ARCHIVE_NEGATIVE".to_string()
        },
        promoted,
        budget_cap,
        policy: pol,
        simple_scale: sca,
        nearest_example: nea,
        fixed_budget_uniform: uni,
        vs_simple_scale: vs_sca,
        vs_nearest_example: vs_nea,
        vs_fixed_budget_uniform: vs_uni,
        vs_uniform_expectation_mean_gain: uni_exp_gain,
        by_family_policy,
        failed_promotion_gates: failed_gates,
        lean_ledger,
    })
}
