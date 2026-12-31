# What can we safely skip in a materials calculation?

**[Copper methods paper](experiments/pipeline/return/Copper.pdf) · [Full Cartesian test](experiments/pipeline/return/) · [GaN](experiments/gan/) · [Seven experiments](experiments/)** · [Published benchmarks](benchmarks/) · [Reproduce from a clean copy](benchmarks/reproduce.md) · [Z1 lithium study](materials/) · [Mathematical correspondence](#where-the-count-changes) · [Review ZIP](https://raw.githubusercontent.com/alexwelcing/lupine-rhizo/refs/heads/research/vif-gln-correspondence/replication/Lupine-VIF-GLN.zip)

Sinan, the [copper study](experiments/pipeline/return/) now has a direct check on every Cartesian column and an exact minimum number of disjoint calls for each of two cell sizes. The new test passed. We retained the original archive failure because it shows how a small error in many terms can affect a product.

The [GaN experiment](experiments/gan/) asks when reducing a crystal by symmetry preserves the response we want to measure. Blind projection lost a quarter of one load-induced change in a harmonic product. Our [smallest counterexample](experiments/gan/NUMERICS.md) also shows how a local solve and a dense check can agree on a wrong determinant. The [replay](experiments/gan/REPLAY.md) lets you inspect the route taken for each structure.

Our [combined copper test](experiments/pipeline/) passed the cost criterion and narrowly missed the accuracy criterion. The same force rounding that reproduced every archived integer moved the frequency product beyond tolerance. The [seven experiments](experiments/) separate that storage effect from the analysis, the interatomic model and the decision about which material to study next.

## The published starting points

In the copper vacancy study we can separate the responses to distant perturbations and recover every requested force with nearly half as many evaluations. In lithium titanate even the right peak can give the wrong barrier if the starting structure changes.

[![Rhizo on a published copper vacancy problem, including the separate force and analysis benchmarks.](benchmarks/result.svg)](benchmarks/vacancy/)

The [Cu, Al and Ni benchmark](benchmarks/vacancy/) includes the full force comparison, limits on simultaneous probes, an independent climbing-image calculation and a [shear discrepancy](benchmarks/vacancy/response/) for review. The [lithium titanate study](benchmarks/titanate/) reproduces the simulated activation energies in a 2020 *Science* paper from archived calculations. These checks extend the materials investigation below. The original film introduces the mathematics.

# Which lithium path should Rhizo keep?

**[Read the lithium migration study](materials/README.md)** · [Compare the 23 paths](materials/paths.csv) · [Reproduce the calculations](materials/reproduce.md) · [Questions for joint review](REVIEW.md)

Two lithium paths compete for one place in a five-path calculation budget. On the initial coordinates, sampling the midpoint finds the peak on path 26 and misses a trough deep enough to change the choice. We tested the full paths, changed one group of atoms at a time on a third path and brought a Li–F contact from that material into your molecular comparison.

[![Two lithium paths exchange order under sparse sampling.](materials/paths.svg)](materials/sampling.md)

The [GLN phase calculation](materials/fourier.md) tracks periodic crowding but misses the contested path. The [VIF partner calculation](materials/molecular/) resolves the Müller energy of isolated LiF tightly at both geometries and still reverses the full CI order. Can we bound the change in approximation error across a displacement? This is the question that would help us decide when a cheaper calculation can safely rule out a candidate.

## The mathematical background

The original film and illustrated note introduce the finite models. The [new study](materials/) contains the subsequent material-specific calculations.

[![Where the count changes. A two-minute film for Sinan Gökmen on crystal inertia and the two-row Müller bound.](media/cover.png)](https://raw.githubusercontent.com/alexwelcing/lupine-rhizo/refs/heads/research/vif-gln-correspondence/replication/vif-gln/Count.mp4)

**[Download the complete review ZIP](https://raw.githubusercontent.com/alexwelcing/lupine-rhizo/refs/heads/research/vif-gln-correspondence/replication/Lupine-VIF-GLN.zip)** · **[Lean proof and audit](energy/vif/)** · [Watch the film](https://raw.githubusercontent.com/alexwelcing/lupine-rhizo/refs/heads/research/vif-gln-correspondence/replication/vif-gln/Count.mp4) · [Read the illustrated note](brief.pdf) · [Transcript and figure sources](media/transcript.md)

# Where the count changes

Sinan, your [three-electron theorem](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/lean/VifGeneral/TwoRows.lean#L99-L110) shows that the Müller functional exceeds the ground energy near unit repulsion. We asked **where the ordering first reverses**. The same determinant sign appears on both sides of the crossing. Counting the negative pivots reveals what changed.

**We found a unique crossing in your finite model and proved the ordering on both sides in Lean.** With hopping magnitude one, the least Müller energy over all physical densities of trace three is

$$
L(u)=\frac98(1+u)-\frac34(1+\sqrt{17}),\qquad
0.808240087239 < u_\star < 0.808240087240.
$$

Below contact $L$ lies strictly below the ground energy. At contact they agree. Above it a single fixed state in your three-electron sector has lower energy than every density in the comparison. [The fixed-state theorem](energy/vif/Fixed.lean) retains your quantifiers and gives an explicit choice that works from the upper endpoint through one.

[Read the proof and reproduce the audit](energy/vif/) · [Inspect the checked statements](energy/vif/AuditRhizo.lean) · [Run the short integer test](energy/verify_two_rows.py)

## The finite comparison

We imported your [partner theorem](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/lean/VifGeneral/Partner.lean#L91-L100) and used the reference density of 3/8 and zero penalty from your [comparison code](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/python/mueller_circles.py#L89-L106). The same density attains the minimum throughout the interval. The set of minimizers changes at unit repulsion.

| Question | Lean result | Independent check |
|---|---|---|
| Is the minimizing density admissible? | [The matrix minimum](energy/vif/Minimum.lean) uses the positive square root, trace and Pauli bound. | [Exact quadratic identity](energy/identity.py) |
| When does equality hold? | [Necessary and sufficient conditions](energy/vif/Equality.lean) separate the pair amplitudes from the site charges. | [Same occupations, different energies](energy/identity.md#a-test-with-identical-occupations) |
| Does the comparison survive all 56 occupations? | [The full ordering](energy/vif/Fock.lean) applies to every complex state on the ordered triples. | [Integer inertia](energy/crosscheck.md) in a different orbital order |

**A separate question for the finite model.** If we let the two rows have slightly different hopping strengths, does the shared minimizing root persist? The fixed-state argument needs an affine energy difference. The proof of equality uses the equal hopping amplitudes. Separating those assumptions would tell us which part of the result might transfer.

This is an independent extension submitted here for review. The result concerns a finite Hamiltonian. We make no claim about the continuum problem or priority.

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

Expect exit status zero and JSON containing `"passed": true`. For independent workers use `python -B verify.py --only archive`, or replace `archive` with `experiments`, `benchmarks`, `materials`, `periodic`, `framework` or `energy`. Each mode verifies [SHA256SUMS](SHA256SUMS) first. To run the numerical checks **and** the standalone Lean proofs with Lean 4.35.0 installed, use `python -B verify.py --lean`. Without that flag the receipt explicitly records Lean as skipped. The new matrix proof has its own dependency on the pinned VIF checkout. Follow [the setup instructions](energy/vif/README.md#reproduce) and run `python -B verify.py --lean --vif PATH_TO_VIF_LEAN`. Without that second flag `vif_matrix` reads `skipped`.

## Follow the evidence

* [Experiment ledger](experiments/ledger.json) records the scope, population and local protocols for seven comparisons. Use [the decision guide](experiments/) to tell a faithful replay from a successful scientific test.

* [Alloy survey](periodic/archive/README.md) includes full spectra at two force displacements for 102 related structures. The replay also reconstructs the hash of the [Lupine 1.2.0 minimum-frequency data](https://github.com/alexwelcing/lupine-rhizo/tree/b652b9cb104289e997d3ef1cd777390413b2dfbc/desktop/research/periodic). A minimum tells us if any wave is flagged. Counting exposes additional changes when both ends already have a flag.
* [Numerical method](periodic/methods.md) derives the interval test. The package contains an incorrect phase-origin result marked as failed, the correction, a regression check, fresh force instructions for the selected cases and independent rational pivot counts.
* [Framework experiment](framework/MODEL.md) defines the graph, thresholds and controls. Two local timing series gave ratios of 11.8 and 9.4 for median full-scan time divided by median reuse time. The ratios apply to this spring calculation only. Small alloy matrices often favored direct eigenvalues.
* [Energy calculator](energy/bounds.py) uses exact fractions and returns unresolved when bounds overlap. The [Lean arithmetic](energy/Endpoints.lean) and [scalar theorem](energy/PartnerFloor.lean) have distinct scopes. The independent [integer audit](energy/crosscheck.py) bypasses the three-class reduction. Both routes use the same formula for the minimum. The [matrix proof](energy/vif/Minimum.lean) derives it directly from the upstream functional.
* [Sources and scope](sources.md) distinguish the upstream results, our implementations, established methods and remaining hypotheses. [Review assignments](REVIEW.md) identify inputs, decision rules and failure cases for a receiving team.

These are research experiments. The code neither changes the production engine nor publishes a new registry result. A negative mode is a result for the modeled structure and force law. Establishing a new material requires independent physics and experimental evidence.

## Attribution

Please cite Sinan Gökmen’s [vif-lean](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/CITATION.cff), the [GLN repository](https://github.com/constantterm/gln/tree/2e2c0bfdd88ec0fd0bc137d3b503558aeb2d7474), the Rhizo commit you tested and the model sources linked in each pilot. The matrix proof imports the upstream VIF declarations. The Python experiments use independent implementations. The framework coordinates retain the [RASPA2 notice](framework/LICENSE-RASPA2). Rhizo [code](https://github.com/alexwelcing/lupine-rhizo/blob/b652b9cb104289e997d3ef1cd777390413b2dfbc/LICENSE), [data](https://github.com/alexwelcing/lupine-rhizo/blob/b652b9cb104289e997d3ef1cd777390413b2dfbc/LICENSE-DATA.md) and [content](https://github.com/alexwelcing/lupine-rhizo/blob/b652b9cb104289e997d3ef1cd777390413b2dfbc/LICENSE-CONTENT.md) have separate terms.

## Edition and reuse

Lupine Science · research correspondence · edition 1.3 · 31 December 2026. Prepared with AI research and production assistance. The note addresses Sinan Gökmen as a reader. It carries no implication of his authorship or endorsement. See [production and attribution](media/README.md) for the original synthetic narration and score, source files, font licenses and offline rebuild.
