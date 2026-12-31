import Mathlib.Algebra.Polynomial.Coeff
import Mathlib.Algebra.BigOperators.Ring.Finset
import Mathlib.Algebra.BigOperators.Group.Finset.Piecewise
import Mathlib.Tactic.Ring
import Mathlib.Tactic.NormNum

/-!
Mass-conserving isotope exchange. Count completions of a forced support
with an ordinary generating polynomial in X. The weight z lives in R.
-/

namespace Rhizo.Exchange

open Finset Polynomial

variable {R ι A : Type} [CommRing R] [DecidableEq ι] [Fintype A]

def Z (n : ℕ) (z : R) : R := ∑ k ∈ range (n+1), (n.choose k : R)^2 * z^k

theorem tilted (z : R) (m k : ℕ) :
    ((C z * X + 1)^m).coeff k = z^k * (m.choose k : R) := by
  rw [add_pow, finsetSum_coeff, sum_eq_single k]
  · simp only [one_pow, mul_one, mul_pow, ← C_pow, ← C_eq_natCast, coeff_mul_C,
      coeff_C_mul_X_pow, ite_true]
  · intro j _ hj
    simp only [one_pow, mul_one, mul_pow, ← C_pow, ← C_eq_natCast, coeff_mul_C,
      coeff_C_mul_X_pow, ite_eq_right (Ne.symm hj), zero_mul]
  · intro h
    have hk : m < k := by simpa using h
    simp [Nat.choose_eq_zero_of_lt hk]

theorem partition (m : ℕ) (z : R) :
    (((C z * X + 1)^m) * (X + 1)^m).coeff m = Z m z := by
  rw [coeff_mul, Finset.Nat.sum_antidiagonal_eq_sum_range_succ_mk]
  refine sum_congr rfl fun k hk => ?_
  have h : k ≤ m := Nat.le_of_lt_succ (mem_range.mp hk)
  rw [tilted z m k, coeff_X_add_one_pow, Nat.choose_symm h]
  ring

def heavy (s : Finset ι) (p : ι → Bool) := #(s.filter fun i => p i = true)
def light (s : Finset ι) (p : ι → Bool) := #(s.filter fun i => ¬ p i = true)

def bit (p : ι → Bool) (i : ι) : R := if p i then 1 else 0

/-- The original translated motif sum, before exchange. -/
def motif (s : Finset ι) (p : A → ι → Bool) : R :=
  ∑ a, ∏ i ∈ s, bit (p a) i

/-- s is forced heavy. Choose the other m heavy positions from t.
Every site newly made heavy contributes one factor of z. -/
def completions (s t : Finset ι) (p : ι → Bool) (m : ℕ) (z : R) : R :=
  ∑ y ∈ t.powerset, if m = #y then z^(light s p + light y p) else 0

noncomputable def rows (s : Finset ι) (p : ι → Bool) (z : R) : R[X] :=
  ∏ i ∈ s, (C z * (X+1) + C (1-z) * C (bit p i))

/-- If m + |s| sites of each kind exist, these are the numbers of
original heavy and light sites left outside s. -/
def Balanced (s t : Finset ι) (p : ι → Bool) (m : ℕ) : Prop :=
  heavy t p = m + light s p ∧ light t p = m + heavy s p

theorem outside (t : Finset ι) (p : ι → Bool) (z : R) :
    (X + 1 : R[X])^(heavy t p) * (C z * X + 1)^(light t p) =
    ∑ y ∈ t.powerset, C (z^(light y p)) * X^(#y) := by
  let w (i : ι) : R[X] := if p i then 1 else C z
  calc
    _ = ∏ i ∈ t, (if p i then X+1 else C z*X+1) := by
      rw [prod_ite]
      simp only [heavy, light, prod_const]
    _ = ∏ i ∈ t, (w i * X + 1) := by
      refine prod_congr rfl fun i _ => ?_
      unfold w
      split <;> simp
    _ = _ := by
      rw [prod_add]
      refine sum_congr rfl fun y _ => ?_
      simp only [prod_mul_distrib, prod_const_one, mul_one, prod_const]
      have aux : ∏ i ∈ y, w i = C (z^(light y p)) := by
        unfold w light
        rw [prod_ite, prod_const_one, one_mul, prod_const, C_pow]
      rw [aux]

omit [DecidableEq ι] in
theorem row_identity (s : Finset ι) (p : ι → Bool) (z : R) :
    rows s p z = (C z * X + 1)^(heavy s p) * (C z * (X + 1))^(light s p) := by
  have splitrow (i : ι) : C z * (X+1) + C (1-z) * C (bit p i) =
      if p i then C z*X+1 else C z*(X+1) := by
    cases h : p i <;> simp [bit, h]
    ring
  unfold rows heavy light
  simp_rw [splitrow]
  rw [prod_ite, prod_const, prod_const]

theorem completion_identity (s t : Finset ι) (p : ι → Bool) (m : ℕ) (z : R)
    (h : Balanced s t p m) :
    completions s t p m z =
    (rows s p z * ((C z * X + 1)^m * (X+1)^m)).coeff m := by
  have aux : rows s p z * ((C z * X + 1)^m * (X+1)^m) =
      C (z^(light s p)) * ((X + 1)^(heavy t p) * (C z*X + 1)^(light t p)) := by
    rw [row_identity, h.1, h.2, pow_add, pow_add, C_pow, mul_pow]
    ring
  rw [aux, outside, coeff_C_mul, finsetSum_coeff, Finset.mul_sum]
  refine sum_congr rfl fun y _ => ?_
  rw [coeff_C_mul_X_pow, pow_add]
  split <;> simp

theorem grouped (s : Finset ι) (p : A → ι → Bool) (z : R) :
    ∑ a, rows s (p a) z =
    ∑ y ∈ s.powerset, (C ((1-z)^(#y)) * C (motif y p)) * (C z * (X+1))^(#(s \ y)) := by
  have expand (a : A) : rows s (p a) z =
      ∑ y ∈ s.powerset, (C ((1-z)^(#y)) * C (∏ i ∈ y, bit (p a) i)) *
        (C z * (X+1))^(#(s \ y)) := by
    unfold rows
    simp_rw [add_comm (C z * (X + 1))]
    rw [prod_add]
    simp only [prod_mul_distrib, prod_const, map_prod, C_pow, mul_pow]
  simp_rw [expand]
  rw [sum_comm]
  refine sum_congr rfl fun y _ => ?_
  unfold motif
  rw [map_sum, ← sum_mul, ← Finset.mul_sum]

theorem cancellation (s : Finset ι) (p q : A → ι → Bool) (z : R)
    (h : ∀ y ⊆ s, y ≠ s → motif (R := R) y p = motif y q) :
    (∑ a, rows s (p a) z) - (∑ a, rows s (q a) z) =
    C ((1-z)^(#s) * (motif s p - motif s q)) := by
  rw [grouped, grouped, ← sum_sub_distrib]
  rw [sum_eq_single_of_mem s (mem_powerset.mpr (Subset.refl s))]
  · simp only [sdiff_self, Finset.bot_eq_empty, card_empty, pow_zero, mul_one, map_mul, map_sub, mul_sub]
  · intro y hy hne
    rw [h y (mem_powerset.mp hy) hne, sub_self]

/-- Arbitrary finite collections of contexts. All proper motif totals must agree. -/
theorem attenuation (s t : Finset ι) (p q : A → ι → Bool) (m : ℕ) (z : R)
    (hp : ∀ a, Balanced s t (p a) m) (hq : ∀ a, Balanced s t (q a) m)
    (h : ∀ y ⊆ s, y ≠ s → motif (R := R) y p = motif y q) :
    (∑ a, completions s t (p a) m z) - (∑ a, completions s t (q a) m z) =
    (1-z)^(#s) * Z m z * (motif s p - motif s q) := by
  simp_rw [fun a => completion_identity s t (p a) m z (hp a),
    fun a => completion_identity s t (q a) m z (hq a)]
  rw [← finsetSum_coeff, ← finsetSum_coeff, ← sum_mul, ← sum_mul, ← coeff_sub,
      ← sub_mul, cancellation s p q z h, coeff_C_mul, partition]
  ring

/-- Set the motif to the empty set to recover the normalization. -/
theorem normalizer (t : Finset ι) (p : ι → Bool) (n : ℕ) (z : R)
    (hn : heavy t p = n) (hl : light t p = n) :
    completions ∅ t p n z = Z n z := by
  have bal : Balanced ∅ t p n := by
    simp [Balanced, heavy, light] at hn hl ⊢
    exact ⟨hn,hl⟩
  rw [completion_identity ∅ t p n z bal]
  simp only [rows, prod_empty, one_mul, partition]

theorem normalized {F : Type} [Field F]
    (s t : Finset ι) (p q : A → ι → Bool) (m : ℕ) (z : F)
    (hp : ∀ a, Balanced s t (p a) m) (hq : ∀ a, Balanced s t (q a) m)
    (h : ∀ y ⊆ s, y ≠ s → motif (R := F) y p = motif y q) :
    (∑ a, completions s t (p a) m z) / Z (m + #s) z -
    (∑ a, completions s t (q a) m z) / Z (m + #s) z =
    ((1-z)^(#s) * Z m z / Z (m + #s) z) * (motif s p - motif s q) := by
  rw [← sub_div, attenuation s t p q m z hp hq h, div_mul_eq_mul_div]

/-- The shell denominator is the number of choices of the two exchange sets. -/
theorem coeff_Z (n k : ℕ) :
    (Z n (X : ℤ[X])).coeff k = (n.choose k : ℤ)^2 := by
  unfold Z
  rw [finsetSum_coeff, sum_eq_single k]
  · simp only [← C_eq_natCast, ← C_pow, coeff_C_mul_X_pow, ite_true]
  · intro j _ hj
    simp only [← C_eq_natCast, ← C_pow, coeff_C_mul_X_pow, ite_eq_right (Ne.symm hj)]
  · intro h
    have hk : n < k := by simpa using h
    simp [Nat.choose_eq_zero_of_lt hk]

def shell (m j k : ℕ) : ℤ :=
  ∑ i ∈ range (k+1), ((-1 : ℤ)^i * (j.choose i : ℤ)) * (m.choose (k-i) : ℤ)^2

theorem numerator (m j k : ℕ) :
    (((1-X)^j : ℤ[X]) * Z m X).coeff k = shell m j k := by
  rw [coeff_mul, Finset.Nat.sum_antidiagonal_eq_sum_range_succ_mk]
  refine sum_congr rfl fun i _ => ?_
  change ((1-X)^j : ℤ[X]).coeff i * (Z m (X : ℤ[X])).coeff (k-i) = _
  have hx : (1-X : ℤ[X]) = C (-1 : ℤ)*X + 1 := by simp [sub_eq_add_neg, add_comm]
  rw [hx, tilted, coeff_Z]

def shellCount (s t : Finset ι) (p : A → ι → Bool) (m k : ℕ) : ℤ :=
  ∑ a, ∑ y ∈ t.powerset,
    if m = #y then (if k = light s (p a) + light y (p a) then 1 else 0) else 0

omit [DecidableEq ι] in
theorem count_coeff (s t : Finset ι) (p : A → ι → Bool) (m k : ℕ) :
    (∑ a, completions s t (p a) m (X : ℤ[X])).coeff k = shellCount s t p m k := by
  simp only [completions, shellCount, finsetSum_coeff]
  refine sum_congr rfl fun a _ => sum_congr rfl fun y _ => ?_
  split <;> simp [coeff_X_pow]

omit [DecidableEq ι] in
theorem lift_motif (s : Finset ι) (p : A → ι → Bool) :
    motif (R := ℤ[X]) s p = C (motif (R := ℤ) s p) := by
  simp only [motif, map_sum, map_prod]
  refine sum_congr rfl fun a _ => prod_congr rfl fun i _ => ?_
  cases h : p a i <;> simp [bit,h]

/-- Count-level identity on a single exchange shell. No probabilities or division. -/
theorem fixed_shell (s t : Finset ι) (p q : A → ι → Bool) (m k : ℕ)
    (hp : ∀ a, Balanced s t (p a) m) (hq : ∀ a, Balanced s t (q a) m)
    (h : ∀ y ⊆ s, y ≠ s → motif (R := ℤ) y p = motif y q) :
    shellCount s t p m k - shellCount s t q m k =
    shell m (#s) k * (motif s p - motif s q) := by
  have he : ∀ y ⊆ s, y ≠ s → motif (R := ℤ[X]) y p = motif y q := by
    intro y hy hne
    rw [lift_motif, lift_motif, h y hy hne]
  have hh := congrArg (fun w : ℤ[X] => w.coeff k)
    (attenuation s t p q m (X : ℤ[X]) hp hq he)
  simp only [coeff_sub, count_coeff, lift_motif, ← map_sub, coeff_mul_C, numerator] at hh
  exact hh

/-- The translated radial weight of a particular final heavy set s. -/
def radial (s : Finset ι) (p : A → ι → Bool) (z : R) : R :=
  ∑ a, z^(light s (p a))

theorem radial_expansion (s : Finset ι) (p : A → ι → Bool) (z : R) :
    radial s p z =
    ∑ y ∈ s.powerset, (1-z)^(#y) * motif y p * z^(#(s \ y)) := by
  have expand (a : A) : z^(light s (p a)) =
      ∑ y ∈ s.powerset, ((1-z)^(#y) * ∏ i ∈ y, bit (p a) i) * z^(#(s \ y)) := by
    have single (i : ι) : (if p a i then (1 : R) else z) =
        (1-z) * bit (p a) i + z := by cases h : p a i <;> simp [bit,h]
    have prod : z^(light s (p a)) = ∏ i ∈ s, (if p a i then 1 else z) := by
      unfold light
      rw [prod_ite, prod_const_one, one_mul, prod_const]
    rw [prod]
    simp_rw [single]
    rw [prod_add]
    simp only [prod_mul_distrib, prod_const]
  unfold radial
  simp_rw [expand]
  rw [sum_comm]
  refine sum_congr rfl fun y _ => ?_
  unfold motif
  rw [← sum_mul, ← Finset.mul_sum]

/-- Lower orders cancel for any readout of the orbit-summed distribution.
Take R to be a polynomial ring and z its indeterminate for a root-multiplicity claim. -/
theorem radial_divides (u : Finset ι) (p q : A → ι → Bool) (j n : ℕ) (z : R)
    (f : Finset ι → R) (h : ∀ y ⊆ u, #y < j → motif (R := R) y p = motif y q) :
    (1-z)^j ∣ ∑ s ∈ powersetCard n u, f s * (radial s p z - radial s q z) := by
  apply Finset.dvd_sum
  intro s hs
  apply dvd_mul_of_dvd_right
  rw [radial_expansion, radial_expansion, ← sum_sub_distrib]
  apply Finset.dvd_sum
  intro y hy
  by_cases hlt : #y < j
  · rw [h y ((mem_powerset.mp hy).trans (mem_powersetCard.mp hs).1) hlt, sub_self]
    exact dvd_zero _
  · rw [← sub_mul, ← mul_sub]
    exact dvd_mul_of_dvd_left (dvd_mul_of_dvd_left (pow_dvd_pow _ (Nat.le_of_not_lt hlt)) _) _

theorem hbn_coefficients :
    (List.range 9).map (shell 4 4) = [1,12,-22,-36,90,-36,-22,12,1] := by
  decide +kernel

theorem hbn_mean_contrasts :
    (shell 4 4 1 : ℚ) / (Nat.choose 8 1 : ℚ)^2 = 3/16 ∧
    (shell 4 4 2 : ℚ) / (Nat.choose 8 2 : ℚ)^2 = -11/392 := by
  have h1 : shell 4 4 1 = 12 := by decide +kernel
  have h2 : shell 4 4 2 = -22 := by decide +kernel
  rw [h1, h2]
  norm_num [Nat.choose]

end Rhizo.Exchange
#print axioms Rhizo.Exchange.completion_identity
#print axioms Rhizo.Exchange.normalizer
#print axioms Rhizo.Exchange.attenuation
#print axioms Rhizo.Exchange.normalized
#print axioms Rhizo.Exchange.coeff_Z
#print axioms Rhizo.Exchange.numerator
#print axioms Rhizo.Exchange.radial_divides
#print axioms Rhizo.Exchange.fixed_shell
#print axioms Rhizo.Exchange.hbn_coefficients
#print axioms Rhizo.Exchange.hbn_mean_contrasts
