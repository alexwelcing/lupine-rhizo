import Mathlib

/-! # The sign polynomial on the physical interval -/
namespace Rhizo.TwoRows
noncomputable section

def ratio : ℝ := (1 + Real.sqrt 17) / 4
def scale : ℝ := Real.sqrt (3 / (8 * (1 + ratio^2)))
def level (u : ℝ) : ℝ := 9/8 * (1+u) - 3*ratio

theorem ratio_ge : 1 ≤ ratio := by
  unfold ratio
  nlinarith [Real.sq_sqrt (by norm_num : (0:ℝ) ≤ 17), Real.sqrt_nonneg 17]

theorem ratio_eq : 2*ratio^2 = ratio + 2 := by
  unfold ratio
  nlinarith [Real.sq_sqrt (by norm_num : (0:ℝ) ≤ 17)]

def A (u E : ℝ) := 1 + 2*u - E
def B (_u E : ℝ) := 1 - E
def D (u E : ℝ) := u - 1 - E
def minor (u E : ℝ) := A u E * B u E - 1
def det3 (u E : ℝ) := minor u E * D u E - 2*(A u E + B u E) - 4
def crossing (u : ℝ) := det3 u (level u)
def lo : ℝ := 808240087239 / 1000000000000
def hi : ℝ := 808240087240 / 1000000000000

theorem bounds {u : ℝ} (h0 : 0 ≤ u) (h1 : u ≤ 1) :
    5/2 < B u (level u) ∧ B u (level u) ≤ A u (level u) ∧ 0 < D u (level u) := by
  have h : 4 < Real.sqrt 17 := by
    nlinarith [Real.sq_sqrt (by norm_num : (0:ℝ) ≤ 17), Real.sqrt_nonneg 17]
  unfold A B D level ratio
  constructor
  · linarith
  constructor <;> linarith

theorem minor_gt {u : ℝ} (h0 : 0 ≤ u) (h1 : u ≤ 1) : 4 < minor u (level u) := by
  obtain ⟨hb,hab,-⟩ := bounds h0 h1
  unfold minor
  nlinarith

/-- Finite differences avoid any derivative or eigenvalue smoothness assumption. -/
theorem decreasing : StrictAntiOn crossing (Set.Icc 0 1) := by
  intro x hx y hy h
  obtain ⟨hb, hab, hd⟩ := bounds hx.1 hx.2
  have ha : B x (level x) ≤ A y (level y) := by
    unfold A B level
    linarith [hx.1]
  have hdiff : 0 < (9*A y (level y) - 7*B x (level x))*D x (level x) +
      (minor y (level y) - 4) :=
    add_pos (mul_pos (by linarith) hd) (sub_pos.mpr (minor_gt hy.1 hy.2))
  have e : 8*(crossing x - crossing y) =
      (y-x)*((9*A y (level y) - 7*B x (level x))*D x (level x) +
      (minor y (level y) - 4)) := by
    unfold crossing det3 minor A B D level
    ring
  linarith [mul_pos (sub_pos.mpr h) hdiff]

/-- At fixed u the cubic in √17 reduces to an affine expression. -/
theorem bracket : 0 < crossing lo ∧ crossing hi < 0 := by
  have sqr := Real.sq_sqrt (by norm_num : (0:ℝ) ≤ 17)
  have lower : (41231056256176605 : ℝ) / 10^16 < Real.sqrt 17 := by
    nlinarith [Real.sqrt_nonneg 17]
  have upper : Real.sqrt 17 < (41231056256176606 : ℝ) / 10^16 := by
    nlinarith [Real.sqrt_nonneg 17]
  have cube : Real.sqrt 17 ^ 3 = 17 * Real.sqrt 17 := by rw [pow_succ, sqr]
  unfold crossing det3 minor A B D level ratio lo hi
  constructor <;> linarith only [sqr, lower, upper, cube]

theorem threshold :
    ∃ v ∈ Set.Ioo lo hi, crossing v = 0 ∧
      ∀ u ∈ Set.Icc (0:ℝ) 1, (0 < crossing u ↔ u < v) ∧ (crossing u < 0 ↔ v < u) := by
  have c : Continuous crossing := by
    unfold crossing det3 minor A B D level
    fun_prop
  obtain ⟨v, hv, he⟩ := intermediate_value_Icc' (show lo ≤ hi by norm_num [lo,hi])
    c.continuousOn (show (0:ℝ) ∈ Set.Icc (crossing hi) (crossing lo) from
      ⟨bracket.2.le,bracket.1.le⟩)
  have hv' : v ∈ Set.Icc (0:ℝ) 1 :=
    ⟨le_trans (by norm_num [lo]) hv.1, le_trans hv.2 (by norm_num [hi])⟩
  refine ⟨v, ⟨hv.1.lt_of_ne ?_, hv.2.lt_of_ne ?_⟩, he, ?_⟩
  · rintro rfl
    exact bracket.1.ne he.symm
  · rintro rfl
    exact bracket.2.ne he
  intro u hu
  rw [← he]
  exact ⟨decreasing.lt_iff_gt hv' hu, decreasing.lt_iff_gt hu hv'⟩

end
end Rhizo.TwoRows
