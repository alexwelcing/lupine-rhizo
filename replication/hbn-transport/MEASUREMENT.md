# Could we measure a gain this small?

[Experimental benchmarks](REFERENCES.md) · [Numerical check](resolution.py) · [All values](resolution.json) · [Original transient reconstruction](../hbn/yuan/THERMAL.md)

**The instruments in the two reference papers have not established a gain due to lateral order.** Their comparisons change enrichment. The simulated fractional differences tell us which precision range to investigate, without predicting a device effect. There is a distinct obstacle even before thermal metrology. Stacking [isotopically enriched slabs](https://doi.org/10.1038/s41467-023-40449-w) is an experimental precedent for changing the sequence through the thickness. It does not establish the ability to place individual isotopes in registered lateral patterns with a roughly 1 nm repeat.

## A concrete ambiguity in a thermal readout

We returned to the black experimental transient in Yuan et al. Fig. 2b. The three-layer reconstruction uses 271 points after 25 ns. Fitting the radial conductivity, cross-plane conductivity and interface resistance gives a baseline radial value 564.17 W m⁻¹ K⁻¹ and a dimensionless root mean square (RMS) residual of 0.002240. From that fit, increase only the radial conductivity, generate a new normalized transient, then ask how closely changing only pump radius can imitate it. This is a synthetic injection into a **bulk, enriched crystal** model. All other parameters remain fixed.

| Imposed gain | RMS change | Relative to fit residual | Best radius change | RMS remaining |
|---:|---:|---:|---:|---:|
| 1% | 0.000153 | 6.8% | −0.472% | 3.02% |
| 1.5% | 0.000229 | 10.2% | −0.705% | 3.02% |
| 2% | 0.000304 | 13.6% | −0.937% | 3.02% |
| 3% | 0.000454 | 20.3% | −1.395% | 3.02% |
| 5% | 0.000750 | 33.5% | −2.293% | 3.02% |

The radial term in the hBN layer's transformed heat equation is $k_r\beta^2=8xk_r/w^2$, for Gaussian radius $w$ and quadrature variable $x$. Holding that term fixed explains the near degeneracy. A gain $g$ yields the same term as reducing the spot to $w/\sqrt{1+g}$. Heat spreading in the metal layers weakly breaks this equivalence. In the 1.5% example the fitted radius displacement is only 0.289 µm at a nominal 41 µm.

The last column is the leftover profile difference divided by its value before adjusting the spot. It is **not** a probability of detection. The residual includes digitization and model error. Times share a normalization and are correlated. A shared optical calibration can largely cancel in paired comparisons. Differential spot errors can mimic the entire target. Repeated measurements with an uncalibrated common fractional spot error retain this ambiguity even if several nominal radii are used.

## A discriminating experiment

1. **Demonstrate the material first.** Independently qualify the isotope fraction, the actual two-dimensional mass correlations and the distribution of registered domain sizes. Demonstrate sensitivity to the four-site occupancy difference on blinded standards before assigning A or B. A global isotope assay and a single Raman center cannot identify the patterns. If the achievable geometry is a multilayer stack or broad lateral stripes, compute and report that geometry separately.
2. **Keep three controls.** Block samples by growth lot, layer count and fabrication process. Compare registered regions to a globally random half-heavy sheet and an arbitrary periodic half-heavy sheet. Include a phase-disordered version of the same motif to test the role of alignment. An enriched benchmark tests the instrument. It cannot replace the equal-fraction control.
3. **Measure heat and distance separately.** Prefer a suspended differential bridge with independently calibrated heater power, thermometry and heat leaks. Measure interior temperatures and contact jumps. Randomize position and swap drive direction. Use several bridge lengths, a width series and decreasing drive. Test for curvature before fitting a slope in resistance versus length. If only a finite conductance is identifiable, report that quantity with dimensions, geometry and temperatures. A pump-probe implementation should measure the spot on each region independently and propagate shared calibration errors.
4. **Freeze the primary comparison after a blinded pilot.** Estimate within-pair scatter across independent growth and device blocks. Split calibration from evaluation. Prespecify the minimum practically important change, sample exclusion rules and a bias allowance. Compare the mean of the four registered designs to the random control. A separate targeted claim about these designs requires evidence against arbitrary periodic order. To claim a macroscopic conductivity improvement, require a positive lower limit above the practical threshold after differential bias and a validated length regime. A lower bound on finite conductance alone establishes a narrower result.

## Planning, conditional on measured precision

For a two-sided paired test at 5%, the [power calculation](resolution.py) uses independent, normally distributed percentage differences relative to a fixed external reference. At a between-block standard deviation of 5 percentage points, a true 3% effect needs **24 independent matched blocks** for 80% power against zero. A 1.5% effect needs **90**. At 10 percentage points the counts rise to 90 and 351. These are hypothetical design calculations. They omit loss of devices, multiplicity and systematic bias. Multiple pixels on one flake do not provide multiple growth replicates. Power for a nonzero practical threshold must use the smaller distance to that threshold.

## Before fabrication

Repeat the registered, shifted, arbitrary and random controls with ab initio calibrated force constants and a separately validated potential. Establish convergence in length, transverse wavevector sampling, domain scale, drive and time. Compare quantum transport including flexural and higher-order scattering with classical dynamics on the same geometry. Include periodic masses explicitly and scatter from deviations about them. Adding a full random-isotope rate on top of each ordered model would change the question. These tests should precede an absolute conductivity prediction.
