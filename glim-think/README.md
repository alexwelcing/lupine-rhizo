# glim-think

Durable research control plane that owns the agenda, ledger, feed, evals,
hypotheses, and agent workflows for the Lupine Science closed scientific loop.

See [Hypothesis tests](docs/hypothesis-tests.md) for registered measurements and unscored outcomes.

See [Model operations](docs/model-operations.md) for Pi and Pi Roam configuration,
private evaluation and the operator console.

See [Private agent reviews](docs/agent-notebook.md) for sharing evidence,
claiming work and resuming another agent's handoff through Worker bindings.

## What lives inside

| Path | Purpose |
| --- | --- |
| `src/` | Cloudflare Worker / Durable Object source (OrchestratorThink, facets, workflows). |
| `migrations/` | D1 database migrations. |
| `evals/` | Evaluator definitions and prompts. |
| `otlp-relay/` | OpenInference / OTLP trace relay shared with tools and Python packages. |
| `scripts/` | One-off and maintenance scripts. |
| `package.json` / `wrangler.toml` | Node/pnpm package and Wrangler deployment config. |

## Install

```bash
cd glim-think
pnpm install
```

Full environment setup is in [`docs/ONBOARDING.md`](../docs/ONBOARDING.md).

## Build / test

```bash
# Fast focused checks
npm run lint
npm test

# Full local dev server
npx wrangler dev
```

On Windows, run Node/pnpm tasks through Git Bash or the root `justfile` to
avoid PowerShell process-tree hangs.

## Architecture

```
┌─────────────────────────────────────────────────────────────┐
│                    OrchestratorThink                         │
│  (Parent Think agent: model routing, agenda, dispatch)      │
└──────────────┬──────────────────────────────┬───────────────┘
               │ RPC                          │ RPC
    ┌──────────▼──────────┐        ┌──────────▼──────────┐
    │   ManifoldFacet     │        │    CausalFacet      │
    │   Durable Object    │        │   Durable Object    │
    │   SQLite + R2       │        │   SQLite + R2       │
    └──────────┬──────────┘        └──────────┬──────────┘
               │                              │
    ┌──────────▼──────────┐        ┌──────────▼──────────┐
    │   TheoristFacet     │        │   ExperimentFacet   │
    │   Durable Object    │        │   Durable Object    │
    │   Session fork/tree │        │   Tier-4 Sandbox    │
    └─────────────────────┘        │   (LAMMPS + git)    │
                                   └─────────────────────┘
```

## Mapping to distill

| distill (Rust) | glim-think (Project Think) | Primitive Used |
|---|---|---|
| `ManifoldAgent` | `ManifoldFacet` | `runFiber()` + `stash()` |
| `CausalAgent` | `CausalFacet` | SQLite dedup (survives eviction) |
| `TheoristAgent` | `TheoristFacet` | Session fork/tree + BYOM |
| `ExperimentAgent` | `ExperimentFacet` | Tier-4 Sandbox + workspace sync |
| `Orchestrator` | `OrchestratorThink` | Sub-agent RPC + AI Gateway |
| JSONL ledger | DO SQLite + R2 | Persistent state |
| In-memory dedup | SQL `INSERT` idempotency | Durable state |

## Multi-Provider Model Routing

The shared model catalog lives in `src/agents/modelProfiles.ts`. Interactive
deep-agent turns and synthesis use the same asynchronous provider selector,
with provider overrides and scorecard evidence. Automatic routing prefers
Claude and GPT when configured. The weekly critique uses Claude by default
and GPT when OpenAI is the only available key or the configured preference.

The private `/workspace` adds named, persistent conversations, visible model
selection, bounded research evidence tools, and a link to Lupine Library.
Modern Workers profiles include GLM 5.3 Flash and Kimi K2.6. Clef Flash is an
optional decision router with manual override and fallback; it is not a chat
model. Provider entitlement is not inferred from a configured key.

See [Research workspace and model routing](docs/research-workspace.md) for
model defaults, Access setup, the new Cloudflare CLI, and Library publication.

## Execution Ladder

| Tier | Environment | Use Case |
|---|---|---|
| 0 | Workspace (SQLite + R2) | Ledger queries, file grep, diff |
| 1 | Dynamic Worker | Lightweight data transforms |
| 2 | Dynamic Worker + npm | Analysis scripts with zod, mathjs |
| 3 | Browser Run | Scraping NIST, OpenKIM portals |
| 4 | Sandbox | `lmp`, `cargo test`, `git clone` |

## Model Geometry Distill

`POST /research/model-geometry` wires MLIP/model-to-model geometry into the
durable hypothesis loop:

1. The request names a `hypothesis_id` plus a `fixture_url` for a tidy
   model dump.
2. `glim-think` enqueues `model_geometry_distill`, records a local
   `hypothesis.compute_dispatch` span, and writes a dispatch evaluator row.
3. The task dispatches `distill model-geometry` through the same
   Cloud Tasks/tasks-consumer path as other heavy work.
4. `distill` emits a `/feed/beats` packet with the evidence JSON,
   rank guard, accuracy gate, and pairwise verdicts.

Example:

```bash
curl -X POST "$WORKER_URL/research/model-geometry" \
  -H "content-type: application/json" \
  -d '{
    "hypothesis_id": "mlip-manifold-equivalence",
    "fixture_url": "gs://atlas-inputs/model_geometry.csv",
    "model_pairs": ["gen0:gen1", "gen1:gen2"],
    "quality_gate": "accuracy",
    "top_k": 5
  }'
```

Research workflows are registered first-class experiment families. The current
MLIP 5x5x3 workflow writes a D1-backed campaign ledger plus 75 cells: five
observable accuracy rows, five baseline MLIP columns, and three variants:
baseline, Distill accuracy, and Distill accuracy + accelerate.

```bash
curl "$WORKER_URL/research/workflows"

curl -X POST "$WORKER_URL/research/workflows/mlip-5x5x3/campaigns" \
  -H "content-type: application/json" \
  -d '{
    "hypothesis_id": "mlip-efficiency-5x5x3",
    "fixture_url_template": "gs://atlas-inputs/mlip-5x5x3/{campaign_id}/{variant_id}/{row_id}/{mlip_id}.csv",
    "model_pairs": ["baseline:distilled"],
    "top_k": 5,
    "quality_gate": "accuracy"
  }'

curl -X POST "$WORKER_URL/research/workflows/mlip-5x5x3/campaigns/mlip-5x5x3-YYYYMMDDHHMMSS/enqueue" \
  -H "content-type: application/json" \
  -d '{"limit": 75}'
```

Each result cell records `accuracy_score` and `speed_score`. Beats emitted by
`distill model-geometry` automatically project back into the campaign
when they carry `campaign_id` and `cell_id`.

Rhizo evaluates a triplet covering one observable row, one MLIP
column, and the three variants needed for a durable verdict.

```bash
curl "$WORKER_URL/research/workflows/mlip-5x5x3/campaigns/mlip-5x5x3-YYYYMMDDHHMMSS/units/next?limit=1"

curl -X POST "$WORKER_URL/research/workflows/mlip-5x5x3/campaigns/mlip-5x5x3-YYYYMMDDHHMMSS/units/elastic_constants%3Amace-mp-0/enqueue" \
  -H "content-type: application/json" \
  -d '{"dry_run": true}'

curl -X POST "$WORKER_URL/research/workflows/mlip-5x5x3/campaigns/mlip-5x5x3-YYYYMMDDHHMMSS/units/elastic_constants%3Amace-mp-0/evaluate"
```

The triplet evaluator emits `experiment_design`, `compute_dispatch`,
`evidence`, and `verdict` hypothesis spans and records the evaluation in D1.

The old `/research/mlip-campaign/...` URLs remain as compatibility aliases,
but new problem families should register adapters under `/research/workflows`.

### MLIP baseline grid Lab run

`mlip-baseline-grid` is the real baseline lane for committee-facing MLIP
evidence. Cloudflare remains the research control plane: D1 run state, Workflow
progress, evaluator rows, R2 report artifacts, ops actions, and public
report routes. GCP is the governed compute instrument: Cloud Tasks reaches the
allowlisted `tasks-consumer`, which starts one MLIP-specific Cloud Run Job per
cell.

Default Lab profile:

```bash
curl -X POST "$WORKER_URL/research/workflows/mlip-baseline-grid/campaigns" \
  -H "content-type: application/json" \
  -d '{
    "profile": "lab-gcp-gpu",
    "fixture_id": "canonical-structures-v1",
    "hypothesis_id": "mlip-baseline-grid-lab",
    "max_dollars_per_hour": 20,
    "max_active_gpu_cells": 10
  }'
```

Useful surfaces:

```bash
curl "$WORKER_URL/research/workflows/mlip-baseline-grid/campaigns/RUN_ID/report"
curl "$WORKER_URL/research/workflows/mlip-baseline-grid/campaigns/RUN_ID/report?format=json"
curl "$WORKER_URL/research/workflows/mlip-baseline-grid/campaigns/RUN_ID/ops"
curl -X POST "$WORKER_URL/research/workflows/mlip-baseline-grid/campaigns/RUN_ID/maintain" \
  -H "content-type: application/json" \
  -d '{"mode": "agenda", "limit": 10}'
```

The `smoke` profile completes against deterministic fixture values and never
dispatches cloud compute. `lab-gcp-gpu` dispatches the five pinned MLIP runner
jobs with L4 GPU shape. `lab-gcp-cpu` is explicit fallback only; failed GPU
quota or missing dispatch config fails preflight visibly instead of silently
downgrading.

The workflow system also exposes housekeeping primitives so the operator and
the agents see the same operating picture:

```bash
curl "$WORKER_URL/research/workflows/mlip-5x5x3"

curl "$WORKER_URL/research/workflows/mlip-5x5x3/campaigns/mlip-5x5x3-YYYYMMDDHHMMSS/ops"

curl -X POST "$WORKER_URL/research/workflows/mlip-5x5x3/campaigns/mlip-5x5x3-YYYYMMDDHHMMSS/maintain" \
  -H "content-type: application/json" \
  -d '{"mode": "agenda", "limit": 5}'
```

`/ops` returns the git files, Cloudflare routes/bindings, local evaluators,
campaign counters, and next executable actions. `/maintain` turns those
actions into durable `intelligence_tasks`, so the control plane can continue
the fight without waiting for a human to read the dashboard first.

## Development

```bash
cd glim-think
npm install
npx wrangler dev
```

Run `npm test` after `npm ci`. It bundles the workspace, checks the Worker,
browser client and their two test projects with the globals each uses,
then runs every Vitest case once. `npm run lint:full` runs just the build and
four strict type checks. `npm run lint:fast` checks the Worker application.
`npm run test:bundle` starts the built Worker in local workerd with temporary
D1, R2, KV, queue and Durable Object bindings. It intercepts outbound requests
so these checks need no credentials or paid calls.

## Research outcomes

- [Private job status](docs/job-status.md) separates a reservation, a recorded
  handler outcome, downstream work and the artifacts available for review.
  An authorized operator can [save and compare bounded inspections](docs/job-status.md#compare-private-inspections)
  without pulling messages or triggering recovery.
- The nightly fleet records dispatch separately from execution. Check
  `/fleet/status` for individual queue outcomes and errors.
- Manifold analysis uses complete C11, C12 and C44 rows. It requires at least
  12 observations and compares the participation ratio against 5,000
  independent column permutations. An insufficient sample yields a reason.
  Run `npx vitest run src/agents/__tests__/manifoldObservations.test.ts` to
  replay [Distill's elastic benchmark](../distill/benchmarks/nist_populated_all.csv)
  through the fleet query in local SQLite. Each model uses its full KIM identifier.
  Live ledger coverage can differ.
- [Hypothesis tests](docs/hypothesis-tests.md) report descriptive measurements
  or abstentions. Unsupported hypotheses have no score. The weekly reply
  uses current evidence and stores failures for operator review.
- [Eval regression checks](docs/PHOENIX_EVALS_CASE_STUDY.md) require two
  comparable production scorecards within 24 hours. Exit codes are 0 for
  pass, 1 for regression and 2 for inconclusive.

### Literature availability

Scheduled searches use complete terms from the hypothesis title. Manual
queries keep their syntax. A valid reply from any requested source can
complete the job, including an empty result. Empty searches are cached
for 15 minutes. Failed replies never populate that cache.

`POST /literature/search` reports errors by source and includes
`retryAfterSeconds` for temporary failures. On a total outage the queue
records eligible retry times in the pending job, skips permanent failures
and waits for the earliest available source. The final delivery waits
for every remaining cooldown, up to the 12-hour queue delay limit.
`GET /ops/rate-limits` shows the latest known per-source clocks.
Cloudflare KV propagation can lag across locations.

### Recovering research jobs

**Deploy Glim Think Worker** defaults to `deploy`. Its other operations
run on main and leave the deployed code unchanged.

- Run `inspect-coverage` to preview the OpenKIM import against live D1.
  Two pinned [Distill](../distill/benchmarks/) Tier 2 files supply the
  measurements and references for 11 elements. Cross-check the counts.
  Only complete C11, C12 and C44 tensors in GPa that meet the existing
  contamination checks are eligible. Matching live identifiers, legacy
  aliases and repeated predicted triples are excluded.
- On the deployed revision, `restore-coverage` checks the preview again,
  appends missing triplets with their source hashes and line numbers,
  verifies the inserts and requests fresh all-family queue jobs.
  The record timestamp dates ingestion. This is historical benchmark
  data, not a new experiment. Distinct model IDs can still share lineages.
  A numerical result remains descriptive. Inspect the current claims
  separately from the immutable history of failed jobs.
- `recover-seed` enqueues only the lattice constant recovery job. Its
  measurements stay outside the three-column manifold. Both queue
  operations track their own job IDs through completion.
- `recover-daily` verifies the last due [daily illustration](docs/model-operations.md#recover-from-provider-outages).
  It makes no paid model calls.

## Deploy

1. Verify the [Worker and workflow secrets](docs/secrets.md) and model access.
2. Run **Deploy Glim Think Worker** on the reviewed commit. It applies the
   additive `0026_critique_outcomes.sql` migration before deploying, sets
   `COMMIT_SHA`, checks `/health` and sends an authenticated report.
   Verify `commit_sha` against the intended revision and check `/ops/deployments`.
   A missing revision appears as null. Reporting can fail after a successful deploy.
3. Run **Deploy Glim Eval Cloud Run Job** separately to update the hourly
   harness. Expect an inconclusive result until two recent runs contain
   observations for the same model and metric.
4. Before Monday at 09:00 UTC, verify the selected provider with the
   authenticated `GET /ops/llm-selftest` if a paid check is authorized.
   Review failures under `/critiques`. Failed attempts can be answered
   manually and are never automatically billed again.

For a direct deployment from a clean checkout, apply the migrations first,
then run `npm run deploy -- --var "COMMIT_SHA:$(git rev-parse HEAD)"`.
Direct deployments do not send the GitHub Actions report.

## How it connects to the rest of the repo

- `gcp/mlip-cell-runner/` and `gcp/tasks-consumer/` execute cells dispatched by
  `glim-think` workflows.
- `distill/` supplies the Rust policy engine; `glim-think` can dispatch
  `distill model-geometry` and `distill-policy` tasks.
- `python/lupine_distill/` provides benchmark schemas, uplift, and regime gates
  consumed by campaign evaluators.
- `lean-spec/` holds the theorems referenced by promotion gates and hypotheses.
- `tools/glim.py` is the local CLI for the Worker API surface.
- The system map is in [`docs/ARCHITECTURE.md`](../docs/ARCHITECTURE.md).

## Windows notes

- Do **not** use PowerShell for `pnpm`, `tsc`, `vitest`, or `wrangler`. Use Git
  Bash or the root `justfile` wrappers.
- The root `justfile` explicitly routes Node tasks through
  `C:\Program Files\Git\bin\bash.exe` to prevent zombie processes.

## Next Steps

1. **WASM bridge**: Compile `distill` core (SVD, manifold, causal) to
   WASM and load it into Tier-1 Dynamic Workers for zero-latency analysis.
2. **Self-authored extensions**: Let the TheoristFacet write new analysis
   tools at runtime and register them via `ExtensionManager`.
3. **Browser Run integration**: Scrape live NIST/OpenKIM data to keep the
   potential catalog current without manual ingestion.
4. **Model-provider wake-up**: Configure AI Gateway with dormant OpenAI,
   Anthropic, Google, and local endpoints; route by cost/quality targets.
