# Can three images recover a published lithium migration barrier?

**We reproduced the three approximate activation energies in Zhang et al., Science (2020), within 0.64 meV using the authors’ individual NEB calculations.** One archived summary gives a different value for lithium titanate. Following the energies back to the underlying outputs identifies the discrepancy at the endpoints. The highest image is identical.

[Paper](https://doi.org/10.1126/science.aax3520) · [Open manuscript and supplementary methods](https://www.osti.gov/servlets/purl/1601347) · [Public calculation archive](https://doi.org/10.24435/materialscloud:2020.0006/v1) · [Initial protocol](PROTOCOL.md) · [Equal-budget follow-up](FOLLOWUP.md)

Zhang and colleagues at Brookhaven, UC Berkeley and partner institutions studied how intermediate lithium configurations could support fast charging. Their Fig. 4B combines first-principles nudged elastic band (NEB) simulations with a broader investigation using operando spectroscopy. The numbers we reproduce here are the **simulated** part. The [Crossref record](https://api.crossref.org/works/10.1126/science.aax3520) indexed 22 December 2026 listed 334 citing works. This count changes as records are updated.

## 1 · Recover the original calculation

The open manuscript, pp. 8–9, reports three approximate activation energies. Its supplementary methods, pp. 25–26, describe five connected hops for the first material, six for the second and a single calculation for the third. We compare each sampled energy range, maximum minus minimum, with the reported value. The full profiles have their minima at an endpoint.

| Route | Atoms | Images | Paper, approximate meV | Deposited whole route, meV | Individual calculations assembled in order, meV |
|---|---:|---:|---:|---:|---:|
| Li₄₊δTi₅O₁₂ · added Li | 169 | 23 | 343 | 374.259 | **343.343** |
| Li₅₊δTi₅O₁₂ · added Li | 177 | 25 | 216 | 216.638 | **216.638** |
| Li₇₋δTi₅O₁₂ · vacancy | 191 | 9 | 455 | 455.574 | **455.574** |

We took the last VASP `energy(sigma->0)` reported in each numbered output and compared differences from image zero against its local `neb.dat` table. The largest absolute residual across 119 numbered records was 0.49 µeV, consistent with rounding to six decimals. Those records contain only 67 distinct compressed output files. Adjacent component endpoints match exactly, including their compressed file digests. We count each shared image once, retain the common absolute energy reference within a route and form the range. The seventh Li₅₊δ hop is preserved in the separate component analysis. The published six-hop route and the 25-image archive both terminate after hop six.

**Why the 30.915 meV gap?** Compare the assembled Li₄₊δ route against the deposited `stitched_hops` folder. All 17 interior hop images match byte for byte, including peak 18. The other six images, at indices 0, 4, 8, 12, 16 and 22, have different outputs. The deposited versions are static calculations with `NSW=0`. The component versions are relaxation runs with `NSW=800` and a structural stopping message. At image zero, which sets the minimum, the static record is 30.91526 meV lower. Substituting these six outputs increases the range by precisely that amount. At the initial image even the printed cell and position digests differ.

This resolves how to reproduce the reported scale from one consistent set of files. The agreement cannot identify the authors’ exact plotting procedure, the physical origin of the energy differences, or the accuracy of the underlying DFT. The static calculations were expected to lack structural stopping messages. A digest difference alone says nothing about the magnitude of a geometry change.

## 2 · Ask what a midpoint screen would miss

Keep both endpoints and the middle image of each profile. Compare with every stored image, without fitting a spline. For the three routes assembled from component outputs, the omitted peak reduces both endpoint contrasts by the same amount. No minimum is missed here.

| Route | First endpoint to peak, meV | Last endpoint to peak, meV | Sampled peak index | Midpoint index | Range lost, meV |
|---|---:|---:|---:|---:|---:|
| Li₄₊δ | 343.343 | 339.316 | 18 | 11 | 52.422 |
| Li₅₊δ | 199.369 | 216.638 | 14 | 12 | 93.553 |
| Li₇₋δ | 455.574 | 454.546 | 5 | 4 | 11.726 |

On the 12 separately deposited component hops, six sparse ranges miss their maximum. In **5 of 31** same-composition pairs the order of the ranges reverses, with no ties. Restricting the comparison to the 11 components of the published routes leaves **4 of 25** pairs reversed. For example, Li₄₊δ hop 1 seems lower than hop 3 on three images (167.750 versus 176.307 meV). On all five images it is higher (202.796 versus 190.819 meV). The complete three-route ordering survives. These comparisons reuse observations, so counts describe this archive only.

## 3 · A better average profile can miss the peak

In an exploratory [follow-up](FOLLOWUP.md), give two selection rules the same budget of sampled energy values. The first retains boundaries and the midpoint of every known hop. The second takes uniformly spaced indices including the two ends, rounding nearest with half-indices upward. To reconstruct unobserved values, both interpolate linearly in the deposited distance coordinate. This comparison uses the already known segmentation and distances. It is a retrospective sampling test on optimized paths.

All entries below use the component-joined energy reference. MAE is mean absolute error at the omitted images, in meV. Each pair of numbers is **uniform → hop-based**.

| Route | Samples | MAE on omitted images | MAE on images both omit | Missed range |
|---|---:|---:|---:|---:|
| Li₄₊δ | 11 of 23 | 57.603 → 44.095 | 43.874 → 50.900 | 0 → 30.558 |
| Li₅₊δ | 13 of 25 | 31.565 → 31.565 | 31.565 → 31.565 | 0 → 0 |
| Li₇₋δ | 3 of 9 | 106.821 → 106.821 | 106.821 → 106.821 | 11.726 → 11.726 |

The Li₄₊δ reconstruction error falls **23.45%** when each method is scored on its own omissions. This percentage is also the reduction across the entire 23-image grid because both rules use 11 exact values. On the five images omitted by both, the comparison reverses. We added the common-image check after seeing the overall improvement. The segmented grid samples index 19 instead of peak 18. The other two budgets produce exactly identical grids. **We would keep the uniform rule for the barrier comparison on this evidence.**

At a smaller budget, retain just the two route ends and the center of each hop. For 7 images of Li₄₊δ the corresponding MAE is 60.160 → 52.620 meV, with range loss again 0 → 30.558. For 8 images of Li₅₊δ the MAE is 48.776 → 47.820 meV and both recover the range. Li₇₋δ is unchanged. Scoring against the alternate deposited whole-route files gives the same direction of each range comparison. All grids and both energy sources are in the replay under `equal_budget`.

The segmentation is a direct structural baseline. No GLN or VIF theorem is needed for this reconstruction. The result supplies an independent materials target for such methods. Improving an average interpolation metric alone would leave the barrier decision vulnerable. A prospective speed claim would require running actual new NEBs and counting total work through convergence.

## Offline replay

From this directory, Python 3.12 with only the standard library is sufficient.

```sh
python -B verify.py
python -B checks.py
```

[verify.py](verify.py) checks the recorded diagnostics, shared boundary identities, paper comparison, peak and minimum losses, exact order changes and the [equal-budget calculation](grid.py). [checks.py](checks.py) injects a missing hop, an altered table, a mismatched shared geometry and an unexpected peak record. It also tests ties, even-length grids and a missed minimum. Successful offline verification indicates internal consistency of these extracted values.

### Rebuild from source

The [Materials Cloud record](https://archive.materialscloud.org/records/1etna-5se79) offers the NEB archive separately from the spectroscopy calculations. Download the approximately 40 MB file and compare the numerical extracts. These scripts stream only the relevant members without installing or running VASP.

```sh
curl -fLsS https://archive.materialscloud.org/api/records/1etna-5se79/files/neb.tar.gz/content -o neb.tar.gz
python -B extract.py neb.tar.gz | cmp - profiles.json
python -B receipts.py neb.tar.gz | cmp - outputs.json
```

Both [extraction](extract.py) and [output audit](receipts.py) verify SHA-256 `7bdcd8aa4e6e12d388af5193ac8b24ddaedf49e33c8e5f9eb49ca9e1ca6ae404`. In [profiles.json](profiles.json) distances, energies and along-band forces are integer millionths of Å, eV and eV/Å. [outputs.json](outputs.json) stores absolute energies in units of 10⁻⁸ eV, the ionic step limit, site counts, text flags and digests of each compressed numbered OUTCAR and its last printed cell and Cartesian position data. An electronic stopping message is a check on the archive. It cannot independently establish electronic convergence or force accuracy. The raw pseudopotentials and simulation logs are excluded.

### Attribution

Wei Zhang, Dong-Hwa Seo, Tina Chen, Lijun Wu, Mehmet Topsakal, Yimei Zhu, Deyu Lu, Gerbrand Ceder and Feng Wang. [Kinetic pathways of ionic transport in fast-charging lithium titanate](https://doi.org/10.1126/science.aax3520). *Science* **367**, 1030–1034 (2020). The published approximations are from the discussion of Fig. 4B.

Data from Tina Chen and Dong-hwa Seo, [Kinetic Pathways of Ionic Transport in Fast Charging Lithium Titanate](https://doi.org/10.24435/materialscloud:2020.0006/v1), Materials Cloud Archive 2020.0006/v1 (2020), [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). We extracted and converted the energy profiles, computed output diagnostics, joined connected hops and tested reduced sampling grids. The original authors did not supply these analyses. No endorsement is implied.
