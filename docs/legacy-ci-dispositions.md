# Legacy CI dispositions: Rhizo

Source: [cross-repo disposition table][table] and [Lupine implementation PR #266][lupine-pr].

## Distill: test migration; deployment cutover on hold

The table names one Rhizo workflow to replace with a Lupine pointer:
`build-distill.yml` -> [alexwelcing/lupine/.github/workflows/build-atlas-distill.yml][distill].
This is the proposed destination, not an approved cutover. Keep both manual
paths for now. The proposed canonical workflow itself names Rhizo's Distill as
maintained for the live job, and the two copies configure different bucket
environment variable names. The latest [Lupine][lupine-run] and [Rhizo][rhizo-run]
successes were push tests, not deploys; neither workflow has a recorded manual
dispatch. The required Lupine secret names are registered, but that does not
verify deploy access or compatibility with the live job. Require owner-confirmed
ownership and a read-only receipt for the live image/config and replacement
access before deleting either copy.

Rhizo's `verify.yml` now runs both candidate-order suites against a locked release
build of the local CLI. Keep the same checks in the existing manual workflow
until cutover so it does not lose its pre-deploy gate.

## Glim: preserve canonical Rhizo workflows

- **Compute:** keep Rhizo manual-only while PR #266 is unmerged. The old Lupine
  automatic trigger still exists on `main`. The Rhizo secret names are registered,
  but its [only recorded run][compute-run] failed secret preflight, before cloud
  auth. Do not arm a second push trigger without a readiness receipt and a
  coordinated handoff of the old trigger.
- **Eval and relay:** keep both copies as a safety hold. Rhizo lacks the required
  Phoenix/OpenAI configuration identified in the table; keep the Rhizo triggers
  manual-only. The same missing config affects the [manual eval fallback][eval-review];
  keep its Lupine copy until Rhizo can actually replace it.
- **Evolver:** keep both for now. Lupine sets `EVOLVER_ENABLED=1`; Rhizo has no
  such Actions variable and stays plan-only. No schedule or variable changes here.
- **Think and M3:** keep the Rhizo copies as-is. The latter is identical; the
  former already has the stronger checks and deploy steps. The optional Think
  push trigger is not needed for this change.

The table's four intentional keep-both cases (`glim-think.yml`, `lean-spec.yml`,
`paper-build.yml`, `verify.yml`) remain repository-specific.

## Branch-only retirement

[Rhizo PR #164][pilot-pr] removes the private-evidence pilot from its owning
branch, not from `main`, where it is already absent. The only push trigger
matched edits to the workflow file itself; the sole job was unconditionally
skipped on [its last run, 2026-10-27][pilot-run]. The one-time executor is not
needed for the separately tracked acceptance. No cloud resources are removed.

[table]: https://github.com/alexwelcing/lupine/blob/d9879192cbd9d581cfcbd37d468d411855098b33/docs/legacy-ci-dispositions.md
[lupine-pr]: https://github.com/alexwelcing/lupine/pull/266
[distill]: https://github.com/alexwelcing/lupine/blob/31a523dd6c3e4413b152188d79325564078d46bd/.github/workflows/build-atlas-distill.yml
[lupine-run]: https://github.com/alexwelcing/lupine/actions/runs/43456190957
[rhizo-run]: https://github.com/alexwelcing/lupine-rhizo/actions/runs/43455968073
[compute-run]: https://github.com/alexwelcing/lupine-rhizo/actions/runs/27733663604
[eval-review]: https://github.com/alexwelcing/lupine/pull/266#discussion_r4814585328
[pilot-pr]: https://github.com/alexwelcing/lupine-rhizo/pull/164
[pilot-run]: https://github.com/alexwelcing/lupine-rhizo/actions/runs/40462195990
