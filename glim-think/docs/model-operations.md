# Rhizo model operations

Open **Model console** in the private workspace at `/workspace/model-console`.
The route inspector shows configured profiles. Selecting one previews a route
without changing production or making a model request. **Check primary** asks
for confirmation before one potentially billable call. It sends a fixed prompt
with a 20-second timeout and no application retries. A successful response
establishes that the selected route answered that check. It says nothing about
media, proof batches or other models.

## Cloudflare agent traces

For recent evaluation IDs, run `npm run traces` from the Worker project after
signing in with `npx cf login`. The pinned Cloudflare CLI reads up to 50 D1
evaluations and shows linkable trace IDs, agent classes, times and actions.
`npm run traces -- "$TRACE_ID"` limits the query to one ID. This lookup
works independently of trace storage. A D1 ID alone cannot confirm ingestion.

Use the Worker workflow's `inspect-traces` operation on main to verify
the binding, destination and aggregate coverage. It reads one page of up
to 20 agent traces from the last 24 hours. An empty page is inconclusive.
The workflow never creates a dataset or modifies account settings.

For [Cloudflare Agent Tracing](https://developers.cloudflare.com/agents/runtime/observability/tracing/),
review the account dataset, sampling and [shared Observability charges](https://developers.cloudflare.com/observability/pricing/).
Keep the account default off. The only enabled override must be this
Worker with 10% effective sampling and Cloudflare as the sole destination.
Select `enable` under `agent_traces` in the deployment workflow. It checks
the policy and verifies private capture is off before attaching the OTLP
binding. Deployments preserve the current choice
by default. To stop sending, deploy with `disable`. A direct Wrangler deploy
from the base config omits the binding. Recheck the destination after any
account changes. The deployment check cannot prevent later routing changes.

Run `check-traces` separately to confirm delivery. It verifies the active
version, destination and capture setting, submits a single batch of 32
synthetic `invoke_agent` spans and polls for up to three minutes plus HTTP
time. A match requires a fresh trace ID, the same synthetic conversation
and zero model calls, tool calls or errors. Sampling can miss the whole
batch. An empty result is inconclusive. The inspector excludes these runs
from research counts. Neither operation invokes a provider or drains queues.

Query the seven-day trace store from a trusted terminal. Use the deployed
Worker's name as `WORKER` and a trace ID from the D1 lookup. The examples
print counts only. Raw API responses may include data from other services.

```bash
npx cf o11y agents traces list --service "$WORKER" --per-page 20 |
  jq '{traces:length, calls:([.[].llmCallCount] | add // 0), errors:([.[].errorCount] | add // 0)}'
npx cf o11y agents traces events "$TRACE_ID" | jq 'length'
```

Only marked research generations from known agents are eligible. The Worker
rebuilds run and model spans from timing, opaque IDs, fixed agent names,
recognized providers and models, token counts and status codes. It discards
raw errors, URLs, prompts, replies, tools and credentials. It skips workspace
chat and diagnostic calls. Automatic Workers tracing stays off because it
can include full URLs, storage keys and query text. No Phoenix relay or
private sample capture is required. Keep evaluation decisions in D1.

## Cloud-hosted pilot

The [private Cloudflare pilot](../pi-cloud/README.md) runs Pi Durable in a
SQLite Durable Object and starts Pi Roam in an isolated Cloudflare Container.
It uses an operator sign-in and a separate origin. Its deployment is disabled
by default. The steps below are for optional workstation clients.

## Connect a private client

The managed route uses Cloudflare Workers AI through the existing Worker
binding. DeepSeek V4.1 Flash 1214 handles primary text, workspace tool calls
and critiques. Gemma 4 26B handles evaluation. Each call can incur Workers AI
charges. The Worker uses the same chat adapter in process. The evaluator
uses the Pi SDK. Neither path needs a vendor key or a loopback HTTP call
from the Worker. The fast tier, Clef, explicit Workers AI choices and
separate media and proof services retain their roles.

1. On a trusted POSIX workstation, use Pi or Pi Roam 1.12.0 on the path.
   Use Node 22.19 or newer for Pi, or Node 26.15.1 or newer for Pi Roam.
   In a private terminal under `glim-think`, run
   `node scripts/pi-session.mjs pi` or `node scripts/pi-session.mjs roam`.
2. Enter the trusted HTTPS Worker origin without a path. Check it against
   the address of your existing private workspace. The client generates
   a random 256-bit secret locally and prints a pairing code derived from
   its SHA-256 digest. Only approve codes you just generated yourself.
3. In **Model operations**, open **Connect Pi or Pi Roam** and confirm
   the code. Return to the terminal and press Enter. For Roam, open the
   private login link locally. Keep that link and your terminal private.
4. Revoke the client in the same panel when done. Closing the launcher
   normally clears the temporary local profile and conversation state.
   Access on the server lasts until revocation, replacement or expiry.

Each approval replaces one client slot for one hour, with at most 24
completion attempts, one start per second, 128 KiB per request and 4,096
output tokens per call. Failed attempts can count. An in-flight call may
finish after revocation. D1 holds the digest, profile fingerprint and limits
in fixed, private `orchestrator_state` slots. Authorization and charging
the request against its allowance happen in one conditional update.
The only bearer routes are `GET /pi/v1/models` and
`POST /pi/v1/chat/completions`. No call may select an upstream URL,
execute server tools, submit images or authenticate to the workspace.

The launcher starts a fresh session, leaving existing Pi and Roam stores
alone. The secret is in the client process environment. Only run it on
a trusted device. Pi uses the native variable reference. Roam resolves
variables through a separate login shell, so its disposable local profile
uses a fixed `/usr/bin/printenv` command to read that variable. No command
comes from the service. Roam binds to loopback only. Hard termination can
leave a temporary directory containing private session state.

## Managed deployment

Set the non-secret `RHIZO_PI_ORIGIN` to the exact Worker origin at deployment.
The Worker rejects a mix of managed and external settings. Device approval
requires a current Cloudflare Access JWT, expected issuer and audience, the
named administrator and a same-origin JSON request. Development mode
disables the gateway. A service token cannot approve a human device.

Cloud Run stays in ledger mode while capture is off. A private deployment
selects `RHIZO_EVAL_MODE=managed`. Its existing internal credential
goes only to the configured Worker with redirects refused. It checks the
profile fingerprint and refuses private scoring when capture is off. When explicitly enabled, the
judge receives a separate 15-minute capability, limited to 192 attempts,
256 output tokens and one grant per closed UTC hour. It cannot call the
primary or use tools. A failed run cannot reserve the same hour again.

## Optional external Pi-compatible service

Use a compatible inference service approved for the data and capable of both
regular and streamed chat completions. The workspace route also needs tool
calling. [Pi Roam](https://github.com/earendil-works/pi/blob/v1.12.0/apps/roam/plugins/providers/README.md)
is a client of the endpoint. Its browser session cannot supply a server API key.

Keep a dedicated, private [Pi models.json](https://github.com/earendil-works/pi/blob/v1.12.0/packages/coding-agent/docs/models.md)
outside the checkout. The following example is inert. Replace the reserved
domain and model IDs with the approved service and its exact IDs.

```json
{
  "providers": {
    "rhizo": {
      "api": "openai-completions",
      "baseUrl": "https://gateway.example/v1",
      "apiKey": "$RHIZO_PI_API_KEY",
      "models": [{"id":"primary-text"}, {"id":"review-text"}]
    }
  }
}
```

The first model handles deep text, critiques and the default workspace
generation profile. An optional second model grades samples. With one model,
the same model grades its own output. Treat those scores accordingly.
Keep the literal environment reference in the file. Never commit a working
endpoint, provider key, sign-in state or private packet. Each installation can
use a different scoped key for the same service. No credential needs to cross
machines. The shared subset accepts one provider, one or two IDs and HTTPS.
Inline credentials, commands, extra headers and URL parameters are rejected.

1. From `glim-think/evals`, run `npm ci` and
   `npm run pi:check -- "$PRIVATE_PROFILE"`. This prints the configuration
   fingerprint without revealing the endpoint or spending tokens.
2. Use the same entry in Pi's agent configuration and the selected Pi Roam
   server's own configuration. Preserve unrelated settings. Run
   `pi-roam config check` on the owner host. Use the dedicated profile
   alone for the Rhizo runtime settings.
3. Bind the JSON string as `RHIZO_PI_MODELS` and the service credential as
   `RHIZO_PI_API_KEY` together in the Worker. Either setting activates
   exclusive Pi routing. Partial or malformed configuration fails closed.
   Old direct-provider keys cannot silently rescue a deep text call.
   Hand-selected Workers AI profiles and Clef remain available. Existing
   conversations pinned to a removed provider need a new explicit choice.
4. Confirm the console fingerprint matches the private file. Test the primary
   once before enabling queued work. No service entitlement is created by this
   switch. Direct vendor media, narration and proof-batch APIs remain separate.
5. Bind the same profile and the judge's own service credential under those
   names in Secret Manager, along with the existing `INTERNAL_TASK_TOKEN`.
   The manual Actions run uses its own repository secrets. Run the Cloud Run
   deployment only once the old scheduler and new service bindings are understood.
   It updates the same hourly job without invoking inference during deployment.

The Worker uses the compatible chat adapter for its existing streaming and
tool protocol. The evaluator uses the pinned Pi AI SDK. An explicit provider
or experiment pin outside the shared policy fails. Direct mode is restored by
removing **both** Pi settings together with capture disabled.

## Data flow and recovery

D1 stores initial heuristic scores even with tracing disabled. A low score
allows one quality retry on an unpinned response. The scheduled critique
reserves its attempt in D1 before generation and never retries for quality.
The console stores only result categories, IDs, latency and timestamps for
seven days. It displays up to twelve checks. KV propagation may briefly delay
history. Never replay a call solely because a receipt is late.

Only first-party production generations are eligible. Diagnostics, generic
coordination calls and experiments do not qualify. Measured hypothesis
stages require a named test and explicit measurements. Missing metrics
are omitted.

Private capture defaults off. Set `RHIZO_EVAL_CAPTURE=1` on the Worker to
sample allowlisted research inputs, replies and lifecycle fields. The private
CONFIG namespace holds batches for three hours. No public R2 object or
workspace chat is used. Records over 32 KiB are skipped intact. On its hourly
schedule, the evaluator requests only the previous closed
hour using internal authentication and the profile fingerprint. Mismatched
configuration, missing batches and more than 64 rows stop scoring. Quiet hours
do not reuse old results. KV is eventually consistent, so some events may be absent. The selected judge receives the sampled content.

Only aggregate scorecards flow to the ledger. The regression check needs
two comparable measured periods with the same judge. Until then its outcome
can be inconclusive. Weekly diagnostics read D1 and have no Git write access.
Local A/B datasets are built with `node --import tsx build-dataset.ts`
from the evaluation project. Offline fixture runs never contact a judge.

## Release boundary

The managed release is pinned to reviewed PR 242 on current main after both
push checks succeed. The Worker workflow checks the existing Access policy,
stages a version and compares all bindings. Only the revision and expected
Worker origin can change. After switching, it checks anonymous denial,
private readiness and public reads, then uses Pi for two short streamed
requests with a fixed prompt. A failed verification restores the prior
version unless another deployment has taken over.

## Recover from provider outages

At 06:00 UTC the Worker draws a decorative six-second lattice loop for
the preceding UTC day and stores it in R2. The scene varies by date and
represents no scientific measurement. The optional GPT Image route remains
separate. `recover-daily` runs only with the lattice renderer, targets the most
recently due date and checks delivery through the public artifact route.
It records a separate manual heartbeat and retains any earlier failure.

The private console reports GPT Image configuration and the latest daily attempt separately from the text probe. A configured key alone cannot establish access or credit. Update invalid provider credentials through Worker secrets. Resolve a billing refusal with the provider for the API project that owns the key. Keep credentials out of source, Actions logs and chat.

The Monday drain tries each eligible provider at most once per critique. An explicit authentication refusal, billing refusal or HTTP 429 skips that provider for the remaining batch. If every route refuses before generation, the cron records a failure and leaves the work pending. Timeouts and ambiguous failures require review. The optional Worker deployment probe uses a fixed prompt and may incur a charge. It neither processes pending critiques nor renders an image.

## Hourly deployment modes

Run **Deploy Glim Eval Cloud Run Job** on main. The default **inspect** checks configuration and aggregate activity without changing resources or requesting inference.

- **ledger** replaces the legacy Phoenix consumer with read-only monitoring. It uses only the internal Worker secret. It reads the last day's D1 evaluation count and compares stored scorecards. It requires a judged scorecard for the last closed UTC hour and a comparable earlier hour. It cannot produce new scores. The optional one-time ledger check runs the same gate.
- **managed** uses the Worker binding after explicit capture is enabled. It requires only the existing internal Worker credential.
- **pi** enables the external private hourly judge only after a valid Worker profile, explicit capture and both Cloud Run Pi secrets are provisioned. A routing change makes prior private batches ineligible. The next comparison needs two matching judge identities.

These deployments reuse the existing enabled scheduler, runtime identity and secret grants. They replace job bindings without deleting or rotating the underlying secrets. The gate returns 0 for a measured pass, 1 for a regression or operational failure, and 2 for insufficient evidence. Cloud Run marks nonzero outcomes unsuccessful. Inspect the logged status to distinguish missing evidence from an execution error.
