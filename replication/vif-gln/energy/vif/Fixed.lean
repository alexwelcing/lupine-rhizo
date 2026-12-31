import Ordering

/-!
# One trial state for the entire violation interval

Freeze the positive eight-entry guide at the contact or at the rational
upper end of its enclosure. At a fixed state the unnormalized difference
from the attained Müller minimum is affine in the repulsion. Its positive
value at zero determines which side of contact gives a violation.
-/

open VIF VIF.TwoRows VIF.ThreeSpins Matrix
namespace Rhizo.TwoRows
noncomputable section

def trialGap (u : ℝ) (x : Pos → ℝ) : ℝ := form u x - level u * mass x

/-- Interpolation and extrapolation with no division by the parameter v. -/
theorem trialGap_affine (u v : ℝ) (x : Pos → ℝ) :
    v * trialGap u x = (v-u) * trialGap 0 x + u * trialGap v x := by
  have hc (p : Pos) : v * cost u p = (v-u) * cost 0 p + u * cost v p := by
    unfold cost
    split_ifs <;> ring
  have he (p q : Pos) : v * TwoRows.H u p q =
      (v-u) * TwoRows.H 0 p q + u * TwoRows.H v p q := by
    simp only [entries]
    by_cases e : p = q
    · simp only [ite_eq_left e]
      linear_combination hc p
    · simp only [ite_eq_right e]
      ring
  have hf : v * form u x = (v-u) * form 0 x + u * form v x := by
    simp only [form, Finset.mul_sum, ← Finset.sum_add_distrib]
    refine Finset.sum_congr rfl fun p _ => Finset.sum_congr rfl fun q _ => ?_
    linear_combination (x p * x q) * he p q
  unfold trialGap level
  linear_combination hf

private theorem positive_at_zero {x : Pos → ℝ} (hm : 0 < mass x) :
    0 < trialGap 0 x := by
  obtain ⟨v, hv, -, h⟩ := ordering
  have hv0 : 0 < v := (show 0 < lo by norm_num [lo]).trans hv.1
  obtain ⟨E, hE, hf⟩ := (h 0 ⟨le_rfl, zero_le_one⟩).1 hv0
  exact sub_pos.mpr ((mul_lt_mul_of_pos_right hE hm).trans_le (hf x))

private theorem beats_all {u : ℝ} (h0 : 0 ≤ u) (h1 : u ≤ 1)
    {x : Pos → ℝ} (hm : 0 < mass x) (he : trialGap u x < 0)
    {s : Matrix Orb Orb ℂ} (hs : sᴴ = s) (h3 : (trace (s*s)).re = 3) :
    form u x < Partner.mueller (ThreeSpins.T _) (W u) s * mass x :=
  lt_of_lt_of_le (sub_neg.mp he)
    (mul_le_mul_of_nonneg_right (hermitian_floor h0 h1 hs h3) hm.le)

/-- The state at contact attains the minimum there and beats every
mass-three Hermitian root at every larger repulsion up to one. -/
theorem fixed_violation :
    ∃ v ∈ Set.Ioo lo hi, crossing v = 0 ∧
      let x := guide v (level v)
      0 < mass x ∧ form v x = level v * mass x ∧
        ∀ u : ℝ, v < u → u ≤ 1 → ∀ s : Matrix Orb Orb ℂ, sᴴ = s →
          (trace (s*s)).re = 3 →
          form u x < Partner.mueller (ThreeSpins.T _) (W u) s * mass x := by
  obtain ⟨v, hv, hz, h⟩ := ordering
  have hv0 : 0 < v := (show 0 < lo by norm_num [lo]).trans hv.1
  have hv1 : v ≤ 1 := hv.2.le.trans (by norm_num [hi])
  obtain ⟨-, hm, he⟩ := (h v ⟨hv0.le, hv1⟩).2.1 rfl
  refine ⟨v, hv, hz, hm, he, ?_⟩
  intro u hu h1 s hs h3
  refine beats_all (hv0.trans hu).le h1 hm ?_ hs h3
  have hg := trialGap_affine u v (guide v (level v))
  rw [show trialGap v (guide v (level v)) = 0 from sub_eq_zero.mpr he,
    mul_zero, add_zero] at hg
  have hn := mul_neg_of_neg_of_pos (sub_neg.mpr hu) (positive_at_zero hm)
  rw [← hg] at hn
  exact neg_of_mul_neg_right hn hv0.le

/-- Explicit fixed trial with the rational parameter hi and the same
normalization convention as Gökmen's three-electron theorem. -/
theorem fixed_violation_hi {u : ℝ} (hu : hi ≤ u) (h1 : u ≤ 1)
    {s : Matrix Orb Orb ℂ} (hs : sᴴ = s) (h3 : (trace (s*s)).re = 3) :
    let x := guide hi (level hi)
    (∑ p, ∑ q, x p * TwoRows.H u p q * x q) <
      Partner.mueller (ThreeSpins.T _) (W u) s * ∑ p, x p ^ 2 := by
  have hp : 0 < hi := by norm_num [hi]
  obtain ⟨hb, hab, -⟩ := bounds hp.le (by norm_num [hi])
  have ha : 1 < A hi (level hi) := by linarith
  have hb' : 1 < B hi (level hi) := by linarith
  have hm := guide_mass ha hb'
  have hh : trialGap hi (guide hi (level hi)) < 0 :=
    sub_neg.mpr (trial_strict ha hb' bracket.2)
  have h0 := hp.trans_le hu
  refine beats_all h0.le h1 hm ?_ hs h3
  have hg := trialGap_affine u hi (guide hi (level hi))
  have hn := add_neg_of_nonpos_of_neg
    (mul_nonpos_of_nonpos_of_nonneg (sub_nonpos.mpr hu) (positive_at_zero hm).le)
    (mul_neg_of_pos_of_neg h0 hh)
  rw [← hg] at hn
  exact neg_of_mul_neg_right hn hp.le

end
end Rhizo.TwoRows
