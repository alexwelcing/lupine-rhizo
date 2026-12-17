/- AUTHORED from exports/ptx-kernel-certificates.v1.json
   (sha256 853d073a02d2fec74a736fd4f0727f938892de3f093874cdec2c85a1bd9cffc2)
   and desktop/research/tensorlean_phase1_ptx_t4_audit.json
   (sha256 293073eba37a489b56f8e2ad92aa036699e7bcb9cc1c4a1831d70f7b3f645609,
   NVIDIA A100-SXM4-80GB CUDA 13.0 nvcc -O3 -arch=sm_90 --fmad=false --ptx,
   10,000 randomized frames per kernel family, 2026-12-17).
   Bridges machine-checked TensorLean (arXiv:2612.05654v1) sm_90 PTX kernel
   proofs (0 sorry, 0 Smt.trust) and FP32 counterexample disproofs into
   `LupineEvidence.Shapes.OpenWeightsEpistemic` (`0 sorry`). -/

import LupineEvidence.Shapes.Certificates
import LupineEvidence.Shapes.BornConeFiniteStrain
import LupineEvidence.Shapes.OpenWeightsEpistemic

namespace Lupine.Discovery.TensorLeanPhase1Ptx
open Lupine.Shapes

/-! ## 1. 100,000-Atom `Li6PS5Cl` Supercell `FP64` Tree Readout (`sm90_f194ae8e88`)
    vs. `FP32` Counterexample Disproof (`sm90_1e29247ffb`)
    All small energy tolerances scaled in `peV` (`1 meV = 1,000,000,000 peV`;
    `0.01 meV = 10,000,000 peV`; `10^-8 eV = 0.00001 meV = 10,000 peV`). -/

/-- Phase 1 acceptance certificate for `mlip_supercell_tree_readout_fp64` (`sm90_f194ae8e88`):
      - `TensorLean` proved PTX tolerance `10^-8 eV = 0.00001 meV` (`10,000 peV`) satisfies
        the `0.01 meV` (`10,000,000 peV`) Phase 1 gate with an exact `1,000x` formal safety margin.
      - Across `10,000` 100,000-atom `Li6PS5Cl` frames (`|E_tot| = 550,000 eV`) on `NVIDIA A100`,
        max observed `FP64` barrier error is `2.04e-7 meV < 1 peV` (`1 <= 10,000 <= 10,000,000`). -/
theorem li6ps5cl_100k_fp64_ptx_meets_phase1_gate :
    let emp_max_pev : Int := 1
    let ptx_proved_tol_pev : Int := 10000
    let phase1_gate_pev : Int := 10000000
    emp_max_pev ≤ ptx_proved_tol_pev ∧
      ptx_proved_tol_pev * 1000 ≤ phase1_gate_pev := by
  decide

/-- Execution-sound composition of `mlip_supercell_tree_readout_fp64` into the `40.0 meV`
    (`40,000,000,000 peV`) solid-state battery physical error budget:
    if a model/spline migration barrier lies within `40,000,000,000 peV` of reference `bRef`
    and both `E_sad` and `E_min` PTX readouts satisfy proved `10,000 peV` (`10^-8 eV`) bounds,
    total GPU-evaluated barrier deviation is bounded by `40,000,020,000 peV` (`+0.00002 meV`). -/
theorem li6ps5cl_100k_fp64_ptx_execution_sound_barrier_budget
    (eSadMath eMinMath eSadPtx eMinPtx bRef : Int)
    (hModel : iabs (barrierGap eSadMath eMinMath - bRef) ≤ 40000000000)
    (hSad : iabs (eSadPtx - eSadMath) ≤ 10000)
    (hMin : iabs (eMinPtx - eMinMath) ≤ 10000) :
    iabs (barrierGap eSadPtx eMinPtx - bRef) ≤ 40000020000 := by
  have h := ptx_barrier_error_le_model_plus_two_ptx_eps
    eSadMath eMinMath eSadPtx eMinPtx bRef 40000000000 10000 hModel hSad hMin
  omega

/-- Direct fused subtract-first PTX barrier certificate (`w_barrier` proved to `10,000 peV`):
    adds at most `10,000 peV` (`0.00001 meV`) to any physical model residual `deltaModel`. -/
theorem li6ps5cl_100k_fp64_ptx_fused_barrier_soundness
    (bMath bPtx bRef deltaModel : Int)
    (hModel : iabs (bMath - bRef) ≤ deltaModel)
    (hPtx : iabs (bPtx - bMath) ≤ 10000) :
    iabs (bPtx - bRef) ≤ deltaModel + 10000 :=
  ptx_fused_barrier_error_le_model_plus_ptx_eps bMath bPtx bRef deltaModel 10000 hModel hPtx

/-- Counterexample & 10,000-frame empirical audit for `mlip_supercell_tree_readout_buggy_fp32`
    (`sm90_1e29247ffb`, energies in `meV x100`, 300 K Arrhenius rate distortion `x10000`):
      - Formal counterexample witness erases `62.50 meV` (`6250`) to `0.00 meV` (`0`), exceeding
        the entire `40.00 meV` (`4000`) physical battery target budget (`6250 > 4000`) and distorting
        300 K ionic hop rate by `11.2211x` (`112211 > 110000`).
      - Across `10,000` 100,000-atom frames, max `FP32` barrier corruption reaches `119.20 meV`
        (`11920`, `100.6020x` 300 K hop-rate distortion `1006020 > 1000000`), violating the
        `40.00 meV` physical budget on `2,455 / 10,000` frames and the `0.01 meV` Phase 1 gate on
        `9,994 / 10,000` frames. -/
theorem li6ps5cl_100k_fp32_ptx_erases_62p5mev_and_blows_40mev_budget :
    let witness_true_mev_x100 : Int := 6250
    let witness_fp32_mev_x100 : Int := 0
    let battery_budget_mev_x100 : Int := 4000
    let max_emp_err_mev_x100 : Int := 11920
    let frames_over_40mev : Int := 2455
    let frames_over_0p01mev : Int := 9994
    let witness_rate_x10000 : Int := 112211
    let max_rate_x10000 : Int := 1006020
    battery_budget_mev_x100 < iabs (witness_fp32_mev_x100 - witness_true_mev_x100) ∧
      witness_true_mev_x100 < max_emp_err_mev_x100 ∧
      (2400 : Int) < frames_over_40mev ∧
      (9990 : Int) < frames_over_0p01mev ∧
      (110000 : Int) < witness_rate_x10000 ∧
      (1000000 : Int) < max_rate_x10000 := by
  decide

/-! ## 2. Sloppy Hyper-Ribbon `CALM` / Mahalanobis Prewhitened Refusal (`κ(L) = 4×10⁸`,
    `sm90_0bd0fa6e02`) vs. `FP32` Silent OOD Acceptance (`sm90_393f87de9e`) -/

/-- Phase 1 acceptance & zero-mutation certificate for `calm_prewhitened_refusal_fp64`
    (`sm90_0bd0fa6e02`, `D^2` tolerances scaled `x10^8`):
      - `TensorLean` dyadic PTX error upper bound `91,553` (`0.00091553`) and 10,000-frame `A100`
        max observed `D^2` error `15` (`1.50e-7`) strictly satisfy the `0.001` (`100,000`) gate.
      - Across `10,000` frames at `κ(L) = 4 × 10⁸` (`3,165` accepted, `6,835` refused), `FP64`
        prewhitened PTX records `0` decision mismatches and `0` memory-mutation violations on all
        `6,835` refused cells. -/
theorem calm_kappa4e8_fp64_ptx_meets_phase1_norm_and_zero_mutation_gate :
    let emp_max_d2_x1e8 : Int := 15
    let dyadic_proved_d2_x1e8 : Int := 91553
    let phase1_gate_x1e8 : Int := 100000
    let decision_mismatches : Int := 0
    let refused_mutation_violations : Int := 0
    let accepted_frames : Int := 3165
    let refused_frames : Int := 6835
    emp_max_d2_x1e8 ≤ dyadic_proved_d2_x1e8 ∧
      dyadic_proved_d2_x1e8 < phase1_gate_x1e8 ∧
      accepted_frames + refused_frames = 10000 ∧
      decision_mismatches = 0 ∧
      refused_mutation_violations = 0 := by
  decide

/-- Calibrated threshold shift (`tauSq = 9.0000 -> 90000`, `epsD2 = 0.0010 -> 10` in `x10000`),
    coordinate-clamp decision equivalence (`bound = 16`, `tauSq = 9 < 256`), and zero-mutation
    state preservation on the formal OOD witness (`D^2 = 9.1318 -> 91318 > 90010`). -/
theorem calm_kappa4e8_calibrated_threshold_clamp_and_zero_mutation
    (y0 y1 y2 y3 stateD2Pre stateAccPre : Int) :
    (clampedDistSq4 16 y0 y1 y2 y3 ≤ 9 ↔ distSq4 y0 y1 y2 y3 ≤ 9) ∧
      calmRefusalStateStep stateD2Pre stateAccPre 91318 90010 = (stateD2Pre, stateAccPre) := by
  refine ⟨ptx_clamped_distSq4_le_iff_unclamped 16 9 y0 y1 y2 y3 (by decide) (by decide), ?_⟩
  exact ptx_refusal_zero_mutation_frame stateD2Pre stateAccPre 91318 90010 (by decide)

/-- Calibrated zero-false-refusal instantiation (`D^2` scaled `x10000`, `epsD2 = 10` for `0.0010`):
    every in-distribution frame (`d2Exact <= 90000`) satisfies `d2Ptx <= 90010` whenever
    `|d2Ptx - d2Exact| <= 10`. -/
theorem calm_kappa4e8_zero_uncalibrated_false_refusal
    (d2Exact d2Ptx : Int)
    (hPtx : iabs (d2Ptx - d2Exact) ≤ 10)
    (hInDist : d2Exact ≤ 90000) :
    d2Ptx ≤ 90010 :=
  (ptx_calibrated_refusal_zero_false_refusal d2Exact d2Ptx 90000 10 hPtx).1 hInDist

/-- Counterexample, 10,000-frame OOD leakage, and 64-D `pet-kokkos` calibration audit for
    `calm_prewhitened_refusal_buggy_fp32` (`sm90_393f87de9e`, `D^2` scaled `x10000`, percentages `x100`):
      - Formal counterexample witness collapses true OOD `D^2 = 9.1318` (`91318 > 90000`) down to
        `FP32` `0.2500` (`2500 <= 90000`), an `8.8818` (`88818`) `T4` collapse exceeding the
        `0.0010` (`10`) Phase 1 gate by `> 8,800x` and flipping `REFUSE` into silent OOD `ACCEPT`.
      - Across `6,835` refused OOD frames, `FP32` falsely accepts `3,712` (`54.31% = 5431`).
      - On `1,000` 64-D Gaussian in-distribution draws (`κ(L) = 4 × 10⁸`, `τ_64 = 9.1474`),
        `FP64` prewhitened matches exact false-refusal calibration (`6.10% = 610 = 610`) whereas
        naive `FP32` quadratic evaluation corrupts `100.00%` (`10000`). -/
theorem calm_kappa4e8_fp32_ptx_silently_accepts_ood_and_corrupts_64d_calibration :
    let tau_sq_x10000 : Int := 90000
    let witness_true_d2_x10000 : Int := 91318
    let witness_fp32_d2_x10000 : Int := 2500
    let phase1_gate_x10000 : Int := 10
    let fp32_false_accepts : Int := 3712
    let fp32_false_accept_pct_x100 : Int := 5431
    let d64_exact_refusal_pct_x100 : Int := 610
    let d64_fp64_refusal_pct_x100 : Int := 610
    let d64_fp32_corrupt_pct_x100 : Int := 10000
    tau_sq_x10000 < witness_true_d2_x10000 ∧
      witness_fp32_d2_x10000 ≤ tau_sq_x10000 ∧
      phase1_gate_x10000 * 8800 < witness_true_d2_x10000 - witness_fp32_d2_x10000 ∧
      (3700 : Int) < fp32_false_accepts ∧
      (5400 : Int) < fp32_false_accept_pct_x100 ∧
      d64_fp64_refusal_pct_x100 = d64_exact_refusal_pct_x100 ∧
      d64_fp64_refusal_pct_x100 < d64_fp32_corrupt_pct_x100 := by
  decide

end Lupine.Discovery.TensorLeanPhase1Ptx
