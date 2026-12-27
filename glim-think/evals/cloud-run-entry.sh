#!/usr/bin/env bash
# Hourly glim-think eval pass — Cloud Run Job entrypoint.
# Mirrors .github/workflows/glim-think-evals.yml (now schedule-disabled).
# Exit nonzero for producer errors, regressions and inconclusive comparisons.
set -euo pipefail

export WORKER_URL="${WORKER_URL:-https://glim-think-v1.aw-ab5.workers.dev}"
EVAL_RUN_ID=$(node -p 'crypto.randomUUID()')
export EVAL_RUN_ID

echo "[eval-job] run-evals.ts"
npx tsx run-evals.ts

echo "[eval-job] verify-openinference.ts (health signal, informational)"
npx tsx verify-openinference.ts || echo "  verify non-fatal"

echo "[eval-job] regression-gate.ts"
exec npx tsx regression-gate.ts
