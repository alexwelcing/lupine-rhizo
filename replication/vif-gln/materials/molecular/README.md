# Does a tight Müller minimum preserve the order of two geometries?

[Study](../README.md) · [Partner evaluation](partner.py) · [Optimization and PySCF](generate.py) · [Independent direct solve](../independent/independent.md) · [Matrices](results/)

**It fails on a neutral LiF pair extracted from a migrating lithium environment.** We take the shortest Li0–F contact in the initial central image of Ag–F–Li path 0 and track that same fluorine in the archived relaxed structure. Place the two atoms at that separation in vacuum. This defines a controlled finite molecular question. The embedding, charge transfer, spin state and energy of a LiF fragment in the periodic material remain unknown.

The full CI energy increases by **0.976852 eV**. The Müller minimum decreases by **0.192694 eV** in an independent optimization. The contact is longer in the second geometry. Energies include nuclear repulsion.

| Li0–F35 in STO-3G | 1.477922 Å | 1.838602 Å |
|---|---:|---:|
| CI total (Ha) | −105.43915696 | −105.40325831 |
| Müller lower estimate (Ha) | −105.61431644 | −105.62139785 |
| Müller feasible upper estimate (Ha) | −105.61431332 | −105.62139474 |

At each geometry the upper estimate is below the CI result. Thus the pointwise sign of the discrepancy offers no protection against the reversal. This is a numerical example concerning **differences**. It supplies no violation of the pointwise Müller lower-bound conjecture for Coulomb systems.

## How we used the partner inequality

We adapted [Gökmen’s molecular argument](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/paper/main.tex#L146-L175) to a real orthonormal spatial orbital basis. Write $V_{pqrs}=(pq|rs)$ in chemists’ convention, $J(R)_{pq}=\sum_{rs}V_{pqrs}R_{rs}$, $K_{pr,qs}=V_{pqrs}$. Here $h$ contains kinetic energy and nuclear attraction. A colon denotes the Frobenius product. Let $R$ be a symmetric reference matrix and $B=ZZ^\top$ a positive semidefinite penalty. Define

$$
g=h+J(R)+B,\qquad T=g\otimes I+I\otimes g-K.
$$

For the finite spin-orbital Müller minimum $M_*$ and any feasible spin-summed spatial trial $0\preceq D\preceq2I$, $\operatorname{tr}D=N$, set $x=\operatorname{vec}(\sqrt D)$ in pair-index order. Then

$$
L=E_{\rm nuc}+\tfrac N2\lambda_{\min}(T)-2\operatorname{tr}B-\tfrac12 R:J(R)
\ \le M_* \le\
E_{\rm nuc}+h:D+\tfrac12 D:J(D)-\tfrac12 x^\top Kx=U.
$$

The lower estimate uses positivity of Coulomb energy for the density difference, the spatial Pauli trace bound on $B$, and the Rayleigh inequality for the full spin-density square root of squared norm $N$. The reference need not itself be a physical density. The upper estimate uses equal spin blocks $D/2$. This trial restriction cannot raise the lower estimate. For $D=2P$ from the occupied RHF orbitals, the expression for $U$ recovers the non-fitted RHF determinant energy.

We optimize $R,Z$ by L-BFGS-B. For a normalized lowest eigenvector reshaped as $A$, the derivative with respect to $g$ is $N(AA^\top+A^\top A)/2$ at a simple eigenvalue. Project its occupations onto $[0,2]$ at trace $N$ for a feasible trial. Keep the best lower and upper witnesses independently. An optimizer stopping flag cannot establish the result. The saved matrices allow direct re-evaluation.

For input $a$ and relaxed $b$, the numerical comparison is $[L_b-U_a,U_b-L_a]$. Each endpoint has a $10^{-7}$ Ha outward allowance. A width of 1 meV or larger at either geometry, or overlap with zero for the difference, precludes a sign decision. The largest single-geometry width observed is 0.08535 meV or less. The allowance is heuristic. This calculation uses double precision without directed rounding. The [Lean proof](../../energy/vif/) concerns a different finite Hamiltonian.

## Where the reversal survives

All changes are relaxed minus initial in eV. The displayed interval endpoints are rounded outward. FCI uses all orbitals with fixed spin projection zero. CCSD(T) is an approximate comparison. A basis change alters both the Hamiltonian representation and the quality of the reference.

| Pair and index | Basis | Müller difference | Reference difference | Lupine fields |
|---|---|---:|---:|---:|
| Li–F35 · 3 | STO-3G | [−0.192781, −0.192610] | +0.976852 FCI | +1.332093 |
| Li–F79 · 3 | STO-3G | [−0.183748, −0.183590] | +0.970151 FCI | +1.319554 |
| Li–F35 · 3 | STO-6G | [−0.179285, −0.179113] | +0.982523 FCI | — |
| Li–F35 · 3 | 6-31G | [−0.482308, −0.482145] | +0.246038 CCSD(T) | — |
| Li–F35 · 3 | cc-pVDZ | — | +0.237116 CCSD(T) | — |
| Li–F35 · 0 | STO-3G | [−0.019970, −0.019800] | −0.091429 FCI | −0.111395 |
| Li–F79 · 6 | STO-3G | [−0.019560, −0.019391] | −0.089492 FCI | −0.109041 |
| Li–Li1 · 3, charge +2 | STO-3G | [−3.389083, −3.388962] | −3.410388 FCI | −3.419106 |
| Li–Li26 · 3, charge +2 | STO-3G | [−3.329449, −3.329299] | −3.349904 FCI | −3.357966 |

The contacts share a path. Treat these as sensitivity checks. The magnitude is basis dependent. The cc-pVDZ row contains no Müller calculation. Lupine’s [finite field solver](fields.py) uses density-fitted RHF for these singlets. Conventional RHF for the primary comparison gives +1.332498 eV. The small shift from fitting is distinct from the larger correlation and basis effects.

## Replication and a mathematical target

[Replay](replay.py) contracts the stored integrals, checks symmetries, occupation limits and traces, checks the pair spectrum, rotates the orbital basis and rejects eight corrupted witnesses. The full CI solver covers 44,100 determinants for minimal-basis LiF. In initial trials its residual stopping target of $5\times10^{-8}$ Ha was too strict for the convergence flag. We reran with $3\times10^{-7}$ Ha, retaining the energy threshold $10^{-12}$ Ha. The largest final CI residual was $2.58\times10^{-7}$ Ha or less. [The second calculation](../independent/independent.md) uses rotated orbitals and another molecular orientation, CI residuals below $7.5\times10^{-11}$ Ha, and a convex tangent bound on a directly optimized density. Both calculations use PySCF integrals. They share that potential source of error.

For a target energy $E$ define $\epsilon=E-M_*$. Then $\Delta E=\Delta M_*+\Delta\epsilon$. A justified bound $|\Delta\epsilon|\le b$ would widen the interval for $\Delta M_*$ on both sides by $b$. Only a widened interval excluding zero determines an order. **For the primary example any such bound must allow at least 1.1695 eV.** Closing the optimizer gap alone cannot meet this requirement. A first joint experiment could bound error variation along a short displacement in a common finite orbital space, including the basis response, and compare the result against a CI scan before considering embedded environments.
