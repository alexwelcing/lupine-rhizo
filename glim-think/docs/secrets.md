# glim-think deployment secrets

`wrangler.toml` must not contain production runtime values in `[vars]`. Put the values for enabled features in Cloudflare Worker secrets (or bind them from Cloudflare Secrets Store) before deploying `glim-think-v1`.

Cloudflare Worker secrets are encrypted and are not overwritten by `wrangler deploy`. If the Worker is recreated, re-run the same `wrangler secret put` commands.

## Required production secrets

### Model and provider credentials

- `OPENAI_API_KEY`
- `ANTHROPIC_API_KEY`
- `GOOGLE_API_KEY`
- `ZAI_API_KEY`
- `HF_API_KEY`

For [managed Pi](model-operations.md), deploy the exact HTTPS Worker origin
as `RHIZO_PI_ORIGIN`. The existing AI binding authorizes inference. Only the
alternative external mode uses `RHIZO_PI_MODELS` and `RHIZO_PI_API_KEY`. Only direct mode requires Anthropic or OpenAI for weekly
critiques. A configured provider still needs active account access.
The authenticated `GET /ops/llm-selftest` exercises the critique provider and can incur charges.

The daily illustration uses an in-Worker lattice renderer with no provider key.
Set `DAILY_VIGNETTE_RENDERER=gpt-image` to opt into paid daily generation.
That option, custom animations and narration require `OPENAI_API_KEY`. Model animations
use [GPT Image GIF output](https://developers.openai.com/api/docs/guides/image-generation#generate-animated-gif-output)
with `gpt-image-2.6-flare` by default. An `OPENAI_IMAGE_MODEL` override must
support GIF output. Existing MP4s remain readable. [Realtime narration](https://developers.openai.com/api/docs/guides/text-to-speech)
produces a WAV file. The managed hourly job retains only the existing
`INTERNAL_TASK_TOKEN` reference and obtains a scoped, temporary judge grant
when private capture is enabled.
Switching judges requires two comparable runs before the gate can pass.

### Cloudflare Access gate

- `CF_ACCESS_TEAM_DOMAIN` — team subdomain only, for example `example` for `example.cloudflareaccess.com`
- `CF_ACCESS_AUD` — Access application audience tag
- `ADMIN_EMAIL` — allowed administrator email for gated write/admin routes
- `PUBLIC_ACTIVITY_PRIVATE_TERMS` — optional comma-separated denylist (for example private host or device names) that a public research-activity import must not contain; keep it in the deploy environment, never in the repository
- `INTERNAL_TASK_TOKEN` — shared secret for trusted internal requests, including deployment reports and scorecard writes
- `HERDR_BRIDGE_TOKEN` — bearer for herdr-bridge daemons; scoped to `/bridge/*` and `POST /feed/beats` only (`docs/herdr-bridge.md`)

Set the same `INTERNAL_TASK_TOKEN` in the Worker and GitHub Actions secrets.
The reporting script sends it as `X-Internal-Token` on `POST /ops/report`.
If an upstream Access application protects this route, also supply the
authorized service token pair `CF_ACCESS_CLIENT_ID` and `CF_ACCESS_CLIENT_SECRET`
in GitHub Actions. Redirects, failed writes and missing acknowledgements fail
the reporting step. Keep all three values out of job logs.

Do not set `DEV_MODE` in production. Use `DEV_MODE=true` only in local `.dev.vars`.

### Private evaluation samples

Set `RHIZO_EVAL_CAPTURE=1` only after reviewing the retention policy and
selecting a judge. The Worker ignores legacy Phoenix keys. No relay is
required for private samples, D1 self-evaluations or model probes.

### GCP research dispatch and MLIP runtime config

These values include project ids, service-account emails, Cloud Run URLs, and GCS paths. Treat them as deployment secrets/config and keep them out of git.

- `WORKER_URL`
- `TASKS_CONSUMER_URL`
- `TASKS_CONSUMER_AUDIENCE`
- `TASKS_CONSUMER_INVOKER_SA`
- `GCP_SA_KEY`
- `GCP_PROJECT_ID`
- `GCP_TASKS_LOCATION`
- `GCP_TASKS_QUEUE`
- `MLIP_BASELINE_MANIFEST_URL`
- `MLIP_BASELINE_OUTPUT_PREFIX`
- `MLIP_DISTILL_SUPPORT_MANIFEST_URL`
- `MLIP_5X5X3_OUTPUT_PREFIX`
- `MLIP_DISTILL_POLICY_ENGINE`
- `MLIP_DISTILL_RIBBON_VERSION`
- `MLIP_DISTILL_POLICY_URL`
- `MLIP_DISTILL_POLICY_URLS_JSON`

### Evidence index

- `EVIDENCE_INDEX_URL`
- `EVIDENCE_INGEST_TOKEN`

## Migration commands

Run from `glim-think/` with `CLOUDFLARE_API_TOKEN` set in the shell. Enter each value interactively when prompted; do not paste values into committed files.

```bash
export CLOUDFLARE_API_TOKEN=... # do not commit or print this value

for name in \
  OPENAI_API_KEY ANTHROPIC_API_KEY GOOGLE_API_KEY ZAI_API_KEY HF_API_KEY \
  CF_ACCESS_TEAM_DOMAIN CF_ACCESS_AUD ADMIN_EMAIL INTERNAL_TASK_TOKEN HERDR_BRIDGE_TOKEN \
  RHIZO_PI_MODELS RHIZO_PI_API_KEY RHIZO_EVAL_CAPTURE \
  PROOF_TELEMETRY_CONFIG META_ATLAS_REVISION MATHLIB_REVISION \
  WORKER_URL TASKS_CONSUMER_URL TASKS_CONSUMER_AUDIENCE TASKS_CONSUMER_INVOKER_SA GCP_SA_KEY \
  GCP_PROJECT_ID GCP_TASKS_LOCATION GCP_TASKS_QUEUE \
  MLIP_BASELINE_MANIFEST_URL MLIP_BASELINE_OUTPUT_PREFIX MLIP_DISTILL_SUPPORT_MANIFEST_URL \
  MLIP_5X5X3_OUTPUT_PREFIX MLIP_DISTILL_POLICY_ENGINE MLIP_DISTILL_RIBBON_VERSION \
  MLIP_DISTILL_POLICY_URL MLIP_DISTILL_POLICY_URLS_JSON \
  EVIDENCE_INDEX_URL EVIDENCE_INGEST_TOKEN
 do
  npx wrangler secret put "$name"
done
```

Verify presence without printing values:

```bash
npx wrangler secret list --name glim-think-v1
```

Cloudflare resource binding identifiers that Wrangler requires for KV, D1, R2, Queues, Durable Objects, and Workflows remain in `wrangler.toml`; those are binding coordinates, not runtime secrets.
