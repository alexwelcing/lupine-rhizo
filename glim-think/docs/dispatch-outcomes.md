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
