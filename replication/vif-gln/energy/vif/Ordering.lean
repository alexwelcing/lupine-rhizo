import Cube
import Minimum

/-!
# Exact change of ordering in VIF.TwoRows

The real quadratic form, mass and fixed-spin Hamiltonian here use the
same eight assignments as `VIF.TwoRows.three_electrons`. The comparison
is strict on either side. At contact the positive guide attains equality.
-/
open VIF VIF.TwoRows VIF.ThreeSpins Matrix Filter Topology
namespace Rhizo.TwoRows

theorem strict_floor {u : ℝ} (h0 : 0 ≤ u) (h1 : u ≤ 1) (hd : 0 < crossing u) :
    ∃ E, level u < E ∧ ∀ x, E * mass x ≤ form u x := by
  obtain ⟨hb,hab,-⟩ := bounds h0 h1
  have ca : Continuous (A u) := by unfold A; fun_prop
  have cb : Continuous (B u) := by unfold B; fun_prop
  have cd : Continuous (det3 u) := by unfold det3 minor A B D; fun_prop
  have ea : ∀ᶠ e in 𝓝[>] (level u), 1 < A u e :=
    ca.continuousWithinAt.eventually (lt_mem_nhds (by linarith))
  have eb : ∀ᶠ e in 𝓝[>] (level u), 1 < B u e :=
    cb.continuousWithinAt.eventually (lt_mem_nhds (by linarith))
  have ed : ∀ᶠ e in 𝓝[>] (level u), 0 < det3 u e :=
    cd.continuousWithinAt.eventually (lt_mem_nhds hd)
  have gt : ∀ᶠ e in 𝓝[>] (level u), level u < e := self_mem_nhdsWithin
  obtain ⟨e, he, ha, hbb, hdd⟩ := (gt.and (ea.and (eb.and ed))).exists
  exact ⟨e, he, floor_of_sign ha hbb hdd.le⟩

/-- Below v every nonzero state lies strictly above the attained minimum.
At v no state beats the minimum and one attains it. Above v the explicit
guide lies below the energy of every Hermitian root with mass three. -/
theorem ordering :
    ∃ v ∈ Set.Ioo lo hi, crossing v = 0 ∧
      ∀ u ∈ Set.Icc (0:ℝ) 1,
        (u < v → ∃ E, level u < E ∧ ∀ x, E * mass x ≤ form u x) ∧
        (u = v → (∀ x, level u * mass x ≤ form u x) ∧
          0 < mass (guide u (level u)) ∧
          form u (guide u (level u)) = level u * mass (guide u (level u))) ∧
        (v < u → 0 < mass (guide u (level u)) ∧
          ∀ s : Matrix Orb Orb ℂ, sᴴ = s → (trace (s*s)).re = 3 →
            form u (guide u (level u)) <
              Partner.mueller (ThreeSpins.T _) (W u) s * mass (guide u (level u))) := by
  obtain ⟨v,hv,hz,hsgn⟩ := threshold
  refine ⟨v,hv,hz,?_⟩
  intro u hu
  obtain ⟨hb,hab,-⟩ := bounds hu.1 hu.2
  have ha : 1 < A u (level u) := by linarith
  have hb' : 1 < B u (level u) := by linarith
  have hm := guide_mass ha hb'
  refine ⟨fun h => strict_floor hu.1 hu.2 ((hsgn u hu).1.mpr h), ?_, ?_⟩
  · intro h
    have hd : det3 u (level u) = 0 := h.symm ▸ hz
    exact ⟨floor_of_sign ha hb' hd.ge, hm, trial_equal hd⟩
  · intro h
    refine ⟨hm, fun s hs h3 => ?_⟩
    exact lt_of_lt_of_le (trial_strict ha hb' ((hsgn u hu).2.mpr h))
      (mul_le_mul_of_nonneg_right (hermitian_floor hu.1 hu.2 hs h3) hm.le)

/-- A directly usable strengthening of VIF's sufficient interval. -/
theorem violation {u : ℝ} (hu : hi ≤ u) (h1 : u ≤ 1)
    {s : Matrix Orb Orb ℂ} (hs : sᴴ = s) (h3 : (trace (s*s)).re = 3) :
    let x := guide u (level u)
    (∑ p, ∑ q, x p * TwoRows.H u p q * x q) <
      Partner.mueller (ThreeSpins.T _) (W u) s * ∑ p, x p ^ 2 := by
  obtain ⟨v,hv,-,hr⟩ := ordering
  exact ((hr u ⟨le_trans (by norm_num [hi]) hu, h1⟩).2.2 (hv.2.trans_le hu)).2 s hs h3

end Rhizo.TwoRows
