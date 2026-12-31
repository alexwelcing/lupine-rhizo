# Does Walsh coding explain the savings?

[Original experiment](../README.md) · [Exploratory plan](PROTOCOL.md) · [Driver](challenge.py) · [Audit](verify.py) · [Records](data/results.json)

**The grouping rule also works with a simpler decoder.** On the same perturbed copper vacancy configuration, 2,994 individual force calls fell to 2,016 with Walsh signs. Reversing one group at a time took 1,815. In this single additional round the Walsh calculation still finished earlier. We can distinguish evaluation counts from a repeatable timing advantage.

We saw the original data and the alternative call counts before this comparison. This new round does not change the original decision rule. It tests whether orthogonality is essential to recovering overlapping local responses.

## Why a single color reversal works

Use the original graph, step size and candidate batches. Two displaced sites in a batch share no local energy term. Give the same color only to sites whose possible output neighborhoods are disjoint. For any fixed output component, contributions from the active colors separate additively, with at most one contributing site per color. For signs $s_c\in\{-1,+1\}$ this gives

$$
 F(s) = b + \sum_{c=1}^k a_c s_c.
$$

The two values of each local contribution define an exact midpoint and half difference. This identity needs no linearization in displacement. The centered force-constant response of the contributing site of color $c$ is $-a_c/h$.

Measure the all-positive batch once. Reverse only color $c$ and subtract the all-positive force. Dividing by $2h$ gives the required response. Decode only on that site’s support. Thus a batch of $k$ colors needs $k+1$ evaluations per axis. A Walsh matrix instead needs the smallest allowed power of two at least $k+1$. For two colors the costs are three and four. For three they tie.

We let each decoder select its least expensive candidate from the same 21 schedules. Each schedule uses one of the seven original orderings and a cap of 1, 3 or 7 colors. The first minimum wins. The search is deterministic, uses geometry alone and has no optimality guarantee outside this set. It need not give the same schedule to both methods.

## Results at fixed displacement, 0.001 Å

All numbers in the first four numeric columns count force evaluations. The third column of counts is a counterfactual obtained by rescoring the original schedule. The last column is the maximum absolute difference of the full flip matrix from fresh direct centered differences, in eV/Å².

| Frame | Direct | Walsh | Flip on Walsh schedule | Flip with own schedule | Peak error |
|---|---:|---:|---:|---:|---:|
| Cu5 | 2,994 | 2,016 | 2,004 | 1,815 | 5.551 × 10⁻¹³ |
| Cu4 | 1,530 | 1,530 | 1,530 | 1,158 | 3.886 × 10⁻¹³ |
| Cu6 | 5,178 | 1,746 | 1,737 | 1,644 | 8.327 × 10⁻¹³ |
| Al5 | 2,994 | 2,016 | 2,004 | 1,803 | 3.886 × 10⁻¹³ |
| Si4 | 3,066 | 198 | 198 | 198 | 2.220 × 10⁻¹³ |

On Cu5, changing only the decoder saves 12 calls. Selecting the schedule for the new cost saves another 189. The combined difference is 201 calls, 10.0% of the Walsh count. This comparison supports simultaneous local displacements and overlap-aware decoding. It cannot isolate a unique advantage of Fourier characters.

### One randomized timing round

Values are wall seconds with process seconds in parentheses. We used one CPU core, one common untimed warm-up per calculator and fixed method-order seed 59700. Timing includes graph construction when needed, schedule search, force calls, decoding and assembly. Calculator setup, comparisons, witness collection and file I/O are outside the timed region. The seeded order placed the direct method last on four frames and first on Si4. One exploratory round cannot distinguish ordering effects and shared-machine variability from consistent timing differences.

| Frame | Direct | Walsh | Flip |
|---|---:|---:|---:|
| Cu5 | 8.368 (8.068) | 4.344 (4.281) | 5.275 (5.272) |
| Cu4 | 2.879 (2.784) | 2.448 (2.415) | 2.291 (2.207) |
| Cu6 | 21.457 (20.792) | 9.108 (8.715) | 7.958 (7.502) |
| Al5 | 8.900 (8.686) | 5.477 (5.356) | 4.640 (4.489) |
| Si4 | 2.490 (2.431) | 0.294 (0.294) | 0.296 (0.296) |

### A possible reason to retain orthogonal codes

Assume independent force noise of variance $\sigma^2$ per evaluation for one output component. Each flip estimate has noise variance $\sigma^2/(2h^2)$. Different colors at the same output share the all-positive measurement and have covariance $\sigma^2/(4h^2)$. For an orthogonal Walsh decoder with $m$ rows the variance is $\sigma^2/(m h^2)$ and the cross-color covariance is zero under these assumptions. This suggests a separate noise experiment. The current deterministic LAMMPS evaluations cannot demonstrate that advantage.

## Reproduce the comparison

From this directory run the first command with Python, NumPy and SciPy. To regenerate the force calculations use the original LAMMPS environment and the same table root. Give the driver a new output directory.

```sh
export OMP_NUM_THREADS=1 OPENBLAS_NUM_THREADS=1 MKL_NUM_THREADS=1
python verify.py
python challenge.py tables rerun
python verify.py rerun
```

The audit independently constructs the minimum-image distance matrix and sparse path counts. It recomputes all candidate costs, checks the selected routes and recalculates errors from the signed residual of every flip matrix entry. The archive for each frame also holds an x-axis witness from a largest batch. The verifier solves for a free intercept and a coefficient per color using those raw forces, then compares masked coefficients against independent single-site forces. The bundled direct and Walsh matrix digests must match the original study. Fresh runs report any byte differences separately because floating-point implementations can vary. Witnesses check selected forces, while regenerating all of them requires LAMMPS.
