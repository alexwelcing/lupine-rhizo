# Overlapping force responses can still be separated

[Five experiments](../) · [Frozen plan](PROTOCOL.md) · [Independent check](verify.py) · [Raw observations](data/observations.json) · [Alternative decoder](flip/)

**A small box can rule out disjoint force supports and still permit simultaneous displacements.** In a 499-atom copper vacancy cell, the conservative force neighborhoods of *every* pair intersect. With three carefully chosen probes, no individual local energy term sees more than one displacement. Four sign patterns then suffice for all three centered differences along a given axis. This uses the exact forces at a finite step. The atoms need no crystal symmetry.

## What we recovered

Every number is a comparison to the same **unsymmetrized** centered-difference matrix at $h=0.001$ Å. A displacement in one coordinate returns the forces at every site. Direct evaluation costs $6N$ calls. The graph comparator packs probes only when their possible force outputs are disjoint. The Walsh method also permits different colors to share outputs. The final column gives the peak difference of Walsh against direct, in eV/Å².

| Configuration | Atoms | Individual | Disjoint outputs | Walsh | Peak absolute error |
|---|---:|---:|---:|---:|---:|
| **Cu5** | **499** | **2,994** | **2,994** | **2,016** | **4.17 × 10⁻¹³ or less** |
| Cu4 | 255 | 1,530 | 1,530 | 1,530 | 0 |
| Cu6 | 863 | 5,178 | 2,592 | 1,746 | 3.89 × 10⁻¹³ or less |
| Al5 | 499 | 2,994 | 2,994 | 2,016 | 2.85 × 10⁻¹³ or less |
| Si4 | 511 | 3,066 | 258 | 198 | 2.78 × 10⁻¹³ or less |

Across the five geometries we compared 14,120,253 entries per method. A fresh complete calculation on the same hardware reproduced every matrix digest. Maximum error after reordering the copper sites and translating them by independent lattice vectors was 2.87 × 10⁻¹¹ eV/Å².

**Important challenger.** A [later experiment](flip/) used an all-positive evaluation followed by one reversal per color. It needed 2,004 calls on the same Cu5 schedule and **1,815** on its own best candidate, a 39.4% reduction from direct. It also found savings in Cu4. The numerical result supports separating overlapping responses. Orthogonal codes have no demonstrated advantage in call count. Compare both when building a scheduler.

## Five paired Cu5 rounds

Each method starts with a fresh one-rank LAMMPS instance and the same warm-up. The clock includes planning, validation, force evaluations, decoding and dense matrix assembly. It excludes instance creation, disk writes, warm-up and comparison to the reference. Linux x86-64, one pinned CPU, one numerical thread, shared host. The [frame generator](coding.py) fixes the coordinates and step. The [trial ledger](data/observations.json) includes the frame digest and method order. All times are seconds.

| Round | Method order | Direct | Graph | Walsh |
|---:|---|---:|---:|---:|
| 1 | Direct, Walsh, graph | 7.003 | 10.311 | 5.027 |
| 2 | Direct, graph, Walsh | 7.747 | 8.654 | 7.829 |
| 3 | Walsh, direct, graph | 9.368 | 11.823 | 6.574 |
| 4 | Direct, Walsh, graph | 8.513 | 7.467 | 4.995 |
| 5 | Graph, direct, Walsh | 17.167 | 11.259 | 9.293 |
| Wall median | | 8.513 | 10.311 | 6.574 |
| Process median | | 8.212 | 10.033 | 6.428 |

The ratio of wall medians was **1.295×** against direct and **1.568×** against graph. Walsh won 4 of 5 and 5 of 5 respectively. The second direct comparison was a loss. Order was randomized with seed 27630, without balancing. The dispersion and the gap between two methods making the same number of calls argue for caution about timing. The graph route also does extra masking. Secondary cells had just one round each. On Cu4 the fallback used as many calls as direct and took 4.77 s against 3.67 s. These are repeated measurements on fixed configurations, with no inference about total molecular dynamics throughput.

## Conditions for an exact finite difference

Let the graph join sites whose minimum-image distance is below $r_c+2h+10^{-8}$ Å, including each site itself. The margin covers opposite displacements. For the three pinned models, the total energy can be written as a sum of site terms. Each term depends only on the closed one-hop neighborhood $N(i)$ of its center. The pair and embedding pieces of EAM and the triplets centered on a silicon atom satisfy this condition.

1. If $N(i)\cap N(j)=\varnothing$ for every pair of moving sites, every energy term depends on at most one moving site. Its force contribution can be assigned to that probe or to an unchanged background.
2. A response to site $i$ can reach only $S(i)=\bigcup_{u\in N(i)} N(u)$. Two sites may reuse one color only if their $S$ sets are disjoint. Different colors can overlap there.
3. Fix one output component and one displacement axis. For each contributing probe the two possible force values define a midpoint and a signed half-difference. Hence $F_t=b+\sum_i a_i W_{t,c_i}$, where $b$ includes every even change. This is a two-point identity at the requested step. No assumption of harmonic motion or a small Taylor remainder is involved.

Use $L=2^r$ sign patterns, and the real characters $W_{t,c}=(-1)^{t\cdot c}$ of $(\mathbb Z/2)^r$, with binary dot product. Reserve color zero for the constant. For each output in $S(i)$,

$$
 H_{\mathrm{out},i}^{(h)}
 =-\frac{1}{Lh}\sum_{t=0}^{L-1} W_{t,c_i} F_t
 =-\frac{F_{\mathrm{out}}(x+h e_i)-F_{\mathrm{out}}(x-h e_i)}{2h}.
$$

The site index on the left represents the chosen Cartesian coordinate. Outside $S(i)$ the entry is zero. The sign follows from force being minus the energy gradient. The result matches a stencil, which can itself be a poor approximation to an analytical Hessian. [Nickel](../nickel/) illustrates that distinction.

For three distinct colors take the rows $(+++),(-+-),(+--),(--+)$. At an output shared by all three probes there are four free coefficients including the constant. Any universal linear recovery of the three independent responses with an unknown offset needs at least four measurements there. This local rank argument says nothing about global optimality, alternative groupings or models with extra structure. For a smaller number of colors a power-of-two matrix can waste rows.

[The planner](coding.py) evaluates seven deterministic orderings for each cap of one, three and seven colors. It takes the smallest count with the disjoint route first on ties. Output overlap is a four-hop conflict for a shared color. Simultaneous motion is a two-hop conflict for any colors. The dense masks and dense Hessian require quadratic storage. This implementation targets finite tests, with substantial optimization still possible.

## How to challenge it

* [Raw witnesses](data/) store all combined and single-probe force vectors for a largest group on the x axis of every frame. The verifier independently reconstructs periodic distances, builds sparse adjacency products and fits each output with a constant and its active signs by least squares. The largest Si group moves 37 sites. Some outputs have three active sources. The largest witness discrepancy is below 2.58 × 10⁻¹³ eV/Å².
* Replay checks signed residuals for **every** entry in the independent rerun against the timed column maxima, extrema, RMS values and matrix digests. The full single-displacement force tapes require regeneration. Digests establish repeatability on the recorded machine and can vary across builds.
* Deliberate errors include duplicate coverage, a constant sign, a shared energy term, colliding colors and an unsupported force model. Each must be rejected.
* A remote spring $E=(u_i-u_j)^2/2$ gives exactly zero mixed force difference and a missing cross-curvature of magnitude one. The [ionic experiment](../ionic/) tests the same failure mode on long-range forces. Never use this local decoder on an unverified receptive field. The restrictions also exclude charge equilibration, arbitrary learned potentials, long-range corrections and DFT.

## Reproduce

For an offline check use `python -B verify.py` here and `python -B flip/verify.py`. To generate new measurements on Linux, start with a fresh Python 3.12 virtual environment. Choose an allowed logical CPU. Keep the work directory for comparison.

```sh
python -m pip install -r ../../benchmarks/vacancy/requirements.txt
export LD_LIBRARY_PATH="$VIRTUAL_ENV/lib:$LD_LIBRARY_PATH"
export OPENBLAS_NUM_THREADS=1 OMP_NUM_THREADS=1 MKL_NUM_THREADS=1
work=$(mktemp -d)
python -B ../../benchmarks/vacancy/fetch.py "$work/tables"
taskset -c 1 python -B simulate.py "$work/tables" "$work/new"
taskset -c 1 python -B authenticate.py "$work/tables" "$work/new" "$work/new"
python -B verify.py "$work/new"
```

The first run measures time. The second independently repeats the calls with the same implementations, saves differences and performs the permutation and sign-reversal checks. [Pinned models](models.json) come from [Mishin et al. on Cu](https://doi.org/10.1103/PhysRevB.63.224106), [Mishin et al. on Al](https://doi.org/10.1103/PhysRevB.59.3393) and [Stillinger and Weber on Si](https://doi.org/10.1103/PhysRevB.31.5262). The random perturbations break crystal symmetry and have no temperature interpretation. Compare [Curtis, Powell and Reid on sparse Jacobians](https://doi.org/10.1093/imamat/13.1.117) and the [earlier Phonopy experiment](../../benchmarks/vacancy/). Those calculations have different targets and selection rules.
