# Periodic modes in 102 simulated alloy structures

Start with `first-B1-AgCu-mode`. After relaxing the four-atom cell, the peak force was about 0.000019 eV/Å. The eight reciprocal points on the 2³ subset give a minimum of +1.318 THz at the smaller force step. On 4³ and 8³ a minimum near −0.316 THz appears, including at (0, ¼, ½) in the cell’s reciprocal basis. The 2³ subset cannot represent that distortion. An imaginary frequency is shown as a negative signed magnitude. It indicates a downhill direction on this model.

## What the calculation measures

Rhizo used periodic LAMMPS (20250722) with Foiles elemental u3 embedded-atom tables for Ag, Au, Cu, Ni, Pd and Pt, mixed with `pair_style eam`. The tables and numerical settings are common to both grid calculations. See [Foiles, Baskes and Daw, Physical Review B 33, 7983 (1986)](https://doi.org/10.1103/PhysRevB.33.7983) and [LAMMPS EAM documentation](https://docs.lammps.org/pair_eam.html). No potential tables are distributed here.

The archive records separate explicit 4³ and 8³ supercell calculations using central force differences at 0.00025 and 0.000125 Å. A discrete Fourier transform gives the mass-weighted response at each wavevector. At Γ, the three rigid translations are removed before finding the lowest internal mode. Every nonzero wavevector keeps all branches, including acoustic modes. The maximum difference between the original spectra at shared points was below 2.20 × 10⁻¹⁰ THz before conversion to single precision.

The desktop replays subsets of the stored 8³ results. The 4³ subset takes every second index along each axis and the 2³ subset every fourth. Both subsets inherit the 8³ reciprocity errors. The archived 4³ labels come from the separate 4³ calculation. There was no separate 2³ reference calculation in this series. Earlier standing-wave checks used additional force and energy tests and different steps, so those checks can withhold a decision even when the subset gives a sign.

| Structures | Count | Negative on 2³ subset | Negative on 4³ and 8³ |
|---|---:|---:|---:|
| Cubic parents | 58 | 17 | 17 |
| First relaxations | 34 | 10 | 13 |
| Second relaxations | 8 | 0 | 0 |
| Selected later endpoints | 2 | 0 | 0 |

The three extra negative results include both AgCu starts and the AgNi mode start, all from B1. Each 4³ and 8³ decision matches its archived label. Cases overlap in composition and ancestry. The 8³ check was designed after inspecting earlier outcomes. The two later structures are selected AgCu and CuPt descendants. The unresolved later AgNi trajectory is outside this set. A positive sampled minimum leaves other wavevectors, alternative structures, force-field error and thermal stability open.

## What the phase dials show

Write q = (i, j, k)/8 in this cell’s reciprocal basis. A translation r in direct lattice coordinates multiplies a Fourier wave by exp(2πi q·r). The dials plot the real and imaginary parts of that factor for translations 0 through 7 along each axis. A point on the map represents the lowest signed frequency over the sampled third coordinate at the finer force step. In a tie the display chooses the first minimum in index order.

The order of the translation character is the number of distinct phases, also the index of its kernel. For these grids it is the least n in {1, 2, 4, 8} such that ni, nj and nk are divisible by eight. This gives the smallest number of repeated input cells needed for this single wave when oblique cells are allowed. It gives no atomic displacement vectors. The phase representation follows the translation identity in [GLN’s analysis on the torus](https://github.com/constantterm/gln/blob/2e2c0bfdd88ec0fd0bc137d3b503558aeb2d7474/ForMathlib/Analysis/Fourier/Torus.lean#L116-L136). The physics, calculations and application have separate numerical checks.

## Decision rule

At each force step take the minimum signed frequency f across the selected points. Convert each minimum to f × |f| in THz². Withhold the result if the step discrepancy or either reciprocity error exceeds the larger of 0.0025 THz² and 1% of the magnitude at the smaller step. Both signed squares below −0.0025 yield a negative label. Both above +0.0025 yield a positive label. Otherwise the result is unresolved. The archived runs also required peak force at most 0.000051 eV/Å on the saved geometries.

## Files and provenance

* `index.json` follows `nesting/results.csv` order. Each row gives the source stem, number of atoms in the input cell, two 8³ reciprocity errors (THz²), original 4³ and 8³ labels, maximum 8³ peak force (eV/Å), and relaxation energy change (meV/atom). For the first relaxation, `delta` is relative to the fitted parent. Both second starts are relative to the preceding **mode** endpoint. Parents and selected later structures have null deltas. B1 means rocksalt, B2 means CsCl and L12 means ordered FCC with three sites of the first species per one of the second.
* `minima.bin` contains 102 × 2 × 8 × 8 × 8 little-endian IEEE binary32 values in C order. Index by structure, force step (larger first), then reciprocal x, y and z indices with z varying fastest. Divide each index by eight to get fractional reciprocal coordinates. Each entry is the lowest signed frequency at that point in THz. Single precision can produce tied minima with different representative wavevectors. The conversion preserves all sampled decisions here. Reconstructing eigenvectors or full dispersions requires more information.

Source data and transformations by Lupine Science, [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/), subject to [third-party terms](../../../LICENSE-DATA.md). The companion study archive `Rhizo-validation.zip` has SHA-256 `762e21d51313906b229f4233d843fafacc1548d70b9a0eec36693f01a5c15a90`. Its `challenge/observations/metadata.json` identifies each potential table by digest. See `nesting/PLAN.md` and `challenge/protocol.md` for the original settings. The archive is only needed to regenerate this fixture.

Use Python 3.12 and NumPy 2.6.0. Set `ARCHIVE` to the extracted Rhizo-validation directory and run from this folder.

```sh
python -B build.py "$ARCHIVE" --check
```

The builder pins the archive manifest and checks each input digest. It verifies the original classifications, shared wavevectors, and labels before and after packing. Omit `--check` to rewrite both fixture files. Neither operation executes a force calculation.
