# Can the reversal survive a different solver?

[Independent solver](independent.py) · [Point results](result.json)

**Yes, for isolated neutral LiF in STO-3G.** Along the x axis the longer pair costs 0.0358986525905 Ha more in full configuration interaction and 0.0070813801142 Ha less at the Müller minimum. These are total energies including nuclear repulsion. The two points agree on the ordering *between methods* at fixed geometry, with the Müller value lower at each. The error changes enough to reverse the ordering *between geometries*. This check cannot determine a crystal migration barrier.

## Independent route

The [partner argument](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/paper/main.tex#L146-L175) bounds the minimum from a two-particle problem. Here we optimize the functional directly. Use equal spin blocks $D/2$ in a real orthonormal spatial basis. Put $X=\sqrt D$, with $X$ eigenvalues $x_i$. The nonorthogonal atomic-orbital kernels are $U\,\mathrm{diag}(x_i^2) U^T$ and $U\,\mathrm{diag}(x_i) U^T$, with $U^TSU=I$ for overlap $S$. Contract them directly with the atomic-orbital integrals using PySCF’s Coulomb and exchange operations. In orthonormal coordinates the energy is

$$
M=E_{\rm nuc}+h:D+\tfrac12 D:J(D)-\tfrac12 X:K(X).
$$

A restricted Hartree–Fock determinant calibrates the factors. We vary the orbitals by exponentiating a real skew matrix. Exploratory optimizations suggested three spatial occupations pinned at two. The final constrained solve uses this face, then refines the free occupations and rotations by solving stationarity equations. The pinning is a choice of trial family.

**Checking the whole density domain.** For the Coulomb kernel, the matrix of repulsion integrals on orbital products is positive semidefinite. A real factorization writes the exchange contraction as a sum of $\mathrm{Tr}(\sqrt\gamma A\sqrt\gamma A)$ with Hermitian $A$ acting trivially on spin. [Lieb’s trace concavity theorem](https://doi.org/10.1016/0001-8708(73)90011-X) makes each term concave. The full functional is convex because the direct term is a positive quadratic form and exchange enters negatively.

At the strictly positive equal-spin trial, the derivative with respect to the full spin density is $G\oplus G$. In the trial’s natural orbitals the square-root derivative gives

$$
G_{ij}=[h+J(D)]_{ij}-\frac{K(X)_{ij}}{x_i+x_j}.
$$

Minimizing the affine tangent over all spin densities with occupations in $[0,1]$ and trace 12 gives the trial value minus $G:D$ plus the sum of the 12 smallest eigenvalues of $G\oplus G$. This lower comparison permits any spin structure and releases all three pinned occupations. The largest absolute difference between it and the trial was below $8\times10^{-14}$ Ha. Signed differences of either sign at that scale reflect floating-point roundoff. This is a numerical check, without directed rounding.

**Independent reference.** The PySCF direct_spin1 solve spans 44,100 determinants in the $M_s=0$ sector, with occupied and virtual orbitals separately rotated and no frozen core. Each spin multiplet has an $M_s=0$ component for this even electron count and spin-independent Hamiltonian. We checked the eigenvector residuals and spin expectations. Rotating the molecule from the x axis to $(2,-1,2)/3$ changed the computed energies by less than $2\times10^{-13}$ Ha. The residuals test convergence, without guaranteeing that Davidson found the lowest eigenvalue.

## Replay

Use Python 3.12, PySCF 2.15.1, SciPy 1.18.1 and NumPy 2.6.0. Run `python -B independent.py > fresh.json`. The script limits BLAS and OpenMP threads before importing numerical libraries and tests both signs, orientation, determinant calibration, density feasibility, convex tangent and CI residuals. Compare differences in Hartree with a tolerance appropriate to the platform. Last digits and iteration counts can vary.
