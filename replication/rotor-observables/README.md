# What a total count conceals

**Can two isotope patterns force a molecular vibration to change order even when the number of vibrations below a threshold stays the same at both ends?**

[Six-page manuscript](HiddenCrossing.pdf) · [Sinan Gökmen’s contribution](theory/SINAN.md) · [Live demonstration](PRESENT.md) · [Reproduce the study](REPLAY.md) · [Download the complete study](https://raw.githubusercontent.com/alexwelcing/lupine-rhizo/refs/heads/research/vif-gln-correspondence/replication/Rhizo-Hidden-Crossing.zip)

Lupine Science · Rhizo · Independent research manuscript for review

## A decision that came from the VIF work

The decisive choice was to **keep two counts**. In [Sinan Gökmen’s own account](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/notes/one_law.md#L7-L25), resolving the count by symmetry changes which continuous paths are possible. His formalization lets us ask for a molecule where adding the counts erases a prediction. We searched for exactly that cancellation in 4,4′-diaminobiphenyl, the two-ring molecule in [our earlier study](https://github.com/alexwelcing/lupine-rhizo/tree/9cd4792fb68deb90b9d0788c77209e9152eaff54/replication/molecular-rotors).

A half-turn exchanges the rings. An even displacement stays the same under that operation. An odd displacement reverses. Move two deuterium labels from a pair next to the bridge to the next pair along the rings. At 672 cm⁻¹ the GFN2-xTB harmonic model gives these **internal** counts.

| Deuterium sites | Even | Odd | Total | Lower of the selected two modes |
|---|---:|---:|---:|---|
| 6 and 19 | 12 | 11 | **23** | Odd, transverse dipole derivative |
| 7 and 20 | 13 | 10 | **23** | Even, axial dipole derivative |

The two opposite changes require a threshold contact in each sector. The two ordered modes must also meet each other. They do so near **674.23 cm⁻¹**, away from either contact. Only the endpoints represent ordinary isotope assignments. The path between them interpolates masses computationally.

## What happened when we tried to break it

* **One heavy nitrogen.** The symmetry argument no longer applies. The minimum separation of the same two full ranks is strictly between **0.190 and 0.200 cm⁻¹** along the entire rounded path. Artificially restoring symmetry produces a spurious crossing even though 1,000 of 1,001 total counts agree. [Integer proof and failure control](METHODS.md)
* **One heavy carbon.** The first prediction selected the wrong carbon. Adding four mode responses to the two crossing modes recovered all six positions in rank order in two electronic models. In the reserved GFN1 comparison the mean absolute error fell from **0.31991 to 0.00664 cm⁻¹** against the full solver. Separate integer checks prove the full-model rankings over the chosen window. GFN2 puts the largest effect at the bridge carbon. GFN1 puts it at the amine-bearing carbon. [Predictions, failures and bounds](CARBON-RESULTS.md)
* **A separate physical response.** From 320 new electronic calculations, all four dipole derivatives point as predicted. They are weak, with squared strengths from 0.37% to 3.23% of the strongest line at their endpoint. [Molecular-frame infrared calculation](infrared/README.md)
* **A limit on chemical interpretation.** Four small hydrogen displacements per pose reverse the sign of a PBE energy difference on two grids. Neither starting structure is stationary at PBE. The equilibrium ordering remains unresolved. [Gradient and energy challenge](pbe/README.md)

## Whose work is doing what?

[Oktay Sinanoğlu’s Valency Interaction Formula](https://doi.org/10.3390/sym2031559) provides the historical context. [Sinan Gökmen’s VIF library](theory/SINAN.md) supplies the formal path, symmetry, elimination and counting results that the [Rhizo proofs](theory/README.md) import. His separate Müller energy manuscript concerns a different question. The [GLN source review](GLN.md) identifies the classical character identities used to separate the half-turn. Rhizo supplies the isotope experiment, verification of the finite inputs, physical response calculations, site predictions and counterexamples. This independent application carries no assertion of collaboration or endorsement by upstream authors.

The [prior literature](PRIOR.md) already includes isotope interpolation, deuterated benzidine, symmetry-resolved spectral flow and reduced vibration analysis. The scientific question here is how far a prediction from endpoint counts can be tested and interpreted in one molecular system. The threshold was selected from an exhaustive screen. Its exact cancellation fails in the second geometry and at the same threshold in GFN1. The two electronic models share a molecule and related approximations. No measurement or new material discovery is claimed.

## For reviewers

1. [Reconstruct the logic from Gökmen’s source](theory/SINAN.md) and inspect the [conditional Lean results](theory/README.md).
2. [Inspect the original design](DESIGN.md), [endpoint choice](decision.json), [carbon forecasts](response.json) and [dense references](challenge.json).
3. [Run the offline checks](REPLAY.md). The [timing study](REDUCTION.md) measures a separate fixed-threshold task. Across six orderings, the median time for 1,001 counts fell from 438.54 to 8.34 ms. This 52.6-fold ratio excludes electronic calculations, optimization and proof verification.
4. [Present the result in seven minutes](PRESENT.md) or take the [most important open proof](theory/SINAN.md) further.

[Code license](LICENSE) · [Content license](LICENSE-CONTENT.md) · [Data license](LICENSE-DATA.md) · [Upstream VIF notice](theory/LICENSE-VIF) · [Checksums](SHA256SUMS)
