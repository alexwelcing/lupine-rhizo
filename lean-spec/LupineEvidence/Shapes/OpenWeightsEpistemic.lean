/- HAND-WRITTEN claim-shape & structural theorem library — Open-Weights 3-Tier
   Epistemic Decomposition & CALM Extrapolation Gating (Lupine Desktop v0.6.0).
   Extends `LupineEvidence.Shapes.Certificates` and `BornConeFiniteStrain` with:
   1. Exact 3-tier `T4` (numerical precision) + `T2` (cross-architecture spread)
      + `T1` (exchange-correlation functional shift) triangle decomposition
      (`epistemic_three_tier_bound`), decidable dominance predicates
      (`t4DominatesFunctional`, `functionalDominatesArchitecture`), and a
      constructive sign-inversion theorem (`t4_inverts_functional_sign`).
   2. Extensive-supercell migration-barrier subtraction bounds
      (`barrierGap_roundFirst_error_le_two_eps`, `barrierGap_error_attained`,
      and `subtractFirst_preserves_barrier_ordering`).
   3. Decidable `GRACE` C++/Kokkos `CALM` Mahalanobis extrapolation-grade (`γ`)
      trichotomy (`calmInDistribution`, `calmCautionZone`, `calmHaltRefused`)
      shared across TorchSim and pure-Rust LAMMPS `pair_style grace`.
   Conventions: dependency-free (core Lean 4 only — no Mathlib/Atlas); 0 sorry. -/

import LupineEvidence.Shapes.Certificates
import LupineEvidence.Shapes.BornConeFiniteStrain

namespace Lupine.Shapes

/-! ## 1. Three-tier T4 -> T2 -> T1 epistemic decomposition -/

/-- Paired observable evaluations across precision (`FP32` vs `FP64`), open-weights
    architecture (`M_a` vs `M_b`), and DFT reference functional (`F_1` vs `F_2`),
    integer-scaled x10000 (e.g. GPa x10000 or meV/A x10000). -/
structure EpistemicThreeTierCell where
  quantizedModelA : Int
  exactModelAFunc1 : Int
  exactModelBFunc1 : Int
  exactModelBFunc2 : Int
deriving Repr, DecidableEq

/-- Tier-1 (`T4`) numerical/readout corruption `|q(M_a, F_1) - E(M_a, F_1)|`. -/
def t4Error (c : EpistemicThreeTierCell) : Int :=
  iabs (c.quantizedModelA - c.exactModelAFunc1)

/-- Tier-2 (`T2`) cross-architecture spread within the same DFT functional
    `|E(M_a, F_1) - E(M_b, F_1)|`. -/
def t2Spread (c : EpistemicThreeTierCell) : Int :=
  iabs (c.exactModelAFunc1 - c.exactModelBFunc1)

/-- Tier-3 (`T1`) DFT exchange-correlation functional shift within a fixed
    architecture `|E(M_b, F_1) - E(M_b, F_2)|`. -/
def t1Shift (c : EpistemicThreeTierCell) : Int :=
  iabs (c.exactModelBFunc1 - c.exactModelBFunc2)

/-- End-to-end unguarded residual `|q(M_a, F_1) - E(M_b, F_2)|`. -/
def totalEpistemicResidual (c : EpistemicThreeTierCell) : Int :=
  iabs (c.quantizedModelA - c.exactModelBFunc2)

/-- Three-tier triangle decomposition: end-to-end deviation between an unguarded
    low-precision evaluation `q(M_a, F_1)` and a target-functional peer reference
    `E(M_b, F_2)` is bounded by `T4 + T2 + T1`. -/
theorem epistemic_three_tier_bound (c : EpistemicThreeTierCell) :
    totalEpistemicResidual c ≤ t4Error c + t2Spread c + t1Shift c := by
  unfold totalEpistemicResidual t4Error t2Spread t1Shift iabs
  repeat (first | split | omega)

/-- Decidable witness that unguarded `T4` numerical corruption strictly exceeds
    the physical `T1` functional shift (`T4 > T1`, e.g. continuum finite-strain
    elastic curvature `C'` in `FP32` round-first). -/
def t4DominatesFunctional (c : EpistemicThreeTierCell) : Prop :=
  t1Shift c < t4Error c

/-- Decidable witness that once `T4` is eliminated in `FP64` subtract-first,
    the `T1` DFT functional shift strictly dominates `T2` cross-architecture
    spread (`T1 > T2`, e.g. disordered 5-element Cantor HEA forces). -/
def functionalDominatesArchitecture (c : EpistemicThreeTierCell) : Prop :=
  t2Spread c < t1Shift c

instance (c : EpistemicThreeTierCell) : Decidable (t4DominatesFunctional c) :=
  inferInstanceAs (Decidable (_ < _))

instance (c : EpistemicThreeTierCell) : Decidable (functionalDominatesArchitecture c) :=
  inferInstanceAs (Decidable (_ < _))

/-- Sign-inversion hazard under unguarded `T4` error: if true functional ordering
    satisfies `eFunc1 < eFunc2`, yet `FP32` perturbations `(err1, err2)` exceed
    the functional gap `eFunc2 - eFunc1 < err1 - err2`, then rounded observations
    strictly invert the true physical functional ordering (`qFunc2 < qFunc1`). -/
theorem t4_inverts_functional_sign
    (eFunc1 eFunc2 qFunc1 qFunc2 : Int)
    (hTrue : eFunc1 < eFunc2)
    (hCorrupt : eFunc2 - eFunc1 < (qFunc1 - eFunc1) - (qFunc2 - eFunc2)) :
    qFunc2 < qFunc1 ∧ eFunc1 < eFunc2 := by
  omega

/-! ## 2. Extensive-supercell migration barrier subtraction (`Li6PS5Cl` / NEB) -/

/-- Extensive supercell barrier subtraction `ΔE‡ = E_saddle - E_min`. -/
def barrierGap (eSaddle eMin : Int) : Int :=
  eSaddle - eMin

/-- Round-first extensive total-energy subtraction incurs up to `2 * epsTot`
    barrier corruption when each extensive supercell energy rounds within `epsTot`. -/
theorem barrierGap_roundFirst_error_le_two_eps
    (eSaddle eMin qSaddle qMin epsTot : Int)
    (hSad : iabs (qSaddle - eSaddle) ≤ epsTot)
    (hMin : iabs (qMin - eMin) ≤ epsTot) :
    iabs (barrierGap qSaddle qMin - barrierGap eSaddle eMin) ≤ 2 * epsTot := by
  unfold iabs barrierGap at *
  repeat (first | split at * | omega)

/-- Tightness of the `2 * epsTot` extensive barrier rounding bound: opposite-sign
    rounding `(+epsTot, -epsTot)` attains `2 * epsTot` exactly. -/
theorem barrierGap_error_attained
    (eSaddle eMin epsTot : Int) (heps : 0 ≤ epsTot) :
    iabs (barrierGap (eSaddle + epsTot) (eMin - epsTot) -
      barrierGap eSaddle eMin) = 2 * epsTot := by
  unfold iabs barrierGap
  split <;> omega

/-- Subtract-first `FP64` barrier evaluation with gap tolerance `epsGap`
    preserves strict migration-pathway ordering (and therefore monotone Arrhenius
    hop-rate ordering `exp(-ΔE‡ / k_B T)`) whenever the true barrier separation
    exceeds `2 * epsGap`. -/
theorem subtractFirst_preserves_barrier_ordering
    (bFastExact bSlowExact bFastEval bSlowEval epsGap : Int)
    (hFast : iabs (bFastEval - bFastExact) ≤ epsGap)
    (hSlow : iabs (bSlowEval - bSlowExact) ≤ epsGap)
    (hMargin : bFastExact + 2 * epsGap < bSlowExact) :
    bFastEval < bSlowEval := by
  unfold iabs at *
  repeat (first | split at * | omega)

/-! ## 3. GRACE CALM Mahalanobis extrapolation gate (`γ` x10000) -/

/-- Per-frame `CALM` Mahalanobis extrapolation grade `γ` (scaled x10000) paired
    with pre-registered caution (`γ >= cautionLimit`, typically `1.0 -> 10000`)
    and fail-closed trajectory halt (`γ >= haltLimit`, typically `2.5 -> 25000`)
    thresholds used in TorchSim and pure-Rust LAMMPS `pair_style grace`. -/
structure CalmExtrapolationGate where
  gammaScaled : Int
  cautionLimit : Int
  haltLimit : Int
deriving Repr, DecidableEq

def wellFormedCalm (g : CalmExtrapolationGate) : Prop :=
  0 < g.cautionLimit ∧ g.cautionLimit ≤ g.haltLimit

def calmInDistribution (g : CalmExtrapolationGate) : Prop :=
  g.gammaScaled < g.cautionLimit

def calmCautionZone (g : CalmExtrapolationGate) : Prop :=
  g.cautionLimit ≤ g.gammaScaled ∧ g.gammaScaled < g.haltLimit

def calmHaltRefused (g : CalmExtrapolationGate) : Prop :=
  g.haltLimit ≤ g.gammaScaled

instance (g : CalmExtrapolationGate) : Decidable (wellFormedCalm g) :=
  inferInstanceAs (Decidable (_ ∧ _))
instance (g : CalmExtrapolationGate) : Decidable (calmInDistribution g) :=
  inferInstanceAs (Decidable (_ < _))
instance (g : CalmExtrapolationGate) : Decidable (calmCautionZone g) :=
  inferInstanceAs (Decidable (_ ∧ _))
instance (g : CalmExtrapolationGate) : Decidable (calmHaltRefused g) :=
  inferInstanceAs (Decidable (_ ≤ _))

/-- Exhaustive, mutually exclusive trichotomy of the `CALM γ` runtime gate. -/
theorem calm_extrapolation_trichotomy
    (g : CalmExtrapolationGate) (hg : wellFormedCalm g) :
    (calmInDistribution g ∧ ¬ calmCautionZone g ∧ ¬ calmHaltRefused g)
    ∨ (¬ calmInDistribution g ∧ calmCautionZone g ∧ ¬ calmHaltRefused g)
    ∨ (¬ calmInDistribution g ∧ ¬ calmCautionZone g ∧ calmHaltRefused g) := by
  unfold wellFormedCalm at hg
  unfold calmInDistribution calmCautionZone calmHaltRefused
  omega

/-! ## 4. Four-tier first-principles DFT-anchored decomposition (`R2-B`) -/

/-- Paired observable evaluations anchored to first-principles 0 K DFT in both
    exchange-correlation functionals (`F_1 = PBE`, `F_2 = r²SCAN`) and physical
    experiment (`Exp`), integer-scaled x10000 (e.g. GPa x10000).
    Separates end-to-end observation error `|q(M, F_1) - E_exp|` into four exact
    layers without fitting global empirical parameters:
      1. `t4ExecError`:   `|q(M, F_1) - E(M, F_1)|` (numerical/readout error)
      2. `mlipFitError`:  `|E(M, F_1) - D(F_1)|`    (pure MLIP fitting residual)
      3. `dftXcShift`:    `|D(F_1) - D(F_2)|`       (first-principles PBE -> r²SCAN XC shift)
      4. `dftExpOffset`:  `|D(F_2) - E_exp|`        (target-functional + 0 K vs finite-T/ZPE offset) -/
structure EpistemicFourTierDftAnchorCell where
  quantizedModelFunc1 : Int
  exactModelFunc1 : Int
  dftAnchorFunc1 : Int
  dftAnchorFunc2 : Int
  experimentalRef : Int
deriving Repr, DecidableEq

def anchorT4Error (c : EpistemicFourTierDftAnchorCell) : Int :=
  iabs (c.quantizedModelFunc1 - c.exactModelFunc1)

def anchorMlipFitError (c : EpistemicFourTierDftAnchorCell) : Int :=
  iabs (c.exactModelFunc1 - c.dftAnchorFunc1)

def anchorDftXcShift (c : EpistemicFourTierDftAnchorCell) : Int :=
  iabs (c.dftAnchorFunc1 - c.dftAnchorFunc2)

def anchorDftExpOffset (c : EpistemicFourTierDftAnchorCell) : Int :=
  iabs (c.dftAnchorFunc2 - c.experimentalRef)

def anchorTotalExpResidual (c : EpistemicFourTierDftAnchorCell) : Int :=
  iabs (c.quantizedModelFunc1 - c.experimentalRef)

/-- Four-tier DFT-anchored triangle inequality: total deviation between an
    unguarded evaluation `q(M, F_1)` and physical experiment `E_exp` is bounded
    by `T4 + pure MLIP fitting error + DFT XC shift + DFT-to-experiment offset`. -/
theorem epistemic_four_tier_dft_anchor_bound (c : EpistemicFourTierDftAnchorCell) :
    anchorTotalExpResidual c ≤
      anchorT4Error c + anchorMlipFitError c + anchorDftXcShift c + anchorDftExpOffset c := by
  unfold anchorTotalExpResidual anchorT4Error anchorMlipFitError
    anchorDftXcShift anchorDftExpOffset iabs
  repeat (first | split | omega)

/-- Decidable witness that re-referencing an `FP64` MLIP against its matched 0 K
    DFT functional anchor strictly shrinks apparent error relative to comparing
    against finite-temperature experiment (`|E(M,F_1) - D(F_1)| < |E(M,F_1) - E_exp|`). -/
def dftReReferencingShrinksResidual (c : EpistemicFourTierDftAnchorCell) : Prop :=
  anchorMlipFitError c < iabs (c.exactModelFunc1 - c.experimentalRef)

instance (c : EpistemicFourTierDftAnchorCell) :
    Decidable (dftReReferencingShrinksResidual c) :=
  inferInstanceAs (Decidable (_ < _))

/-- Basis/core transfer bound (`All-Electron` vs `PAW`): if an all-electron
    (`FP-LAPW` / `X2C-1e`) DFT observable `aeVal` and a frozen-core `PAW`
    observable `pawVal` agree within `epsBasis`, then any MLIP fitting residual
    measured against `PAW` transfers to all-electron truth within `± epsBasis`. -/
theorem ae_vs_paw_basis_agreement_bound
    (mlipVal pawVal aeVal epsBasis : Int)
    (hBasis : iabs (aeVal - pawVal) ≤ epsBasis) :
    iabs (iabs (mlipVal - aeVal) - iabs (mlipVal - pawVal)) ≤ epsBasis := by
  unfold iabs at *
  repeat (first | split at * | omega)

end Lupine.Shapes
