# When does an approximate stiffness preserve both observables?

[Design](PROTOCOL.md) · [Independent synthetic tests](test_bound.py)

Let $K$ be the actual real symmetric stiffness after grounding one atom. Let $A$ be the symmetric operator whose answers the shortcut returns. For fixed loads $B$, write $C_M=B^T M^{-1} B$. In this study the loads apply unit forces in the three Cartesian directions at the target site with the opposite reaction at the grounded site.

The test needs a positive lower bound $g$ on the eigenvalues of $A$ and the complete residual $R=K-A$. It applies equally to unchanged reference reuse, a local correction, or projection onto two mirror sectors. A small atomic displacement alone supplies neither ingredient.

## An exact localized correction

Suppose $K_0\succeq\mu I$ with $\mu>0$. Let the columns of $U$ select distinct grounded coordinates in $S$, and let $D$ be the symmetric change retained on that principal block. Set

$$
A=K_0+UDU^T,\qquad
W=U^T K_0^{-1} U=LL^T,\qquad
T=I+L^T D L.
$$

Here $L$ is the **lower** Cholesky factor. The columns of $Q=K_0^{-1/2} U L^{-T}$ are orthonormal. Consequently

$$
K_0^{-1/2} A K_0^{-1/2}=I+Q(T-I)Q^T
$$

acts as $T$ on the selected subspace in that basis and as the identity on its orthogonal complement. Hence $A$ is positive definite exactly when $T$ is. In that case valid formulas are

$$
\begin{aligned}
g &= \mu\min(1,\lambda_{\min}(T)),\\
\log\det A &= \log\det K_0+\log\det T,\\
C_A &= C_{K_0}+Z^T(T^{-1}-I)Z,
\qquad Z=L^{-1} U^T K_0^{-1} B.
\end{aligned}
$$

These follow by congruence, the determinant product, and inversion on the two subspaces. No inverse of $D$ is required. If $S$ is empty, use $A=K_0$ and $g=\mu$. A mirror projection instead uses $A=(K+P^T K P)/2$ for an orthogonal grounded involution $P$. It needs its own lower bound on both parity blocks.

## Budget for the omitted terms

Include **both triangles** of the residual, all couplings across the boundary of $S$, and any discrepancy already incurred by projecting the reference. Define

$$
s=\sum_{ij}|R_{ij}|,\quad
\rho=s/g,\quad E=A^{-1/2} R A^{-1/2}.
$$

The nuclear norm of a single matrix unit is one. The triangle inequality and the spectral bound on the inverse square root give $\|E\|_*\le\|R\|_*/g\le\rho$. For $\rho<1$ the matrix $K$ is positive definite. If $e_j$ are the eigenvalues of $E$, then $\sum_j|e_j|\le\rho$, giving a bound on the **total** natural log determinant,

$$
|\log\det K-\log\det A|
\le\sum_j-\log(1-|e_j|)
\le-\log(1-\rho).
$$

The last step uses $\prod_j(1-|e_j|)\ge1-\sum_j|e_j|$. A bound on just the largest singular value would generally require a dimension factor.

From $(1-\rho)A\preceq K\preceq(1+\rho)A$, inversion and compression by $B$ yield $(1-\rho)C_K\preceq C_A\preceq(1+\rho)C_K$. In an orthonormal eigenbasis of $C_A-C_K$, each absolute eigenvalue of this difference is bounded by $\rho$ times the corresponding diagonal entry of $C_K$. Sum their squares. The squared diagonal entries sum to at most the squared Frobenius norm. Thus

$$
\frac{\|C_A-C_K\|_F}{\|C_K\|_F}\le\rho
\quad\text{for } B\ne0.
$$

The denominator is the true compliance norm. Using the returned compliance as denominator instead gives the conservative bound $\rho/(1-\rho)$.

For the half budget, require both bounds to be at most $5\times10^{-7}$. Evaluate the log bound with `-log1p(-rho)`. If a floor is unavailable, a factorization is inconclusive or the bound exceeds budget, use the full calculation. An uncertain shortcut can correspond to a perfectly stable matrix.

## Scope

These inequalities use exact arithmetic. Positive pivots of a shifted symmetric factorization can establish a spectral floor in exact arithmetic. Ordinary floating-point pivots, eigenvalues, solves, cancellations and residual sums are subject to roundoff. Reserving half the error allowance leaves room for numerical error without proving that it fits. Compare the returned answers and stability decisions against the independent dense calculation. Neither this bound nor that comparison validates the interatomic potential or a physical equilibrium.

Run `python -B test_bound.py` here with NumPy. The tests use artificial matrices and direct dense solutions independently of the implementation under study.
