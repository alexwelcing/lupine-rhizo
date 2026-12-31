# How much of the monolayer experiment can we recover?

**We recovered the Raman calibration and the beam correction from the published figures and equations. We could not recover the two absolute monolayer conductivities from the available spectra.** The limiting measurement is a small displacement of a broad Raman line. These are checks of internal consistency using published figures, equations and parameters.

Q. Cai et al., [*Outstanding Thermal Conductivity of Single Atomic Layer Isotope-Modified Boron Nitride*](https://doi.org/10.1103/PhysRevLett.125.085902), *Physical Review Letters* **125**, 085902 (2020), [corrected article](https://harvest.aps.org/v2/journals/articles/10.1103/PhysRevLett.125.085902/fulltext) and [Supporting Information](https://link.aps.org/supplemental/10.1103/PhysRevLett.125.085902). We used the corrected September 18 article. The reported correction concerns an affiliation. The [digitizer](digitize.py) pins both source files by SHA-256. This directory contains [numeric observations](observations.json), [replay code](replay.py), [results](results.json) and [tests](test_cai.py). Retained digits support replay. They do not reflect instrument precision.

## 1. Spectral reference

The authors used suspended sheets over 3.8 µm wells, a 488 nm laser and a calibration at 520.5 cm⁻¹ in silicon. SIMS gave 99.2% ¹⁰B and 99.9% ¹¹B in the enriched parent crystals. The natural comparator uses 19.9% ¹⁰B. The article explicitly gives **bulk** centers and widths on p. 3. We estimated the suspended-sheet values separately from Fig. 2(a).

| Material | Bulk as printed | Bulk from trace | 3 layers | 2 layers | 1 layer | Bulk FWHM printed / digitized |
|---|---:|---:|---:|---:|---:|---:|
| ¹⁰BN | 1392.0 | 1392.2 | 1392.8 | 1393.1 | 1393.6 | 5.9 / 6.0 |
| Natural BN | 1366.9 | 1366.2 | 1366.6 | 1366.4 | 1367.6 | 9.4 / 9.1 |
| ¹¹BN | 1358.0 | 1357.2 | 1357.2 | 1358.2 | 1358.0 | 5.6 / 5.7 |

All entries are wavenumbers in cm⁻¹. The x axis spans 1340 to 1410 over 530.5 pixels. We isolated red, black and blue line centers in each band, masked the bulk labels and fitted a common-center Gaussian–Lorentzian mixture with a flat baseline. The largest bulk center discrepancy is 0.83 cm⁻¹ and the largest width discrepancy is 0.33 cm⁻¹. The monolayer isotope separation is about 36 cm⁻¹. Differences around 1 cm⁻¹ between thicknesses are comparable to reconstruction sensitivity. Low contrast and overlap limit the thinner-sheet fits. No frequency rescaling was used. The graph-derived quantities cannot be counted as independent measurements alongside their printed summaries.

## 2. Recovering the optical calibration

* **Hot plate, Fig. 2(b).** We read the 13 colored symbols per isotope and fit wavenumber on nominal temperature from 293 to 413 K in 10 K steps. The slopes are −0.02226 and −0.02190 cm⁻¹ K⁻¹ for ¹⁰BN and ¹¹BN. Cai et al. give −0.0223 ± 0.0018 and −0.0220 ± 0.0022. Using the plotted ordinates directly gives −0.02224 and −0.02204. Marker centers close to the dashed lines are sensitive to their overlay. The linear regression residuals are about 0.09 cm⁻¹.
* **Spot radius, Fig. S5(d).** Gaussian fits to the dark derivative marks and the drawn colored fit give approximate 1/e radii of 0.305 and 0.331 µm. A single pixel spans 0.0475 µm. Both are compatible at graphic resolution with the reported 0.32 ± 0.01 µm. The pixel fits weight ink density.
* **Absorbance, Fig. S6(c).** Reading the center and half-height of the monolayer error bar gives 0.321 ± 0.130 percent. The text gives 0.32 ± 0.13 percent. These are the combined monolayer observations. The same absorption input affects both conductivity estimates.
* **Gaussian heating, SI section 7.** With the reported radius and a 1.9 µm heat sink radius, numerical integration gives a profile correction of 0.96746, consistent with the article’s 0.97. This is a calculation from dimensions. Two orders of integration agree. The coefficient becomes 1.20116 using the corresponding 1/e² radius, leaving its product with the logarithm unchanged.

Specifically, set $L=(R/r_0)^2$, $v=(r/r_0)^2$ and let $Q$ be the total absorbed Gaussian power. The dimensionless average temperature rise $A=2\pi\kappa t (T_m-T_a)/Q$ before air losses can be written

$$
A=\frac{1}{2(1-e^{-L})}\int_0^L\frac{(1-e^{-v})^2}{v}\,dv,
\qquad \alpha=\frac{A}{\log(R/r_0)}.
$$

The first factor $1-e^{-v}$ inside the square comes from heat generated inside a shell. The second comes from averaging the rise with the Raman probe intensity. The direct route uses the exponential integral from SI p. 8. This is a diffusive radial heat-flow check. It supplies no validation of the phonon scattering rates.

## 3. Where conductivity becomes underdetermined

We located each two-dimensional error-bar center from the red or blue horizontal and vertical strokes near a manually identified seed. In Fig. 2(c), 400–1800 W m⁻¹ K⁻¹ spans 528.5 pixels vertically. Figure S7 has about 148 pixels for the same range. Below, the chart mean weights the visible symbols equally. The paper’s means could involve different aggregation or measurements beyond those symbols.

| Layers | Isotope | Symbols | Arithmetic mean | Published | Mean minus published |
|---:|---|---:|---:|---:|---:|
| 1 | ¹⁰B | 5 | 896 | 958 ± 355 | −62 |
| 1 | ¹¹B | 5 | 974 | 1009 ± 313 | −35 |
| 2 | ¹⁰B | 4 | 880 | 880 ± 174 | 0 |
| 2 | ¹¹B | 4 | 920 | 930 ± 204 | −10 |
| 3 | ¹⁰B | 4 | 836 | 833 ± 209 | +3 |
| 3 | ¹¹B | 4 | 907 | 902 ± 193 | +5 |

Units are W m⁻¹ K⁻¹. Each monolayer mismatch is more than ten vertical pixels and smaller than the published uncertainty. This flags an unresolved averaging step. No inference about error by the authors or a significant ¹⁰B versus ¹¹B ordering follows.

**Can the power traces independently recover the reported means?** We fitted all 17 stacked traces per isotope in Fig. S4. Each x column contributes its 17 lines in vertical order. A pseudo-Voigt fit estimates each center. The linear slopes are approximately −0.123 and −0.0355 cm⁻¹ mW⁻¹. For a diagnostic only, assume constant conductivity, incident powers as labelled, 0.32% absorption, 1.8% heat loss, and the SI calculation thickness of 3.335 Å. Using $dT/dP=(d\omega/dP)/(d\omega/dT)$ in Eq. (1) then yields about 467 and 1595 W m⁻¹ K⁻¹. These unstable inversions fail to recover both absolute means. They are unsuitable as physical benchmarks. This slope calculation simplifies the authors’ pointwise analysis.

For a linear fit with centered power values $d_i$, the slope change caused by bounded center shifts $|e_i|\leq\epsilon$ is at most $\epsilon \sum_i |d_i|/\sum_i d_i^2$ in consistent units. Alternating the shift sign across the power mean attains this bound. In S4 a single horizontal pixel spans 0.177 cm⁻¹. Center perturbations of less than **0.63 and 0.25 pixels** respectively would suffice to attain the slopes implied by the reported mean conductivities under the simplified assumptions. These are deliberate perturbations, separate from the untouched data. This demonstrates sensitivity, without assigning an error distribution to the published spectra.

A full replication would require unrounded peak positions or spectra, sample-level ambient and power records, absorbed-power calibration, error propagation with shared uncertainties, and the averaging rule. The paper’s independent theoretical treatment also used third-order force constants and transport calculations. The supplied unit cells and VASP settings in SI sections 13–15 support reimplementation. The source package contains no raw force constants. A harmonic frequency match alone cannot recover heat transport.

## 4. Reproducibility

From this directory, with NumPy and SciPy installed, run the offline analysis.

```sh
python -B replay.py > ../cai-replay.json
cmp results.json ../cai-replay.json
python -B -m unittest -q test_cai
```

For an optional extraction from the original publisher files, use a fresh working directory. APS offers the article package through its [Harvest API](https://harvest.aps.org/docs/harvest-api). Availability can depend on access and publisher policy. No paper images are distributed here.

```sh
here=$(pwd)
work=$(mktemp -d)
cd "$work"
curl -fsSL -H 'Accept: application/zip' \
  'https://harvest.aps.org/v2/journals/articles/10.1103/PhysRevLett.125.085902' -o article.zip
unzip -p article.zip '*/online.pdf' > main.pdf
unzip -p article.zip '*/Supporting_Information.pdf' > supplement.pdf
python -B "$here/digitize.py" main.pdf supplement.pdf > extracted.json
cmp "$here/observations.json" extracted.json
```

Digitization used Python 3.12, NumPy 2.3.5, SciPy 1.17.0, Pillow 13.0.0 and Poppler pdfimages 25.03.0. Different PDF versions, color management and nonlinear fitting libraries can change the last digits. The same offline results were recovered using NumPy 2.6.0 and SciPy 1.18.1. All numeric comparisons above describe reproduction at publication resolution. None is a new laboratory observation.
