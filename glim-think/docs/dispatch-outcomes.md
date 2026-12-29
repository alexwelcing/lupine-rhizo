# Reading scheduled work

An hourly research heartbeat records the producer. A successful producer can
still leave an evaluation pending or failed. Inspect `GET /health` under
`observability.evaluator` or the `evaluator-progress` probe in
`GET /ops/smoketest`. These read the latest scheduled dispatch. Manual work and
unrelated successes cannot replace it.

- A missing, failed, ambiguous or overdue hourly heartbeat fails the probe.
  A new running tick allows 15 minutes of overlap with a previous successful
  tick. The previous tick must have started within 75 minutes.
- An intentional skip reports `reproduced` or `no registered test`.
- The exact evaluation can be pending for 15 minutes from enqueue. The smoke
  result is then pending, never a terminal pass. An older pending job fails.
- Completion and a reasoned insufficient-data abstention are distinct
  operational passes. The latter retains its failed job row. Neither probe
  authenticates scientific results or compares evidence across stores.
- A successful legacy tick without a link is unknown and degrades health until
  a linked tick or explicit skip. The last finished smoke result remains
  visible while a replacement runs. The smoke cadence is unchanged.

`GET /ops/deployments?service=cron-fleet` preserves the dispatch status. The
additional `execution` object counts the 15 manifold and 10 auxiliary jobs.
Any pending job keeps the group pending, even if another job failed. After
all 25 finish, any failure makes the group failed. A duplicate enqueue follows
the returned existing job. A separate attempt never replaces that job.

Private pointers in the existing cron heartbeat link the exact deployment row
and run to the returned job IDs. Only aggregate execution leaves the reader.
It checks at most seven recent nightly invocations and 175 primary keys.
Incomplete, ambiguous, older and pre-upgrade links stay unknown. No backfill
or recovery runs. These are queue job outcomes, not downstream publication
receipts. Reads across heartbeat and job tables are separate observations.

## Repeated scheduled manifold calculations

The hourly research rotation picks **one** element. The nightly fleet covers
15. A separately armed fleet alarm also sweeps 15 and reschedules in one
hour. Source alone cannot establish whether an alarm is armed.

Each scheduled fleet sweep still enqueues its work. The manifold consumer
reads the ordered clean elastic rows and the current proposed claim in one
D1 batch. It can skip the 5,000 permutations and claim write only when a
private digest in the same element's Durable Object matches the deployed
revision, matrix contract, all ten fields of every row used by the selector
(including IDs, units, timestamps, incomplete and repeated cells), and the
exact canonical result and evidence links last written. This checks the
calculation inputs. It does not validate a model checkpoint or reconstruct
source history from a record ID.

Cold or missing proofs, edited results, changed inputs, more than 2,048
input records, or an unpinned runtime use normal computation. A conflict
can still retire a result. A cache hit leaves the prior recomputation time
intact. Manual force, recovery, hourly rounds, and other job types keep
their existing behavior. The local proof holds one digest per object and
older code ignores it. It is written after successful persistence. A
concurrent change after the D1 snapshot can only be checked on a later
read. No lock spans the two stores.
