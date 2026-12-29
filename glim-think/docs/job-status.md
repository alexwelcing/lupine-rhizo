# Inspect a research reservation

Use the existing internal service identity on `GET /admin/research/job-status`.
The request requires `X-Internal-Token` even in development. Keep both
request headers private. This read does not initialize tables, pull messages,
change a job, start a model, or trigger recovery.

* For a producer receipt, send its generated ID in `X-Rhizo-Job-Id` with
  no query string. Compare `jobIdSha256` to the SHA-256 of the exact UTF-8
  ID. The response omits the ID, deduplication key, payload and errors.
* To inspect pending literature work, start at
  `?kind=literature&outcome=pending`. Both filters are optional. Repeat
  with the same filters and append `&cursor=<nextCursor>` until the cursor
  is null or you reach your own page budget. An empty page can have a cursor.
* Inspect a related numeric reference with `?row=<ref>` alone. This starts a
  fresh read. Compare fingerprints when revisiting a row. A missing table
  produces 503, a missing reference 404 and a receded row ceiling 409.
* Authenticated HEAD with no parameters verifies the handler and revision
  without opening the ledger or bucket.

## Interpret a receipt

[Enqueue](../src/research/queue.ts) reserves a row with a JSON task before
sending. `reservation_only` establishes intent. `started_pending` establishes
a start without a recorded finish. Both can prevent another enqueue.
`failure_without_start` can include a send failure. An inconsistent receipt
requires investigation. Queue delete operations cannot be counted as distinct
lost jobs. The ledger has no reliable record of every delivery or final cause.

[The retry change](https://github.com/alexwelcing/lupine-rhizo/pull/234)
records a terminal failure on transient exhaustion. Older code could leave
a row pending. The [#235 deployment log](https://github.com/alexwelcing/lupine-rhizo/actions/runs/52156073996/job/161277959488)
reported upload on December 27, 2026 at 18:59:30 UTC. Its revision check
still differed at 18:59:33 and matched at 18:59:39. Both boundary seconds
are included in `rollout_window`. Enqueue and first start have separate
cohorts. The executing version of a retry remains unknown. D1 counts starts
while the consumer checks the message delivery counter. Four starts alone
cannot diagnose exhaustion.

The producer checks non-failed reservations across kinds. The report shows
up to eight such references for the exact key within the insertion ceiling.
A later inserted same-kind success is a separate receipt. Callers can reuse
keys. A null match with truncated coverage is inconclusive.

| Signal | Scope |
| --- | --- |
| Round | A successful handler can finish after fan-out. Inspect each requested child separately. Matches use the current parent-derived keys and payload dimensions. Older timestamp keys have no safe join. |
| Compute | Handler success covers dispatch. A linked MLIP cell must match the job and all cell dimensions. Inspect status and both score/unit pairs separately. Updates can retain older fields. |
| Manifold | A canonical claim or withdrawal for the same dimensions may come from a different run. Reference presence says nothing about validity. |
| Image or narration | The claim pointer and R2 object metadata can exist separately. A shared path cannot establish authorship or verify the bytes. |
| Other handlers | No direct artifact link is inferred. A literature search may succeed with zero hits. |

This report never promotes public evidence or resolves a scientific claim.

## Limits

Each page examines at most 128 primary row numbers in ascending insertion
order and returns up to eight jobs. It uses at most 26 D1 SELECTs and at
most eight R2 metadata reads. Secondary matches are capped with lookahead.
A secondary lookup failure is marked unavailable. SQL can inspect more
index entries than it returns. The insertion ceiling excludes later normal
appends. It cannot freeze changing outcomes, independent D1 and R2 reads,
deletions or row-number reuse. Restart a scan after a table rebuild.

## Compare private inspections

An operator with the existing internal service identity can save a private
manifest and compare it with a later inspection. No additional grant, database
table or workflow is required. No command below makes a recovery request.

Use a trusted POSIX host outside CI. Configure `WORKER_URL` with the exact
trusted HTTPS origin, `GLIM_REVISION` with the deployed 40-character Glim
source commit and `INTERNAL_TASK_TOKEN` through the existing secret store.
Never accept a destination from a manifest. Set `PRIVATE` to the absolute
canonical path of an existing owner-only directory outside Git. Keep these
files out of the Library, sync folders, public evidence and logs.

From `glim-think`, inspect pending literature rows, then compare with a
second scan of the same scope. Each output path must be new.

```sh
node scripts/job-manifest.mjs export "$PRIVATE/one.json" literature pending
# Only if the summary says canResume=true
node scripts/job-manifest.mjs resume "$PRIVATE/one.json" "$PRIVATE/two.json"
node scripts/job-manifest.mjs export "$PRIVATE/later.json" literature pending
node scripts/job-manifest.mjs compare "$PRIVATE/one.json" "$PRIVATE/later.json"
```

Omit both filters for all rows or use `all` for either. To follow receipts
across terminal transitions start with `literature all` or `all all`. A
pending-only scan can lose a match as soon as its outcome changes.
The client prints counts, coverage and digests. Comparison is offline and
matches by job ID digest. One-sided presence within these pages proves
neither loss nor completion. Compare scans of similar extent. An unchanged
summary digest covers only the projected fields within that scan.

Read `phases` for counts of reservations, started rows, terminal receipts
and inconsistent records. `successScope` separates a finished handler from
fan-out and dispatch. A successful dispatch alone cannot confirm downstream
artifacts. A change to the recorded enqueue time counts in `changedReceipt`.

In file order, `pendingAtLeft` counts every initially pending row by the
receipt observed on the right. Ambiguous rows include unverifiable or
changed intent, changed first start, inconsistent phases and regressed
attempt counts. A missing match can reflect a filter or a partial scan.
A different job with the same key never resolves a pending row. These are
two observations, possibly overlapping in time. Both delivery and pending
cause remain unknown. Neither counts of queue operations nor a health
alarm identify a job, its retry history or a cause of failure.

### What is preserved

* Each private file is an ordered JSON array of verified pages. Each page
  includes the source origin digest, revision, filters, insertion ceiling,
  row range, previous page digest, rollout window and job receipts.
  Only generated IDs matching the known kind and producer format appear
  literally. Match other bounded identifiers using `jobIdSha256`.
* `keySha256` fingerprints the exact deduplication key. Literature keys can
  contain private queries. A repeated key never collapses distinct jobs.
  `intentSha256` fingerprints the stored task JSON, including enqueue time.
  Both use SHA-256 over UTF-8 without normalization. Empty, non-text or
  oversized fields have no digest. The ID, key and intent limits are 256,
  1,024 and 16,384 bytes respectively. The Worker hashes these internally.
* `envelope: matches` means compact producer JSON with matching kind, key
  and enqueue time. Legacy, inconsistent or missing envelopes cannot support
  artifact association. A claim's bounded evidence-list digest and a media
  object's version digest can flag change even when availability is unchanged.
  Neither validates contents, attribution or scientific merit.
* `sha256` covers the exact compact JSON serialization of `page`, chaining
  prior page content. The separate inspection timestamp and continuation
  are authenticated with a domain-separated HMAC using the existing service
  token. This detects corruption or mixing across scans. A token holder can
  create a receipt. It provides no independent proof of authorship. Token
  rotation prevents verification with the replacement token. Treat digests
  as private too, since low-entropy values may be guessable.

### Boundaries and interruption

The CLI uses GET on the same private route with `X-Rhizo-Job-Manifest: 1`.
Only canonical kind and outcome filters are allowed, in that order. An
optional `X-Rhizo-Job-After` carries the authenticated continuation. It cannot
be combined with row or job selectors or regular cursors. The header on a
bodyless, unfiltered HEAD requests a revision marker without a storage read.
Browser-origin requests are refused in manifest mode.

Each export or resume reads at most four pages, up to 32 rows. The combined
file stops at 128 pages, at most 1,024 rows and 8 MiB. Each reply is capped
by the client at 64 KiB. Empty pages can advance the scan. `partial` with
`canResume: false` means the file limit was reached. Narrow the scope.
`at_ceiling` means only that the fenced range was traversed. Peer coverage,
missing evidence and cross-store timing remain independent uncertainties.

The client verifies the entire previous file before fetching, rejects
duplicate job identities and writes a fresh file exclusively with mode 0600.
No redirects, automatic retries, repair or overwrites. After a failure keep
the last verified input and retry to a fresh path. Restart from the beginning
after a revision change, table rebuild or receded ceiling. A resumed file
spans multiple reads. Its rows do not describe a single instant.
