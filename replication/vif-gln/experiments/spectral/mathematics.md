# Representative rows and the error in a frequency product

[Results](README.md) · [Code](fast.py) · [Checks](verify.py) · [Hessian conventions](../../benchmarks/vacancy/harmonic.md)

## A cheaper way to project

Consider a real symmetric, translation-corrected Hessian $H$ in eV/Å². The same three commuting reflections used by the original calculation act through signed permutations $U_g$. Their eight real characters give orthonormal sector bases $Q_b$. Write

$$
M=\frac18\sum_g U_g^\top H U_g,\qquad E=H-M,\qquad B_b=Q_b^\top H Q_b.
$$

The group average removes all cross-sector entries and preserves all within-sector entries. Each surviving orbit column $j$ of $Q_b$ has nonzero amplitude $a_j$ at its representative coordinate $r_j$. Distinct columns in this sector have disjoint support. Hence $Q_b^\top e_{r_j}=a_j e_j$. As $M$ is block diagonal in the character basis,

$$
Q_b^\top M e_{r_j}= B_b Q_b^\top e_{r_j}=a_j B_b e_j.
$$

One representative row of the symmetric $M$ therefore supplies one column in **every sector supported on that orbit**. Fixed coordinates can contribute to fewer than eight sectors. The implementation checks basis orthonormality, representative ordering, orbit coverage and block symmetry. It still scans dense data and checks all eight group actions. Only the averaged representative rows are retained for the final projections.

## An exact discarded norm in real arithmetic

Write $w_{rg}=e_r^\top U_g^\top H U_g$ and let $\bar w_r$ be its group mean. For orbit size $m_r$, signed permutations and invariance of $M$ give

$$
F^2=\|E\|_F^2=\sum_r \frac{m_r}{8}\sum_g \|w_{rg}-\bar w_r\|_2^2.
$$

Indeed each inner squared norm equals the squared norm of the corresponding transformed row of $E$. Averaging over the group counts each orbit member equally. This is why a scan over representatives can check coupling on the whole matrix.

For the original guard $D=\frac12(\sum_{i=1}^3\|[H,U_i]\|_F^2)^{1/2}$ on the three generators, $F\le D\le\sqrt3 F$. Each pair of distinct characters disagrees on one to three generators. A disagreement contributes a factor of four in the squared commutator. Requiring $\sqrt3 F<10^{-4}$ eV/Å² preserves the original cap conservatively. A small absolute residual alone cannot ensure the correct sign count near zero.

## The single-mode solve

At the minimum require a positive Cholesky factorization. At the saddle use the unit hop axis $u$ and $A=H+64uu^\top$ in curvature units. Successful Cholesky of $A$ implies at most one negative direction of $H$. A negative determinant ratio $1-64u^\top A^{-1}u$ implies exactly one. The same reasoning holds within the hop sector if the other seven blocks are positive.

For this unique negative eigenvalue $\lambda_-$ the saddle log sum is

$$
\ell_y=\log\det A+\log|1-64u^\top A^{-1}u|-\log|\lambda_-|.
$$

We use symmetric implicitly restarted Lanczos with $u$ as starting vector. In exact arithmetic a negative direction orthogonal to $u$ would contradict positivity of $A$. Check the returned eigenvalue, unit norm and residual. In the orbit path this is a projected eigenpair. The off-block error is a separate issue.

## Exploratory error estimate for discarding cross-sector terms

This derivation was added after specifying the timing protocol. It provides a way to connect the symmetry diagnostic to the rate prefactor. Let $g$ be the smallest absolute eigenvalue of $M$. Require $F<g$ separately at the minimum and saddle. Weyl's inequality then preserves both inertia counts. The audit obtains $g$ from full block spectra outside the timer.

Set $Z=M^{-1}E$. Then $\|Z\|_F\le t=F/g<1$ and $\operatorname{tr}Z=0$ since $Z$ has zero diagonal blocks. The logarithm series for $\det(I+Z)$ has no linear term. For $k\ge2$ the Frobenius inequality gives $|\operatorname{tr} Z^k|\le\|Z\|_F^2\|Z\|_2^{k-2}$. Consequently

$$
\left|\log|\det H|-\log|\det M|\right|
\le \sum_{k\ge2}\frac{t^k}{k}
\le L=\frac{t^2}{2(1-t)} .
$$

The saddle needs an additional correction. Let its unique unstable eigenvalue in $M$ be $-b$ with unit eigenvector $v$, and write the corresponding value in $H$ as $-b'$. The vector $v$ lies in one sector, so $v^\top E v=0$ and $b'\ge b$ by the Rayleigh principle. On $v^\perp$ the compression $C$ of $H$ is bounded below by $(g-F)I$. Taking the Schur complement at $-b'$ gives

$$
0\le b'-b=(Ev)^\top(C+b'I)^{-1}(Ev)\le \frac{F^2}{g-F+b}.
$$

Thus the **absolute change in log frequency** due to block projection alone is at most

$$
\frac12\left[L_x+L_y+\log\left(1+\frac{F_y^2}{b(g_y-F_y+b)}\right)\right].
$$

The recorded rows give only the larger of the two residuals, so the timing audit uses that value on both sides. The full replay uses separate residuals. On Cu8 these estimates are respectively about $4.83\times10^{-16}$ and $2.46\times10^{-16}$. They evaluate an exact-arithmetic inequality using ordinary measured inputs. They exclude floating-point rounding, finite differences, imperfect geometry and model bias. The observed differences between floating-point solvers can be larger.

The verifier checks two finite perturbations on four-dimensional blocks and rejects a closed gap. It also mixes two sectors on a real Cu4 matrix, compares the discarded norm against an explicit rotation, perturbs a site, corrupts a curvature entry and tests zero and two unstable directions at a putative saddle. These are numerical controls. The argument uses standard character projection and matrix perturbation techniques. See the [original discussion of the GLN analogy and the separate VIF question](../../benchmarks/vacancy/harmonic.md).
