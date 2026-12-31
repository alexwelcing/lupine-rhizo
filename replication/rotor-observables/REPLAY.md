# Reproduce the study

[Start here](README.md) · [Mathematical method](METHODS.md) · [Proof rebuild](theory/README.md) · [Demonstration](PRESENT.md)

## Run offline after installing the numerical dependencies

Start in the extracted `Rhizo-Hidden-Crossing` directory or in `replication/rotor-observables`. The tested environment was Python 3.12 on Linux. A clean virtual environment outside the study directory keeps the files intact. The integer verifier uses gmpy2 when available. Its Python integer fallback can be substantially slower.

```sh
python3.12 -m venv ../rhizo-replay
. ../rhizo-replay/bin/activate
python -m pip install --only-binary=:all: -r requirements.txt
python -B verify.py
```

A successful run prints `"replay": "passed"`. For a shorter first pass, `python -B verify.py --quick` skips the exact nitrogen and carbon covers, extra carbon controls and enumeration of all 4,096 H/D patterns. Only the full replay should report both carbon orders and `exact_15N_cover_checked` true. The integer ranking checks use up to three worker processes. Allow several minutes. File integrity alone can be checked with `sha256sum -c SHA256SUMS`.

| Evidence | What the replay checks |
|---|---|
| [Design](DESIGN.md), [decision](decision.json), [contacts](certificate.json) | Repeats all endpoint comparisons. Recomputes integer leading-minor signs and rational isolating intervals. |
| [Transfers](transfer.json), [curves](curves.json), [H/D enumeration](aligned.json) | Compares the direct and sector problems, tests the alternative orientation and force models, recomputes zero-point differences and carbon-aligned patterns. |
| [Count grid](counts.json), [timings](timing.json) | Checks all three isotope controls against dense counts. Recalculates medians from the recorded trials without retiming the machine. |
| [Nitrogen bounds](avoidance.json), [carbon bounds](ranking.json) | Checks every interval and witness with integer arithmetic. Recomputes the two carbon orders. |
| [Carbon](carbon.json), [projections](response.json), [comparison](challenge.json) | Recalculates first-order estimates, two- and six-vector predictions, grid refinements and full coupled reference spectra. |
| [Formal receipt](theory/audit.json) | Verifies the local Lean source hashes and recorded axiom lists, then checks signs against the endpoint hypotheses. The offline flags `reran_lean` and `checked_upstream_source` are false by design. Follow [the separate instructions](theory/README.md) to fetch the pinned sources and invoke Lean. |
| [IR](infrared/README.md), [PBE](pbe/README.md) | Reprocesses the raw calculations, checks five deliberately corrupted IR records and runs the PBE tests. This reuses electronic outputs. |

The manifest covers distributed files other than itself. A checksum identifies a version within this distribution. It offers no external timestamp or proof of origin. The [design](https://github.com/alexwelcing/lupine-rhizo/commit/3a41fd28b774435557a88362d57240084cff5afc), [endpoint choice](https://github.com/alexwelcing/lupine-rhizo/commit/dc492588cb7d71c4c02801df842cb0564e6e1dac), [count comparison](https://github.com/alexwelcing/lupine-rhizo/commit/1419d2cd7fc21fd59a6bf96f00cf98dd2a2c1d5e), [PBE forecast](https://github.com/alexwelcing/lupine-rhizo/commit/7a3b9fd60cc03ebced01ff78f61d92780c1c0283), [first carbon forecast](https://github.com/alexwelcing/lupine-rhizo/commit/dc93fe9f199b64c1b21a48b043afda94760f27de) and [revised predictions](https://github.com/alexwelcing/lupine-rhizo/commit/a80f614c775e9d8f66f3ebaf9443fa361f1b2783) are local experimental records in the branch history. None is an external preregistration.

## Repeat the timing comparison

Use one available CPU on Linux, with an unused output filename. The saved schedule warms up each method, then uses every permutation of the three methods once. The timed work begins with a projected Cartesian stiffness and two mass vectors. It includes forming the shifted matrices, passive solves where needed, and all 1,001 counts. The benchmark excludes file reading, electronic calculations, construction of the original Hessian, proof checks, matching of levels and output. A changed result on another machine should be reported alongside the original.

```sh
export OPENBLAS_NUM_THREADS=1 OMP_NUM_THREADS=1 MKL_NUM_THREADS=1
export BLIS_NUM_THREADS=1 NUMEXPR_NUM_THREADS=1
cpu=$(python -c 'import os; print(min(os.sched_getaffinity(0)))')
taskset -c "$cpu" python -B reduction.py ../new-timing.json
```

## Repeat the electronic calculations

Use the same thread settings. [The parent archive](https://github.com/alexwelcing/lupine-rhizo/tree/9cd4792fb68deb90b9d0788c77209e9152eaff54/replication/molecular-rotors) provides the original GFN2 stencils. Its [instructions](https://github.com/alexwelcing/lupine-rhizo/blob/9cd4792fb68deb90b9d0788c77209e9152eaff54/replication/molecular-rotors/REPLAY.md) cover fresh GFN2 calculations. From a repository checkout the following extracts those originals and runs both GFN1 optimizations and direct gradient stencils. From a standalone ZIP, omit `--archive ../molecular-rotors` to regenerate GFN1 only. The original GFN2 arrays needed to verify the study are already in the ZIP.

```sh
python -m pip install --only-binary=:all: -r electronic.txt
python -B collect.py ../new-inputs --archive ../molecular-rotors --gfn1
```

For a new electronic run compare coordinates, gradient arrays and residuals numerically. Both original GFN2 optimizations and the first GFN1 optimization reported precision loss. The recorded maximum forces were 5.94 × 10⁻⁷, 1.11 × 10⁻⁶, 4.24 × 10⁻⁷ and 8.56 × 10⁻⁸ eV/Å respectively. See [GFN2 termination records](inputs/electronic.json) and [GFN1 records](inputs/gfn1.json). The distributed integer models are fixed to avoid platform-dependent rounding ties. New geometries require new integer matrices and new certificates.

The [dipole](infrared/README.md) and [PBE](pbe/README.md) subdirectories document their own fresh electronic reruns. Use a separate environment for PySCF. To regenerate the manuscript, install ReportLab 4.4.9 and the DejaVu Sans, Sans Bold, Sans Mono and Serif fonts. Set `DEJAVU_DIR` to their directory if needed, then run `python -B paper.py ../review.pdf`. Use a copy when running individual scripts that regenerate archived JSON outputs.
