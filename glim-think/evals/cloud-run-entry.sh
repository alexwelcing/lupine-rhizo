#!/usr/bin/env bash
# Hourly glim-think eval pass — Cloud Run Job entrypoint.
# Mirrors .github/workflows/glim-think-evals.yml (now schedule-disabled).
# Exit nonzero for producer errors, regressions and inconclusive comparisons.
set -euo pipefail

export WORKER_URL="${WORKER_URL:-https://glim-think-v1.aw-ab5.workers.dev}"
case "${RHIZO_EVAL_MODE:-}" in
  ledger) exec node --import tsx ledger-review.ts ;;
  pi) ;;
  *) echo "Expected explicit ledger or pi evaluation mode" >&2; exit 1 ;;
esac

EVAL_RUN_ID=$(node -p 'crypto.randomUUID()')
export EVAL_RUN_ID

echo "[eval-job] run-evals.ts"
node --import tsx run-evals.ts

echo "[eval-job] regression-gate.ts"
exec node --import tsx regression-gate.ts
