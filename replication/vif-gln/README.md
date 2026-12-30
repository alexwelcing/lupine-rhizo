# VIF and GLN for materials research

**Can we use a count of modes to decide which simulation to run next?** We would welcome an independent attempt to falsify the examples here. Start with the [seven-page brief](brief.pdf), run the checks below, then choose one of the [review assignments](REVIEW.md). The three pilots are independent. Each uses small, local calculations.

Sinan Gökmen’s [VIF research](https://github.com/SinanGokmen/vif-lean/tree/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd) connects graph elimination to **inertia**, the numbers of negative, zero and positive eigenvalues of a Hermitian matrix. The translation law in [GLN](https://github.com/constantterm/gln/blob/2e2c0bfdd88ec0fd0bc137d3b503558aeb2d7474/ForMathlib/Analysis/Fourier/Torus.lean#L116-L136) tells us how to combine responses from repeated cells. Together they suggest an experiment. Build the correct matrix at a wavevector, count its levels below a threshold, then spend the next force calculation where that count is uncertain. The separate [Müller preprint](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/paper/main.pdf) gives us a second reason to care about the ordering of energy levels.

| Start here | What we found | What still needs testing |
|---|---|---|
| [1 · Where to sample](periodic/) | A 64-point mesh along one AgNi axis missed two narrow regions. Two selected fractions hit them. Both cell constructions and both force steps agreed. | Does this locate additional lower-energy structures at equal cost on held-out families? |
| [2 · What to reuse in a framework](framework/) | On an IRMOF-1 graph, a 294-coordinate interior and a 24-coordinate interface reproduced all 256 counts from the full 318-coordinate problem. | Realistic force constants may introduce winding or unstable elimination. The current springs are dimensionless. |
| [3 · When an energy bound fails](energy/) | Our proposed change of ordering in the finite three-electron model lies between 0.808240087239 and 0.808240087240. Exact comparisons and a dense 56-state check agree on the sampled inputs. | Review the [analytical extension](energy/transition.md) and connect it to the upstream Lean definitions. The continuum Coulomb argument is outside this check. |

## Get just this directory

If you already have the extracted folder, skip to [Run the evidence](#run-the-evidence). For a sparse checkout of the review branch, use the commands below. Record the commit printed by the last command with any results. If the branch has been merged and removed, use the commit from the review or the merged main branch.

```sh
git clone --filter=blob:none --sparse --depth 1 --branch research/vif-gln-handoff https://github.com/alexwelcing/lupine-rhizo.git
cd lupine-rhizo
git sparse-checkout set replication/vif-gln
cd replication/vif-gln
git rev-parse HEAD
```

## Run the evidence

From this directory use Python 3.12. A virtual environment is recommended. The installation needs a package index or a local wheelhouse. After installation the default verification runs offline on a CPU, reads the retained data and leaves the checkout unchanged. No GitHub credentials, external data, LAMMPS, Lean, GPU or cloud service is required for this path.

```sh
python -m pip install --only-binary=:all: -r requirements.txt
python -B verify.py
```

Expect exit status zero and JSON containing `"passed": true`. For independent workers use `python -B verify.py --only archive`, or replace `archive` with `periodic`, `framework` or `energy`. Each mode verifies [SHA256SUMS](SHA256SUMS) first. To run the numerical checks **and** the standalone arithmetic proof with Lean 4.35.0 installed, use `python -B verify.py --lean`. Without that flag the receipt explicitly records Lean as skipped. In the Rhizo repository the Verify workflow checks both when these files change.

## Follow the evidence

* [Alloy survey](periodic/archive/README.md) includes full spectra at two force displacements for 102 related structures. The replay also reconstructs the hash of the [Lupine 1.2.0 minimum-frequency data](https://github.com/alexwelcing/lupine-rhizo/tree/b652b9cb104289e997d3ef1cd777390413b2dfbc/desktop/research/periodic). A minimum tells us if any wave is flagged. Counting exposes additional changes when both ends already have a flag.
* [Numerical method](periodic/methods.md) derives the interval test. The package contains an incorrect phase-origin result marked as failed, the correction, a regression check, fresh force instructions for the selected cases and independent rational pivot counts.
* [Framework experiment](framework/MODEL.md) defines the graph, thresholds and controls. Two local timing series gave ratios of 11.8 and 9.4 for median full-scan time divided by median reuse time. The ratios apply to this spring calculation only. Small alloy matrices often favored direct eigenvalues.
* [Energy calculator](energy/bounds.py) uses exact fractions and returns unresolved when bounds overlap. The [Lean companion](energy/Endpoints.lean) checks arithmetic steps. The physical and analytical reduction is a written proposal.
* [Sources and scope](sources.md) distinguish the upstream results, our implementations, established methods and remaining hypotheses. [Review assignments](REVIEW.md) identify inputs, decision rules and failure cases for a receiving team.

These are research experiments. The code neither changes the production engine nor publishes a new registry result. A negative mode is a result for the modeled structure and force law. Establishing a new material requires independent physics and experimental evidence.

## Attribution

Please cite Sinan Gökmen’s [vif-lean](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/CITATION.cff), the [GLN repository](https://github.com/constantterm/gln/tree/2e2c0bfdd88ec0fd0bc137d3b503558aeb2d7474), the Rhizo commit you tested and the model sources linked in each pilot. This project uses independent implementations of the mathematical ideas. The framework coordinates retain the [RASPA2 notice](framework/LICENSE-RASPA2). Rhizo [code](https://github.com/alexwelcing/lupine-rhizo/blob/b652b9cb104289e997d3ef1cd777390413b2dfbc/LICENSE), [data](https://github.com/alexwelcing/lupine-rhizo/blob/b652b9cb104289e997d3ef1cd777390413b2dfbc/LICENSE-DATA.md) and [content](https://github.com/alexwelcing/lupine-rhizo/blob/b652b9cb104289e997d3ef1cd777390413b2dfbc/LICENSE-CONTENT.md) have separate terms.
