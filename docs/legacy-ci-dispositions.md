# Legacy CI dispositions: Rhizo

The [cross-repo disposition table][table] in [Lupine PR #266][lupine-pr]
governs these decisions. External cutovers remain on hold under `t_acc974bc`.

## Distill: test migration; deployment cutover on hold

**Keep both:** Rhizo's `build-distill.yml` and Lupine's
`build-atlas-distill.yml` retain their manual deploy paths. Deployed ownership
is unverified; neither repo is the designated cutover destination. The Lupine
workflow names Rhizo's Distill as maintained, but the two workflows configure
different bucket environment variable names. The audit's latest [Lupine][lupine-run]
and [Rhizo][rhizo-run] successes were push tests, not deploys; neither workflow
had a recorded manual dispatch. Require owner-confirmed ownership and read-only
evidence of live image provenance, runtime environment parity, and effective
replacement access before deleting either copy. Registered secret names alone
do not verify access.

Rhizo's `verify.yml` now runs both candidate-order suites against a locked release
build of the local CLI. Keep the same checks in the existing manual workflow
until cutover so it does not lose its pre-deploy gate.

## Glim: canonical Think deploy and keep-both holds

- **Compute:** keep both unchanged, including after #266. Lupine retains its
  path-filtered `main` push trigger and manual dispatch; Rhizo stays manual-only.
  Rhizo owns the maintained source, but its [only recorded run][compute-run]
  failed secret preflight before cloud auth. Require evidence of effective
  identity/access and runtime parity for any handoff, and retire the old
  automatic trigger before arming a replacement.
- **Eval and relay:** keep both copies as a safety hold. Rhizo lacks the required
  Phoenix/OpenAI configuration identified in the table; keep the Rhizo triggers
  manual-only. The same missing config affects the [manual eval fallback][eval-review];
  keep its Lupine copy until Rhizo can actually replace it.
- **Evolver:** keep both for now. Lupine sets `EVOLVER_ENABLED=1`; Rhizo has no
  such Actions variable and stays plan-only. No schedule or variable changes here.
- **Think deploy:** keep the canonical Rhizo `deploy-glim-think.yml` manual-only
  and unchanged, backed by a [successful manual deploy][think-run]. #266 proposes
  removing only the duplicate Lupine Think deploy copy, now manual-only; see
  the table for its historical runs and trigger change.
- **M3 generator:** keep both identical manual workflows. [Lupine ran
  successfully][m3-run], but Rhizo has no recorded run. A registered token name
  is not proof of effective access to the generator endpoint. Retain both until
  independent evidence verifies Rhizo's access.

The table's four intentional keep-both cases (`glim-think.yml`, `lean-spec.yml`,
`paper-build.yml`, `verify.yml`) remain repository-specific.

## Branch-only retirement

[Rhizo PR #164][pilot-pr] removes the private-evidence pilot from its owning
branch, not from `main`, where it is already absent. The only push trigger
matched edits to the workflow file itself; the sole job was unconditionally
skipped on [its last run, 2026-10-27][pilot-run]. The one-time executor is not
needed for the separately tracked acceptance. No cloud resources are removed.

[table]: https://github.com/alexwelcing/lupine/blob/7c6c90fad7fa47a8c86ee88192e63e685baa6d0d/docs/legacy-ci-dispositions.md
[lupine-pr]: https://github.com/alexwelcing/lupine/pull/266
[lupine-run]: https://github.com/alexwelcing/lupine/actions/runs/43456190957
[rhizo-run]: https://github.com/alexwelcing/lupine-rhizo/actions/runs/43455968073
[compute-run]: https://github.com/alexwelcing/lupine-rhizo/actions/runs/27733663604
[think-run]: https://github.com/alexwelcing/lupine-rhizo/actions/runs/39058685479
[m3-run]: https://github.com/alexwelcing/lupine/actions/runs/27283587717
[eval-review]: https://github.com/alexwelcing/lupine/pull/266#discussion_r4814585328
[pilot-pr]: https://github.com/alexwelcing/lupine-rhizo/pull/164
[pilot-run]: https://github.com/alexwelcing/lupine-rhizo/actions/runs/40462195990
