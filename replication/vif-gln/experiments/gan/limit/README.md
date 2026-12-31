# When the dense reference stops being reliable

[Original challenge](../) · [Frozen stress design](PLAN.md) · [All twenty inputs and decisions](data/results.json) · [High-precision calculation](decimal_ldl.py)

**The unmodified adaptive solver returned no incorrect numbers, but stopped on eight of ten positive-definite cases.** The dense binary64 Cholesky calculation classified all twenty matrices correctly and still missed the observable tolerance on five. In the closest stable case its compliance error reached **19.17%**. The result makes a case for checking the reference itself near a soft mode.

This separate exploratory test deliberately approaches a singular matrix on one artificial load path. It extends the original ±10⁻⁵ controls. The original scores stand. These twenty perturbations share one matrix and do not measure a frequency of failure across materials.

## What happened

The ideal 64-atom zincblende GaN stiffness is perturbed by a negative x spring between sites 0 and 1. Grounding site 0 leaves 189 coordinates. Only the first diagonal entry changes. We use the original sparse estimate of the critical spring strength, 8.679773244290509 eV/Å², times $1\pm10^{-p}$ for every integer $p$ from 5 to 14.

| Method | Accurate stable answers | Wrong observables | Correct unstable decisions | Wrong sign | Refusals |
|---|---:|---:|---:|---:|---:|
| Adaptive stream after ideal setup | 2 | 0 | 10 | 0 | 8 |
| Unblocked fallback on its own | 2 | 0 | 10 | 0 | 8 |
| Dense binary64 Cholesky | 5 | 5 | 10 | 0 | 0 |
| Separate 45-digit Schur calculation | 10 | 0 | 10 | 0 | 0 |

**No reduced route supplied an answer here.** The stream reached the same full calculation as the standalone fallback. On the weaker spring side it returned a sparse answer at $p=5$ and a dense answer at $p=6$. At $p=7$ through $14$ the dense residual check raised `Unresolved dense load`. The harness caught those exceptions and recorded refusals. The original solver does not automatically escalate precision. At $p=7,8,9$ the independent dense answers would still have met the observable tolerances.

Each stronger spring gave one nonpositive decision with null observables per method. The weaker springs gave these dense binary64 errors against the decimal reference. Each tolerance is 10⁻⁶. The dimensionless margin is defined below.

| $p$ | Actual margin | Absolute log determinant error | Relative compliance error |
|---:|---:|---:|---:|
| 5 | 1.0000 × 10⁻⁵ | 6.25 × 10⁻¹¹ | 6.26 × 10⁻¹¹ |
| 6 | 1.0000 × 10⁻⁶ | 1.15 × 10⁻¹⁰ | 1.15 × 10⁻¹⁰ |
| 7 | 1.0000 × 10⁻⁷ | 5.84 × 10⁻⁹ | 5.84 × 10⁻⁹ |
| 8 | 1.0000 × 10⁻⁸ | 6.46 × 10⁻⁸ | 6.46 × 10⁻⁸ |
| 9 | 1.0000 × 10⁻⁹ | 1.51 × 10⁻⁷ | 1.51 × 10⁻⁷ |
| 10 | 9.9996 × 10⁻¹¹ | 1.04 × 10⁻⁵ | 1.04 × 10⁻⁵ |
| 11 | 9.9967 × 10⁻¹² | 3.36 × 10⁻⁵ | 3.36 × 10⁻⁵ |
| 12 | 9.9635 × 10⁻¹³ | 6.48 × 10⁻⁴ | 6.47 × 10⁻⁴ |
| 13 | 9.6278 × 10⁻¹⁴ | 0.01620 | 0.01607 |
| 14 | 6.2300 × 10⁻¹⁵ | 0.21286 | 0.19173 |

## Which matrix is being checked?

Let $K_0$ be the stored positive-definite grounded matrix, $B$ its first three unit columns of the identity, $u=B[:,0]$ and $C_0=B^TK_0^{-1}B$. The perturbed matrix is $K=K_0+\delta uu^T$. We convert each stored binary64 coefficient with `Decimal.from_float`. The actual $\delta$ is the new stored diagonal minus the old one, subtracted in decimal arithmetic. Using the nominal side or recomputing the perturbation in higher precision would change the problem at the smallest margins.

Define $m=1+\delta(C_0)_{xx}$. Congruence with $K_0^{-1/2}$ leaves one eigenvalue $m$ and all the others one. Thus $m$ determines the sign crossing. It measures the determinant ratio. The smallest eigenvalue of $K$ generally differs from this quantity. For $m>0$ the determinant lemma and Sherman–Morrison identity give

$$
\log\det K=\log\det K_0+\log m,\qquad
C=C_0-\frac{\delta}{m} C_0[:,x] C_0[x,:].
$$

At $p=14$ the weaker and stronger springs gave margins of approximately $+6.23\times10^{-15}$ and $-1.34\times10^{-14}$. Even a small absolute error in the margin can become a large relative error in a response with $m$ in its denominator.

## Independent arithmetic and a possible remedy

The reference uses a dense 60-digit decimal LDLᵀ factorization of the original matrix followed by the rank-one formulas. Four additional direct factorizations of the **modified** matrices at $p=5,14$ on both sides agreed on sign. Where observables exist, the largest discrepancy in either metric was below 2.36 × 10⁻⁴⁴.

For the separate remedy we reorder the three loaded coordinates last. At 45 digits we eliminate the other 186 once and retain the 3 × 3 Schur complement and accumulated log determinant. Each new change updates one diagonal of that small matrix, which is refactored directly. Its inverse gives the compliance. The largest difference from the 60-digit reference was below 1.37 × 10⁻³⁰ in either metric.

Both decimal procedures share the scalar elimination routine. These numerical checks give high confidence for the **stored coefficients** without providing an interval proof. Rounding in geometry, potential evaluation or Hessian assembly can affect which side of the boundary a regenerated input occupies. This example establishes neither a physical instability nor a speed advantage. Changes involving eliminated coordinates require additional work.

## Replay

Use the parent Python environment. Run these commands from this folder.

```sh
export OPENBLAS_NUM_THREADS=1 OMP_NUM_THREADS=1 MKL_NUM_THREADS=1
python -B verify.py
python -B verify.py --deep
```

The default replay checks the plan, hashes, every single-entry change, margins, observable updates and scoring from the stored decimal factors' outputs. Deep mode also repeats all decimal calculations and binary64 routes on [the recorded matrix](data/ideal.npz), and compares a newly assembled ideal Hessian. `same_summary_here` records whether the new binary64 summary exactly matches the original. Different numerical libraries may change near-singular decisions. `passed` concerns replay integrity. `summary.remedy_met` reports the separate precision test.

For fresh data use `python -B sweep.py fresh` followed by `python -B verify.py fresh --deep`. The output directory must be new. In the JSON, signed exponents use a negative sign for the weaker spring and a positive sign for the stronger one. The actual margin determines the stability label.
