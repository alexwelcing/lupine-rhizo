import Mathlib.Data.Real.Basic
import Mathlib.Tactic.FieldSimp
import Mathlib.Tactic.Linarith
import Mathlib.Tactic.NormNum
import Mathlib.Tactic.Ring
import OpenDistillationFactory.Materials.Theory.ScalingVolcano
import OpenDistillationFactory.Materials.Theory.RankingIntegrity

/-!
# Constructive Sabatier Volcano Crossover, Breaker Routing, and Chemistry-Disjoint Splits

Extends `Theory.ScalingVolcano` and `Theory.RankingIntegrity` with constructive, zero-assumption
machinery for multi-family N-reduction catalyst volcano screening:

1. **Constructive Sabatier crossover (`xpk`, `energyAt_xpk_eq`, `volcano_eq_peak_iff`)**:
   Computes the exact crossover descriptor from `(L, R)` rather than assuming `hpk` as a free
   hypothesis, and proves unique peak attainment plus strict flank monotonicity.
2. **Cross-peak impossibility bridge (`cross_peak_defeats_monotone_descriptor`)**:
   Connects `ScalingVolcano` directly to `RankingIntegrity.inversion_defeats_monotone`: whenever a
   left-flank catalyst (`x₁ < x₂`) achieves strictly higher Sabatier limiting potential than a
   right-flank catalyst (`volcano L R x₂ < volcano L R x₁`), no monotone function of the descriptor
   can reconcile their activity ordering.
3. **Decidable scaling-relation breaker router (`BreakerRoute`, `routeBreaker`,
   `routeBreaker_nonBreaker_sound`, `routeBreaker_implicates_leg`)**:
   Upgrades `activity_error_implicates_breaker`'s existential disjunction into a decidable
   certificate naming which leg broke the scaling relation.
4. **Build-locked chemistry-disjoint split (`ChemSplit`, `ChemSplit.Disjoint3`)**:
   Certifies zero bimetallic host-pair overlap across `train`, `conformalCal`, and
   `confirmatoryTest` via decidable list membership checks.

House rules: zero `sorry`, zero new axioms.
-/

namespace OpenDistillationFactory.Materials.Theory.CatalystVolcanoGate

open OpenDistillationFactory.Materials.Theory.ScalingVolcano
open OpenDistillationFactory.Materials.Theory.RankingIntegrity
open scoped Classical

/-- Constructive Sabatier crossover descriptor `xpk` where ascending leg `L` meets descending
leg `R`. -/
noncomputable def xpk (L R : ScalingRelation) : ℝ :=
  (R.intercept - L.intercept) / (L.slope - R.slope)

lemma slope_sub_pos {L R : ScalingRelation} (hL : 0 < L.slope) (hR : R.slope < 0) :
    0 < L.slope - R.slope := by
  linarith

lemma slope_sub_ne_zero {L R : ScalingRelation} (hL : 0 < L.slope) (hR : R.slope < 0) :
    L.slope - R.slope ≠ 0 :=
  ne_of_gt (slope_sub_pos hL hR)

/-- Constructive discharge of `hpk`: `L` and `R` agree at `xpk L R`. -/
theorem energyAt_xpk_eq {L R : ScalingRelation} (hL : 0 < L.slope) (hR : R.slope < 0) :
    L.energyAt (xpk L R) = R.energyAt (xpk L R) := by
  have hne : L.slope - R.slope ≠ 0 := slope_sub_ne_zero hL hR
  unfold ScalingRelation.energyAt xpk
  field_simp [hne]
  ring

/-- Constructive Sabatier ceiling: activity anywhere is bounded by `L.energyAt (xpk L R)`. -/
theorem volcano_le_constructive_peak {L R : ScalingRelation}
    (hL : 0 < L.slope) (hR : R.slope < 0) (x : ℝ) :
    volcano L R x ≤ L.energyAt (xpk L R) :=
  volcano_le_peak hL hR (energyAt_xpk_eq hL hR) x

/-- Strict ascending monotonicity on the left Sabatier flank (`x₁ < x₂ ≤ xpk L R`). -/
theorem volcano_strict_ascending {L R : ScalingRelation}
    (hL : 0 < L.slope) (hR : R.slope < 0) {x₁ x₂ : ℝ}
    (h12 : x₁ < x₂) (h2 : x₂ ≤ xpk L R) :
    volcano L R x₁ < volcano L R x₂ := by
  have hpk := energyAt_xpk_eq hL hR
  have e₁ : volcano L R x₁ = L.energyAt x₁ :=
    min_eq_left ((left_leg_below_iff hL hR hpk x₁).mpr (le_trans (le_of_lt h12) h2))
  have e₂ : volcano L R x₂ = L.energyAt x₂ :=
    min_eq_left ((left_leg_below_iff hL hR hpk x₂).mpr h2)
  rw [e₁, e₂]
  unfold ScalingRelation.energyAt
  nlinarith

/-- Strict descending antitone behavior on the right Sabatier flank (`xpk L R ≤ x₁ < x₂`). -/
theorem volcano_strict_descending {L R : ScalingRelation}
    (hL : 0 < L.slope) (hR : R.slope < 0) {x₁ x₂ : ℝ}
    (h1 : xpk L R ≤ x₁) (h12 : x₁ < x₂) :
    volcano L R x₂ < volcano L R x₁ := by
  have hpk := energyAt_xpk_eq hL hR
  have e₁ : volcano L R x₁ = R.energyAt x₁ :=
    min_eq_right ((right_leg_below_iff hL hR hpk x₁).mpr h1)
  have e₂ : volcano L R x₂ = R.energyAt x₂ :=
    min_eq_right ((right_leg_below_iff hL hR hpk x₂).mpr (le_trans h1 (le_of_lt h12)))
  rw [e₁, e₂]
  unfold ScalingRelation.energyAt
  nlinarith

/-- **Unique Sabatier peak identification.** Under `0 < L.slope` and `R.slope < 0`, a catalyst
attains the Sabatier ceiling `L.energyAt (xpk L R)` if and only if `x = xpk L R`. -/
theorem volcano_eq_peak_iff {L R : ScalingRelation}
    (hL : 0 < L.slope) (hR : R.slope < 0) (x : ℝ) :
    volcano L R x = L.energyAt (xpk L R) ↔ x = xpk L R := by
  constructor
  · intro heq
    rcases lt_trichotomy x (xpk L R) with hlt | rfl | hgt
    · have hstrict := volcano_strict_ascending hL hR hlt le_rfl
      rw [volcano_peak_value (energyAt_xpk_eq hL hR)] at hstrict
      linarith
    · rfl
    · have hstrict := volcano_strict_descending hL hR le_rfl hgt
      rw [volcano_peak_value (energyAt_xpk_eq hL hR)] at hstrict
      linarith
  · rintro rfl
    exact volcano_peak_value (energyAt_xpk_eq hL hR)

/-- **Formal bridge from `ScalingVolcano` to `RankingIntegrity.inversion_defeats_monotone`.**
Whenever site 1 has lower descriptor than site 2 (`x₁ ≤ x₂`, e.g. straddling `xpk`) while site 2
has strictly lower Sabatier limiting potential (`act₂ < act₁`), no monotone recalibration `g` of
the raw descriptor `x` can reconcile the Sabatier activity ordering `(act₂, act₁)`. -/
theorem cross_peak_defeats_monotone_descriptor {g : ℝ → ℝ} (hg : Monotone g)
    {x₁ x₂ act₁ act₂ : ℝ} (hx : x₁ ≤ x₂) (hact : act₂ < act₁) :
    ¬ ReconcilesPair g x₂ x₁ act₂ act₁ :=
  inversion_defeats_monotone hg hact hx

/-- Decidable routing outcome for Sabatier scaling-relation screening. -/
inductive BreakerRoute where
  | certifiedNonBreaker
  | leftLegBreaker
  | rightLegBreaker
  deriving DecidableEq, Repr

/-- Route a catalyst surface by testing each measured leg against its scaling-relation prediction
at tolerance `τ`. -/
noncomputable def routeBreaker (τ lm rm lp rp : ℝ) : BreakerRoute :=
  if |lm - lp| ≤ τ then
    if |rm - rp| ≤ τ then .certifiedNonBreaker else .rightLegBreaker
  else .leftLegBreaker

/-- When `routeBreaker` returns `.certifiedNonBreaker`, the Sabatier limiting-potential error is
provably bounded by `τ`. -/
theorem routeBreaker_nonBreaker_sound {τ lm rm lp rp : ℝ}
    (h : routeBreaker τ lm rm lp rp = .certifiedNonBreaker) :
    |min lm rm - min lp rp| ≤ τ := by
  unfold routeBreaker at h
  split_ifs at h with hL hR
  exact volcano_deviation_bound hL hR

/-- When `routeBreaker` flags `.leftLegBreaker` or `.rightLegBreaker`, that specific leg violated
its scaling relation by strictly more than `τ`. -/
theorem routeBreaker_breaker_sound {τ lm rm lp rp : ℝ} :
    (routeBreaker τ lm rm lp rp = .leftLegBreaker → τ < |lm - lp|) ∧
    (routeBreaker τ lm rm lp rp = .rightLegBreaker → τ < |rm - rp|) := by
  unfold routeBreaker
  constructor
  · intro h
    split_ifs at h with hL hR
    exact lt_of_not_ge hL
  · intro h
    split_ifs at h with hL hR
    exact lt_of_not_ge hR

/-- Build-locked partition of canonical bimetallic host pairs `{M1, M2}` into `train`,
`conformalCal`, and `confirmatoryTest`. -/
structure ChemSplit where
  train : List String
  conformalCal : List String
  confirmatoryTest : List String
  deriving DecidableEq, Repr

namespace ChemSplit

/-- Boolean check that three host-pair lists are pairwise disjoint and each free of duplicates. -/
def checkDisjoint (s : ChemSplit) : Bool :=
  decide s.train.Nodup &&
  decide s.conformalCal.Nodup &&
  decide s.confirmatoryTest.Nodup &&
  s.train.all (fun h => !(s.conformalCal.contains h) && !(s.confirmatoryTest.contains h)) &&
  s.conformalCal.all (fun h => !(s.confirmatoryTest.contains h))

/-- Soundness of `checkDisjoint`: no canonical `{M1, M2}` host pair appears in more than one split. -/
theorem disjoint_of_checkDisjoint {s : ChemSplit} (h : s.checkDisjoint = true) (host : String) :
    ¬ (host ∈ s.train ∧ host ∈ s.conformalCal) ∧
    ¬ (host ∈ s.train ∧ host ∈ s.confirmatoryTest) ∧
    ¬ (host ∈ s.conformalCal ∧ host ∈ s.confirmatoryTest) := by
  unfold checkDisjoint at h
  simp only [Bool.and_eq_true, List.all_eq_true, Bool.not_eq_true', List.contains_eq_mem] at h
  rcases h with ⟨⟨⟨⟨_, _⟩, _⟩, htr⟩, hcal⟩
  refine ⟨?_, ?_, ?_⟩
  · rintro ⟨h1, h2⟩
    have := (htr host h1).1
    simp [h2] at this
  · rintro ⟨h1, h3⟩
    have := (htr host h1).2
    simp [h3] at this
  · rintro ⟨h2, h3⟩
    have := hcal host h2
    simp [h3] at this

end ChemSplit

end OpenDistillationFactory.Materials.Theory.CatalystVolcanoGate
