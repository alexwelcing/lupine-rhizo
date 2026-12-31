import VifGeneral.TwoRows

/-!
# The repulsion and its null directions

Use VIF's orbital order (column, row, spin). Within each column, the two
spin sums couple by the real matrix with diagonal 1 and off-diagonal u.
The row difference costs no energy at u = 1. No assumption on the sign
or mass of the test vector is needed.
-/

open Matrix VIF VIF.TwoRows
noncomputable section
namespace Rhizo.TwoRows

/-- Total of the two spin coordinates on the site in column i and row j. -/
def site (d : Orb → ℝ) (i j : Fin 2) : ℝ := d (i, j, 0) + d (i, j, 1)

/-- The direct term splits into column totals and row differences. -/
theorem coulomb_squares (u : ℝ) (d : Orb → ℝ) :
    Partner.coulomb (W u) d d = ∑ i : Fin 2,
      ((1 + u) / 2 * (site d i 0 + site d i 1)^2 +
       (1 - u) / 2 * (site d i 0 - site d i 1)^2) := by
  simp only [Partner.coulomb, W, of_apply, site, Fintype.sum_prod_type, Fin.sum_univ_two]
  simp
  ring

/-- Positivity for the repulsion on all eight spin orbitals. -/
theorem W_psd {u : ℝ} (h0 : 0 ≤ u) (h1 : u ≤ 1) : (W u).PosSemidef := by
  refine posSemidef_iff_dotProduct_mulVec.mpr ⟨?_, ?_⟩
  · change (W u)ᴴ = W u
    ext x y
    simp [W, eq_comm]
  · intro d
    have hd : star d ⬝ᵥ (W u *ᵥ d) = Partner.coulomb (W u) d d := by
      simp only [dotProduct, mulVec, star_trivial, Finset.mul_sum, Partner.coulomb]
      exact Finset.sum_congr rfl fun x _ => Finset.sum_congr rfl fun y _ => by ring
    rw [hd, coulomb_squares]
    have hu : 0 ≤ 1 - u := sub_nonneg.mpr h1
    exact Finset.sum_nonneg fun i _ => by positivity

/-- Below the endpoint all site sums must vanish. At u = 1 only the
two column totals must vanish. The test vector can be a density error. -/
theorem coulomb_eq {u : ℝ} (h0 : 0 ≤ u) (h1 : u ≤ 1) (d : Orb → ℝ) :
    Partner.coulomb (W u) d d = 0 ↔
      (∀ i : Fin 2, site d i 0 + site d i 1 = 0) ∧
      (u < 1 → ∀ i j : Fin 2, site d i j = 0) := by
  have hp : 0 < (1 + u) / 2 := by positivity
  have hm : 0 ≤ (1 - u) / 2 := div_nonneg (sub_nonneg.mpr h1) (by norm_num)
  rw [coulomb_squares, Finset.sum_eq_zero_iff_of_nonneg]
  · simp only [Finset.mem_univ, forall_const]
    constructor
    · intro hz
      have h i := (add_eq_zero_iff_of_nonneg (mul_nonneg hp.le (sq_nonneg _))
        (mul_nonneg hm (sq_nonneg _))).mp (hz i)
      have total (i : Fin 2) : site d i 0 + site d i 1 = 0 :=
        sq_eq_zero_iff.mp ((mul_eq_zero.mp (h i).1).resolve_left hp.ne')
      refine ⟨total, ?_⟩
      intro hu i j
      have hlt : 0 < (1 - u) / 2 := div_pos (sub_pos.mpr hu) (by norm_num)
      have diff : site d i 0 - site d i 1 = 0 :=
        sq_eq_zero_iff.mp ((mul_eq_zero.mp (h i).2).resolve_left hlt.ne')
      have hj : j = 0 ∨ j = 1 := by omega
      rcases hj with rfl | rfl <;> linarith only [total i, diff]
    · rintro ⟨total, sites⟩ i
      rcases h1.eq_or_lt with hu | hu
      · simp [hu, total i]
      · simp [sites hu]
  · intro i _
    exact add_nonneg (mul_nonneg hp.le (sq_nonneg _)) (mul_nonneg hm (sq_nonneg _))

end Rhizo.TwoRows
end
