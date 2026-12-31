# Two rings, 72 modes

**Lupine Science · Rhizo · Molecular materials research note for independent review**

[Three-page note](Rotor.pdf) · [Download everything](https://raw.githubusercontent.com/alexwelcing/lupine-rhizo/refs/heads/research/vif-gln-correspondence/replication/Rhizo-Diaminobiphenyl.zip) · [Six structures in XYZ](structures.xyz) · [Replay instructions](REPLAY.md) · [Mathematics](METHODS.md) · [Literature guide](SOURCES.md)

**A twofold rotation halved the number of electronic gradient calls for three geometries of 4,4′-diaminobiphenyl.** All 72 internal modes agreed with full Cartesian differences. The largest signed frequency difference was 2.68 × 10⁻⁹ cm⁻¹ or less. When we displaced one nitrogen by about 0.014 Å, Rhizo switched to the full calculation. Forcing the original rotation would have shifted one frequency by **70.20 cm⁻¹**.

This is a numerical result on one molecule. The chemical comparison reveals an open discrepancy in the energy cost of making the rings coplanar. That distinction matters for deciding what to put in a paper.

## Why this molecule?

Columbia’s [Venkataraman et al., *Nature* 442, 904–907 (2006)](https://doi.org/10.1038/nature05037) studied the conductance of single molecules between gold electrodes. Their molecule 4, also known as benzidine, is a neutral C₁₂H₁₂N₂ molecule with 26 atoms, two coupled aromatic rings and two amines. The [supplement, pages 5–6](https://www.columbia.edu/~lv2117/SIs/VenkataramanNature2006SI.pdf#page=5) gives calculated gas-phase quantities we can test without simulating the contacts.

The [copper vacancy study](https://github.com/alexwelcing/lupine-rhizo/tree/research/vif-gln-correspondence/replication/vif-gln/experiments/pipeline/return) could combine spatially disjoint responses. Here the two nitrogens interact across nearly 10 Å. The molecule also requires three masses and explicit removal of molecular rotations. We used the [signed displacement schedule](routes.py) to transport the whole electronic gradient. The rotation must preserve each chemical element and the electronic model. We check for the operation before evaluating any displaced gradients.

## Result 1 · The numerical test passed

| Same three poses together | Direct calls | Reduced calls | Median seconds, direct → reduced | Ratio | Wins |
|---|---:|---:|---:|---:|---:|
| [Primary series](timing.json) | 468 | 234 | 30.46 → 13.47 | 2.26× | 6/6 |
| [Separate repeat](repeat/timing.json) | 468 | 234 | 22.07 → 11.09 | 1.99× | 6/6 |

Both arms start with identical coordinates and independent GFN2-xTB evaluations. The clock includes planning, gradients, recovery, rigid-motion removal and eigensolution. Geometry searches, file I/O, independent audits and PBE are outside it. Other electronic jobs shared the host in the first series. We preserved it and [specified the repeat](SUPPLEMENT.md) after seeing the variation. The ratios are medians of direct times divided by medians of reduced times. Each series uses the same six balanced orders and one pinned thread. These are technical repeats on a single system.

| Criterion from the [local design](PROTOCOL.md) | Worst observation across the three poses | Required |
|---|---:|---:|
| Calls saved per pose | 50% | ≥40% |
| Raw Hessian entry error | 6.792 × 10⁻¹¹ eV/Å² | ≤10⁻⁵ |
| Signed wavenumber error | 2.672 × 10⁻⁹ cm⁻¹ | ≤0.01 |
| Positive log-product error | 2.217 × 10⁻¹¹ | ≤10⁻⁵ |
| Negative internal modes, minimum / planar / perpendicular | 0 / 1 / 1 | same as direct |
| Wall ratio and paired wins | 1.99× and 6/6 across the weaker series | ≥1.2× and ≥5/6 |

See [all frequencies and the decision](results.json), [the independent eigensolver](MODES.md) and [the repeat](supplement.json). Changing the minimum’s stencil step from 0.001 Å to 0.0005 or 0.002 Å moved individual wavenumbers by up to 0.00576 or 0.02305 cm⁻¹. Agreement between schedules is much tighter than the uncertainty associated with the stencil.

**Where does reduction stop?** At the displaced control, all 156 explicit calls were restored and the raw Hessian error was zero. Forcing the old symmetry produced a 2.888 eV/Å² maximum entry error despite retaining all curvature signs. A follow-up displaced the nitrogen along x by 9 × 10⁻⁹ Å and 1.2 × 10⁻⁸ Å. The first used 78 calls with a maximum error of 2.83 × 10⁻⁵ cm⁻¹. The second used 156. These checks concern this frame and model. A geometric threshold alone cannot certify arbitrary inputs.

## Result 2 · The paper comparison remains open

| Isolated-molecule quantity | Columbia calculation | GFN2-xTB | PBE on fixed xTB poses |
|---|---:|---:|---:|
| Static inter-ring angle | 34° | 39.26° | fixed |
| Energy cost at 0°, kcal/mol | 1.6 | 2.067 | 1.286 |
| Energy cost at 90°, kcal/mol | 2.6 | 2.232 | 2.690 |

The angle and energy references in the paper come from related calculations with different basis sets. We retain the initially selected 39.26° reference for every comparison, even after finding another minimum. The two new PBE differences use `6-311G**` at the same three xTB geometries. Grid refinement moved them by −0.023 and +0.018 kcal/mol. The planar difference from the published value, −0.314 kcal/mol, remains unexplained. [Inspect all PBE checks](dft/). The junction conductance was measured. The cited free-molecule angles and barriers are computational references. No current or experimental barrier was inferred.

## Result 3 · The two amine arrangements

The original 90° pose barely passed the force condition. Removing all constraints and taking a Newton step brought it to 89.951°, reducing the maximum force from 9.29 × 10⁻⁵ to 3.21 × 10⁻⁶ eV/Å. Both refined saddles retained one unstable torsional mode. Both directions of each release led to minima with 72 positive internal modes.

| Refined saddle | Imaginary mode magnitude | Signed angles reached downhill |
|---|---:|---:|
| Coplanar rings | 81.34 cm⁻¹ | −39.26° and +39.26° |
| Near-perpendicular rings | 56.63 cm⁻¹ | +39.26° and +140.79° |

The last angle folds to 39.21° between ring planes. Inverting one amine independently found the same second minimum. At xTB it lies 0.01593 kcal/mol below the initial minimum. A [separate fixed-geometry PBE check](dft/splitting.json) gives −0.01459 kcal/mol. This is tiny relative to RT ≈ 0.59 kcal/mol at room temperature. The [two 19-point scans and releases](followup.json) are exploratory. This study does not establish the global minimum, thermal populations, an experimental rate or a new conformer discovery.

## What would settle the physical discrepancy?

Relax both amine arrangements and the two torsional extrema at the same PBE level. Retain individual gradients, compare grid and basis effects, and verify the unconstrained curvature and downhill connectivity before comparing barriers. A natural test of packing then comes from the [four crystal polymorphs of this molecule](https://doi.org/10.1021/ja063224b), where planar and twisted molecules can share a crystal.

The GLN/VIF collaboration question is which information can safely be discarded for a particular observable. The operative identity here is gradient equivariance. Symmetry-based displacement reduction is established. This study supplies a reproducible molecular example, controls and a testable physical discrepancy. It offers no claim of priority for symmetry reduction or superiority over symmetry-aware electronic-structure packages.

[Local ledger](ledger.json) · [Integrity checks](SHA256SUMS) · [Code license](LICENSE) · [Data](LICENSE-DATA.md) · [Text and figures](LICENSE-CONTENT.md)
