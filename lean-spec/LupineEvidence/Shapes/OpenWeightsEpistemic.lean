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

/-! ## 5. Phase 1 TensorLean PTX Execution-Soundness & Zero-Mutation Causal Refusal Laws -/

/-- Execution-sound PTX barrier residual composition (bridging `TensorLean` per-readout
    `FP64` tolerance `epsE` into physical migration-barrier error budgets):
    if exact real/spline arithmetic approximates the reference barrier `bRef` within
    `deltaModel` (`|barrierGap eSadMath eMinMath - bRef| <= deltaModel`) and compiled
    PTX readouts satisfy `|eSadPtx - eSadMath| <= epsE` and `|eMinPtx - eMinMath| <= epsE`,
    then GPU-evaluated barrier error is bounded by `deltaModel + 2 * epsE`. -/
theorem ptx_barrier_error_le_model_plus_two_ptx_eps
    (eSadMath eMinMath eSadPtx eMinPtx bRef deltaModel epsE : Int)
    (hModel : iabs (barrierGap eSadMath eMinMath - bRef) ≤ deltaModel)
    (hSadPtx : iabs (eSadPtx - eSadMath) ≤ epsE)
    (hMinPtx : iabs (eMinPtx - eMinMath) ≤ epsE) :
    iabs (barrierGap eSadPtx eMinPtx - bRef) ≤ deltaModel + 2 * epsE := by
  unfold iabs barrierGap at *
  repeat (first | split at * | omega)

/-- Direct subtract-first PTX barrier kernel bound: when a fused subtract-first PTX
    readout (`mlip_supercell_tree_readout_fp64`) directly certifies `|bPtx - bMath| <= epsBar`,
    end-to-end GPU barrier deviation from `bRef` is bounded by `deltaModel + epsBar`. -/
theorem ptx_fused_barrier_error_le_model_plus_ptx_eps
    (bMath bPtx bRef deltaModel epsBar : Int)
    (hModel : iabs (bMath - bRef) ≤ deltaModel)
    (hPtx : iabs (bPtx - bMath) ≤ epsBar) :
    iabs (bPtx - bRef) ≤ deltaModel + epsBar := by
  unfold iabs at *
  repeat (first | split at * | omega)

/-- Calibrated PTX Mahalanobis / `CALM` threshold shift (`tauSqCal = tauSq + epsD2`):
    whenever compiled PTX squared distance `d2Ptx` approximates exact real `d2Exact`
    within `epsD2` (`|d2Ptx - d2Exact| <= epsD2`), shifting the acceptance threshold to
    `tauSq + epsD2` guarantees zero uncalibrated hardware false refusals on every
    in-distribution frame (`d2Exact <= tauSq -> d2Ptx <= tauSq + epsD2`) while
    refusing every frame beyond `tauSq + 2 * epsD2`. -/
theorem ptx_calibrated_refusal_zero_false_refusal
    (d2Exact d2Ptx tauSq epsD2 : Int)
    (hPtx : iabs (d2Ptx - d2Exact) ≤ epsD2) :
    (d2Exact ≤ tauSq → d2Ptx ≤ tauSq + epsD2) ∧
    (tauSq + 2 * epsD2 < d2Exact → tauSq + epsD2 < d2Ptx) := by
  unfold iabs at *
  repeat (first | split at * | omega)

/-- Symmetric integer coordinate clamp `min(B, max(-B, y))` modeling PTX
    `min.f64(16.0, max.f64(-16.0, y_r))` in `calm_prewhitened_refusal_fp64`. -/
def clampCoordSym (bound y : Int) : Int :=
  if bound < y then bound else if y < -bound then -bound else y

/-- Exact 4-component squared Euclidean norm `y0^2 + y1^2 + y2^2 + y3^2`. -/
def distSq4 (y0 y1 y2 y3 : Int) : Int :=
  y0 * y0 + y1 * y1 + y2 * y2 + y3 * y3

/-- Clamped 4-component squared norm `(clamp B y0)^2 + ... + (clamp B y3)^2`. -/
def clampedDistSq4 (bound y0 y1 y2 y3 : Int) : Int :=
  distSq4 (clampCoordSym bound y0) (clampCoordSym bound y1)
    (clampCoordSym bound y2) (clampCoordSym bound y3)

private theorem sq_nonneg_int (x : Int) : 0 ≤ x * x := by
  by_cases h : 0 ≤ x
  · exact Int.mul_nonneg h h
  · have hn : 0 ≤ -x := by omega
    have hp : 0 ≤ (-x) * (-x) := Int.mul_nonneg hn hn
    have heq : (-x) * (-x) = x * x := by
      rw [Int.neg_mul_neg]
    omega

private theorem sq_gt_bound_sq_of_gt {bound x : Int} (hb : 0 ≤ bound) (hx : bound < x) :
    bound * bound < x * x := by
  have h1 : bound * bound ≤ bound * x := Int.mul_le_mul_of_nonneg_left (by omega) hb
  have h2 : bound * x < x * x := Int.mul_lt_mul_of_pos_right hx (by omega)
  omega

private theorem sq_gt_bound_sq_of_lt_neg {bound x : Int} (hb : 0 ≤ bound) (hx : x < -bound) :
    bound * bound < x * x := by
  have hnx : bound < -x := by omega
  have hsq : bound * bound < (-x) * (-x) := sq_gt_bound_sq_of_gt hb hnx
  rw [Int.neg_mul_neg] at hsq
  exact hsq

/-- Threshold-decision invariance of PTX coordinate clamping (`min(B, max(-B, y_r))`):
    for any threshold `tauSq < B^2` (e.g. `tauSq <= 250 < 16^2 = 256`), clamping each
    whitened coordinate to `[-B, B]` preserves the exact refusal/acceptance predicate
    `clampedDistSq4 B y0 y1 y2 y3 <= tauSq <-> distSq4 y0 y1 y2 y3 <= tauSq`. -/
theorem ptx_clamped_distSq4_le_iff_unclamped
    (bound tauSq y0 y1 y2 y3 : Int)
    (hBound : 0 ≤ bound)
    (hTau : tauSq < bound * bound) :
    clampedDistSq4 bound y0 y1 y2 y3 ≤ tauSq ↔ distSq4 y0 y1 y2 y3 ≤ tauSq := by
  have h0_nn := sq_nonneg_int y0
  have h1_nn := sq_nonneg_int y1
  have h2_nn := sq_nonneg_int y2
  have h3_nn := sq_nonneg_int y3
  have hc0_nn := sq_nonneg_int (clampCoordSym bound y0)
  have hc1_nn := sq_nonneg_int (clampCoordSym bound y1)
  have hc2_nn := sq_nonneg_int (clampCoordSym bound y2)
  have hc3_nn := sq_nonneg_int (clampCoordSym bound y3)
  by_cases h0 : bound < y0 ∨ y0 < -bound
  · have hraw_gt : bound * bound < y0 * y0 := by
      cases h0 with
      | inl h => exact sq_gt_bound_sq_of_gt hBound h
      | inr h => exact sq_gt_bound_sq_of_lt_neg hBound h
    have hcl_eq : clampCoordSym bound y0 * clampCoordSym bound y0 = bound * bound := by
      unfold clampCoordSym
      cases h0 with
      | inl h => simp [h]
      | inr h =>
        have hng : ¬ (bound < y0) := by omega
        simp [hng, h, Int.neg_mul_neg]
    unfold clampedDistSq4 distSq4; omega
  · have hc0_id : clampCoordSym bound y0 = y0 := by
      unfold clampCoordSym; repeat (first | split | omega)
    by_cases h1 : bound < y1 ∨ y1 < -bound
    · have hraw_gt : bound * bound < y1 * y1 := by
        cases h1 with
        | inl h => exact sq_gt_bound_sq_of_gt hBound h
        | inr h => exact sq_gt_bound_sq_of_lt_neg hBound h
      have hcl_eq : clampCoordSym bound y1 * clampCoordSym bound y1 = bound * bound := by
        unfold clampCoordSym
        cases h1 with
        | inl h => simp [h]
        | inr h =>
          have hng : ¬ (bound < y1) := by omega
          simp [hng, h, Int.neg_mul_neg]
      unfold clampedDistSq4 distSq4; omega
    · have hc1_id : clampCoordSym bound y1 = y1 := by
        unfold clampCoordSym; repeat (first | split | omega)
      by_cases h2 : bound < y2 ∨ y2 < -bound
      · have hraw_gt : bound * bound < y2 * y2 := by
          cases h2 with
          | inl h => exact sq_gt_bound_sq_of_gt hBound h
          | inr h => exact sq_gt_bound_sq_of_lt_neg hBound h
        have hcl_eq : clampCoordSym bound y2 * clampCoordSym bound y2 = bound * bound := by
          unfold clampCoordSym
          cases h2 with
          | inl h => simp [h]
          | inr h =>
            have hng : ¬ (bound < y2) := by omega
            simp [hng, h, Int.neg_mul_neg]
        unfold clampedDistSq4 distSq4; omega
      · have hc2_id : clampCoordSym bound y2 = y2 := by
          unfold clampCoordSym; repeat (first | split | omega)
        by_cases h3 : bound < y3 ∨ y3 < -bound
        · have hraw_gt : bound * bound < y3 * y3 := by
            cases h3 with
            | inl h => exact sq_gt_bound_sq_of_gt hBound h
            | inr h => exact sq_gt_bound_sq_of_lt_neg hBound h
          have hcl_eq : clampCoordSym bound y3 * clampCoordSym bound y3 = bound * bound := by
            unfold clampCoordSym
            cases h3 with
            | inl h => simp [h]
            | inr h =>
              have hng : ¬ (bound < y3) := by omega
              simp [hng, h, Int.neg_mul_neg]
          unfold clampedDistSq4 distSq4; omega
        · have hc3_id : clampCoordSym bound y3 = y3 := by
            unfold clampCoordSym; repeat (first | split | omega)
          unfold clampedDistSq4 distSq4
          rw [hc0_id, hc1_id, hc2_id, hc3_id]

/-- Predicated zero-mutation refusal frame invariant (bridging `TensorLean`
    `refused_row_not_written` + `sgrid_frame_and_footprint`):
    when global writes to `(out_d2, out_accept)` execute only under `@!p2` (`d2Ptx <= tauSq`),
    every refused configuration (`tauSq < d2Ptx`) leaves persistent state untouched. -/
def calmRefusalStateStep (stateD2Pre stateAccPre d2Ptx tauSq : Int) : Int × Int :=
  if d2Ptx ≤ tauSq then (d2Ptx, 1) else (stateD2Pre, stateAccPre)

theorem ptx_refusal_zero_mutation_frame
    (stateD2Pre stateAccPre d2Ptx tauSq : Int)
    (hRefuse : tauSq < d2Ptx) :
    calmRefusalStateStep stateD2Pre stateAccPre d2Ptx tauSq = (stateD2Pre, stateAccPre) := by
  unfold calmRefusalStateStep
  have hnot : ¬ (d2Ptx ≤ tauSq) := by omega
  simp [hnot]

/-! ## 6. Phase 1b & Phase 2 TensorLean PTX Conservative-Work, Ternary JEPA Gate-1,
    `TF32x3` Finite-Difference Curvature, and `int64` vs. `int32` Edge-Stride Laws -/

/-- Execution-sound mechanical-work residual bound for conservative force PTX kernels
    (`cubic_spline_conservative_force_fp64`, `sm90_06949bddd6`):
    if exact real energy/force satisfies `|(e1 - e0) + fMath * dr| <= wQuad` (scaled integer
    units where force-times-displacement shares energy scaling), PTX energies satisfy
    `|e0Ptx - e0| <= epsE`, `|e1Ptx - e1| <= epsE`, and PTX force work satisfies
    `|fPtxWork - fMathWork| <= epsFWork`, then GPU step work defect is bounded by
    `wQuad + 2 * epsE + epsFWork`. -/
theorem ptx_conservative_work_defect_bound
    (e0 e1 e0Ptx e1Ptx fMathWork fPtxWork wQuad epsE epsFWork : Int)
    (hExact : iabs ((e1 - e0) + fMathWork) ≤ wQuad)
    (hE0 : iabs (e0Ptx - e0) ≤ epsE)
    (hE1 : iabs (e1Ptx - e1) ≤ epsE)
    (hFWork : iabs (fPtxWork - fMathWork) ≤ epsFWork) :
    iabs ((e1Ptx - e0Ptx) + fPtxWork) ≤ wQuad + 2 * epsE + epsFWork := by
  unfold iabs at *
  repeat (first | split at * | omega)

/-- Regime `M_1` 1.58-bit ternary JEPA Gate-1 predicated refusal state update
    (`jepa_m1_ternary_energy_int64`, `sm90_0a1696d08f`). -/
def jepaTernaryGateStep (stateEnergyPre stateKeepPre energyPtx tauEnergy : Int) : Int × Int :=
  if energyPtx ≤ tauEnergy then (energyPtx, 1) else (stateEnergyPre, stateKeepPre)

/-- Signed 8-bit modular sign-extension (`bfe.s64 %rd, %raw, 0, 8`) modeling narrow
    `int8` residual truncation in `jepa_m1_ternary_buggy_int8_wrap` (`sm90_1358c532cf`). -/
def int8SignedTrunc (x : Int) : Int :=
  let m := x % 256
  if 128 ≤ m then m - 256 else m

/-- Predicated zero-mutation refusal invariant for `jepa_m1_ternary_energy_int64` paired
    with narrow `int8` residual wraparound collapse (`256 -> 0`, `65,536 -> 0 <= tauEnergy`):
    any integer residual that is a nonzero multiple of `256` (`r = 256 * k`) truncates to `0`
    under `int8SignedTrunc`, collapsing its squared OOD contribution `(256 * k)^2` to `0`. -/
theorem ptx_jepa_ternary_zero_mutation_and_int8_wrap
    (stateEnergyPre stateKeepPre energyPtx tauEnergy k : Int)
    (hRefuse : tauEnergy < energyPtx)
    (hTauNonneg : 0 ≤ tauEnergy) :
    jepaTernaryGateStep stateEnergyPre stateKeepPre energyPtx tauEnergy =
      (stateEnergyPre, stateKeepPre) ∧
    int8SignedTrunc (256 * k) = 0 ∧
    jepaTernaryGateStep stateEnergyPre stateKeepPre
      (int8SignedTrunc (256 * k) * int8SignedTrunc (256 * k)) tauEnergy = (0, 1) := by
  have hnot : ¬ (energyPtx ≤ tauEnergy) := by omega
  have hmod : (256 * k) % 256 = 0 := Int.mul_emod_right 256 k
  refine ⟨?_, ?_, ?_⟩
  · unfold jepaTernaryGateStep; simp [hnot]
  · unfold int8SignedTrunc; simp [hmod]
  · unfold jepaTernaryGateStep int8SignedTrunc; simp [hmod, hTauNonneg]

/-- Central-difference Hessian force-numerator error amplification (`tf32x3_multisplit_force_dot4_fp32`
    `sm90_5b82195d7c` vs. `tf32_onepass_trunc_buggy_fp32` `sm90_a09325a5fe`):
    evaluating finite-difference force differences `(fMinusPtx - fPlusPtx)` incurs up to `2 * epsF`
    numerator error (and `(2 * epsF) / (2 * h) = epsF / h` curvature error), explaining the
    `>154x` analytical and `1,032.86x` empirical Hessian precision gain of `TF32x3` over one-pass `TF32`. -/
theorem ptx_hessian_fd_numerator_error_le_two_epsF
    (fPlusMath fMinusMath fPlusPtx fMinusPtx epsF : Int)
    (hPlus : iabs (fPlusPtx - fPlusMath) ≤ epsF)
    (hMinus : iabs (fMinusPtx - fMinusMath) ≤ epsF) :
    iabs ((fMinusPtx - fPlusPtx) - (fMinusMath - fPlusMath)) ≤ 2 * epsF := by
  unfold iabs at *
  repeat (first | split at * | omega)

/-- Signed 32-bit element offset (`shl.b64 32` + `shr.s64 32`, i.e. `(int32)(nAtoms * perAtomFloats)`)
    modeling `jet_hermite_int32_stride_buggy_fp64` (`sm90_7d1164656b`). -/
def int32SignedElemOffset (nAtoms perAtomFloats : Int) : Int :=
  let m := (nAtoms * perAtomFloats) % 4294967296
  if 2147483648 ≤ m then m - 4294967296 else m

/-- Exact safety below `2^31` (`2,147,483,648`) and negative pointer wraparound across
    `[2^31, 2^32)`: whenever `2^31 <= nAtoms * perAtomFloats < 2^32`, signed 32-bit indexing
    produces a strictly negative offset (`int32SignedElemOffset nAtoms perAtomFloats < 0`),
    corrupting global memory pointers unless promoted to 64-bit `int64` strides
    (`jet_hermite_receiver_gather_fp64`, `sm90_86b05edb00`). -/
theorem ptx_int32_stride_wraps_negative_in_2pow31_window
    (nAtoms perAtomFloats : Int)
    (hLo : 2147483648 ≤ nAtoms * perAtomFloats)
    (hHi : nAtoms * perAtomFloats < 4294967296) :
    int32SignedElemOffset nAtoms perAtomFloats < 0 := by
  unfold int32SignedElemOffset
  have hmod : (nAtoms * perAtomFloats) % 4294967296 = nAtoms * perAtomFloats :=
    Int.emod_eq_of_lt (by omega) hHi
  simp [hmod, hLo]
  omega

end Lupine.Shapes
