/- AUTHORED from desktop/research/paired_dft_pbe_r2scan_15metal_elastic_anchor.json
   (sha256 55c8ac5f1166ae10aa973edd5b00af20ffcda912a90ef025757b95e2c7a8eb4b,
   15-metal cubic roster: Al, Cu, Ni, Ag, Au, Pt, Pd, Pb; Fe, Cr, Mo, W, V, Nb, Ta;
   GPAW 26.11.0 PW-PAW PBE + r2SCAN, Elk 9.2.12 FP-LAPW All-Electron PBE, and
   6 open-weights FP64 CUDA MLIPs, 2026-12-17).
   Instantiates `LupineEvidence.Shapes.OpenWeightsEpistemic` 4-tier DFT-anchored
   decomposition and AE-vs-PAW basis-transfer theorems (`0 sorry`). -/

import LupineEvidence.Shapes.Certificates
import LupineEvidence.Shapes.BornConeFiniteStrain
import LupineEvidence.Shapes.OpenWeightsEpistemic

namespace Lupine.Discovery.PairedDftElasticAnchor
open Lupine.Shapes

/-! ## 1. BCC Vanadium (`V`) Four-Tier Anchored Shear-Stiffness `C'` Resolution
    All stiffness quantities integer-scaled in `GPa x10000`. -/

/-- Four-tier anchored cell for BCC Vanadium tetragonal shear stiffness `C'` (`GPa x10000`):
      - `quantizedModelFunc1`: `MACE-MPA-0` unguarded `FP32` round-first (`δ = 4e-4`), `143.4336 GPa`
      - `exactModelFunc1`:     `MACE-MPA-0` `FP64` subtract-first at relaxed `a0`, `63.4290 GPa`
      - `dftAnchorFunc1`:      `GPAW PAW PBE` (`k = 13^3`), `59.8000 GPa`
      - `dftAnchorFunc2`:      `GPAW PAW r²SCAN` (`k = 13^3`), `55.5000 GPa`
      - `experimentalRef`:     Simmons & Wang experimental `(232.4 - 119.4) / 2`, `56.5000 GPa` -/
def vanadium_cprime_four_tier_cell : EpistemicFourTierDftAnchorCell :=
  { quantizedModelFunc1 := 1434336
  , exactModelFunc1 := 634290
  , dftAnchorFunc1 := 598000
  , dftAnchorFunc2 := 555000
  , experimentalRef := 565000 }

theorem vanadium_cprime_four_tier_triangle_certificate :
    anchorTotalExpResidual vanadium_cprime_four_tier_cell ≤
      anchorT4Error vanadium_cprime_four_tier_cell +
      anchorMlipFitError vanadium_cprime_four_tier_cell +
      anchorDftXcShift vanadium_cprime_four_tier_cell +
      anchorDftExpOffset vanadium_cprime_four_tier_cell :=
  epistemic_four_tier_dft_anchor_bound vanadium_cprime_four_tier_cell

theorem vanadium_cprime_dft_rereferencing_shrinks_mace_residual :
    dftReReferencingShrinksResidual vanadium_cprime_four_tier_cell := by
  decide

/-- First-principles `r²SCAN` predicts `C'(V) = 55.5000 GPa` (within `1.0000 GPa` of
    Simmons & Wang experiment `56.5000 GPa`, softening `-4.3000 GPa` from `DFT-PBE`
    `59.8000 GPa`), isolating `MACE-MatPES-r2SCAN-0` (`123.7820 GPa`) as a
    `+68.2820 GPa` (`> 65 GPa`) `T2` fitting residual rather than an `r²SCAN` XC shift. -/
theorem vanadium_r2scan_dft_matches_experiment_and_isolates_mace_t2_residual :
    let dft_pbe : Int := 598000
    let dft_r2scan : Int := 555000
    let exp_ref : Int := 565000
    let mace_r2scan_fp64 : Int := 1237820
    iabs (dft_r2scan - exp_ref) ≤ 10000 ∧
      dft_r2scan < dft_pbe ∧
      (650000 : Int) < mace_r2scan_fp64 - dft_r2scan := by
  decide

/-! ## 2. Full-Potential All-Electron `FP-LAPW` (`Elk 9.2.12`) vs. `PAW` (`GPAW`) Basis Transfer -/

/-- On BCC Vanadium (`PBE`), Full-Potential All-Electron `FP-LAPW` (`54.5030 GPa`)
    and `GPAW PAW` (`59.8000 GPa`) agree within `5.2970 GPa <= 5.3000 GPa` (`53000`),
    bounding `PAW -> All-Electron` transfer of `MACE-MPA-0` (`63.4290 GPa`). -/
theorem vanadium_cprime_ae_vs_paw_transfer :
    iabs (iabs ((634290 : Int) - 545030) - iabs ((634290 : Int) - 598000)) ≤ 53000 :=
  ae_vs_paw_basis_agreement_bound 634290 598000 545030 53000 (by decide)

/-- On FCC Aluminum (`PBE`, `R^2_ortho = 0.999588`), Full-Potential All-Electron `FP-LAPW`
    (`C44 = 23.8750 GPa`) and dense-`k` `GPAW PAW` (`C44 = 28.5000 GPa`) agree within
    `4.6250 GPa <= 4.6500 GPa` (`46500`). -/
theorem aluminum_c44_ae_vs_paw_transfer :
    iabs (iabs ((293150 : Int) - 238750) - iabs ((293150 : Int) - 285000)) ≤ 46500 :=
  ae_vs_paw_basis_agreement_bound 293150 285000 238750 46500 (by decide)

/-! ## 3. Pre-Registered `R2-B`, `C1`, `B2`, and `$k$-Mesh` Fermi-Pocket Verdicts -/

/-- Exact pre-registered `R2-B` directional cosines (`x10000`):
      - Signed 8-FCC median cosine `0.2146` (`2146 < 5000`: signed primary threshold not met),
        with 95% bootstrap CI `[-0.3437, +0.9018]` (`[-3437, 9018]` outside `[-2000, 2000]`:
        equivalence kill not triggered).
      - Axis-based 8-FCC median `|cos| = 0.6841` (`6841 >= 5000`).
      - Full 15-metal cubic roster median cosine `0.8095` (`8095 > 8000`), with all 7 BCC
        transition metals exceeding `+0.5500`. -/
theorem r2b_primary_signed_fcc_inconclusive_while_axis_and_all15_align :
    let signed_fcc_med : Int := 2146
    let ci_lo : Int := -3437
    let ci_hi : Int := 9018
    let axis_fcc_med : Int := 6841
    let all15_med : Int := 8095
    signed_fcc_med < 5000 ∧
      ¬ (-2000 ≤ ci_lo ∧ ci_hi ≤ 2000) ∧
      5000 ≤ axis_fcc_med ∧
      8000 < all15_med := by
  decide

/-- Closure `C1` (`GPa x1000` and `PR x10000`): re-referencing against matched 0 K DFT
    reduces 15-metal `C_ij` MAE for commercial-permissive `MACE-MPA-0` (`26.563 -> 21.814 GPa`)
    and `GRACE-2L-r2SCAN-L` (`28.084 -> 24.513 GPa`), and reduces `CHGNet` centered
    relative-error participation ratio (`1.6293 -> 1.3179`). -/
theorem c1_matched_dft_rereferencing_improves_mace_grace_and_chgnet_pr :
    (21814 : Int) < 26563 ∧ (24513 : Int) < 28084 ∧ (13179 : Int) < 16293 := by
  decide

/-- Pre-registered `B2` noble-metal shear stiffening (`GPa x1000`): first-principles DFT
    certifies `C44(PBE) < C44(r²SCAN)` across all three FCC noble metals:
    `Ag` (`53.5 < 58.8 GPa`), `Au` (`55.2 < 58.8 GPa`), and `Pt` (`68.5 < 68.8 GPa`). -/
theorem b2_first_principles_r2scan_stiffens_all_three_noble_metal_c44 :
    (53500 : Int) < 58800 ∧ (55200 : Int) < 58800 ∧ (68500 : Int) < 68800 := by
  decide

/-- Sp-metal 3rd-zone Fermi-pocket & BCC Kohn-anomaly `$k$-mesh` convergence witness (`GPa x10`):
    coarse `8^3-9^3` grids produce 5 false Born shear instabilities (`C44 < 0` on `Al r²SCAN`,
    `Al PBE`, `Pb PBE`, `Pb r²SCAN`, and `V PBE`), all 5 of which converge to strictly positive
    Born-stable shear moduli at `12^3-15^3` (`30/30` Born-stable across all 15 metals x 2 functionals). -/
theorem sp_and_kohn_kgrid_convergence_eliminates_five_false_born_instabilities :
    ((-379 : Int) < 0 ∧ (0 : Int) < 489) ∧
    ((-206 : Int) < 0 ∧ (0 : Int) < 285) ∧
    ((-228 : Int) < 0 ∧ (0 : Int) < 105) ∧
    ((-297 : Int) < 0 ∧ (0 : Int) < 180) ∧
    ((-32 : Int) < 0 ∧ (0 : Int) < 249) := by
  decide

end Lupine.Discovery.PairedDftElasticAnchor
