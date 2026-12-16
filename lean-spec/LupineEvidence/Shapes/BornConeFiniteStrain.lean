/- HAND-WRITTEN claim-shape & structural theorem library — Error Geometry v0.3.1.
   Extends `LupineEvidence.Shapes.Certificates` (`CubicElastic`, `bornStable`) with:
   1. Orthogonal cubic Voigt eigen-stiffness equivalence (`3K = C11 + 2*C12`,
      `2C' = C11 - C12`, `C44`) and strict convexity of the cubic Born cone.
   2. Domain-preserving Born-cone morphism gate (`bornGate`) guaranteeing
      mechanical stability and zero residual mutation on refused updates.
   3. Taxonomy Type T4 second-difference finite-strain rounding amplification
      (`|Δ²E_quant - Δ²E_exact| ≤ 4 * eps`, worst-case attainment, and concrete
      IEEE-754 binary32 multi-GPa corruption witness at δ = 0.003).
   Conventions: dependency-free (core Lean 4 only — no Mathlib/Atlas); 0 sorry. -/

import LupineEvidence.Shapes.Certificates

namespace Lupine.Shapes

def iabs (x : Int) : Int :=
  if x ≥ 0 then x else -x

/-- Scaled bulk eigen-stiffness `3K = C11 + 2*C12` (GPa x10000). -/
def threeBulkModulus (e : CubicElastic) : Int :=
  e.c11 + 2 * e.c12

/-- Scaled tetragonal shear eigen-stiffness `2C' = C11 - C12` (GPa x10000). -/
def twoTetragonalShear (e : CubicElastic) : Int :=
  e.c11 - e.c12

/-- Exact equivalence between `bornStable` and positivity of all three
    orthogonal cubic Voigt eigen-stiffnesses `(2C', 3K, C44)`. -/
theorem bornStable_iff_eigenStiffnessPos (e : CubicElastic) :
    bornStable e ↔
      twoTetragonalShear e > 0 ∧ threeBulkModulus e > 0 ∧ e.c44 > 0 := by
  rfl

/-- Positive integer linear combination of two cubic stiffness tensors. -/
def blendElastic (wA : Int) (a : CubicElastic) (wB : Int) (b : CubicElastic) : CubicElastic :=
  { c11 := wA * a.c11 + wB * b.c11
  , c12 := wA * a.c12 + wB * b.c12
  , c44 := wA * a.c44 + wB * b.c44 }

/-- Convexity of the cubic Born mechanical-stability cone: any positive-weight
    blend (including damped conformal shrinkage toward a Born-stable baseline)
    remains strictly inside the Born cone. -/
theorem bornStable_convex_blend
    (wA wB : Int) (a b : CubicElastic)
    (hwA : wA > 0) (hwB : wB > 0)
    (ha : bornStable a) (hb : bornStable b) :
    bornStable (blendElastic wA a wB b) := by
  rcases ha with ⟨ha_tet, ha_bulk, ha_shear⟩
  rcases hb with ⟨hb_tet, hb_bulk, hb_shear⟩
  unfold bornStable blendElastic
  dsimp
  refine ⟨?_, ?_, ?_⟩
  · have h1 : wA * (a.c11 - a.c12) > 0 := Int.mul_pos hwA ha_tet
    have h2 : wB * (b.c11 - b.c12) > 0 := Int.mul_pos hwB hb_tet
    have ha_dist : wA * (a.c11 - a.c12) = wA * a.c11 - wA * a.c12 := Int.mul_sub wA a.c11 a.c12
    have hb_dist : wB * (b.c11 - b.c12) = wB * b.c11 - wB * b.c12 := Int.mul_sub wB b.c11 b.c12
    omega
  · have h1 : wA * (a.c11 + 2 * a.c12) > 0 := Int.mul_pos hwA ha_bulk
    have h2 : wB * (b.c11 + 2 * b.c12) > 0 := Int.mul_pos hwB hb_bulk
    have ha_dist : wA * (a.c11 + 2 * a.c12) = wA * a.c11 + wA * (2 * a.c12) := Int.mul_add wA a.c11 (2 * a.c12)
    have hb_dist : wB * (b.c11 + 2 * b.c12) = wB * b.c11 + wB * (2 * b.c12) := Int.mul_add wB b.c11 (2 * b.c12)
    have ha2 : wA * (2 * a.c12) = 2 * (wA * a.c12) := by rw [← Int.mul_assoc, Int.mul_comm wA 2, Int.mul_assoc]
    have hb2 : wB * (2 * b.c12) = 2 * (wB * b.c12) := by rw [← Int.mul_assoc, Int.mul_comm wB 2, Int.mul_assoc]
    omega
  · have h1 : wA * a.c44 > 0 := Int.mul_pos hwA ha_shear
    have h2 : wB * b.c44 > 0 := Int.mul_pos hwB hb_shear
    omega

/-- Fail-closed Born-cone morphism gate: accepts `cand` iff `bornStable cand`,
    otherwise preserves `base` bit-identically. -/
def bornGate (base cand : CubicElastic) : CubicElastic :=
  if bornStable cand then cand else base

/-- Every output of `bornGate` on a Born-stable baseline is mechanically stable,
    and any unstable candidate leaves the baseline completely untouched. -/
theorem bornGate_preserves_stability_and_zero_leakage
    (base cand : CubicElastic) (hbase : bornStable base) :
    bornStable (bornGate base cand) ∧
      (¬ bornStable cand → bornGate base cand = base) := by
  unfold bornGate
  constructor
  · by_cases h : bornStable cand
    · simp [h]
    · simp [h, hbase]
  · intro hnot
    simp [hnot]

/-- Centered three-point second-difference energy numerator `E(+δ) - 2*E(0) + E(-δ)`. -/
def secondDiffNum (ePlus eZero eMinus : Int) : Int :=
  ePlus - 2 * eZero + eMinus

/-- Taxonomy T4 finite-strain amplification bound: if each strain-point energy
    is rounded within `eps`, the centered second-difference curvature numerator
    drifts by at most `4 * eps`. -/
theorem secondDiffNum_error_le_four_eps
    (ePlus eZero eMinus qPlus qZero qMinus eps : Int)
    (hPlus : iabs (qPlus - ePlus) ≤ eps)
    (hZero : iabs (qZero - eZero) ≤ eps)
    (hMinus : iabs (qMinus - eMinus) ≤ eps) :
    iabs (secondDiffNum qPlus qZero qMinus - secondDiffNum ePlus eZero eMinus) ≤ 4 * eps := by
  unfold iabs secondDiffNum at *
  repeat (first | split at * | omega)

/-- Tightness of the `4 * eps` finite-strain T4 error bound: alternating signs
    `(+eps, -eps, +eps)` attain `4 * eps` exactly. -/
theorem secondDiffNum_error_attained
    (ePlus eZero eMinus eps : Int) (heps : 0 ≤ eps) :
    iabs (secondDiffNum (ePlus + eps) (eZero - eps) (eMinus + eps) -
      secondDiffNum ePlus eZero eMinus) = 4 * eps := by
  unfold iabs secondDiffNum
  split <;> omega

/-- Concrete IEEE-754 binary32 T4 finite-strain corruption witness (energies in
    nano-eV, `1 eV = 10^9 neV`): at total cell energy `-1000 eV` (`V0 = 45 Å³`,
    strain `δ = 0.003`, `V0 * δ^2 = 4.05e-4 Å³`), binary32 has `1 ULP = 61,035 neV`
    (half-ULP `30,518 neV`). Alternating half-ULP rounding injects `122,072 neV`
    into `Δ²E`, which exceeds `48 GPa` (`122,072 * 160.21766 / 405 ≈ 48.29 GPa`)
    of spurious T4 elastic stiffness error! -/
theorem fp32_finite_strain_48gpa_witness :
    let e0_nev : Int := -1000000000000
    let half_ulp_nev : Int := 30518
    let num_err_nev : Int :=
      secondDiffNum (e0_nev + half_ulp_nev) (e0_nev - half_ulp_nev) (e0_nev + half_ulp_nev) -
        secondDiffNum e0_nev e0_nev e0_nev
    -- Convert neV / (4.05e-4 Å^3) to MPa (`1 eV/Å^3 = 160,217.662 MPa`):
    -- stiffness_err_mpa = num_err_nev * 160217 / (405 * 1000) > 48,000 MPa (48 GPa)
    num_err_nev = 4 * half_ulp_nev ∧
      (num_err_nev * 160217) / 405000 > 48000 := by
  decide

end Lupine.Shapes
