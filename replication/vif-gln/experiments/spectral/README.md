# How much time does symmetry save on a vacancy prefactor?

**The 2,047-atom copper case passed the predeclared test.** Computing the Vineyard frequency factor from the two prepared Hessians took 1.194 s with representative rows and 5.394 s with a stronger unblocked solver. This gives **4.52×** the throughput in this kernel on one CPU core. All five pairs favored representative rows. All fifteen pairs at 255 atoms favored the unblocked solver.

[Primary plan](PROTOCOL.md) · [Raw measurements](records/) · [Implementation](fast.py) · [Original harmonic analysis](../../benchmarks/vacancy/harmonic.md) · [Verification](verify.py)

## What changed

The [earlier benchmark](../../benchmarks/vacancy/harmonic.md) used a dense direct subset solve to extract a single unstable eigenvalue. That step can dominate the unblocked calculation. We replaced it with an iterative solve and reran the original eight-sector method against this comparator. On Cu8 the original sectors now give **1.41×** against the faster comparator. The earlier 6.78× measured a different comparison.

We also changed how we form the eight blocks. A signed permutation group lets us compute one averaged row per coordinate orbit and recover all eight projections from those rows. We measure discarded coupling while averaging. Both new paths use the same unstable-mode solver and determinant check. The original path remains unchanged.

## Six cells, five paired rounds each

Median wall seconds per minimum and saddle pair. The ratio divides the unblocked median by the new orbit median. Wins count rounds where the new method was faster than the unblocked one.

| Cell | Atoms | Original sectors | Unblocked + Lanczos | Orbit rows + Lanczos | Ratio | Wins |
|---|---:|---:|---:|---:|---:|---:|
| Cu 4³ | 255 | 0.0616 | 0.0216 | 0.0338 | 0.64× | 0/5 |
| Al 4³ | 255 | 0.0582 | 0.0197 | 0.0318 | 0.62× | 0/5 |
| Ni 4³ | 255 | 0.0623 | 0.0200 | 0.0335 | 0.60× | 0/5 |
| Cu 5³ | 499 | 0.2016 | 0.1297 | 0.0721 | 1.80× | 5/5 |
| Cu 6³ | 863 | 0.6701 | 0.6852 | 0.2772 | 2.47× | 5/5 |
| **Cu 8³** | **2,047** | **3.8346** | **5.3944** | **1.1936** | **4.52×** | **5/5** |

The predeclared Cu8 criterion was a ratio of at least 1.20 and at least four wins. Cu8 paired wall ratios were 4.30, 4.84, 5.19, 3.73 and 4.71. The process CPU ratio of medians was 4.69. Five rounds on a shared host measure repeatability on these inputs. The rounds provide no independent material samples. The crossover between Cu4 and Cu5 is specific to these implementations and this machine.

The Cu8 frequency factor is 4.33151326 THz for the archived model at 0.001 Å displacement. Across all 90 measured calls the largest relative discrepancy from the archived full-spectrum factors was below 5.46 × 10⁻¹². The largest absolute log-sum discrepancy from the archived block eigenspectra was below 1.82 × 10⁻¹². The largest measured unit-vector residual was below 6.64 × 10⁻¹² eV/Å². Residuals for the orbit method refer to its projected block. The separate discarded-coupling check covers symmetry reduction. Nickel remains a numerical test because of its [displacement sensitivity](../../benchmarks/vacancy/sensitivity.json).

## Scope of the clock

Each method receives the same pair of dense, symmetric, translation-corrected Hessians rebuilt from [archived Cartesian responses](../../benchmarks/vacancy/responses/). The clock includes symmetry identification, basis generation, symmetry checks and block construction where applicable, then factorization, single negative eigenvalue extraction and the final frequency ratio. Common file reads, reconstruction, acoustic projection and independent spectral diagnostics are outside the timer. The results concern this analysis stage. Force calls, relaxation, sparse methods, GPUs, physical accuracy and end-to-end simulation require separate comparisons.

The timing design uses one pinned CPU, numerical libraries requested to use one thread, all three paths warmed on Cu4, then five rounds per case with method order shuffled from seed 8051. The [setup record](records/setup.json) contains library versions and input digests. The plan was recorded locally before the primary run after earlier results were known.

## Where the gain came from

A [secondary experiment](ABLATION.md) crossed the two sector assemblies with both eigensolvers after the primary measurements were known. We ran three additional paired rounds on Cu8. The [12 extra measurements](records/ablation.jsonl) are separate from the primary timing test.

| Assembly | Direct solver, median wall s | Lanczos, median wall s |
|---|---:|---:|
| Original | 5.366 | 5.281 |
| Representative rows | 1.911 | 1.237 |
| Original divided by representative | 2.81× | 4.27× |

**Assembly matters with either solver.** Representative rows won every paired assembly comparison. The corresponding process CPU ratios were 2.83× and 3.67×. The solver change alone was more ambiguous. For the original assembly the direct-to-iterative ratio was 1.02× by wall time and 0.99× by CPU time. Host load varied substantially during these three rounds. The size of an isolated solver gain remains uncertain.

## What the mathematics protects

[The derivation](mathematics.md) explains how to recover each block, measure every discarded cross-sector term and use the determinant sign before removing one unstable mode. A separate exploratory argument bounds the exact-arithmetic change in log frequency by a term quadratic in the discarded norm divided by the gap. The gap check uses independently computed spectra and must accompany an application to a new material. A run that fails the symmetry or inertia hypotheses must stop and be investigated.

The [full replay](records/replay.json) diagonalized all twelve dense Hessians and compared their spectra with the corresponding projected calculations. The largest absolute eigenvalue discrepancy was below 2.24 × 10⁻¹³ eV/Å². The largest entrywise change between the two block constructions was below 7.11 × 10⁻¹⁵ eV/Å². The largest discrepancy in a positive log sum against fresh full spectra was below 1.10 × 10⁻¹¹. These checks share the archived reconstructed inputs. Their agreement establishes arithmetic consistency for these matrices. It leaves errors in the underlying force model unresolved.

## Reproduce

Run from this directory with Python 3.12, NumPy 2.6.0 and SciPy 1.18.1. All inputs for verification ship with this branch. The offline commands use an existing environment.

```sh
python -B verify.py
python -B verify.py --deep
```

The first command checks the digests, ordering, reconstructed frequencies, tolerances and timing ratios. It recomputes the three 255-atom cases, tests deliberately damaged inputs and evaluates two synthetic perturbations. The second adds the larger dense eigenspectra. Allow several GB of free RAM for Cu8.

The JSON field `passed` reports verification integrity. The independent Boolean `cu8_timing_target_met` reports the throughput test. The code reports a valid slower run as a missed performance target.

For new measurements choose an allowed CPU and a fresh output directory. On Linux, for example, with logical CPU 3 available, run

```sh
taskset -c 3 python -B benchmark.py fresh
taskset -c 3 python -B ablation.py fresh/ablation.jsonl
python -B verify.py --records fresh
```

The ablation command is optional for fresh records. Runs use exclusive creation to preserve earlier data. Timings will vary with hardware, numerical libraries and CPU contention. The next performance comparison should include a solver exploiting short-range force sparsity before acoustic projection, along with a test on a lower-symmetry material where the projection may need to be rejected.
