# Reproduce the gallium nitride challenge

[Results](README.md) · [Parent integrity check](../#independent-replay) · [Run a new edit](probe.py) · [Decision ledger](../ledger.json)

## Inspect a decision

Start in this directory in the extracted archive with Python 3.12. The two pinned wheels are sufficient for the offline checks. The original runs used Python 3.12.14, NumPy 2.6.0 and SciPy 1.18.1 on Linux x86-64. Use a fresh environment.

```sh
python -m pip install --only-binary=:all: -r ../../requirements.txt
export OPENBLAS_NUM_THREADS=1 OMP_NUM_THREADS=1 MKL_NUM_THREADS=1 BLIS_NUM_THREADS=1
python -B probe.py --compare
python -B -m unittest discover -v
python -B verify.py > ../gan-audit.json
python -B ../verify.py --only gan --deep > ../gan-deep.json
```

The W96 example exercises setup, reuse, two local corrections, a fresh mirror calculation, an unblocked solve and a rejected compression. `--compare` adds a dense reference and unconditional projection **after** choosing the route. Use `--historical` for the original timed algorithm. The default includes the [extra numerical screen](NUMERICS.md). A large unresolved case can return no answer. A rejected geometry and an unresolved calculation carry different statuses.

To supply your own edits use the exact cell from `geometry.ideal` and persistent site IDs. Here the first N is moved in two directions. Distances are in Å.

```sh
work=$(mktemp -d)
python -B - "$work/input.npz" <<'PY'
import sys
import numpy as np
from geometry import ideal
x, side, species = ideal("W96")
frames = np.stack([x, x])
frames[0, 1, 0] += 0.006
frames[1, 1, 2] += 0.006
np.savez(sys.argv[1], x=frames, side=side, ids=np.arange(len(x)), types=species)
PY
python -B probe.py --box W96 --input "$work/input.npz" --compare
```

Use a real array of shape (frames, sites, 3), three orthorhombic lengths, and one common ordering of the sites for the entire sequence. The ID array must be a permutation of 0 through N−1 with the original species (Ga = 1, N = 2). The load pair always uses IDs 0 and 1. The program restores that order before applying the mirror. Allowed boxes are W96, W256, W360, Z64, Z384 and Z512. Only four isolated unlike neighbors per site with all bonds on the constant cutoff plateau are supported. Keep displacements local to the reference configuration. These checks do not validate trajectories, alternate potentials, surface structures or arbitrary cells.

## What the verification repeats

* The [outer package verifier](../../verify.py) checks the archive manifest. The [experiment verifier](../verify.py) checks plan and prediction digests and independently recomputes decisions. `passed` describes replay integrity. Look at `decisions.gan` for outcomes.
* [Local verification](verify.py) reconstructs the three CSV files and [report](report.json) from the sealed records and separate reference calculations. It recomputes analytical derivatives against all stored engine observations, regenerates W96 and Z64 decisions, checks frequency products and scores all saved timing rounds. The conditioning tests use archived answers and rerun the three-site counterexample.
* Deep mode additionally rebuilds every primary and transfer matrix, decision and dense comparison, both projection panels, the stencil diagnostic, all 44 frequency spectra and the high-precision controls. Allow several minutes. Independent calculations may run concurrently, each with one numerical thread. A changed pivot, sign or refusal can be informative on another numerical stack. Inspect the conditioning studies separately if a replay disagrees.
* New wall clocks, relaxation from scratch, LAMMPS force sampling and a new CHOLMOD run are separate tasks. The read-only audit avoids treating the host's current load as a test of the published timings.

## Measure the same streams again

Use a Linux CPU in the process affinity mask. Start from a fresh work directory. Each `predict` command writes its own answers and timing digest before `reference` reads them. Keep the order shown. The broader CHOLMOD comparison uses the archived dense answers for scoring after each timed stream. The combined rescore uses the original stored force comparison. It writes fresh CSV files alongside the new data.

```sh
python -m pip install --only-binary=:all: cvxopt==1.3.2
export OPENBLAS_NUM_THREADS=1 OMP_NUM_THREADS=1 MKL_NUM_THREADS=1 BLIS_NUM_THREADS=1
cpu=$(python -B -c 'import os; print(min(os.sched_getaffinity(0)))')
work=$(mktemp -d)
taskset -c "$cpu" python -B challenge.py predict "$work/data"
python -B challenge.py reference "$work/data"
taskset -c "$cpu" python -B transfer.py predict "$work/additional"
python -B transfer.py reference "$work/additional"
python -B parity.py predict "$work/extra"
python -B parity.py reference "$work/extra"
python -B parity.py explore "$work/extra"
taskset -c "$cpu" python -B cholesky.py "$work/cholesky.json"
python -B rescore.py "$work" > "$work/report.json"
```

Compare ratios **within** one timing run. The original host exposed an AMD EPYC 9V74 CPU. No control over other tenants, thermal state or clock frequency is assumed. Consult the [ablation](ablation/), [engine](engine/), [stationary calculation](equilibrium/) and [critical spring](limit/) instructions for their independent reruns. Use `python -B unloaded.py --collect "$work/unloaded.json"` to generate a fresh record of the numerical screening experiment.

## What was independent

1. The [primary plan](PROTOCOL.md) fixed the material, tests, thresholds and timing criterion. The [implementation choices](ROUTING.md) and [transfer design](TRANSFER.md) followed. The model and crystal conventions were known. A separate implementation evaluated force and curvature controls. This was an internal study with access to the same workspace.
2. The [primary](data/seal.json) and [transfer](additional/seal.json) seals cover actual solver outputs and timing records saved before scoring against their dense references. The reference shares the analytical stiffness. LAMMPS finite differences test the stiffness independently on a subset. Direct complement spectra test the grounding convention.
3. The [stronger comparator](CHOLESKY.md), [projection refinement](PARITY.md), [conditioning sweep](limit/PLAN.md), [stationary products](equilibrium/PROTOCOL.md), [mirror ablation](ablation/PLAN.md) and [precision screen](SCREEN.md) are follow-ups. The [new projection decisions](extra/near.json) were recorded before their dense references. The [rotation test](ROTATED.md) followed the aligned-mode observations. None changes the original success criteria.
4. Local digests and Git history allow a reader to trace the order of recorded work. They cannot establish external registration or independent replication by another laboratory. Retain both a missed criterion and any successful follow-up.
