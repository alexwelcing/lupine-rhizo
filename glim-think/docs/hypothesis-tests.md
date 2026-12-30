# Reading hypothesis tests

`GET /hypotheses`, `GET /feed/hypotheses` and `glim hypothesis list` show
the registered `test_name`. A null name means that the ID and statement have no
matching test. The hourly job rotates through active, registered tests separately
from the literature search, which still covers all active hypotheses. Each tick
checks one registered test. It queues a new attempt if there is no reproducible
result and skips both unchanged measurements and unchanged abstentions.
If the registered candidate's previous attempt cannot be read, the tick
does not enqueue an evaluation for it. It can still dispatch independent
literature work and save the rotation. The heartbeat then fails with the
registered ID. The next invocation advances and the item is reconsidered
on normal wrap. Selection, enqueue and cursor-write errors still propagate.
A successful heartbeat covers dispatch decisions only. It cannot establish
an evaluation result or an evidence change.

Manual requests to `POST /research/evaluate` accept a `hypothesis_id`. The default
manual deduplication key lasts one UTC day. Supply a new `dedup_key` for a new
attempt after adding evidence.

Read `latest_test` on `GET /hypotheses/{id}` to see the latest named measurement,
its claim ID, or the reason the test abstained. A null result means no current
test attempt is available. The corresponding `GET /claims/{claim_id}` record
includes observation IDs. A later abstention supersedes the previous measurement.
The Worker keeps historical claims intact. It checks the latest attempt's
`inputs_sha256` against the registered definition and current ordered observation
values and identities for that test. It then repeats the calculation without a
model and compares the metrics, observation links and count or the abstention
reason. A changed cohort, a legacy attempt without a fingerprint or a mismatch
yields null until a fresh evaluation. The same checks apply to the weekly
critique, literature prompts and operator review checklist.

Public `confidence` is null for hypotheses and their automatic and literature
assessments, including old scores.

## Public and workspace fields

List, detail, feed, recent evidence and hypothesis write responses use the
same public fields. They include the statement ID, title, status, timestamps
when selected, null confidence and the registered test name. Detail adds
the reproduced `latest_test` described above. Authentication on a public
path never expands its response. Keep titles and IDs suitable for publication.

The ledger retains `agent_id` and `evidence_ids`. Both can contain arbitrary
operator input. Public summaries omit them, including older generated
knowledge tags, Markdown, links and search matches. The Access-protected
workspace evidence tool still selects up to 800 characters of evidence IDs.
Its output can enter model context under the existing workspace policy.
Keep secrets and private notebook text out of these fields.

In the knowledge library, the `hypotheses/` namespace, `hypothesis`
source kind and `Research Hypothesis` type reserve public summary formatting.
Search matches the title and status description. The reconstructed named
test appears when reading the summary. Graph nodes carry the hypothesis
tag. The graph excludes outgoing links from these documents before
limiting edges. Other concepts and incoming public citations remain eligible.

The public claim endpoint still documents observation IDs. The separate
research graph can connect a hypothesis to a matching public claim.
A public claim link alone cannot establish a private observation's origin.
Neither projection changes authority to modify a hypothesis. In particular,
the Worker route table does not require operator Access for hypothesis
POST or PATCH. Check upstream enforcement separately before relying on it.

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

## Comparing elastic records

The Manifold tool, `POST /run`, scheduled analysis and the classical and
augmented screens use `elastic-complete-cases-v3`. Each included potential
needs three explicit GPa observations (case-insensitive). Missing or
incompatible units invalidate the cell, including a mixed-unit duplicate.
The selection's `invalid_unit_cell_count` is part of `invalid_cell_count`.
Counts start after the existing property and range filters.

Among complete rows, all potentials for the same element and component
must report exactly the same numerical reference. A discrepancy with at
least 12 complete rows yields `inconsistent_references` and no estimate.
`conflicting_reference_count` counts affected element/component pairs.
Different elements can use different references. An excluded partial row
cannot veto the pool. No record gets converted, rescaled or chosen by age.
Check the [source receipts](../../docs/science/elastic-cohorts.md) before
combining archives. Equal numbers alone cannot establish the same reference
method, conditions, checkpoint or independent replication.

Cached Manifold results, current claim listings and scheduled summaries
require v3. Previous records remain readable by claim ID until ordinary
recomputation updates the canonical slot. A scientific abstention can retire
a current result. Its prior evidence is retained in `previous_success` on the
retired slot. Queue delivery and a successful scientific estimate are separate.
The input fingerprint format for named tests stays unchanged. Readers repeat
the current calculation and withhold results that no longer reproduce.

Only a measured test adds a graph test link and can advance a proposed hypothesis
to testing. No screen confirms or refutes a hypothesis automatically. Model
interpretations are optional recommendations. The literature review checklist
requires the same current named measurement across the last three rounds.
Only distinct, finite measured values count as numeric anchors. Sample sizes
and numbers in model narratives do not qualify.
