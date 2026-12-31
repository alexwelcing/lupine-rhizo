import Mathlib.LinearAlgebra.Matrix.Trace
import Mathlib.Tactic.Ring

/-!
Translation-invariant force kernels with site-dependent inverse masses.
The proof uses the whole translation group. No force-field data enter Lean.
-/
namespace Rhizo.Isotope

variable {G I R : Type} [AddCommGroup G] [Fintype G] [Fintype I] [CommRing R]
  {x y : G → R}

/-- Composition and oriented, unnormalised circular two-point statistics. -/
structure Matched (x y : G → R) : Prop where
  one : ∑ g, x g = ∑ g, y g
  two : ∀ d, ∑ g, x g * x (g + d) = ∑ g, y g * y (g + d)

theorem shifted_one (h : Matched x y) (a : G) :
    ∑ t, x (t + a) = ∑ t, y (t + a) := by
  exact (Equiv.sum_comp (Equiv.addRight a) x).trans
    (h.one.trans (Equiv.sum_comp (Equiv.addRight a) y).symm)

theorem shifted_two (h : Matched x y) (a b : G) :
    ∑ t, x (t + a) * x (t + b) = ∑ t, y (t + a) * y (t + b) := by
  have aux (p : G → R) :
      ∑ t, p (t + a) * p (t + b) = ∑ g, p g * p (g + (b - a)) := by
    refine Fintype.sum_equiv (Equiv.addRight a) _ _ fun t => ?_
    change p (t + a) * p (t + b) = p (t + a) * p ((t + a) + (b - a))
    rw [add_assoc, add_sub_cancel]
  exact (aux x).trans ((h.two _).trans (aux y).symm)

theorem affine_one (h : Matched x y) (a : G) (u v : R) :
    ∑ t, (u + v * x (t + a)) = ∑ t, (u + v * y (t + a)) := by
  simp only [Finset.sum_add_distrib, ← Finset.mul_sum, shifted_one h]

theorem affine_two (h : Matched x y) (a b : G) (u v w z : R) :
    ∑ t, (u + v * x (t + a)) * (w + z * x (t + b)) =
    ∑ t, (u + v * y (t + a)) * (w + z * y (t + b)) := by
  have expand (r s : R) :
      (u + v * r) * (w + z * s) = u*w + (v*w)*r + (u*z)*s + (v*z)*(r*s) := by ring
  simp only [expand, Finset.sum_add_distrib, ← Finset.mul_sum, shifted_one h, shifted_two h]

/-- Omit the constant part of every affine weight. All lower-order terms cancel. -/
theorem affine_three (h : Matched x y) (a b c : G) (u v w z p q : R) :
    (∑ t, (u + v * x (t+a)) * (w + z * x (t+b)) * (p + q * x (t+c))) -
    (∑ t, (u + v * y (t+a)) * (w + z * y (t+b)) * (p + q * y (t+c))) =
    (∑ t, (v * x (t+a)) * (z * x (t+b)) * (q * x (t+c))) -
    (∑ t, (v * y (t+a)) * (z * y (t+b)) * (q * y (t+c))) := by
  have expand (r s t : R) :
      (u + v*r) * (w + z*s) * (p + q*t) =
      u*w*p + (v*w*p)*r + (u*z*p)*s + (u*w*q)*t +
      (v*z*p)*(r*s) + (v*w*q)*(r*t) + (u*z*q)*(s*t) + (v*r)*(z*s)*(q*t) := by ring
  simp only [expand, Finset.sum_add_distrib, ← Finset.mul_sum, shifted_one h, shifted_two h]
  ring

abbrev shift (t : G) : Equiv.Perm (G × I) :=
  (Equiv.addLeft t).prodCongr (Equiv.refl I)

/-- An onsite inverse mass multiplies the corresponding row of the force matrix. -/
def dyn (K : Matrix (G × I) (G × I) R) (u v : I → R) (p : G → R) :
    Matrix (G × I) (G × I) R :=
  Matrix.of fun i j => (u i.2 + v i.2 * p i.1) * K i j

def Invariant (K : Matrix (G × I) (G × I) R) : Prop :=
  ∀ (t : G) i j, K (shift t i) (shift t j) = K i j

variable {K : Matrix (G × I) (G × I) R} (hK : Invariant K) (u v : I → R)
omit [Fintype G] [Fintype I] in
include hK in
theorem row (p : G → R) (t : G) (i j : G × I) :
    dyn K u v p (shift t i) (shift t j) =
    u i.2 * K i j + (v i.2 * K i j) * p (t + i.1) := by
  change (u i.2 + v i.2 * p (t + i.1)) * K (shift t i) (shift t j) = _
  rw [hK]
  ring

variable [IsDomain R] [CharZero R]

/-- If orbit sums coincide, the totals agree. No freeness assumption. -/
theorem by_translation {A : Type} [Fintype A] (f g : A → R) (e : G → Equiv.Perm A)
    (he : ∀ i, ∑ t, f (e t i) = ∑ t, g (e t i)) : ∑ i, f i = ∑ i, g i := by
  have avg (p : A → R) : ∑ i, ∑ t, p (e t i) = (Fintype.card G : R) * ∑ i, p i := by
    rw [Finset.sum_comm]
    simp_rw [Equiv.sum_comp]
    rw [Finset.sum_const, Finset.card_univ, nsmul_eq_mul]
  apply mul_left_cancel₀ (Nat.cast_ne_zero.mpr (Fintype.card_ne_zero (α := G)) :
    (Fintype.card G : R) ≠ 0)
  rw [← avg, ← avg]
  exact Finset.sum_congr rfl fun i _ => he i

include hK in
theorem moment_one (h : Matched x y) :
    (dyn K u v x).trace = (dyn K u v y).trace := by
  simp only [Matrix.trace, Matrix.diag_apply]
  refine by_translation _ _ (fun t : G => shift t) fun i => ?_
  simp only [row hK]
  exact affine_one h _ _ _

omit [AddCommGroup G] [IsDomain R] [CharZero R] in
private theorem expand₂ (A : Matrix (G × I) (G × I) R) :
    (A * A).trace = ∑ z : (G × I) × (G × I), A z.1 z.2 * A z.2 z.1 := by
  rw [Fintype.sum_prod_type]
  simp only [Matrix.trace, Matrix.diag_apply, Matrix.mul_apply]

omit [AddCommGroup G] [IsDomain R] [CharZero R] in
private theorem expand₃ (A : Matrix (G × I) (G × I) R) :
    (A * A * A).trace = ∑ z : (G × I) × (G × I) × (G × I),
      A z.1 z.2.2 * A z.2.2 z.2.1 * A z.2.1 z.1 := by
  rw [Fintype.sum_prod_type]
  simp only [Matrix.trace, Matrix.diag_apply, Matrix.mul_apply, Finset.sum_mul]
  refine Finset.sum_congr rfl fun i _ => ?_
  rw [Fintype.sum_prod_type (fun z : (G × I) × (G × I) => A i z.2 * A z.2 z.1 * A z.1 i)]

include hK in
theorem moment_two (h : Matched x y) :
    (dyn K u v x * dyn K u v x).trace = (dyn K u v y * dyn K u v y).trace := by
  rw [expand₂, expand₂]
  refine by_translation _ _ (fun t : G => (shift t).prodCongr (shift t)) fun i => ?_
  change ∑ t, dyn K u v x (shift t i.1) (shift t i.2) * dyn K u v x (shift t i.2) (shift t i.1) =
         ∑ t, dyn K u v y (shift t i.1) (shift t i.2) * dyn K u v y (shift t i.2) (shift t i.1)
  simp only [row hK]
  exact affine_two h _ _ _ _ _ _

include hK in
/-- Cubic trace difference with all lower-order inverse mass terms removed. -/
theorem moment_three (h : Matched x y) :
    (dyn K u v x * dyn K u v x * dyn K u v x).trace -
    (dyn K u v y * dyn K u v y * dyn K u v y).trace =
    (dyn K 0 v x * dyn K 0 v x * dyn K 0 v x).trace -
    (dyn K 0 v y * dyn K 0 v y * dyn K 0 v y).trace := by
  simp only [expand₃, ← Finset.sum_sub_distrib]
  refine by_translation _ _
    (fun t : G => (shift t).prodCongr ((shift t).prodCongr (shift t))) fun i => ?_
  have triple (t : G) :
      ((shift t).prodCongr ((shift t).prodCongr (shift t))) i =
      (shift t i.1, shift t i.2.1, shift t i.2.2) := rfl
  simp only [Finset.sum_sub_distrib, triple, row hK, Pi.zero_apply, zero_mul, zero_add]
  exact affine_three h _ _ _ _ _ _ _ _ _

/-- Equality for every ordered pair of displacements, in the same coordinate frame. -/
def SameTriples (x y : G → R) : Prop :=
  ∀ d e, ∑ t, x t * x (t + d) * x (t + e) = ∑ t, y t * y (t + d) * y (t + e)

omit [IsDomain R] [CharZero R] in
theorem shifted_three (ht : SameTriples x y) (a b c : G) (v z q : R) :
    ∑ t, v * x (t+a) * (z * x (t+b)) * (q * x (t+c)) =
    ∑ t, v * y (t+a) * (z * y (t+b)) * (q * y (t+c)) := by
  have aux (p : G → R) :
      ∑ t, v * p (t+a) * (z * p (t+b)) * (q * p (t+c)) =
      (v*z*q) * ∑ t, p t * p (t + (b - a)) * p (t + (c - a)) := by
    rw [Finset.mul_sum]
    refine Fintype.sum_equiv (Equiv.addRight a) _ _ fun t => ?_
    change _ = v * z * q * (p (t+a) * p (t+a+(b-a)) * p (t+a+(c-a)))
    rw [add_assoc, add_sub_cancel, add_assoc, add_sub_cancel]
    ring
  rw [aux x, aux y, ht]

include hK in
/-- Three-point twins cannot be separated by the third trace alone. -/
theorem moment_three_equal (h : Matched x y) (ht : SameTriples x y) :
    (dyn K u v x * dyn K u v x * dyn K u v x).trace =
    (dyn K u v y * dyn K u v y * dyn K u v y).trace := by
  apply sub_eq_zero.mp
  rw [moment_three hK u v h]
  apply sub_eq_zero.mpr
  rw [expand₃, expand₃]
  refine by_translation _ _
    (fun t : G => (shift t).prodCongr ((shift t).prodCongr (shift t))) fun i => ?_
  have triple (t : G) :
      ((shift t).prodCongr ((shift t).prodCongr (shift t))) i =
      (shift t i.1, shift t i.2.1, shift t i.2.2) := rfl
  simp only [triple, row hK, Pi.zero_apply, zero_mul, zero_add]
  exact shifted_three ht _ _ _ _ _ _

end Rhizo.Isotope
#print axioms Rhizo.Isotope.moment_one
#print axioms Rhizo.Isotope.moment_two
#print axioms Rhizo.Isotope.moment_three
#print axioms Rhizo.Isotope.moment_three_equal
