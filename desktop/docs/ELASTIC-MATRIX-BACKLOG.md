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
- [ ] The bar at the top of the page still counts the earlier 165-cell benchmark ("154/165 Born-stable"); it lives in `ui/mod.rs`,
      which is not part of this slice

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
