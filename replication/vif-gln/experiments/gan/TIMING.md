# Where does the extra work pay for itself?

[Results](README.md) · [Clock design](COST.md) · [All timed answers](cost.json.gz) · [Scoring](screen_clock.py) · [Mirror ablation](ablation/)

**The screened solver met the speed criterion on repeated local edits in both large cells. It missed the criterion on mixed streams and on first visits to new sites.** On W256 the screened method returned 16 correct local updates and still took 52% longer than full sparse Cholesky. A successful low-dimensional update does not by itself imply a saving.

## The current candidate

All three arms use CHOLMOD through CVXOPT 1.3.2 on the same preassembled double-precision stiffness matrices. The unblocked method reuses symbolic analysis on matching patterns. The original adaptive calculation adds reference reuse, local corrections, mirror sectors and fallback. The [screened candidate](screen.py) adds a numerical margin check and can escalate precision. The three medians in each row come from the **same** five shuffled rounds.

| Stream | Frames | Full sparse (s) | Original adaptive (s) | Screened (s) | Full / screened | Screened wins over full |
|---|---:|---:|---:|---:|---:|---:|
| W360 repeated sites | 15 | 0.33394 | 0.10212 | 0.13170 | **2.54×** | 5/5 |
| Z512 repeated sites | 15 | 0.67269 | 0.11398 | 0.13277 | **5.07×** | 5/5 |
| W360 mixed | 29 | 0.54349 | 0.43136 | 0.60438 | 0.90× | 1/5 |
| Z512 mixed | 29 | 1.47630 | 0.93733 | 1.30763 | 1.13× | 4/5 |
| W256 new sites | 17 | 0.12192 | 0.14547 | 0.18501 | 0.66× | 0/5 |
| Z384 new sites | 17 | 0.36391 | 0.23811 | 0.26412 | 1.38× | 5/5 |

The criterion requires a ratio of median wall times of at least 1.20 and four or more paired wins in five on **each** cell of the workload, with no failed answers. All 1,830 timed returns across three arms passed. The largest absolute log error was 9.10 × 10⁻¹³ or less. Relative compliance errors stayed below 9.55 × 10⁻¹³. The repeats reuse scientific cases. They add no independent accuracy observations.

* **Repeated sites** use an ideal setup and seven displacement sizes each at two sites. This is favorable to cached inverse blocks.
* **Mixed** adds seven mirror-preserving and seven unconstrained collective fields. A full fallback can incur both the attempted reduction and an extra shifted factorization.
* **New sites** use one setup and 16 unrelated single-site changes with no patch cache hits. The cells and distributions also change. This comparison cannot isolate a causal effect of cache hits alone.

Each stream starts fresh. The solver clock includes matrix checks, grounding, conversions, symbolic work, reference and patch creation, gap tests, all extra screen work, correction, residual checks and fallback. Geometry, derivatives, file I/O and post-hoc scoring are outside it. None of the timed material cases used the decimal path. The [soft-mode controls](NUMERICS.md) demonstrate why escalation exists. These times do not predict its cost. No full simulation speedup has been measured.

## How robust is the comparator?

The first protocol used SuperLU for both arms. Because general LU can be expensive on positive matrices we also tested CHOLMOD, direct dense Cholesky and local updates without mirror sectors. These were separate runs. Their ratios compare only the arms measured together.

| Earlier comparison | W360 local | Z512 local | W360 mixed | Z512 mixed |
|---|---:|---:|---:|---:|
| Unblocked SuperLU / original adaptive SuperLU | 5.05× | 6.21× | 1.78× | 1.98× |
| Unblocked CHOLMOD / original adaptive CHOLMOD | 2.87× | 5.11× | 1.32× | 1.78× |
| Dense Cholesky / original adaptive CHOLMOD | 3.35× | 7.89× | 1.42× | 2.39× |
| [Local updates without mirrors / with mirrors](ablation/) | 1.48× | 1.45× | 0.82× | 0.94× |

The first CHOLMOD run on new sites gave 0.94× in W256 and 1.10× in Z384, with three wins in five each. In the ablation, allowing mirror sectors helped repeated edits but the local-only implementation had the lower mixed median in both cells. We cannot attribute the entire gain over full factorization to the symmetry math. Differences in absolute times between experiments also caution against inferring overhead from measurements taken in separate runs.

The CHOLMOD implementation expands the full matrix pattern to occupied 3×3 site blocks, including structural zeros, and reuses symbolic analysis if the lower-triangle indices match. The parity blocks have their own patterns and retain independent factors. These are specific solver implementations. A different ordering, sparse library or matrix format can change the crossover. The experiment was run on a shared host, and other calculations could run concurrently on other cores.

## Reproduction

Use `python -B screen_clock.py` for all stored answers, CPU and wall times and paired ratios. In its JSON, `adaptive` is the screened candidate, `original` is the earlier routing algorithm and `unblocked` is full CHOLMOD. `speed_met` is reported separately from replay integrity. For new timings use the [measurement environment](REPLAY.md#measure-the-same-streams-again) and a new destination.

```sh
cpu=$(python -B -c 'import os; print(min(os.sched_getaffinity(0)))')
work=$(mktemp -d)
taskset -c "$cpu" python -B screen_clock.py --measure "$work/cost.json.gz" > "$work/cost.json"
```

[SuperLU primary](data/times.json) · [Transfer](additional/times.json) · [First CHOLMOD run](cholesky.json) · [First CHOLMOD design](CHOLESKY.md)
