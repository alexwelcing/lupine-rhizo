# Which densities attain the two-row partner floor?

**Result checked in [Lean](vif/).** The same density attains the Müller minimum on the whole interval $0\le u\le1$. Several densities achieve this value. At $u=1$ an additional family with coherence between rows becomes possible. A test at the end of this note isolates that change while preserving all eight diagonal densities.

Gökmen gives the solution at $u=1$ in [§IV A](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/paper/main.tex#L289-L306) and uses uniform reference density and zero penalty in [the numerical comparison](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/python/mueller_circles.py#L89-L106). Here we specialize [Partner.partner_floor](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/lean/VifGeneral/Partner.lean#L91-L100) and examine its equality conditions. The [56-state ground-energy comparison](crosscheck.md) is separate.

## The gap as a sum of squares

Order the eight orbitals by **column, row, spin**, with spin varying fastest. A channel is a fixed (row, spin) pair. The hopping $h$ flips the column with amplitude $-1$. Use [TwoRows.W](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/lean/VifGeneral/TwoRows.lean#L17-L23), including its unit diagonal. Allow every $0\preceq\gamma\preceq I$ with trace three. Write $s=\sqrt{\gamma}$, $\rho=\mathrm{diag}(\gamma)$, $r_i=3/8$ and $B=0$.

At zero repulsion between rows, $W(0)$ is the Gram matrix of site indicators. At $u=1$, $W(1)$ is the Gram matrix of column indicators. Their convex combination $W(u)$ is positive semidefinite and $Wr=v\mathbf{1}$, where $v=3(1+u)/4$. Put $c=(1+\sqrt{17})/4$, $t=2v-2c$ and

$$
P\psi=(h+vI)\psi+\psi(h+vI)-W\odot\psi,\qquad
L(u)=\frac{3t-r^\top Wr}{2}=\frac98(1+u)-3c.
$$

Expanding [the functional](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/lean/VifGeneral/Partner.lean#L20-L30) gives an exact gap in the Hilbert–Schmidt inner product,

$$
2\bigl(\mathcal M_u(\gamma)-L(u)\bigr)
=\langle s,(P-tI)s\rangle+(\rho-r)^\top W(\rho-r).
$$

Fix an ordered pair of channels. In its four-dimensional block the subscripts below label columns. Set $w=1$ if the rows agree and $w=u$ otherwise. Define

$$
(p,m)=\frac1{\sqrt2}(\psi_{00}+\psi_{11},\psi_{00}-\psi_{11}),\qquad
(q,n)=\frac1{\sqrt2}(\psi_{01}+\psi_{10},\psi_{01}-\psi_{10}).
$$

The two hopping terms give $-4\,\mathrm{Re}(\bar p q)$. Completing the square with $2c-1=2/c$ gives the block contribution

$$
2c|q-p/c|^2+(1-w)|p|^2+(2c-w)|m|^2+2c|n|^2.
$$

Every coefficient is nonnegative. Summing over the 16 ordered channel pairs gives the hypothesis `ht` of `Partner.partner_floor` for **arbitrary complex** $\psi$. Both terms of the gap vanish for the witness below with $F=I_4$.

## Equality and the extra freedom at unit repulsion

For $w<1$ equality forces the whole block to vanish. For $w=1$ equality requires $m=n=0$ and $p=cq$. Thus a nonzero block is proportional to $C$ below. The **complex dimension** of $\ker(P-tI)$ is eight for $u<1$ and sixteen at $u=1$. This counts complex directions. Physical minimizers must also meet positivity, trace and occupation constraints.

$$
C=\begin{pmatrix}c&1\\1&c\end{pmatrix},\qquad
s=\sqrt{\frac{3}{8(1+c^2)}}\,C\otimes F.
$$

Since $C$ is positive definite, admissibility requires $F\succeq0$, $\mathrm{tr}(F^2)=4$ and $3(c+1)^2\|F\|_{\rm op}^2\le8(1+c^2)$. Each column has diagonal densities $\tfrac38\mathrm{diag}(F^2)$. The remaining conditions are necessary and sufficient.

* **For $0\le u<1$**, the pair kernel requires $F=F_0\oplus F_1$ in row order. The Coulomb contribution to the gap vanishes exactly when each site has density $3/4$, so $\mathrm{tr}(F_0^2)=\mathrm{tr}(F_1^2)=2$.
* **For $u=1$**, the pair kernel allows a full $4\times4$ channel matrix. Each column already has total density $3/2$ by the trace condition.

### A test with identical occupations

Take $Q=\frac1{\sqrt{65}}\begin{pmatrix}8&1\\1&8\end{pmatrix}$. Compare $F_{\rm spin}=I_2\otimes Q$ with $F_{\rm row}=Q\otimes I_2$. Both have largest eigenvalue $9/\sqrt{65}$ and satisfy the Pauli bound. The two resulting densities have identical spectra and diagonal entries $3/8$. The spin mixture attains $L(u)$ throughout. For the row mixture, only the exchange term changes, giving

$$
\mathcal M_u(\gamma_{\rm row})-L(u)=
\frac{3c^2}{130(1+c^2)}(1-u).
$$

The [formal equality criterion](vif/Equality.lean) applies to every physical density, including these examples. The spin and row controls and the explicit expression for their energy difference are separate exact calculations.

## Exact replay

Run `python -B identity.py` with standard Python 3.10 or later. [The checker](identity.py) represents $a+b\lambda$ by integer pairs with $\lambda=2c$ and $\lambda^2=\lambda+4$. Clearing denominators removes the square roots in the normalization. It compares every entry of $8(P-tI)$ with the sum of weighted outer products at both endpoints. The matrices and the three fixed-witness energy differences are affine in $u$, so the two comparisons determine both coefficients. Positivity throughout follows by convexity.

The checker also evaluates block minors, rejects a missing exchange diagonal and reversed hopping, and exhibits a negative direction at $u=2$. This is an exact arithmetic replay of the finite model. The Lean test uses the entries of the positive square root and the diagonal of the density directly. The equivalent parameterization by an operator norm on F is a written argument.
