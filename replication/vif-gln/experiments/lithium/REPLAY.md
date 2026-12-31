# Audit the lithium path decision

[Scientific result](README.md) · [Primary protocol](PROTOCOL.md) · [Secondary split](SENSITIVITY.md) · [Machine-readable report](report.json)

## Run without a network

Use Python 3.12 and [the shared NumPy and SciPy versions](../../requirements.txt). From this directory run

```sh
export OPENBLAS_NUM_THREADS=1 OMP_NUM_THREADS=1 MKL_NUM_THREADS=1
python -B verify.py
```

The program emits one JSON object. **`passed: true`** confirms the checks reproduced the record. **`advance: false`** reports the decision on the added descriptors. A changed digest, cohort, precomputed prediction, metric, ranking or control exits with an error. Keep files with LF line endings for byte checks.

[Verification](verify.py) reconstructs the schedule, refits the training models and recomputes the calibration ledger before reading the test outcomes. It checks both CSVs, the saved metrics and [post hoc diagnostics](diagnostics.py). [Controls](controls.py) require rejection of a mislabeled split, a reserved parent, a test outcome in fitting and a moving host. They also exercise the median fallback, a skew lattice, translations, wrapping and host permutation. An independent rectangular least-squares solve with appended penalty rows verifies both augmented-model fits within $10^{-8}$ eV.

## From the original archive

1. Download the [LiTraj archive](https://bs3u.obs.ru-moscow-1.hc.sbercloud.ru/litraj/nebDFT2k.zip). Set `LITRAJ_ARCHIVE` to the file.
2. Obtain [Rhizo's pinned candidate locks](https://github.com/alexwelcing/lupine-rhizo/tree/253a461e39fb82b5a3191298799ef0fd2ddc25b2/data/candidates). Set `LOCKS` to that folder. [The extractor](extract.py) checks the SHA-256 of the archive and each of the three files before reading any trajectory.
3. Add `ase==3.30.0` to the verification environment. Use the same thread settings. Set `OUT` to a fresh directory outside the source tree. Each file is written once.

```sh
python -B extract.py "$LITRAJ_ARCHIVE" "$LOCKS" "$OUT" inputs
python -B predict.py "$OUT"
cmp data/seal.json "$OUT/seal.json"
python -B extract.py "$LITRAJ_ARCHIVE" "$LOCKS" "$OUT" test
diff -qr data "$OUT"
```

This exact replay was exercised with Python 3.12.14, NumPy 2.6.0 and SciPy 1.18.1. It reproduced all six files byte for byte. A difference in numerical libraries could change a last decimal. Investigate mismatches and keep the original seal intact.

## Population ledger

| Official split | Source edges | Source parents | Edges after exclusions | Selected parents | Chemical systems | Systems also in locks |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Train | 1,220 | 607 | 1,191 | 595 | 254 | 62 |
| Validation | 241 | 124 | 241 | 124 | 104 | 27 |
| Test | 220 | 136 | 108 | 76 | 60 | 21 |

[The inventory](data/inventory.json) contains every parent, system, official split, list of edge IDs and the exclusion sets. No trajectory of a reserved parent enters extraction. The Z1 panel, disjoint sign-skew replication and Z1r5 training locks contribute 30, 30 and 12 parents respectively. Excluding their union removes 141 edges. Choosing the lexical first edge per remaining parent removes a further 745. The result gives one vote per parent. This convention can favor certain hops and does not represent each material's easiest diffusion route.

No fitted model or calibration from here should be reused in Z1. The primary analysis isolates parents. The [secondary analysis](SENSITIVITY.md) also isolates the chemical systems of the locks and test from training. It retains 344 training and 53 test parents, without using validation.

## What the seal covers

* The [protocol digest](PROTOCOL.sha256) was recorded before examining new numerical outcomes. The previous Z1 results, index schema, edge availability, parent IDs and official split counts were known. This retrospective public benchmark has no independent registration.
* [Initial features](data/inputs.json) come from the initial images and published BVSE values. [Development outcomes](data/development.json) contain only training and validation profiles. The source CSV contains a DFT column alongside identifiers. The first extraction read CSV fields as strings and never used the test DFT values. The distributed replay additionally discards unused DFT strings before retaining each row. It reproduces the same bytes.
* The [prediction seal](PREDICTIONS.sha256) commits to the [manifest](data/seal.json) of these two files, the inventory and the [prediction ledger](data/predictions.json). The ledger includes all model predictions for the test set and the seven calibration quantiles. Rank-only controls follow directly from the sealed features. The test extraction checks these hashes first. The original scoring run used the sealed predictions.
* [Test profiles](data/test.json) were extracted separately. Each relative energy in eV is shifted by the first image and rounded to eight decimal places. All 795 ranges agree with the index within 0.0005 eV. No features failed. The chemistry split was specified after extraction and before test statistics. The analysis of interior dips, perturbations and partial-profile bounds came after scoring. No change to the primary rule followed.

## Numerical contract

The [GLN translation identity](https://github.com/constantterm/gln/blob/2e2c0bfdd88ec0fd0bc137d3b503558aeb2d7474/ForMathlib/Analysis/Fourier/Torus.lean#L116-L136) motivates updating host Fourier coefficients by a phase as the moving origin shifts. The [earlier derivation](../../materials/fourier.md) gives the sign convention. Here we evaluate a Gaussian site density separately for all hosts and the other lithium atoms. The Gaussian width, truncation, basis of predictors, regressions and decision rule are research choices. No GLN or VIF theorem establishes their predictive power.

* In `geometry`, positions 0–5 are total path length, shortest periodic endpoint displacement, minimum nearest Li distance, minimum nearest host distance and the two corresponding distance ranges in Å. All use minimum images. The endpoint feature uses the shortest distance between the first and last coordinates. It can differ from the net translation after continuously lifting the path. The last two entries are image count and host Li fraction. Site 0 moves. Every host, cell and species label must remain fixed. For wrapped fractional differences, the singular-value bound certifies the search once the best distance is less than $(n+1/2)\sigma_{\min}(C)$ for an integer search cube of radius $n$.
* In `fourier` and `direct`, the entries are Li peak, all-host peak, Li range and all-host range in Å⁻³. Geometry and density summaries use ten decimal places. The largest absolute per-image discrepancy between implementations is $9.48627\times10^{-5}$ Å⁻³. Truncation produces **six negative lithium peaks** outside the test set. We retained them as specified. Using the direct sum in place of the truncated series changes individual primary predictions by at most 0.381 meV and changes no augmented-model test ranks. As a separate post hoc check, ranking by **Li peak alone** changes 29 of 76 rank positions and replaces five of 15 choices. The selected mean changes from 1.19401 eV to 1.09474 eV. Both rank-only lists perform poorly. This distinction matters when candidate densities are close to zero.
* [Ridge fits](predict.py) standardize with training statistics only. Intercepts are unpenalized. Predictions are rounded to nine decimals in eV. [Primary](primary.csv) and [secondary](system_stress.csv) rows are ordered by edge ID. Smaller ranks are preferred. Clearance columns are unsigned distances ranked largest first. Li peak is ranked smallest first. A tie uses edge ID. Spearman correlations use tied ranks. Equal scores have undefined correlation.
* Given intervals $[l_i,u_i]$, count other paths with $u_j<l_i$ to obtain the best possible rank minus one. Count those with $l_j\le u_i$ for a conservative worst rank minus one. This is a conditional interval diagnostic. No simultaneous test guarantee was imposed.

## Data and rights

[LiTraj paper](https://doi.org/10.1038/s41524-025-01571-z) · [Source revision](https://github.com/AIRI-Institute/LiTraj/tree/c3ca5c2afbc13ffc823306f546dcee24486ade2a) · [MIT notice](LICENSE-LiTraj), AI Research and Skoltech. The underlying [Materials Project](https://materialsproject.org/) structures are attributed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) as recorded in Rhizo's source lock. Material IDs preserve attribution. We selected and transformed trajectories into summaries and relative energy profiles. The selection rules, scores and interpretations are ours.
