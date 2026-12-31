# What do the mirror blocks contribute beyond local updates?

[GaN challenge](../) · [Design recorded before this comparison](PLAN.md) · [Timed implementation](measure.py) · [Every timed answer](data/trials.json.gz) · [Offline scoring](verify.py)

**The mirror method met the speed criterion for repeated local edits. On mixed edits, the version without mirrors had the lower median time in both cells.** All 880 timed answers passed the original comparison with the dense reference. These are repeated measurements on the same structures. They add no new materials to the accuracy study.

| Cell and workload | Unprojected median (s) | Mirror median (s) | Unprojected / mirror | Faster mirror pairs |
|---|---:|---:|---:|---:|
| W360 local | 0.17675 | 0.11923 | 1.48 | 5 of 5 |
| Z512 local | 0.29878 | 0.20552 | 1.45 | 4 of 5 |
| W360 mixed | 0.59042 | 0.72370 | 0.82 | 1 of 5 |
| Z512 mixed | 1.00639 | 1.06569 | 0.94 | 3 of 5 |

The table uses wall time and ratios of medians. A ratio above one favors the mirror method. In Z512 mixed, the small margin and the split in paired wins show why the medians alone are insufficient. We required a ratio of at least 1.20 with four wins in five pairs on **each** box of a workload and zero failed answers. This exploratory test used new clocks after the [first CHOLMOD comparison](../CHOLESKY.md). Compare methods within the same run. The local wall-time ratios in individual rounds ranged from 1.10 to 2.41 in W360 and 0.80 to 1.92 in Z512.

## What changed

Both methods take the same preassembled Cartesian Hessians and use the same CHOLMOD implementation through CVXOPT. The mirror arm runs the existing adaptive solver unchanged. The other directly factors the unprojected grounded reference. It checks spectral shifts independently and keeps its reference factor separate from the mutable handle used for shifts and fallback. It uses the original residual budget, cache and local update implementation, then goes straight to the full solve if reuse and patching both fail.

* Each local stream contains one setup, two reuses and twelve local corrections in each arm. The mirror arm performs setup and inverse solves for the local corrections in two parity sectors. Its advantage here includes the costs of conversion, sparsity patterns, symbolic analysis, symmetry checks and shifted factors.
* Each mixed stream adds fourteen edits. The mirror arm builds seven new pairs of parity blocks and uses seven unblocked factorizations. The other uses fourteen unblocked factorizations. CHOLMOD can reuse symbolic analysis when the full sparsity pattern repeats. Factoring two new blocks and testing their lower bounds costs work even for a valid symmetry. This comparison cannot isolate each operation's contribution to the change in time.

The largest absolute error in the grounded log determinant was below 9.10 × 10⁻¹³. The largest relative error in compliance was below 9.55 × 10⁻¹³. The strongest conclusion here concerns the cost of **this implementation** on the two workloads. A numerical admission test cannot tell us the faster route by itself.

## Replay

Run from this directory in the parent Python environment. The default command needs NumPy and SciPy. It checks both digests, replays the randomized method order, scores every answer against the archived dense references, and reports all wall and CPU ratios. Inspect `failed` and `mirror_speed_met` separately from `passed`, which reports verification integrity.

```sh
python -B verify.py
```

A fresh timed run requires Linux, CVXOPT 1.3.2 and one allowed CPU. The command below selects the first available CPU. Common geometry and Hessian assembly and the post-run scoring are outside the clock.

```sh
python -m pip install cvxopt==1.3.2
export OPENBLAS_NUM_THREADS=1 OMP_NUM_THREADS=1 MKL_NUM_THREADS=1 BLIS_NUM_THREADS=1
cpu=$(python -B -c 'import os; print(min(os.sched_getaffinity(0)))')
work=$(mktemp -d)
taskset -c "$cpu" python -B measure.py "$work/run"
python -B verify.py "$work/run"
```
