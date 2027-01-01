# Operator guide for hBN isotope order

[Experiment summary](README.md) · [Job ledger](jobs.csv) · [Case generator](plan.py) · [Analysis](analysis.py)

## 1. Plan a single CPU host

Use one persistent, on-demand Linux x86-64 machine. A starting configuration is Compute Engine `e2-standard-4` in `us-central1` with four workers, 16 GiB RAM and a 50 GiB standard persistent disk. Allow at least 2 GiB free after setup. The solver runs one trajectory per CPU worker. It needs no GPU or cluster scheduler. An interrupted trajectory cannot resume. Disable automatic retries and avoid Spot capacity.

Before provisioning, verify current regional [compute](https://cloud.google.com/compute/vm-instance-pricing), [disk](https://cloud.google.com/compute/disks-image-pricing), [network](https://cloud.google.com/vpc/network-pricing) and [logging](https://cloud.google.com/stackdriver/pricing) prices. Include setup, idle time, archive storage, transfers and retained disks. Compare with month-to-date spend, existing commitments and the account budget. Record approval, a wall limit and a machine shutdown plan privately. The launcher limits solver runtime only. It cannot stop VM billing. Keep credentials, billing details and cloud identifiers out of Git.

## 2. Prepare and verify

Use the commit containing this guide. Keep `replication/hbn-order` and `replication/hbn-transport` together. The latter supplies the archived short-path ledger and independent force check. Run from the repository root. Set `WORK` to a new absolute directory outside the checkout on persistent disk.

```sh
set -eu
cd replication/hbn-order
mkdir "$WORK"
git rev-parse HEAD > "$WORK/commit.txt"
python3.12 -m venv "$WORK/env"
. "$WORK/env/bin/activate"
python -m pip install -r requirements.txt
export OMP_NUM_THREADS=1 OPENBLAS_NUM_THREADS=1 MKL_NUM_THREADS=1
python -B -m unittest -v test_spec
python -B plan.py > "$WORK/plan.json"
python -B analysis.py > "$WORK/power.json"
g++ --version > "$WORK/compiler.txt"
g++ -std=c++17 -O3 -march=native -ffast-math -fopenmp-simd sheet.cpp -o "$WORK/sheet"
sha256sum sheet.cpp guard.h jobs.csv "$WORK/sheet" > "$WORK/build.sha256"
python -B launch.py pilot --workers 4
```

These commands start no trajectories. The default estimate assumes 3 million atom-steps per worker-second. The [summary](README.md) uses rates by geometry from an earlier four-worker pilot. Those eight shorter runs took 2 h 17 min 50 s at 6.62 million atom-steps per worker-second overall. Cloud throughput may differ.

Compare the actual binary with LAMMPS on eight static displaced sheets using the [reference environment](../hbn-transport/REPLAY.md) separately. On Linux with the MPI wheel, from the same directory run

```sh
python3.12 -m venv "$WORK/oracle-env"
"$WORK/oracle-env/bin/python" -m pip install numpy==2.6.0 lammps==2025.7.22.4.0 mpich==5.0.3
LD_LIBRARY_PATH="$WORK/oracle-env/lib" \
  "$WORK/oracle-env/bin/python" -B ../hbn-transport/oracle.py "$WORK/sheet" > "$WORK/oracle.json"
```

Require a successful exit and all eight cases. The checker verifies the potential digest, force components within 10⁻⁸ eV/Å and total energy within 10⁻⁷ eV. Preserve the executable, source, dependencies and result root across stages. Confirm CPU instruction compatibility and repeat the static check after a VM restart. A different build requires a fresh allocation identity.

## 3. Run one authorized stage at a time

In each shell, work from `replication/hbn-order`, restore `WORK`, activate the same environment and set the thread limits above. Set each hours variable to its approved positive wall allowance. Allow headroom for slower throughput. The pilot has an 18 h maximum. Approval and review flags record the operator’s decision. They do not authorize cloud spend.

**Pilot only.** No stage automatically starts the next.

```sh
python -B launch.py pilot --approve pilot --engine "$WORK/sheet" \
  --root "$WORK/results" --workers 4 --hours "$PILOT_HOURS"
```

**Pause for review.** Audit the pilot as described below. In `pilot/report.json` compare `previous_72ps` with `primary_144ps` for each sheet. Both use 288 ps from the same new trace, covering [96, 384) ps and [168, 456) ps. They overlap by 216 ps. Only the latter is primary. Compare all four 72 ps segments, signed bath currents, stored energy, path profiles, contact jumps and heat-rate changes. Flag sensitivity comparable to the 1% scientific target. Hold if drift, window sensitivity or outliers remain unexplained. Never choose the more favorable window.

Reprice the later stages with the slowest pilot rate. These commands only estimate work.

```sh
rate=$(python -c 'import json,sys; print(json.load(open(sys.argv[1]))["min_M_atom_steps_per_worker_s"])' "$WORK/results/pilot/report.json")
python -B launch.py core --workers 4 --rate "$rate"
python -B launch.py checks --workers 4 --rate "$rate"
```

**Main study after pilot sign-off and separate budget approval.**

```sh
python -B launch.py core --approve core --reviewed pilot --engine "$WORK/sheet" \
  --root "$WORK/results" --workers 4 --hours "$CORE_HOURS"
```

**Sensitivity tests after review of the main study and a separate decision.** Preserve negative and inconclusive results.

```sh
python -B launch.py checks --approve checks --reviewed core --engine "$WORK/sheet" \
  --root "$WORK/results" --workers 4 --hours "$CHECK_HOURS"
```

### Audit and return after every stage

Set `stage` to the completed stage. The audit checks the manifest, binary identity, raw traces, diagnostic logs and hashes on the original environment.

```sh
stage=pilot  # change to core or checks as applicable
python -B launch.py "$stage" --audit --engine "$WORK/sheet" \
  --root "$WORK/results" > "$WORK/$stage-audit.json"
cmp "$WORK/$stage-audit.json" "$WORK/results/$stage/report.json"
```

A nonzero exit, incomplete record or failed comparison stops advancement. Exit 2 from a completed run indicates an engineering hold. Archive failed attempts intact. Use a new identity for any authorized replacement. Never substitute seeds.

Return the entire `results/` directory, audits, commit, build flags and hashes, compiler and dependency versions, oracle output, actual durations, a private cost receipt and review notes. Verify the archive in approved storage and stop billable compute between decisions. Manage dedicated storage under the operator’s retention policy.

## 4. Fixed design and decision rules

- **Material.** Free-standing periodic hBN with 2.504 Å lattice spacing. Masses are 10.012937 and 11.009305 u on B and 14.0067 u on N. Nonlinear Kinaci Tersoff forces use [dynamic neighbor checks](guard.h). Each periodic path has length `nx × a / 2`. Width is `ny × √3 × a / 2`, ordinarily 6.94 nm.
- **Dynamics.** BAOAB integration, four-column Langevin baths and 60 fs damping. Blocks 0–1 initialize at 300/300 K for 24 ps with 0.25 fs steps. Blocks 2–13 settle at 325/275 K for 144 ps. Blocks 14–37 measure 288 ps. Driven steps are 0.5 fs. An ordinary trajectory has 38 blocks of 12 ps and 960,000 integration steps.
- **Main design.** Cycle masks 507, 2034, 5100 and 37230 equally. Pair arms by seed, common origin and standardized noise within each block. Use disjoint seeds by length. Compare the aligned parent, global permutation, independently shifted domains of 4, 8 and 16 primitive spacings (about 1, 2 and 4 nm), an arbitrary balanced repeating tile, 6.25% misplaced sites and an interior shuffle preserving bath masses. The ledger fixes every mass digest.
- **Sensitivity.** Reuse the first eight 64 nm seed blocks for `aligned`, `random`, `d4` and `d16`. Change one factor at a time. Double width, halve drive to 312.5/287.5 K, halve both timesteps, extend measurement to 576 ps (62 blocks total), or double damping to 120 fs. Compare to those eight matched core blocks. Review sign changes, differences above one percentage point and disagreement between time windows. These checks are dependent.
- **Records.** Each `.txt` row gives block index, signed hot and cold heats, sheet energy change (eV), running maximum relative displacement, maximum bond and minimum inspected like distance (Å), then column temperatures (K). Each `.log` row gives index, steps, timestep (fs), residual (eV), cumulative list builds and minimum inspected nonbonded unlike distance (Å).
- **Acceptance.** Require complete finite histories, correct heat direction, positive strip temperature difference, mean sheet temperature 300 ± 10 K and absolute residual ≤ 2 eV per block and ≤ 0.5% integrated. Bonds must stay below 1.9 Å and like and nonbonded unlike distances above 2.1 and 2.0 Å. Pool by arm and geometry with heat-rate weights. Require ≤ 5% net imbalance and ≤ 5% half-to-half rate change in magnitude, allowing 15% half-change for a single pilot trajectory. Review individual outliers and steady state separately.
- **Observable.** For signed measurement heats in joules and duration `T` in seconds, per-path power is `(Qhot − Qcold)/(4T)`. Average the bath magnitudes and split over two paths. Divide power by width and imposed temperature difference for conductance per width. Multiply by path length and divide by 3.335 Å for apparent conductivity. Contact resistance is included.
- **Decision.** Use one paired `100 ln(aligned/control)` per seed block. Average four parent means equally, pool within-parent residuals with `n − 4` degrees of freedom and form two-sided 97.5% Student intervals for the two 64 nm primary comparisons. Convert back to percent with `100 × (exp(x/100) − 1)`. Both lower bounds must exceed 1% and all engineering and sensitivity concerns must be resolved. Other contrasts are exploratory. Report heterogeneity. Exclude pilot cases from inference and never count time segments as replicates.
