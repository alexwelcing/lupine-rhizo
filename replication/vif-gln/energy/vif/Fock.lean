import FockBasis
import Cube
import Minimum

/-!
# Ordering in the full finite occupation basis

The five shape classes come from counting pairs, not from restricting
an eigenvector to a symmetry sector. We certify a bound for every
complex vector on the 56 ordered triples, and a real attaining witness
at contact. Units fix the hopping magnitude to one.
-/
open VIF VIF.TwoRows Matrix ComplexConjugate Filter Topology
open scoped ComplexOrder MatrixOrder Matrix.Norms.L2Operator
namespace Rhizo.TwoRows.Fock
noncomputable section

def H (u : ℝ) (p q : State) : ℝ :=
  (if p = q then (same p : ℝ) + u * facing p else 0) - (if edge p q then 1 else 0)

def form (u : ℝ) (x : State → ℝ) : ℝ := ∑ p, ∑ q, x p * H u p q * x q
def mass (x : State → ℝ) := ∑ p, x p ^ 2

def expectation (u : ℝ) (x : State → ℂ) : ℝ :=
  (∑ p, ∑ q, conj (x p) * (H u p q : ℂ) * x q).re
def weight (x : State → ℂ) : ℝ := ∑ p, ‖x p‖ ^ 2

theorem re_im (u : ℝ) (x : State → ℂ) :
    expectation u x = form u (fun i => (x i).re) + form u (fun i => (x i).im) ∧
    weight x = mass (fun i => (x i).re) + mass (fun i => (x i).im) := by
  constructor
  · simp only [expectation, form, Complex.re_sum, ← Finset.sum_add_distrib]
    refine Finset.sum_congr rfl fun p _ => Finset.sum_congr rfl fun q _ => ?_
    simp [Complex.mul_re, Complex.mul_im]
  · simp only [weight, mass, ← Finset.sum_add_distrib]
    refine Finset.sum_congr rfl fun p _ => ?_
    rw [← Complex.normSq_eq_norm_sq, Complex.normSq_apply]
    ring

theorem real_state (u : ℝ) (x : State → ℝ) :
    expectation u (fun p => (x p : ℂ)) = form u x ∧ weight (fun p => (x p : ℂ)) = mass x := by
  obtain ⟨a,b⟩ := re_im u fun p => (x p : ℂ)
  simp [a,b,form,mass]

/-- Set z=1 for a strictly positive comparison and z=0 for a trial vector. -/
def shape (a b d z : ℝ) (p : State) :=
  (if kind p = 0 then a else 0) + (if kind p = 1 then b else 0) +
  (if kind p = 2 then d else 0) + (if kind p = 3 then z else 0) +
  (if kind p = 4 then z else 0)
def g (u E z : ℝ) := shape (2*(B u E+1)) (2*(A u E+1)) (minor u E) z

theorem hop_sum (p : State) (a b d z : ℝ) :
    (∑ q, (if edge p q then (1:ℝ) else 0) * shape a b d z q) =
      (neighbors p 0 : ℝ) * a + (neighbors p 1 : ℝ) * b + (neighbors p 2 : ℝ) * d +
        (neighbors p 3 : ℝ) * z + (neighbors p 4 : ℝ) * z := by
  simp only [shape, mul_add, ite_mul, one_mul, zero_mul, ← ite_and, Finset.sum_add_distrib,
    ← Finset.sum_filter, Finset.sum_const, nsmul_eq_mul, neighbors]

theorem residual (u E z : ℝ) (p : State) :
    (∑ q, H u p q * g u E z q) = E * g u E z p + (if kind p = 2 then det3 u E else 0)
      + (if kind p = 3 then -E*z else 0) + (if kind p = 4 then D u E*z else 0) := by
  have n := census p
  have h := costs p
  simp only [H, sub_mul, Finset.sum_sub_distrib, g]
  rw [hop_sum, Finset.sum_eq_single p (fun q _ h => by simp [Ne.symm h]) (by simp)]
  simp only [shape, det3, minor, A, B, D]
  generalize kind p = i at n h ⊢
  fin_cases i <;> simp at n h ⊢ <;>
    rw [n.1,n.2.1,n.2.2.1,n.2.2.2.1,n.2.2.2.2,h.1,h.2] <;> push_cast <;> ring

theorem floor_of_sign {u E : ℝ} (ha : 1 < A u E) (hb : 1 < B u E)
    (hd : 0 < D u E) (hs : 0 ≤ det3 u E) (x : State → ℂ) :
    E * weight x ≤ expectation u x := by
  have hm : 0 < minor u E := by unfold minor; nlinarith
  have hn : E < 0 := by unfold B at hb; linarith
  have symm (p q : State) : H u p q = H u q p := by
    unfold H
    simp only [edge_symm p q]
    by_cases e : p = q
    · subst q; rfl
    · simp [e, Ne.symm e]
  have off (p q : State) (e : p ≠ q) : H u p q ≤ 0 := by
    rw [H, ite_eq_right e]
    split <;> norm_num
  have pos (p : State) : 0 < g u E 1 p := by
    unfold g shape
    generalize kind p = i
    fin_cases i <;> simp <;> linarith
  have le (p : State) : E * g u E 1 p ≤ ∑ q, H u p q * g u E 1 q := by
    rw [residual]
    apply le_add_of_le_of_nonneg
    · apply le_add_of_le_of_nonneg
      · exact le_add_of_nonneg_right (by split <;> linarith)
      · split <;> linarith
    · split <;> linarith
  have h (y : State → ℝ) : E * mass y ≤ form u y := comparison (H u) symm off pos le y
  rw [(re_im u x).1, (re_im u x).2, mul_add]
  exact add_le_add (h _) (h _)

def trial (u E : ℝ) (p : State) : ℂ := (g u E 0 p : ℂ)

theorem trial_gap {u E : ℝ} (hm : 0 < minor u E) :
    0 < weight (trial u E) ∧
    expectation u (trial u E) - E * weight (trial u E) =
      ((Finset.univ.filter fun p => kind p = 2).card : ℝ) * (minor u E * det3 u E) := by
  have sp (p : State) (h : kind p = 2) : g u E 0 p = minor u E := by simp [g, shape, h]
  obtain ⟨i,hi⟩ := has_split
  unfold trial
  rw [(real_state u _).1, (real_state u _).2]
  constructor
  · refine Finset.sum_pos' (fun p _ => sq_nonneg _) ⟨i, Finset.mem_univ _, ?_⟩
    rw [sp i hi]
    positivity
  · rw [mass, form, Finset.mul_sum, ← Finset.sum_sub_distrib, ← nsmul_eq_mul, ← Finset.sum_const,
      Finset.sum_filter]
    refine Finset.sum_congr rfl fun p _ => ?_
    simp only [mul_assoc, ← Finset.mul_sum]
    rw [residual]
    by_cases h : kind p = 2
    · simp [h, sp p h]; ring
    · simp [h]; ring

theorem strict_floor {u : ℝ} (h0 : 0 ≤ u) (h1 : u ≤ 1) (hs : 0 < crossing u) :
    ∃ E, level u < E ∧ ∀ x, E * weight x ≤ expectation u x := by
  obtain ⟨hb,hab,hd⟩ := bounds h0 h1
  have ca : Continuous (A u) := by unfold A; fun_prop
  have cb : Continuous (B u) := by unfold B; fun_prop
  have cd : Continuous (D u) := by unfold D; fun_prop
  have cs : Continuous (det3 u) := by unfold det3 minor A B D; fun_prop
  have ea : ∀ᶠ e in 𝓝[>] (level u), 1 < A u e :=
    ca.continuousWithinAt.eventually (lt_mem_nhds (by linarith))
  have eb : ∀ᶠ e in 𝓝[>] (level u), 1 < B u e :=
    cb.continuousWithinAt.eventually (lt_mem_nhds (by linarith))
  have ed : ∀ᶠ e in 𝓝[>] (level u), 0 < D u e :=
    cd.continuousWithinAt.eventually (lt_mem_nhds hd)
  have es : ∀ᶠ e in 𝓝[>] (level u), 0 < det3 u e :=
    cs.continuousWithinAt.eventually (lt_mem_nhds hs)
  have gt : ∀ᶠ e in 𝓝[>] (level u), level u < e := self_mem_nhdsWithin
  obtain ⟨e, he, ha, hbb, hdd, hss⟩ := (gt.and (ea.and (eb.and (ed.and es)))).exists
  exact ⟨e, he, floor_of_sign ha hbb hdd hss.le⟩

/-- Full finite ordering at the same unique crossing as the eight-state result. -/
theorem ordering :
    ∃ v ∈ Set.Ioo lo hi, crossing v = 0 ∧
      ∀ u ∈ Set.Icc (0:ℝ) 1,
        (u < v → ∃ E, level u < E ∧ ∀ x, E * weight x ≤ expectation u x) ∧
        (u = v → (∀ x, level u * weight x ≤ expectation u x) ∧
          0 < weight (trial u (level u)) ∧
          expectation u (trial u (level u)) = level u * weight (trial u (level u))) ∧
        (v < u → 0 < weight (trial u (level u)) ∧
          ∀ γ : Matrix Orb Orb ℂ, Physical γ →
            expectation u (trial u (level u)) <
              Partner.mueller (ThreeSpins.T _) (W u) (CFC.sqrt γ) * weight (trial u (level u))) := by
  obtain ⟨v,hv,hz,hsgn⟩ := threshold
  refine ⟨v,hv,hz,?_⟩
  intro u hu
  obtain ⟨hb,hab,hd⟩ := bounds hu.1 hu.2
  have ha : 1 < A u (level u) := by linarith
  have hb' : 1 < B u (level u) := by linarith
  have hm : 0 < minor u (level u) := by linarith [minor_gt hu.1 hu.2]
  obtain ⟨hpos,hgap⟩ := trial_gap hm
  refine ⟨fun h => strict_floor hu.1 hu.2 ((hsgn u hu).1.mpr h), ?_, ?_⟩
  · intro h
    have he : det3 u (level u) = 0 := h.symm ▸ hz
    rw [he, mul_zero, mul_zero] at hgap
    exact ⟨floor_of_sign ha hb' hd he.ge, hpos, sub_eq_zero.mp hgap⟩
  · intro h
    refine ⟨hpos, fun γ hγ => ?_⟩
    have hc : 0 < ((Finset.univ.filter fun p => kind p = 2).card : ℝ) := by
      obtain ⟨i,hi⟩ := has_split
      exact_mod_cast Finset.card_pos.mpr ⟨i, Finset.mem_filter.mpr ⟨Finset.mem_univ _, hi⟩⟩
    have hh : det3 u (level u) < 0 := (hsgn u hu).2.mpr h
    have lt := sub_neg.mp (hgap.trans_lt (mul_neg_of_pos_of_neg hc (mul_neg_of_pos_of_neg hm hh)))
    have lb := (minimum hu.1 hu.2).2 (show energy u (CFC.sqrt γ) ∈
      {e : ℝ | ∃ γ : Matrix Orb Orb ℂ, Physical γ ∧ e = Partner.mueller (ThreeSpins.T _) (W u) (CFC.sqrt γ)}
      from ⟨γ, hγ, rfl⟩)
    exact lt.trans_le (mul_le_mul_of_nonneg_right lb hpos.le)

end
end Rhizo.TwoRows.Fock
