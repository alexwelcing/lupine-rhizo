# An independent check on molecular vibrations

[Implementation](modecheck.py) · [Analytic controls](test_modecheck.py)

A free nonlinear molecule with 26 atoms has 72 internal coordinates. Removing six eigenvalues by size can discard a soft torsion or a genuine instability. The following calculation removes rigid motion before solving for the frequencies.

For Cartesian velocities $u_i$, masses $m_i$ and site positions $r_i$ relative to the center of mass, impose

$$
\sum_i m_i u_i=0,\qquad \sum_i m_i r_i\times u_i=0.
$$

These six linear equations define a matrix $C$. Scale its rows to unit length and use column-pivoted QR to select six dependent Cartesian components. Solve for those components in terms of the others, giving a basis $B$ with $CB=0$. Check the residual explicitly. For the symmetric part $K$ of the raw Cartesian stiffness and the diagonal Cartesian mass matrix $M$, solve

$$
(B^T K B)y=\lambda(B^T M B)y.
$$

The mass metric on the right is essential because these basis columns are generally nonorthogonal. This route checks a separate rigid-motion projection on the same inputs. It cannot test the electronic model, the finite-difference stencil or whether an input geometry is stationary.

Use masses 1.008, 12.011 and 14.007 u for H, C and N. With curvature in eV/Å², the cycle frequency of each positive mode is $\sqrt{\lambda\,1.602176634\times10^{-19}/(10^{-20}\,1.66053906660\times10^{-27})}/(2\pi)$ Hz. The log product sums natural logarithms of positive cycle frequencies expressed in THz. Divide Hz by 29,979,245,800 cm/s to obtain wavenumbers. A negative reported wavenumber denotes an imaginary mode. Signs use the literal eigenvalues. The smallest absolute eigenvalue is available for a separate numerical confidence check.

Run `python -B -m unittest -v test_modecheck` in this directory. Tests include known positive and unstable spectra with unequal masses, large artificial curvature on rigid directions, a skew perturbation, rigid transformations, atom permutations and degenerate geometries.
