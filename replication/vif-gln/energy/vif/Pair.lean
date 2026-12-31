import VifGeneral.TwoRows
import PartnerFloor

/-!
# The pair certificate in the VIF matrix representation

A pair state need not be Hermitian. Group the Hilbert–Schmidt sum into
ordered channel pairs, then send the real and imaginary parts separately
through the scalar certificate from `PartnerFloor`.
-/

open Matrix ComplexConjugate VIF VIF.TwoRows
open OpenDistillationFactory.Materials
namespace Rhizo.TwoRows
noncomputable section

/-- A row and spin, leaving only the two column indices in a block. -/
abbrev PairChannel := Fin 2 × Fin 2

private def blockTrace (ψ φ : Matrix Orb Orb ℂ) (i j : PairChannel) : ℝ :=
  ∑ x : Fin 2, ∑ y : Fin 2, (conj (ψ (x,i) (y,j)) * φ (x,i) (y,j)).re

private theorem trace_blocks (ψ φ : Matrix Orb Orb ℂ) :
    (trace (ψᴴ * φ)).re = ∑ i : PairChannel, ∑ j : PairChannel, blockTrace ψ φ i j := by
  simp only [trace, diag, mul_apply, conjTranspose_apply, Complex.re_sum]
  rw [Finset.sum_comm]
  simp only [Fintype.sum_prod_type (α₁ := Fin 2) (α₂ := PairChannel), blockTrace,
    Fin.sum_univ_two, Finset.sum_add_distrib, RCLike.star_def]

private def otherCol (x : Fin 2) : Fin 2 := if x = 0 then 1 else 0

private theorem hop_left (ψ : Matrix Orb Orb ℂ) (x : Fin 2) (i : PairChannel) (z : Orb) :
    (ThreeSpins.T PairChannel * ψ) (x,i) z = -ψ (otherCol x,i) z := by
  rw [mul_apply, Fintype.sum_prod_type, Fin.sum_univ_two]
  fin_cases x <;> simp [ThreeSpins.T, otherCol, ite_mul]

private theorem hop_right (ψ : Matrix Orb Orb ℂ) (z : Orb) (y : Fin 2) (j : PairChannel) :
    (ψ * ThreeSpins.T PairChannel) z (y,j) = -ψ z (otherCol y,j) := by
  rw [mul_apply, Fintype.sum_prod_type, Fin.sum_univ_two]
  fin_cases y <;> simp [ThreeSpins.T, otherCol, mul_ite]

/-- The sum of the two real certificates for one complex block. -/
def blockGap (c w : ℝ) (a b d e : ℂ) : ℝ :=
  TwoRowPartner.gap c w a.re b.re d.re e.re +
  TwoRowPartner.gap c w a.im b.im d.im e.im

private theorem block_identity (c w : ℝ) (a b d e : ℂ) :
    ((conj a * (-d + -b - (w : ℂ) * a)).re + (conj b * (-e + -a)).re) +
    ((conj d * (-a + -e)).re + (conj e * (-b + -d - (w : ℂ) * e)).re) +
    2*c * (((conj a * a).re + (conj b * b).re) +
      ((conj d * d).re + (conj e * e).re)) = blockGap c w a b d e := by
  simp only [blockGap, TwoRowPartner.gap, TwoRowPartner.pair, Complex.mul_re,
    Complex.mul_im, Complex.conj_re, Complex.conj_im, Complex.sub_re, Complex.sub_im,
    Complex.add_re, Complex.add_im, Complex.neg_re, Complex.neg_im, Complex.ofReal_re,
    Complex.ofReal_im]
  ring

/-- Contribution of one ordered pair of channels to the total trace excess. -/
def contribution (c u : ℝ) (ψ : Matrix Orb Orb ℂ) (i j : PairChannel) : ℝ :=
  blockGap c (if i.1 = j.1 then 1 else u)
    (ψ (0,i) (0,j)) (ψ (0,i) (1,j)) (ψ (1,i) (0,j)) (ψ (1,i) (1,j))

/-- Exact trace identity with the VIF hopping and repulsion, before imposing the floor equation. -/
theorem pair_gap (c u : ℝ) (ψ : Matrix Orb Orb ℂ) :
    (trace (ψᴴ * Partner.pair (ThreeSpins.T _) (W u) ψ)).re +
    2*c * (trace (ψᴴ * ψ)).re = ∑ i : PairChannel, ∑ j : PairChannel, contribution c u ψ i j := by
  rw [trace_blocks, trace_blocks, Finset.mul_sum, ← Finset.sum_add_distrib]
  refine Finset.sum_congr rfl fun i _ => ?_
  rw [Finset.mul_sum, ← Finset.sum_add_distrib]
  refine Finset.sum_congr rfl fun j _ => ?_
  simp only [blockTrace, Fin.sum_univ_two, Partner.pair, Matrix.sub_apply, Matrix.add_apply,
    hop_left, hop_right, Partner.rep, W, of_apply, otherCol, contribution]
  simp only [ite_true, ite_false, zero_ne_one, one_ne_zero,
    Complex.ofReal_zero, zero_mul, sub_zero]
  exact block_identity _ _ _ _ _ _

/-- The scalar square certificate rules out negative contributions separately. -/
theorem contribution_nonneg {u c : ℝ} (h1 : u ≤ 1) (hc : 1 ≤ c)
    (he : 2*c^2 = c + 2) (ψ : Matrix Orb Orb ℂ) (i j : PairChannel) :
    0 ≤ contribution c u ψ i j := by
  have ht : 1 < c := by nlinarith
  have hw : (if i.1 = j.1 then 1 else u) ≤ 1 := by split <;> simp [h1]
  exact add_nonneg (TwoRowPartner.gap_nonneg he ht hw _ _ _ _)
    (TwoRowPartner.gap_nonneg he ht hw _ _ _ _)

/-- The unshifted pair bound for every complex wave, including non-Hermitian waves. -/
theorem pair_floor {u c : ℝ} (h1 : u ≤ 1) (hc : 1 ≤ c) (he : 2*c^2 = c + 2)
    (ψ : Matrix Orb Orb ℂ) :
    -2*c * (trace (ψᴴ * ψ)).re ≤ (trace (ψᴴ * Partner.pair (ThreeSpins.T _) (W u) ψ)).re := by
  have h : 0 ≤ (trace (ψᴴ * Partner.pair (ThreeSpins.T _) (W u) ψ)).re +
      2*c * (trace (ψᴴ * ψ)).re := by
    rw [pair_gap]
    exact Finset.sum_nonneg fun i _ => Finset.sum_nonneg fun j _ =>
      contribution_nonneg h1 hc he ψ i j
  linarith

/-- Four identical blocks attain the bound at every scale. -/
theorem pair_saturated {c : ℝ} (he : 2*c^2 = c + 2) (u a : ℝ) (ψ : Matrix Orb Orb ℂ)
    (hψ : ∀ x y : Orb, ψ x y = if x.2 = y.2 then
      if x.1 = y.1 then ((a*c : ℝ) : ℂ) else (a : ℂ) else 0) :
    (trace (ψᴴ * Partner.pair (ThreeSpins.T _) (W u) ψ)).re =
      -2*c * (trace (ψᴴ * ψ)).re := by
  have z : (trace (ψᴴ * Partner.pair (ThreeSpins.T _) (W u) ψ)).re +
      2*c * (trace (ψᴴ * ψ)).re = 0 := by
    rw [pair_gap]
    refine Finset.sum_eq_zero fun i _ => Finset.sum_eq_zero fun j _ => ?_
    have g (w : ℝ) : TwoRowPartner.gap c w 0 0 0 0 = 0 := by
      simp [TwoRowPartner.gap, TwoRowPartner.pair]
    by_cases h : i = j
    · subst j
      simp [contribution, blockGap, hψ, g, mul_comm a c, TwoRowPartner.saturated c a he]
    · simp [contribution, blockGap, hψ, h, g]
  linarith

end
end Rhizo.TwoRows
