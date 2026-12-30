/-
Independent arithmetic check for the two-row, three-electron model.
The proof uses exact integers. It verifies the scaled endpoint signs
the radical enclosure and rational trial inequalities. The analytic argument is in transition.md.
-/
namespace OpenDistillationFactory.Materials.TwoRowThreshold
def n : Int := 1000000000000
def s : Int := 1000000000000000000000000000000000000
def r : Int := 4123105625617660549821409855974077025
def t : Int := 8 * s
def u (i : Int) := i * (s / n)
-- A, B, C are t times a, b, d at i/n, enclosing s*sqrt(17) by j.
def A (i j : Int) := 5*s + 7*u i + 6*j
def B (i j : Int) := 5*s - 9*u i + 6*j
def C (i j : Int) := -11*s - u i + 6*j
def low (i : Int) :=
  (A i r * B i r - t*t) * C i r - 2*(A i (r+1) + B i (r+1))*t*t - 4*t*t*t
def high (i : Int) :=
  (A i (r+1)*B i (r+1) - t*t) * C i (r+1) - 2*(A i r + B i r)*t*t - 4*t*t*t
theorem bracket :
    0 < r ∧ r*r < 17*s*s ∧ 17*s*s < (r+1)*(r+1) ∧ (s / n)*n = s ∧
    2*B n r > 5*t ∧ 0 < C n r ∧
    0 < low 808240087239 ∧ high 808240087240 < 0 := by
  decide +kernel


/-- For an arbitrary rational u = i/m in [0,1] and j/m ≥ 4, these are
    the scaled diagonal entries for the proposed floor with j/m substituted for √17.
    The last expression scales 8 times the derivative of the determinant by
    (8m)^2. The derivative identity and the passage to reals are in the note. -/
theorem derivative_numerator (m i j : Int) (hm : 0 < m)
    (hi : 0 ≤ i) (hi' : i ≤ m) (hj : 4*m ≤ j) :
    let a := 5*m + 7*i + 6*j
    let b := 5*m - 9*i + 6*j
    let d := -11*m - i + 6*j
    20*m ≤ b ∧ b ≤ a ∧ 0 < d ∧
      (7*b - 9*a)*d - a*b + 5*(8*m)*(8*m) < 0 := by
  dsimp
  have h₁ := Int.mul_pos (show 0 < 9*(5*m + 7*i + 6*j) - 7*(5*m - 9*i + 6*j) by omega)
    (show 0 < -11*m - i + 6*j by omega)
  have h₂ := Int.mul_le_mul_of_nonneg_right (show 20*m ≤ 5*m + 7*i + 6*j by omega)
    (show 0 ≤ 5*m - 9*i + 6*j by omega)
  have h₃ := Int.mul_le_mul_of_nonneg_left (show 20*m ≤ 5*m - 9*i + 6*j by omega)
    (show 0 ≤ 20*m by omega)
  have h₄ := Int.mul_pos hm hm
  grind

-- The three low bits represent the columns of the two top electrons
-- (bits 0 and 1) and the bottom electron (bit 2), in channel order.
def sameColumn (v i j : Nat) : Int := if v.testBit i == v.testBit j then 1 else 0

def amp (v : Nat) : Int :=
  if sameColumn v 0 1 == 1 then (if sameColumn v 0 2 == 1 then 14 else 20) else 21

def normSquared : Int := ((List.range 8).map fun v => amp v * amp v).sum
def intercept : Int := ((List.range 8).map fun v =>
  amp v * (amp v * sameColumn v 0 1 - amp (v ^^^ 1) - amp (v ^^^ 2) - amp (v ^^^ 4))).sum
def slope : Int := ((List.range 8).map fun v =>
  amp v * amp v * (sameColumn v 0 2 + sameColumn v 1 2)).sum

/-- Direct enumeration in one three-channel cube. Together with the
    radical bound, these are the constants used by trial_gap. -/
theorem trial_terms :
    normSquared = 4 * 739 ∧ intercept = 4 * (-1851) ∧ slope = 4 * 637 ∧
    (412311 : Int)^2 > 17 * 100000^2 := by
  decide +kernel

/-- Comparison between the rational trial energy and the coarser floor
    at any u = p/q in [81/100, 1]. Clear denominators with q > 0.
    The integers represent the two energies in the same hopping units. -/
theorem trial_gap (p q : Int) (hq : 0 < q) (hlo : 81*q ≤ 100*p) (_hhi : p ≤ q) :
    400000 * (-1851*q + 637*p) < 739 * (450000*(q+p) - 3*512311*q) := by
  omega

#print axioms bracket
#print axioms derivative_numerator
#print axioms trial_terms
#print axioms trial_gap
end OpenDistillationFactory.Materials.TwoRowThreshold
