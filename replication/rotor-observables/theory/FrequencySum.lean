import VifGeneral.Roads

/-!
# Harmonic wavenumber sums from the area of a shifted count

Take two stable finite harmonic systems with the same number of modes. Each squared
wavenumber is a generalized eigenvalue. The count must be integrated in wavenumber,
even though its argument in the pencil is the squared wavenumber.
-/

open Matrix MeasureTheory VIF
namespace Rhizo.FrequencySum

/-- Exact spectral hypotheses for a nonnegative harmonic problem.
The columns of `C` give a complete basis orthonormal in the mass metric. -/
structure Modes (n : Type) [Fintype n] [DecidableEq n] where
  K : Matrix n n ℝ
  M : Matrix n n ℝ
  C : Matrix n n ℝ
  ν : n → ℝ
  nonneg : ∀ i, 0 ≤ ν i
  basis : IsUnit C
  metric : Cᵀ * M * C = 1
  stiffness : Cᵀ * K * C = diagonal fun i => (ν i) ^ 2

namespace Modes
variable {n : Type} [Fintype n] [DecidableEq n] (X : Modes n)

/-- Integral of the strict count below wavenumber `w`. -/
noncomputable def area (top : ℝ) :=
  ∫ w in Set.Ioc 0 top, (negIdx (X.K - (w ^ 2) • X.M) : ℝ)

/-- Pull the count on the squared spectrum back to a linear frequency axis. -/
lemma count_frequency (w : ℝ) (hw : 0 ≤ w) :
    (negIdx (X.K - (w ^ 2) • X.M) : ℝ) =
    (negIdx (diagonal X.ν - w • (1 : Matrix n n ℝ)) : ℝ) := by
  rw [count_steps X.basis X.metric X.stiffness,
    count_steps (H := diagonal X.ν) (S := 1) (C := 1) (ε := X.ν)
      isUnit_one (by simp) (by simp)]
  refine Finset.sum_congr rfl fun i _ => ?_
  simp only [sq_lt_sq₀ (X.nonneg i) hw]

/-- A finite upper cutoff above all modes turns the area below the staircase into
a sum of deficits. Subtracting it from the rectangle recovers the frequency sum. -/
theorem frequency_sum (top : ℝ) (h : ∀ i, X.ν i ≤ top) :
    ∑ i, X.ν i = (Fintype.card n : ℝ) * top - X.area top := by
  have bound := area_law (H := diagonal X.ν) (S := 1) (C := 1) (ε := X.ν)
    isUnit_one (by simp) (by simp) (μ := top) X.nonneg
  have e : X.area top =
      ∫ w in Set.Ioc 0 top, (negIdx (diagonal X.ν - w • (1 : Matrix n n ℝ)) : ℝ) := by
    refine setIntegral_congr_fun measurableSet_Ioc fun w hw => ?_
    exact X.count_frequency w hw.1.le
  rw [e, ← bound]
  simp_rw [fun i => max_eq_left (sub_nonneg.mpr (h i))]
  rw [Finset.sum_sub_distrib]
  simp [nsmul_eq_mul]

/-- For equal mode counts the rectangles cancel. The order of the area difference
reverses relative to the order of the frequency difference. Use `hc/2` for the
zero-point conversion factor in consistent units. -/
theorem zero_point_difference (Y : Modes n) (top factor : ℝ)
    (hx : ∀ i, X.ν i ≤ top) (hy : ∀ i, Y.ν i ≤ top) :
    factor * ((∑ i, Y.ν i) - (∑ i, X.ν i)) = factor * (X.area top - Y.area top) := by
  rw [X.frequency_sum top hx, Y.frequency_sum top hy]
  ring

end Modes
end Rhizo.FrequencySum

#print axioms Rhizo.FrequencySum.Modes.count_frequency
#print axioms Rhizo.FrequencySum.Modes.frequency_sum
#print axioms Rhizo.FrequencySum.Modes.zero_point_difference
