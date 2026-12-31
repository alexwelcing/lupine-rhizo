# The faster copper calculation that missed its accuracy target

**[New independent comparison and four-page paper](return/)** · [Full Cartesian replay](return/REPLAY.md) · [Proof of the call-count minima](return/certificate/)

The original outcome below is unchanged. The later two-size study evaluated every Cartesian displacement in full precision and verified the frequency factors for both sizes.

[Experiment index](../) · [Original rules](PROTOCOL.md) · [Aborted attempt](RESTART.md) · [Timing records](data/trials.json) · [Precision experiment](STORAGE.md) · [Spectra and storage results](data/storage.json)

**The cost test passed. The joint test failed.** For a copper vacancy in a cell with 863 atoms, the median time from two stationary structures to a harmonic frequency factor fell from **4.546 s to 2.647 s**. The new calculation agreed closely with a fresh full eigenspectrum. Its relative difference from the original archive narrowly exceeded the required $10^{-7}$. Even the sequential control missed. Reapplying the archive’s rounding rule to fresh sequential forces reproduces the discrepancy.

## What the measurement includes

Start from the [same minimum and saddle](../../benchmarks/vacancy/states/Cu6.json) of the Mishin Cu01 model in a periodic box six conventional cells across. The known vacancy is an established numerical example. It is not a new defect prediction.

The clock starts after coordinates are loaded and calculators created. It covers fresh reference forces, identifying symmetry, planning, every displaced force, expanding the signed Cartesian differences, symmetrization, translation correction, determinant evaluation, negative-mode solution and the final [Vineyard prefactor](../../benchmarks/vacancy/harmonic.md). Files, comparison with the stored results, finding the hop and relaxing the structures are outside the clock. No trajectories are timed. Both solvers use Lanczos and the same inertia checks.

**Both controls already exploit crystal symmetry.** We retain one seed per orbit of signed Cartesian displacements. The sequential method runs all 167 minimum seeds and 755 saddle seeds separately. The packed method uses 84 and 391 groups. Each method adds two undeformed references. For a group, we move an equivalent signed site when its force mask is disjoint from those already in use, then rotate its force change back into the seed convention. We never split two overlapping force outputs in this test. The [Walsh and single-flip tests](../coded/) use different, disordered cells.

### All four combinations

Each row represents five runs on a shared machine using one CPU thread. The first four method orders are cyclic shifts of a seeded shuffle, followed by a fresh shuffle. Seconds are wall times, with the median process time at right.

| Force collection and analysis | Calls | 1 | 2 | 3 | 4 | 5 | Median | CPU |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Sequential, unblocked | 924 | 4.622 | 4.541 | 4.899 | 3.896 | 4.546 | **4.546** | 4.501 |
| Sequential, orbit rows | 924 | 4.012 | 4.026 | 4.014 | 4.449 | 5.460 | 4.026 | 4.003 |
| Packed, unblocked | 477 | 3.751 | 3.114 | 3.026 | 2.967 | 4.424 | 3.114 | 3.105 |
| Packed, orbit rows | 477 | 2.461 | 2.429 | 2.670 | 2.647 | 2.906 | **2.647** | 2.634 |

The combined route won all five rounds against each alternative. Ratios of medians were **1.717×** against the primary comparator, 1.521× against sequential with orbit rows, and 1.176× against packing alone. The primary CPU ratio was 1.709×. Packing saved 447 of 924 calls (48.4%). A faster analysis alone lost to the primary comparator in rounds 4 and 5. These observations characterize one known pair of structures. Single-stage ratios from other cells cannot be multiplied into this measurement.

**Stopped run.** The [initial implementation](RESTART.md) assumed group element zero was the identity. Inversion comes first at the minimum. A proposed pair shared output sites and the guard stopped the run. We kept the original rule, explicitly searched for the identity and began a new five-round series. The first attempt has no completed pair and contributes no timing evidence. The [verifier](verify.py) reconstructs the failed pair and tests for the actual identity.

## The error budget

The raw records contain 922 signed probe responses with 2,589 components each. Every timing repeat of the same collection scheme matched the recorded matrix digests. Across both states the largest response difference between the two methods was $1.77\times10^{-14}$ eV/Å or less.

| Quantity | Limit | Observed maximum | Decision |
|---|---:|---:|---|
| Force change against either reference, eV/Å | 10⁻⁸ | 5.008 × 10⁻¹² | Pass |
| Absolute log-product difference against archive | 10⁻⁶ | 1.664 × 10⁻⁷ | Pass |
| Relative prefactor difference against archive | 10⁻⁷ | **1.09343 × 10⁻⁷** | **Miss** |
| Relative difference against new unrounded full spectra | Diagnostic | 1.683 × 10⁻¹¹ | Follow-up only |

The original grid stores each force change to the nearest $10^{-11}$ eV/Å. Rounding the new sequential probes matches **all 2,387,058 archived integers**. The packed probes differ at four rounding boundaries. Using an orthogonal translation projection and full eigenspectra gives the following results.

| Source | Sequential, THz | Packed, THz |
|---|---:|---:|
| Full floating-point probes | 4.307150167434 | 4.307150167499 |
| Rounded to original grid | 4.307150638385 | 4.307150576617 |
| Finer binary grid | 4.307150167424 | 4.307150167505 |

The old reference is 4.307150638383 THz. The sequential rounding effect alone is $1.09342\times10^{-7}$ relative. Small changes in many curvatures can accumulate in a product. This numerical discrepancy has no demonstrated implication for experimental accuracy.

## How finely must we retain force changes?

We derived and tested a conservative storage rule after seeing the discrepancy. Let $t$ be the force grid spacing and $h$ the displacement. Rounding each signed response to its nearest grid value changes a Cartesian Hessian entry by at most $t/(2h)$ after centered differencing. The signed permutations preserve entrywise errors. Symmetrization and orthogonal translation correction cannot increase the Frobenius norm. At dimension $d$ the operator norm error is at most

$$
\delta=\frac{d\,t}{2h}.
$$

Suppose every absolute eigenvalue of both unrounded, translation-corrected matrices is at least $g>\delta$. Eigenvalue perturbation by at most $\delta$ preserves the sign counts. Each positive logarithm changes by at most $-\log(1-\delta/g)$. Each state contributes at most $d$ terms with weight one half. Consequently

$$
\left|\frac{\widetilde{\nu}}{\nu}-1\right|
\le \exp\!\left[-d\log(1-\delta/g)\right]-1.
$$

The prefactor uses the same mass in both calculations. This bound covers response quantization in exact arithmetic, conditional on the gap. It excludes force model bias, stencil error, uncertain structures and floating-point eigensolver error.

We required $g=0.25$ eV/Å² and checked fresh gaps above 0.277 in both states. For $d=2589$ and $h=0.001$ Å, the first binary grid budgeting less than $5\times10^{-8}$ relative was $2^{-58}$ eV/Å. Its estimate is $4.6511\times10^{-8}$. The measured change was at most $2.274\times10^{-12}$ including the diagonalization. The [implementation](storage.py) checks signed 64-bit range and declines if no permitted grid is sufficient. This conservative spacing can require almost full precision. We measured no storage or throughput advantage from it.

**Practical conclusion.** Use unrounded forces for acceptance tests. If quantization is necessary, record the force resolution, displacement, gap evidence and permitted observable error together. Near a soft mode, withhold the certificate if the gap cannot be established.

## Reproduce

From this directory `python -B verify.py` rebuilds the schedules, checks the raw response arrays, repeats all four analyses once and audits the paired records. Add `--deep` to diagonalize all twelve matrices in the storage comparison. The archived states and code for symmetry transport are shared between methods.

To repeat the experiment, use the [Linux simulation environment](../coded/README.md#reproduce). Replace CPU 4 with an available CPU. Use a new directory.

```sh
work=$(mktemp -d)
python -B ../../benchmarks/vacancy/fetch.py "$work/tables"
taskset -c 4 python -B measure.py "$work/tables" "$work/run"
python -B storage.py "$work/run" > "$work/run/storage.json"
python -B verify.py "$work/run" --deep
```

Study sequence, effect sizes and numerical thresholds apply to this implementation. The public papers supply physical methods and reference inputs. They make no claims about these timings.
