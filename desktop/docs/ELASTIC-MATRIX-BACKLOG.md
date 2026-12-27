# Elastic matrix: backlog

Goal: pick a material and a property, and see for every model how far off it is, in which direction
(too soft or too stiff), and why. Metals first. The same path must then take any material and property.

## How it works

A property is a measurement on one energy surface: the shape at rest, how stiffly it bends, or the
difference between two places on it. Crystal symmetry says which numbers are independent. The same
code measures the model and the reference, so an error always compares like with like. An error then splits into

1. **numerical**: step length, arithmetic precision, mesh and cutoff,
2. **functional**: what the training functional itself gets wrong against experiment,
3. **model, wrong size**: the model's own rest shape differs from its functional's,
4. **model, wrong stiffness**: what is left at the same shape.

## Work

- [x] Measurement engine (`python/lupine_distill/response`), checked with EMT on cubic, hcp and rocksalt cells
- [x] Published PBE, r2SCAN and 0-4 K experimental values for all materials (`data/response`)
- [x] Plane-wave cutoff per element
- [x] Every model in FP64, and in FP32 where the code allows; at its own size and at its functional's size
- [x] Error split, settled/unsettled verdict, compiled data file (`desktop/research/response_atlas.json`)
- [x] App reads the new data; wrong labels removed; old four-tier block deleted
- [x] The view: disc matrix, property and reference switches, reason panel, 6x6 crystals, 3D shear
- [x] PBE stiffness, 15 metals, two or three meshes each: 14 settled, chromium not
- [x] r2SCAN stiffness, 15 metals, first mesh; a second potential family for iron, nickel, tungsten, tantalum
- [x] All-electron check of shear on the 12 non-magnetic metals, same mesh in both codes
- [x] All-electron chromium on two meshes
- [x] Ti, Si, MgO in PBE through the same path
- [x] Shear view draws the chosen crystal and its reference, not an average over the old benchmark
- [x] Ti, Si, MgO in r2SCAN; cost of the other packing for every metal
- [x] Second mesh for the metal vibrations, and vibrations in r2SCAN (not iron, chromium, tantalum)
- [x] Sharper electronic smearing on finer meshes (all metals in PBE except iron and chromium)
- [x] Models rerun at the final reference sizes and compiled
- [x] Looked at on a laptop screen and in a small window; release checks pass

Left open:

- [ ] Silver, gold and platinum stiffness in r2SCAN need a finer mesh; iron and tantalum need potentials made for r2SCAN
- [ ] Chromium's bulk modulus in PBE; any stable r2SCAN state for it
- [ ] Iron with sharp smearing, and the magnetic states of fcc iron

## Next: current for the end of 2026

Checked against each maker's own release page on 26 December 2026. Work through this top to bottom.

### 1. Before the merge

- [ ] **Lead's vibration in r2SCAN.** The reference gives T = -1.058 THz, an unstable crystal, and is marked settled. It comes from one
      16x16x12 mesh, with the mesh error taken from PBE. Experiment is +0.89, PBE +1.19, and all seven r2SCAN models give +0.90 to +1.09
      (+1.02 to +1.49 at the reference's own size). Rerun it on a finer mesh and check that the doubled cell gives the same bulk response
      as the small one. If it cannot be fixed, mark it unsettled. All seven r2SCAN models also rest 2.5 to 4.4% larger than the lead
      reference (30.11 A^3), so check the size, bulk modulus and stiffness from the same potential too.
      **Cause of the vibration, found 26 December:** not the k-point mesh but the real-space grid. Left to choose, the code gave the doubled cell
      45 points along an axis, so the second atom sat between two of them. On 48 points, with nothing else changed, the push back on a moved atom goes
      from +0.0036 to -0.0076 eV/A, the same as in PBE (-0.0076). On 64 points it is -0.0058, so the grid still has to be converged.
- [ ] **The same fault in the other r2SCAN references.** Every doubled cell, and every strained cell for which the code may choose another grid. PBE does not
      show it: there the energy and the stress give the same answer everywhere.
- [x] **A rule for this case.** A reference vibration that is negative, for a crystal that is stable in experiment and in PBE, is never settled
      by a borrowed mesh error.
- [x] **And one for the size.** Where nothing published gives a size, a reference that every model trained on that functional contradicts to the same
      side, typically by more than 2%, is not settled. It catches lead in r2SCAN (all seven 2.5 to 4.4% larger) and no other crystal that was marked settled,
      so all of lead's r2SCAN cells are unsettled until the rerun decides.
- [x] Recompile, look at the view, run the checks in section 6 of `V110-SPATIAL-ARCHITECTURE.md`.

### 2. Merge into 1.1

- [x] PR from `feat/v110-slice-b` into `feat/v110-nsh-spatial-architecture`, then merge it (pull request 205). Pull request 204 stays a draft. No merge into `main`,
      no deployment and no release.
- [x] The top bar counted the earlier 165-cell benchmark ("154/165 Born-stable"). It now says how many models and crystals the matrix holds.

### 3. Models

Same measurement path as the 16 already in (own size, functional's size, FP64 and FP32 where the code allows). Give every row its exact
checkpoint, release date and licence, and show them in the panel. Where a family has a newer version, the newest is the row people see
first; the older one stays available.

Newer versions of families already in the matrix:

| Model | Functional | Released | Weights | Licence of the weights |
|---|---|---|---|---|
| PET-MAD-S 2.0.0 | r2SCAN | 23 Dec 2026 | `lab-cosmo/upet` on Hugging Face, `upet` 0.4.0 | BSD-3-Clause |
| TensorNet, QET, MACE, GRACE-3L trained on MatPES 2025.3 | PBE and r2SCAN | last updated 30 Nov to 10 Dec 2026 | `materialyze/*-PES-MatPES-*-2025.3` | none stated on the cards |
| CHGNet 1M 2026.9 | PBE and r2SCAN | 27 Sep 2026 | `materialyze/CHGNet-PES-MatPES-*-1M-2026.9` | none stated on the cards |
| GRACE-3L-OMAT-large-ft-AM | PBE | 7 Jul 2026 | `AMS-ICAMS-RUB/grace-foundation-models` | Academic Software License |
| MACE-MH-1, PBE and r2SCAN heads | both | 2025 | `mace-foundations/mace-mh-1` | see its card |

- [x] The GRACE-3L models run in FP32 only. The panel says so. Halving the step moves their stiffness by under 0.1 GPa in most crystals and 0.7 at worst,
      so their curvature can be trusted. HyFF and DPA are FP32 only as well: 1.5 GPa at worst.
- [x] CHGNet: MatGL pull request 843 (27 Sep 2026) fixed crystals small enough for an atom to neighbour its own image, which is every one-atom
      cell here. It does not change the CHGNet MatPES rows, nor the M3GNet ones: every one-atom crystal, strained or not, gives the same energy and stress alone and in
      3x3x3, and the same as stored, to rounding. The other new models were checked the same way on iron, lead, vanadium and gold.

Open families that are missing:

| Model | Functional | Released | Weights | Licence of the weights |
|---|---|---|---|---|
| HyFF Mat-Pro-V1.5 and Mat-Flash-V1.5 | PBE | Dec 2026 | release `hyff-v0.2.0` of `Tencent-Hunyuan/Hyra-results` | Apache-2.0 |
| UMA-S-1.2.1 and its r2SCAN fine-tune | both | fine-tune Dec 2026 | `facebook/UMA`, gated | FAIR Chemistry License |
| SevenNet-Omni-i12, tasks `mpa` and `matpes_r2scan` | both | Jan 2026 | `SevenNet` 0.12 or later | MIT |
| DPA-4.1-Max-OAM-PFT and DPA-4.1-Air-OAM | PBE | on Matbench since 31 Oct 2026 | Figshare 70836393 and 70537293 | CC-BY-4.0 |
| EquiformerV3+DeNS-OAM | PBE | Apr 2026 | `mirror-physics/equiformer_v3` | MIT |
| PET-OAM-XL 1.0.0 | PBE | Jan 2026 | `lab-cosmo/upet` | BSD-3-Clause |
| TECE-OAM-RRA-1.0 | PBE | Jul 2026 | `xvzemin/tace-foundations` | CC-BY-4.0 |
| AtomicFlow-F 1.0.0 | PBE | on Matbench since 23 Dec 2026 | release v1.0.0 of `SuthPhy2Ai/AtomicFlow-F` | CC-BY-4.0 |
| BAM-V2-Athena-OAM 2.2 | PBE | on Matbench since 26 Dec 2026 | release `race-v2.2` of `myung-group/BAM_V2` | MIT |

- [ ] Order: PET-MAD 2.0, HyFF, the MatPES 2025.3 set, UMA, SevenNet-Omni, CHGNet 1M, GRACE-3L, DPA-4.1, then the rest.
- [ ] SevenNet-Omni, MACE-MH-1 and UMA with its fine-tune each cover both functionals, so they can separate what a functional gets wrong from what a network does.
- [x] HyFF's makers say Matbench test results helped choose the released version. Note it beside the row.
- [ ] A model whose weights need a form or a licence accepted is skipped and listed, unless the access is already there.
- [ ] A model that will not install or load after a fair try is listed with the reason, not dropped.

Only models with open weights belong in the matrix. Closed models are out of scope. Orb-v3 stays, since its weights are open.

Waiting for weights: **chi-0** (21 Dec 2026) has its code out, but its weights were not on Hugging Face on 26 December. Add it when they are
released openly, and drop it if they are not.

## Where it stops working

- **Chromium.** In PBE every code agrees on the shears (C' about 185, C44 about 100 GPa), but the bulk modulus runs
  from 140 to 186 GPa between codes and meshes, because the moment grows as the crystal expands. In r2SCAN one and
  the same size lands in either of two magnetic states, so there is no single rest shape to measure from.
- **Magnetism in the models.** Nearly all of them see no spins. For iron, nickel and chromium they can only
  reproduce the one state they were trained on.
- **Potentials made for PBE.** r2SCAN runs reuse them. That fails for iron (bulk modulus 174 GPa against 201 published) and
  tantalum (2.6% too small), so both stay unsettled in r2SCAN. Tungsten needed a second potential family.
- **Temperature.** Everything is a still crystal at rest, without zero-point motion. A property that needs entropy or
  dynamics (melting, thermal expansion, conductivity) is not a point, a slope or a difference on the energy surface.
- **Rough models.** Where a model's energy surface is not smooth at the size of the strain, its curvature depends on
  the step. The panel shows by how much; the two CHGNet networks and M3GNet are the worst.
- **Polar crystals.** The MgO vibration is the transverse one. The longitudinal one is split off by long-range
  electric fields, which neither the small cell nor the models contain.
- **The other packing** has no measured value, so it can only be compared with the functionals.
- **Crystals with no rest shape.** If a model has no minimum for the crystal, there is nothing to bend. It is drawn as
  "falls apart", or as a dot whose reason shows when picked, and not left out.

## What was wrong with the old reference (checked against the raw numbers)

- PBE and r2SCAN: a 9x9x9 mesh is too coarse. Copper C11 205 against about 177 published; the file's own
  second mesh moves aluminium C44 by 49 GPa.
- The "energy cross-check" repeats the stress numbers exactly for all 30 rows, so it checks nothing.
- "All-electron verified" is wrong. The all-electron run gives copper C44 346 and gold 418; experiment is 82 and 45.
- r2SCAN chromium 748 GPa was run at 6x6x6 with a moment four times the measured one.
- Two CHGNet rows ("0.4.2" and "0.3.0") are the same network; 0.4.2 is the package version.
- The MACE-MP-0 row is the *small* network run in FP32.
- CHGNet was labelled FP64 but run in FP32. Through the stress route the two agree, so precision is not why it is soft.

## Found while redoing it

- The SG15 potentials have no core correction, and antiferromagnetic chromium came out wrong with them
  (C11 336, C12 9; published PBE is 433 to 448 and 62). Iron, chromium and nickel now use PseudoDojo in PBE.
- The first smearing (0.02 Ry) was too blunt. Halving it, on a mesh fine enough for it, moved C44 in palladium from 68 to 60,
  platinum 68 to 59 and niobium 11.5 to 17 GPa, next to careful published work.
- Sharp smearing on too coarse a mesh is worse than blunt smearing. Aluminium C44 fell to 20 and came back to 33 on a finer mesh;
  gold fell to 20.5 at 50x50x50 and came back to 24.4 at 64x64x64. Palladium, niobium and vanadium agree on two sharp meshes.
- PBE's step to the fine mesh is used to correct r2SCAN runs that had none, keeping two thirds of the step as the error.
  Niobium, run both ways, missed by 8% of the step. Silver and gold missed by more than half, so they are not settled in r2SCAN.
- A 0.02 strain is too small to compare the two codes on C': the energy change in gold is under 1 meV.
  The check uses 0.03.
