# How large would an isotope-order effect have to be?

[Experimental reconstruction](../hbn/EXPERIMENT.md) · [Transport protocol](DESIGN.md)

**A conductivity gain attributable to order requires an ordered and a disordered sample at the same isotope fraction.** None of the studies below provides that comparison for these lateral 4 × 4 monolayer patterns. Two established results make this a credible question. Enrichment can raise thermal conductivity, and changing the arrangement of enriched slabs can modify infrared propagation. A single experiment connecting both observations is still needed.

## What an optical instrument would see

| Quantity | Primary source | Appropriate interpretation |
|---|---|---|
| Perfect monolayer, transverse optical phonon, 300 K | [Cassabois et al., Phys. Rev. X 12, 011057 (2022)](https://doi.org/10.1103/PhysRevX.12.011057), pp. 13–14 | The calculated anharmonic contribution is 0.25 meV, about **2.02 cm⁻¹**. It is one contribution for one mode. |
| Epitaxial monolayer on graphite, 300 K | [Same paper](https://harvest.aps.org/v2/journals/articles/10.1103/PhysRevX.12.011057/fulltext), Fig. 4, Eq. 8 and p. 11 | The fitted total mid-infrared linewidth Γ for sample ML1 is 2.6 meV, about **21.0 cm⁻¹**. The resonance amplitude uses Γ/2 in its denominator. The authors discuss domains and edge effects. |
| Bulk infrared reflection | [Giles et al., Nat. Mater. 17, 134–139 (2018)](https://doi.org/10.1038/nmat5047), [supplement Eq. S3 and Table S4](https://static-content.springer.com/esm/art%3A10.1038%2Fnmat5047/MediaObjects/41563_2018_BFnmat5047_MOESM1_ESM.pdf#page=6) | Ordinary in-plane oscillator damping Γ is **1.8, 2.1 and 7 cm⁻¹** at 98.7% ¹⁰B, 99.2% ¹¹B and natural abundance, respectively. In the weak-damping limit Γ approximates the Lorentzian width near the TO resonance. |
| Bulk Raman spectrum near equal fractions | [Giles et al., Table S2](https://static-content.springer.com/esm/art%3A10.1038%2Fnmat5047/MediaObjects/41563_2018_BFnmat5047_MOESM1_ESM.pdf#page=3) and [Yuan et al., Fig. 1](https://doi.org/10.1038/s42005-019-0145-5) | Both report **7.6 cm⁻¹** full width at half maximum at 49.1% and nominal 48% ¹¹B, respectively. A Raman width supplies a sensitivity scale. A separate infrared linewidth is needed for the proposed measurement. |

The conversion uses 1 meV ≈ 8.06554 cm⁻¹. Treat these widths as **alternative scenarios**. Adding a measured total width to its calculated constituents would double-count scattering. Adding an experimental disorder width to explicitly disordered spectra can also count the same mechanism twice. A linewidth applied equally to every stick cannot determine mode-dependent lifetimes or the measured reflectivity of a particular device.

The earlier 5.48 and 5.63 cm⁻¹ differences compare frequencies at one sorted rank in *different sheets*. Two resolved peaks within one specimen are not implied. A weak mode can be invisible even when narrow. Conversely, a well calibrated line center can be estimated to a fraction of its width. The relevant comparison is the entire measured line shape after accounting for intensity, substrate response, calibration, strain and noise. [Dai et al., Adv. Mater. 31, 1806603 (2019)](https://doi.org/10.1002/adma.201806603), [Figs. 3–4](https://escholarship.org/uc/item/7zr2c31w), reconciled their monolayer and bilayer polariton dispersions with a 3.5 cm⁻¹ TO shift. This gives a scale for thickness sensitivity.

**The closest fabrication precedent** is [Chen et al., Nat. Commun. 14, 4782 (2023)](https://doi.org/10.1038/s41467-023-40449-w). They imaged polariton dispersions of stacked ¹⁰BN and ¹¹BN slabs by near-field microscopy. Figures 2–3 compare different stacking sequences and Fig. 5 shows how thickness also changes the response. This establishes control along the layer normal. Site-resolved lateral ordering, period about 1 nm here, would need separate fabrication and verification. Isotope fraction alone cannot establish it.

## Why the thermal question needs a separate calculation

For a 50:50 boron mixture with masses 10.012937 and 11.009305 u, the dimensionless site mass variance is

$$
g_B=\sum_i f_i (1-m_i/\bar m_B)^2
=\left(\frac{m_{11}-m_{10}}{m_{11}+m_{10}}\right)^2
\simeq 0.00224637.
$$

This number is identical for every pattern and every disorder realization at the fixed composition. A model using only this variance on a common virtual crystal has no input that distinguishes the patterns. In an ideal ordered supercell the periodic masses belong in the dynamical matrix. Treat deviations from that pattern as disorder. Reapplying the full random-mixture scattering rate to that ordered crystal would erase the distinction under test.

* [Cuscó et al., Phys. Rev. Lett. 124, 167402 (2020)](https://doi.org/10.1103/PhysRevLett.124.167402) report peak Raman disorder broadening near 65% ¹¹B. They needed multiple scattering to reproduce the composition dependence. This cautions against using the variance curve as a linewidth model.
* [Cai et al., Phys. Rev. Lett. 125, 085902 (2020)](https://doi.org/10.1103/PhysRevLett.125.085902), Fig. 3 and [supplement §1](https://link.aps.org/supplemental/10.1103/PhysRevLett.125.085902), associate much of the enrichment effect with out-of-plane optical and in-plane acoustic scattering. They use second- and third-order force constants, relaxation-time transport, isotope and boundary scattering, and 3.335 Å effective thickness. A Γ-point in-plane optical observable omits these transport channels.
* [Guo et al., Appl. Phys. Lett. 124, 163906 (2024)](https://doi.org/10.1063/5.0210935) report opposing effects of four-phonon scattering and phonon renormalization in **bulk** hBN. A quantitative monolayer calculation needs a check of both contributions, flexural modes, wavevector sampling and sample length. Classical nonlinear dynamics tests the chosen potential at finite temperature. Quantum populations and the material’s scattering rates require independent validation.

## Conductivity benchmarks and their uncertainty

All conductivities below are in-plane, in W m⁻¹ K⁻¹. Geometry, enrichment, contacts and metrology differ.

| System | Reported result | Limitation for the order test |
|---|---|---|
| Bulk, nominal room temperature, [Yuan et al.](../hbn/yuan/) | 585 ± 80 for 1% ¹¹B and 330 ± 42 for 48% ¹¹B | Nominal enrichment contrast +77%. Authors varied parameters individually in a transient fit. The quoted bars cannot be treated as independent replicate standard deviations. |
| Suspended monolayer, [Cai et al.](../hbn/cai/) | 958 ± 355 for ¹⁰B-rich and 1009 ± 313 for ¹¹B-rich | Large shared absorption uncertainty. The figure-based audit recovered the calibration and left the absolute means unresolved. |
| Suspended 11-layer sheets at 303 K, [Mercado et al., ACS Appl. Nano Mater. 3 (2020)](https://doi.org/10.1021/acsanm.0c02647), [Fig. 3a](https://research-information.bris.ac.uk/ws/files/256086753/Isotopically_enhanced_hBN.pdf) | 630 (+90/−65) at 99% ¹⁰B and 405 (+87/−65) at 22% ¹⁰B | [Supplement §10, Fig. S14](https://doi.org/10.1021/acsanm.0c02647.s001) attributes those bounds to absorption alone. The authors estimate the effect of ±1 K sample temperature uncertainty at roughly 5% separately. |
| Suspended WSe₂/¹⁰BN bridge, [Brochard-Richard et al., Nat. Commun. 17, 3352 (2026)](https://doi.org/10.1038/s41467-026-69907-x), Figs. 1, 3–4 | Six-point fit of 1650 (+550/−350) for HS1, with 126 nm hBN across a 9 µm gap | Spatially resolved temperature measurements constrain contact and support contributions. The authors find nonlinear profiles at lower temperatures. This device cannot set a universal monolayer value. |

For a short sheet, first report the measured heat current divided by the stated temperature drop, in W K⁻¹ per path. Conductivity inferred from reservoir temperatures includes boundary effects. To compare monolayer conventions, also report sheet conductance per square, the apparent conductivity times the chosen thickness. Test multiple lengths and record the internal temperature profile before drawing conclusions about diffusion.

## What a prospective measurement would require

1. Verify the isotope fraction and spatial correlations independently. Measure domain size, strain and thickness. Match substrate, boundaries, direction and contamination. Use a disordered control at the same enrichment and a separate enriched control for instrument validation.
2. Randomize device positions and blind the thermal fit. Calibrate absorption or electrical input and contact losses per device. Repeat across independent fabrication blocks. Multiple scans on one device only estimate readout repeatability.
3. Prespecify a minimum useful gain and the primary length and temperature. Fit the paired difference with shared calibration terms. To claim a gain above that threshold, require the lower interval endpoint to exceed it after allowing for residual differential bias. A null result with a wide interval leaves the question open.

**Illustrative precision budget.** In each independent block, let the paired difference be the mean across the four ordered motifs minus the matched disordered control. Express differences as percentages of a fixed reference determined separately. The table gives the minimum number of independent blocks for 80% power to reject zero in a two-sided paired t test at 5%, assuming normally distributed independent differences. The standard deviations are hypothetical. Use pilot measurements to replace them.

| Between-block SD of the difference | 2% mean gain | 5% mean gain | 10% mean gain |
|---|---:|---:|---:|
| 5% | 52 | 10 | 5 |
| 10% | 199 | 34 | 10 |
| 20% | 787 | 128 | 34 |

These figures cover one comparison at one length. Joint success across lengths or a gain above a positive margin needs separate planning. A persistent calibration bias does not shrink with additional blocks.

Recompute the table using SciPy's noncentral t distribution.

```python
import numpy as np
from scipy.stats import nct, t

n = np.arange(2, 1001)
c = t.ppf(0.975, n - 1)
for sd in (5, 10, 20):
    for gain in (2, 5, 10):
        delta = np.sqrt(n) * gain / sd
        power = nct.sf(c, n - 1, delta) + nct.cdf(-c, n - 1, delta)
        print(sd, gain, n[np.flatnonzero(power >= 0.80)[0]])
```
