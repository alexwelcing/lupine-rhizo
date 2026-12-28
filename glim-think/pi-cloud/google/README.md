# Google OAuth for hosted Pi Roam

The hosted deployment starts with Google **off**, no Google binding and
zero approved spend. The Worker uses the existing private Pi namespace for
the shared meter. The release pin and any activation require separate review. Do not
change an active agent pilot, its grants or its deployment pins to test this.

## Which account pays

- [Consumer Code Assist and Gemini CLI sign-in ended](https://developers.google.com/gemini-code-assist/docs/deprecations/code-assist-individuals).
  [Google's separate Ultra pilot](https://blog.google/innovation-and-ai/technology/developers-tools/google-ai-ultra-eligible-coding-agents/)
  lists Pi through January 9, 2027 for eligible personal accounts. In stock
  Pi Roam 1.12.0 an eligible person can use Settings → New → Model provider
  → Google AI Ultra plan → Sign in on their own device. Check the app name
  and unpaid service terms before consenting. Do not connect that login to
  this Worker or use it for shared cloud work. The pinned pi-ai SDK also
  requires separate client approval for custom apps. Never copy a partner
  client, callback or refresh token.
- [Gemini Developer API](https://ai.google.dev/gemini-api/docs/billing)
  has its own project, tier and terms. Glim's historical gateway alias
  `google-vertex-ai` uses the AI Studio key route. Hosted Pi and Roam normally
  use the pinned Workers AI binding. Neither route is a Google OAuth grant.
- This adapter uses the [Google Cloud Gemini platform](https://docs.cloud.google.com/gemini/platform/machine-learning/authentication)
  publisher-model endpoint on `aiplatform.googleapis.com`. Usage accrues to
  the approved Cloud project. Check [developer benefits](https://developers.google.com/profile/help/benefits)
  and Billing → Credits for redemption, account, eligible SKUs, dates and
  remaining balance. Treat credits as zero until verified. Review the actual
  billing report after every canary. A budget alert does not stop spend.

## Approval and setup

Obtain explicit approval for the specific project ID and number, existing
billing account, Worker ID, Google identity grant, global processing,
public text scope, agent aliases, expiry, per-agent and total limits and
maximum incremental spend. Verify whether this [beta binding](https://developers.cloudflare.com/workers/configuration/federated-credentials/google-cloud/)
is available on the account. Stop if activation requires a plan, billing or
permission change outside the approval. Use a dedicated empty project where
possible. The prediction permission is project-wide. Restrict who can
modify this Worker or grant roles in that project.

1. In Cloud Console select the approved project. Under APIs & Services
   verify IAM, Security Token Service, Cloud Resource Manager and the
   Gemini platform (Vertex AI, `aiplatform.googleapis.com`) APIs. Enabling a
   missing service or attaching billing is a separate authorized operation.
2. In IAM & Admin → Workload Identity Federation create a dedicated global
   pool and an OIDC provider. Obtain the account and stable deployed Worker
   IDs from Cloudflare. Use issuer
   `https://oidc.cloudflare.com/accounts/<ACCOUNT_ID>/federated`, the default
   provider audience, mapping `google.subject=assertion.sub` and condition
   `assertion.sub == 'worker:<WORKER_ID>' && assertion.execution == 'deployed'`.
   Do not reuse the GitHub Actions pool or a user/service account.
3. In IAM & Admin → Roles create a project custom role with only
   [`aiplatform.endpoints.predict`](https://docs.cloud.google.com/gemini-enterprise-agent-platform/reference/rest/v1/projects.locations.endpoints/generateContent).
   In IAM grant it only to
   `principal://iam.googleapis.com/projects/<PROJECT_NUMBER>/locations/global/workloadIdentityPools/<POOL_ID>/subject/worker:<WORKER_ID>`.
   Use direct [workload federation](https://docs.cloud.google.com/iam/docs/workload-identity-federation).
   No OAuth consent screen, desktop client, key, impersonation, account-wide
   role or Workspace delegation is needed. Investigate any denial before
   considering additional permissions.
4. Release owner, stage the following binding **in private release config**
   together with the reviewed settings. Keep identifiers out of commits.
   The binding supplies the Cloud OAuth scope. IAM limits its permissions.
   Cloudflare exchanges and refreshes short-lived tokens in isolated runtime
   memory. Worker code never reads, logs, forwards or persists a token.

```json
{
  "federated_credentials": [{
    "binding": "PI_GOOGLE_WIF",
    "provider": "gcp",
    "workload_identity_provider": "projects/<PROJECT_NUMBER>/locations/global/workloadIdentityPools/<POOL_ID>/providers/<PROVIDER_ID>",
    "scopes": ["https://www.googleapis.com/auth/cloud-platform"]
  }]
}
```

5. Set `PI_GOOGLE_MODE` to `check` and `PI_GOOGLE_POLICY` to a JSON string
   with the following shape. Replace each placeholder with a reviewed
   value. Use positive integers and set budgets and attempts to zero
   for the permission check. Use Unix milliseconds for
   expiry, USD millionths for budgets and distinct lowercase aliases.
   No settings are included in the checked-in deployment.

```text
{
  "provider":"google-vertex", "model":"gemini-3.1-flash-lite",
  "project":"<PROJECT_ID>", "location":"global", "data":"public-text",
  "revision":<MONOTONIC_VERSION>, "expiresAt":<EXPIRY_MS>,
  "budgetMicros":<TOTAL>, "concurrent":<TOTAL_SLOTS>, "attempts":<TOTAL_STARTS>,
  "agents":[{"agent":"<ALIAS>", "budgetMicros":<AGENT_TOTAL>,
             "concurrent":<AGENT_SLOTS>, "attempts":<AGENT_STARTS>}]
}
```

6. At `/rhizo`, expand **Google Cloud · Pi Roam** and choose **Show limits**
   for a local check. **Check permission** sends only the permission
   name to [projects.testIamPermissions](https://docs.cloud.google.com/resource-manager/reference/rest/v1/projects/testIamPermissions).
   [Cloud Resource Manager is free](https://cloud.google.com/resource-manager/pricing).
   This verifies a permission at that instant. It cannot verify model
   availability, billing, credits or a successful generation. Ordinary
   Worker and storage use can still incur infrastructure charges.
7. Only after approval for paid inference, stage a higher revision with
   `PI_GOOGLE_MODE=enabled` and `containers[0].images.base.build_vars` set to
   `{"PI_GOOGLE_PROFILE":"enabled"}` through a reviewed protected release.
   The optional model must be listed in the read-only device profile.
   Never change the device policy to allow user-defined providers. Start
   with one authorized synthetic question and a one-attempt limit. Verify
   usage, private routing, revocation and billing before expansion.

## Using the signed operator console

Keep the console open in one tab and start Roam from another. Opening Roam
starts metered compute. Back in the console, refresh the lease and choose
**Show limits**. Select the authorized agent budget and enter the exact public
text or choose **Use public nickel brief**. **Approve one metered request**
returns a command for up to five minutes. Copy it into a new Roam chat,
explicitly select **rhizo-google** and **gemini-3.1-flash-lite**, then send.
No other model can redeem the command. Check the counters before approving
anything else. Save and stop Roam when done.

Agent labels are operator-assigned budget buckets. They grant no independent
access to a caller. This release does not authorize automatic requests from
the private review Workflows or enable them to issue their own approvals.

## Meter and rollback

The operator approves one exact public question for one alias in a live
Roam lease. A new approval replaces the prior one for that alias. A prompt
hash, random selector, lease and expiry live in the private meter for
matching. Expired permits are ignored and pruned on subsequent writes.
Only the approved text goes to Google. The public-text filter catches
common mistakes, so also review every line yourself. No private records,
credentials, system context, attachments, history, tools or model-generated
follow-ups. Roam's private checkpoint can retain the pasted question and
answer. Model output is advice only.

The single SQLite meter counts starts, active slots, outcomes and token
totals across all sessions and operators. One write consumes a permit and
holds both budgets before dispatch. [Global Standard rates](https://cloud.google.com/model-garden/pricing)
for [3.1 Flash-Lite](https://docs.cloud.google.com/gemini/platform/models/gemini/3-1-flash-lite)
on December 28, 2026 were $0.25/M text input and $1.50/M output including
reasoning. A full-window hold is $0.360448 (1,048,576 input and 65,536
output), even for the requested 1,024 output limit. A smaller remaining
budget blocks dispatch. Valid usage settles to an uncached estimate rounded
up to one microdollar. For example 1,000 input and 500 output cost about
$0.001. Missing usage, denial, throttle or timeout retains the hold.
Check rates before each release. These limits cover this route alone and
exclude taxes, infrastructure, price changes and other Cloud usage.

Use **stop** to retire all pending approvals, abort active requests where
possible and discard late output. Dispatched requests can still be charged.
Remove the project IAM grant, disable the provider and remove the binding
and both settings and rebuild without the optional profile in a protected release.
Allow for IAM propagation and
cached token expiry. Verify denial and restore the previous approved
Worker without clearing SQLite or Roam checkpoints. Changing the policy
or re-enabling after stop requires a higher reviewed revision. Counters
survive restarts, day changes and revisions. No automatic resets, model
substitution, credential fallback or request retries.

Run `node --test test/google.test.mjs` from `glim-think/pi-cloud` after
installing the two pinned npm trees. The suite uses local workerd, SQLite
and simulated credential responses. No Google account is required.
