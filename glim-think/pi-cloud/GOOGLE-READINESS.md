# Google packet release checks

**Current release scope** — Google off, zero approved attempts and zero
approved spend. Run these commands from `glim-think/pi-cloud` after the
pinned parent and Worker installs. No cloud credentials are needed.

```sh
node google-readiness.mjs
node --test test/google-readiness.test.mjs
node --test --test-name-pattern='no-inference packet' test/google-packet.test.mjs
```

The first command checks the tracked manifest. The second uses synthetic
control-plane data. The third rehearses the actual private Workflow and
shared meter against simulated Worker identity. Neither a local success
nor a credit balance authorizes a live deployment or inference. The release
workflow uses this offline check and validates the packaged callers with
simulated credentials. Existing protected inspection also rejects a live
Google flag, service or federated binding on the disabled release.

## After separate approval for an identity-only check

1. Review the [exact setup and revocation procedure](google/README.md).
   Use only the approved dedicated project, deployment and callers. Check
   the project ID and number against Cloud Console. Verify that a project
   intended to be unbilled has no attached billing account. Do not enable
   a service, create a project, attach billing, grant access or change an
   existing budget merely to make a check pass.
2. A separately reviewed check-only release needs both modes set to
   `check`, explicit zero limits, the scoped federation, private OIDC
   callers, and the fixed public-text assignments. Leave the image profile
   off. Inspect Worker identity through the
   [Workers API](https://developers.cloudflare.com/workers/configuration/federated-credentials/oidc-identity/).
   Compare immutable Worker IDs, version IDs and the active release SHA
   with the reviewed release record. A display name is insufficient.
   Use the [packet instructions](google/README.md#future-private-release-only)
   for one dry-run instance per task. Only these non-inference receipts
   are eligible for the following verification. Hosting a caller and
   running a Workflow can incur ordinary cloud infrastructure charges.
3. In a protected location outside this repository maintain one reviewed
   JSON plan. Replace all placeholders. Include every approved caller.
   `revision` is the Pi release commit. Use SHA-256 over the exact UTF-8
   bytes of the private policy string for `policySha256`. Confirm both
   version IDs independently from their deployment receipts.

```json
{
  "project":"<PROJECT_ID>", "number":"<PROJECT_NUMBER>",
  "account":"<CLOUDFLARE_ACCOUNT_ID>", "gateway":"<PI_WORKER_ID>",
  "pool":"<POOL_ID>", "oidc":"<PROVIDER_ID>", "role":"<PROJECT_ROLE_ID>",
  "revision":"<PI_RUNTIME_SHA>", "version":"<PI_VERSION_UUID>",
  "policySha256":"<APPROVED_POLICY_SHA256>",
  "callers":[{"name":"<CALLER_NAME>", "workflow":"<WORKFLOW_NAME>",
              "id":"<CALLER_WORKER_ID>", "version":"<CALLER_VERSION_UUID>",
              "agent":"<ALIAS>"}]
}
```

4. Have the release owner independently pin the exact approved plan's
   file digest as `PI_GOOGLE_REVIEW_SHA256`, including any final newline.
   Never derive it from the live target during verification. An authorized
   operator with existing read access must use a trusted protected checkout.
   Use its existing scoped Cloudflare API environment, existing Google Cloud
   CLI identity and authenticated [Cloudflare Access CLI](https://developers.cloudflare.com/cloudflare-one/access-controls/cli-commands/)
   session for Pi. Do not copy a browser cookie, OAuth token or secret
   into the plan or a terminal command. The CLI can request human sign-in.
   Do not grant permission or change accounts without approval.

```sh
node google-readiness.mjs --verify < "$APPROVED_PLAN"
```

5. Check for a successful exit and the final `mode=check` result with zero
   attempts and microdollars. The script reads project, pool, provider,
   custom role and project IAM metadata. It verifies the sole provider,
   exact federated issuer and deployed subject, default Google provider
   audience and direct prediction-only grant. It checks the 100% serving
   versions, account, global publisher endpoint, binding configuration,
   caller identities, closed caller routes and each successful dry-run
   receipt. A service selector can be absent in account metadata. A
   conflicting selector blocks verification. The scoped dry-run receipt is
   required in either case.
6. The only operator calls are status, the existing
   [permission probe](https://docs.cloud.google.com/resource-manager/reference/rest/v1/projects/testIamPermissions),
   and status again. The probe tests the gateway binding through Cloud
   Resource Manager. It sends no prompt. No Workflow starts and there
   is no generation or billing API call. A missing field or denial requires
   investigation. Never bypass the release pin, Access or an IAM check.

A successful readback is point-in-time evidence. It cannot establish
inherited access, absence of other project users or workloads, entitlement
to a model, provider pricing, an invoice, or successful inference. Check
the project inventory, org policies, billing and credits independently.
A failed or stale check is a stop. The readiness command cannot enable
the provider or change an approval.

## Before any separately approved paid canary

- In the [Developer Program benefits](https://developers.google.com/profile/help/benefits)
  check the original benefit activation date and **Always use this billing
  account** status. Monthly credits follow the activation anniversary.
  Neither the first of the month nor the consumer subscription renewal
  establishes a grant. Applied credits cannot transfer to another account.
  Verify the actual account, remaining balance, expiry and eligible model
  SKU immediately before any test. Treat unverified credit coverage as zero.
- If separately authorized and eligible, in Cloud Billing → Budgets &
  alerts → Create budget choose a [spend cap](https://docs.cloud.google.com/billing/docs/how-to/budgets-spend-caps)
  for exactly the dedicated project and the Gemini platform service
  `aiplatform.googleapis.com`. Confirm the approved target, calendar
  period and **Configured** status. An alerts-only budget cannot enforce
  a cap. Stop if the account or service is ineligible or the approved
  target is unsupported.
- This is a second backstop. Google enforces on gross estimated list-price
  usage before savings or credits. A cap can overshoot, in-flight work may
  still bill and the block lifts at the next period, normally monthly.
  Do not raise or lift a cap to finish work.
- Keep the internal aggregate and per-agent ceilings at one attempt, one
  slot and the authorized gross maximum. The current conservative hold is
  360448 microdollars. A smaller ceiling prevents dispatch. Issue exactly
  one short-lived public assignment to one caller. Never retry or fall
  back. Pi never resets the meter automatically. Stop immediately, remove
  the grant and compare the receipt and gross and net billing reports
  before considering further work.
