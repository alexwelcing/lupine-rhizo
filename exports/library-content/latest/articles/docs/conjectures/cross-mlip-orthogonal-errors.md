# Cross-MLIP orthogonal error modes

**Self-corrected on 29 December 2026.** The [earlier article](https://github.com/alexwelcing/lupine-rhizo/blob/067609a577c7006252486d2a8ac24d178a835b8e/docs/conjectures/cross-mlip-orthogonal-errors.md)
called the MACE and CHGNet error directions orthogonal on Ag, Nb and Pd.
We withdraw that interpretation. A replay of the three named metals gives
the following signed cosines.

| Metal | Structure | MACE-MP-0 small vs CHGNet |
| --- | --- | ---: |
| Silver (Ag) | FCC | +0.998584 |
| Niobium (Nb) | BCC | −0.397801 |
| Palladium (Pd) | FCC | +0.782522 |

Zero would indicate orthogonality. Silver's two error vectors point in
almost the same direction. The niobium cosine has the opposite sign from
the other two. No near-zero band was registered. These are descriptive
values for one archived computation.

## How to reproduce the comparison

Read the [MACE](https://github.com/alexwelcing/lupine-rhizo/blob/067609a577c7006252486d2a8ac24d178a835b8e/replication/error-geometry/data/anchors/mace_results.json)
and [CHGNet](https://github.com/alexwelcing/lupine-rhizo/blob/067609a577c7006252486d2a8ac24d178a835b8e/replication/error-geometry/data/anchors/chgnet_results.json)
strain-energy outputs and each file's frozen GPa table. For C11, C12 and
C44 in that order, compute (prediction − reference) / reference.
Divide the vectors' dot product by the product of their lengths. All six
tensors have a complete matched reference, no recorded fit flag and pass
the cubic mechanical stability checks. The cosines reproduce the
[archived alignment record](https://github.com/alexwelcing/lupine-rhizo/blob/067609a577c7006252486d2a8ac24d178a835b8e/archive/2026-07-01/mlip_immi/cross_mlip_alignment_ingest.json)
to within 10⁻¹². That agreement checks the arithmetic on shared inputs.

The earlier rank correlation across 15 metals compares two alignment
summaries. It cannot establish perpendicular errors on an individual
metal. Neither comparison demonstrates an ensemble gain. That would
require a fixed combination rule and an independent evaluation set.

The [replay and sensitivity audit](https://github.com/alexwelcing/lupine-rhizo/blob/main/docs/science/elastic-cohorts.md)
keeps the other calculations separate. Similar model names alone cannot
identify the source of a ledger measurement. No live hypothesis changes
status in this replay.
