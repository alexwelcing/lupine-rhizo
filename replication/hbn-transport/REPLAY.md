# From heat records to the reported comparisons

[Study](README.md) · [Model and estimators](TRANSPORT.md) · [Trace index](runs.csv) · [Manifest](SHA256SUMS)

Keep `hbn-transport` and the [preceding hBN study](../hbn/) side by side. The downloadable archive contains both, including the force arrays, experimental reconstructions, proofs and licensing records. Commands below run in `hbn-transport`. Use a clean copy and an empty output directory outside both studies.

## Offline replay

The analysis used CPython 3.12 on Linux. Only environment setup needs the network.

```sh
python3.12 -m venv ../hbn-env
. ../hbn-env/bin/activate
python -m pip install -r requirements.txt
export OPENBLAS_NUM_THREADS=1 MKL_NUM_THREADS=1 OMP_NUM_THREADS=1
unset HBN_ROOT RHIZO_HBN
python -B verify.py > ../verification.json
python -B verify.py --full --workers 4 > ../verification-full.json
```

Both modes check both manifests, run the numerical unit suites, verify the [mask premises](theory/premises.py), reconstruct initial mass hashes, validate the stricter [geometry audit](guard_report.json), analyze every trace, compare the CSV, repeat the [independent thermal analysis](INDEPENDENT.md), refit the experimental transient for the [sensitivity test](resolution.json) and verify spectral summaries from all stored cubic grids. The verifier also regenerates the [results supplement](TABLES.md) with [tables.py](tables.py). The default also recomputes the smallest scattering mesh and a subset of the large-cell domain spectra. The full option additionally regenerates all four cubic grids, the complete small-cell [linewidth test](spectra/) and all 688 [large-cell eigensolves](domains/). Use a single BLAS thread for the small matrices. The full command runs up to four independent tasks at once. Omit the workers option for serial replay. Numeric checks permit small floating differences. A successful replay reports `"offline_replay": "passed"`. The separate field `primary_decision` evaluates the specified scientific criteria.

Neither option restarts dynamics. [Lean compilation](theory/#replay), [the earlier hBN study](../hbn/REPLAY.md), the independent force checks below and fresh trajectories are separate operations. The PDF uses ReportLab 4.4.9, NumPy and DejaVu Sans, Sans Bold, Serif and Sans Mono TTF fonts. Set `DEJAVU_DIR` if the font directory differs.

```sh
python -m pip install reportlab==4.4.9
python -B paper.py ../OrderAndHeat.pdf
```

## Read a trajectory

Each file in [traces](traces/) is gzipped ASCII. The name encodes panel, zero-based run number and arm. The header lists $n_x$, $n_y$, lattice spacing (Å), strip width (columns), step (fs), damping time (fs), warm and cold setpoints (K), random seed, steps per block, number of blocks and harmonic flag, followed by the SHA-256 digest of the ordered little-endian float64 mass vector. [protocol.py](protocol.py) reconstructs every vector, with B first then N, and column index varying fastest within a row. There are 26 rows of 3 ps per run.

| Zero-based columns | Units | Contents |
|---|---|---|
| 0 | index | 0–1 equilibration, 2–5 driven settling, 6–25 production |
| 1, 2 | eV | Signed heat increments into the sheet from the hot and cold baths |
| 3 | eV | Change in total sheet energy in this block |
| 4, 5 | Å | Running maxima of relative neighbor displacement and first-neighbor distance |
| 6 | Å | Running minimum of explicitly inspected second-neighbor distances |
| 7 onward | K | Time-averaged kinetic temperatures in successive columns |

[The CSV](runs.csv) reports one row per trajectory. `k`, `first` and `last` are apparent conductivities for production and its two halves. `power` is the average of hot input and cold output for **both** paths, in eV/ps. `hot`, `cold` and `drift` are signed rates in the same units. `imbalance` and `integration` divide the signed heat sum and the residual energy rate after subtracting that sum, respectively, by `power`. The first is sensitive to physical energy storage as well as numerical drift. `peak_balance_residual` gives the largest absolute block residual in eV over all 26 rows. `gw` is one-path conductance per width. `temp`, `th` and `tc` give mean temperatures over the full sheet, hot strip and cold strip in kelvin. [transport.json](transport.json) includes the temperature profiles, pairing, diagnostics, seed counts, absolute and relative contrasts. Interval arrays are estimate, lower limit, upper limit.

## Rebuild the dynamics

The reference executable was built locally from [sheet.cpp](sheet.cpp) using GCC 14.2, libstdc++ and glibc on x86-64 Linux with AVX-512. Only source and data are distributed. With the numerical environment active, run

```sh
g++ -std=c++17 -O3 -march=native -mprefer-vector-width=512 -ffast-math -fopenmp-simd sheet.cpp -o ../sheet
python -B bloch_oracle.py ../sheet > ../bloch-check.json
mkdir ../fresh
python -B protocol.py ../sheet ../fresh --workers 4
python -B protocol.py ../sheet ../fresh --workers 4 --challenge
python -B protocol.py ../sheet ../fresh --workers 4 --mosaic
python -B transport.py ../fresh ../runs.csv > ../transport.json
python -B independent.py ../fresh > ../independent.json
```

On other architectures omit unsupported vector flags. The runner skips existing filenames to permit restarts. Always start a new build with an empty directory. The standard library normal generator, vector math, contraction and roundoff can differ by build. Chaotic trajectories can then diverge. Check force and energy residuals, paired estimates and uncertainty on a new build. The fixed numerical replay uses the archived records, without a cross-platform trajectory identity assumption.

The first invocation runs 272 trajectories, the second 48 [additional controls](CONTACTS.md) and the third 24 [domain-shift tests](MOSAIC.md). For just one panel name it after the output directory, e.g. `python -B protocol.py ../sheet ../pilot short`. Full analysis expects all panels. The 344 trajectories span 26.832 ns in total, 20.64 ns of production. Reruns used for validation are excluded from these counts.

For the independent force and energy comparison use the LAMMPS Python package in a separate environment with its required MPI library. The reference used `lammps==2025.7.22.4.0` and `mpich==5.0.3`. Make the MPI shared library visible to the loader. Run `python -B oracle.py ../sheet`. [The reference record](oracle.json) gives the exact BNC.tersoff file hash and errors for eight displaced geometries. The [Bloch test](BLOCH-ORACLE.md) also checks the correspondence between reciprocal and real space.

## Geometry correction and audit

An early version used the 2.0 Å B–N outer cutoff for the second-neighbor guard. The B–B and N–N outer radii require 2.1 Å. We strengthened the guard and repeated the entire potentially affected set in a separate directory, including some runs already using the stricter condition. The force formula was unchanged. The main archive uses only the stricter runs.

For nonlinear runs the kernel enforces first neighbors shorter than 1.9 Å. If $R$ is the largest in-plane displacement relative to the mean translation, every second-neighbor separation is at least $a-2R$. When this bound cannot certify 2.1 Å, the kernel explicitly checks all such pairs. It also inspects them on temperature sampling steps. A separate bound excludes nonlocal unlike pairs starting at $2a/\sqrt{3}$. Column 6 is the minimum over the inspected steps. The harmonic model uses a quadratic energy with no neighbor cutoff.

[guard_replay.py](guard_replay.py) compares the original records against their reruns, requiring every stored number except column 6 to agree. [The original diagnostic values and hashes](guard_before.json) suffice to reconstruct the earlier uncompressed records. Run `python -B guard_replay.py` to check the reconstructed hashes and compare them again. This is equality at the recorded precision, with no assertion about unrecorded atomic coordinates. The two runs of each case count as one statistical observation.

## Provenance

See the [literature and measurement notes](REFERENCES.md), [prior reconstruction](../hbn/EXPERIMENT.md), [theory](theory/) and [prior VIF attribution](../hbn/SCIENCE.md). First-party [code](LICENSE), [data](LICENSE-DATA.md) and [text and figures](LICENSE-CONTENT.md) follow the Rhizo terms. Third-party material retains its own terms.
