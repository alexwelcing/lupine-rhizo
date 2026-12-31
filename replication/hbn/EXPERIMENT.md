# From published measurements to a falsifiable sheet calculation

[Study overview](README.md) · [Reconstruction of Cai et al.](cai/) · [Reconstruction of Yuan et al.](yuan/) · [Force records and replay](REPLAY.md)

## The experimental constraints

**Cai et al.** [Phys. Rev. Lett. 125, 085902 (2020)](https://doi.org/10.1103/PhysRevLett.125.085902). Fits to the hot-plate markers give −0.02226 and −0.02190 cm⁻¹ K⁻¹ for the two enriched sheets. Numerical radial heat averaging gives a beam correction of 0.96746 compared with 0.97. The supplementary absorbance plot gives 0.321 ± 0.130%. The five visible monolayer markers for each isotope average to 896 and 974 W m⁻¹ K⁻¹. The reported results are 958 ± 355 and 1009 ± 313. The averaging rule and full sample records are unavailable. Direct inversion of the supplementary power spectra is unstable to subpixel changes. This leaves both absolute values unresolved.

**Yuan et al.** [Communications Physics 2, 43 (2019)](https://doi.org/10.1038/s42005-019-0145-5). Refit centers are 1392.95, 1378.79, 1366.82 and 1357.23 cm⁻¹. They round to the published values. The reconstructed widths exceed those reported by 0.86–1.11 cm⁻¹. The [three-layer inverse calculation](yuan/THERMAL.md) fits the black experimental decay for the ¹⁰B-rich sample. It gives in-plane and cross-plane conductivities of 564.17 and 3.869 W m⁻¹ K⁻¹, and an effective boundary resistance of 22.29 m² K GW⁻¹. The reported values are 585 ± 80, 3.5 ± 0.8 and 33 ± 17 respectively. These comparisons depend on assumed timing and layer properties. The independent numerical route using the deposited version of the same decay gives 564.27 in plane. The archive’s room-temperature row uses 298 K and ±85. The article uses nominal 300 K and ±80.

The thermal model has a useful exact control. Scaling volumetric heat capacity and radial conductivity by the same factor while dividing thickness and normal conductivity by that factor preserves the layer transfer matrix. Independent measurements of thickness and heat capacity matter. These are reanalyses of published measurements. No new specimens were grown.

## Independent electronic checks

At fixed geometry and ground-state harmonic order, isotope mass enters the generalized eigenproblem and leaves the electronic stiffness unchanged. The experimental series use a virtual crystal for boron mass, $m_B=(1-f)m_{10}+fm_{11}$ at ¹¹B fraction $f$. The patterned sheets below use **site-specific masses** of 10.012937 and 11.009305 u. N has mass 14.006700 u. All predictions in this table are unscaled. A separate reference-anchored mass baseline is in [raman.json](raman.json).

| Reference | ¹¹B fractions (%) | Observed centers (cm⁻¹) | Calculated centers (cm⁻¹) | Mean absolute error |
|---|---|---|---|---:|
| Yuan, bulk | 1, 48, 78, 99 | 1393, 1379, 1367, 1357 | 1397.40, 1379.08, 1368.10, 1360.72 | 2.33 |
| Cai, bulk | 0.8, 80.1, 99.9 | 1392, 1366.9, 1358 | 1397.49, 1367.35, 1360.41 | 2.78 |
| Cai, suspended monolayer, Fig. 2a | same | ≈1393.6, 1367.6, 1358.0 | 1396.39, 1366.32, 1359.40 | 1.81 |

Bulk uses [finite displacements](qe/probes.py) at fixed AA′ stacking with $a=2.504$ Å and $c=6.66$ Å. Apply opposite signed 0.005 Å displacements in the two layers, separately to B and N, at a 12 × 12 × 6 electronic mesh. The x force is odd under the reflecting operation, allowing a one-sided calculation for that component. Construct the projected 2 × 2 matrix and symmetrize the small finite-step mismatch. The predicted enriched-endpoint shift for Yuan is 36.69 cm⁻¹ against 36. The measured natural reference gives the simple anchored model an advantage by construction. It attains 1.73 cm⁻¹ mean absolute error on Yuan, so these points alone offer no case for superior accuracy.

The suspended-sheet table row uses the 64 Ry density-functional perturbation calculation. The graph carries roughly 1–2 cm⁻¹ reading sensitivity. The enriched shift is 37.00 cm⁻¹ against about 35.59. Independent 46 Ry finite displacements on the sheet at 12 × 12 × 1 give mean absolute error 3.38. Halving the displacement changes the natural line by 0.02 cm⁻¹ and extending the slab repeat from 15 to 20 Å changes it by 0.007. Raising the wavefunction cutoff from 46 to 56 Ry changes it by 6.44. The electronic parameters warrant further convergence work. Empirical Tersoff and ExTeP give sheet errors of 286 and 324 cm⁻¹ here. Their role is to challenge the algorithm.

## Ordered sheets and an optical test

The PBE sheet has a 15 Å vertical repeat. [Four irreducible q points](qe/pbe/) generate 16 unweighted blocks on the commensurate 4 × 4 mesh. [dispersion.py](dispersion.py) checks Hermiticity, vanishing coupling to out-of-plane motion, the correct sign of Fourier synthesis by crystal covariance, and equality of the reconstructed stiffness spectrum with the union of wavevector blocks. Restore two acoustic translations by orthogonal projection and remove numerical mirror drift before applying isotope masses. The 64 in-plane coordinates retain both translations. We have no claim about flexural stability, a relaxed substrate, three-dimensional dielectric screening or a finite-temperature self-energy.

For uniform 10.81 u boron the uncorrected Γ translations appear at +48.35 cm⁻¹ for 46 Ry and at imaginary magnitude 10.63 for 64 Ry. These are numerical violations of translational invariance. We therefore checked a second prescription that corrects each onsite force block by its row sum. In [sensitivity.json](sensitivity.json) the 64 Ry contrasts become 5.472 and 5.585 cm⁻¹. Numerical covariance errors for alternative point-group representatives of the two pairs are below 0.000011 cm⁻¹ for internal ranks at 64 Ry.

Each row below compares **two different sheets at one rank**. A is 507 versus 2034 at rank 53. B is 5100 versus 37230 at rank 46. Widths refer to Gaussian full width at half maximum. Values of TV are percentages.

| PBE run | $a$ (Å) | Natural Γ | A difference | B difference | A TV, 4 / 8 | B TV, 4 / 8 |
|---|---:|---:|---:|---:|---:|---:|
| 4 × 4 k, 46 Ry | 2.504 | 1381.02 | 5.46 | 5.39 | 2.04 / 1.25 | 3.38 / 1.87 |
| 8 × 8 k, 46 Ry | 2.504 | 1368.22 | 5.52 | 5.71 | 3.51 / 2.23 | 5.10 / 2.83 |
| 8 × 8 k, 64 Ry | 2.504 | 1366.32 | 5.48 | 5.63 | 3.50 / 2.23 | 5.13 / 2.83 |
| 8 × 8 k, 46 Ry | 2.514 | 1345.84 | 5.05 | 3.91 | 4.36 / 3.03 | 5.83 / 3.11 |

[The optical proxy](response.py) uses repeated Γ in-plane Born charges, made neutral by taking half the difference of B and N (±2.7081 e at 64 Ry). Square the mass-weighted projection on each eigenmode, sum over the two field axes, normalize to unit area, then broaden. TV is half the integrated absolute difference. The two selected modes carry only about 0.8–1.2% of total weight each at 64 Ry. The TV values use **all modes**. This is an electric-dipole proxy for ideal periodic structures. It does not simulate Raman intensities, instrument noise, experimental detectability or thermal conductivity.

## A threshold that moves with strain

The [predefined dilation](STRAIN.md) changes the lattice spacing by +0.399%. The mirror pair 17767 → 19909 at fixed 1325 cm⁻¹ gives (25,26) → (24,27). **The original signed decision fails**. The previously specified scale factor, the natural Γ ratio 1345.84/1368.22 evaluated at full precision, gives 1303.323 cm⁻¹. At that threshold (22,24) → (23,23) returns. The [integer calculation](strain.json) verifies the counts at 1303.273 and 1303.373. The even-23 minus odd-24 difference changes from +9.28 to −4.32 cm⁻¹ across the strained endpoints. This ordering test survives without any frequency calibration.

In a post hoc check, the alternative onsite prescription gives an admissible threshold interval of (1300.46,1304.54) cm⁻¹. Its own scaled value 1303.02 lies inside. Combining both sum-rule choices across the three dense-mesh runs, the common admissible range for $q/\nu_{\rm natural}$ is approximately (0.96778,0.97015). The baseline ratio is 0.96841. The coarse mesh interval is disjoint. Normalization helps for this strain test and fails as a general correction for electronic undersampling.

## What could falsify the interpretation?

Repeat both contrasts with an independently converged force model, a two-dimensional Coulomb treatment and relaxed lattice constants. Fix the ranks, optical weights and same two widths before inspection. Then compare ordered domains, controlled isotope-placement errors and random 50:50 material with matched strain. The mathematical descriptor failure is exact. The proposed optical contrast could disappear after linewidths, finite domain size, dielectric environment or manufacturing disorder enter. Inferring transport would further require anharmonic force constants, isotope and boundary scattering and a converged transport calculation for the appropriate geometry.
