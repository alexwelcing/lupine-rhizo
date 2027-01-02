import ForMathlib.Analysis.Fourier.LatticePoissonSummation

/-!
# Ewald's reciprocal-space identity for a general triclinic cell

Derived from `AnalyticNumberTheory.tsum_lattice_eq_tsum_fourier` in constantterm/gln (Apache-2.0),
which is Poisson summation for an arbitrary lattice basis and its dual. `ewald_numeric.py` checks the
same identity numerically on a skewed cell.
-/

open MeasureTheory Complex AnalyticNumberTheory
open scoped Real FourierTransform

noncomputable section
namespace Lupine.ExternalMath

/-- A Gaussian decays faster than any inverse power. -/
lemma gaussian_decay {V : Type} [NormedAddCommGroup V] {a : ℝ} (ha : 0 < a) (k : ℕ) :
    ∃ C : ℝ, ∀ x : V, ‖cexp (-(a : ℂ) * (‖x‖ : ℂ) ^ 2)‖ ≤ C * (1 + ‖x‖) ^ (-(k : ℝ)) := by
  refine ⟨Real.exp (a + k ^ 2 / (4 * a) + k), fun x => ?_⟩
  have hpos : 0 < 1 + ‖x‖ := by positivity
  have hn : ‖cexp (-(a : ℂ) * (‖x‖ : ℂ) ^ 2)‖ = Real.exp (-a * ‖x‖ ^ 2) := by
    rw [show (-(a : ℂ) * (‖x‖ : ℂ) ^ 2) = ((-a * ‖x‖ ^ 2 : ℝ) : ℂ) by push_cast; ring, norm_exp_ofReal]
  rw [hn, Real.rpow_neg hpos.le, Real.rpow_natCast, ← div_eq_mul_inv, le_div_iff₀ (by positivity)]
  have h1 : (1 + ‖x‖) ^ k ≤ Real.exp (k * ‖x‖) := by
    calc (1 + ‖x‖) ^ k ≤ (Real.exp ‖x‖) ^ k := by
          gcongr; linarith [Real.add_one_le_exp ‖x‖]
      _ = Real.exp (k * ‖x‖) := by rw [← Real.exp_nat_mul]
  calc Real.exp (-a * ‖x‖ ^ 2) * (1 + ‖x‖) ^ k
      ≤ Real.exp (-a * ‖x‖ ^ 2) * Real.exp (k * ‖x‖) := by gcongr
    _ = Real.exp (-a * ‖x‖ ^ 2 + k * ‖x‖) := (Real.exp_add _ _).symm
    _ ≤ Real.exp (a + k ^ 2 / (4 * a) + k) := by
        apply Real.exp_le_exp.2
        have h2 : -a * ‖x‖ ^ 2 + k * ‖x‖ ≤ k ^ 2 / (4 * a) := by
          have : k ^ 2 / (4 * a) - (-a * ‖x‖ ^ 2 + k * ‖x‖) = (2 * a * ‖x‖ - k) ^ 2 / (4 * a) := by
            field_simp; ring
          nlinarith [div_nonneg (sq_nonneg (2 * a * ‖x‖ - k)) (by positivity : (0:ℝ) ≤ 4 * a)]
        have hk : (0 : ℝ) ≤ k := Nat.cast_nonneg k
        linarith

/-- **Ewald reciprocal-space identity, arbitrary triclinic cell.**
`cell` are the three cell vectors, `recip` the reciprocal vectors (`aᵢ · bⱼ = δᵢⱼ`, no 2π).
The sum over all periodic images of a Gaussian charge cloud of width `α` equals the
reciprocal-lattice sum with Gaussian damping. -/
theorem ewald_gaussian_identity
    (cell recip : Module.Basis (Fin 3) ℝ (EuclideanSpace ℝ (Fin 3)))
    (dual : ∀ i j, inner ℝ (cell i) (recip j) = if i = j then (1 : ℝ) else 0)
    {α : ℝ} (hα : 0 < α) (r : EuclideanSpace ℝ (Fin 3)) :
    ∑' n : Fin 3 → ℤ, cexp (-(α : ℂ) * (‖r + ∑ i, (n i : ℝ) • cell i‖ : ℂ) ^ 2) =
      ((volume (ZSpan.fundamentalDomain cell)).toReal : ℂ)⁻¹ *
        ∑' n : Fin 3 → ℤ,
          ((π / α : ℂ) ^ ((3 : ℂ) / 2) *
            cexp (-(π : ℂ) ^ 2 * (‖∑ i, (n i : ℝ) • recip i‖ : ℂ) ^ 2 / α)) *
          expTwoPiI (inner ℝ r (∑ i, (n i : ℝ) • recip i) : ℝ) := by
  set f : EuclideanSpace ℝ (Fin 3) → ℂ := fun v => cexp (-(α : ℂ) * (‖v‖ : ℂ) ^ 2) with hf
  have hF : ∀ w, 𝓕 f w = (π / α : ℂ) ^ ((3 : ℂ) / 2) * cexp (-(π : ℂ) ^ 2 * (‖w‖ : ℂ) ^ 2 / α) := by
    intro w
    have h := fourier_gaussian_innerProductSpace (V := EuclideanSpace ℝ (Fin 3)) (b := (α : ℂ))
      (by simpa using hα) w
    simpa [hf, finrank_euclideanSpace] using h
  obtain ⟨C, hC⟩ := gaussian_decay (V := EuclideanSpace ℝ (Fin 3)) hα 4
  have hdual : Summable fun n : Fin 3 → ℤ => 𝓕 f (∑ i, (n i : ℝ) • recip i) := by
    have hβ : 0 < π ^ 2 / α := by positivity
    obtain ⟨D, hD⟩ := gaussian_decay (V := EuclideanSpace ℝ (Fin 3)) hβ 4
    have h := summable_lattice_of_decay recip
      (fun v => cexp (-((π ^ 2 / α : ℝ) : ℂ) * (‖v‖ : ℂ) ^ 2)) D 4 (by norm_num) (by simpa using hD) 0
    refine (h.mul_left ((π / α : ℂ) ^ ((3 : ℂ) / 2))).congr fun n => ?_
    rw [hF]
    congr 2
    push_cast
    rw [zero_add]
    ring
  have key := tsum_lattice_eq_tsum_fourier cell recip (fun i j => by convert dual i j) f
    (by fun_prop) C 4 (by norm_num) (fun v => by simpa [hf] using hC v) hdual r
  simpa only [hF] using key

end Lupine.ExternalMath

#print axioms Lupine.ExternalMath.ewald_gaussian_identity
