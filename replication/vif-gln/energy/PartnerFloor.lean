/-!
# An ordered-ring proof for the scalar two-row energy

The variables in each block are the column entries 00, 01, 10 and 11
of one real component. A pair of blocks represents the real and imaginary
parts of the same four entries. We work with the expanded quadratic forms
to keep the proof executable in Lean 4.35.0 without an external library.

The reduction from VIF.Partner.mueller to these coordinates is explained
in PartnerFloor.md. The file does not import VifGeneral.
-/
namespace OpenDistillationFactory.Materials.TwoRowPartner

open Std Lean.Grind

variable {R : Type} [CommRing R]

/-- One unshifted pair block, including the two column hops. -/
def pair (w a b d e : R) : R :=
  -w * (a^2 + e^2) - 2 * (a + e) * (b + d)

/-- The quadratic form with the candidate pair floor subtracted. -/
def gap (c w a b d e : R) : R :=
  pair w a b d e + 2*c * (a^2 + b^2 + d^2 + e^2)

/-- Clearing normalization factors keeps the certificate polynomial. -/
theorem squares (c w a b d e : R) (hc : 2*c^2 = c + 2) :
    2*c * gap c w a b d e =
      2 * (c*(b+d) - (a+e))^2 + c*(1-w)*(a+e)^2 +
      c*(2*c-w)*(a-e)^2 + 2*c^2*(b-d)^2 := by
  unfold gap pair
  grind

/-- Equal-row channels admit the same saturating shape at every scale. -/
theorem saturated (c r : R) (hc : 2*c^2 = c + 2) :
    gap c 1 (c*r) r r (c*r) = 0 := by
  unfold gap pair
  grind

/-- Row and spin label one channel. -/
abbrev Channel := Bool × Bool

def sumCh (f : Channel → R) : R :=
  (f (false,false) + f (false,true)) + (f (true,false) + f (true,true))

structure Block (R : Type) where
  a : R
  b : R
  d : R
  e : R

/-- Real and imaginary parts for each ordered pair of channels. -/
abbrev Wave (R : Type) := Channel → Channel → Block R × Block R

def blockMass (x : Block R) : R := x.a^2 + x.b^2 + x.d^2 + x.e^2

def mass (z : Wave R) : R :=
  sumCh fun i => sumCh fun j => blockMass (z i j).1 + blockMass (z i j).2

def weight (u : R) (i j : Channel) : R := if i.1 = j.1 then 1 else u

def blockPair (w : R) (x : Block R) : R := pair w x.a x.b x.d x.e

/-- Potential v has been removed, so the pair floor is -2c. -/
def pairEnergy (u : R) (z : Wave R) : R :=
  sumCh fun i => sumCh fun j =>
    blockPair (weight u i j) (z i j).1 + blockPair (weight u i j) (z i j).2

/-- Spin-summed populations in column-major order. -/
structure Sites (R : Type) where
  a : R
  b : R
  d : R
  e : R

def charge (p : Sites R) := p.a + p.b + p.d + p.e

def direct (u : R) (p : Sites R) :=
  p.a^2 + p.b^2 + p.d^2 + p.e^2 + 2*u*(p.a*p.b + p.d*p.e)

theorem direct_squares (u : R) (p : Sites R) :
    4 * direct u p - (1+u) * (charge p)^2 =
      (1+u)*(p.a+p.b-p.d-p.e)^2 +
      2*(1-u)*((p.a-p.b)^2 + (p.d-p.e)^2) := by
  unfold charge direct
  grind

/-- Eight times the energy, in units of the hopping magnitude. -/
def scaledEnergy (u : R) (z : Wave R) (p : Sites R) :=
  4 * (pairEnergy u z + direct u p)

/-- Four identical real blocks and zero off-block entries. -/
def witness (c r : R) : Wave R := fun i j =>
  (if i = j then ⟨c*r, r, r, c*r⟩ else ⟨0,0,0,0⟩, ⟨0,0,0,0⟩)

/-- Each site has two spin channels. Each contributes the same row norm. -/
def occupations (c r : R) : Sites R :=
  let y := 2*((c*r)^2 + r^2)
  ⟨y,y,y,y⟩

variable [LE R] [LT R] [LawfulOrderLT R] [IsLinearOrder R] [OrderedRing R]
attribute [local instance] Semiring.natCast Ring.intCast

/-- x stands for the nonnegative square root of 17 and 4c = 1 + x. -/
theorem radical {c x : R} (hx : 0 ≤ x) (hxx : x^2 = 17) (hc : 4*c = 1+x) :
    2*c^2 = c + 2 ∧ 1 < c := by
  have hl : 3 < x := by
    apply LinearOrder.lt_of_not_le
    intro h
    have h₁ := OrderedRing.mul_le_mul_of_nonneg_right h hx
    have h₂ : 3*x ≤ (3:R)*3 := OrderedRing.mul_le_mul_of_nonneg_left h (by grind)
    grind
  have hs : x = 4*c - 1 := by grind
  rw [hs] at hxx
  have hs₂ : 16*c^2 = 8*c+16 := by grind
  grind

theorem gap_nonneg {c w : R} (hc : 2*c^2 = c + 2) (h : 1 < c) (hw : w ≤ 1)
    (a b d e : R) : 0 ≤ gap c w a b d e := by
  have h₀ : 0 < 2*c := by grind
  have h₁ : 0 ≤ 2*(c*(b+d)-(a+e))^2 :=
    OrderedRing.mul_nonneg (by grind) OrderedRing.sq_nonneg
  have h₂ : 0 ≤ c*(1-w)*(a+e)^2 :=
    OrderedRing.mul_nonneg (OrderedRing.mul_nonneg (by grind) (by grind)) OrderedRing.sq_nonneg
  have h₃ : 0 ≤ c*(2*c-w)*(a-e)^2 :=
    OrderedRing.mul_nonneg (OrderedRing.mul_nonneg (by grind) (by grind)) OrderedRing.sq_nonneg
  have h₄ : 0 ≤ 2*c^2*(b-d)^2 :=
    OrderedRing.mul_nonneg (OrderedRing.mul_nonneg (by grind) OrderedRing.sq_nonneg) OrderedRing.sq_nonneg
  have he := squares c w a b d e hc
  have hS : 0 ≤ 2*c * gap c w a b d e := by grind
  apply LinearOrder.le_of_not_lt
  intro hneg
  exact Preorder.not_ge_of_lt (OrderedRing.mul_neg_of_pos_of_neg h₀ hneg) hS

private theorem collect {k : R} {f g : Channel → R}
    (h : ∀ i, 0 ≤ f i + k*g i) : 0 ≤ sumCh f + k*sumCh g := by
  have h₁ := h (false,false)
  have h₂ := h (false,true)
  have h₃ := h (true,false)
  have h₄ := h (true,true)
  unfold sumCh
  grind

/-- The pair inequality on all channel pairs, without a symmetry hypothesis. -/
theorem pair_floor {c u : R} (hc : 2*c^2 = c + 2) (h : 1 < c) (hu : u ≤ 1)
    (z : Wave R) : 0 ≤ pairEnergy u z + 2*c * mass z := by
  unfold pairEnergy mass
  apply collect
  intro i
  apply collect
  intro j
  have hw : weight u i j ≤ 1 := by unfold weight; split <;> grind
  have hp (x : Block R) : 0 ≤ blockPair (weight u i j) x + 2*c * blockMass x :=
    gap_nonneg hc h hw x.a x.b x.d x.e
  have h₁ := hp (z i j).1
  have h₂ := hp (z i j).2
  grind

theorem direct_floor {u : R} (h₀ : 0 ≤ u) (h₁ : u ≤ 1)
    (p : Sites R) (hp : charge p = 3) : 9*(1+u) ≤ 4 * direct u p := by
  have ha : 0 ≤ (1+u)*(p.a+p.b-p.d-p.e)^2 :=
    OrderedRing.mul_nonneg (by grind) OrderedRing.sq_nonneg
  have hb : 0 ≤ 2*(1-u)*(p.a-p.b)^2 :=
    OrderedRing.mul_nonneg (by grind) OrderedRing.sq_nonneg
  have hd : 0 ≤ 2*(1-u)*(p.d-p.e)^2 :=
    OrderedRing.mul_nonneg (by grind) OrderedRing.sq_nonneg
  have he := direct_squares u p
  rw [hp] at he
  grind

/-- The lower bound even allows the two trace-three inputs to vary independently. -/
theorem lower_bound {c u : R} (hc : 2*c^2 = c + 2) (h : 1 < c)
    (h₀ : 0 ≤ u) (h₁ : u ≤ 1) (z : Wave R) (p : Sites R)
    (hz : mass z = 3) (hp : charge p = 3) :
    9*(1+u) - 24*c ≤ scaledEnergy u z p := by
  have hz' := pair_floor hc h h₁ z
  rw [hz] at hz'
  have hp' := direct_floor h₀ h₁ p hp
  unfold scaledEnergy
  grind


/-- Site populations induced by the wave, summed over the second index and spin. -/
def rowMass (column : Bool) (x : Block R) :=
  if column then x.d^2 + x.e^2 else x.a^2 + x.b^2

def siteMass (z : Wave R) (column row : Bool) :=
  let one := fun spin => sumCh fun j =>
    rowMass column (z (row,spin) j).1 + rowMass column (z (row,spin) j).2
  one false + one true

def induced (z : Wave R) : Sites R :=
  ⟨siteMass z false false, siteMass z false true, siteMass z true false, siteMass z true true⟩

section
omit [LE R] [LT R] [LawfulOrderLT R] [IsLinearOrder R] [OrderedRing R]

theorem witness_population (c r : R) :
    induced (witness c r) = occupations c r := by
  simp [induced, occupations, siteMass, rowMass, witness, sumCh]
  congr 1 <;> grind

theorem witness_mass {c r : R} (hr : 8 * (1 + c^2) * r^2 = 3) :
    mass (witness c r) = 3 ∧ charge (occupations c r) = 3 := by
  simp [mass, sumCh, blockMass, witness, charge, occupations]
  grind

theorem witness_gap (c r u : R) (hc : 2*c^2 = c + 2) :
    pairEnergy u (witness c r) + 2*c * mass (witness c r) = 0 := by
  have hs := saturated c r hc
  unfold gap at hs
  simp [pairEnergy, mass, sumCh, blockMass, blockPair, witness, weight]
  unfold pair at *
  grind

theorem witness_energy {c r : R} (u : R) (hc : 2*c^2 = c + 2)
    (hr : 8 * (1 + c^2) * r^2 = 3) :
    scaledEnergy u (witness c r) (induced (witness c r)) = 9*(1+u) - 24*c := by
  have hm := witness_mass hr
  have hg := witness_gap c r u hc
  rw [hm.1] at hg
  have hd := direct_squares u (occupations c r)
  rw [hm.2] at hd
  have he : 4 * direct u (occupations c r) = 9 * (1+u) := by
    unfold occupations at hd ⊢
    grind
  unfold scaledEnergy
  rw [witness_population]
  grind

private theorem split_sum (f g : Channel → R) :
    sumCh (fun i => f i + g i) = sumCh f + sumCh g := by
  unfold sumCh
  grind

theorem charge_mass (z : Wave R) : charge (induced z) = mass z := by
  let comp := fun column i j =>
    rowMass column (z i j).1 + rowMass column (z i j).2
  have h (i j : Channel) :
      blockMass (z i j).1 + blockMass (z i j).2 =
        comp false i j + comp true i j := by
    simp [comp, rowMass, blockMass]
    grind
  unfold mass
  simp only [h, split_sum]
  unfold charge induced siteMass
  dsimp [comp, sumCh]
  grind
end

/-- Signs and Pauli bounds for the two natural occupations. -/
theorem witness_pauli {c r : R} (hc : 1 < c) (hr : 8 * (1 + c^2) * r^2 = 3)
    (h₀ : 0 ≤ r) :
    0 ≤ r*(c-1) ∧ 0 ≤ r*(c+1) ∧
    4*(r*(c-1))^2 ≤ 3 ∧ 4*(r*(c+1))^2 ≤ 3 := by
  have h₁ : 0 ≤ r*(c-1) := OrderedRing.mul_nonneg h₀ (by grind)
  have h₂ : 0 ≤ r*(c+1) := OrderedRing.mul_nonneg h₀ (by grind)
  have h₃ : 0 ≤ (r*(c-1))^2 := OrderedRing.sq_nonneg
  have h₄ : 0 ≤ (r*(c+1))^2 := OrderedRing.sq_nonneg
  have he : 4*(r*(c-1))^2 + 4*(r*(c+1))^2 = 3 := by grind
  grind

/-- The scaled lower bound is attained with the wave's own site populations.
    The domain even permits non-Hermitian waves of total squared norm three. -/
theorem minimum {c r x u : R} (hx : 0 ≤ x) (hxx : x^2 = 17) (hc : 4*c = 1+x)
    (hr : 8 * (1 + c^2) * r^2 = 3) (hu : 0 ≤ u) (hu' : u ≤ 1) :
    (∀ z : Wave R, mass z = 3 → 9*(1+u) - 24*c ≤ scaledEnergy u z (induced z)) ∧
    mass (witness c r) = 3 ∧
    scaledEnergy u (witness c r) (induced (witness c r)) = 9*(1+u) - 24*c := by
  have h := radical hx hxx hc
  refine ⟨?_, (witness_mass hr).1, witness_energy u h.1 hr⟩
  intro z hz
  exact lower_bound h.1 h.2 hu hu' z (induced z) hz ((charge_mass z).trans hz)

end OpenDistillationFactory.Materials.TwoRowPartner
