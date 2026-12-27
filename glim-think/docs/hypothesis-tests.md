# Reading hypothesis tests

`GET /hypotheses`, `GET /feed/hypotheses` and `glim hypothesis list` show
the registered `test_name`. A null name means that the ID and statement have no
matching test. The hourly rotation still searches literature for those hypotheses.
Manual requests to `POST /research/evaluate` accept a `hypothesis_id`. The default
manual deduplication key lasts one UTC day. Supply a new `dedup_key` for a new
attempt after adding evidence.

Read `latest_test` on `GET /hypotheses/{id}` to see the latest named measurement,
its claim ID, or the reason the test abstained. A null result means no current
test attempt is available. The corresponding `GET /claims/{claim_id}` record
includes observation IDs. A later abstention supersedes the previous measurement.
The Worker does not rewrite historical evidence. Public `confidence` is null for
hypotheses and their automatic and literature assessments, including old scores.

## Descriptive measurements

The [registry](../src/research/hypothesisTests.ts) binds each test to its exact
seed ID and statement. The tests use C11, C12 and C44 in GPa. MLIP vectors require
every specified model and element, with matching references per element and axis.
Missing or conflicting observations prevent a measurement.

| Test | Observable |
| --- | --- |
| `elastic_spread` | Per-axis prediction range divided by the reference across MACE-MP-0, CHGNet and Orb-v3. |
| `element_pair_alignment` | Signed cosine of the two elements’ relative-error vectors for each model. |
| `error_coherence` | Pairwise signed error cosines across the three models for Pd. |
| `error_orthogonality` | Signed error cosine for the named model pair on each required element. Zero vectors have undefined direction. |
| `axis_sensitivity` | Participation ratio (PR) after omitting one axis at a time on the same classical cohort. |
| `ribbon_persistence` | Classical PR and ribbon screen after adding each model separately and all three together. |
| `mlip_escape` | Change in PR after adding all three models and whether the augmented PR reaches 2. |

Classical analyses use EAM, ADP, MEAM and Tersoff styles and require at least
12 complete rows. Persistence and escape require an initial classical ribbon
below the matched permutation baseline. Augmented cohorts share the classical
rows. These comparisons measure sensitivity to added observations. They cannot
establish a mechanism, a calibrated probability or independent replication.

Only a measured test adds a graph test link and can advance a proposed hypothesis
to testing. No screen confirms or refutes a hypothesis automatically. Model
interpretations are optional recommendations. The literature review checklist
requires a current named measurement before suggesting operator review.
