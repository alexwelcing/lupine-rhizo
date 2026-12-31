[![Where the count changes. A two-minute film for Sinan Gökmen on crystal inertia and the two-row Müller bound.](media/cover.png)](https://raw.githubusercontent.com/alexwelcing/lupine-rhizo/refs/heads/research/vif-gln-correspondence/replication/vif-gln/Count.mp4)

**[Download the complete review ZIP](https://raw.githubusercontent.com/alexwelcing/lupine-rhizo/refs/heads/research/vif-gln-correspondence/replication/Lupine-VIF-GLN.zip)** · [Watch the film](https://raw.githubusercontent.com/alexwelcing/lupine-rhizo/refs/heads/research/vif-gln-correspondence/replication/vif-gln/Count.mp4) · [Read the illustrated note](brief.pdf) · [Transcript and figure sources](media/transcript.md)

# Where the count changes

Sinan, your [three-electron theorem](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/lean/VifGeneral/TwoRows.lean#L99-L110) shows that the Müller functional exceeds the ground energy near unit repulsion. We asked **where the ordering first reverses**. The same determinant sign appears on both sides of the crossing. Counting the negative pivots reveals what changed.

In the finite two-row model, we place the first contact at

$$
0.808240087239 < u_\star < 0.808240087240.
$$

This is a proposed extension for independent review. The integer bracket, the proposed minimizing family and the Lean result answer different questions. We make no claim about the continuum problem or priority.

## Start with the equality case

Your [comparison code](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/python/mueller_circles.py#L89-L106) already uses a reference density of 3/8 per orbital and zero penalty. We kept those choices. In the resulting sum of squares, a coefficient vanishes when the rows match. At unit repulsion it vanishes for different rows too.

| Question | Evidence | What remains open |
|---|---|---|
| Can one root attain the floor throughout the interval? | [Analytical argument](energy/identity.md) and [exact arithmetic](energy/identity.py). The same four blocks suffice. | The full classification of physical minimizers needs independent review. |
| What can Lean already prove? | [Scalar theorem](energy/PartnerFloor.lean) and [notation guide](energy/PartnerFloor.md). The bound is sharp over waves of mass three. | Identify the scalar energy with the VIF trace expression and prove matrix admissibility in Lean. |
| When does the ordering fail? | [Integer inertia](energy/crosscheck.md) gives zero and four levels below the proposed minimum. [Symmetry reduction](energy/transition.md) explains the repeated ground levels. | Formalize the passage from the full operator to the reduced sectors. |

**The test we would most like you to challenge** keeps the density spectrum and all eight diagonal entries fixed, then swaps spin mixing for row mixing. Our [calculation](energy/identity.md#a-test-with-identical-occupations) predicts different energies below unit repulsion. Can the equality conditions in [Partner.partner_floor](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/lean/VifGeneral/Partner.lean#L91-L100) recover this distinction directly?

## Why Lupine asked

Lupine Science began with a question about laboratory time. When models can propose more materials than a lab can test, which predictions deserve an experiment? The [launch essay](https://lupine.science/articles/why-lupine-science/) records both that ambition and the claims later withdrawn.

In [his early retrospective](https://github.com/alexwelcing/lupine-rhizo/blob/253a461e39fb82b5a3191298799ef0fd2ddc25b2/docs/research_evolution_2026_05_05.md#L7-L32), [founder Alex Welcing](https://github.com/alexwelcing/lupine-rhizo/blob/253a461e39fb82b5a3191298799ef0fd2ddc25b2/docs/ai-and-data.md#L6-L20) singled out a useful kind of progress. The same statistical test had caught two errors in the team’s own work. We brought that habit to Rhizo. If a coarse scan, an apparently successful reduction or a determinant sign can mislead us, what observation would expose it?

## Try the three experiments

Extract the [complete ZIP](https://raw.githubusercontent.com/alexwelcing/lupine-rhizo/refs/heads/research/vif-gln-correspondence/replication/Lupine-VIF-GLN.zip) and open **[lab.html](lab.html)** locally. It includes the film and three interactive figures. The figures read local records and work without a server. GitHub shows HTML source in its file viewer.

| Change one input | What to inspect | Boundary |
|---|---|---|
| [AgNi cutoff](periodic/symmetry.md) | Change −0.0500 to −0.0586 THz. The two direct probes go from equal counts to different ones. | The second cutoff is a retrospective sensitivity test on one empirical alloy model. |
| [IRMOF-1 interface](framework/stress.md) | At 3.1 Å choose Zn + O. Even with 24 of 32 successful reductions all eight wavevectors need a full solve. | The spring graph tests the algorithm. Physical force constants need separate validation. |
| [Two-row energy guard](energy/crosscheck.md) | At the left interior repulsion, widen the guard from 10⁻¹⁴ to 10⁻¹³. The comparison becomes unresolved. | These are energy shifts at fixed u, in hopping units. |

The periodic experiments use [GLN’s Fourier translation identity](https://github.com/constantterm/gln/blob/2e2c0bfdd88ec0fd0bc137d3b503558aeb2d7474/ForMathlib/Analysis/Fourier/Torus.lean#L116-L136) and [VIF’s crystal theorem](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/lean/VifGeneral/Roads.lean#L111-L135). Rhizo supplies the interval rule, implementation and controls. The electronic example uses the partner theorem and inertia independently of GLN.

## Shortest independent replay

Run these from this folder with Python 3.12. Both use only the standard library.

```sh
python -B energy/identity.py
python -B energy/crosscheck.py
```

Expect `pair_nullity` of `[8, 16]` at u = 0 and 1, and `counts` of `[0, 0, 4, 4]` at the four probes. The two lists concern different operators of dimensions 64 and 56. For review across teams, see the [question map](REVIEW.md), [machine-readable index](claims.json) and [evidence sources](sources.md).

## Get just this directory

If you have the ZIP, extract it and open its top-level directory. To fetch just the research folder from GitHub, use the review branch. Record the printed revision with your results.

```sh
git clone --filter=blob:none --sparse --depth 1 --branch research/vif-gln-correspondence https://github.com/alexwelcing/lupine-rhizo.git
cd lupine-rhizo
git sparse-checkout set replication/vif-gln
cd replication/vif-gln
git rev-parse HEAD
```

## Try it with standard Python

From this directory use Python 3.12. The tour runs offline without third-party packages. It reads recorded alloy and framework results, recomputes selected rational energy comparisons and checks the full matrix at four inputs.

```sh
python -B tour.py
python -B tour.py --cutoff 0.005
python -B tour.py --json
```

**What changes when you move the line?** At the first [AgNi probe](periodic/results/target.json) the two lowest signed frequencies are about −0.05844 and −0.00865 THz at the smaller displacement. Both are imaginary. A magnitude cutoff of 0.005 THz flags two, the study cutoff of 0.05 flags one, and 0.06 flags zero. Only the tour’s single-point comparison changes. The recorded study and its thresholds stay fixed.

For automated review, `--json` gives the source files, manifest digest, commands and next tests. Use the full replay below before reporting a verification result.

## Run the evidence

Use Python 3.12 in a virtual environment. The installation needs a package index or a local wheelhouse. After installation the default verification runs offline on a CPU, reads the retained data and leaves the checkout unchanged. No GitHub credentials, external data, LAMMPS, Lean, GPU or cloud service is required for this path.

```sh
python -m pip install --only-binary=:all: -r requirements.txt
python -B verify.py
```

Expect exit status zero and JSON containing `"passed": true`. For independent workers use `python -B verify.py --only archive`, or replace `archive` with `periodic`, `framework` or `energy`. Each mode verifies [SHA256SUMS](SHA256SUMS) first. To run the numerical checks **and** the standalone Lean proofs with Lean 4.35.0 installed, use `python -B verify.py --lean`. Without that flag the receipt explicitly records Lean as skipped. In the Rhizo repository the Verify workflow checks both when these files change.

## Follow the evidence

* [Alloy survey](periodic/archive/README.md) includes full spectra at two force displacements for 102 related structures. The replay also reconstructs the hash of the [Lupine 1.2.0 minimum-frequency data](https://github.com/alexwelcing/lupine-rhizo/tree/b652b9cb104289e997d3ef1cd777390413b2dfbc/desktop/research/periodic). A minimum tells us if any wave is flagged. Counting exposes additional changes when both ends already have a flag.
* [Numerical method](periodic/methods.md) derives the interval test. The package contains an incorrect phase-origin result marked as failed, the correction, a regression check, fresh force instructions for the selected cases and independent rational pivot counts.
* [Framework experiment](framework/MODEL.md) defines the graph, thresholds and controls. Two local timing series gave ratios of 11.8 and 9.4 for median full-scan time divided by median reuse time. The ratios apply to this spring calculation only. Small alloy matrices often favored direct eigenvalues.
* [Energy calculator](energy/bounds.py) uses exact fractions and returns unresolved when bounds overlap. The [Lean arithmetic](energy/Endpoints.lean) and [scalar theorem](energy/PartnerFloor.lean) have distinct scopes. The independent [integer audit](energy/crosscheck.py) bypasses the three-class reduction. Both routes assume the same formula for the functional minimum. The derivation still needs independent review.
* [Sources and scope](sources.md) distinguish the upstream results, our implementations, established methods and remaining hypotheses. [Review assignments](REVIEW.md) identify inputs, decision rules and failure cases for a receiving team.

These are research experiments. The code neither changes the production engine nor publishes a new registry result. A negative mode is a result for the modeled structure and force law. Establishing a new material requires independent physics and experimental evidence.

## Attribution

Please cite Sinan Gökmen’s [vif-lean](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/CITATION.cff), the [GLN repository](https://github.com/constantterm/gln/tree/2e2c0bfdd88ec0fd0bc137d3b503558aeb2d7474), the Rhizo commit you tested and the model sources linked in each pilot. This project uses independent implementations of the mathematical ideas. The framework coordinates retain the [RASPA2 notice](framework/LICENSE-RASPA2). Rhizo [code](https://github.com/alexwelcing/lupine-rhizo/blob/b652b9cb104289e997d3ef1cd777390413b2dfbc/LICENSE), [data](https://github.com/alexwelcing/lupine-rhizo/blob/b652b9cb104289e997d3ef1cd777390413b2dfbc/LICENSE-DATA.md) and [content](https://github.com/alexwelcing/lupine-rhizo/blob/b652b9cb104289e997d3ef1cd777390413b2dfbc/LICENSE-CONTENT.md) have separate terms.

## Edition and reuse

Lupine Science · research correspondence · 31 December 2026. Prepared with AI research and production assistance. The note addresses Sinan Gökmen as a reader. It carries no implication of his authorship or endorsement. See [production and attribution](media/README.md) for the original synthetic narration and score, source files, font licenses and offline rebuild.
