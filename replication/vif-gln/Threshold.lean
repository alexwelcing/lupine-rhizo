/-
The two-coordinate example in the research guide. Work with integer
coefficients after clearing denominators by a common positive factor.
For M minus the threshold, d is the diagonal, x the coupling.
-/
namespace OpenDistillationFactory.Materials.Threshold

def form (d x a b : Int) := d*a*a + 2*x*a*b + d*b*b

/-- Eliminate the first coordinate without dividing. The remaining
    coefficient is d² - x², a positive multiple of the Schur complement. -/
theorem eliminate (d x a b : Int) :
    d * form d x a b = (d*a+x*b)^2 + (d*d-x*x)*b*b := by
  unfold form
  grind

/-- The sign of the second pivot agrees with the sign of the lower
    shifted level d-x, including a level exactly on the line. -/
theorem pivot (d x : Int) (hd : 0 < d) (hx : 0 ≤ x) :
    (d*d-x*x < 0 ↔ d < x) ∧ (d*d-x*x = 0 ↔ d = x) := by
  have hp : 0 < d+x := by omega
  have hf : d*d-x*x = (d-x)*(d+x) := by grind
  have lt : d < x → d*d-x*x < 0 := by
    intro h
    rw [hf]
    exact Int.mul_neg_of_neg_of_pos (by omega) hp
  have gt : x < d → 0 < d*d-x*x := by
    intro h
    rw [hf]
    exact Int.mul_pos (by omega) hp
  have eq : d = x → d*d-x*x = 0 := by
    intro h
    rw [h]
    omega
  omega

#print axioms eliminate
#print axioms pivot
end OpenDistillationFactory.Materials.Threshold
