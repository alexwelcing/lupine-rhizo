import Pencil
import VifGeneral.TwoRows

/-!
# Comparing the exact floor with Gökmen's fixed-channel Hamiltonian

We work on the eight original column assignments. A positive vector
with residual supported on the split-pair configurations gives both
bounds, without an appeal to symmetry of the ground vector.
-/
open VIF VIF.TwoRows VIF.ThreeSpins
namespace Rhizo.TwoRows
noncomputable section

/-- 0 = all together, 1 = pair together, 2 = pair split. -/
def kind (p : Pos) : Fin 3 := if p 0 = p 1 then (if p 0 = p 2 then 0 else 1) else 2

def neighbors (p : Pos) (j : Fin 3) :=
  (Finset.univ.filter fun q => oneMove p q ∧ kind q = j).card

theorem census : ∀ p : Pos,
    (neighbors p 0, neighbors p 1, neighbors p 2) =
      if kind p = 0 then (0,1,2) else if kind p = 1 then (1,0,2) else (1,1,1) := by
  decide +kernel

theorem moves_symm : ∀ p q : Pos, oneMove p q = oneMove q p := by decide +kernel

def cost (u : ℝ) (p : Pos) :=
  if kind p = 0 then 1+2*u else if kind p = 1 then 1 else u

theorem entries (u : ℝ) (p q : Pos) :
    TwoRows.H u p q = (if p = q then cost u p else 0) - (if oneMove p q then 1 else 0) := by
  unfold TwoRows.H W who cost kind
  simp only [Matrix.of_apply, Matrix.cons_val_zero, Matrix.cons_val_one, Matrix.cons_val_two,
    Matrix.tail_cons, Matrix.head_cons]
  by_cases h : p = q
  · subst q
    generalize p 0 = a
    generalize p 1 = b
    generalize p 2 = c
    fin_cases a <;> fin_cases b <;> fin_cases c <;> simp <;> ring
  · simp [h]

/-- Unnormalized expectation, in exactly the convention of VIF.TwoRows. -/
def form (u : ℝ) (x : Pos → ℝ) := ∑ p, ∑ q, x p * TwoRows.H u p q * x q
def mass (x : Pos → ℝ) := ∑ p, x p ^ 2
def action (u : ℝ) (x : Pos → ℝ) (p : Pos) := ∑ q, TwoRows.H u p q * x q

theorem form_eq (u : ℝ) (x : Pos → ℝ) : form u x = ∑ p, x p * action u x p := by
  simp only [form, action, Finset.mul_sum, mul_assoc]

def lift3 (a b d : ℝ) (p : Pos) :=
  (if kind p = 0 then a else 0) + (if kind p = 1 then b else 0) +
  (if kind p = 2 then d else 0)

theorem hop_sum (p : Pos) (a b d : ℝ) :
    (∑ q, (if oneMove p q then (1:ℝ) else 0) * lift3 a b d q) =
      (neighbors p 0 : ℝ) * a + (neighbors p 1 : ℝ) * b + (neighbors p 2 : ℝ) * d := by
  simp only [lift3, mul_add, ite_mul, one_mul, zero_mul, ← ite_and, Finset.sum_add_distrib,
    ← Finset.sum_filter, Finset.sum_const, nsmul_eq_mul, neighbors]

def guide (u E : ℝ) := lift3 (2*(B u E+1)) (2*(A u E+1)) (minor u E)

theorem guide_pos {u E : ℝ} (ha : 1 < A u E) (hb : 1 < B u E) (p : Pos) :
    0 < guide u E p := by
  have hm : 0 < minor u E := by unfold minor; nlinarith
  unfold guide lift3
  generalize kind p = i
  fin_cases i <;> simp <;> linarith

theorem residual (u E : ℝ) (p : Pos) :
    action u (guide u E) p = E * guide u E p + (if kind p = 2 then det3 u E else 0) := by
  have n := census p
  unfold action
  simp only [entries, sub_mul, Finset.sum_sub_distrib, guide]
  rw [hop_sum, Finset.sum_eq_single p (fun q _ h => by simp [Ne.symm h]) (by simp)]
  simp only [cost, lift3, det3, minor, A, B, D]
  generalize kind p = i at n ⊢
  fin_cases i <;> simp at n ⊢ <;> rw [n.1,n.2.1,n.2.2] <;> push_cast <;> ring

/-- A positive supersolution bounds every real state. Symmetrize a weighted
square on each edge. Off-diagonal entries are nonpositive. -/
theorem comparison {ι : Type} [Fintype ι] (h : ι → ι → ℝ)
    (symm : ∀ p q, h p q = h q p) (off : ∀ p q, p ≠ q → h p q ≤ 0)
    {E : ℝ} {g : ι → ℝ} (hg : ∀ p, 0 < g p)
    (he : ∀ p, E * g p ≤ ∑ q, h p q * g q) (x : ι → ℝ) :
    E * (∑ p, x p ^ 2) ≤ ∑ p, ∑ q, x p * h p q * x q := by
  let f (p q : ι) := h p q * g q * (x p ^ 2 / g p)
  have low : E * (∑ p, x p ^ 2) ≤ ∑ p, ∑ q, f p q := by
    rw [Finset.mul_sum]
    refine Finset.sum_le_sum fun p _ => ?_
    have m := mul_le_mul_of_nonneg_right (he p) (div_nonneg (sq_nonneg (x p)) (hg p).le)
    rw [Finset.sum_mul] at m
    convert m using 1
    field_simp [(hg p).ne']
  have row (p q : ι) :
      f p q + f q p ≤ 2 * (x p * h p q * x q) := by
    unfold f
    rw [symm q p]
    have hp := hg p
    have hq := hg q
    by_cases e : p = q
    · subst q
      field_simp
      exact le_of_eq (by ring)
    have le : 2 * (x p * x q) ≤ g q * (x p ^ 2 / g p) + g p * (x q ^ 2 / g q) := by
      field_simp
      nlinarith [sq_nonneg (x p * g q - x q * g p)]
    linarith only [mul_le_mul_of_nonpos_left le (off p q e)]
  have dbl := Finset.sum_le_sum (s := Finset.univ) fun p _ =>
    Finset.sum_le_sum (s := Finset.univ) fun q _ => row p q
  simp only [Finset.sum_add_distrib, ← Finset.mul_sum] at dbl
  rw [Finset.sum_comm (f := fun p q => f q p)] at dbl
  linarith

theorem floor_of_sign {u E : ℝ} (ha : 1 < A u E) (hb : 1 < B u E)
    (hd : 0 ≤ det3 u E) (x : Pos → ℝ) : E * mass x ≤ form u x := by
  have symm (p q : Pos) : TwoRows.H u p q = TwoRows.H u q p := by
    rw [entries, entries, moves_symm p q]
    by_cases e : p = q
    · subst q; rfl
    · simp [e, Ne.symm e]
  have off (p q : Pos) (e : p ≠ q) : TwoRows.H u p q ≤ 0 := by
    rw [entries, ite_eq_right e]
    split <;> norm_num
  refine comparison (TwoRows.H u) symm off (guide_pos ha hb) ?_ x
  intro p
  change E * guide u E p ≤ action u (guide u E) p
  rw [residual]
  exact le_add_of_nonneg_right (by split <;> linarith)

theorem guide_mass {u E : ℝ} (ha : 1 < A u E) (hb : 1 < B u E) : 0 < mass (guide u E) :=
  Finset.sum_pos (fun p _ => pow_pos (guide_pos ha hb p) _) Finset.univ_nonempty

theorem trial_strict {u E : ℝ} (ha : 1 < A u E) (hb : 1 < B u E)
    (hd : det3 u E < 0) : form u (guide u E) < E * mass (guide u E) := by
  rw [form_eq, mass, Finset.mul_sum]
  apply Finset.sum_lt_sum
  · intro p _
    rw [residual]
    have := mul_neg_of_pos_of_neg (guide_pos ha hb p) hd
    split <;> nlinarith
  · let p : Pos := ![0,1,0]
    refine ⟨p, Finset.mem_univ _, ?_⟩
    rw [residual, ite_eq_left (show kind p = 2 by decide)]
    nlinarith [mul_neg_of_pos_of_neg (guide_pos ha hb p) hd]

theorem trial_equal {u E : ℝ} (hd : det3 u E = 0) :
    form u (guide u E) = E * mass (guide u E) := by
  rw [form_eq, mass, Finset.mul_sum]
  refine Finset.sum_congr rfl fun p _ => ?_
  rw [residual, hd, ite_self]
  ring

end
end Rhizo.TwoRows
