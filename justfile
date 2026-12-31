# Lupine Rhizo Justfile
# Focused research, benchmarking, proof, and control-plane development.

# Use Git Bash on Windows to avoid PowerShell Node/build process-tree hangs.
# On Unix, fall back to a standard POSIX shell.
set shell := ["bash", "-c"]
set windows-shell := ["C:\\Program Files\\Git\\bin\\bash.exe", "-c"]

default:
    @just --list

# Setup dev tools (Windows)
setup:
    powershell.exe -ExecutionPolicy Bypass -File scripts/setup_tools.ps1

# --- RESEARCH & DOCS ---

# Build HTML research documents
docs:
    python build_research.py

# Watch for changes and rebuild docs (requires 'entr' or similar, using loop for now)
watch-docs:
    @powershell.exe -Command "while($true) { just docs; Write-Host 'Waiting for changes...'; Start-Sleep -Seconds 5 }"

# Run tokei code statistics
stats:
    tokei .

# --- BENCHMARKING ---

# Benchmark the research build process
bench-docs:
    hyperfine "python build_research.py" --warmup 3

# Benchmark native view tests
bench-tests:
    hyperfine "python test_native_views.py" --warmup 1

# --- BUILD & RUN ---

# Build all Rust components
build-rust:
    cargo build --workspace --manifest-path distill/Cargo.toml

# --- DEPLOYMENT ---

# Public deploys live in sibling repos. Rhizo deploys are handled by focused
# workflows for glim-think, compute/eval jobs, and OTLP relay.
publish:
    @echo "Use the focused Rhizo deploy workflows in .github/workflows/."

# Verify cloud endpoints through the ops base.
verify-deploy:
    python scripts/ops_base.py gcp

# Hostile-territory ops base: local tools, auth, diff, and workflow impact
ops:
    python scripts/ops_base.py status

# Run targeted local verification inferred from changed paths
ops-verify:
    python scripts/ops_base.py verify

# Run all local verification gates owned by the ops base
ops-verify-full:
    python scripts/ops_base.py verify --full

# Inspect GitHub Actions and GCP deployment state
ops-ci:
    python scripts/ops_base.py ci
    python scripts/ops_base.py gcp

# Show the monorepo-derived operating plan through the ops base
ops-plan:
    python scripts/ops_base.py plan

# Check Cloudflare worker gates, public health, and ops ledger
ops-cloudflare:
    python scripts/ops_base.py cloudflare

# List monorepo projects from the root manifest
mono:
    python scripts/monorepo.py list

# Show projects affected by the current diff
mono-changed:
    python scripts/monorepo.py changed

# Validate monorepo metadata and workspace drift
mono-doctor:
    python scripts/monorepo.py doctor

# Fast glim-think TypeScript gate for routine Worker edits
think-lint:
    npm --prefix glim-think run lint:fast

# Broader glim-think app typecheck with incremental cache
think-lint-app:
    npm --prefix glim-think run lint:app

# Profile glim-think lint tiers and write glim-think/target/lint-profile.json
think-lint-profile:
    npm --prefix glim-think run lint:profile

# Rust engine regression check used by the current distill path
engine-test:
    cargo test --workspace --manifest-path distill/Cargo.toml
    cargo clippy --workspace --manifest-path distill/Cargo.toml -- -D warnings

# Periodic geometry, Gaussian energy and force consistency, and i-PI checks on Unix
gln-check:
    python3 tools/check_gln_sources.py
    sh lean-spec/scripts/check_periodic_pair.sh
    cargo test --locked --manifest-path distill/Cargo.toml -p lupine-atomistic --lib fourier::
    cargo test --locked --manifest-path distill/Cargo.toml --bin lupinectl gln_check::
    cargo build --locked --manifest-path distill/Cargo.toml --bin lupinectl
    distill/target/debug/lupinectl gln-check --input distill/tests/fixtures/gln-skew.extxyz --frame 1
    python3 tools/check_gln_ipi.py --binary distill/target/debug/lupinectl

# Build the local live/worker-facing TypeScript surface without a deploy
live-build:
    npm --prefix glim-think run lint:fast

# Initialize or upgrade the local glim-think D1 ledger through migration history.
# schema.bootstrap.sql is the immutable pre-0001 base; never replace it with the
# latest-state schema.sql. persist_to is used by isolated contract tests.
think-d1-init persist_to='':
    cd glim-think && npx wrangler d1 execute LEDGER --local {{ if persist_to == "" { "" } else { "--persist-to \"" + persist_to + "\"" } }} --file schema.bootstrap.sql
    cd glim-think && npx wrangler d1 migrations apply LEDGER --local {{ if persist_to == "" { "" } else { "--persist-to \"" + persist_to + "\"" } }}

# Create a fresh ledger directly at the latest schema without migration history.
# This is a schema-only alternative; do not run historical migrations afterward.
think-d1-schema-init persist_to='':
    cd glim-think && npx wrangler d1 execute LEDGER --local {{ if persist_to == "" { "" } else { "--persist-to \"" + persist_to + "\"" } }} --file schema.sql

# Run the glim-think Worker locally from the root checkout.
# DEV_MODE only applies to this local command and bypasses Access for write-route smoke tests.
think-dev port='8787':
    cd glim-think && npx wrangler dev --local --port {{port}} --var DEV_MODE:true --show-interactive-dev-session=false

# Show checks, workflows, deploys, and observation commands for this diff
mono-plan:
    python scripts/monorepo.py plan

# Run manifest-defined checks for affected projects
mono-check:
    python scripts/monorepo.py check --affected

# Run manifest-defined checks for every project
mono-check-full:
    python scripts/monorepo.py check --all

# Run the distill Docker build in Cloud Build
smoke-distill:
    gcloud builds submit --config cloudbuild.distill-smoke.yaml .

# --- MLIP FLYWHEEL TELEMETRY ---

# Validate the real-material MLIP benchmark source packet and print Ni evidence.
mlip-source-check:
    python tools/mlip_benchmark_sources.py validate
    python tools/mlip_benchmark_sources.py ni-inventory
    python tools/mlip_benchmark_sources.py ni-bulk-results
    python -m pytest tools/test_mlip_benchmark_sources.py

# Build and self-evaluate the fcc Ni EAM-home-turf publication fixture.
mlip-ni-fixture-check:
    python tools/build_ni_publication_fixture.py --check-only
    python tools/build_ni_publication_fixture.py
    python tools/evaluate_ni_fixture_reference.py
    python -m pytest tools/test_build_ni_publication_fixture.py tools/test_evaluate_ni_fixture_reference.py

# Validate and materialize the paired baseline/Distill Accuracy evidence campaign.
mlip-evidence-campaign-check:
    python tools/mlip_evidence_campaign.py validate
    python tools/mlip_evidence_campaign.py write-batches
    python tools/mlip_evidence_campaign.py commands --kind run-batch --limit 2 --wait
    python tools/mlip_evidence_collect.py
    python tools/mlip_evidence_report.py
    python -m pytest tools/test_mlip_evidence_campaign.py tools/test_mlip_evidence_collect.py tools/test_mlip_evidence_report.py tools/test_mlip_evidence_launch.py

# Validate the Distill-to-Phoenix OTLP telemetry pipeline in dry-run mode.
# For the live relay, set PHOENIX_OTLP_RELAY_URL and PHOENIX_RELAY_TOKEN.
flywheel-telemetry-check:
    python tools/mlip_phoenix_trace.py --smoke-test --dry-run
    python tools/test_mlip_phoenix_trace.py

# --- EVIDENCE INDEX / COCOINDEX ACTIVATION ---

# Export live Worker evidence into CocoIndex-compatible JSONL.
evidence-live-export worker_url="https://glim-think-v1.aw-ab5.workers.dev" out="cocoindex/data":
    python scripts/evidence_activation.py collect --worker-url "{{worker_url}}" --out "{{out}}"

# Export live evidence and upsert it into the GCP evidence-index service.
# Requires EVIDENCE_INGEST_TOKEN in the environment.
evidence-live-ingest worker_url="https://glim-think-v1.aw-ab5.workers.dev" ingest_url="https://evidence-index-edbhtpvina-uc.a.run.app" out="cocoindex/data":
    python scripts/evidence_activation.py ingest --worker-url "{{worker_url}}" --ingest-url "{{ingest_url}}" --out "{{out}}"

# Check the GCP evidence-index service; authenticated count is shown when
# EVIDENCE_INGEST_TOKEN is available.
evidence-health ingest_url="https://evidence-index-edbhtpvina-uc.a.run.app":
    python scripts/evidence_activation.py health --ingest-url "{{ingest_url}}"

# Build the local CocoIndex database from ./cocoindex/data plus the repo's
# markdown corpus (docs/ + root *.md; set EVIDENCE_INDEX_CORPUS=0 to skip),
# then materialize the sqlite-vec ANN sidecar for fast semantic search.
evidence-index:
    cd cocoindex && mkdir -p .cocoindex && COCOINDEX_DB=.cocoindex/db python -m cocoindex.cli update main.py && python build_vec_index.py

# Recreate demo seed data, then build the local CocoIndex database.
evidence-index-seed:
    cd cocoindex && python seed_data.py && mkdir -p .cocoindex && COCOINDEX_DB=.cocoindex/db python -m cocoindex.cli update main.py && python build_vec_index.py

# Refresh local CocoIndex from live D1 through Wrangler, then rebuild.
evidence-index-refresh:
    cd cocoindex && python export_evidence.py --from-d1 && mkdir -p .cocoindex && COCOINDEX_DB=.cocoindex/db python -m cocoindex.cli update main.py && python build_vec_index.py

# Search the local CocoIndex database. mode = semantic | keyword | hybrid.
evidence-index-search q mode="hybrid" kind="":
    cd cocoindex && python query.py --{{mode}} "{{q}}" {{ if kind != "" { "--kind " + kind } else { "" } }}

# Export recent agent traces from Phoenix into the index (kind=agent_trace).
# Needs PHOENIX_COLLECTOR_ENDPOINT + PHOENIX_API_KEY; skips cleanly without.
evidence-phoenix-fetch:
    cd cocoindex && python fetch_phoenix_traces.py && mkdir -p .cocoindex && COCOINDEX_DB=.cocoindex/db python -m cocoindex.cli update main.py && python build_vec_index.py

# Fetch the live public-site guide files (llms.txt) from library.lupine.science
# into cocoindex/data as kind=site_guide records, then re-index incrementally.
evidence-library-fetch:
    cd cocoindex && python fetch_site_content.py && mkdir -p .cocoindex && COCOINDEX_DB=.cocoindex/db python -m cocoindex.cli update main.py && python build_vec_index.py

# Sync the DEPLOYED Library content from the public lupine-ledger repo, write
# the publication-drift record, and re-index. After this, published_article
# rows reflect what library.lupine.science actually serves.
evidence-ledger-sync:
    cd cocoindex && python sync_ledger.py --drift && mkdir -p .cocoindex && COCOINDEX_DB=.cocoindex/db python -m cocoindex.cli update main.py && python build_vec_index.py

# Retrieval-quality evaluation over the local index (hit@k, MRR, latency).
# Needs the real embedding model; see cocoindex/eval_retrieval.py.
evidence-eval:
    cd cocoindex && python eval_retrieval.py

# Unit tests for the cocoindex pipeline (no engine / no model needed).
evidence-test:
    cd cocoindex && python -m pytest test_pipeline.py -q

# Queue agenda actions for an existing MLIP discovery campaign.
# Requires GLIM_INTERNAL_TOKEN or INTERNAL_TASK_TOKEN for the gated Worker route.
mlip-discovery-maintain campaign_id limit="12":
    python tools/glim_mlip.py maintain-discovery-loop "{{campaign_id}}" --limit "{{limit}}"

# Build/deploy the GCP evidence-index Cloud Run service.
evidence-deploy:
    gcloud builds submit --config gcp/evidence-index/cloudbuild.yaml .

# --- LOCAL VERIFICATION & BOOTSTRAP ---

# Fastest gate: no optional deps, no GPU, no cloud. Use for quick pre-commit checks.
verify-light:
    #!/usr/bin/env bash
    set -euo pipefail
    echo "==> Python unit tests"
    cd python && python -m pytest -m unit -q
    cd ..
    echo "==> Rust check"
    cargo check --workspace --manifest-path distill/Cargo.toml
    echo "==> Diff hygiene"
    git diff --check

# Run all focused local gates: Python unit tests, Rust check/test, tools smoke, diff hygiene.
verify:
    #!/usr/bin/env bash
    set -euo pipefail
    echo "==> Python unit tests"
    cd python && python -m pytest -m unit -q
    cd ..
    echo "==> Rust engine"
    cargo test --workspace --manifest-path distill/Cargo.toml
    echo "==> Tools smoke tests"
    python -m pytest tools/test_mlip_regime_filter.py gcp/mlip-cell-runner/test_distill_runtime.py gcp/mlip-cell-runner/test_openinference_patcher.py gcp/mlip-cell-runner/test_runner_observability.py -q
    echo "==> Diff hygiene"
    git diff --check

# Requires the desktop platform libraries and Rust from desktop/README.md.
# Compile and run the actual desktop against its independent reference checks.
desktop-verify:
    cd desktop && cargo test --release --workspace --locked
    cd desktop && cargo build --release --locked --bin lupine
    cd desktop && python -I -B verification/desktop.py --lean

# Bind recorded Ni comparisons to their Lean inputs and exercise the current direction gate.
shear-replay:
    cd python && LUPINE_REQUIRE_LEAN=1 python -m pytest tests/neural_symbolic -q

# Check the current sparse-path producer, archived bundles, and the new conversion.
path-replay:
    python -m pytest -q -s -rs python/tests/test_visualization_bundle.py
    python -m pytest -q -rs gcp/sparse-dft-pilot/test_union_pilot.py

# Heavy gate: optional deps, Lean build, and (when configured) backend smoke matrix.
# Use a clean checkout and install test dependencies: python -m pip install -e './python[test]'.
# This is intentionally not run in CI; use it before cloud bursts or releases.
verify-heavy:
    #!/usr/bin/env bash
    set -euo pipefail
    echo "==> Python unit + integration tests, including the Lean and runtime replay"
    (cd python && LUPINE_REQUIRE_LEAN=1 python -m pytest -q)
    echo "==> Rust engine (check/test/clippy)"
    cargo test --workspace --manifest-path distill/Cargo.toml
    cargo clippy --workspace --manifest-path distill/Cargo.toml -- -D warnings
    echo "==> Tools smoke tests"
    python -m pytest tools/test_mlip_regime_filter.py gcp/mlip-cell-runner/test_distill_runtime.py gcp/mlip-cell-runner/test_openinference_patcher.py gcp/mlip-cell-runner/test_runner_observability.py gcp/sparse-dft-pilot/test_union_pilot.py -q
    echo "==> Build and check the generated workspace client before typechecking"
    npm --prefix glim-think run check:workspace
    echo "==> glim-think tests"
    npm --prefix glim-think test
    echo "==> Lean build"
    (cd lean-spec && lake build)
    echo "==> Diff hygiene"
    git diff --check

# Bootstrap the dev environment using the platform-appropriate script.
bootstrap:
    @if [ "{{ os_family() }}" = "windows" ]; then \
        powershell.exe -ExecutionPolicy Bypass -File scripts/bootstrap.ps1; \
    else \
        bash scripts/bootstrap.sh; \
    fi

# Bootstrap with heavy MLIP dependencies (torch_sim, MACE, CHGNet).
bootstrap-heavy:
    @if [ "{{ os_family() }}" = "windows" ]; then \
        powershell.exe -ExecutionPolicy Bypass -File scripts/bootstrap.ps1 -InstallHeavyMLIP; \
    else \
        bash scripts/bootstrap.sh --heavy-mlip; \
    fi

# Regenerate the public Library content bundle consumed by Lupine Ledger.
export-library-content:
    node scripts/export_library_content.mjs

# --- UTILS ---

# Clean temporary files
clean:
    rm -rf .pytest_cache
    find . -name "__pycache__" -type d -exec rm -rf {} +

# Index codebase (Placeholder for codedb / local search)
index:
    @echo "Attempting to run codedb (requires codedb in PATH, typically in WSL2)..."
    -codedb search "Recursive Distillation"

# --- LINT & FORMAT ---

# Lint Python code with Ruff
lint:
    ruff check .

# Format Python code with Ruff
format:
    ruff format .

# Check for large files (requires 'dust')
large-files:
    dust .
