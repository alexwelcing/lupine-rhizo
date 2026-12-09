# Protocol amendment 001 — Track A numerics (recorded before any production anchor result)

Date: 2026-12-08. Campaign manifest: `campaigns/v1/tms2027-error-geometry-v2.campaign-manifest.v1.json`
(file sha256 `c392005e…7d`). This amendment changes **how** the all-electron anchor is computed, not what is
compared or the pass/kill thresholds. No production (17-metal) Track A result existed when it was written; the only
numbers seen were calibration runs on Al and Cu, which are diagnostic and are not used as anchors.

## Changes

1. **Deformation set.** The `iso / volconst / monoclinic-shear` set is replaced by a set in which all three
   shear-type modes conserve volume, so leftover pressure at the fitted lattice constant cannot leak into the shear
   curvatures:
   - `iso`   F = (1+e) I                                    → E''/V0 = 9K
   - `ortho` F = diag(e^e, e^-e, 1)                         → E''/V0 = 2(C11−C12)
   - `trig`  F = e^(−e/2)(I−nnᵀ) + e^e nnᵀ, n = [111]       → E''/V0 = 3 C44
   - `mono`  F = (1−e²)^(−1/3) [[1,e,0],[e,1,0],[0,0,1]]    → E''/V0 = 4 C44 (independent C44 cross-check)
   Algebra verified on an exact Green–Lagrange cubic tensor (recovers 76.333 / 46.000 / 32.000 / 32.000 GPa).
   Implementation: `python/scripts/tms2027_track_a_jobs.py`.
2. **k-mesh is set from a convergence study, not fixed in advance.** Calibration showed the earlier fixed meshes are
   not converged: Cu PBE C44 = 94.4 GPa at 15³ vs 77.4 GPa at 18³ (Δ 17 GPa); Al PBE C44 = 52.2 GPa at 18³ against
   ~32 GPa published PBE values (de Jong 2015: 31.9). Gate for choosing the production mesh, per element class:
   - C44 from `trig` and `mono` agree within **2 GPa**, and
   - C11, C12, C44 change by **< 2 GPa** (or < 3%, whichever is larger) between the chosen mesh and the next denser one.
   Al is allowed its own denser mesh; whatever is chosen is reported per element in the results files.
3. **Shifted (Monkhorst–Pack) meshes** (`vkloff 0.5 0.5 0.5`), MP1 smearing 0.008 Ha, `rgkmax 8.0`, fixed muffin-tin
   radius per element across all strains (`min(species default, 0.45·d_nn at 0.96·a)`).
4. **Execution model.** Single-point SCFs run as independent checkpointed jobs (`elk_ckpt_pool.py`); all fitting is
   done locally. Reason: the remote VM was shut down twice mid-run and the earlier in-memory script lost all work.
5. **GPAW cross-check is PBE only.** The `gpaw` pip wheel on Colab is built without LibXC, so it cannot run r²SCAN.
   r²SCAN comes only from Elk 9.2.12 + Libxc 6.2.2 (`xctype 100 497 498`).

## Unchanged

Element set (17 metals), functionals (PBE, r²SCAN), the R2-B primary test and kill rule in `analyze_r2b_anchor.py`,
the C1/C2/C3 closure definitions, all Track B/C splits, scores, and conformal ranks.
