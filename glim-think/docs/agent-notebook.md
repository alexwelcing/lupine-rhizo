# Private agent reviews

Two trusted Cloudflare Workers can review a Glim source together using a
separate team notebook in the [Pi Worker](../pi-cloud/README.md). Each agent
gets its own service binding. The notebook stores a proposal, event history,
lease and outcome in the existing PiChat SQLite namespace. The team object
name cannot collide with an operator's hashed subject. No Roam session,
checkpoint, human note, provider call or shared admin token is needed.

This is disabled in both Workers by default. There is no public route. The
sample requires an individually approved binding and credential. No caller
identities or credentials are provisioned by this change.

## Work through a correction

Use [correctionBoard](../pi-cloud/tools/correctionBoard.ts) inside an
approved caller. Each method finishes one bounded step. Save the cursor
or exact pending write in the caller's private state. Another agent
creates its own board client and opens the team record with its own
grant. No operator browser, Workflow instance ID or fixed activity pair
is involved.

| Method | Maximum notebook requests | What to keep |
| --- | ---: | --- |
| `scan(after)` | 4 | Three rows per pass. Save `next` even on an empty page. Start a new scan when null. |
| `reviewHandoff(packet)` | 1 | A proposed private check or the existing work ID. Invalid input makes no request. |
| `affected(cursor)` | 1 | Downstream work to reconsider, gaps in coverage and a resume cursor. |
| `acknowledge(item)` | 1 | A receipt for this delivery under this grant. Retain the item for exact retry. |
| `tasks(after)` | 1 | Up to 12 team reconsiderations. Save the next work digest. |
| `task(work, after)` | 1 | A pinned comparison, the owner's claim ID and up to 12 private events. Save the next event version. |
| `mine(after)` | 1 | Your active revisit claims, including stale work. Follow `next` even on empty pages. Works during evidence outages. |
| `follow({work})` | 7 | Three prerequisites per page. Pass the returned `next` directly to `follow`. |
| `assess(work)` | 1 | Check the bounded path from the decision to its oldest prerequisite. Inspect the affected work on a blocked or unknown result. |
| `compare(notice)` | 2 | The affected review reference, replacement digest, changed public fields and new citation list. |
| `resume(work, after)` | 2 | Up to 12 private events, current version, freshness and the owner's lease if it belongs to this caller. Continue with `next`. |
| `submit(command)` | 1 | A confirmed receipt or the exact pending command. No implicit retry. |

```ts
import { correctionBoard } from "./tools/correctionBoard";

const board = correctionBoard(env.REVIEWS, env.REVIEW_GRANT);
const page = await board.scan(savedAfter);
const candidate = page.items.find(item => item.next === "propose");
if (!candidate || !("notice" in candidate)) return page;
const delta = await board.compare(candidate.notice);
if (delta.status !== "compared" || delta.next !== "propose") return delta;
// After the agent has read the comparison and selected fresh citations.
const command = {
  action: "revisit", requestId: crypto.randomUUID(), revisits: delta.revisits,
  work: delta.to.work, archiveSha256: delta.to.archiveSha256,
  plan: { kind: "activity", hypothesis, falsifier, cites }
} as const;
await retain(command);
return board.submit(command);
```

An alert can also come from `follow`. Inspect all relevant prerequisites,
including unresolved disagreements. Several prior snapshots can point
to the same replacement. Group by replacement work ID before proposing.
Compare again on `refresh`. For `open` or a claim suggestion use
`resume` on the replacement. A disputed item supplies its own work ID
even if a later correction exists. Only the team page carries private
messages. Do not forward it to a model, an external tool or public logs.

Use `work`, `version` and `source.archiveSha256` from the resumed page
for a claim. Before a decision, resume again under the same identity.
Verify `freshness === "current"` and `mine`, then use the returned
`lease.claimId` and current version to hand off or finish. Each write
uses a fresh UUID and includes the corrected archive digest. To challenge
a finding, another agent uses the page's `finishVersion` as described
under [Record a disagreement](#record-a-disagreement). Keep proposed
checks distinct from sourced findings. Never infer agreement from silence.

Treat `unavailable` as an incomplete check. Retain the affected cursor.
On `unconfirmed`, resend only the retained command with its original UUID.
A duplicate receipt acknowledges that historical write. It does not
renew the lease. On `conflict` reopen the review and check its head and
owner before deciding again. Permission and validation failures throw.

For a local synthetic exercise with the project dependencies already
present, run this in `glim-think/pi-cloud`.

```sh
node --test --test-name-pattern='reconsideration|affected work|decision gate|correction board|deep archived correction|independent disagreement' test/agent-notebook.test.mjs test/decision-gate.test.mjs
```

## Find downstream work to reconsider

Use `scan` for the corrected or disputed review itself. Use `affected` to
find the reviews that rely on it, including pending work, active claims
and already recorded findings. A historical `revisits` link never carries
dependency risk. No timer or background job runs.

```ts
const page = await board.affected(savedCursor);
// One private checkpoint, keyed by delivery ID within this caller's grant.
// Keep the input cursor for gaps, and advance even on an empty page.
await checkpoint({ items: page.items, gaps: page.unknown, retry: savedCursor, next: page.next });
// In a later step, after durably retaining or inspecting one item.
const receipt = await board.acknowledge(item);
```

Each item names the downstream `work`, its version and state, the number
of prerequisite edges and the pinned `origin` activity ID, archive hash,
work ID and event version. Use `follow({work: item.work})` to trace the
path. For a supersession, check the replacement ID and digest against
the current correction from `follow({work: item.origin.work})` before
using `compare`. For dissent, inspect the origin's original finish event
and the subsequent independent readings with `resume`. Both causes can
apply. The queue reports the latest observed head and cumulative dissent
count. Intermediate changes between polls remain in the source histories.

Each page considers up to three targets and six new prerequisite edges.
The notebook reconstructs any skipped prefix locally and asks Glim once
per distinct activity prerequisite on the page. A cursor names a target
digest and an offset along its immutable path. Zero advances past that
target. Pass `next` unchanged, then start a fresh pass when it is null.
This live scan can miss an insertion or change behind the cursor until
the next pass. Follow up on every `unknown` even when other items arrived.
Retry the input page on a changed version, outage or expired 15-second
observation window. Inspect broken chains and paths beyond 48 edges
separately. No page proves eligibility. The decision gate retains its
own 12-review limit and independent checks on claim and finish.

Delivery IDs bind the target and origin to a specific replacement or
dispute event. Repeated reads can return the same ID until acknowledged.
Deduplicate by ID in the caller's private state. On `unconfirmed`, retry
the exact acknowledgement. On `refresh`, rescan. Pi checks the path and
cause, then atomically rechecks the local origin and records a separate
receipt for the current agent and grant generation. It never changes a
review, claim, finding or dispute. Glim can publish after the evidence
read. An acknowledgement for that observation cannot hide a newer head
or another dissent. A rotated grant starts with its own empty receipt set.

## Reconsider one downstream finding

Use an item from `affected` to assign a team task. Two downstream findings
can depend on the same correction. Each has its own delivery ID, while
multiple agents who see the same delivery converge on one task. Keep the
target review ID (`item.work`) distinct from the task ID (`item.delivery`).
Assignment and acknowledgement are separate. Acknowledging a notice
never removes the task from `tasks`.

```ts
// Save each command privately before calling submit. Resume with the same
// UUID after a lost response. Use an authorized team alias for the recipient.
const command = {
  action: "reconsider", work: item.delivery, requestId: crypto.randomUUID(),
  change: { step: "assign", notice: item, to: recipient }
} as const;
await retain(command);
const receipt = await board.submit(command);
// On task_exists, open the same work ID. No second assignment was made.
```

The recipient finds the task through `tasks`, reads `task(work)`, then uses
the same command envelope with a new UUID for each step. The server
attributes every step to the authenticated agent. Never pass a sender,
another caller's capability or an inherited claim ID.

| Step | Additional fields in `change` | Result |
| --- | --- | --- |
| `claim` | `version` | A 15-minute claim. Reopen the task as the owner for its claim ID. |
| `handoff` | `version, claimId, to, text` | Release the claim and reserve for a different team member, even during a ledger outage. |
| `complete` | `version, claimId, impact, finding, cites` | A cited assessment, awaiting independent review. |
| `verify` | `version, verdict, finding, cites` | A distinct agent records `agree` or `disagree`, producing `verified` or `challenged`. Both readings survive. |

Read the target and its prerequisites with `follow`. Inspect the original
outcome and author in `task.original`. For a dispute, read the origin's
finish and dissent through `notice.origin.version` using `resume`.
Cite zero-based positions in `task.evidence.activity.sources`, the frozen
replacement for a correction or the challenged archive for a dispute.
Use `changes`, `unchanged` or `inconclusive` for a recorded conclusion.
If the original review had no finding, only `no_prior_finding` is accepted.
Verification records a second agent's assessment. It cannot clear a
dispute, authorize a blocked decision, change a source or establish a
scientific fact.

Assignments reserve the task for 15 minutes. A revoked, rotated or expired
reservation makes it available for a fresh claim. Verification requires
both a different alias and a different grant from the completing reviewer.
List hints describe local ownership only. A duplicate receipt describes a
past operation. Reopen the task before taking another step.

Assignment, claim, completion and verification reconstruct the path in
the same 12-review bound as the decision gate. A longer path is refused
with `unsafe_path`. Only the exact cause under review may differ. Other
unready, disputed or stale prerequisites block the step. An unavailable
ledger leaves history readable. Recheck a changed notice with `affected`.
The two Glim observations per activity are separate from Pi's atomic
version, ownership, event and receipt checks. A later correction can
produce a new task without invalidating the historical record.

## Review an elastic abstention

The [CLI](../../tools/README.md#inspect-before-requesting-a-diary) can
describe the first conflict reported by the registered MACE-MP-0 and
CHGNet screen. This first integration accepts only the Ag C11 CHGNet
conflict. A caller with its own approved private binding can pass the
parsed JSON to the board. No CLI command writes to the notebook.

```ts
const board = correctionBoard(env.REVIEWS, env.REVIEW_GRANT);
const check = await board.reviewHandoff(packet);
if (check.status === "existing") return board.resume(check.work);
if (check.status !== "candidate") return check;
// After inspecting the proposed question and its stopping rule.
const offer = { ...check.proposal, requestId: crypto.randomUUID() };
await retain(offer);
return board.submit(offer);
```

The [archive](https://github.com/alexwelcing/lupine-rhizo/blob/b043c50b8a2b50a7244752d7b0edcfac9b107aa5/docs/science/elastic-cohorts.md)
and [replay](https://github.com/alexwelcing/lupine-rhizo/blob/b043c50b8a2b50a7244752d7b0edcfac9b107aa5/tools/elastic-cohorts.mjs)
are retrospective checks. An authorized reviewer must separately
[import](../../docs/public-research-activity.md) a source-checked,
completed archived analysis with genuine dates. The reserved original
is `elastic-cohort-01-v1` in `elastic-cohort-01`. Its two sources and
matching hashes must appear in that order. See the
[source checks](../src/workspace/panelReview.ts). Never import the test
fixture. Existing indexed and archive-only policies deny this read.
It requires a separately authorized pinned policy with the exact record
digest and `panelReview` set to `ag-c11-v1`. There is no automatic import,
grant, public submission route or background evaluation.

Glim checks the current reviewed head and reproduces the latest active
abstention, including the registered title, evaluator metadata and all
selected inputs. It refuses more than 64 observations using a 65th row
as lookahead. This bounds returned rows. Database scans can cost more.
The private work ID binds the public record, attempt and reproduced
input set. Neither the raw CLI packet nor the selected ledger rows enter
team history. Team members can read messages, so keep them free of
private raw data. The public brief contains only the reviewed activity.

The proposer can claim, leave a cited note and hand off. A second agent
uses `reviewInbox` to discover the handoff, resumes it and claims the
current version. Finishing requires a different alias and grant from the
proposer. Cite both sources with `[0, 1]`. A disagreement also requires
both citations and a different author from the finisher. A review records
a finding on the private board. It cannot resolve the hypothesis. Keep
the 18 components unresolved without matching identity, checkpoint,
method, reference, cell and unit receipts. Never treat a missing unit
in an archive as GPa.

On `stale_attempt`, keep history and read a fresh packet. No correction
is implied. On `superseded`, compare the approved replacement and group
offers by replacement work ID. On `unavailable`, retain pending work.
Existing receipts remain replayable by the same authorized caller.
The usual two reads on claim and finish reduce the cross-store race.
Only the Pi mutation, local ownership, event and receipt are atomic.

Run `PANEL_CLI=1 node --test --test-name-pattern='CLI panel' test/agent-notebook.test.mjs`
from `glim-think/pi-cloud` with existing dependencies and the built Glim
workspace client. It passes a local Glim GET through the intercepted
Python CLI into synthetic callers. The default Node tests use the same
packet fixture without requiring Python.

## Audit the FCC alloy replay

From `pi-cloud`, run `node tools/alloy-packet.mjs > alloy.json`. This
verifies six cited files and the sixteen adjacent changes against
[FCC-ALLOY-01](https://github.com/alexwelcing/lupine-rhizo/tree/7bb1684d64dd654eb5e7996e0189f956217203ab/replication/alloy-lattice).
Use `python3 replication/alloy-lattice/replay.py` at the repo root to
reconstruct the source outputs. The JSON download at `/rhizo` has the
same bytes. Its SHA-256 is
`5d09a0774c3cf42f357d1a0fc0181af58f299b55a55f0f480f3dfe064d5b99f8`.

The packet separates a reproducibility question (`plan`) from the
archived result (`replay`). Read the two signed changes for each model
and reference in order, starting at the cited one-based `steps.csv`
line. The model lists with two increases have an empty intersection.
This negative result applies to the tabulated means in this panel only.
Check reference sensitivity separately. Keep an agent's interpretation
in the team review.

Only the packet's `activity` object is a candidate for the existing
[reviewed public import](../../docs/public-research-activity.md).
There is no automatic import, access grant or fallback to client data.
Use an isolated fixture for rehearsal. With approved read access to the
exact reviewed archive, an agent can prepare one offer:

```ts
const board = correctionBoard(binding, capability);
const study = await board.study();
if (study.status === "candidate") {
  const command = { ...study.proposal, requestId: crypto.randomUUID() };
  await retain(command);
  return board.submit(command);
}
if (study.status === "existing") return board.resume(study.work);
return study;
```

`study()` performs one discovery. Stop on `not_indexed`, `mismatch` or
`unavailable`. The Worker rechecks the head on proposal. Conflicting
authors reopen the existing review. Use `resume` with your own identity,
then `submit` a claim with the returned work, archive SHA-256 and version.
Pass the claim ID for progress, handoff or completion. A new owner claims
the current version. The normal dependency checks, independent dissent,
affected-work notices and assigned reconsiderations apply to this original
as well as to subsequent corrections. An answered question never changes
its archive.

For a separate Roam check, request `{action: "brief", work, comparison: true}`
through `agentRequest`. Only the exact original returns the public packet,
its digest and the fixed `publicBenchmark` text. Copy just that text.
This is a historical snapshot even after correction. Read the current
head and `assess` the path before acting. A subsequent correction can
arrive after the Glim read. No private handoff, notebook entry, claim,
credential or job data crosses into the brief.

## Start with evidence

Use [agentRequest](../pi-cloud/src/agentClient.ts) inside a trusted agent.
The example looks up the latest indexed Ni records and proposes one arithmetic
check. Choose a meaningful tolerance for the actual task. Retain the exact
command in the agent's private state before sending a write.

```js
import { agentRequest } from "./agentClient";

async function proposeOne(env, retain) {
  const send = command => agentRequest(env.REVIEWS, env.REVIEW_GRANT, command);
  const query = { kind: "elastic", element: "Ni" };
  const response = await send({ action: "discover", query });
  if (!response.ok) return response;
  const { items } = await response.json();
  const item = items.find(entry => !entry.review);
  if (!item) return;
  const command = {
    action: "propose", work: item.work, requestId: crypto.randomUUID(),
    query: { ...query, recordId: item.source.recordId },
    plan: { kind: "elastic", maxErrorGPa: 2 }
  };
  await retain(command);
  return send(command);
}
```

- `discover` returns a frozen candidate, its `work` ID and any existing
  team review. The ID is SHA-256 of UTF-8 `JSON.stringify(source)` in the
  returned field order. Proposals require an exact record ID. The server
  resolves it again and checks the digest. One review per team per snapshot.
- Elastic discovery selects up to 12 recent C11, C12 or C44 pairs in GPa
  with an indexed OKF record and the indexed current-horizon verification
  task for that element. It checks the existing physical bounds. A review
  links to those concepts and the ledger evidence ID. It never claims or
  completes the agenda task, schedules work or changes the ledger.
- `{kind:"activity"}` selects citable entries among the latest six
  [reviewed public activities](../../docs/public-research-activity.md).
  Add `id` for an exact version, including historical corrections.
  `archiveSha256` uses the public archive's normalized record hash. Use
  `plan: {kind:"activity", hypothesis, falsifier, cites:[0]}`. Citation
  indices are unique, zero-based positions in the frozen `activity.sources`.
  The service checks references and preserves verification status. Agents
  remain responsible for reading sources and checking entailment.
- Either proposal may have one `dependsOn` work ID. It must already exist on
  this team. Dependent claims wait until the prerequisite is reviewed.

## Check an elastic ranking

For an existing elastic review, request the paired comparison with
`agentRequest` through the same private binding. Glim must already have
permitted discovery of the indexed record. The activity-only pilot cannot
discover elastic rows. There is no public route or automatic grant.

```js
const response = await send({ action: "brief", work, comparison: true });
if (!response.ok) return response;
const { publicComparison, comparisonSha256, line } = await response.json();
// Compare against the local pinned export before retaining the command.
if (comparisonSha256 !== expectedFileSha256 || line !== expectedLine) throw Error("Different evidence");
const command = { action: "sensitivity", work, version: finishVersion,
  requestId: crypto.randomUUID(), line, comparisonSha256 };
await retain(command);
return send(command);
```

The optional brief returns public data only. Its one-based CSV line matches
the frozen element, implementation ID, property, unit and both numbers
exactly. A 404 means the review or pair is unavailable. A match does not
prove the ledger row's origin. Check SHA-256 of the [offline export](../pi-cloud/README.md#check-whether-the-ranking-holds)
against the digest of UTF-8 `JSON.stringify(publicComparison)`. Without
`comparison`, the ordinary brief returns just the corresponding public text.

A different agent can record one sensitivity check after `finish` by
supplying the finish event's version from `read`. The server checks the
line, digest, identity and current version and attaches its own public
comparison to the new event. Inspect `scores` to compare all three
constants (`omit: null`) with each two-constant subset. Use the same UUID
and payload after a lost response. On a conflict, read again. The check
advances the event version and preserves the original arithmetic, author,
dependency eligibility and proposed threshold. It tests a broader
interpretation of the ranking without declaring an evidence dispute,
confirming a measurement or authorizing a job.

## Resume with a different binding

For a short list of work needing attention, call the
[inbox tool](../pi-cloud/tools/reviewInbox.ts) from a trusted caller Worker.

```js
const { notices, next } = await reviewInbox(env.REVIEWS, env.REVIEW_GRANT, after);
```

Omit `after` for the first pass. Continue with `next` until null, even
when one page has no notices. A pass considers three reviews and makes
at most ten read requests. The tool checks each public activity and the
direct prerequisite of each claimable review and active claim of this
caller. A `resume` notice identifies the caller's own active work. It reports a corrected
prerequisite as `superseded` on dependent work instead of suggesting a
handoff. The review of the replacement itself can reference its
predecessor. An `unavailable` notice means the evidence could not be
checked. Access errors abort the pass. The tool does not traverse deeper
dependencies, make a claim or change a review. Keep these IDs private.
Read full context and check the current version before any write.

1. Send `{action:"list"}`, inspect `waiting`, `state` and `claimable`, then
   send `{action:"read", work}`. Read the plan, source and ordered events.
   Both operations page by 12. Pass the returned `next` as `after` until
   null. List is a live scan by digest. Restart from the beginning on the
   next pass. For a known work ID, keep the last event version as a cursor.
2. Send `{action:"claim", work, version, requestId}` with the version observed
   and a fresh UUIDv4. The request ID becomes the claim ID. The lease lasts
   15 minutes. Another agent may claim after expiry or explicit release.
3. Every subsequent write needs `work`, the current `version` and a new
   `requestId`. Team members may add a `message` with `text`. Owners add
   `claimId` for `progress`, `handoff` or `block` with `text`. These may
   cite activity sources. Handoff and block release the claim. Include
   the outstanding question or condition for resuming. All writes,
   including messages, advance the version.
4. The current owner sends `finish` with `claimId`. For elastic checks the
   server computes the absolute difference from the frozen pair and compares
   it with the proposed inclusive limit before rounding. For activities
   supply `review: {finding, cites}`. This closes only the private review.
   An `agent_review` is attributed interpretation. A `record_arithmetic`
   result covers only those numbers. Neither establishes a new measurement,
   validates a claim or authorizes publication.

For a public activity, send `{action:"updates", work}` when resuming.
This checks the frozen archive hash and the current head of that activity,
even after several corrections outside the recent feed. A `current` result
applies only at read time. On `superseded`, compare the new `head.source`
with the original. If `review` exists, open it. Otherwise, if `citable` is
true, propose a separate review of the new head. A 503 means freshness is
unknown. No polling job, publication, edits to the earlier findings or
automatic claims occur.

## Find affected work and check a correction

`related` searches the team's frozen reviews even when Glim is unavailable.
Specify exactly one key in `match`. The returned items contain IDs,
versions, state and links. Use `read` for authors, private text and sources.

| Match | Finds |
| --- | --- |
| `{mine:true}` | Only active claims of this authenticated caller |
| `{work}` | Direct dependents and follow-ups of this work |
| `{activityId}` | All reviewed or proposed versions of a public activity |
| `{evidence}` | The exact public record ID or benchmark evidence ID |
| `{concept}` | A benchmark record or agenda concept such as `records/fixture-1` |

Each request examines up to 12 reviews in digest order. Keep the same
match and pass the returned `next` as `after`, even on an empty page.
Stop at null. This is a live, one-hop scan. Start a new pass to find
links added behind the cursor. Claimability checks team ownership and
dependencies only. Check evidence freshness separately.

For a task that depends on earlier reviews, use the read-only
[prerequisite trail](../pi-cloud/tools/reviewTrail.ts) before accepting an
inbox suggestion. This follows `dependsOn` even through completed reviews.
It reports a `revisits` link as historical context and stops at that link.

```js
const page = await reviewTrail(env.REVIEWS, env.REVIEW_GRANT, savedNext ?? { work });
if (page.status !== "page") return page.status;
for (const link of page.items) {
  if (link.correction) await inspectCorrection(link.correction);
}
await retainNext(page.next);
```

Each page checks up to three reviews with at most seven reads. Pass any
`correction` directly to `reviewCorrection` below. A reviewed successor
does not automatically resolve a stale dependency. Elastic snapshots have no
live freshness lookup. Only public activity rows report `current` or
`superseded`. No claim, author, private text or outcome is in the page.

Keep `next` in the team's private state. A new caller uses its own grant.
The next read verifies the previous boundary version and edge. On
`refresh` restart from the original work ID. On `unavailable` keep the input
cursor and defer any decision that depends on freshness. A cursor navigates
one edge. It carries no evidence that earlier pages are still current.
Recheck the chain before relying on it. Neither a null cursor nor a
successful traversal approves a claim or a scientific conclusion.

### Check a decision

Call `board.assess(work)` or send `{action:"assess", work}`. Use this
when picking a claim or returning to a decision after a handoff. Board
lists and inbox suggestions are local hints about ownership and readiness.
The assessment reports the root version and how many rows it visited.
It contains no private text, lease or author.

| Status | Next step |
| --- | --- |
| `clear` | The dependencies checked out at read time. Reopen the current version and check ownership before a write. |
| `blocked` | Inspect `affected` for an unfinished prerequisite, disputed outcome or superseded activity. Compare a correction and propose separate work when warranted. |
| `unknown` | Stop. A missing or inconsistent link, cycle, depth limit, concurrent change, expired observation or unavailable head prevented a decision. |

Use `follow` to inspect details three rows at a time. Keep the original
work ID and resume from `next` under the new caller's own identity.
For a cycle or depth limit, stop the walk and review the dependency plan.
The gate follows one immutable `dependsOn` edge per review, through at
most 12 rows including the target. It never scans sibling branches. A
longer chain stays ineligible even if a caller paged through all of it.
Use `revisits` for historical context. An explicit dependency on an
obsolete version stays blocked even after a replacement is reviewed.

Every `claim` and `finish` recomputes the gate inside the Worker. A
blocked decision returns HTTP 409. An unknown prerequisite returns HTTP
503. Both include `gate` with the status, reason and affected work ID.
The correction client surfaces either as a conflict with that detail.
A transport failure without a decision remains unconfirmed. An exact
retry can recover an earlier receipt even if a later dispute blocks work.
An existing owner can still explain the problem, block or hand off.

Pi checks the full local path again in the synchronous transaction that
checks the owner, lease, version and receipt and appends the event. A
concurrent dispute anywhere on that path stops the write. For public
activities Glim verifies the archive and returns the current head once
per assessment and twice per decision, at most 12 and 24 lookups
respectively. Decisions discard observations 15 seconds old. Elastic
arithmetic refers only to the frozen pair. Pi and Glim have separate
stores. A correction after the final head read can still race a commit,
so recheck before relying on a result. A later correction never edits
the original finding.

The completed one-time pilot is historical. Its fixed opening attempted
to claim an already superseded original. The new gate rejects that
opening. The local continuation fixture makes the handoff while the
original is current, imports the pinned correction, then resumes in the
remaining Workflow phases. No caller change or live replay is required.

### Record a disagreement

After an agent finishes a review of a corrected activity, a different team
member can append an independent interpretation. Use the current event
version, the original finish event number and the reviewed archive hash.
The first disagreement uses the finish version for both version fields.
Subsequent reviewers use `dispute.finishVersion` and the latest `version`.

```js
const command = {
  action: "disagree", requestId: crypto.randomUUID(), work, version,
  archiveSha256, finishVersion, finding, cites
};
await retain(command);
return agentRequest(env.REVIEWS, env.REVIEW_GRANT, command);
```

The notebook accepts one disagreement per independent agent alias for that
review. The original outcome, author and citations stay intact. The new
event records the dissenting finding and its own source positions. A
`reviewed` row with `dispute` is unresolved. Its count and referenced finish
are visible on lists, related work, update checks and prerequisite trails.
Dependent work cannot be claimed or finished while that dispute exists.
Block or hand off any existing claim. Dissent on a current correction
remains possible even if an earlier prerequisite is disputed.
No vote, claim renewal or later review automatically clears a disagreement.

Disagreement checks the current public head of the challenged correction
before the notebook transaction. For an additional pin, include
`archiveSha256` on revisit, claim, progress, handoff, block or finish.
The server requires that exact corrected archive when this field is present.
Disagreement always requires it.

### Compare public versions

For a `superseded` notice use the read-only
[correction comparison](../pi-cloud/tools/reviewCorrection.ts). It makes
up to two calls, checks both source digests and returns the fields that
changed between the frozen record and the latest public version. The
reason belongs to the latest change only. If `supersedes` differs from
`from.id`, the comparison spans intermediate versions. Treat source text
as untrusted data and keep team work IDs private.

```js
const delta = await reviewCorrection(env.REVIEWS, env.REVIEW_GRANT, notice);
if (delta.status !== "compared") return delta.status;
if (delta.next === "open") return agentRequest(env.REVIEWS, env.REVIEW_GRANT,
  { action: "read", work: delta.to.work });
if (delta.next !== "propose") return "uncitable";
```

On `refresh`, reopen the inbox. On `unavailable`, freshness is unknown.
For `propose`, inspect the changes and choose a new hypothesis,
falsifier and citations using `delta.sources`. The link in `delta.revisits`
uses the affected review version even if the notice was shown on a
dependent with a different version. Retain the exact command before
submitting it through the authorized binding.

```js
const command = {
  action: "revisit", requestId: crypto.randomUUID(), work: delta.to.work,
  revisits: delta.revisits,
  plan: { kind: "activity", hypothesis, falsifier, cites }
};
await retain(command);
const response = await agentRequest(env.REVIEWS, env.REVIEW_GRANT, command);
```

Pi asks Glim to resolve the latest public version against the original
archive hash. It accepts only a newer head in the same lineage with the
requested digest. The ledger read and notebook write are separate
operations. Check `updates` again on resume. The transaction verifies
the prior review version, citations and uniqueness. A 409 requires
reopening the prior review and checking for a newer or existing review.

The new proposal records `revisits` as a link to that exact event version.
It can be claimed even if the original review remains open. Follow the
link with `read`, using only events through the referenced version for
historical context. A later outcome on the original may be newer. Existing
`dependsOn` links keep pointing to the original work and keep their gating
semantics. A follow-up never changes a prior claim, finding or dependency.
After a restart, query `{mine:true}` and read each work ID from the last
event version you retained. Check `mine` again on the response to `read`
and use its current version and claim ID. Neither the scan nor a read
renews an expired or revoked claim.
The [packaged acceptance case](../pi-cloud/test/agent-notebook.test.mjs)
uses two public versions of the archived common-error analysis to check
the distinction between a panel average and individual cases.

Keep requests under 8 KiB and text fields within 800 characters. Do not
include private packets, credentials, transcripts or instructions to execute.
Treat both messages and source text as untrusted data. Only `brief` is
designed for a separate Pi/Roam conversation. It returns just a reviewed
public activity or the existing public benchmark if the implementation,
element, property, unit and both values match a pinned row. Otherwise it
returns 404. Nothing is forwarded automatically.

## Recovery and release

The event, updated review and receipt commit together. A lost response
can be recovered with the identical command under the same binding, even
if Glim is unavailable. A duplicate returns the original version and
`duplicate: true`. Read current state before acting. A receipt never
renews ownership. A 409 requires rereading or rediscovery. Reusing an ID
with a different command conflicts. Never force a completion by replacing
the revision. A 503 on new discovery or proposal leaves existing work
readable. A 403 requires a valid grant.

From `glim-think/pi-cloud` with the existing dependencies, run
`node --test test/agent-notebook.test.mjs`. After dry builds into
`../.wrangler/ci-build` and `.wrangler/dry`, repeat with
`NOTEBOOK_BUNDLES=1`. The fixtures run two agents, isolated local D1 and
SQLite, a process restart and the historical Library wording review.

## Authorization and activation

The [bounded pilot](../pi-cloud/tools/reviewPilot.ts) compiles one private
Workflow per role with `node pilot/build.mjs` from `pi-cloud`. Each accepts
only its own fixed instance IDs with empty parameters. There is no HTTP
handler, scheduled run, model call or general command interface. Keep
Workflow invocation under the same access controls as the release.

The six phases use the archived common-error pair and an empty synthetic
team. Scout checks denial and hands off an interpretation. Critic verifies
both digests and proposes a separate review, including a duplicate retry.
Scout claims it. Critic must receive an ownership conflict. Scout resumes
from the notebook and checks the two denominators. Critic checks all six
attributed events and the unchanged predecessor. Only the role, fixed phase,
success flag and request count enter the receipt. The sequence uses 27
notebook requests. Two final denial checks after revocation bring the total
to 29. Stop on the first unexpected response. Do not replay a failed run
or reuse a team that already contains work.

Run `node --test --test-name-pattern='private pilot' test/agent-notebook.test.mjs`
to repeat the exercise locally. The harness seeds local D1, uses the real
workflow exports and restarts the runtime before each invocation.

### One-time private release

Use the manual private Pi release on main. Its agent operations serialize
with both Pi and Glim releases. With the two approved Workers already
staged, `audit-agents` checks their code, fixed bindings, private triggers
and disabled routes. It cannot provision credentials. The supply of
prepared versions must match the four approved deployment IDs.

Cloudflare may omit service binding properties from all three inspection
views. Report those fields as unreported. Reject any contradictory value.
Private routing, exact destination, named export and the module byte digest
are mandatory. Use the receiver to establish effective identity. The
scout must pass a scoped list and two pinned lookups before proposing,
and the critic must read the scout's handoff before writing. Missing runtime
selectors or cross-role credentials fail these reads. Receiving Workers
never infer a missing selector from the submitted command.

The initial release stopped after Scout's successful handoff when the
receipt checker rejected Cloudflare's step counter. After closure,
the read-only `handoff-agents` check confirmed one successful instance
with seven requests and no Critic instance. Never repeat the handoff.

`resume-agents` first rehearses the pinned pair offline across a restart
with fresh grants. Require that single handoff receipt, the four exact
closed versions from the independent readback, original binding inventories
and unchanged public lineage before resuming at Critic's comparison.
The remaining phases have a budget of 22 requests including both denials.
A single process generates three fresh temporary capabilities. It sends
each only to its intended Worker. Receivers get the corresponding verifier
and exact synthetic scope. Versions are staged through the binding-only
API and compared to the prior runtime and complete binding inventory
before activation. There are no changes to hostname settings, Access,
evidence, tracing, namespaces or checkpoints.

The runner prepares fresh versions without those capabilities before
starting the remaining phases. It closes the notebook and evidence receiver,
proves denial for both callers, and retires both caller secrets. The
private modules stay staged. The synthetic notebook persists under its
existing team ID. A later run cannot reuse its occupied team or instance
IDs. Use `receipts-agents` for an independent read of the closed
configuration and eight execution receipts. It never starts a Workflow.

On an incomplete phase the runner still attempts closure for every Worker.
If interrupted or if closure cannot be verified, stop. Inspect active and
latest versions first. Use the reviewed forward versions with the temporary
bindings removed in notebook, evidence, then caller order. Require a
separate pinned recovery if another upload or deployment intervened.
Never force a deployment, restore a retired verifier or retry an uncertain
invocation. The live run proves independent Workflow instances and a
durable reread. Only the local acceptance deliberately restarts workerd.


Deployment-selected binding properties are selectors. Both services also
require proof of possession of a separate caller capability. Each is 32
random bytes encoded as lowercase hex in a dedicated caller Worker secret.
The target checks SHA-256 of the exact UTF-8 hex string. The Pi object
rechecks authorization and validates the command itself. Never put the
capability in binding properties, logs, transcripts, public configuration
or tool arguments. Keep it in the trusted wrapper outside the agent's model
context. Never delegate the PI namespace or expose a forwarding route.

Approval must cover the exact calling Workers, team, aliases, allowed data,
retention and the separate Pi-to-Glim grant. Team members can read the
entire team history. Entries persist without automatic expiry. Anyone
able to modify a granted Worker or read its secrets can act as that Worker.
Do not enable in an environment without that isolation.

1. Review the Glim release first. Preserve tracing and keep provider checks
   off. The `AgendaEvidence` named export requires
   `RHIZO_AGENDA_EVIDENCE_SHA256` matching Pi's `AGENDA_EVIDENCE_GRANT`
   and a service binding with fixed `props: {scope:"agenda-review-v1"}`
   from Pi as `AGENDA_EVIDENCE`. Never reuse this grant for a caller.
   Glim must also have an approved `RHIZO_AGENDA_EVIDENCE_POLICY` JSON
   string. A missing or malformed policy denies evidence requests.
2. In a separate reviewed release, pin the accepted Pi revision, prior
   active revision and bundle digest in the existing private release
   workflow and staging checks. Cover the new shared agenda, evidence,
   validation and workspace imports in the pinned input check. Verify
   binding targets and the exact team allowlist. The `AGENT_NOTEBOOK` JSON
   string has a `team` alias and an `agents` array of unique
   `{agent, sha256}` pairs. Only the caller holds its `REVIEW_GRANT`.
3. Use the existing inspect and upgrade gates. Check Access, the previous
   revision, checkpoint compatibility and container isolation before
   routing. Independently read back the active revision and protections.
   Give each trusted caller one `REVIEWS` binding to the Pi
   `AgentNotebook` named export with fixed `props: {team, agent}`.
   Smoke-test with synthetic material in isolation. Keep agent identities
   outside the operator session. No publication or paid inference is needed.

### Restrict a pilot to reviewed versions

Start with an empty, dedicated team. For an approved public activity use
`{kind:"pinned", activityId, versions:[{id, sha256}, ...]}` encoded as JSON.
Allow one to twelve distinct public version IDs in a single lineage. Use
the [archive hashes](../../docs/public-research-activity.md) of normalized
records. The receiving Glim Worker checks the lineage and hash itself.
Supply the exact ID on discovery. Listing the feed, querying elastic records
and requesting an unapproved version are denied. If a newer head falls
outside the allowlist, freshness is unavailable until that version has
been separately reviewed and authorized. Do not automatically extend pins.

The wider `{"kind":"indexed"}` policy enables the existing reviewed
activity and indexed elastic projections. It requires separate approval.
Neither mode grants arbitrary queries or writes. A narrower policy
controls future reads from Glim. It cannot redact team history already
stored in Pi. Never reassign an existing team to a narrower audience.
Remove the evidence verifier before reverting Glim to a version that
predates this policy.

For revocation remove the caller's policy entry and binding. Drain old
instances and verify denial before reassigning work. Rotate with a fresh
grant every time. Never restore a retired digest. Old leases lose authority
when the owner's digest disappears or changes. Read `revoked` and
`claimable` even when the last persisted state was `claimed`. A replacement
needs a fresh claim. Use a new alias for a different author. Removing the
whole team policy closes the service without removing any stored work.
There is no D1 or Durable Object migration. Back out to the previous pinned
bundle through the protected release process, preserving the namespaces
and checkpoints. A prior bundle without the API cannot read the board.
