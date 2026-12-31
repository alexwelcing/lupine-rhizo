# A mode-specific anharmonic check

[Design](CUBIC-PLAN.md) · [Code](cubic.py) · [Convergence and weights](third/summary.json) · [Real-space oracle](BLOCH-ORACLE.md)

**The three-phonon linewidths reduce the optical contrast by about 40–44% in this empirical sheet.** This tests the effect of nonuniform damping, including out-of-plane scattering partners. Our [independent PBE calculation](spectra/) uses experimental linewidth scenarios. We keep its frequencies separate. Combining the two models would silently mix different spectra and different allowed scattering channels.

## Input and checks

We use the [Kinaci et al. BN parameterization](https://doi.org/10.1103/PhysRevB.86.115410) from `BNC.tersoff`. At the fixed spacing 2.504 Å the local sheet energy is a sum over directed three-bond stars. With $r$ in Å, the contribution from a directed bond is $690\exp(-3.568r)-170b\exp(-2.199r)$ eV, with the angular bond order $b$ given in [gradient](cubic.py). The force calculation uses the same energy in an independent [real-space implementation](sheet.cpp). Neither the equilibrium lattice parameter nor the experimental Raman line was fitted.

For each center, write the bond displacements in the orientation of a boron center, reversing all three vectors at nitrogen. Compute a 9 × 9 Hessian by complex-step differentiation of the analytic gradient. Differentiate the Hessian by central differences at ±0.0001 Å and average all six index orders to obtain the cubic tensor. Halving the step is an independent test. A displacement of every atom by the same vector vanishes from each bond. Reflection in the sheet forbids odd numbers of vertical indices. The tests check both facts. The reconstructed unweighted Γ in-plane stiffness agrees with the independently displaced LAMMPS matrix to within 0.00016 eV Å⁻² per entry.

The [Bloch oracle](BLOCH-ORACLE.md) also tests a complex nonzero wavevector against Cartesian displacements of a repeated cell. This catches a phase error that eigenvalues alone could miss. An analytic two-partner test checks the pair counting and the zero-temperature limit.

## Width convention

For each 4 × 4 isotope supercell there are 32 atoms, hence 64 in-plane and 32 out-of-plane branches. Evaluate the optically weighted in-plane Γ modes against all partner branches at $q$ and $-q$. For a given pair the vertical parities must agree. The charge proxy projects on two uniform fields with unit opposite charges on B and N. An overall charge factor cancels in the normalized spectrum. Discard modes of weight below $10^{-8}$ after checking the omitted total and the absence of exact degeneracy with a retained parent. The largest discarded weight sum is below $1.2\times10^{-8}$.

The partner eigenvectors use a positive Bloch phase for a neighbor shifted by a supercell and mass weighting in u. Multiply each normalized vector by $\sqrt{\hbar/(2m_u\omega)}$ in Å before taking bond differences, using angular frequency in rad s⁻¹ and $m_u$ in kg. Contract three such displacement fields against the third derivative, summing over the 32 centers. Call the resulting energy $V_{abc}$. Its normalization is per supercell before the wavevector average. For a wavenumber $\nu$ in cm⁻¹ put $e_0=hc$ in eV cm and $n(\nu)=[\exp(e_0\nu/k_BT)-1]^{-1}$.

The following golden-rule estimate uses **full** width at half maximum in cm⁻¹ and a sum over ordered partners. The first term includes the factor of one half for interchanging two daughter modes.

$$
\Gamma_a=\frac{2\pi}{N_q e_0^2}\sum_{qbc}|V_{abc}|^2
\left[
\tfrac12(1+n_b+n_c)\,\delta_\sigma(\nu_a-\nu_b-\nu_c)
+(n_b-n_c)\,\delta_\sigma(\nu_a+\nu_b-\nu_c)
\right].
$$

The factor $2\pi$ follows by multiplying a population rate in s⁻¹ by $\hbar$ and dividing by $e_0$. The other $1/e_0$ converts the energy delta. The two processes are decay and combination. This is the diagonal, on-shell approximation for weak cubic interactions. See [Togo, Chaput and Tanaka](https://doi.org/10.1103/PhysRevB.91.094306) for the relation of linewidth to phonon lifetime.

We use 300 K, midpoint meshes of the **supercell** Brillouin zone, and time reversal to sum half the mesh with weight two. No exact acoustic zero enters a denominator. Gaussian $\delta_\sigma$ has standard deviation 6, 12 or 24 cm⁻¹. These are numerical integration parameters. For the simulated measurement give each stick a Lorentzian half width $\Gamma_a/2$ and convolve with a Gaussian **FWHM** of 2 cm⁻¹. Compare unit-area profiles over 0–2300 cm⁻¹ using a 0.1 cm⁻¹ step. The PBE study uses a different window. Ratios below compare like with like within this test.

## Resolution and convergence

Entries are half the integrated absolute difference in percent. Each pair of numbers gives A (507/2034) and B (5100/37230). With only the Gaussian instrument term the values are **7.174 / 7.625**.

| Partner mesh | σ = 6 | σ = 12 | σ = 24 |
|---|---:|---:|---:|
| [4 × 4](third/cube4.json) | 4.334 / 4.588 | 4.216 / 4.591 | 4.146 / 4.682 |
| [8 × 8](third/cube8.json) | 4.220 / 4.705 | 4.177 / 4.650 | 3.963 / 4.477 |
| [16 × 16](third/cube16.json) | 4.147 / 4.581 | 4.067 / 4.553 | 3.911 / 4.431 |
| [24 × 24](third/cube24.json) | 4.121 / 4.606 | 4.043 / 4.540 | 3.914 / 4.431 |

At σ = 12 the last mesh change moves either contrast by less than 0.025 percentage points. The 24 × 24 intensity-weighted widths are 0.950–0.999 cm⁻¹. Varying σ at this mesh extends the range to 0.873–1.143. These mode-specific widths retain integration uncertainty. They are smaller than the [ab initio TO estimate for pristine hBN](REFERENCES.md), and apply to a different set of modes. In this calculation the two-vertical-partner channel contributes roughly 1–1.4% of the intensity-weighted width. This is a statement about the optical parents alone. Flexural contributions to heat transport have different weights.

The closest spacings are smaller than some computed widths. On the last mesh, 1.8–6.2% of the retained intensity has a neighbor closer than half the sum of their widths. In such clusters the treatment neglects off-diagonal self-energy and mixing. It also omits frequency renormalization, thermal expansion, quartic scattering, substrate interactions and domain boundaries. The empirical potential overpredicts the absolute optical line by hundreds of cm⁻¹. A change in phase space under better electronic forces could change the rates substantially. The independent nonlinear heat calculations use the full fixed-neighbor energy surface and classical populations, without using these optical rates as transport lifetimes.
