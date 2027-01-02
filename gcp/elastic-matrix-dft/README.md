# Request: finish the elastic matrix's r²SCAN references

**Status: waiting for a worker.** Eleven tasks are left: 0 to 9, and 11. Task 10 (silicon) is done. It was run from this image as a test,
stopped halfway and restarted, and its records are in `results/task-10`. `--check` passed on the same image.

## Why

In the elastic matrix, the r²SCAN vibration of most metals is marked unsettled. Those references were computed on a real-space grid
that could leave an atom between grid points, which r²SCAN feels: it made lead look unstable (-1.06 THz; +0.94 once fixed). The same
fix is needed for eight more metals, and for titanium, silicon and magnesium oxide. Gold's packing cost needs one more check: 15.6 meV
with the first potential, 18.3 with a second, while most models say 25 to 50.

## What to run

Eleven of these twelve tasks. They do not depend on each other. CPU only, no GPU.

| Task | What | Calculations left, at least |
|---|---|---|
| 0 | Gold: cost of the other packing, denser real-space grid | 2 |
| 1 to 8 | Al, Pd, Pt, V, Ag, Au, Cu, Ni: vibration | 1, 4, 6, 1, 6, 4, 6, 6 |
| 9 | MgO: stiffness and vibration | 12 |
| 10 | Si: stiffness and vibration | done |
| 11 | Ti: stiffness and vibration, then packing | 16 |

The count is a floor: a crystal that is not quite at rest at first needs a few more. Most calculations took 15 to 45 minutes on four
cores. Expect roughly 100 to 200 core-hours in all, which is an estimate and not a measurement.

Per task: 8 vCPU and 16 GB is comfortable. Allow 24 hours. All can run at once.

## How

From the repository root, on this branch:

```bash
docker build -f gcp/elastic-matrix-dft/Dockerfile -t elastic-matrix-dft .
docker run --rm elastic-matrix-dft --check                            # do this first; it must say "passed"
docker run --rm -v "$PWD/results:/results" elastic-matrix-dft --task 0
```

As a Cloud Run job or a Batch job: 12 tasks, a bucket mounted at `/results`. Each task takes its number from the index the service
sets. Copy `results/task-10` into the bucket first and task 10 ends at once.

- `--check` recomputes one stored silicon calculation and compares energy, force and stress. If it fails, stop: this build would not match
  the references already in the matrix.
- Finished pieces are copied to `/results` every minute. A task that is stopped and started again goes on from there.
- A task that fails ends with a non-zero exit code. Keep its output; do not change settings to make it pass.
- Do not change cutoffs, meshes, grids or potentials. Each record stores the settings it was made with.

## What to send back

The `/results` folder: `task-00` to `task-09` and `task-11`, each with its records and a `points` folder. Commit them on this branch in
`gcp/elastic-matrix-dft/results/`. The matrix is then recompiled from it, and each crystal is marked settled or not by the existing rules.

## What is in here

| File | What |
|---|---|
| `plan.json` | The twelve tasks with every setting |
| `start/` | The records the tasks start from, and the calculations already finished |
| `potentials.sha256` | The twelve SG15 potentials (CC-BY-SA 4.0), downloaded from their makers' site and checked while building |
| `run_request.py` | Runs one task. `--list` and `--dry-run` show what is left |
