# A tighter error test for mirror projection

[Follow-up design](PARITY.md) · [Original bound](BOUND.md)

The first test charges every discarded stiffness entry at first order. A mirror projection has extra structure. The part of the error that couples opposite parities has zero first-order effect on the log determinant. It can still change the measured displacement at first order. We therefore need **two separate tests**.

## Grounding, translations and the spectral floor

Fix the first atom of an $N$-atom periodic cell. Let $K$ be the resulting real symmetric Cartesian stiffness of dimension $d=3(N-1)$, in eV/Å². The grounded mirror $R$ is an orthogonal involution fixing the choice of grounded atom. Define

$$
M=(K+RKR)/2,\qquad E=K-M,\qquad E_+=(E+RER)/2.
$$

The proposed solver uses $M$. In exact arithmetic $RMR=M$ and $E_+=0$. We retain a term for any measured even component of $E$. The cancellation argument requires $M$ to commute with $R$.

Let $U$ stack $N-1$ identity triples vertically. For any grounded symmetric matrix $A$, put

$$
T=\begin{bmatrix}-U^T\\I_d\end{bmatrix},\quad
G=T^T T=I_d+UU^T,\quad
G^{-1}=I_d-UU^T/N,\quad
A_{\mathrm{full}}=TAT^T.
$$

The columns of $T$ span the orthogonal complement of the three uniform translations. The lift restores the unique symmetric matrix with grounded block $A$ and zero translation action. It recovers an original full matrix exactly when that matrix has translation invariance. Check this assumption separately.

In the orthonormal basis $TG^{-1/2}$, the lifted stiffness on that complement is $\widehat A=G^{1/2}AG^{1/2}$. Since $\det G=N^3$, the log determinant increases by $3\log N$ for positive-definite $A$. The increment cancels between $K$ and $M$.

A positive floor $g$ on $\widehat M$ can be tested without forming the dense $G^{-1}$. Use the symmetric border

$$
J(g)=
\begin{bmatrix}
M-gI_d & \sqrt{g/N}\,U\\
\sqrt{g/N}\,U^T & -I_3
\end{bmatrix}.
$$

Eliminating the last three variables by congruence gives blocks $-I_3$ and $M-gG^{-1}$. The latter is congruent to $\widehat M-gI_d$. Hence **exactly three negative eigenvalues and no zero eigenvalues** of $J(g)$ establish $\widehat M\succ gI_d$. The sign of the determinant alone is insufficient. A pivot count needs a symmetric factorization with a valid inertia interpretation, including both eigenvalues of any two-dimensional pivot. Reject inconclusive pivots.

## Log determinant

Write $e=\|TET^T\|_F$ and $q=e/g$. Require $q<1$. The translated and orthonormal forms of the lifted error have equal Frobenius norm. Thus $\widehat K\succeq (g-e)I_d$, which also proves positivity of the grounded $K$. For

$$
D=\widehat M^{-1/2}\widehat E\,\widehat M^{-1/2},
$$

we have $\|D\|_2\le\|D\|_F\le q$ and $\log\det K-\log\det M=\log\det(I_d+D)$. The linear term is

$$
\operatorname{tr}D
=\operatorname{tr}(M^{-1}E)
=\operatorname{tr}(M^{-1}E_+).
$$

The second equality follows by conjugating under the trace with $R$. The odd component changes sign while $M^{-1}$ is unchanged. In the lifted basis, the absolute trace is at most $\|TE_+T^T\|_*/g$, with the nuclear norm bounded by the entrywise absolute sum.

For each eigenvalue $x$ of $D$, the logarithm series gives $|\log(1+x)-x|\le x^2/[2(1-q)]$. Summing with $\sum x^2\le q^2$ yields an **absolute** error bound for the total log determinant,

$$
L=\frac{\sum_{ij}|(TE_+T^T)_{ij}|}{g}
 + \frac{q^2}{2(1-q)}.
$$

Both triangles and the restored rows matter. For instance $e^2=\|E\|_F^2+2\|EU\|_F^2+\|U^T E U\|_F^2$. The same block decomposition works for the entrywise absolute sum in $L$.

## Compliance

Let $B$ be the three grounded load columns for the target atom. The full balanced loads are $TB$. Put $Y=M^{-1}B$ and $C_A=B^TA^{-1}B$. Applying the inverse difference identity twice gives the exact expression

$$
C_K-C_M=-Y^TEY+(EY)^TK^{-1}(EY).
$$

Even loads and odd loads can couple through $E$. Dropping the first term merely because the log determinant has no linear odd term would be unsafe. From the lifted lower bound it follows that $K^{-1}\preceq G/(g-e)$. The second term is positive semidefinite, hence its Frobenius norm is at most its trace. An absolute compliance error bound is

$$
a=\|Y^TEY\|_F+\frac{\|TEY\|_F^2}{g-e}.
$$

Require $\|C_M\|_F>a$. The triangle inequality gives the bound relative to the **true** answer,

$$
\frac{\|C_K-C_M\|_F}{\|C_K\|_F}
\le \frac{a}{\|C_M\|_F-a}.
$$

## Admission and limitations

Admit this shortcut only when the floor, positivity and denominator tests succeed, all quantities are finite, and **both** $L$ and the relative compliance bound are at most $5\times10^{-7}$. A failed estimate leaves the earlier rule or the full calculation available. A rejected approximation is inconclusive about the material.

These statements concern the projection error in exact arithmetic. They assume the same grounding, atom order, units and loads throughout. Floating-point inertia decisions, solve errors, cancellation and sparse norm accumulation require independent numerical checks. The unused half budget provides a margin without proving a roundoff estimate. The extra sign count costs work. A higher fraction of admitted projections alone establishes neither a speedup nor a physical material property.
