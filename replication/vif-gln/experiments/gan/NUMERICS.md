# A correct compliance can coexist with a wrong determinant

[Challenge](README.md) · [Loaded soft mode](limit/) · [Original stress design](SCREEN.md) · [Rotated test](ROTATED.md) · [All outputs](unloaded.json) · [Precision screen](screen.py)

The original sparse policy made **four wrong numerical returns on 30 rotated soft-mode controls**. All four came from its unblocked fallback. A small truncation bound and a small load residual leave a third question open. Did finite-precision elimination resolve every mode contributing to the determinant?

## A failure small enough to check by hand

Pin the first of three sites. Start with six independent coordinates of unit stiffness. Apply the three test loads to the first three coordinates. On coordinates four and five replace the identity by

$$
\begin{pmatrix}3&3\\3&3+h\end{pmatrix},\qquad
h=\operatorname{binary64}(3+3\cdot10^{-10})-3.
$$

Compliance is still the identity. The determinant is $3h$. We can evaluate it accurately because the two nearby binary64 numbers subtract exactly. The local update drops **zero** entries. Its smallest dimensionless update eigenvalue, approximately $1.5\times10^{-10}$, passes the original positive-pivot rule. Its answer agrees with dense Cholesky.

| Computation | Natural log determinant | Absolute error |
|---|---:|---:|
| Analytic, using the stored matrix | −20.82862626986387 | — |
| Original local update | −20.82863071076546 | 4.44 × 10⁻⁶ |
| Dense Cholesky | −20.82863071076546 | 4.44 × 10⁻⁶ |
| Full sparse factorization | −20.82862626976387 | 1.00 × 10⁻¹⁰ |
| Additional screen and 45-digit solve | −20.82862626986387 | Below display precision |

The first two numerical answers exceed the absolute tolerance of 10⁻⁶. The dense solve has zero load residual. The [omission bound](BOUND.md) remains valid in exact arithmetic. The error here comes from eliminating almost dependent coordinates.

## Move the same failure into a GaN matrix

Take the 189-coordinate grounded zincblende stiffness $K_0$, a vector $u$ supported away from the three loads $B$, and $v=K_0u$. Form

$$
K_\delta=K_0-(1-\delta)\frac{vv^T}{u^TK_0u}.
$$

In exact arithmetic $\det K_\delta=\delta\det K_0$. Congruence by $K_0^{-1/2}$ leaves one changed eigenvalue $\delta$ and hence one negative mode for $\delta<0$. For $\delta>0$ the inverse correction is proportional to $uu^T$. Because $B^T u=0$, the measured compliance does not change. This isolates determinant sensitivity. A test of only the three loads can miss the error completely.

The [generator](unloaded.py) lifts the grounded operator to a translation-invariant Cartesian one, retaining the actual rounded grounded entries. It uses three coordinate indices, both signs and five distances to singularity. We compare against a 70-digit elimination in reverse order on the stored matrix, with the three loaded coordinates eliminated last. Near singularity, using the requested value of $\delta$ as the reference would conflate rounding the input with solving it.

| Stress panel | Original stream | Standalone full sparse route | Dense Cholesky | Additional screen |
|---|---:|---:|---:|---:|
| Coordinate-aligned mode, 30 | 0 errors | 0 | 0 | 0 |
| Rotated mode, 30 | **4 errors** | 4 | 6 | 0 |
| Earlier loaded spring, 20 | 8 refusals | 8 refusals | 5 errors | 0 |

Each 30-case panel has 15 positive and 15 nonpositive matrices. The aligned perturbation shrinks an entire column. Rotating it across two coordinates forces the solver to resolve cancellation instead. On the rotated panel the original policy declined **all** reduced answers. The full solver returned the right signs but missed the log tolerance for `6/13`, `49/11`, `124/11` and `124/13`. These keys give the zero-based initial coordinate and the signed exponent. The largest log error was 1.06 × 10⁻⁴ while every compliance error was below 4 × 10⁻¹⁵. The [loaded spring](limit/) shows the complementary failure when a soft mode couples directly to the observable.

These perturbations change the matrix by design. They are diagnostic controls built on the same GaN reference, without a claim that a particular atomic distortion produces them.

## What the revised policy does

[Screened](screen.py) evaluates the original proposal and then asks for an estimated lower spectral margin larger than

$$
g_{\rm request}=n\,\epsilon_{\rm binary64}\|K\|_\infty/(5\times10^{-7}).
$$

For a shortcut, subtract the omitted absolute sum from its calculated floor. If this margin suffices, retain the answer. Otherwise test the shifted full stiffness and, if that succeeds, use the full answer. If the test is inconclusive, solve the grounded system directly at 45 decimal digits up to 192 coordinates. Withhold an unresolved larger case. The size limit bounds the cost of the Python demonstration.

This rule sent **all 60** unloaded controls and **all 20** earlier loaded controls to decimal arithmetic. It also resolved the three-site witness. The 244 material rows retained their original routes and passed the original thresholds. The timing tables cover the earlier stream. The added check has a cost, including another sparse factorization on some paths. No speed estimate is assigned to this version.

The threshold is a heuristic scale for roundoff. Neither a floating-point shift test nor a fixed number of decimal digits proves a forward error bound. The two decimal calculations share elimination code, although the precision and elimination order differ. The hand calculation and the original rank-one [spring reference](limit/decimal_ldl.py) use independent identities. Larger matrices and modes even closer to zero need their own evidence. The practical consequence is to record **unresolved** separately from **nonpositive**, and to retain a precision escalation path even after a shortcut was declined.

## Audit

Run `python -B unloaded.py` to score the records and check the analytic example. Use `python -B unloaded.py --deep` to regenerate the matrices, both elimination orders, the known spring cases and the full material pass. The first attempt to lift a target matrix exposed small asymmetry in the three pin rows. The generator now copies one triangle and asserts that the entire grounded input remains unchanged. An initial report reader also expected a route name on the dense reference. Its display label is now applied during scoring. Neither correction changes the grounded inputs or solver criteria.
