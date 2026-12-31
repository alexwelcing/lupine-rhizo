# Which levels cross the line?

**Can we skip a calculation if both ends of a path look safe?** In one silver-nickel simulation both endpoints had zero flagged vibrations. The midpoint had two. That observation led us to test when counting levels can guide the next simulation, when it can save work and when it should stop us from accepting an energy estimate.

[Read the illustrated guide](brief.pdf) · [Run the examples](#try-it-with-standard-python) · [Assign independent reviews](REVIEW.md) · [Check sources and assumptions](sources.md)

![Two levels start and end at 2. One falls below the cutoff of 1 between one quarter and three quarters of a period. It touches the line at both boundaries.](levels.svg)

*An exact teaching example, in dimensionless units.* Set the coupling to $x=1-\cos(2\pi t)$. The levels are $2-x$ and $2+x$. Count those **strictly below 1**. Equal endpoint counts leave the middle open. A level exactly on the line contributes zero to that count. If measurement uncertainty spans the line, report the decision as unresolved.

<details>
<summary><strong>Do the algebra by hand</strong> · How periodic translations and elimination meet</summary>

A translated copy contributes a phase. Two opposite shifts give a cosine because their imaginary parts cancel. Use that cosine in the coupling above. Subtract the threshold from the diagonal of a two-coordinate matrix.

$$
M(t) - I =
\begin{pmatrix}
1 & x \\
x & 1
\end{pmatrix}.
$$

The quadratic form is $a^2+2xab+b^2=(a+xb)^2+(1-x^2)b^2$. Eliminating the first coordinate leaves the coefficient $1-x^2$. Since $x$ is nonnegative, the coefficient is negative exactly when $x>1$. At the midpoint $x=2$, so the original matrix has one level below 1. [Lean checks the identity and sign test](Threshold.lean) for integer-scaled inputs.

In a real periodic force calculation the coupling becomes a matrix of forces between translated cells. [GLN’s phase identity](https://github.com/constantterm/gln/blob/2e2c0bfdd88ec0fd0bc137d3b503558aeb2d7474/ForMathlib/Analysis/Fourier/Torus.lean#L116-L136) explains how to combine those contributions at a wavevector. Sinan Gökmen’s [Valency Interaction Formula research](https://github.com/SinanGokmen/vif-lean/tree/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd) connects elimination to inertia, the numbers of negative, zero and positive eigenvalues. The [Müller preprint](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/paper/main.pdf) motivates the third, separate test of energy ordering. That test uses inertia without requiring a periodic wave.

</details>

## Choose a research question

| Decision | What the replay establishes | Where the shortcut breaks |
|---|---|---|
| [A · Where to sample in AgNi](periodic/) | A uniform scan missed two narrow intervals with one mode beyond the cutoff. Targeted force calculations found both. | [The probes are nearly mirror images](periodic/symmetry.md). Nearby reflected points can have different counts in the Fourier model. Keep both calculations and treat them as one correlated test. |
| [B · What to reuse in IRMOF-1](framework/) | A reusable interior with 294 coordinates and a 24-coordinate interface matched all 256 direct counts on a spring model. | [Adding 24 weak contacts](framework/stress.md) changed 14 of 32 counts in a separate stress test. One partition still needed all eight full solves despite 24 successful reductions. |
| [C · When a proposed lower bound fails](energy/) | An exact calculation on 56 states finds zero levels below the proposed Müller minimum at 0.808240087239 and four at 0.808240087240. | [Both determinants are positive](energy/crosscheck.md). Their signs hide the change. The physical interpretation depends on the [derivation of the minimum](energy/transition.md). |

**What to test next.** For A, reserve an unseen alloy family and compare misses at equal force budgets. For B, replace the springs with independently validated force constants. For C, check the allowed densities and the construction that attains the proposed minimum. The [review guide](REVIEW.md) gives each team a command, an expected observation, a reason to reject the shortcut and a common return format.

## Get just this directory

If you have the ZIP, extract it and open its top-level directory. To fetch just the research folder from GitHub, use the review branch. Record the printed revision with your results.

```sh
git clone --filter=blob:none --sparse --depth 1 --branch research/vif-gln-handoff https://github.com/alexwelcing/lupine-rhizo.git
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

Expect exit status zero and JSON containing `"passed": true`. For independent workers use `python -B verify.py --only archive`, or replace `archive` with `periodic`, `framework` or `energy`. Each mode verifies [SHA256SUMS](SHA256SUMS) first. To run the numerical checks **and** the standalone arithmetic checks with Lean 4.35.0 installed, use `python -B verify.py --lean`. Without that flag the receipt explicitly records Lean as skipped. In the Rhizo repository the Verify workflow checks both when these files change.

## Follow the evidence

* [Alloy survey](periodic/archive/README.md) includes full spectra at two force displacements for 102 related structures. The replay also reconstructs the hash of the [Lupine 1.2.0 minimum-frequency data](https://github.com/alexwelcing/lupine-rhizo/tree/b652b9cb104289e997d3ef1cd777390413b2dfbc/desktop/research/periodic). A minimum tells us if any wave is flagged. Counting exposes additional changes when both ends already have a flag.
* [Numerical method](periodic/methods.md) derives the interval test. The package contains an incorrect phase-origin result marked as failed, the correction, a regression check, fresh force instructions for the selected cases and independent rational pivot counts.
* [Framework experiment](framework/MODEL.md) defines the graph, thresholds and controls. Two local timing series gave ratios of 11.8 and 9.4 for median full-scan time divided by median reuse time. The ratios apply to this spring calculation only. Small alloy matrices often favored direct eigenvalues.
* [Energy calculator](energy/bounds.py) uses exact fractions and returns unresolved when bounds overlap. The [Lean companion](energy/Endpoints.lean) checks arithmetic steps. The independent [integer audit](energy/crosscheck.py) bypasses the three-class reduction. Both routes assume the same formula for the functional minimum. The derivation still needs independent review.
* [Sources and scope](sources.md) distinguish the upstream results, our implementations, established methods and remaining hypotheses. [Review assignments](REVIEW.md) identify inputs, decision rules and failure cases for a receiving team.

These are research experiments. The code neither changes the production engine nor publishes a new registry result. A negative mode is a result for the modeled structure and force law. Establishing a new material requires independent physics and experimental evidence.

## Attribution

Please cite Sinan Gökmen’s [vif-lean](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/CITATION.cff), the [GLN repository](https://github.com/constantterm/gln/tree/2e2c0bfdd88ec0fd0bc137d3b503558aeb2d7474), the Rhizo commit you tested and the model sources linked in each pilot. This project uses independent implementations of the mathematical ideas. The framework coordinates retain the [RASPA2 notice](framework/LICENSE-RASPA2). Rhizo [code](https://github.com/alexwelcing/lupine-rhizo/blob/b652b9cb104289e997d3ef1cd777390413b2dfbc/LICENSE), [data](https://github.com/alexwelcing/lupine-rhizo/blob/b652b9cb104289e997d3ef1cd777390413b2dfbc/LICENSE-DATA.md) and [content](https://github.com/alexwelcing/lupine-rhizo/blob/b652b9cb104289e997d3ef1cd777390413b2dfbc/LICENSE-CONTENT.md) have separate terms.
