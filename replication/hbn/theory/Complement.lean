import Mathlib.LinearAlgebra.Matrix.Trace
import Mathlib.Tactic.Ring

namespace Rhizo.Complement

variable {G I : Type} [AddCommGroup G] [Fintype G] [Fintype I]

/-- A common sign-flipping translation kills every centered odd correlation. -/
theorem odd_vanish (s : G → ℤ) (h : G) (hs : ∀ g, s (g + h) = -s g)
    (d : I → G) (odd : Odd (Fintype.card I)) :
    ∑ g, ∏ i, s (g + d i) = 0 := by
  let F := fun g => ∏ i, s (g + d i)
  have flip (g : G) : F (g + h) = -F g := by
    have step (i : I) : s (g + h + d i) = -s (g + d i) := by
      rw [add_right_comm, hs]
    simp only [F, step, Finset.prod_neg, Finset.card_univ, odd.neg_one_pow, neg_one_mul]
  have eq : ∑ g, F (g + h) = ∑ g, F g := Equiv.sum_comp (Equiv.addRight h) F
  simp only [flip, Finset.sum_neg_distrib] at eq
  change ∑ g, F g = 0
  omega

/-- With complement translation the third raw correlation is determined by singles
and pairs. Repeated offsets are permitted. -/
theorem reduce_three (x : G → ℤ) (h : G) (hx : ∀ g, x (g + h) = 1 - x g)
    (a b : G) :
    2 * ∑ g, x g * x (g+a) * x (g+b) =
    ∑ g, (1 - x g - x (g+a) - x (g+b) + x g * x (g+a) +
      x g * x (g+b) + x (g+a) * x (g+b)) := by
  let F := fun g => x g * x (g+a) * x (g+b)
  have eq : ∑ g, F (g + h) = ∑ g, F g := Equiv.sum_comp (Equiv.addRight h) F
  change 2 * ∑ g, F g = _
  rw [two_mul, ← Finset.sum_add_distrib]
  have split : ∑ g, (F g + F g) = ∑ g, (F g + F (g + h)) := by
    rw [Finset.sum_add_distrib, Finset.sum_add_distrib, eq]
  rw [split]
  apply Finset.sum_congr rfl
  intro g _
  dsimp only [F]
  rw [add_right_comm g h a, add_right_comm g h b, hx, hx, hx]
  ring

end Rhizo.Complement
#print axioms Rhizo.Complement.odd_vanish
#print axioms Rhizo.Complement.reduce_three
