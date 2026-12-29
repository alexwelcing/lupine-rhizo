# Which elastic observations can be compared?

**ELASTIC-COHORT-01 · 29 December 2026 · retrospective archive replay**

We checked whether the archived evidence supports the published
[orthogonality claim](../conjectures/cross-mlip-orthogonal-errors.md),
whether identical labels identify interchangeable results and whether a
single model can change a low-dimensionality screen. These are checks on
recorded numbers. No new predictions, experiments or ledger writes occur.

## Reproduce

From the repository root with Node 22.18+ and the existing Glim development
dependencies, run

```sh
node tools/elastic-cohorts.mjs > elastic-cohorts.json
node --test tools/elastic-cohorts.test.mjs
```

[The replay](../../tools/elastic-cohorts.mjs) checks seven complete files
against SHA-256 digests from [the source revision](https://github.com/alexwelcing/lupine-rhizo/tree/067609a577c7006252486d2a8ac24d178a835b8e).
Its JSON includes the pins, all reference differences, flagged fits, omitted
model IDs and results. The evaluator, matrix construction, range exclusions
and fixed-seed permutations use Glim's own code. The narrower comparison
uses its registered C11/C12/C44 selector in an in-memory SQLite fixture.

## Evidence eligibility

| Source | What can be replayed | What remains unresolved |
| --- | --- | --- |
| [Replication anchors](../../replication/error-geometry/data/anchors/) | Each model file includes its own frozen GPa table, structure and strain-energy method with 0.5% maximum strain. The MACE-MP-0 small and CHGNet 0.4.2 package records for Ag, Nb and Pd reproduce the [three archived signed cosines](../../archive/2026-07-01/mlip_immi/cross_mlip_alignment_ingest.json). | A package version does not identify weights. Nine of the 45 model–element tensors carry fit flags, outside the six used for this replay. |
| [Desktop table](../../desktop/research/error_geometry_165.csv) | All 135 anchor components match the raw files at the CSV's 12 decimal places. | Its strain_delta label is 0.003. Treat this as overlapping evidence. The label alone cannot establish an independent run or an equivalent strain protocol. CHGNet-MatPES rows have separate model IDs. |
| [June v7 results](../../data/mlip_benchmarks/kimi_2026_06_07/cross_mlip_cloud_v7_results.json) | All 45 values under the CHGNet label differ numerically from the anchors. The raw Ag C11 entry is 219.254279, while the anchor reports 88.678703 GPa. | The v7 JSON lacks per-row reference, unit, strain and checkpoint receipts. Its MACE model is medium. No subtraction, pooling or source preference is justified. |
| [Distill classical benchmark](../../distill/benchmarks/nist_populated_all.csv) | Full KIM IDs, GPa predictions and the table's own reference values. | **29 of 45** element–axis references differ from the anchors, across Al, Au, Cu, Mo, Nb, Ni, Pd, Ta, V and W. For example, Mo uses (440, 172, 106) and the anchors use (463.7, 157.8, 109.2) GPa. The records do not establish why. |

For the anchor replay each required observation must match its pinned
source, model, method, structure, units, identity, reference and prediction.
Exact repeats add no weight. A missing component, unrecognized alias,
disagreement, failed fit or mechanically unstable target tensor prevents
the calculation. The signed cosines are +0.998584 on Ag, −0.397801 on Nb
and +0.782522 on Pd. A rank correlation across elements answers a different
question. No angular threshold, ensemble benefit or replication is inferred.

The [hypothesis input query](../../glim-think/src/research/hypothesisTests.ts)
selects model IDs and values without their provenance. The public files
cannot identify which ledger inputs produced any abstention. A future
adjudication requires an authorized join to source receipts including
checkpoint, method, effective strain and relaxation protocol, cell,
reference definition, conditions and units for every required component.
Until then, keep unresolved observations separate and abstain. Never
prefer the newest result or average incompatible values.

## Omit one full potential identity at a time

The all-style [manifold calculation](../../glim-think/src/agents/manifold.ts)
uses complete relative-error vectors after the existing range gate.
The participation ratio (PR) is the squared trace of the covariance divided
by its squared Frobenius norm. A positive screen requires PR below 2,
below the fifth percentile of 5,000 independent column permutations,
and lower-tail p at most 0.05. Repeat the full screen after removing all
three components of each included KIM identity. Each fit needs 12 rows.

| Element | Complete | PR | Baseline p | Positive | Single omissions |
| --- | ---: | ---: | ---: | --- | --- |
| Pb | 12 | 1.104204 | 0.000200 | Yes | All 12 leave 11 rows. Robustness unknown. |
| Mo | 25 | 1.124253 | 0.000200 | Yes | All 25 stay positive. |
| V | 17 | 1.020892 | 0.004399 | Yes | All 17 stay positive. |
| Au | 26 | 1.349309 | 0.062987 | No | 2 of 26 turn positive. |

Au changes after separately omitting KIM model MO_703849496106_002
(p = 0.017397) or SM_985135773293_000 (p = 0.021796). Sensitivity alone
does not establish an error in either potential. Neither was discarded.

**Registered classical styles alone** yield 7 complete Pb, 11 Mo, 13 V
and 12 Au rows. Only V can support all omissions, and all 13 preserve its
positive screen. Au starts positive in this subset but every omission is
below the floor. This is a different population. None of these tests
assesses an augmented MLIP panel or identifies a live cohort. Shared model
lineages and multiple dependent comparisons limit inference. The p values
describe the fixed permutation screen and carry no multiplicity correction.
