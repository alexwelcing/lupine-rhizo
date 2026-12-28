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
