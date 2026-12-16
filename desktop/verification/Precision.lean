import Std

/-!
The restricted numerical experiment uses integer multiples of 2^(-40) eV.
Only nonnegative magnitudes in the covered normal binades, plus zero,
are needed here. Each input includes the exponent of its rounding grid. The checker validates it.
No special-values, underflow, overflow, other rounding modes or hardware
execution claim. The external bit-to-tick conversion needs separate replay.
-/
namespace OpenDistillationFactory.Precision

def scale : Nat := 1099511627776
def fraction : Nat := 8388608

def distance (x y : Nat) := (x-y)+(y-x)
def exceeds (x y : Nat) := decide (2000 * distance x y > 3 * scale)

-- For the *input* binade. At a carry the last rounded value can be the
-- first number of the next binade. At the lower endpoint the input is exact.
def normalRound (x y k : Nat) : Bool :=
  if x == 0 then y == 0
  else if k > 40 then false
  else
    let stride := 2^k
    let lower := x / stride
    let twice := 2 * (x % stride)
    let up := twice > stride || (twice == stride && lower % 2 == 1)
    fraction ≤ lower && lower < 2*fraction &&
      y == (if up then lower+1 else lower)*stride

-- The base and frame are the magnitudes of the two negative energies.
-- first and second are the stored fp32 magnitudes. early32, reference64
-- are the computed nonnegative gaps. last is the replay with rounding deferred.
structure Pair where
  gid : Nat
  frame : Nat
  base64 : Nat
  frame64 : Nat
  first : Nat
  second : Nat
  reference64 : Nat
  early32 : Nat
  last : Nat
  powA : Nat
  powB : Nat
  powD : Nat
  powEarly : Nat
  keep : Bool

def valid (p : Pair) : Bool :=
  p.gid != p.frame &&
  p.base64 > p.frame64 && p.frame64 > 0 && p.first >= p.second &&
  p.reference64 == p.base64 - p.frame64 &&
  normalRound p.base64 p.first p.powA &&
  normalRound p.frame64 p.second p.powB &&
  p.early32 == p.first - p.second &&
  normalRound p.early32 p.early32 p.powEarly &&
  normalRound p.reference64 p.last p.powD

structure Count where
  n : Nat
  invalid : Nat
  roundFirst : Nat
  subtractFirst : Nat
  subset : Nat
  subsetRound : Nat
  worstPre : Nat
  worstPost : Nat
  lostEarly : Nat
  lostLate : Nat
  lostWithin : Nat
  deriving DecidableEq, Repr

def plus (a b : Count) : Count :=
  ⟨a.n+b.n,a.invalid+b.invalid,a.roundFirst+b.roundFirst,
   a.subtractFirst+b.subtractFirst,a.subset+b.subset,a.subsetRound+b.subsetRound,
   max a.worstPre b.worstPre, max a.worstPost b.worstPost,
   a.lostEarly+b.lostEarly,a.lostLate+b.lostLate,a.lostWithin+b.lostWithin⟩

def zero : Count := ⟨0,0,0,0,0,0,0,0,0,0,0⟩
def inspect (p : Pair) : Count :=
  let early := exceeds p.reference64 p.early32
  ⟨1, (!valid p).toNat, early.toNat, (exceeds p.reference64 p.last).toNat,
   p.keep.toNat,(p.keep && early).toNat,
   distance p.reference64 p.early32, distance p.reference64 p.last,
   (p.early32 == 0).toNat, (p.last == 0).toNat, (p.early32 == 0 && !early).toNat⟩
def total (l : List Pair) := l.foldl (fun a p => plus a (inspect p)) zero

-- An arithmetic attribution, independent of the choice of grid.
theorem error_sources (x y a b carried : Int) :
    carried - (x-y) = ((a-x) - (b-y)) + (carried - (a-b)) := by omega

theorem subtraction_exact (x y a b carried : Int) (h : carried = a-b) :
    carried - (x-y) = (a-x) - (b-y) := by omega

theorem offset_invariant (x y origin : Int) : (x+origin)-(y+origin) = x-y := by omega

-- Safe margin for any nearest grid point, measured in integer ticks.
theorem margin (x y step : Nat) (rounding : 2 * distance x y ≤ step)
    (admissible : 1000 * step ≤ 3 * scale) : exceeds x y = false := by
  unfold exceeds
  simp only [decide_eq_false_iff_not]
  omega

-- At a midpoint the low significand decides which integer is even.
example : normalRound (2*fraction+1) (2*fraction) 1 = true := by decide
example : normalRound (2*fraction+3) (2*fraction+4) 1 = true := by decide
example : normalRound (2*fraction+3) (2*fraction+2) 1 = false := by decide
example : normalRound (4*fraction-1) (4*fraction) 1 = true := by decide
example : normalRound (2*fraction+1) (2*fraction) 2 = false := by decide

-- A negative control. Each input is exactly representable. The subtraction
-- alone rounds beyond the tolerance. The second operand is positive,
-- so here the magnitudes add instead of subtracting.
theorem arithmetic_control :
    normalRound (65536*scale) (65536*scale) 33 = true ∧
    normalRound (16384*scale-scale/256) (16384*scale-scale/256) 30 = true ∧
    normalRound (81920*scale-scale/256) (81920*scale) 33 = true ∧
    exceeds (81920*scale-scale/256) (81920*scale) = true := by decide

#print axioms margin
#print axioms arithmetic_control
#print axioms subtraction_exact
#print axioms error_sources
#print axioms offset_invariant
end OpenDistillationFactory.Precision
