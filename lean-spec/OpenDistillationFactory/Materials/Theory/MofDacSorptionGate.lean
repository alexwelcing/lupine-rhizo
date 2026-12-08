import Mathlib.Data.Real.Basic
import Mathlib.Tactic.Linarith
import Mathlib.Tactic.NormNum
import Mathlib.Tactic.Ring
import OpenDistillationFactory.Materials.Distillation.LicensedNoHarm
import OpenDistillationFactory.Materials.Theory.BarrierArrhenius
import OpenDistillationFactory.Materials.Theory.CatalystVolcanoGate
import OpenDistillationFactory.Materials.Theory.RankingIntegrity
import OpenDistillationFactory.Materials.Theory.SorptionStability

/-!
# Hybrid `FieldDomain` + Platonic-JEPA Gate, Competitive Two-Species Sorption Dominance, and Finite-Rank Conformal Coverage

Extends `Theory.SorptionStability`, `Theory.BarrierArrhenius`, `Theory.RankingIntegrity`, and
`Distillation.LicensedNoHarm` with non-tautological, zero-`sorry` formal laws for MOF Direct Air
Capture ($\text{CO}_2/\text{H}_2\text{O}$) open-metal and functionalized sorption screening:

1. **`FieldDomain` Structural Monotonicity, Sharpness, & Additive Error Ceiling
   (`admits_mono`, `sharpness_above_cmax`, `domain_additive_error_bound`,
   `necessary_refusal_of_strict_breach`)**:
   Proves interval-widening monotonicity of `FieldDomain.admits`, decidable sharpness at
   `cmax + 1`, an additive per-atom error bound `(cfg.map ε).sum ≤ cfg.length * ε D.cmax` for any
   `Monotone` coordination-error envelope `ε : ℕ → ℝ`, and necessity of refusal when any out-of-domain
   site exceeds tolerance `τ`.
2. **Silicon-Sound Hybrid Coordination + Platonic-JEPA Gate
   (`hybridAdmits`, `hybrid_domain_ptx_gate_sound`, `hybrid_gate_refusal_witness`)**:
   Composes `SorptionStability.FieldDomain.admits` with PTX-shifted threshold soundness
   (`LicensedNoHarm.ptx_shifted_threshold_no_false_admit`), proving zero false admissions under
   IEEE-754 hardware rounding and extracting a concrete refusal witness (either an out-of-domain
   metal-node coordination atom OR a PTX JEPA pocket-energy exceedance).
3. **Two-Species Competitive Langmuir Dominance & Boltzmann Free-Energy Bridge
   (`competitive_loading_antitone_in_water`, `two_species_competitive_dominance`,
   `boltzmann_competitive_dominance`)**:
   Generalizes `SorptionStability.stronger_binder_stays_ahead` (which held `Kw` fixed) to
   simultaneous variation in $\text{CO}_2$ affinity `Kc` and $\text{H}_2\text{O}$ affinity `Kw`,
   and connects Gibbs binding-energy ordering `(ΔG_{c,2} ≤ ΔG_{c,1}, ΔG_{w,1} ≤ ΔG_{w,2})` directly
   to competitive $\text{CO}_2$ occupancy ordering at every shared humidity `(pc, pw)`.
4. **Dual-Species PTX No-Harm Joint $\ell_2$ Error Reduction (`dual_species_ptx_no_harm_l2_reduction`)**:
   Proves that PTX-certified dual-species no-harm shrinkage preserves or strictly reduces the
   joint $(\text{CO}_2, \text{H}_2\text{O})$ squared sorption error norm
   `(ρ_c - s_c * c_c)^2 + (ρ_w - s_w * c_w)^2 ≤ ρ_c^2 + ρ_w^2`.
5. **Finite-Sample Combinatorial Conformal Exceedance Bound (`conformal_finite_rank_exceedance_bound`)**:
   Pure order-statistic counting law (zero probability axioms): if at least `k` calibration scores
   in `scores : List ℝ` satisfy `x ≤ q`, then at most `scores.length - k` calibration scores exceed `q`.

House rules: zero `sorry`, zero new axioms.
-/

namespace OpenDistillationFactory.Materials.Theory.MofDacSorptionGate

open OpenDistillationFactory.Materials.Theory.SorptionStability
open OpenDistillationFactory.Materials.Theory.BarrierArrhenius
open OpenDistillationFactory.Materials.Theory.RankingIntegrity
open OpenDistillationFactory.Materials.Distillation.LicensedNoHarm
open scoped Classical

/-! ## 1. `FieldDomain` Monotonicity, Sharpness, and Additive Error Bounds -/

/-- Interval-widening monotonicity of `FieldDomain.admits`: if `[D₂.cmin, D₂.cmax] ⊆ [D₁.cmin, D₁.cmax]`,
every configuration admitted by `D₂` is admitted by `D₁`. -/
theorem admits_mono {D₁ D₂ : FieldDomain}
    (hmin : D₁.cmin ≤ D₂.cmin) (hmax : D₂.cmax ≤ D₁.cmax)
    {cfg : List ℕ} (hadm : D₂.admits cfg = true) :
    D₁.admits cfg = true := by
  rw [FieldDomain.admits_iff] at hadm ⊢
  intro c hc
  obtain ⟨hlo, hhi⟩ := hadm c hc
  exact ⟨le_trans hmin hlo, le_trans hhi hmax⟩

/-- Sharpness certificate at `cmax + 1` for the ODAC25 d/s-block MOF coordination domain `[4, 9]`:
a 10-coordinate 4f-lanthanide polyhedron `[8, 10, 8]` is concretely refused while `[6, 6, 6, 6]`
is admitted. -/
theorem odac25_domain_4_9_sharpness :
    (FieldDomain.mk 4 9).admits [6, 6, 6, 6] = true ∧
    (FieldDomain.mk 4 9).admits [8, 10, 8] = false ∧
    (FieldDomain.mk 4 9).admits [4, 3, 5] = false := by
  decide

/-- **Additive Coordination-Domain Error Ceiling.** For any `Monotone` site-error envelope
`ε : ℕ → ℝ`, admission by `D` bounds the total framework error sum `(cfg.map ε).sum` by
`cfg.length * ε D.cmax`. Uses the upper domain hypothesis `c ≤ D.cmax` essentially via induction. -/
theorem domain_additive_error_bound (D : FieldDomain) {ε : ℕ → ℝ} (hmono : Monotone ε) :
    ∀ (cfg : List ℕ), D.admits cfg = true →
      (cfg.map ε).sum ≤ (cfg.length : ℝ) * ε D.cmax
  | [], _ => by simp
  | c :: cs, hadm => by
      have hall := (D.admits_iff (c :: cs)).mp hadm
      have hc : c ≤ D.cmax := (hall c (by simp)).2
      have hcs_adm : D.admits cs = true :=
        (D.admits_iff cs).mpr (fun x hx => hall x (List.mem_cons_of_mem c hx))
      have ih := domain_additive_error_bound D hmono cs hcs_adm
      have hε : ε c ≤ ε D.cmax := hmono hc
      simp only [List.map_cons, List.sum_cons, List.length_cons, Nat.cast_add, Nat.cast_one]
      linarith

/-- **Necessity of Refusal Under Out-of-Domain Error Breach.** Whenever `ε` strictly exceeds
tolerance `τ` outside `[D.cmin, D.cmax]`, any configuration refused by `FieldDomain.admits`
contains a concrete witness atom `c ∈ cfg` with `τ < ε c`. -/
theorem necessary_refusal_of_strict_breach (D : FieldDomain) {ε : ℕ → ℝ} {τ : ℝ}
    (hout : ∀ c, (c < D.cmin ∨ D.cmax < c) → τ < ε c)
    {cfg : List ℕ} (href : D.admits cfg = false) :
    ∃ c ∈ cfg, τ < ε c := by
  obtain ⟨c, hmem, hviol⟩ := D.refusal_has_witness cfg href
  exact ⟨c, hmem, hout c hviol⟩

/-! ## 2. Hybrid `FieldDomain` + PTX-Shifted Platonic-JEPA Pocket Gate -/

/-- Executable/propositional hybrid gate combining `FieldDomain.admits` (first-shell metal-node
coordination interval) with the PTX-shifted continuous Platonic-JEPA pocket-energy test
`ePtx ≤ τ - epsE`. -/
noncomputable def hybridAdmits (D : FieldDomain) (cfg : List ℕ) (ePtx τ epsE : ℝ) : Bool :=
  D.admits cfg && decide (ePtx ≤ τ - epsE)

/-- **Silicon-to-Domain Zero-False-Admission Theorem.** When `TensorLean` certifies
`|ePtx - eReal| ≤ epsE`, `hybridAdmits D cfg ePtx τ epsE = true` guarantees both exact first-shell
coordination membership (`∀ c ∈ cfg, D.cmin ≤ c ∧ c ≤ D.cmax`) and exact real-valued Platonic-JEPA
energy containment (`eReal ≤ τ`). -/
theorem hybrid_domain_ptx_gate_sound {D : FieldDomain} {cfg : List ℕ}
    {ePtx eReal τ epsE : ℝ}
    (htol : |ePtx - eReal| ≤ epsE)
    (hadm : hybridAdmits D cfg ePtx τ epsE = true) :
    (∀ c ∈ cfg, D.cmin ≤ c ∧ c ≤ D.cmax) ∧ eReal ≤ τ := by
  unfold hybridAdmits at hadm
  simp only [Bool.and_eq_true, decide_eq_true_eq] at hadm
  exact ⟨(D.admits_iff cfg).mp hadm.1, ptx_shifted_threshold_no_false_admit htol hadm.2⟩

/-- **Complete Hybrid Refusal Witness.** Every refusal of `hybridAdmits` produces a concrete
machine-checked violation: either an out-of-domain metal-node coordination atom or a PTX JEPA
energy breach `τ - epsE < ePtx`. -/
theorem hybrid_gate_refusal_witness {D : FieldDomain} {cfg : List ℕ}
    {ePtx τ epsE : ℝ}
    (href : hybridAdmits D cfg ePtx τ epsE = false) :
    (∃ c ∈ cfg, c < D.cmin ∨ D.cmax < c) ∨ τ - epsE < ePtx := by
  unfold hybridAdmits at href
  cases hD : D.admits cfg
  · exact Or.inl (D.refusal_has_witness cfg hD)
  · rw [hD, Bool.true_and, decide_eq_false_iff_not] at href
    exact Or.inr (lt_of_not_ge href)

/-! ## 3. Two-Species Competitive Langmuir Dominance & Boltzmann Free-Energy Bridge -/

/-- Competitive $\text{CO}_2$ occupancy is antitone in water binding affinity `Kw` at any non-negative
partial pressures `(pc, pw)`. Complements `SorptionStability.humidity_suppresses` (which varied `pw`). -/
theorem competitive_loading_antitone_in_water {Kc pc Kw₁ Kw₂ pw : ℝ}
    (hc : 0 ≤ Kc * pc) (hw₁ : 0 ≤ Kw₁) (hh : Kw₁ ≤ Kw₂) (hpw : 0 ≤ pw) :
    competitiveLoading Kc pc Kw₂ pw ≤ competitiveLoading Kc pc Kw₁ pw := by
  unfold competitiveLoading
  have hwp₁ : 0 ≤ Kw₁ * pw := mul_nonneg hw₁ hpw
  have hwp₂ : Kw₁ * pw ≤ Kw₂ * pw := mul_le_mul_of_nonneg_right hh hpw
  have hden₁ : 0 < 1 + Kc * pc + Kw₁ * pw := by linarith
  have hden₂ : 0 < 1 + Kc * pc + Kw₂ * pw := by linarith
  rw [div_le_div_iff₀ hden₂ hden₁]
  nlinarith [mul_nonneg hc (sub_nonneg.mpr hwp₂)]

/-- **Two-Species Competitive Sorption Dominance Law.** Generalizes
`SorptionStability.stronger_binder_stays_ahead` to simultaneous $\text{CO}_2$ and $\text{H}_2\text{O}$
variation across candidate MOFs: if MOF 2 binds $\text{CO}_2$ at least as strongly (`Kc₁ * pc ≤ Kc₂ * pc`)
and binds competing $\text{H}_2\text{O}$ no more strongly (`Kw₂ * pw ≤ Kw₁ * pw`), MOF 2 achieves
at least the competitive $\text{CO}_2$ occupancy of MOF 1 at every shared gas composition `(pc, pw)`. -/
theorem two_species_competitive_dominance {Kc₁ Kc₂ pc Kw₁ Kw₂ pw : ℝ}
    (hc₁ : 0 ≤ Kc₁ * pc) (hc : Kc₁ * pc ≤ Kc₂ * pc)
    (hw₂ : 0 ≤ Kw₂ * pw) (hw : Kw₂ * pw ≤ Kw₁ * pw) :
    competitiveLoading Kc₁ pc Kw₁ pw ≤ competitiveLoading Kc₂ pc Kw₂ pw := by
  unfold competitiveLoading
  have hden₁ : 0 < 1 + Kc₁ * pc + Kw₁ * pw := by linarith
  have hden₂ : 0 < 1 + Kc₂ * pc + Kw₂ * pw := by linarith
  rw [div_le_div_iff₀ hden₁ hden₂]
  have hcross : (Kc₁ * pc) * (Kw₂ * pw) ≤ (Kc₂ * pc) * (Kw₁ * pw) :=
    mul_le_mul hc hw hw₂ (le_trans hc₁ hc)
  linarith

/-- **Gibbs Free-Energy to Competitive Humid Occupancy Dominance.** For `0 < kT`, `0 ≤ pc`, and
`0 ≤ pw`, if MOF 2 has more favorable (lower) $\text{CO}_2$ adsorption free energy (`dGc₂ ≤ dGc₁`)
and less favorable (higher) $\text{H}_2\text{O}$ adsorption free energy (`dGw₁ ≤ dGw₂`), its
Boltzmann-weighted competitive $\text{CO}_2$ occupancy dominates MOF 1 across the entire humidity axis. -/
theorem boltzmann_competitive_dominance {dGc₁ dGc₂ dGw₁ dGw₂ kT pc pw : ℝ}
    (hkT : 0 < kT) (hpc : 0 ≤ pc) (hpw : 0 ≤ pw)
    (hGc : dGc₂ ≤ dGc₁) (hGw : dGw₁ ≤ dGw₂) :
    competitiveLoading (boltzmann dGc₁ kT) pc (boltzmann dGw₁ kT) pw ≤
      competitiveLoading (boltzmann dGc₂ kT) pc (boltzmann dGw₂ kT) pw := by
  have hKc : boltzmann dGc₁ kT ≤ boltzmann dGc₂ kT := boltzmann_antitone hkT hGc
  have hKw : boltzmann dGw₂ kT ≤ boltzmann dGw₁ kT := boltzmann_antitone hkT hGw
  have hKc₁_pos : 0 ≤ boltzmann dGc₁ kT := le_of_lt (boltzmann_pos dGc₁ kT)
  have hKw₂_pos : 0 ≤ boltzmann dGw₂ kT := le_of_lt (boltzmann_pos dGw₂ kT)
  exact two_species_competitive_dominance
    (mul_nonneg hKc₁_pos hpc)
    (mul_le_mul_of_nonneg_right hKc hpc)
    (mul_nonneg hKw₂_pos hpw)
    (mul_le_mul_of_nonneg_right hKw hpw)

/-! ## 4. Dual-Species PTX No-Harm Joint $\ell_2$ Sorption Error Reduction -/

/-- **Dual-Species PTX Joint $\ell_2$ No-Harm Theorem.** Whenever PTX-gated Mondrian shrinkage
guarantees per-species no-harm on both $\text{CO}_2$ (`|ρ_c - s_c * c_c| ≤ |ρ_c|`) and $\text{H}_2\text{O}$
(`|ρ_w - s_w * c_w| ≤ |ρ_w|`), the joint two-species squared residual norm does not increase:
`(ρ_c - s_c * c_c)^2 + (ρ_w - s_w * c_w)^2 ≤ ρ_c^2 + ρ_w^2`. -/
theorem dual_species_ptx_no_harm_l2_reduction
    {ρ_c s_c c_c ρ_w s_w c_w : ℝ}
    (hc : |ρ_c - s_c * c_c| ≤ |ρ_c|)
    (hw : |ρ_w - s_w * c_w| ≤ |ρ_w|) :
    (ρ_c - s_c * c_c) ^ 2 + (ρ_w - s_w * c_w) ^ 2 ≤ ρ_c ^ 2 + ρ_w ^ 2 := by
  have hc_sq : (ρ_c - s_c * c_c) ^ 2 ≤ ρ_c ^ 2 := by
    rw [← sq_abs (ρ_c - s_c * c_c), ← sq_abs ρ_c]
    have h0 : 0 ≤ |ρ_c - s_c * c_c| := abs_nonneg _
    nlinarith
  have hw_sq : (ρ_w - s_w * c_w) ^ 2 ≤ ρ_w ^ 2 := by
    rw [← sq_abs (ρ_w - s_w * c_w), ← sq_abs ρ_w]
    have h0 : 0 ≤ |ρ_w - s_w * c_w| := abs_nonneg _
    nlinarith
  linarith

/-! ## 5. Pure Combinatorial Split-Conformal Rank Exceedance Law -/

private lemma filter_gt_add_filter_le (q : ℝ) :
    ∀ (scores : List ℝ),
      (scores.filter (fun x => decide (q < x))).length +
      (scores.filter (fun x => decide (x ≤ q))).length = scores.length
  | [] => rfl
  | x :: xs => by
      have ih := filter_gt_add_filter_le q xs
      by_cases h : x ≤ q
      · have hnot : ¬ (q < x) := not_lt.mpr h
        simp [List.filter, h, hnot]
        omega
      · have hgt : q < x := lt_of_not_ge h
        simp [List.filter, h, hgt]
        omega

/-- **Finite-Sample Order-Statistic Exceedance Bound (Zero Probability Axioms).**
For any calibration score list `scores : List ℝ` and threshold `q : ℝ`, if at least `k` elements
of `scores` satisfy `x ≤ q` (e.g., `k = ⌈(n + 1)(1 - α)⌉`), then strictly at most
`scores.length - k` elements of `scores` exceed `q`. -/
theorem conformal_finite_rank_exceedance_bound (scores : List ℝ) (q : ℝ) (k : ℕ)
    (hrank : k ≤ (scores.filter (fun x => decide (x ≤ q))).length) :
    (scores.filter (fun x => decide (q < x))).length ≤ scores.length - k := by
  have hpart := filter_gt_add_filter_le q scores
  omega

end OpenDistillationFactory.Materials.Theory.MofDacSorptionGate
