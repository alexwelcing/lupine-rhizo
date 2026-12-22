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
- [x] Published PBE, r2SCAN and 0-4 K experimental values for all materials (`data/response/literature_elastic.json`)
- [x] Plane-wave cutoff per element
- [ ] Mesh and smearing convergence per metal
- [ ] PBE and r2SCAN stiffness, 15 metals, with a stated uncertainty for each number
- [ ] Chromium in both magnetic states
- [ ] All-electron check redone for Al, Cu, Au, V, Mo
- [ ] Ti, Si, MgO through the same path; zone-boundary and zone-centre phonons
- [ ] Every model in FP64, and in FP32 where the code allows
- [ ] Error split, settled/unsettled verdict, compiled data file
- [ ] App reads the new data; wrong labels removed
- [ ] The view: disc matrix, property and reference switches, why panel, 6x6 crystals, 3D shear
- [ ] Look at it on a laptop screen and in a small window; fix what looks off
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
