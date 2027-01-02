import OAI.Geometry.CubicTorus.Main

/-!
# Least interface area in a cubic periodic cell, in the form the interface-floor check uses

`OAI.CubicTorus.unit_cubic_isoperimetric` (openai/math, family 354, Apache-2.0) says what every
area-minimizing region looks like. `area_floor` restates it as a lower bound for any region. The
`example` spells out the perimeter being bounded, so that its meaning can be read here; Lean accepts
it only because it unfolds to their definition.
-/

open OAI OAI.CubicTorus MeasureTheory

namespace Lupine.ExternalMath

/-- Any region of finite perimeter that fills a volume fraction `V` of the unit cubic torus has
perimeter at least `min ((36π)^(1/3) v^(2/3)) (2 √(π v)) 2`, where `v = min V (1 - V)`. For a cell of
side `L`, multiply by `L²`. -/
theorem area_floor (V : ℝ) (hV : V ∈ Set.Ioo (0 : ℝ) 1) (F : Set Torus)
    (hF : FinitePerimeter F) (hv : torusVolume F = ENNReal.ofReal V) :
    ENNReal.ofReal
      (min ((36 * Real.pi) ^ (1 / 3 : ℝ) * (min V (1 - V)) ^ (2 / 3 : ℝ))
        (min (2 * Real.sqrt (Real.pi * min V (1 - V))) 2)) ≤ perimeter F := by
  obtain ⟨⟨E, hE⟩, profile, -⟩ := unit_cubic_isoperimetric V hV
  have least := hE.2.2 F hF hv
  rw [profile E hE] at least
  exact least

/-- The perimeter is De Giorgi's: the largest outward flux of a smooth periodic field of length at
most one. -/
example (E : Set Torus) :
    perimeter E = ⨆ (F : EuclideanSpace ℝ (Fin 3) → EuclideanSpace ℝ (Fin 3))
      (_ : ContDiff ℝ (⊤ : ℕ∞) F ∧
        (∀ (n : Fin 3 → ℤ) x, F (x + WithLp.toLp 2 (fun i => (n i : ℝ))) = F x) ∧ ∀ x, ‖F x‖ ≤ 1),
      ENNReal.ofReal (∫ x in {x : EuclideanSpace ℝ (Fin 3) | ∀ i, 0 ≤ x i ∧ x i < 1} ∩
          (fun x => WithLp.toLp 2 (fun i => (x i : AddCircle (1 : ℝ)))) ⁻¹' E,
        ∑ i : Fin 3, (fderiv ℝ F x (EuclideanSpace.single i 1)) i) := rfl

end Lupine.ExternalMath

#print axioms Lupine.ExternalMath.area_floor
