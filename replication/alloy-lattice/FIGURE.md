# Figure guide for FCC-ALLOY-01

[Original SVG](comparison.svg) · [Accessible values](points.csv) ·
[Changes and ranges](steps.csv) · [Methods and limitations](README.md) ·
[Source table](https://www.frontiersin.org/journals/materials/articles/10.3389/fmats.2022.895626/full#T2)

## Reader copy

**Does adding elements make an alloy harder to predict?**

We tested one property, the size of a repeating crystal cell. Across CoNi,
CrCoNi and CrFeCoNi, one of four models moved farther from the VASP reference
with each added element. Three did so against OpenMX. No model did both.

**Keep this qualification visible.** The comparison matches alloy names.
Chemistry changes between points, and the model and reference cells differ.
The result covers one alloy family and one property. Force accuracy and
simulation cost remain open.

## Reading the figure

- Place the model name on each row. Keep both reference panels visible and
  the same vertical scale of 0 to 50 mÅ. The horizontal axis is categorical,
  in the order CoNi, CrCoNi, CrFeCoNi. Join only consecutive entries for one
  model and reference. The lines guide the eye between compositions.
- Read `gap_mA` for the point, `low_mA` and `high_mA` for its whisker.
  Filter the four IDs in [summary.json](summary.json) under
  `calculator_versions` and the two DFT codes. Display one decimal on the
  graph and three for numerical inspection. A whisker varies a reference
  by one reported SQS standard deviation plus rounding. It excludes
  uncertainty in the model's sampling.
- For narrow screens, stack paired VASP and OpenMX rows for each model
  with the three composition labels repeated, or show the [table](README.md#all-four-models).
  Preserve labels and units without relying on hover, motion or color.
  Keep the source and methods one click away.
- **Alternative text** — Only MACE-MPA-0 medium moves farther from VASP
  twice. CHGNet and the two MACE-MP models move farther from OpenMX twice.
  For MACE-MPA-0 medium the final gap grows by 7.115 mÅ against VASP and
  shrinks by 7.115 mÅ against OpenMX. Reference sensitivity preserves both signs.
- **Credit** — Lupine Science, FCC-ALLOY-01 (2026), chart and residuals
  adapted from Y. Shiihara, Y. Itai, I. Lobzenko and T. Tsuru,
  [Frontiers in Materials 9, 895626 (2022), Table 2](https://doi.org/10.3389/fmats.2022.895626).
  [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
  Link the [complete attribution](PROTOCOL.md#reference-extracts-and-attribution)
  with the data and credit any subsequent changes.

Use the full series. Selecting the rising curves alone changes the answer.
The underlying articles and the external force studies have separate
attributions. No third-party figure, model weights, raw coordinates or
unpublished results are needed to reproduce this chart.
