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
- [ ] PBE stiffness, 15 metals, two meshes each (first mesh done)
- [ ] r2SCAN stiffness, 15 metals
- [ ] All-electron check of shear on the 12 non-magnetic metals, same mesh in both codes
- [ ] Ti, Si, MgO through the same path; shortest-wave vibrations; cost of the other packing
- [ ] Rerun the models at the final reference sizes and compile
- [ ] Look again at a laptop screen and a small window with the full data
- [ ] Write down where it stops working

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
- A 0.02 strain is too small to compare the two codes on C': the energy change in gold is under 1 meV.
  The check uses 0.03.
