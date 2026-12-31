# Can an optical measurement distinguish two imperfect isotope patterns?

[Design](DESIGN.md) · [Mathematical result](ATTENUATION.md) · [Calculation](spectral.py) · [Numerical results](spectral.json) · [Tests](test_spectral.py)

**Linewidth and the spatial distribution of errors both matter.** At an assumed 5% site mismatch and a mixed-isotope bulk Raman width scale, only pair B keeps more than 1% integrated spectral contrast. At the broader width measured in a graphite-supported monolayer, neither pair meets that criterion even with perfect ordering. This is a stress test of calculated electric-dipole weights. No one measured spectra on these particular masks. The 1% cutoff is an internal comparison threshold, with no claim that it is a detection limit.

## Inputs and scope

We retain the [original study’s](../../hbn/EXPERIMENT.md) in-plane PBE force constants, frequency ranks and effective charges. A compares 507 with 2034 at rank 53. B compares 5100 with 37230 at rank 46. Each reference has eight ¹¹B sites among sixteen. We average the printed force matrix over the six species-preserving point operations to remove numerical drift before reusing symmetry-related spectra. The largest change in the perfect pairs’ internal frequencies is under 0.000007 cm⁻¹ at 64 Ry. All 12,870 half-heavy patterns enter the calculation via their 157 symmetry classes with exact multiplicities.

We model an incoherent average of large domains, **each with one periodically repeated 4 × 4 decoration**. This does not capture scattering between domains, finite coherence, strain variation, domain boundaries or the modes of a genuinely aperiodic macroscopic sample. A draw means one periodic domain. The bright mode at a given rank may change identity as masses vary.

## The effect of placement errors

In the primary model the probability of a particular cell after $k$ heavy–light exchanges is proportional to $z^k$. Choose $z$ to match an expected fraction $p=E[k]/8$ of all B sites mislabeled. This maximum-entropy distribution fixes exactly eight heavy sites and treats equal-distance alternatives uniformly. At 50% mismatch it yields the uniform distribution on all half-heavy cells. These hypothetical rates are not estimates of a growth process.

The table uses 64 Ry and the nominal Voigt profile with Lorentzian FWHM 7.6 and Gaussian FWHM 2 cm⁻¹. Each pair of entries gives A then B. The signed gap is the difference of the ensemble-mean rank values oriented so the clean gap is positive. The next column is the probability that two independent draws retain more than 2 cm⁻¹ in that direction. The last column refers to the separate VIF mirror endpoints.

| Mean mismatch | Mean gap (cm⁻¹) | Probability above 2 | Spectral contrast | Both mirror decisions retained |
|---:|---:|---:|---:|---:|
| 0 | 5.48 / 5.63 | 100 / 100% | 1.333 / 1.786% | 100% |
| 1% | 5.11 / 5.20 | 95.0 / 94.8% | 1.245 / 1.664% | 84.9% |
| 5% | 3.71 / 3.60 | 75.9 / 74.2% | 0.916 / 1.213% | 40.4% |
| 10% | 2.29 / 2.04 | 55.3 / 51.3% | 0.580 / 0.755% | 12.8% |
| 20% | 0.65 / 0.45 | 30.4 / 24.7% | 0.179 / 0.227% | 0.65% |
| 50% | 0 / 0 | 19.0 / 16.8% | 0 / 0% | <0.01% |

The fully random control shows why seeing an isolated rank difference cannot identify ordering. At 5% mismatch, repeating the spectral test at 46 Ry gives 0.917 / 1.212%. Expanding to 2.514 Å at 46 Ry yields 1.223 / 1.353%. Even the direction of the 1% decision for A depends on the assumed geometry.

**Mirror validity.** For endpoints 17767 and 19909, compare site masses under the same registered mirror before using block spectra. Only 150 of 12,870 masks preserve this operation. Among those, check the original even and odd counts at 1325 cm⁻¹ with clearance above 0.05 cm⁻¹. The last column requires both independently drawn endpoints to satisfy their own original conditions. Breaking the mirror removes the argument that forces contacts. Whether a coincidence still occurs requires a coupled calculation.

**Equal error rates can give different outcomes.** At exactly one expected exchange per cell (12.5% mismatch), nominal contrasts are 0.447 / 0.576% under the maximum-entropy model, 0.240 / 0.284% if every cell has exactly one uniform exchange, and 0.541 / 0.449% when that exchange is restricted to unlike nearest neighbors on the triangular B lattice. Mixing 75% clean domains with 25% uniformly random ones gives 1.000 / 1.339%, with A too near the numerical cutoff to interpret. With one compulsory exchange in each endpoint, the probability of retaining both fixed mirrors is zero.

As a further stress test we independently flip each site, preserving the half-heavy composition only in expectation. We enumerate all 65,536 masks via 845 orbits and weight spectra by their integrated oscillator strength before normalizing the ensemble. At 5% the contrasts are 0.830 / 1.110%, and at 10% they are 0.498 / 0.665%.

The [attenuation derivation](ATTENUATION.md) shows why a fourth-order statistic is fragile. In the primary disorder model any degree-four translation-invariant signal retains exactly 69.62% of its clean difference at 5% mismatch and 44.67% at 10%. This includes the four-site count and fourth spectral trace. The formula does not impose those multipliers on individual frequencies.

## Applying published width scales

Project each normalized mass-weighted eigenvector onto the two neutralized in-plane Born-charge fields. Sum squared projections, normalize to unit area and broaden every line with the same Voigt kernel. A Lorentz width describes a hypothetical homogeneous term and a Gaussian width represents an illustrative instrumental term. We use published *scales* as independent scenarios. Published total widths can include isotope disorder, substrate effects and instrumental broadening already. No second isotope-scattering rate is inferred by subtraction or addition. The spectra omit Raman tensors and the substrate dielectric response.

| Lorentz scale (cm⁻¹) | Motivation | Clean A / B | 5% mismatch A / B |
|---:|---|---:|---:|
| 2.02 | Calculated perfect-sheet anharmonic TO contribution at 300 K | 3.185 / 4.455% | 2.158 / 2.935% |
| 7 | Bulk natural hBN infrared damping | 1.427 / 1.923% | 0.980 / 1.303% |
| 7.6 | Near-half-heavy bulk Raman width | 1.333 / 1.786% | 0.916 / 1.213% |
| 9.4 | Natural bulk Raman width | 1.106 / 1.463% | 0.762 / 1.002% |
| 21 | Supported monolayer infrared fit at 300 K | 0.433 / 0.590% | 0.300 / 0.408% |

Every row includes 2 cm⁻¹ Gaussian FWHM. Using 21 cm⁻¹ Lorentz width alone yields 0.436 / 0.594% for clean arrangements. Compare the earlier 8 cm⁻¹ pure Gaussian test, which yields 2.232 / 2.833%. The line shape matters.

* [Cassabois et al., Phys. Rev. X 12, 011057 (2022)](https://doi.org/10.1103/PhysRevX.12.011057), Fig. 4, Eq. 8 and pp. 11, 13. The fitted monolayer phononic resonance on graphite has Γ = 2.6 meV. A separate ideal-monolayer calculation gives a TO anharmonic term of 0.25 meV. Convert using 8.06554 cm⁻¹ per meV. These distinct situations motivate the two endpoints.
* [Giles et al., Nat. Mater. 17, 134–139 (2018)](https://doi.org/10.1038/nmat5047), [supplemental Tables S2 and S4](https://static-content.springer.com/esm/art%3A10.1038%2Fnmat5047/MediaObjects/41563_2018_BFnmat5047_MOESM1_ESM.pdf#page=6). The ordinary dielectric fit gives Γ = 7, 2.1 and 1.8 cm⁻¹ for natural, ¹¹B-rich and ¹⁰B-rich crystals, respectively. Γ approximates Lorentzian FWHM near the weakly damped transverse resonance.
* [Yuan et al.](../../hbn/yuan/) give 7.6 cm⁻¹ for the 48% sample. [Cai et al.](../../hbn/cai/) give 9.4 cm⁻¹ for natural bulk. Both are Raman widths. They do not fix the electric-dipole linewidth of a patterned monolayer.

These cases test the sensitivity of harmonic contrasts to plausible broadening. They do not calculate a mode-resolved anharmonic self-energy or an acoustic phonon lifetime. All supplemental infrared benchmarks, the independent-flip check, the 3.5 cm⁻¹ calibration challenge and the attenuation analysis were added after the initial [design](DESIGN.md).

## A detection challenge

A hypothetical detector sees intensity samples every 1 cm⁻¹ from 1200 to 1500 cm⁻¹. Give it the two correct ensemble templates and equal class priors. Remove constant and linear baseline, amplitude and the first-order shift and Lorentz-width directions of the mean template from the difference. This leaves a matched filter of unit norm. For the remaining difference norm $d$, independent additive Gaussian read noise of standard deviation $s$ gives accuracy $\Phi(d/(2s))$ on deterministic mean profiles. For one random periodic specimen, average the conditional Gaussian decision probabilities over the exact class weights. The detector knows the mechanism and error rate. Real measurement covariance, calibration and model errors could change these values.

At 5% site mismatch, the nominal model with white noise at 0.5% of the mean peak gives **83.7 / 83.6%** accuracy on one draw. Perfect knowledge of the output symmetry orbit would allow at most **90.0 / 86.9%**, from $(1+\operatorname{TV}(P,Q))/2$ on the two orbit distributions. This ceiling applies to a single orbit-invariant observation. For comparison, the two deterministic ensemble means give >99.9% accuracy under these assumptions. Those means require many independently sampled domains and negligible boundary effects. The saved Cantelli bound gives conservative sufficient domain counts when its variance budget is positive. A null value means the bound is inconclusive.

At 21 cm⁻¹ Lorentz width with the same noise and 5% mismatch, the simulated accuracy is **83.3 / 82.8%** for a single domain and **99.2 / 99.96%** in the deterministic ensemble limit. A common uncorrected +3.5 cm⁻¹ shift applied to the fixed filters drops the latter to **50.0 / 52.9%**. This is a stress magnitude comparable with an observed layer-dependent TO shift ([Dai et al.](https://doi.org/10.1002/adma.201806603)). Calibration and model transfer are major risks. The numerical 1% contrast criterion has no one-to-one relation to these synthetic classifications.

## Replay and numerical checks

Run here with the [original pinned numerical environment](../../hbn/requirements.txt). By default the code reads the sibling study under `../../hbn`. Set `RHIZO_HBN` to its location if needed.

```sh
python -B -m unittest -q test_spectral
python -B spectral.py --check
```

Run without `--check` to write the complete JSON result to standard output. The script reads the original force records and does not run new electronic calculations. The reported spectral contrast is half the integrated absolute difference between ensemble spectra over 0–2000 cm⁻¹, without renormalizing the truncated Lorentz tails. This finite-window measure excludes under 0.8% area per profile in the tested 64 Ry cases. We deposit sticks linearly onto a 0.1 cm⁻¹ grid, apply nonperiodic FFT convolution, and repeat the fixed-composition contrast at half the spacing. The maximum change is below 0.002 percentage points. The detector uses direct Voigt evaluation. The original Gaussian results, mirror guard, noise-free upper bound, motif identity, small-cell polynomial checks and random limits are covered by the tests.
