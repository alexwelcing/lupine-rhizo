# All 102 alloy spectra

Run `python -B verify.py` here with Python 3.12 and NumPy 2.6.0. The check reads the included files, needs no network or force package and returns a JSON summary. It fails on a changed spectrum, a count disagreement or an incomplete grid. This is a retrospective replay of one empirical potential.

## Two examples to inspect first

In **parent-B1-CuPt**, the number of branches below −0.05 signed THz drops from two to one between (0, 2, 3)/8 and (1, 2, 3)/8. The minimum remains negative. The binary flag hides the change in multiplicity.

In **first-B1-AgNi-random**, neither endpoint of a particular 4³ segment has a branch below the cutoff. The 8³ midpoint has two. This segment motivated the separate path and force calculations in the parent directory. The structure had other, stronger instabilities elsewhere in the grid.

```python
import numpy as np

with np.load("spectra.npz", allow_pickle=False) as grids:
    for case, path in [
        ("parent-B1-CuPt", [(0, 2, 3), (1, 2, 3)]),
        ("first-B1-AgNi-random", [(2, 2, 6), (3, 2, 6), (4, 2, 6)]),
    ]:
        f = grids[case + "_8"]
        for x, y, z in path:
            branches = f[:, x, y, z, :]
            print(case, (x, y, z), (branches < -0.05).sum(axis=1), branches[1, :3])
```

The two counts printed for each point come from separate force displacements. The example uses eighths throughout. In the verifier's `hidden_paths` each record instead uses **[start in fourths, midpoint in eighths, end in fourths, three counts]** so the two original grids remain explicit.

## What the numbers measure

Rhizo used LAMMPS 20250722 with Foiles elemental u3 tables for Ag, Au, Cu, Ni, Pd and Pt mixed by `pair_style eam`. The inputs are 58 fitted parents, 34 first relaxation endpoints, eight second endpoints and two selected later descendants. The 8³ test followed the initial 4³ study. Compositions, ancestry and symmetry repeat. The selected cases cannot estimate the prevalence of instability among materials.

[spectra.npz](spectra.npz) holds one little-endian binary64 array per case and grid, named `{case}_{m}` for m = 4 or 8. Shape is `(2, m, m, m, 3 * atoms)`. The first axis indexes 0.00025 and 0.000125 Å central force steps. The next three axes are reciprocal indices divided by m. Each branch stores signed frequency f in THz. Imaginary frequencies have negative sign. Both grids come from separate explicit supercell calculations. These arrays contain no eigenvectors.

At Γ, the first three entries are zero placeholders for projected translations. The verifier excludes Γ-incident edges, retains every other branch, and separately reconstructs the [desktop minimum field](https://github.com/alexwelcing/lupine-rhizo/tree/b652b9cb104289e997d3ef1cd777390413b2dfbc/desktop/research/periodic) byte for byte. It checks that each nonzero wavevector and its inverse agree on the complete spectrum. A self-inverse point gets weight one and each remaining inversion pair gets weight two. These weighted totals must match a direct scan.

The decision is strict. Count f &lt; −0.05 THz, equivalent to f |f| &lt; −0.0025 THz² away from the floating-point boundary. The verifier rejects a value within 10⁻¹² THz of the cutoff, any disagreement between force steps or a difference at shared points of at least 2.20 × 10⁻¹⁰ THz. These are consistency checks for this dataset. No measurement of potential error or thermal stability follows.

| Quantity | Observed |
|---|---:|
| Structures with a flagged 8³ point | 30 / 102 |
| Structures with multiple flagged branches at one 8³ point | 27 / 102 |
| 8³ points with one or more flagged branches | 5,765 / 52,224 |
| 8³ points with at least two flagged branches | 2,433 / 52,224 |
| Total flagged branches with multiplicity | 8,693 |
| Eligible 8³ edges with a count change | 14,606 / 156,060 |
| Among these, edges where both endpoints already had a flag | 5,232 across 19 structures |
| Eligible 4³ edges with equal endpoint counts but a different 8³ midpoint | 4 / 18,972, all in the AgNi case above |

An axial edge advances one step in one positive coordinate modulo m, including wraparound. This visits each undirected edge once. Removing the six Γ-incident edges leaves 3m³ − 6 per case. Endpoints of a wraparound segment use the periodic continuation for the midpoint. A count change within a continuous Hermitian family forces a threshold contact. An equal count alone gives no exclusion.

## Expected output and negative controls

[counts.csv](counts.csv) records the original array-shift analysis with normalized line endings. The verifier independently enumerates unordered edges, checks inversion orbits and rederives every row. These field names are preserved for comparison with the original evaluation.

* `disagree`, `invalid` and `bad_hi` record cross-grid count mismatches and step conflicts on 4³ and 8³. All are zero. The verifier stops before totals if it finds any.
* `negative`, `multimode`, `modes` and `max_count` count flagged points, points with multiple flagged modes, total flagged branches and maximum flagged branches at one point on 8³.
* `edges`, `different` and `extra` count eligible edges, endpoint count changes, and count changes with both endpoints already flagged. A `fine_` prefix selects 8³. Unprefixed edge fields use 4³.
* `hidden_mid` counts equal-endpoint edges with a different midpoint. `hidden_from_zero` and `hidden_from_nonzero` partition these by the endpoint count. `mid_outside_envelope` counts all midpoint values outside the closed range of their two endpoints.

Synthetic controls check a degenerate pair on a wrapping edge, a broken inversion relation, a step conflict at a self-inverse point, a cutoff contact, an altered Γ placeholder and a nonfinite input. Each invalid input must fail for the specified reason.

## Data lineage and optional extraction

The original Lupine Science `Rhizo-validation.zip` has SHA-256 `762e21d51313906b229f4233d843fafacc1548d70b9a0eec36693f01a5c15a90`. No archive download is needed for the replay. [build.py](build.py) checks the original manifest digest and the digest of every consumed file. [sources.csv](sources.csv) preserves the order of `nesting/results.csv`, the saved input digest, and both original digests for `nesting/records/{case}.npz` and its JSON sidecar. The two output hashes cover the little-endian C-order bytes of the stacked arrays. This avoids depending on ZIP compression details. [tables.json](tables.json) preserves the upstream solver versions and potential digests.

With the original extracted archive, run these optional checks in this directory. Set `ARCHIVE` to the extracted Rhizo-validation root. Use a new directory for `--output`.

```sh
python -B build.py "$ARCHIVE"
python -B build.py "$ARCHIVE" --output regenerated
python -B verify.py --inputs regenerated
```

The extraction compares float bytes and repacks the spectra without recalculating forces. Reproducing the full relaxation campaign would require the original calculation inputs. The smaller set of explicit force checks elsewhere in this handoff uses selected inputs only.

Data and transformations by Lupine Science, [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/), subject to [third-party terms](https://github.com/alexwelcing/lupine-rhizo/blob/b652b9cb104289e997d3ef1cd777390413b2dfbc/LICENSE-DATA.md). For the model see [Foiles, Baskes and Daw (1986)](https://doi.org/10.1103/PhysRevB.33.7983) and [LAMMPS EAM documentation](https://docs.lammps.org/pair_eam.html). No force-field tables are redistributed.
