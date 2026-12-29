# Private Pi on Cloudflare

This is a single-operator pilot. It ships with no domain, Workers.dev route,
preview URL or automatic activation. The existing Rhizo Worker and optional
workstation pairing stay independent.

At `/rhizo`, a named Cloudflare Access operator can chat with Pi or open the
stock Pi Roam application. Both use the shared Rhizo Workers AI adapter, with
the primary model pinned. The two applications keep separate conversations.
The hosted Pi interface is text chat. The terminal coding CLI remains a
separate workstation client.

An [optional Google Cloud route](google/README.md) is disabled by default.
It adds a separate model in Roam only after a reviewed private release.
The normal chat, critiques, evidence services and agent grants stay separate.

## Review a public benchmark

In an empty chat at `/rhizo`, expand **Review evidence** and choose a study
before drafting. The two elastic comparisons use C11, C12 and C44 in GPa
from the same pinned revision of `nist_benchmark.csv`.

| Material | Foiles-1986 | Mishin |
| --- | --- | --- |
| Nickel (default) | [Rows 157–159](https://github.com/alexwelcing/lupine-rhizo/blob/0add92a7833e70d7b08d7fbbbdfc97d6758a1453/nist_benchmark.csv#L157-L159) | [1999, rows 177–179](https://github.com/alexwelcing/lupine-rhizo/blob/0add92a7833e70d7b08d7fbbbdfc97d6758a1453/nist_benchmark.csv#L177-L179) |
| Copper | [Rows 57–59](https://github.com/alexwelcing/lupine-rhizo/blob/0add92a7833e70d7b08d7fbbbdfc97d6758a1453/nist_benchmark.csv#L57-L59) | [2001, rows 77–79](https://github.com/alexwelcing/lupine-rhizo/blob/0add92a7833e70d7b08d7fbbbdfc97d6758a1453/nist_benchmark.csv#L77-L79) |

Each brief averages absolute prediction errors before rounding. This only
compares the tabulated rows within one material. The server matches the
entire public brief before saving or sending a benchmark. Reopening uses
the saved snapshot. Older entries without a material label remain nickel.

### Check whether the ranking holds

For copper, Mishin-2001 has the lower mean absolute error on the three
constants (1.158 versus 1.645 GPa). Remove C12 from both series and
Foiles-1986 has the lower mean (1.091 versus 1.136 GPa). The table shows
every paired omission. For nickel the lower mean stays with Mishin-1999.
These are sensitivity checks on a [historical export](../../docs/ribbon-sprint/00-preregistration.md).
They give no estimate of current ledger coverage, sampling uncertainty or
performance on a new specimen. Keep each material and reference set separate
from other tests, including DFT and generated support data.

Use **Download public comparison (JSON)** to save just the tabulated
evidence and derived scores. To reproduce its exact bytes offline, run
`node tools/elastic-comparison.mjs Cu > copper.json` here with Node 26.
Use `Ni` for nickel. The command checks the pinned CSV hash and each line
including implementation ID, pair style and DOI. Shallow checkouts or
archives missing the Git object must have the exact CSV bytes. Decimal
inputs are preserved as strings. The scores use unrounded binary64 errors.
SHA-256 of the compact UTF-8 file is the [agent notebook citation](../docs/agent-notebook.md#check-an-elastic-ranking).
No chat, team data, hypotheses or observations are included.

### Audit a negative replay

Choose **FCC lattice replay** for the [published FCC-ALLOY-01 study](https://github.com/alexwelcing/lupine-rhizo/blob/7bb1684d64dd654eb5e7996e0189f956217203ab/replication/alloy-lattice/README.md).
Read each pair from left to right, first adding Cr, then Fe. A negative
change means the absolute lattice gap shrank. MACE-MPA-0 medium moves
farther from VASP and closer to OpenMX on the second step. No model has
two increases against both references at the published means. These
calculations cannot isolate the effect of adding a species.

**Use the replay question and falsifier** starts an editable private draft.
It leaves the observation blank. This is a retrospective audit. Saving,
reopening, downloading the public work packet or copying its brief for
Roam makes no model call. The public packet always represents that pinned
study. It excludes private corrections, reviewer identities and advice.
The [agent workflow](../docs/agent-notebook.md#audit-the-fcc-alloy-replay)
uses the same bytes. Nothing imports them into Glim automatically.
Before citing it, check the [Library correction history](https://library.lupine.science/evidence/#fcc-alloy-01)
or inspect its [public catalog](https://library.lupine.science/data/evidence.v1.json).
The workspace never fetches that catalog or replaces the archived inputs with it.

### Save a decision first

Enter a hypothesis and the specific result that would falsify it. For example,
predict that a potential will stay within a chosen C44 error tolerance on a
separate strain series and specify the error threshold in GPa. This is a
proposed test. If an observation already exists, enter it separately with a
source or run reference. **Save without Pi** stores this human entry, the
public benchmark snapshot and its source links in the signed subject's chat.
No model or Roam startup is required.

**Request Pi critique** optionally uses one metered attempt. It sends the
public snapshot, hypothesis and criterion. Keep private information out of
those fields. Observations, source fields and follow-ups stay out of the
request. An interrupted attempt is never replayed. Advice is displayed
separately and has no effect on the human record or research status.

Append up to 12 proposed checks or sourced observations, including in older
decision threads and after failed critique. Entries are immutable. Sources
are human-supplied references and are neither fetched nor verified. The
existing notebook reads both decisions and earlier notes without migration.

### Continue with a chat instead

**Send comparison to Pi** uses one ordinary turn. After the reply, write
a next check and what would change your choice. **Save final note** records
one immutable private note with that first turn. Open **Saved research notes**
to browse private previews in groups of 12 chats, newest chat first.
Choose a preview to reopen its full note, evidence and answer. Use
**Return to current chat** to resume the latest conversation. Browsing
makes no model calls and does not start Roam. Drafts stay in page memory when you switch chats and disappear on reload. Notes stay out of model context and public research activity.
Neither the answer nor the note establishes evidence or changes a status.

For a separate critique, **Copy public brief for Roam** copies just the
fixed public evidence and question. Open Roam and paste into a new conversation.
Copying does not start the container or invoke a model. Roam history
still needs its own save and stop.

## What survives a restart

- Pi runs [Pi Durable](https://github.com/earendil-works/pi/tree/v1.12.0/packages/durable)
  1.12.0 inside a SQLite Durable Object. A server-selected thread number
  namespaces its tables. An operator can read earlier threads from another
  authenticated device. Duplicate request IDs return the saved answer. Pi
  never replays an interrupted model request. Start a new thread after a
  failed or interrupted turn or after 24 turns. The underlying harness is
  experimental. Review stored-format changes before upgrading.
- Roam needs Node, child processes, local sockets and files. The second
  Durable Object starts its own [Cloudflare Container](https://developers.cloudflare.com/containers/)
  on demand. Opening it obtains a one-use local owner sign-in through the
  private control port. The browser handles the fragment and stores its
  Roam session. Treat the entire origin and its browser storage as private.
- Return to `/rhizo` and choose **Save and stop** after the last answer.
  Roam also attempts to stop at 30 minutes or the opening Access token's
  expiry, whichever comes first. A clean stop closes the session workers.
  The controller replaces its previous SQLite checkpoint atomically only
  after the supervisor validates the stopped stores. A fresh container
  restores those stores before accepting traffic. The cap is 16 MiB with
  one server store and up to 63 worker stores. Uploads, scratch files,
  installed plugins, settings files, logs and vault material are excluded.
- A crash, unclean stop or failed checkpoint can lose Roam work since the
  last save. Check the last saved time. Restoring after interruption needs
  an explicit operator action. A corrupt snapshot blocks startup. This is
  a pilot for disposable conversations. Keep important work, credentials
  and private research packets out of it. Conversations and saved checkpoints
  remain in private object storage without automatic expiry.

## Isolation and cost

Use a dedicated origin protected on every path, including WebSocket upgrades.
The Worker checks the exact HTTPS origin and verifies the Access JWT, issuer,
audience, named email, subject, application type and expiry. A signed subject
change opens separate storage. Requests that can change state require the
same browser origin. The proxy sends an allowlist of headers to Roam and
keeps Access assertions and cookies outside the container.

The image requests a non-root user. Cloudflare's Durable Object scheduling policy can grant root-equivalent capabilities inside the VM. Treat the whole VM as untrusted and enforce access, network isolation and inference limits outside it. The device policy disables
third-party plugin sources and limits provider creation to the listed
profile. Roam has owner controls and file access within the isolated
container. Never give it host mounts, Worker secrets or service credentials.
The harmless fixed printf command in the device profile supplies a required
non-secret placeholder. It cannot authenticate to any service. The container
starts with public Internet disabled. Its only model destination is a
[private HTTP interception](https://developers.cloudflare.com/containers/configuration/outbound-traffic/)
checked against the live generation and deadline. Both apps strip tool
definitions before inference and refuse tool responses. Calls have a
4,096-token output ceiling, a 128 KiB message limit, one start per second
and 24 starts per rolling hour per app and signed subject. Failed calls
can consume allowance. Roam can initiate further attempts within that cap.
The Worker buffers each text completion before delivering it.

Workers AI, Durable Objects and Containers may incur charges. Reopening
Roam can start another metered interval. This is no account-wide spending
cap. Review the [Containers plan and rates](https://developers.cloudflare.com/containers/platform/pricing/)
before activation. No Phoenix, public bucket or individual model key is used.

## Local verification

Use Node 26.15.1, Docker with BuildKit and Chrome. Set `CHROME_BIN` to a
Chromium executable if needed. Install the parent Worker's dependencies
for the shared model adapter. From this directory run

```sh
npm ci --prefix ..
npm ci
npm run check
npm test
npm run test:storage
npm run test:roam
npm run build
```

The Worker tests run real workerd SQLite objects with a local JWT issuer
and simulated inference. Playwright Core drives the installed Chrome through
the Worker for both successful and failed critique. The offline Docker test first boots the locked
image and exercises owner sign-in and recovery. It then uses a separate
test image that admits one diagnostic plugin, sends a fixed prompt and
continues the same conversation after restoring the checkpoint. The image
build excludes the plugin. The build script performs a Wrangler dry run.

### Acceptance without inference

Run `node --test --test-name-pattern="zero inference" test/worker.test.mjs`
from this directory with the dependencies above. The browser uses a local
synthetic Access issuer and isolated SQLite. It runs once without an AI
binding and again with a counting mock. Both runs block unexpected HTTP
requests and require exactly one proposal and one append. The mock must
receive zero calls.

For a future real sign-in check, use an authorized, isolated test pilot with
an empty disposable notebook and inactive Roam. Stop if the test identity
or separation from production is uncertain. Signing in and opening the page
alone cannot establish persistence. Saving leaves durable records.

1. After normal sign-in, allow only the console GET and same-origin status,
   propose, append and notes POSTs. Block all other pilot requests before
   interaction. Do not capture cookies, assertions, request bodies or traces.
2. Choose copper. Enter a clearly synthetic hypothesis and rejection rule,
   then **Save without Pi**. Verify there is no observed result yet.
3. Append a synthetic observed result with a synthetic run reference.
   Reload and reopen from **Saved research notes**. Check the original
   hypothesis, source links and separate human observation.
4. Require zero inference attempts and no Roam starts. Record only the
   revision, time, path counts and pass/fail. Stop on any unexpected request.
   Skip this check if only the production notebook is available.

## Activation boundary

This requires a new Worker with two SQLite object classes, a container
application and a dedicated Access application. Configure a private origin
and Access policy before adding a route. Set the exact origin in
`PI_CLOUD_ORIGIN` and supply `CF_ACCESS_TEAM_DOMAIN`, `CF_ACCESS_AUD` and
`ADMIN_EMAIL` for that application through private deployment settings.
Use an independent Access audience. Do not share the existing workspace
origin with the Roam owner application.

Before real use, confirm anonymous denial across the entire origin, perform
a named sign-in, verify the hosted WebSocket and outbound interception,
and repeat the two-turn cold restore with synthetic text. Verify cost and
checkpoint size before widening access. To withdraw the pilot, save and
stop Roam and remove the dedicated route. Retain the private namespaces
for recovery. Keep the production Rhizo release process separate.


### Private staging

The private release workflow checks the merged runtime in #300 and refuses
changes to its inputs. It uses the original parent dependency manifests from
#244 in the temporary runner checkout and checks the compiled
Worker against the pilot bundle digest before staging or activating.
It also replays the twelve pinned inputs from #299 and checks the public
work packet against its reviewed digest before cloud operations. A
future runtime upgrade requires a reviewed revision and digest update.
Manual runs on main default to read-only inspection. The stage action
does not enable a hostname. If the deployment identity cannot read
the Containers API, the first stage provisions only the Worker and its two
SQLite namespaces. The second stage requires a Containers-enabled token.
No requests can reach the pilot through a public route during this step.

The workflow requires the dedicated `RHIZO_PI_CLOUDFLARE_TOKEN` repository
secret. Keep it limited to the pilot account. Never log Wrangler's raw output
or the access application
inventory. Activation is an explicit separate operation. It checks for a
Containers application attached to RoamBox, creates or checks a dedicated
self-hosted application using the named workspace policy, installs the
four identity settings as Worker secrets and only then enables the hostname.
Preview URLs stay off. An unexpected challenge on any checked path triggers
a rollback to a disabled hostname.

For an existing dedicated policy, use the pilot-specific Worker editor,
Workers metadata read, Containers write and Access apps and policies read.
Only creating a new Access application would require Access write permission.
An empty app list cannot
establish an authorized operator. If a workspace has multiple named users,
the private `RHIZO_PI_ADMIN` secret can select one of those addresses.
Prefer the existing single-operator policy. Never send these values in chat.


### Upgrade the active pilot

Run **inspect** first. Read the revision, routing and anonymous challenge
receipt even if the subsequent Access or container inventory fails. Resolve
missing permissions through the scoped deployment identity before proceeding.

**Upgrade** is for the active #288 pilot only. Both inspection and upgrade
require a single serving version at 100% with the expected runtime and
closed agent grants. Upgrade verifies the existing
dedicated policy, isolation and challenges before closing the hostname.
Expect a brief interruption while the standard private stage and activation
steps run. The upgrade requires the same dedicated policy and operator after
staging. A failed preflight leaves routing untouched. When a closure still reads
as enabled with previews off, at most two further reads check the result.
The check never repeats the write. An ambiguous result stops the release.
If a later step fails, inspect again. For an offline previous revision
repeat **stage**, then use
**activate** only with the verified full #300 revision. Never enable a route
manually. Run **inspect** again to confirm the serving revision and challenges.

This release leaves [agent reviews](../docs/agent-notebook.md) and
[Google](google/README.md) disabled. It refuses Google settings or a
federated credential before closing the active hostname and again before
activation. The optional Google profile is built for the isolated container
test only. Enabling it needs a separate review of the image, bindings,
project, identity and maximum spend.

The [private packet readiness checks](GOOGLE-READINESS.md) verify a
disabled manifest and exercise two simulated signed Workflow callers against
the pinned bundle. The release runs no live Google check, caller deployment
or agent Workflow. Any identity-only rollout needs its own reviewed pin
and express approval.

The release checks reject an existing agent grant, a new service binding,
changes to SQLite namespaces or a change in the Roam checkpoint code.
Inspection compares the public Glim health revision with its Worker metadata.
If backout is needed, inspect first, keep both namespaces, and review a
reverse pin to the #288 runtime and its prior digest only if no new records
could have been saved. The prior client cannot interpret the FCC replay.
If those decisions may exist, use a reviewed forward fix that preserves the
evidence snapshot, authorship and original finish versions. Do not
reset storage or loosen Access. A later reviewed activation requires separate per-caller
authorization and a dedicated read grant from Pi to Glim.
