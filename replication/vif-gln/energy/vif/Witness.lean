import VifGeneral.TwoRows

/-! # An admissible square root in the two-row orbital basis

The two column-parity modes give a Gram decomposition of every real symmetric
block with equal diagonal entries. Use it both for the square root and for the
Pauli slack. No variational or spectral assumption enters the construction.
-/

open Matrix ComplexConjugate VIF VIF.TwoRows
open scoped ComplexOrder MatrixOrder Matrix.Norms.L2Operator

noncomputable section
namespace Rhizo.TwoRows

/-- Four identical blocks, one for each (row, spin) channel. -/
def root (c a : ℝ) : Matrix Orb Orb ℂ :=
  Matrix.of fun x y =>
    if x.2 = y.2 then if x.1 = y.1 then ((a*c : ℝ) : ℂ) else (a : ℂ) else 0

private def block (d b : ℝ) : Matrix Orb Orb ℂ :=
  Matrix.of fun x y =>
    if x.2 = y.2 then if x.1 = y.1 then (d : ℂ) else (b : ℂ) else 0

private lemma block_hermitian (d b : ℝ) : (block d b)ᴴ = block d b := by
  apply Matrix.ext
  intro x y
  simp [conjTranspose_apply, block, eq_comm]
  split_ifs <;> simp

private lemma block_square (d b : ℝ) :
    block d b * block d b = block (d^2 + b^2) (2*d*b) := by
  apply Matrix.ext
  rintro ⟨i,r⟩ ⟨j,t⟩
  simp only [mul_apply, Fintype.sum_prod_type (α₁ := Fin 2) (α₂ := Fin 2 × Fin 2),
    Fin.sum_univ_two, block, of_apply]
  fin_cases i <;> fin_cases j <;> by_cases h : r = t <;> simp [ite_mul, h] <;> ring

/-- The even and odd column combinations diagonalize every channel block. -/
private lemma block_psd {d b : ℝ} (hp : 0 ≤ d+b) (hm : 0 ≤ d-b) :
    (block d b).PosSemidef := by
  have e : block d b =
      (((d+b)/4 : ℝ) : ℂ) • ((block 1 1)ᴴ * block 1 1) +
      (((d-b)/4 : ℝ) : ℂ) • ((block 1 (-1))ᴴ * block 1 (-1)) := by
    rw [block_hermitian, block_hermitian, block_square, block_square]
    apply Matrix.ext
    intro x y
    simp only [Matrix.add_apply, Matrix.smul_apply, smul_eq_mul, block, of_apply]
    split_ifs <;> push_cast <;> ring
  rw [e]
  have p : 0 ≤ (d+b)/4 := by linarith
  have m : 0 ≤ (d-b)/4 := by linarith
  exact ((posSemidef_conjTranspose_mul_self _).smul (by exact_mod_cast p)).add
    ((posSemidef_conjTranspose_mul_self _).smul (by exact_mod_cast m))

theorem root_hermitian (c a : ℝ) : (root c a)ᴴ = root c a :=
  block_hermitian (a*c) a

theorem root_psd {c a : ℝ} (hc : 1 ≤ c) (ha : 0 ≤ a) : (root c a).PosSemidef := by
  change (block (a*c) a).PosSemidef
  apply block_psd <;> nlinarith

theorem root_square_psd (c a : ℝ) : (root c a * root c a).PosSemidef := by
  have h := posSemidef_conjTranspose_mul_self (root c a)
  rwa [root_hermitian] at h

/-- The constructed root is the principal square root of the density. -/
theorem root_sqrt {c a : ℝ} (hc : 1 ≤ c) (ha : 0 ≤ a) :
    CFC.sqrt (root c a * root c a) = root c a :=
  CFC.sqrt_mul_self _ (root_psd hc ha).nonneg

theorem root_pauli {c a : ℝ} (hc : 1 ≤ c) (hn : 8*a^2*(1+c^2) = 3) :
    (1 - root c a * root c a).PosSemidef := by
  have e : 1 - root c a * root c a = block (1 - ((a*c)^2 + a^2)) (-(2*(a*c)*a)) := by
    change 1 - block (a*c) a * block (a*c) a = _
    rw [block_square]
    apply Matrix.ext
    rintro ⟨i,r⟩ ⟨j,t⟩
    simp only [Matrix.sub_apply, Matrix.one_apply, Prod.mk.injEq, block, of_apply]
    by_cases h : r = t <;> by_cases k : i = j <;> simp [h, k]
  rw [e]
  apply block_psd
  · nlinarith [sq_nonneg (a*c - a)]
  · nlinarith [mul_nonneg (sq_nonneg a) (show 0 ≤ c by linarith)]

theorem root_diag {c a : ℝ} (hn : 8*a^2*(1+c^2) = 3) (x : Orb) :
    (root c a * root c a) x x = (3 : ℂ)/8 := by
  have h : (a*c)^2 + a^2 = 3/8 := by nlinarith
  change (block (a*c) a * block (a*c) a) x x = _
  rw [block_square, h]
  simp [block]

theorem root_dens {c a : ℝ} (hn : 8*a^2*(1+c^2) = 3) :
    Partner.dens (root c a) = fun _ => (3 : ℝ)/8 := by
  funext x
  rw [Partner.dens, root_diag hn]
  norm_num

theorem root_trace_eq {c a : ℝ} (hn : 8*a^2*(1+c^2) = 3) :
    trace (root c a * root c a) = 3 := by
  simp only [trace, diag, root_diag hn]
  norm_num [Orb, Fintype.card_prod]

theorem root_trace {c a : ℝ} (hn : 8*a^2*(1+c^2) = 3) :
    (trace (root c a * root c a)).re = 3 := by
  rw [root_trace_eq hn]
  norm_num

end Rhizo.TwoRows
end
