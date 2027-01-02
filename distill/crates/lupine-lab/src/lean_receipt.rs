//! Pure-Rust Lean 4 (`v4.35.0`) receipt certificate emitter, compiler runner,
//! axiom auditor, and forged-verdict / budget-overflow negative-control verifier.

use crate::LabError;
use serde::{Deserialize, Serialize};
use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub const DEFAULT_LEAN_TOOLCHAIN: &str = "leanprover/lean4:v4.35.0\n";

pub const AMBIGUITY_RECEIPT_LEAN_CORE: &str = r#"import Std

namespace Lupine.AmbiguityReceipt
open Std Lean.Grind

def iabs (x : Int) : Int :=
  if x ≥ 0 then x else -x

theorem pooling_obstruction_with_ticks
    (y1_2 y2_2 u1_2 u2_2 pred_2 tol_2 half_tick : Int)
    (h_round1 : iabs (u1_2 - y1_2) ≤ half_tick)
    (h_round2 : iabs (u2_2 - y2_2) ≤ half_tick)
    (h_sep : iabs (y1_2 - y2_2) > 2 * tol_2 + 2 * half_tick) :
    iabs (pred_2 - u1_2) > tol_2 ∨ iabs (pred_2 - u2_2) > tol_2 := by
  unfold iabs at *
  grind

theorem parallelogram_sq_int (z a b : Int) :
    2 * ((z - a) * (z - a) + (z - b) * (z - b)) =
      (a - b) * (a - b) + (2 * z - a - b) * (2 * z - a - b) := by
  grind

theorem sq_nonneg_int (x : Int) : 0 ≤ x * x := by
  by_cases h : 0 ≤ x
  · exact Int.mul_nonneg h h
  · have hn : 0 ≤ -x := by omega
    have hm : (-x) * (-x) = x * x := by grind
    rw [← hm]
    exact Int.mul_nonneg hn hn

def sumSqDiff : List Int → List Int → Int
  | [], [] => 0
  | x :: xs, y :: ys => (x - y) * (x - y) + sumSqDiff xs ys
  | _, _ => 0

theorem sumSqDiff_lower_bound :
    ∀ (z a b : List Int),
      z.length = a.length →
      a.length = b.length →
      2 * (sumSqDiff z a + sumSqDiff z b) ≥ sumSqDiff a b
  | [], [], [], _, _ => by simp [sumSqDiff]
  | z0 :: zs, a0 :: as_, b0 :: bs, hza, hab => by
      simp [List.length_cons] at hza hab
      have ih := sumSqDiff_lower_bound zs as_ bs hza hab
      have hcomp := parallelogram_sq_int z0 a0 b0
      have hsq := sq_nonneg_int (2 * z0 - a0 - b0)
      simp [sumSqDiff]
      omega

theorem vector_rms_pooling_obstruction
    (z a b : List Int) (tol_sq_sum : Int)
    (hza : z.length = a.length)
    (hab : a.length = b.length)
    (h_sep : sumSqDiff a b > 4 * tol_sq_sum) :
    sumSqDiff z a > tol_sq_sum ∨ sumSqDiff z b > tol_sq_sum := by
  have hlb := sumSqDiff_lower_bound z a b hza hab
  omega

theorem born_c11_projection_exact_saving
    (c11_prior obs_low c12_true c11_true : Int)
    (h_obs : obs_low ≤ c12_true)
    (h_born : c12_true ≤ c11_true)
    (h_viol : c11_prior < obs_low) :
    iabs (c11_prior - c11_true) - iabs (obs_low - c11_true) = obs_low - c11_prior ∧
      obs_low - c11_prior > 0 := by
  unfold iabs
  repeat (first | split | omega)

theorem shifted_refusal_threshold_sound
    (d_true d_ptx tau eps : Int)
    (h_tol : iabs (d_ptx - d_true) ≤ eps) :
    (d_true ≤ tau → d_ptx ≤ tau + eps) ∧
    (d_true > tau + 2 * eps → d_ptx > tau + eps) := by
  unfold iabs at h_tol
  constructor <;> intro h <;> split at h_tol <;> omega

def gatedBarrier (d_ptx tau_shifted barrier : Int) : Int :=
  if d_ptx > tau_shifted then 0 else barrier

theorem causal_refusal_zero_leakage
    (d_ptx tau_shifted barrier : Int) :
    (d_ptx > tau_shifted → gatedBarrier d_ptx tau_shifted barrier = 0) ∧
    (d_ptx ≤ tau_shifted → gatedBarrier d_ptx tau_shifted barrier = barrier) := by
  unfold gatedBarrier
  constructor <;> intro h
  · simp [h]
  · have hnot : ¬ (d_ptx > tau_shifted) := by omega
    simp [hnot]

theorem fp32_supercell_barrier_erasure_witness :
    let e_min_uev : Int := -550000000000
    let e_sad_uev : Int := -549999975000
    let fp32_grid_uev : Int := -550000000000
    let half_ulp_fp32_uev : Int := 31250
    iabs (fp32_grid_uev - e_min_uev) ≤ half_ulp_fp32_uev ∧
    iabs (fp32_grid_uev - e_sad_uev) ≤ half_ulp_fp32_uev ∧
    e_sad_uev - e_min_uev = 25000 ∧
    fp32_grid_uev - fp32_grid_uev = 0 := by
  decide

def secondDiffNum (ePlus eZero eMinus : Int) : Int :=
  ePlus - 2 * eZero + eMinus

theorem secondDiffNum_error_le_four_eps
    (ePlus eZero eMinus qPlus qZero qMinus eps : Int)
    (hPlus : iabs (qPlus - ePlus) ≤ eps)
    (hZero : iabs (qZero - eZero) ≤ eps)
    (hMinus : iabs (qMinus - eMinus) ≤ eps) :
    iabs (secondDiffNum qPlus qZero qMinus - secondDiffNum ePlus eZero eMinus) ≤ 4 * eps := by
  unfold iabs secondDiffNum at *
  repeat (first | split at * | omega)

theorem fp32_finite_strain_48gpa_witness :
    let e0_nev : Int := -1000000000000
    let half_ulp_nev : Int := 30518
    let num_err_nev : Int :=
      secondDiffNum (e0_nev + half_ulp_nev) (e0_nev - half_ulp_nev) (e0_nev + half_ulp_nev) -
        secondDiffNum e0_nev e0_nev e0_nev
    num_err_nev = 4 * half_ulp_nev ∧
      (num_err_nev * 160217) / 405000 > 48000 := by
  decide

structure DomainLedger where
  totalCases : Nat
  abstainedCases : Nat
  admissibleCases : Nat
  budgetCap : Nat
  purchasedCases : Nat
  unpurchasedCases : Nat
  totalDisagreements : Nat
  caughtDisagreements : Nat
  missedDisagreements : Nat
  harmfulInterventions : Nat
  helpfulGainPpm : Int
  harmfulLossPpm : Int
  netSavingPpm : Int
  ciLowVsScalePpm : Int
  ciLowVsNearestPpm : Int
  ciLowVsUniformPpm : Int
  minControlHarm : Nat
  leaveOneOutMinGainPpm : Int
  promoted : Bool
  deriving Repr, DecidableEq

def DomainLedger.validAccounting (L : DomainLedger) : Bool :=
  (L.abstainedCases + L.admissibleCases == L.totalCases) &&
  (L.purchasedCases + L.unpurchasedCases == L.admissibleCases) &&
  (L.purchasedCases ≤ L.budgetCap) &&
  (L.caughtDisagreements + L.missedDisagreements == L.totalDisagreements) &&
  (L.caughtDisagreements ≤ L.purchasedCases) &&
  (L.missedDisagreements ≤ L.unpurchasedCases) &&
  (L.helpfulGainPpm ≥ 0) &&
  (L.harmfulLossPpm ≥ 0) &&
  (L.netSavingPpm == L.helpfulGainPpm - L.harmfulLossPpm)

def DomainLedger.qualifiesForPromotion (L : DomainLedger) : Bool :=
  L.validAccounting &&
  (L.ciLowVsScalePpm > 0) &&
  (L.ciLowVsNearestPpm > 0) &&
  (L.ciLowVsUniformPpm > 0) &&
  (L.harmfulInterventions ≤ L.minControlHarm + 1) &&
  (L.leaveOneOutMinGainPpm > 0)

def DomainLedger.validDecision (L : DomainLedger) : Bool :=
  L.validAccounting && (L.promoted == L.qualifiesForPromotion)

theorem validDecision_sound (L : DomainLedger) (h : L.validDecision = true) :
    L.abstainedCases + L.admissibleCases = L.totalCases ∧
    L.purchasedCases + L.unpurchasedCases = L.admissibleCases ∧
    L.purchasedCases ≤ L.budgetCap ∧
    L.caughtDisagreements + L.missedDisagreements = L.totalDisagreements ∧
    L.netSavingPpm = L.helpfulGainPpm - L.harmfulLossPpm ∧
    (L.promoted = true →
      L.ciLowVsScalePpm > 0 ∧
      L.ciLowVsNearestPpm > 0 ∧
      L.ciLowVsUniformPpm > 0 ∧
      L.harmfulInterventions ≤ L.minControlHarm + 1 ∧
      L.leaveOneOutMinGainPpm > 0) := by
  unfold DomainLedger.validDecision DomainLedger.qualifiesForPromotion DomainLedger.validAccounting at h
  simp [Bool.and_eq_true, beq_iff_eq, decide_eq_true_eq] at h
  rcases h with ⟨⟨⟨⟨⟨⟨⟨⟨⟨h1, h2⟩, h3⟩, h4⟩, _h5⟩, _h6⟩, _h7⟩, _h8⟩, h9⟩, hprom⟩
  refine ⟨h1, h2, h3, h4, h9, ?_⟩
  intro hp
  rw [hp] at hprom
  symm at hprom
  simp [Bool.and_eq_true, decide_eq_true_eq] at hprom
  rcases hprom with ⟨⟨⟨⟨⟨_ha, hs⟩, hn⟩, hu⟩, hh⟩, hloo⟩
  exact ⟨hs, hn, hu, hh, hloo⟩

#print axioms pooling_obstruction_with_ticks
#print axioms vector_rms_pooling_obstruction
#print axioms born_c11_projection_exact_saving
#print axioms shifted_refusal_threshold_sound
#print axioms causal_refusal_zero_leakage
#print axioms fp32_supercell_barrier_erasure_witness
#print axioms validDecision_sound

end Lupine.AmbiguityReceipt
"#;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConcreteDomainLedger {
    pub domain: String,
    pub total_cases: usize,
    pub abstained_cases: usize,
    pub admissible_cases: usize,
    pub budget_cap: usize,
    pub purchased_cases: usize,
    pub unpurchased_cases: usize,
    pub total_disagreements: usize,
    pub caught_disagreements: usize,
    pub missed_disagreements: usize,
    pub harmful_interventions: usize,
    pub helpful_gain_ppm: i64,
    pub harmful_loss_ppm: i64,
    pub net_saving_ppm: i64,
    pub ci_low_vs_scale_ppm: i64,
    pub ci_low_vs_nearest_ppm: i64,
    pub ci_low_vs_uniform_ppm: i64,
    pub min_control_harm: usize,
    pub leave_one_out_min_gain_ppm: i64,
    pub promoted: bool,
}

impl ConcreteDomainLedger {
    pub fn valid_accounting(&self) -> bool {
        self.abstained_cases + self.admissible_cases == self.total_cases
            && self.purchased_cases + self.unpurchased_cases == self.admissible_cases
            && self.purchased_cases <= self.budget_cap
            && self.caught_disagreements + self.missed_disagreements == self.total_disagreements
            && self.caught_disagreements <= self.purchased_cases
            && self.missed_disagreements <= self.unpurchased_cases
            && self.helpful_gain_ppm >= 0
            && self.harmful_loss_ppm >= 0
            && self.net_saving_ppm == self.helpful_gain_ppm - self.harmful_loss_ppm
    }

    pub fn qualifies_for_promotion(&self) -> bool {
        self.valid_accounting()
            && self.ci_low_vs_scale_ppm > 0
            && self.ci_low_vs_nearest_ppm > 0
            && self.ci_low_vs_uniform_ppm > 0
            && self.harmful_interventions <= self.min_control_harm + 1
            && self.leave_one_out_min_gain_ppm > 0
    }

    pub fn verify_in_rust(&self) -> Result<(), LabError> {
        if !self.valid_accounting() {
            return Err(LabError::new(
                "invalid_ledger_accounting",
                format!(
                    "domain '{}' failed exact ledger accounting invariants",
                    self.domain
                ),
            ));
        }
        if self.promoted != self.qualifies_for_promotion() {
            return Err(LabError::new(
                "forged_promotion_verdict",
                format!(
                    "domain '{}' promoted={} contradicts qualifies_for_promotion={}",
                    self.domain,
                    self.promoted,
                    self.qualifies_for_promotion()
                ),
            ));
        }
        Ok(())
    }
}

fn sanitize_ident(s: &str, idx: usize) -> String {
    let cleaned: String = s
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    format!("ledger_{idx}_{cleaned}")
}

pub fn render_generated_receipt_lean(ledgers: &[ConcreteDomainLedger]) -> Result<String, LabError> {
    if ledgers.is_empty() {
        return Err(LabError::new(
            "empty_ledgers",
            "at least one domain ledger is required",
        ));
    }
    let mut out = String::from(
        "import AmbiguityReceipt\n\nnamespace Lupine.GeneratedReceiptCheck\nopen Lupine.AmbiguityReceipt\n\n",
    );
    let mut names = Vec::with_capacity(ledgers.len());
    for (idx, l) in ledgers.iter().enumerate() {
        let nm = sanitize_ident(&l.domain, idx);
        let prom = if l.promoted { "true" } else { "false" };
        let _ = writeln!(
            &mut out,
            "def {nm} : DomainLedger := {{\n  totalCases := {},\n  abstainedCases := {},\n  admissibleCases := {},\n  budgetCap := {},\n  purchasedCases := {},\n  unpurchasedCases := {},\n  totalDisagreements := {},\n  caughtDisagreements := {},\n  missedDisagreements := {},\n  harmfulInterventions := {},\n  helpfulGainPpm := {},\n  harmfulLossPpm := {},\n  netSavingPpm := {},\n  ciLowVsScalePpm := {},\n  ciLowVsNearestPpm := {},\n  ciLowVsUniformPpm := {},\n  minControlHarm := {},\n  leaveOneOutMinGainPpm := {},\n  promoted := {prom}\n}}\n",
            l.total_cases,
            l.abstained_cases,
            l.admissible_cases,
            l.budget_cap,
            l.purchased_cases,
            l.unpurchased_cases,
            l.total_disagreements,
            l.caught_disagreements,
            l.missed_disagreements,
            l.harmful_interventions,
            l.helpful_gain_ppm,
            l.harmful_loss_ppm,
            l.net_saving_ppm,
            l.ci_low_vs_scale_ppm,
            l.ci_low_vs_nearest_ppm,
            l.ci_low_vs_uniform_ppm,
            l.min_control_harm,
            l.leave_one_out_min_gain_ppm,
        );
        names.push(format!("{nm}.validDecision = true"));
    }
    let conj = names.join(" ∧ ");
    let _ = writeln!(
        &mut out,
        "theorem campaign_receipts_valid : {conj} := by decide\n#print axioms campaign_receipts_valid\nend Lupine.GeneratedReceiptCheck"
    );
    Ok(out)
}

struct ScratchDir {
    path: PathBuf,
}

impl ScratchDir {
    fn create(prefix: &str) -> Result<Self, LabError> {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let base = if Path::new("/var/lib/agentdata/scratch").is_dir() {
            PathBuf::from("/var/lib/agentdata/scratch")
        } else {
            env::temp_dir()
        };
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let dir = base.join(format!("{prefix}-{pid}-{nanos}-{n}"));
        fs::create_dir_all(&dir).map_err(|e| {
            LabError::new(
                "scratch_create_failed",
                format!("cannot create scratch dir {}: {e}", dir.display()),
            )
        })?;
        Ok(Self { path: dir })
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

pub fn discover_lean_binary() -> Option<PathBuf> {
    if let Ok(explicit) = env::var("LUPINE_LEAN_BIN") {
        let p = PathBuf::from(explicit);
        if p.is_file() {
            return Some(p);
        }
    }
    if let Ok(home) = env::var("HOME") {
        let elan_lean = Path::new(&home).join(".elan/bin/lean");
        if elan_lean.is_file() {
            return Some(elan_lean);
        }
    }
    if let Ok(path_var) = env::var("PATH") {
        for dir in env::split_paths(&path_var) {
            let cand = dir.join("lean");
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

/// The axioms of Lean itself. A receipt may not rest on anything else.
const STANDARD_AXIOMS: [&str; 3] = ["propext", "Classical.choice", "Quot.sound"];

/// Check every `#print axioms` report in Lean's output.
///
/// Lean accepts a file that declares `axiom cheat : False` and proves anything from it, so the proof
/// passing is not enough. At least one report must be present.
fn audit_axioms(output: &str) -> Result<(), LabError> {
    let reports: Vec<&str> = output
        .split("depends on axioms: [")
        .skip(1)
        .map(|rest| rest.split(']').next().unwrap_or(rest))
        .collect();
    if reports.is_empty() && !output.contains("does not depend on any axioms") {
        return Err(LabError::new(
            "lean_missing_axiom_audit",
            "Lean printed no `#print axioms` report",
        ));
    }
    let extra = reports
        .iter()
        .flat_map(|names| names.split(','))
        .map(str::trim)
        .find(|name| !STANDARD_AXIOMS.contains(name));
    match extra {
        Some(name) => Err(LabError::new(
            "lean_forbidden_axiom_or_error",
            format!("a proof rests on the axiom '{name}':\n{output}"),
        )),
        None => Ok(()),
    }
}

fn run_lean_module(
    lean_bin: &Path,
    cwd: &Path,
    olean_dir: &Path,
    src_name: &str,
    olean_name: &str,
    expect_success: bool,
) -> Result<String, LabError> {
    let out = Command::new(lean_bin)
        .args(["-j1", "-o"])
        .arg(olean_dir.join(olean_name))
        .arg(src_name)
        .current_dir(cwd)
        .env("LEAN_PATH", olean_dir)
        .output()
        .map_err(|e| {
            LabError::new(
                "lean_spawn_failed",
                format!("failed spawning {}: {e}", lean_bin.display()),
            )
        })?;
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    if expect_success {
        if !out.status.success() {
            return Err(LabError::new(
                "lean_proof_failed",
                format!("Lean failed on {src_name}:\n{combined}"),
            ));
        }
        audit_axioms(&combined)?;
        for forbidden in [
            "sorry",
            "sorryAx",
            "native_decide",
            "ofReduceBool",
            "error:",
        ] {
            if combined.contains(forbidden) {
                return Err(LabError::new(
                    "lean_forbidden_axiom_or_error",
                    format!("forbidden token '{forbidden}' in Lean output:\n{combined}"),
                ));
            }
        }
    } else if out.status.success() || !combined.contains("decide") || !combined.contains("false") {
        return Err(LabError::new(
            "lean_negative_control_accepted",
            format!(
                "Lean failed to reject forged negative-control receipt {src_name}:\n{combined}"
            ),
        ));
    }
    Ok(combined)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeanVerificationCertificate {
    pub lean_binary: String,
    pub domains_verified: usize,
    pub negative_controls_rejected: usize,
    pub axiom_trace: String,
}

/// Verifies `ledgers` in pure Rust AND in Lean 4 (`AmbiguityReceipt.lean` +
/// `GeneratedReceiptCheck.lean`), then verifies that Lean rejects BOTH a forged
/// promotion verdict AND a forged budget-cap overflow.
pub fn verify_lean_ledgers(
    ledgers: &[ConcreteDomainLedger],
    lean_bin_override: Option<&Path>,
) -> Result<LeanVerificationCertificate, LabError> {
    for l in ledgers {
        l.verify_in_rust()?;
    }
    let lean_bin = match lean_bin_override {
        Some(p) => p.to_path_buf(),
        None => discover_lean_binary().ok_or_else(|| {
            LabError::new(
                "lean_not_found",
                "Lean 4 binary not found on PATH or ~/.elan/bin/lean",
            )
        })?,
    };

    let scratch = ScratchDir::create("lupine-lab-lean")?;
    let dir = &scratch.path;
    fs::write(dir.join("lean-toolchain"), DEFAULT_LEAN_TOOLCHAIN)
        .map_err(|e| LabError::new("io_error", e.to_string()))?;
    fs::write(
        dir.join("AmbiguityReceipt.lean"),
        AMBIGUITY_RECEIPT_LEAN_CORE,
    )
    .map_err(|e| LabError::new("io_error", e.to_string()))?;

    let valid_lean = render_generated_receipt_lean(ledgers)?;
    fs::write(dir.join("GeneratedReceiptCheck.lean"), &valid_lean)
        .map_err(|e| LabError::new("io_error", e.to_string()))?;

    let core_trace = run_lean_module(
        &lean_bin,
        dir,
        dir,
        "AmbiguityReceipt.lean",
        "AmbiguityReceipt.olean",
        true,
    )?;
    let cert_trace = run_lean_module(
        &lean_bin,
        dir,
        dir,
        "GeneratedReceiptCheck.lean",
        "GeneratedReceiptCheck.olean",
        true,
    )?;

    // Negative control 1: forge promotion flag on ledger 0
    let mut forged_prom = ledgers.to_vec();
    forged_prom[0].promoted = !forged_prom[0].promoted;
    fs::write(
        dir.join("ForgedPromotion.lean"),
        render_generated_receipt_lean(&forged_prom)?,
    )
    .map_err(|e| LabError::new("io_error", e.to_string()))?;
    run_lean_module(
        &lean_bin,
        dir,
        dir,
        "ForgedPromotion.lean",
        "ForgedPromotion.olean",
        false,
    )?;

    // Negative control 2: forge budget-cap overflow on ledger 0
    let mut forged_budget = ledgers.to_vec();
    forged_budget[0].purchased_cases = forged_budget[0].budget_cap + 1;
    if forged_budget[0].unpurchased_cases > 0 {
        forged_budget[0].unpurchased_cases -= 1;
    } else {
        forged_budget[0].admissible_cases += 1;
        forged_budget[0].total_cases += 1;
    }
    fs::write(
        dir.join("ForgedBudget.lean"),
        render_generated_receipt_lean(&forged_budget)?,
    )
    .map_err(|e| LabError::new("io_error", e.to_string()))?;
    run_lean_module(
        &lean_bin,
        dir,
        dir,
        "ForgedBudget.lean",
        "ForgedBudget.olean",
        false,
    )?;

    Ok(LeanVerificationCertificate {
        lean_binary: lean_bin.display().to_string(),
        domains_verified: ledgers.len(),
        negative_controls_rejected: 2,
        axiom_trace: format!("{}\n{}", core_trace.trim(), cert_trace.trim()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_receipt_may_rest_only_on_the_axioms_of_lean() {
        // Output of Lean 4, which breaks long lists over several lines.
        let clean = "'Receipt.a' does not depend on any axioms\n'Receipt.b' depends on axioms: [propext,\n Classical.choice,\n Quot.sound]\n";
        assert!(audit_axioms(clean).is_ok());
        assert!(audit_axioms("'Receipt.a' does not depend on any axioms\n").is_ok());

        let code = |output: &str| audit_axioms(output).unwrap_err().to_string();
        for axiom in [
            "cheat",
            "sorryAx",
            "Lean.ofReduceBool",
            "Receipt.b._native.native_decide.ax_1",
        ] {
            let made_up = format!("{clean}'Receipt.c' depends on axioms: [propext, {axiom}]\n");
            assert!(code(&made_up).contains(axiom), "{axiom}");
        }
        // No report at all, even if the word appears somewhere.
        assert!(code("warning: unused axioms option\n").contains("no `#print axioms` report"));
    }
}
