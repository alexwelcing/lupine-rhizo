# From a twofold rotation to 72 internal modes

[Protocol](PROTOCOL.md) · [Inputs](structures.xyz) · [Electronic calculations](molecule.py) · [Signed action](routes.py) · [Independent vibration check](MODES.md)

## Which information can be discarded?

The copper study combined symmetry and spatial support. Here a gradient from a displaced atom can have appreciable components on both rings. The terminal nitrogens are 9.853 Å apart at the reference minimum and the direct cross block between them has an entry of magnitude 0.294 eV/Å². Dropping all cross-ring entries fails a direct check. This observation tests a particular partition. It does not rule out all locality schemes.

The GLN and VIF correspondence motivated a question about which observable survives a reduction. Here the sufficient condition is ordinary gradient equivariance. The comparison does not require either preprint to prove a statement about this electronic code. Symmetry-reduced displacements are established practice, as in [Phonopy's finite-displacement method](https://phonopy.github.io/phonopy/reference.html). The evidence here concerns a concrete controller, its failure test and the surviving molecular observables. Our timings compare the prototype against direct central differences. Established symmetry-aware software and analytic Hessians are separate baselines.

## Signed displacements

Let $X$ stack all Cartesian coordinates about the geometric center. Let $R$ act by a common signed permutation of Cartesian axes and a permutation of sites. If $RX=X$ and $E(RY)=E(Y)$ in a neighborhood, orthogonality and the chain rule give

$$
g(RY)=R g(Y),\qquad g=\nabla E.
$$

For $R e_j=s_j e_{p(j)}$ and $\sigma=\pm1$,

$$
g(X+\sigma h s_j e_{p(j)}) = R g(X+\sigma h e_j).
$$

An x or y displacement flips sign under the observed half-turn. Rotating a column without swapping those plus/minus probes gives the wrong derivative. For each of 48 signed axis permutations we require a unique bijection of like species within 10⁻⁸ Å. We check closure on signed probes. Ambiguous assignments are discarded. An invalid group gives only identity. Every original pose admits exactly two actions in this frame. The nonidentity action exchanges the two sets of 13 atoms. It fixes no signed probe, giving 78 orbits of size two. The reduced schedule depends on the coordinates and elements alone. External fields, asymmetric contacts, site-specific constraints, inconsistent electronic solutions or an energy that depends on atom labels can break the premise even for an exact geometric match.

Only signed axis permutations are searched. A generic rigid reorientation can hide a valid axis, costing speed. Approximate equality is a numerical heuristic. The internal tolerance cannot bound Hessian error for another model. The [boundary experiment](SUPPLEMENT.md) tests one coordinate on either side of that tolerance.

## Direct and independent checks

For neutral singlet [GFN2-xTB](https://doi.org/10.1021/acs.jctc.8b01176) we construct a fresh [tblite calculator](https://tblite.readthedocs.io/en/latest/tutorial/python/singlepoint.html) per probe, SCC accuracy factor 10⁻⁶ and maximum 500 iterations. Other settings use tblite 0.8.0 defaults. Coordinates enter in bohr. Gradients return in hartree per bohr and are converted to eV/Å. The central stencil uses $h=0.001$ Å and

$$
H_{ij}=\frac{g_i(X+h e_j)-g_i(X-h e_j)}{2h}.
$$

[verify.py](verify.py) differences the direct rows independently of the orbit reconstruction. It separately swaps the two 13-site blocks and reverses x and y to check every expanded gradient. We score raw matrices before replacing $H$ by $(H+H^T)/2$. At the minimum the largest $|H_{ij}-H_{ji}|$ is 1.81 × 10⁻⁴ eV/Å². This finite-difference asymmetry is much larger than the disagreement between schedules.

Let $D$ contain the three translations and three infinitesimal rotations. SVD gives an orthonormal complement $U$ to the columns of $M^{1/2}D$. The projected mass-weighted matrix is

$$
U^T M^{-1/2} (H+H^T) M^{-1/2} U/2.
$$

Using the arithmetic center for rotations spans the same six-dimensional space because changing the center adds translations. The independent [momentum elimination](MODES.md) uses the center of mass, QR and a generalized eigenvalue problem. We compare every ordered eigenvalue, every signed wavenumber and the sum of natural logs of positive frequencies in THz. A negative signed wavenumber denotes an imaginary frequency. At a nonstationary geometry these projected curvatures are diagnostic. They have no transition-state interpretation.

## Establishing the two branches

The coordinates are built from two para-substituted rings. Each ring's transverse vector is the difference of the sums of off-axis carbon positions on opposite sides of the central bond, projected perpendicular to the bond. The signed angle uses an oriented pair of these vectors. The physical angle between planes folds the result into 0° to 90°. Thus a signed endpoint of 140.7855° corresponds to an acute angle of 39.2145°. “Planar” means the carbon rings have zero relative twist. Both amines can pyramid.

The reference search uses a C₂ operation exchanging the rings. It fixes the bridge midpoint and axis and starts at 34°. Fixed-angle runs constrain the left transverse vector to the required half-angle. The optimizer minimizes the energy in the remaining linear subspace. BFGS reported precision loss at the reference and 0° poses. Their measured unrestricted maximum forces were 5.94 × 10⁻⁷ and 2.64 × 10⁻⁶ eV/Å. The 90° force was 9.29 × 10⁻⁵ eV/Å, just below the planned 10⁻⁴ threshold.

A second scan changes the initial half-angle by 90° and the signed target by 180°. The branch labels `cis` and `trans` refer to amine pyramids on the same and opposite sides at 0°. Each of 38 fixed-angle points is relaxed separately. A separate unconstrained run starts with only one NH₂ pyramid inverted. That run recovers the second minimum and its 72 positive modes. We did not enumerate all conformers.

[release.py](release.py) starts 0.12 Å down either sign of the most unstable displacement, scaled by peak atomic motion, then releases all coordinates. [stationary.py](stationary.py) first takes one unconstrained internal Newton step using the direct Hessian, recomputes the entire stencil and repeats those releases. Both programs recompute full spectra at both ends. These tests support local saddle connectivity. Neither a dynamical trajectory nor an intrinsic reaction coordinate was calculated.

For the exploratory 298.15 K calculation each branch receives equal prior weight. We integrate the discrete Boltzmann weights over a uniform acute-angle grid by the trapezoid rule. The ordinary average is 40.425° and the effective angle $\arccos\sqrt{\langle\cos^2\theta\rangle}$ is 40.758°. The 10° grid gives 40.424° and 40.758°. This surrogate ignores coordinate-dependent entropy, zero-point effects, contact geometry and the electronic transmission function. It cannot predict junction conductance.
