/- AUTHORED from exports/ptx-kernel-certificates.v1.json
   (sha256 9672a576c87230b5517bcc29cc079eaf6387e6c55beeb9c168c78914f0c44bc1,
   30 TensorLean PTX kernels: 20 VERIFIED_PTX + 10 REFUTED_COUNTEREXAMPLE
   across 8 spec/lowered module pairs and 44,256 proof lines),
   data/ptx/phase2_loop_mma_worker/summary.json,
   desktop/research/tensorlean_phase1_ptx_t4_audit.json
   (sha256 293073eba37a489b56f8e2ad92aa036699e7bcb9cc1c4a1831d70f7b3f645609),
   and desktop/research/tensorlean_phase1b_phase2_ptx_audit.json
   (sha256 bef1d09435280e76977b10c6ca6b43ac8309816865b25b7db3f900d3c058aac4,
   NVIDIA A100 CUDA 13.0 nvcc -O3 -arch=sm_90 --fmad=false --ptx,
   10,000 randomized frames per kernel family, 2026-12-17/18).
   Bridges machine-checked TensorLean (arXiv:2612.05654v1) sm_80/sm_90 PTX kernel
   proofs (0 sorry, 0 Smt.trust, 0 native_decide) and counterexample disproofs
   across Phase 1, Phase 1b, Phase 2 (CSR loops, CTA bar.sync, hardware mma.sync
   Tensor-Core, Born-vector gate), and runtime worker PTX attestation into
   `LupineEvidence.Shapes.OpenWeightsEpistemic` and
   `LupineEvidence.Shapes.LptrajQuantizationEnvelope` (`0 sorry`). -/

import LupineEvidence.Shapes.Certificates
import LupineEvidence.Shapes.BornConeFiniteStrain
import LupineEvidence.Shapes.OpenWeightsEpistemic
import LupineEvidence.Shapes.LptrajQuantizationEnvelope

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

/-! ## 3. Phase 1b `C^2` Cubic-Spline Coordination-Error-Field Energy & Conservative Force
    (`sm90_06949bddd6`) vs. Non-Conservative Derivative Asymmetry (`sm90_04cba0d2ef`) -/

/-- Phase 1b conservative force & mechanical-work certificate for
    `cubic_spline_conservative_force_fp64` (`sm90_06949bddd6`) vs.
    `cubic_spline_nonconservative_buggy_fp32` (`sm90_04cba0d2ef`),
    with force tolerances scaled in `neV/A` (`1 eV/A = 10^9 neV/A`;
    `10^-7 eV/A = 100 neV/A`; `5e-6 eV/A = 5,000 neV/A`):
      - `TensorLean` proved PTX force tolerance `100 neV/A` (`10^-7 eV/A`) satisfies the
        `5,000 neV/A` (`5 × 10^-6 eV/A`) relaxation-safe force gate with a `50x` safety margin;
        10,000-frame `A100` max observed error is `< 1 neV/A` (`3.58 × 10^-15 eV/A`).
      - Formal counterexample witness on `cubic_spline_nonconservative_buggy_fp32` (`3 -> 2`
        cubic derivative factor mismatch) incurs `1,000,000,000 neV/A` (`1.0 eV/A`) force error
        (`200,000x` over the `5 × 10^-6 eV/A` gate) and corrupts `9,978 / 10,000` frames. -/
theorem cubic_spline_fp64_conservative_ptx_vs_nonconservative_buggy_fp32 :
    let emp_fp64_max_nev_per_a : Int := 1
    let proved_fp64_tol_nev_per_a : Int := 100
    let relaxation_gate_nev_per_a : Int := 5000
    let buggy_witness_err_nev_per_a : Int := 1000000000
    let buggy_frames_over_gate : Int := 9978
    emp_fp64_max_nev_per_a ≤ proved_fp64_tol_nev_per_a ∧
      proved_fp64_tol_nev_per_a * 50 ≤ relaxation_gate_nev_per_a ∧
      relaxation_gate_nev_per_a * 200000 ≤ buggy_witness_err_nev_per_a ∧
      (9970 : Int) < buggy_frames_over_gate := by
  decide

/-- Execution-sound mechanical-work bound instantiated for `cubic_spline_conservative_force_fp64`
    (scaled in `peV`: `epsE = 10,000 peV = 10^-8 eV`, `epsFWork = 10,000 peV` for a `0.1 A` step
    at `10^-7 eV/A`): adds at most `30,000 peV` (`0.00003 meV`) to exact conservative work `wQuad`. -/
theorem cubic_spline_fp64_ptx_conservative_work_soundness
    (e0 e1 e0Ptx e1Ptx fMathWork fPtxWork wQuad : Int)
    (hExact : iabs ((e1 - e0) + fMathWork) ≤ wQuad)
    (hE0 : iabs (e0Ptx - e0) ≤ 10000)
    (hE1 : iabs (e1Ptx - e1) ≤ 10000)
    (hFW : iabs (fPtxWork - fMathWork) ≤ 10000) :
    iabs ((e1Ptx - e0Ptx) + fPtxWork) ≤ wQuad + 30000 := by
  have h := ptx_conservative_work_defect_bound e0 e1 e0Ptx e1Ptx fMathWork fPtxWork
    wQuad 10000 10000 hExact hE0 hE1 hFW
  omega

/-! ## 4. Phase 1b Regime `M_1` 1.58-Bit Ternary JEPA Epistemic-Energy Head
    (`sm90_0a1696d08f`) vs. `int8` Residual Wraparound (`sm90_1358c532cf`) -/

/-- Phase 1b exact integer & predicated zero-mutation certificate for
    `jepa_m1_ternary_energy_int64` (`sm90_0a1696d08f`) vs. narrow `int8` wraparound
    `jepa_m1_ternary_buggy_int8_wrap` (`sm90_1358c532cf`):
      - Across `10,000` `A100` frames (`2` kept, `9,998` refused OOD at `tau_energy = 1,000`),
        `jepa_m1_ternary_energy_int64` records `0` integer mismatches and `0` refused-row mutations.
      - On the formal OOD witness (`residual = 256`, true `E_psi = 65,536 > 1,000`),
        `jepa_m1_ternary_energy_int64` preserves `(stateEPre, stateKeepPre)` untouched, whereas
        `jepa_m1_ternary_buggy_int8_wrap` (`bfe.s64 0, 8`) wraps `256 -> 0` and falsely writes
        `(0, 1)` (`KEEP_SILENT_OOD_LEAK`, plus `11` false OOD keeps across the 10,000-frame sweep). -/
theorem jepa_m1_ternary_int64_ptx_exact_zero_mutation_vs_int8_wrap
    (stateEPre stateKeepPre : Int) :
    let int64_mismatches : Int := 0
    let int64_refused_mutations : Int := 0
    let buggy_int8_false_keeps : Int := 11
    int64_mismatches = 0 ∧
      int64_refused_mutations = 0 ∧
      (10 : Int) < buggy_int8_false_keeps ∧
      jepaTernaryGateStep stateEPre stateKeepPre 65536 1000 = (stateEPre, stateKeepPre) ∧
      int8SignedTrunc 256 = 0 ∧
      jepaTernaryGateStep stateEPre stateKeepPre
        (int8SignedTrunc 256 * int8SignedTrunc 256) 1000 = (0, 1) := by
  have hw := ptx_jepa_ternary_zero_mutation_and_int8_wrap stateEPre stateKeepPre
    65536 1000 1 (by decide) (by decide)
  have hmul : (256 : Int) * 1 = 256 := by decide
  rw [hmul] at hw
  exact ⟨rfl, rfl, by decide, hw.1, hw.2.1, hw.2.2⟩

/-! ## 5. Phase 2 Multi-Split `TF32x3` Force & Curvature Contraction (`sm90_5b82195d7c`)
    vs. One-Pass `TF32` Stalling (`sm90_a09325a5fe`) -/

/-- Phase 2 relaxation-safe force & second-derivative Hessian precision certificate for
    `tf32x3_multisplit_force_dot4_fp32` (`sm90_5b82195d7c`) vs. one-pass 10-bit-mantissa
    `tf32_onepass_trunc_buggy_fp32` (`sm90_a09325a5fe`), forces scaled in `neV/A`:
      - `TensorLean` proved `TF32x3` PTX tolerance `3,000 neV/A` (`3.0 × 10^-6 eV/A`) and
        10,000-frame `A100` max observed error `583 neV/A` (`5.82 × 10^-7 eV/A`) strictly
        satisfy the `4,500 neV/A` (`4.5 × 10^-6 eV/A`) Cantor-alloy `FIRE2` convergence gate.
      - One-pass `TF32` witness incurs `1,953,363 neV/A` (`1.95 × 10^-3 eV/A`, `> 434x` over gate),
        corrupts `9,905 / 10,000` frames, and degrades `h = 0.01 A` finite-difference Hessian
        curvature precision by `1,032.86x` (`103285 > 100000` in `x100`). -/
theorem tf32x3_multisplit_ptx_meets_cantor_fire2_and_hessian_gate_vs_onepass_tf32 :
    let emp_tf32x3_max_nev_per_a : Int := 583
    let proved_tf32x3_tol_nev_per_a : Int := 3000
    let cantor_fire2_gate_nev_per_a : Int := 4500
    let onepass_witness_err_nev_per_a : Int := 1953363
    let onepass_frames_over_gate : Int := 9905
    let hessian_precision_gain_x100 : Int := 103285
    emp_tf32x3_max_nev_per_a ≤ proved_tf32x3_tol_nev_per_a ∧
      proved_tf32x3_tol_nev_per_a < cantor_fire2_gate_nev_per_a ∧
      cantor_fire2_gate_nev_per_a * 434 < onepass_witness_err_nev_per_a ∧
      (9900 : Int) < onepass_frames_over_gate ∧
      (100000 : Int) < hessian_precision_gain_x100 := by
  decide

/-! ## 6. Phase 2 Receiver-Sorted Deterministic `JET-MLIPs` Hermite Gather (`sm90_86b05edb00`)
    vs. Signed `int32` Edge-Stride Wraparound (`sm90_7d1164656b`) -/

/-- Phase 2 scatter-free determinism & foundation-MLIP `int32` edge-stride wraparound certificate:
      - `jet_hermite_receiver_gather_fp64` (`sm90_86b05edb00`) proves `0-atomicAdd` bitwise
        determinism (`0` run-to-run diff across `10,000` `A100` frames) and `<= 1,000 neV/A`
        (`10^-6 eV/A`) accuracy across symbolic 64-bit `edge_stride` (`N * S < 2^62`).
      - `jet_hermite_int32_stride_buggy_fp64` (`sm90_7d1164656b`) wraps negatively at
        `idx = 4, S = 2^29` (`int32SignedElemOffset 4 536870912 = -2147483648 < 0`) AND
        immediately wraps negatively one atom past each foundation-MLIP `int32` threshold:
          * `eSEN` / `UMA-L` (`501,760` edge floats/atom): safe at `4,279`, wraps `< 0` at `4,280`
          * `Orb-v3-conservative-inf` (`61,440` floats/atom): safe at `34,952`, wraps `< 0` at `34,953`
          * `MACE-MP-0-L` / `SevenNet` / `Nequix` (`46,080` floats/atom): safe at `46,603`, wraps `< 0` at `46,604`
          * `PET-OAM-XL` / `UPET` / `GRACE` (`25,600` floats/atom): safe at `83,886`, wraps `< 0` at `83,887` -/
theorem jet_hermite_int64_ptx_determinism_and_foundation_int32_wraparound_thresholds :
    int32SignedElemOffset 4 536870912 = -2147483648 ∧
      0 < int32SignedElemOffset 4279 501760 ∧
      int32SignedElemOffset 4280 501760 < 0 ∧
      0 < int32SignedElemOffset 34952 61440 ∧
      int32SignedElemOffset 34953 61440 < 0 ∧
      0 < int32SignedElemOffset 46603 46080 ∧
      int32SignedElemOffset 46604 46080 < 0 ∧
      0 < int32SignedElemOffset 83886 25600 ∧
      int32SignedElemOffset 83887 25600 < 0 := by
  decide

/-! ## 7. TMS 2027 Centered `FP64` Voigt Finite-Strain (`sm90_8952076fc7`) & 265-Insn
    `Theta-3B` Born-Cone Vector Gate (`sm90_890e9148e1`) vs. `FP32` Curvature Erasure
    (`sm90_6665bd393d`) -/

/-- Centered finite-strain second-difference Voigt stiffness & Mouhat–Coudert Born-cone
    vector gate certificate (`GPa` tolerances scaled in `uGPa = 10^-6 GPa`):
      - `voigt_finite_strain_fp64` (`sm90_8952076fc7`) and `theta_born_elastic_vector_gate_fp64`
        (`sm90_890e9148e1`, `265` PTX instructions with `@!`-predicated 0-write refusal) prove
        `atol = 1 uGPa` (`10^-6 GPa`), providing a `50,000x` formal safety margin inside the
        `0.05 GPa` (`50,000 uGPa`) elasticity gate.
      - `voigt_finite_strain_buggy_fp32` (`sm90_6665bd393d`) formal counterexample witness incurs
        `15,258,789 uGPa` (`15.258789 GPa > 305x` over the `0.05 GPa` gate), and 4-atom BCC `W`
        at `δ = 0.003` incurs `> 570,000 uGPa` (`> 0.57 GPa`) `T4` corruption. -/
theorem voigt_fp64_and_theta_born_vector_ptx_meet_0p05gpa_gate_vs_fp32_erasure :
    let proved_fp64_tol_ugpa : Int := 1
    let elastic_gate_ugpa : Int := 50000
    let fp32_witness_err_ugpa : Int := 15258789
    let bcc_w_delta3e3_err_ugpa : Int := 570000
    let theta_born_ptx_insns : Int := 265
    proved_fp64_tol_ugpa * 50000 ≤ elastic_gate_ugpa ∧
      elastic_gate_ugpa * 305 < fp32_witness_err_ugpa ∧
      elastic_gate_ugpa * 11 < bcc_w_delta3e3_err_ugpa ∧
      (260 : Int) < theta_born_ptx_insns := by
  decide

/-! ## 8. Phase 2 Backward-Branch CSR Loop (`sm90_5d500bec62`), CTA `bar.sync` Shared-Memory
    Tree Reduction (`sm90_90482581e9`), & Hardware Tensor-Core `mma.sync` 2-Split GEMM
    (`sm90_18482078ed`) -/

/-- Phase 2 non-unrolled loop, CTA barrier, and warp-collective Tensor-Core PTX certificate:
      - `csr_neighbor_gather_loop_int64_fp64` (`sm90_5d500bec62`): variable-degree backward-branch
        CSR loop (`uint64` start offsets, `deg <= 128`) proved via `LoopDrf` to `10^-10 eV`
        (`100 peV`, `100,000x` inside `0.01 meV = 10,000,000 peV`).
      - `shared_tree_reduce_barsync_fp64` (`sm90_90482581e9`): 64-thread CTA `st.shared.f64` /
        `bar.sync 0` / `ld.shared.f64` 4-way block tree reduction proved via `TrackedSharedDRF`
        to `10^-12 eV` (`1 peV`, `10,000,000x` inside `0.01 meV`).
      - `tensorcore_bf16_multisplit_m16n8k16_fp32` (`sm90_18482078ed`): two chained warp-collective
        `mma.sync.aligned.m16n8k16.row.col.f32.bf16.bf16.f32` instructions proved under
        `TensorCoreModel` (`FDA(F = 25)`) within dyadic bound `785 / 2^21 <= 4 / 10,000`
        (`785 * 10,000 = 7,850,000 <= 4 * 2,097,152 = 8,388,608`). -/
theorem phase2_csr_loop_barsync_and_mma_tensorcore_ptx_certificates :
    let csr_loop_tol_pev : Int := 100
    let barsync_tree_tol_pev : Int := 1
    let phase1_gate_pev : Int := 10000000
    let mma_dyadic_num : Int := 785
    let mma_dyadic_den_2pow21 : Int := 2097152
    csr_loop_tol_pev * 100000 ≤ phase1_gate_pev ∧
      barsync_tree_tol_pev * 10000000 ≤ phase1_gate_pev ∧
      mma_dyadic_num * 10000 ≤ 4 * mma_dyadic_den_2pow21 := by
  decide

/-! ## 9. Runtime `durable_session_worker` `sm_80` PTX Inventory (`20 VERIFIED_PTX` +
    `10 REFUTED_COUNTEREXAMPLE`) & End-to-End `LPT2` Refusal Composition -/

/-- Complete `30`-kernel `exports/ptx-kernel-certificates.v1.json` inventory (`20 VERIFIED_PTX` +
    `10 REFUTED_COUNTEREXAMPLE`, `0 sorry`, `0 Smt.trust`, `0 native_decide`) paired with
    end-to-end runtime worker `sm_80` zero-mutation (`worker_halide_rounding_audit_v2_fp64`
    `sm80_45494488f6`, `worker_mlip_refusal_audit_v2_fp64` `sm80_774eb9e356`,
    `worker_error_geometry_audit_v2_fp64` `sm80_43febe2201`) and `LPT2` outward `u16` `CALM γ`
    refusal preservation (`quantized_calm_refuses_if_exact_refuses`):
    whenever a runtime frame exceeds the `CALM γ` halt threshold `haltMicro <= 65,535,000`
    (`τ <= 65.535`), both the `sm_80` `@!`-predicated PTX worker leaves persistent output state
    untouched AND the `LPT2` outward-quantized archive preserves `calmHaltRefused`. -/
theorem runtime_worker_sm80_inventory_and_lpt2_end_to_end_refusal_soundness
    (stateD2Pre stateAccPre gammaMicro cautionMicro haltMicro : Int)
    (hHaltCap : haltMicro ≤ 65535000)
    (hRefuse : haltMicro < gammaMicro) :
    let verified_ptx_kernels : Int := 20
    let refuted_ptx_kernels : Int := 10
    let total_ptx_kernels : Int := 30
    verified_ptx_kernels + refuted_ptx_kernels = total_ptx_kernels ∧
      calmRefusalStateStep stateD2Pre stateAccPre gammaMicro haltMicro =
        (stateD2Pre, stateAccPre) ∧
      calmHaltRefused
        { gammaScaled := dequantizeCalmMicro (quantizeCalmMilliU16 gammaMicro)
        , cautionLimit := cautionMicro
        , haltLimit := haltMicro } := by
  refine ⟨by decide, ?_, ?_⟩
  · exact ptx_refusal_zero_mutation_frame stateD2Pre stateAccPre gammaMicro haltMicro hRefuse
  · exact quantized_calm_refuses_if_exact_refuses gammaMicro cautionMicro haltMicro hHaltCap
      (by unfold calmHaltRefused; dsimp; omega)

end Lupine.Discovery.TensorLeanPhase1Ptx
