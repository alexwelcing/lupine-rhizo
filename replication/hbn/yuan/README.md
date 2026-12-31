# Yuan et al. · Bulk hBN at four boron isotope compositions

[Paper](https://doi.org/10.1038/s42005-019-0145-5) · [Supplement](https://static-content.springer.com/esm/art%3A10.1038%2Fs42005-019-0145-5/MediaObjects/42005_2019_145_MOESM1_ESM.pdf) · [Bristol research archive](https://doi.org/10.5523/bris.16v9rfpzb3pl221yzel7x5u5ce) · [Report](report.json) · [Thermal model](THERMAL.md)

**We recovered all four room-temperature Raman centers at the precision stated in the paper.** The linewidths proved harder. The curves as plotted gave broader peaks than the reported values. In a separate calculation, we reconstructed a transient heat model and fit the one published experimental time trace. Our in-plane conductivity is 564 W m⁻¹ K⁻¹ for the ¹⁰B-rich sample, 3.6% below the reported 585. The inferred cross-plane conductivity and interface resistance are especially sensitive to the timing of the laser pulse.

This is a computational reanalysis of published observations. The four compositions below are the authors’ estimates for crystals grown from specified powder mixtures. The flakes were 15 ± 2 µm thick. Comparing a bulk measurement to an atomically thin calculation requires a separate thickness and sample-environment check.

## Raman spectroscopy

The text on page 2 gives the peak centers and linewidths. [digitize.py](digitize.py) reads the embedded plot from Fig. 1a on page 3. [replay.py](replay.py) independently locates the maximum on each colored curve and fits a Lorentzian with a constant background over ±10 cm⁻¹ about that maximum. We include a direct half-height span as a second width check. All spectral values are in cm⁻¹.

| Nominal ¹¹B | Center in paper | Refit center | Width in paper | Refit width | Span above 0.5 |
|---:|---:|---:|---:|---:|---:|
| 1% | 1393 | 1392.95 | 2.9 | 4.01 | 3.91 |
| 48% | 1379 | 1378.79 | 7.6 | 8.46 | 7.95 |
| 78% | 1367 | 1366.82 | 7.9 | 8.80 | 8.54 |
| 99% | 1357 | 1357.23 | 3.1 | 3.96 | 3.79 |

The median colored pixel in each column defines the trace centerline. The four horizontal calibration marks at 1340, 1360, 1380 and 1400 cm⁻¹ lie at columns 2, 170.5, 339 and 508 on the 595 × 440 image. One pixel represents about 0.12 cm⁻¹. The vertical scale uses rows 410 and 129 for zero and unit intensity. Color overlap, finite line thickness and straight line segments joining sparse measurements limit the extraction. The original unprocessed spectra and instrument response are absent from the distributed figure. The fitted centers change by at most 0.028 cm⁻¹ across ±8, ±10 and ±12 windows. That small change measures window sensitivity only. Decimal places aid auditing and imply no extra experimental precision. The peak broadening in mixed samples survives both width checks. Exact linewidth recovery remains unresolved.

## Thermal conductivity

The [transcribed values](paper.csv) follow the Results on pages 4–5. The table separates facts quoted from the paper from derived ratios. Both conductivities are in W m⁻¹ K⁻¹. The rightmost column divides the two central values in each row.

| Nominal ¹¹B | In-plane $k_r$ | Cross-plane $k_z$ | $k_r/k_z$ |
|---:|---:|---:|---:|
| 1% | 585 ± 80 | 3.5 ± 0.8 | 167.1 |
| 48% | 330 ± 42 | 2.3 ± 0.5 | 143.5 |
| 78% | 408 ± 60 | 3.3 ± 0.8 | 123.6 |
| 99% | 550 ± 75 | 4.5 ± 1.4 | 122.2 |

Dividing 585 by 330 yields **77.27% higher in-plane conductivity** for ¹⁰B-rich versus 48% ¹¹B material. Relative to 78% ¹¹B, the two isotope-enriched endpoints improve the quoted central values by 43.38% and 34.80%. These calculations recover the rounded comparisons in the paper. The reported error bars for the two enriched endpoints overlap by 120 W m⁻¹ K⁻¹. The difference between ¹⁰B-rich and 48% ¹¹B remains positive even at the supplied extreme bar limits. The four anisotropy ratios have broad overlapping ranges under a rectangular uncertainty model. Joint covariance is unavailable.

The Methods on page 6 describe varying one variable at a time until the least-squares objective changes by 5%. The authors describe the resulting bars as 95% confidence levels. We treat them as reported sensitivity intervals. Coverage would require a statistical model for the residuals, nuisance parameters and covariance. Our [independent fit and its limits](THERMAL.md) cover only the published ¹⁰B-rich transient. No thermal conductivity was predicted by the harmonic symmetry calculation.

## Checks against the original research deposit

We separately checked the authors’ [Bristol deposit](https://data.bris.ac.uk/data/dataset/16v9rfpzb3pl221yzel7x5u5ce). Its [licence](https://www.nationalarchives.gov.uk/doc/non-commercial-government-licence/version/2/) limits use to non-commercial purposes. This package includes no Bristol CSVs, presentation files or digitizations of those files. The optional [audit script](deposit.py) checks hashes and reads five separately supplied CSVs.

* The final measurement row in Fig. 3 corresponds to **298 K**, although the article describes room temperature as 300 K. The ¹⁰B-rich in-plane bar in the deposit is ±85, compared with ±80 in the article. We retain both records. The deposit also gives 408.4 in place of 408 and a cross-plane bar of 0.45 in place of 0.5 for the 48% sample.
* The anisotropy ratios recomputed from the two conductivity tables agree with all 36 measurement entries to within 0.000020 and all 44 simulation entries to within 0.000152. These are checks of deposited arithmetic. Reproducing the first-principles scattering calculation would require the force constants and another transport workflow.
* Each of the 272 vertices digitized from the black curve in Fig. 2b pairs with a different nearest deposited timestamp. Maximum mismatch is 4.13 ns, below half the 10 ns sampling step. The RMS signal difference is 0.000107. Applying the same heat solver to the deposited decay gives $k_r=564.27$, $k_z=3.89$ and effective resistance 22.09 m² K GW⁻¹. This checks the digitization against the same experiment.
* We define sustained radial dominance as the first sampled point after the last point where the magnitude of radial sensitivity fails to exceed both other magnitudes. In Fig. 2d’s deposited data this is about 704 ns. The article discusses a transition near 500 ns. The [independent model](THERMAL.md) gives about 822 ns. The qualitative transition is consistent. Its exact timing is sensitive to the criterion and forward model.

## Replay

From this directory with Python 3.12, NumPy 2.6.0 and SciPy 1.18.1, run

```sh
python -B replay.py
python -B -m unittest -q test_yuan
```

The first command produces the fields of [report.json](report.json). Optimization can vary slightly between builds. The second checks a closed-form thermal limit, parameter recovery on a manufactured case, the exact parameter symmetry, invalid data, the sensitivity criterion and the spectral discrepancy.

Optional fresh digitization requires PyMuPDF 1.26.6 and the public paper. Use a new output directory.

```sh
curl -fLsS https://www.nature.com/articles/s42005-019-0145-5.pdf -o ../yuan-article.pdf
python -B digitize.py ../yuan-article.pdf ../new-yuan-traces
diff -r traces ../new-yuan-traces
```

If authorized under the separate archive terms, place `Figure2b.csv`, `Figure2d.csv`, `Figure3a.csv`, `Figure3b.csv` and `Figure3c.csv` from the [authors’ download directory](https://data.bris.ac.uk/datasets/16v9rfpzb3pl221yzel7x5u5ce/) in a local folder outside this study. Run `python -B deposit.py ../bristol` with that folder as argument.

## Source credit

Chao Yuan et al., [*Modulating the thermal conductivity in hexagonal boron nitride via controlled boron isotope concentration*](https://doi.org/10.1038/s42005-019-0145-5), *Communications Physics* **2**, 43 (2019), © The Author(s) 2019, [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). [paper.csv](paper.csv) reorganizes numerical statements from the text. [traces](traces/) contains extracted coordinates and axis ticks from the open-access article’s Figs. 1a and 2b. These adaptations retain the source attribution and CC BY 4.0 licence. No endorsement by the original authors is implied.

The paper PDF has SHA-256 `7d442f77dacfc588863aec4b083f3a4ac07a0ab05fe14b1762cda63cf50353f7`. The supplement has SHA-256 `fdc4d643b894cf10cef7430190ca07451478e1abef512b7a6b83d8bfd22b574f`. The separate research archive is by Chao Yuan and James Pomeroy, University of Bristol (2019), [DOI 10.5523/bris.16v9rfpzb3pl221yzel7x5u5ce](https://doi.org/10.5523/bris.16v9rfpzb3pl221yzel7x5u5ce).
