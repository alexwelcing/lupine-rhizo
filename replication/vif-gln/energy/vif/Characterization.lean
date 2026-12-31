import Pair

/-!
# Exactly when the VIF pair floor is attained

The two hopping terms couple columns within each ordered channel pair.
The only surviving block has shape [[c, 1], [1, c]] times a complex
amplitude. Mixing rows becomes possible precisely at the endpoint.
-/

open Matrix VIF VIF.TwoRows
open OpenDistillationFactory.Materials
namespace Rhizo.TwoRows

/-- Coordinate description of the unshifted ground space. No Hermitian or
density constraints are imposed here. The (0,1) column entry is the
amplitude of the entire block. -/
def InPairKernel (c u : ℝ) (ψ : Matrix Orb Orb ℂ) : Prop :=
  ∀ i j : PairChannel,
    ψ (0,i) (0,j) = (c : ℂ) * ψ (0,i) (1,j) ∧
    ψ (1,i) (0,j) = ψ (0,i) (1,j) ∧
    ψ (1,i) (1,j) = (c : ℂ) * ψ (0,i) (1,j) ∧
    (i.1 = j.1 ∨ u = 1 ∨ ψ (0,i) (1,j) = 0)

private theorem scalar_eq_iff {w c : ℝ} (hw : w ≤ 1) (hc : 1 ≤ c) (he : 2*c^2 = c + 2)
    (a b d e : ℝ) : TwoRowPartner.gap c w a b d e = 0 ↔
    a = c*b ∧ d = b ∧ e = c*b ∧ (w = 1 ∨ b = 0) := by
  constructor
  · intro h
    have cp : 0 < c := by linarith
    have hw₀ : 0 ≤ 1 - w := by linarith
    have hp : 0 < 2*c - w := by linarith
    have hsq := (TwoRowPartner.squares c w a b d e he).symm
    rw [h, mul_zero, add_eq_zero_iff_of_nonneg, add_eq_zero_iff_of_nonneg,
      add_eq_zero_iff_of_nonneg] at hsq <;> try positivity
    obtain ⟨⟨⟨h₁, h₂⟩, h₃⟩, h₄⟩ := hsq
    have h₁' : c*(b+d) = a+e :=
      sub_eq_zero.mp (sq_eq_zero_iff.mp ((mul_eq_zero.mp h₁).resolve_left (by norm_num)))
    have h₃' : a = e :=
      sub_eq_zero.mp (sq_eq_zero_iff.mp ((mul_eq_zero.mp h₃).resolve_left (by positivity)))
    have h₄' : b = d :=
      sub_eq_zero.mp (sq_eq_zero_iff.mp ((mul_eq_zero.mp h₄).resolve_left (by positivity)))
    subst e
    subst d
    have ha : a = c*b := by linarith
    refine ⟨ha, rfl, ha, ?_⟩
    by_cases h' : w = 1
    · exact Or.inl h'
    · right
      have hz : a + a = 0 := sq_eq_zero_iff.mp ((mul_eq_zero.mp h₂).resolve_left
        (mul_ne_zero cp.ne' (sub_ne_zero.mpr (Ne.symm h'))))
      exact (mul_eq_zero.mp (show c*b = 0 by linarith)).resolve_left cp.ne'
  · rintro ⟨ha, hd, heq, h | h⟩ <;> subst a <;> subst d <;> subst e
    · subst w
      exact TwoRowPartner.saturated c b he
    · subst b
      simp [TwoRowPartner.gap, TwoRowPartner.pair]

private theorem block_eq_iff {w c : ℝ} (hw : w ≤ 1) (hc : 1 ≤ c) (he : 2*c^2 = c + 2)
    (a b d e : ℂ) : blockGap c w a b d e = 0 ↔
    a = (c : ℂ)*b ∧ d = b ∧ e = (c : ℂ)*b ∧ (w = 1 ∨ b = 0) := by
  have ht : 1 < c := by nlinarith
  unfold blockGap
  rw [add_eq_zero_iff_of_nonneg (TwoRowPartner.gap_nonneg he ht hw _ _ _ _)
    (TwoRowPartner.gap_nonneg he ht hw _ _ _ _),
    scalar_eq_iff hw hc he, scalar_eq_iff hw hc he]
  simp only [Complex.ext_iff, Complex.mul_re, Complex.mul_im, Complex.ofReal_re,
    Complex.ofReal_im, Complex.zero_re, Complex.zero_im, zero_mul, sub_zero, add_zero]
  tauto

private theorem contribution_eq_iff {u c : ℝ} (h1 : u ≤ 1) (hc : 1 ≤ c)
    (he : 2*c^2 = c + 2) (ψ : Matrix Orb Orb ℂ) (i j : PairChannel) :
    contribution c u ψ i j = 0 ↔
    ψ (0,i) (0,j) = (c : ℂ) * ψ (0,i) (1,j) ∧
    ψ (1,i) (0,j) = ψ (0,i) (1,j) ∧
    ψ (1,i) (1,j) = (c : ℂ) * ψ (0,i) (1,j) ∧
    (i.1 = j.1 ∨ u = 1 ∨ ψ (0,i) (1,j) = 0) := by
  have hw : (if i.1 = j.1 then 1 else u) ≤ 1 := by split <;> simp [h1]
  unfold contribution
  rw [block_eq_iff hw hc he]
  by_cases h : i.1 = j.1 <;> simp [h]

/-- Equality in the trace bound is equivalent to the block shape and the
row restriction. This characterization also applies to non-Hermitian states. -/
theorem pair_eq_iff {u c : ℝ} (h1 : u ≤ 1) (hc : 1 ≤ c) (he : 2*c^2 = c + 2)
    (ψ : Matrix Orb Orb ℂ) :
    (trace (ψᴴ * Partner.pair (ThreeSpins.T _) (W u) ψ)).re =
      -2*c * (trace (ψᴴ * ψ)).re ↔ InPairKernel c u ψ := by
  have hsum (i : PairChannel) : 0 ≤ ∑ j, contribution c u ψ i j :=
    Finset.sum_nonneg fun j _ => contribution_nonneg h1 hc he ψ i j
  have aux (x y : ℝ) : x = -2*c * y ↔ x + 2*c*y = 0 := by
    constructor <;> intro <;> linarith
  rw [aux, pair_gap]
  constructor
  · intro h i j
    have hi := (Finset.sum_eq_zero_iff_of_nonneg (fun i _ => hsum i)).mp h i (Finset.mem_univ i)
    have hij := (Finset.sum_eq_zero_iff_of_nonneg
      (fun j _ => contribution_nonneg h1 hc he ψ i j)).mp hi j (Finset.mem_univ j)
    exact (contribution_eq_iff h1 hc he ψ i j).mp hij
  · intro h
    exact Finset.sum_eq_zero fun i _ => Finset.sum_eq_zero fun j _ =>
      (contribution_eq_iff h1 hc he ψ i j).mpr (h i j)

end Rhizo.TwoRows
