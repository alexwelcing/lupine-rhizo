// One version-only upgrade. No D1 queries, migrations, research publication,
// scheduled triggers, provider probes, pilot grants or settings updates.
import { setTimeout as delay } from "node:timers/promises";
import { pathToFileURL } from "node:url";
import { check, client, path, target } from "../pi-cloud/account.mjs";
import { challenges, checkContainer, complete } from "../pi-cloud/activate.mjs";
import { inspectAgentTraces, wantsBinding } from "./inspect-agent-traces.mjs";
import { activate, active, api, script, soleVersion, unchanged, uploadVersion, worker } from "./release-model-console.mjs";

export const previous = "5a804a45ac132a6ea3309d1de7b5623f094426b3";
export const prior = "bd8b5493-8efc-4a9e-b803-49b569e05ec4";
export const revision = "0d0e6cb99fa72017ec94567bba43991f33be0248";
const piRevision = "471def23371182cb320e1295676262cd5700b0c7";
const piVersion = "9f5fc927-001a-45c9-a016-664e4059be13";
const message = "Weekly prompt coverage #290";

// A separate step uses only the existing Pi identity, with GETs throughout.
async function companion(env) {
  const pi = client(env.CLOUDFLARE_ACCOUNT_ID, env.RHIZO_PI_CLOUDFLARE_TOKEN);
  const dest = await target(pi);
  const current = async () => soleVersion((await pi(path + "/deployments")).deployments[0]);
  check(await current() === piVersion, "Unexpected Pi version");
  const info = await pi(path + "/versions/" + piVersion);
  const route = await pi(path + "/subdomain");
  check(info.id === piVersion && complete(info.resources, piRevision) &&
    route.enabled === true && route.previews_enabled === false, "Pi boundary changed");
  await checkContainer(pi);
  check(await challenges(dest) && await current() === piVersion, "Pi access or identity changed");
  console.log("Pi 100%", piVersion, piRevision, "Access challenges verified, grants absent, container isolated");
}

export function validateBase(resources, origin) {
  unchanged(resources, resources, previous, previous);
  const bindings = new Map(resources.bindings.map(b => [b.name, b]));
  const capture = bindings.get("RHIZO_EVAL_CAPTURE");
  check(wantsBinding("preserve", resources.bindings) &&
    ["AI", "ADMIN_EMAIL", "CF_ACCESS_AUD", "CF_ACCESS_TEAM_DOMAIN"].every(key => bindings.has(key)) &&
    bindings.get("RHIZO_PI_ORIGIN")?.text === origin &&
    ![...bindings.keys()].some(k => k.startsWith("RHIZO_AGENDA_EVIDENCE") || k === "AGENT_NOTEBOOK") &&
    (!capture || (capture.type === "plain_text" && capture.text === "0")) &&
    !bindings.has("DEV_MODE"), "Unexpected production boundary");
}

export async function probe(origin, secret, deployed, send = fetch) {
  const url = origin + "/admin/evals/weekly";
  const head = headers => send(url, { method: "HEAD", redirect: "manual", headers, signal: AbortSignal.timeout(10000) });
  const denied = await head({});
  check(denied.status === 403, "Expected anonymous denial");
  if (!deployed) return;
  const response = await head({ "X-Internal-Token": secret });
  check(response.status === 204 && response.headers.get("X-Rhizo-Weekly") === "1" &&
    response.headers.get("X-Rhizo-Revision") === revision &&
    response.headers.get("Cache-Control")?.includes("no-store"), "Weekly route unconfirmed");
}

// During read-back compare again with the archived baseline version. No
// dependency on a previous runner's output, client cache or upload receipt.
export async function rollout(operation, ops) {
  check(["inspect-weekly", "release-weekly"].includes(operation), "Unknown operation");
  const publishing = operation === "release-weekly";
  const live = await ops.active();
  check(!publishing || live === prior, "Baseline changed");
  const base = await ops.resources(prior);
  validateBase(base, ops.origin);
  const confirm = async id => {
    const [top, parent] = await ops.latest();
    check(top.id === id && (id === prior || parent?.id === prior), "Unexpected upload order");
    if (id !== prior) unchanged(base, await ops.resources(id), previous, revision);
    await ops.policy();
    await ops.probe(id !== prior);
    check(await ops.active() === id, "Concurrent release");
    console.log("Glim 100%", id, id === prior ? previous : revision,
      "binding inventory preserved, capture off, grants absent, Cloudflare traces 10%, anonymous 403",
      id === prior ? "baseline" : "weekly HEAD 204 revision confirmed");
  };
  await confirm(live);
  if (!publishing) return;
  const candidate = await ops.upload();
  check(candidate !== prior, "No candidate");
  unchanged(base, await ops.resources(candidate), previous, revision);
  const [top, parent] = await ops.latest();
  check(top.id === candidate && parent?.id === prior, "Unexpected staged version ancestry");
  console.log("Verified inactive candidate", candidate);
  await activate({
    active: ops.active, switchTo: ops.switchTo,
    verify: async () => {
      // Only retry propagation of the known prior deployment, never a POST.
      for (let i = 0; i < 12; i++) {
        const id = await ops.active();
        if (id === candidate) {
          try { await ops.probe(true); break; }
          catch (error) {
            if (error.message !== "Weekly route unconfirmed" || i === 11) throw error;
          }
        } else check(id === prior, "Concurrent release");
        await ops.wait();
      }
      await confirm(candidate);
    },
  }, prior, candidate);
}

async function run(operation, env) {
  check(env.GITHUB_REF === "refs/heads/main", "Expected main");
  if (operation === "inspect-pi") return companion(env);
  check(/^[a-f0-9]{32}$/.test(env.CLOUDFLARE_ACCOUNT_ID) && env.CLOUDFLARE_API_TOKEN &&
    env.INTERNAL_TASK_TOKEN && env.WEEKLY_REVISION === revision, "Missing release identity");
  const { subdomain } = await api("subdomain");
  check(/^[a-z0-9-]{1,63}$/.test(subdomain), "Unexpected account");
  const origin = "https://" + worker + "." + subdomain + ".workers.dev";
  await rollout(operation, {
    origin, active,
    latest: async () => (await api(script + "versions")).items,
    resources: async id => {
      const result = await api(script + "versions/" + id);
      check(result.id === id, "Unexpected version response");
      return result.resources;
    },
    policy: async () => {
      const report = await inspectAgentTraces(env, fetch, Date.now(), { policyOnly: true });
      check(report.status === "policy_verified", "Trace policy unavailable");
    },
    probe: deployed => probe(origin, env.INTERNAL_TASK_TOKEN, deployed),
    upload: () => uploadVersion(message, ["COMMIT_SHA:" + revision], '\n[otlp]\nbinding = "AGENT_TRACES"\n'),
    switchTo: id => api(script + "deployments", { strategy: "percentage",
      versions: [{ version_id: id, percentage: 100 }], annotations: { "workers/message": message } }),
    wait: () => delay(5000),
  });
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  run(process.argv[2], process.env).catch(error => {
    // No raw HTTP errors, production headers, URLs, or binding diffs.
    const reason = String(error.message);
    const safe = ["Unexpected Pi version", "Pi boundary changed", "Pi access or identity changed",
      "Container isolation unconfirmed", "Unexpected production boundary", "Expected anonymous denial",
      "Weekly route unconfirmed", "Baseline changed", "Unexpected upload order", "Concurrent release",
      "Trace policy unavailable", "Unexpected staged version ancestry", "Unexpected binding inventory or revision",
      "Binding or runtime drift. Candidate remains inactive.", "Inactive upload failed. Traffic unchanged.",
      "Rollback not confirmed", "Live version changed during verification", "Unexpected version response"];
    console.error("Weekly release stopped", safe.includes(reason) ||
      /^Cloudflare operation returned HTTP [0-9]{3}$/.test(reason) ? reason : "verification failed");
    process.exitCode = 1;
  });
}
