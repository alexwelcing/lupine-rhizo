# Rhizo model operations

Open **Model console** in the private workspace at `/workspace/model-console`.
The route inspector shows configured profiles. Selecting one previews a route
without changing production or making a model request. **Check primary** asks
for confirmation before one potentially billable call. It sends a fixed prompt
with a 20-second timeout and no application retries. A successful response
establishes that the selected route answered that check. It says nothing about
media, proof batches or other models.

## Use the same profile in Pi, Pi Roam, the Worker and the evaluator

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

Private capture defaults off. Set `RHIZO_EVAL_CAPTURE=1` on the Worker to
sample allowlisted research inputs, replies and lifecycle fields. The private
CONFIG namespace holds batches for three hours. No public R2 object or
workspace chat is used. Records over 32 KiB are skipped intact. At five
minutes past each UTC hour, the evaluator requests only the previous closed
hour using internal authentication and the profile fingerprint. Mismatched
configuration, missing batches and more than 64 rows stop scoring. Quiet hours
do not reuse old results. KV is eventually consistent, so some events may be absent. The selected judge receives the sampled content.

Only aggregate scorecards flow to the ledger. The regression check needs
two comparable measured periods with the same judge. Until then its outcome
can be inconclusive. Weekly diagnostics read D1 and have no Git write access.
Local A/B datasets are built with `node --import tsx build-dataset.ts`
from the evaluation project. Offline fixture runs never contact a judge.

## Release boundary

The follow-up release for PR 240 is pinned to that merge on current main.
The release branch `release/rhizo-model-console-240` selects the revision
after both push checks pass. The job repeats Worker tests, compares the
active version and bindings, stages the new version, and checks private
access and public reads after switching traffic. It checks the pre-existing Access policy before switching. When the browser requires a human login, an authenticated readiness check renders the same page and reads the same data internally, returning only its status, mode, capture flag and revision. It restores the prior
version on verification failure unless another deployment has taken over.
It never runs SQL migrations, imports activity, changes billing, populates Pi
credentials or deploys GCP services. Future changes use the normal deployment
process. Existing Phoenix data and opt-in local analysis tools remain intact.

## Recover from provider outages

The private console reports GPT Image configuration and the latest daily attempt separately from the text probe. A configured key alone cannot establish access or credit. Update invalid provider credentials through Worker secrets. Resolve a billing refusal with the provider for the API project that owns the key. Keep credentials out of source, Actions logs and chat.

The Monday drain tries each eligible provider at most once per critique. An explicit authentication refusal, billing refusal or HTTP 429 skips that provider for the remaining batch. If every route refuses before generation, the cron records a failure and leaves the work pending. Timeouts and ambiguous failures require review. The optional Worker deployment probe uses a fixed prompt and may incur a charge. It neither processes pending critiques nor renders an image.

## Hourly deployment modes

Run **Deploy Glim Eval Cloud Run Job** on main. The default **inspect** checks configuration and aggregate activity without changing resources or requesting inference.

- **ledger** replaces the legacy Phoenix consumer with read-only monitoring. It uses only the internal Worker secret. It reads the last day's D1 evaluation count and compares stored scorecards. It requires a judged scorecard for the last closed UTC hour and a comparable earlier hour. It cannot produce new scores. The optional one-time ledger check runs the same gate.
- **pi** enables the private hourly judge only after a valid Worker profile, explicit capture and both Cloud Run Pi secrets are provisioned. A routing change makes prior private batches ineligible. The next comparison needs two matching judge identities.

Both deployments reuse the existing enabled scheduler, runtime identity and secret grants. They replace job bindings without deleting or rotating the underlying secrets. The gate returns 0 for a measured pass, 1 for a regression or operational failure, and 2 for insufficient evidence. Cloud Run marks nonzero outcomes unsuccessful. Inspect the logged status to distinguish missing evidence from an execution error.
