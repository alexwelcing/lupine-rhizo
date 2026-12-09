#!/usr/bin/env bash
set -euo pipefail

if [[ -z ${EVIDENCE_CYCLE_ROOT:-} ]]; then
  echo '::error::EVIDENCE_CYCLE_ROOT repository variable is missing.'
  exit 1
fi

root=$EVIDENCE_CYCLE_ROOT
actual=$(printf '%s' "$root" | sha256sum)
# A plain URI is safe to pass through the GitHub Actions environment file.
if [[ ! $root =~ ^gs://[a-z0-9][a-z0-9.-]*/[a-zA-Z0-9_-]+(/[a-zA-Z0-9_-]+)*$ || ${actual%% *} != "$1" ]]; then
  echo '::error::EVIDENCE_CYCLE_ROOT does not match the reviewed destination.'
  exit 1
fi
printf 'EVIDENCE_CYCLE_ROOT=%s\n' "$root" >> "$GITHUB_ENV"
