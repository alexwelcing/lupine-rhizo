# Does symmetry preserve the harmonic response after relaxation?

[Local design](PROTOCOL.md) · [All 44 states and 40 comparisons](report.json) · [Coordinates and spectra](data/) · [GaN model](../SOURCES.md) · [Replay](verify.py)

**The adaptive route reproduced all 40 frequency-product ratios.** Blind mirror projection missed the tolerance in 12 cases. The difference is clearest in the 512-site zincblende cell. With a transverse force of 0.1 eV/Å, the projected result missed **25.0% of the change in the log product**. Its relative error in the product itself was 0.0172%. Both measures matter when the material response is small.

This supplementary test follows the [frozen-coordinate study](../PROTOCOL.md). We now compare stationary states of a specified loaded potential. It uses the same material, potential and solvers. The [separate plan](PROTOCOL.md) was recorded before generating these new states. There is no external registration, new material holdout or timing comparison.

## What the physical quantity measures

Start at the unloaded fixed-cell minimum. Apply opposite forces to the first Ga and N and relax all internal coordinates. For a force vector $f$ on N, a reaction $-f$ on Ga and displacements $u$ from the original coordinates, the relevant potential is

$$
U_f(x)=U_0(x)-f^T(u_{\rm N}-u_{\rm Ga}).
$$

The linear term is defined on a local unwrapped branch. It has zero second derivative, so the stiffness of the loaded system is the bare Hessian **evaluated at the loaded minimum**. The two potentials generally have different forces there. For example, the 512-site transverse load of +0.1 eV/Å increases the bare energy by 0.7463 meV relative to the unloaded state. It lowers the loaded potential by 0.7462 meV after including 1.4925 meV of applied work.

For the $3N-3$ nontranslational frequencies of each cell we measure

$$
R_f=\prod_j\frac{\nu_j(f)}{\nu_j(0)},\qquad
\ell_f=\log R_f.
$$

In a classical harmonic basin at temperature $T$, $k_B T\ell_f$ gives the change in the vibrational free-energy contribution for this fixed cell. The minimum energy shift is separate. This comparison excludes quantum occupation effects, zero-point energy, anharmonicity and thermal expansion. Each finite supercell represents a periodic array of force pairs. We infer no saddle, transition rate, bulk-limit response, relative phase stability or experimental accuracy.

## Two ways to compute the product

1. **Independent spectral calculation.** Form $D=M^{-1/2} H M^{-1/2}$ using Ga and N masses of 69.723 and 14.007 u. Reflect the normalized vector of square-root masses onto the first coordinate axis, with the same transformation for each Cartesian component. Remove the three known translations in this orthonormal basis. [Diagonalize the remaining full matrix](spectrum.py) and apply $\ell_f=\tfrac12\sum_j[\log\lambda_j(f)-\log\lambda_j(0)]$. Frequency unit factors cancel.
2. **Grounded determinant.** Fix the three coordinates of the first Ga as a translation gauge. The [adaptive solver](../router.py) returns a log determinant for the remaining stiffness $K$. Compute $\ell_f=\tfrac12(\log\det K_f-\log\det K_0)$. Use the same calculation for both endpoints within each method.

Why may we omit the masses in the second calculation? If the only zero modes are translations, the product of the positive eigenvalues of $D$ satisfies

$$
\operatorname{pdet}(D)=\det(K)\frac{(\sum_i m_i)^3}{\prod_i m_i^3}.
$$

The principal minor after deleting the Ga coordinates equals $\det(K)/\prod_{i\ne 0}m_i^3$. By the complementary-minor identity for an orthogonal eigenbasis this minor is also the positive eigenvalue product times the squared determinant of the three normalized translations restricted to atom zero, $(m_0/\sum_i m_i)^3$. Equating these expressions gives the formula. We check it for every state. The mass factor cancels between loaded and unloaded states of the same cell with unchanged species.

## What the router chose

In each box, one stream starts at the unloaded minimum. We tested the unit Ga-to-N bond direction, which is even under the original mirror, and the unit normal to that mirror, which is odd. The normal is $[100]$ for W and $[1,-1,0]/\sqrt2$ for Z. Signed loads were $10^{-6},10^{-3},10^{-2},0.1,-0.1$ eV/Å per direction. Each loaded structure starts independently from the same unloaded state. The solver receives stiffness matrices and the original reflection. It has no access to the spectral results when choosing a route.

| Calculation | Cases outside tolerance | Largest absolute error in log ratio | Largest relative error in product |
|---|---:|---:|---:|
| Unconditional mirror projection | 12 of 40 | 1.7232 × 10⁻⁴ | 1.7233 × 10⁻⁴ |
| Unblocked sparse solve | 0 of 40 | 1.1600 × 10⁻¹² | 1.1600 × 10⁻¹² |
| Adaptive stream | 0 of 40 | 1.4390 × 10⁻¹² | 1.4390 × 10⁻¹² |
| Additional product budget | 0 of 40 | 1.4390 × 10⁻¹² | 1.4390 × 10⁻¹² |

Both tolerances were $10^{-7}$. We compare relative errors via $|\operatorname{expm1}(\ell_{\rm method}-\ell_{\rm spectrum})|$. Reported maximum errors near $10^{-12}$ include numerical differences in both routes. A criterion on the ratio near one can pass even when a tiny change in that ratio is unresolved.

**All 20 even loads used the mirror blocks. All 20 odd loads fell back to the unblocked sparse calculation.** Blind projection failed for the three larger odd loads in each cell. The other eight odd cases would have met the numerical tolerance under projection. These are conservative fallbacks. The equal weighting of the two paths is a design choice and yields no operational frequency estimate.

| Cell | Modes | Even load, $R_{+0.1}$ | Odd load, $R_{+0.1}$ | Blind relative error for the odd load |
|---|---:|---:|---:|---:|
| W96 | 285 | 0.999912145 | 0.999269163 | 1.647 × 10⁻⁴ |
| Z64 | 189 | 0.999855842 | 0.999330428 | 1.666 × 10⁻⁴ |
| W360 | 1,077 | 0.999859586 | 0.999301406 | 1.702 × 10⁻⁴ |
| Z512 | 1,533 | 0.999850643 | 0.999309810 | 1.723 × 10⁻⁴ |

The opposite odd loads at ±0.1 eV/Å are related by reflection. Their relaxed displacements agreed under that map within 7.11 × 10⁻¹⁵ Å. Their log ratios agreed within 5.27 × 10⁻¹³.

**A reason to expect the observed bias.** If $K$ is positive definite and $P$ is an orthogonal reflection, concavity of the log determinant gives
$$
\log\det[(K+P^T K P)/2]\ge\tfrac12(\log\det K+\log\det(P^T K P))=\log\det K.
$$
The unloaded reference preserves the mirror. Projecting only changes the loaded determinant in exact arithmetic, shifting its log ratio upward. In Z512 the odd load at +0.1 eV/Å gave $-0.00069043$ in the full spectrum and $-0.00051811$ after blind projection. The projection obscured nearly one quarter of the negative signal. Bias in a ratio of two symmetry-broken structures need not have this sign.

**Composing bounds.** If the two stream results report log determinant omission bounds $b_f,b_0$, a conservative product error bound is $\operatorname{expm1}[(b_f+b_0)/2]$. A full solve contributes zero omission. We would repeat both full solves if this bound exceeded $5\times10^{-8}$, reserving half the allowance for numerical effects. The largest bound was $2.680\times10^{-8}$, so this extra rule changed no decision. The test gives no evidence for its behavior close to the threshold. See [the residual argument](../BOUND.md) for its exact-arithmetic assumptions.

## Stationarity and reproduction

[Grounded Newton steps](relax.py) use no mirror constraint. All four nominal structures already met the force tolerance. Each new load converged in one to three steps. The largest site motion was 0.01552 Å or less. Every mass-weighted translation complement was positive, with minimum eigenvalue at least 0.02014 eV/(Å² u). The largest net force component on any atom including the grounded site was below 1.485 × 10⁻¹² eV/Å analytically and below 1.486 × 10⁻¹² eV/Å in LAMMPS.

The [independent engine](../engine/) reproduced all 44 bare energies within 1.665 × 10⁻¹⁰ eV and force components within 2.384 × 10⁻¹³ eV/Å. We additionally stored one centered column at each state (N, x axis, step 10⁻⁵ Å). Its largest discrepancy from the analytical Hessian was below 8.891 × 10⁻⁹ eV/Å². The two product calculations share an analytical Hessian implementation. The engine column is a spot check on these states.

From this directory with the parent NumPy and SciPy environment, run

```sh
export OPENBLAS_NUM_THREADS=1 OMP_NUM_THREADS=1 MKL_NUM_THREADS=1 BLIS_NUM_THREADS=1
python -B verify.py
python -B verify.py --deep
```

The first command checks archived records, recomputes force balance and all decisions, and diagonalizes both small boxes at all 22 states. The second repeats all 44 diagonalizations. Inspect `stationary_met`, `mirror_pair_met`, `stream_met` and `comparison`. The `passed` field denotes successful replay. For a completely fresh run install the [pinned simulation environment](../engine/README.md#generate-the-force-records), then run

```sh
work=$(mktemp -d)
python -B relax.py "$work/run"
python -B spectrum.py "$work/run"
python -B verify.py "$work/run" --deep
```
