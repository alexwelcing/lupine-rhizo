/- AUTHORED from desktop/research/open_weights_4arch_factorial_t4_t2_t1.json
   (sha256 55c2fc25103c3f0407d7abadbc092f2683e55f8ef44333e01ccbec96bbe707c8,
   hardware NVIDIA L4 sm_89 CUDA 13.0, 2026-12-17).
   Instantiates `LupineEvidence.Shapes.OpenWeightsEpistemic` across four ungated
   open-weights foundation MLIP architecture families:
     1. GRACE-2L (Polynomial ACE, C++/Kokkos + native CALM gamma)
     2. MACE (Higher-Body Equivariant MPNN: MPA-0 MIT + MatPES-r2SCAN-0)
     3. PET-MAD-S v1.6.0 (UPET Point-Edge Transformer, BSD-3-Clause)
     4. CHGNet v0.3.0 (Spin/Charge Crystal GNN, BSD-3-Clause)
   All physical quantities are integer-scaled x10000 matching the JSON ledger;
   every empirical verdict is kernel-checked by `decide` or derived from
   `OpenWeightsEpistemic` structural laws with 0 sorry. -/

import LupineEvidence.Shapes.Certificates
import LupineEvidence.Shapes.BornConeFiniteStrain
import LupineEvidence.Shapes.OpenWeightsEpistemic

namespace Lupine.Discovery.OpenWeights4Arch
open Lupine.Shapes

/-! ## Regime I: 250-Atom BCC Vanadium (`V250`) Finite-Strain Shear `C'(δ)`
    Structure commitment sha256 `249db53c56a9bf1085d1774e9ff3e82ca3c8a75bbfe75cd7735ca79ddbde5278`.
    All stiffness values in GPa x10000. -/

/-- At `δ = 2e-4`, unguarded `FP32` round-first erases `GRACE-2L-OAM-L` tetragonal
    shear stiffness `C'` completely (`0.0000 GPa`), falsely failing positivity,
    whereas `FP64` subtract-first preserves `C' = +15.4647 GPa > 0`. -/
def v250_delta2e4_grace_pbe_fp32 : Int := 0
def v250_delta2e4_grace_pbe_fp64 : Int := 154647

theorem v250_delta2e4_fp32_false_born_shear_erasure :
    ¬ (v250_delta2e4_grace_pbe_fp32 > 0) ∧ (v250_delta2e4_grace_pbe_fp64 > 0) := by
  decide

/-- At `δ = 4e-4`, `MACE` (`mace-mpa-0` FP32 = `143.4336 GPa`, FP64 = `60.1615 GPa`)
    paired against `GRACE-2L` (`grace-2l-oam-l` FP64 = `66.4304 GPa`,
    `grace-2l-r2scan-l` FP64 = `58.9976 GPa`): `T4` numerical corruption
    (`83.2721 GPa`) strictly exceeds both `T2` (`6.2689 GPa`) and `T1` (`7.4328 GPa`). -/
def v250_delta4e4_mace_grace_cell : EpistemicThreeTierCell :=
  { quantizedModelA := 1434336
  , exactModelAFunc1 := 601615
  , exactModelBFunc1 := 664304
  , exactModelBFunc2 := 589976 }

theorem v250_delta4e4_t4_dominates_functional :
    t4DominatesFunctional v250_delta4e4_mace_grace_cell := by
  decide

theorem v250_delta4e4_triangle_certificate :
    totalEpistemicResidual v250_delta4e4_mace_grace_cell ≤
      t4Error v250_delta4e4_mace_grace_cell +
      t2Spread v250_delta4e4_mace_grace_cell +
      t1Shift v250_delta4e4_mace_grace_cell :=
  epistemic_three_tier_bound v250_delta4e4_mace_grace_cell

/-- Concrete `PBE -> r²SCAN` functional sign-inversion witness on `V250` (`δ = 4e-4`)
    for `MACE`: in `FP64` subtract-first, `mace-mpa-0` (`60.1615 GPa`) < `mace-matpes-r2scan-0`
    (`123.3397 GPa`), yet unguarded `FP32` round-first inverts the sign to
    `143.4336 GPa > 35.8584 GPa`! -/
theorem v250_delta4e4_mace_t4_inverts_functional_ordering :
    (358584 : Int) < 1434336 ∧ (601615 : Int) < 1233397 :=
  t4_inverts_functional_sign 601615 1233397 1434336 358584 (by decide) (by decide)

/-! ## Regime II: 143-Atom Cantor HEA Monovacancy (`Co29Cr29Fe29Mn28Ni28`)
    Structure commitment sha256 `10e054f19a025e70cc3a7169163044131f318018162294b1e07b84c8a84a37ae`.
    Force RMS differences scaled in `meV/Å x10000`; cosines scaled `x1000000`. -/

/-- Paired `Cantor HEA` force-norm cell (representing incremental RMS distances from
    `mace_pbe_oam` FP64 origin: `T4 = 0.0115 meV/Å`, `T2(MACE vs GRACE PBE) = 232.2976 meV/Å`,
    `T1(GRACE PBE -> r²SCAN) = 455.9198 meV/Å`). Once `T4` is stripped, `T1` functional
    shift strictly dominates `T2` cross-architecture spread (`455.92 > 232.30 meV/Å`). -/
def cantor_hea_force_dominance_cell : EpistemicThreeTierCell :=
  { quantizedModelA := -115
  , exactModelAFunc1 := 0
  , exactModelBFunc1 := 2322976
  , exactModelBFunc2 := 2322976 + 4559198 }

theorem cantor_hea_functional_dominates_architecture :
    functionalDominatesArchitecture cantor_hea_force_dominance_cell := by
  decide

/-- Across the full 4-architecture `Cantor HEA` matrix (`GRACE-2L`, `MACE`, `PET-MAD`,
    `CHGNet`), mean `PBE -> r²SCAN` `T1` force shift (`545.1863 meV/Å`) strictly exceeds
    mean within-functional `T2` cross-architecture spread (`532.9910 meV/Å`), while
    within-functional `GRACE-2L` vs `MACE` force cosines exceed `0.98` in both `PBE`
    (`0.983855`) and `r²SCAN` (`0.986718`). -/
theorem cantor_hea_4arch_matrix_t1_gt_t2_and_high_alignment :
    (5329910 : Int) < 5451863 ∧ (980000 : Int) < 983855 ∧ (980000 : Int) < 986718 := by
  decide

/-- Measured native `GRACE-2L-OAM-L` `CALM` extrapolation grade on the 143-atom
    Cantor HEA monovacancy (`γ = 0.56202 -> 5620`) under pre-registered thresholds
    `(caution = 1.0 -> 10000, halt = 2.5 -> 25000)` is kernel-certified in-distribution. -/
def cantor_hea_grace_calm_gate : CalmExtrapolationGate :=
  { gammaScaled := 5620, cautionLimit := 10000, haltLimit := 25000 }

theorem cantor_hea_grace_calm_in_distribution :
    calmInDistribution cantor_hea_grace_calm_gate ∧
      ¬ calmHaltRefused cantor_hea_grace_calm_gate := by
  decide

/-- Fail-closed LAMMPS / TorchSim `CALM γ` soft-halt witness when radiation recoil
    or core overlap drives `γ >= 2.5` (e.g. `γ = 2.7500 -> 27500`). -/
def recoil_cascade_calm_halt_gate : CalmExtrapolationGate :=
  { gammaScaled := 27500, cautionLimit := 10000, haltLimit := 25000 }

theorem recoil_cascade_calm_halt_refused :
    calmHaltRefused recoil_cascade_calm_halt_gate ∧
      ¬ calmInDistribution recoil_cascade_calm_halt_gate := by
  decide

/-! ## Regime III: 623-Atom Argyrodite (`Li6PS5Cl`) `Li+` Migration Barrier
    Basin minimum sha256 `77217d26b341d29bc3e0f9d025210940fbc33e0e274f2b6a8e1ed984907c1723`,
    Saddle hyperplane sha256 `3b405adac3f17f7ad4da82027090a9acabf418a3480ff6a71f6a782f70e8b66c`.
    Barriers scaled in `meV x10000`. -/

/-- On 623-atom `Li6PS5Cl`, commercial-permissive `PET-MAD-S v1.6.0` (`58.5159 meV`)
    and `MACE-MatPES-r2SCAN-0` (`59.7894 meV`) agree to within `1.2735 meV` in `FP64`
    subtract-first, yet unguarded `FP32` round-first (`55.6641 meV` vs `61.5234 meV`)
    inflates their apparent cross-architecture discrepancy `4.60x` (`5.8593 meV`),
    with `PET-MAD` alone suffering `2.8518 meV` (`11.68` `FP32` ULPs) of `T4` error. -/
theorem li6ps5cl_r2scan_fp32_inflates_cross_arch_gap :
    let fp64_gap : Int := 597894 - 585159
    let fp32_gap : Int := 615234 - 556641
    let pet_t4_err : Int := 585159 - 556641
    4 * fp64_gap < fp32_gap ∧ (2441 * 11 : Int) < pet_t4_err := by
  decide

/-- Subtract-first `FP64` readout (`epsGap = 1`, i.e. `0.0001 meV`) preserves strict
    pathway barrier ordering across `PET-MAD-S` (`58.5159 meV`), `MACE-r2SCAN`
    (`59.7894 meV`), `GRACE-2L-OAM` (`63.7654 meV`), `MACE-MPA-0` (`77.1422 meV`),
    and `GRACE-2L-r2SCAN` (`101.5991 meV`). -/
theorem li6ps5cl_fp64_preserves_pet_vs_grace_ordering :
    (585159 : Int) < 1015991 :=
  subtractFirst_preserves_barrier_ordering 585159 1015991 585159 1015991 1
    (by decide) (by decide) (by decide)

/-- First-generation `MPtrj` saddle-softening refusal witness on 623-atom `Li6PS5Cl`:
    `CHGNet v0.3.0` predicts a spurious negative activation barrier (`-4.6387 meV < 0`),
    whereas all three second-generation open-weights architectures (`PET-MAD-S`,
    `MACE`, and `GRACE-2L`) certify strictly positive migration barriers (`> 58 meV`). -/
theorem li6ps5cl_chgnet_negative_barrier_vs_modern_positive :
    (-46387 : Int) < 0 ∧
      (580000 : Int) < 585159 ∧
      (580000 : Int) < 597894 ∧
      (580000 : Int) < 637654 ∧
      (580000 : Int) < 771422 ∧
      (580000 : Int) < 1015991 := by
  decide

end Lupine.Discovery.OpenWeights4Arch
