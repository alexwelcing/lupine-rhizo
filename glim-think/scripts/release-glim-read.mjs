// One version-only upgrade. No D1 queries, migrations, research publication,
// scheduled triggers, provider probes, pilot grants or settings updates.
import { setTimeout as delay } from "node:timers/promises";
import { pathToFileURL } from "node:url";
import { check, client, path, target } from "../pi-cloud/account.mjs";
import { challenges, checkContainer, complete } from "../pi-cloud/activate.mjs";
import { inspectAgentTraces, wantsBinding } from "./inspect-agent-traces.mjs";
import { activate, active, api, script, soleVersion, unchanged, uploadVersion, worker } from "./release-model-console.mjs";

export const previous = "de8f3435f3e39cc7d0d9ecbbdd5d3c5c18bffcf6";
export const prior = "7b1ab337-4c5e-48aa-8da0-3472ceb141b9";
export const revision = "db538e1b1bdab6bc8266f16afa1d3e372d8986eb";
const piRevision = "537e6afca0622e0916a687cfaeb1adf167e0bcca";
const piVersion = "5136ca5f-dd2e-45a8-b446-b0827d3249d7";
const message = "Isolate lookup failures and bound elastic screen claims #309 #310";

// Labels for the eight recordCronRun call sites in the pinned scheduled.ts.
// The latest visible start can predate this deployment or be a manual run.
// Never copy an unknown name, the source row or error text into a receipt.
const workloads = new Map([
  ["daily-vignette", "daily illustration"], ["proof-jobs", "proof coordination"],
  ["smoketest", "smoke check"], ["durable-lease-reconciler", "lease reconciliation"],
  ["hourly-broadcast", "lab broadcast"], ["research-orchestrator", "research orchestration"],
  ["critique-drain", "critique processing"], ["nightly-fleet", "fleet dispatch"],
]);

function utc(value) {
  const ms = typeof value === "string" && value.length === 24 ? Date.parse(value) : NaN;
  return Number.isFinite(ms) && new Date(ms).toISOString() === value ? ms : NaN;
}

// recordCronRun logs *after* the heartbeat update. /health includes at most
// five recent signals, without a shared run ID. A unique near-time match
// is a lead only. Never print or persist the message, even on malformed input.
function adjacentSignal(errors, finish) {
  if (!Number.isFinite(finish) || !Array.isArray(errors) || errors.length > 5) return;
  const matchingSource = errors.filter(e => e?.source === "cron:research-orchestrator");
  if (matchingSource.some(e => !Number.isFinite(utc(e.occurred_at)))) return;
  const matches = matchingSource.filter(e => {
    const elapsed = utc(e.occurred_at) - finish;
    return elapsed >= 0 && elapsed <= 2000;
  });
  if (matches.length !== 1) return;
  const { message } = matches[0];
  if (typeof message !== "string" || !message || message.length > 2000) return;
  if (message === "Concurrent research job reservation failed") return "reservation conflict";
  if (/^D1_ERROR: (no such (table|column|function):|table \w+ has no column named )/.test(message)) return "D1 schema";
  if (/^D1_ERROR: (too many SQL variables|statement too long|database or disk is full)\b/i.test(message)) return "D1 limit";
  if (/^D1_ERROR: .*\bSQLITE_CONSTRAINT\w*\b/.test(message)) return "D1 constraint";
  if (message.startsWith("D1_TYPE_ERROR:")) return "D1 binding";
  if (message.startsWith("D1_ERROR:")) return "D1";
  if (/^KV PUT failed: 429\b/.test(message)) return "KV write 429";
  if (message.startsWith("KV PUT failed:")) return "KV write";
  if (/^Queue send failed:/i.test(message)) return "queue send";
  if (message.startsWith("Cannot read private member ")) return "runtime receiver";
  if (message === "Cannot read properties of null (reading 'element_idx')") return "null rotation";
  if (/^Too many subrequests\b/.test(message)) return "subrequest limit";
  return "unclassified";
}

function failureSummary(row, errors) {
  const workload = workloads.get(row.cron_name);
  if (!workload) return { workload: "unknown" };
  const { last_started_at: start, last_duration_ms: duration } = row;
  const ms = utc(start);
  const startedAt = Number.isFinite(ms) ? start : null;
  const durationMs = Number.isSafeInteger(duration) && duration >= 0 && duration <= 86400000 ? duration : null;
  const receipt = { workload, startedAt, durationMs };
  if (row.cron_name === "research-orchestrator" && durationMs !== null) {
    const signal = adjacentSignal(errors, ms + durationMs);
    if (signal) receipt.adjacentSignal = signal;
  }
  return receipt;
}

// Match the two public /health degradation predicates. Keep the independent
// inspection free of raw errors, job IDs, cron names and research content.
export async function healthSignals(origin, expected, send = fetch) {
  const reply = await send(origin + "/health?check=" + Date.now(), {
    method: "GET", redirect: "error", credentials: "omit", signal: AbortSignal.timeout(10000),
  });
  check(reply.status === 200 && !reply.redirected, "Public health unavailable");
  const data = await reply.json();
  const { cron_runs: rows, last_smoketest: last } = data?.observability ?? {};
  check(data?.commit_sha === expected && Array.isArray(rows) && rows.length <= 10 &&
    rows.every(row => typeof row?.last_outcome === "string"), "Public health unconfirmed");
  const smoke = last?.overall_outcome === "fail" ? "failed" :
    last?.overall_outcome === "pass" ? "passed" : "unknown";
  const single = rows.filter(row => row.cron_name === "research-orchestrator").length === 1;
  const failures = rows.filter(row => ["failed", "failure", "fail"].includes(row.last_outcome))
    .map(row => failureSummary(row, single ? data.observability.recent_errors : undefined));
  const scheduled = failures.length ? "failure_visible" : rows.length ? "no_failure_visible" : "unknown";
  const status = smoke === "failed" || scheduled === "failure_visible" ? "degraded" : "ok";
  check(status === data.status, "Public health unconfirmed");
  const receipt = { status, smoke, scheduled, failures };
  // A healthy sample can hide a still-running replacement. Only report an
  // explicitly successful hourly heartbeat with a well-formed start time.
  const hourly = single && rows.find(row => row.cron_name === "research-orchestrator");
  if (hourly && hourly.last_outcome === "success" && Number.isFinite(utc(hourly.last_started_at))) {
    receipt.lastHourlySuccess = hourly.last_started_at;
  }
  return receipt;
}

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

class PreviousRevision extends Error {}

export async function probe(origin, secret, deployed, send = fetch) {
  const routes = [
    ["/admin/evals/weekly", "X-Rhizo-Weekly"],
    ["/admin/research/job-status", "X-Rhizo-Job-Status"],
    ["/admin/research/job-status", "X-Rhizo-Job-Status", true],
  ];
  let lagging = false;
  for (const [path, marker, manifest] of routes) {
    const head = headers => send(origin + path, { method: "HEAD", redirect: "manual",
      headers: manifest ? { ...headers, "X-Rhizo-Job-Manifest": "1" } : headers, signal: AbortSignal.timeout(10000) });
    check((await head({})).status === 403, "Expected anonymous denial");
    const response = await head({ "X-Internal-Token": secret });
    // Both revisions must preserve the opt-in manifest marker.
    check(response.status === 204 && response.headers.get(marker) === "1" &&
      response.headers.get("X-Rhizo-Job-Manifest") === (manifest ? "1" : null) &&
      response.headers.get("Cache-Control")?.split(",").some(token => token.trim().toLowerCase() === "no-store"),
      "Private route unconfirmed");
    const sha = response.headers.get("X-Rhizo-Revision");
    if (deployed && sha === previous) lagging = true;
    else check(sha === (deployed ? revision : previous), "Private revision unconfirmed");
  }
  if (lagging) throw new PreviousRevision("Private route unconfirmed");
}

export async function rollout(operation, ops) {
  check(["inspect-job-manifest", "release-evidence-screens"].includes(operation), "Unknown operation");
  const publishing = operation === "release-evidence-screens";
  const live = await ops.active();
  check(!publishing || live === prior, "Baseline changed");
  const base = await ops.resources(prior);
  validateBase(base, ops.origin);
  const confirm = async id => {
    const [top, parent] = await ops.latest();
    if (id === prior && top?.id !== prior && !publishing) {
      // Only a verified rollback can explain an inactive newer upload.
      // This path is read-only. It never authorizes a second attempt.
      const [restored, switched, earlier] = await ops.history();
      check(parent?.id === prior && earlier && soleVersion(restored) === prior &&
        soleVersion(switched) === top?.id && soleVersion(earlier) === prior, "Rollback history changed");
      unchanged(base, await ops.resources(top.id), previous, revision);
    } else {
      check(top?.id === id && (id === prior || parent?.id === prior), "Unexpected staged version ancestry");
      if (id !== prior) unchanged(base, await ops.resources(id), previous, revision);
    }
    await ops.policy();
    await ops.probe(id !== prior);
    check(await ops.active() === id, "Concurrent release");
    console.log("Glim 100%", id, id === prior ? previous : revision,
      "binding inventory preserved, capture off, grants absent, Cloudflare traces 10%, anonymous 403",
      "weekly, status and manifest HEAD 204 revision confirmed");
  };
  await confirm(live);
  if (!publishing) return;
  check((await ops.latest())[0]?.id === prior && await ops.active() === prior, "Concurrent release");
  const candidate = await ops.upload();
  check(candidate !== prior, "No candidate");
  unchanged(base, await ops.resources(candidate), previous, revision);
  await ops.policy();
  const [top, parent] = await ops.latest();
  check(top?.id === candidate && parent?.id === prior, "Unexpected staged version ancestry");
  console.log("Verified inactive candidate", candidate);
  await activate({
    active: ops.active, switchTo: ops.switchTo,
    verify: async () => {
      let passed = false;
      for (let i = 0; i < 12; i++) {
        const id = await ops.active();
        if (id === candidate) {
          try {
            // Require two consecutive complete sweeps. An otherwise valid
            // prior response on either pass resets both. Never retry a POST,
            // an auth or marker failure, or an unknown revision.
            if (passed) {
              await confirm(candidate);
              return;
            }
            await ops.probe(true);
            passed = true;
          } catch (error) {
            if (!(error instanceof PreviousRevision)) throw error;
            passed = false;
            console.log("Protected HEAD still served the verified prior revision");
          }
        } else {
          check(id === prior, "Concurrent release");
          passed = false;
        }
        if (i < 11) await ops.wait();
      }
      throw new Error("Candidate did not converge");
    },
  }, prior, candidate);
}

async function run(operation, env) {
  check(env.GITHUB_REF === "refs/heads/main", "Expected main");
  if (operation === "inspect-pi") return companion(env);
  check(/^[a-f0-9]{32}$/.test(env.CLOUDFLARE_ACCOUNT_ID) && env.CLOUDFLARE_API_TOKEN &&
    env.INTERNAL_TASK_TOKEN && env.GLIM_READ_REVISION === revision, "Missing release identity");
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
    probe: async deployed => {
      await probe(origin, env.INTERNAL_TASK_TOKEN, deployed);
      if (operation === "inspect-job-manifest") {
        const { status, smoke, scheduled, failures, lastHourlySuccess } = await healthSignals(origin, deployed ? revision : previous);
        console.log("Public health", status, "latest smoke", smoke, "scheduled sample", scheduled);
        if (lastHourlySuccess) console.log("Latest successful research heartbeat started", lastHourlySuccess);
        if (failures.length) console.log("Public failed checks", JSON.stringify(failures));
      }
    },
    history: async () => (await api(script + "deployments")).deployments,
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
      "Private route unconfirmed", "Private revision unconfirmed", "Baseline changed", "Concurrent release",
      "Trace policy unavailable", "Unexpected staged version ancestry", "Unexpected binding inventory or revision",
      "Binding or runtime drift. Candidate remains inactive.", "Candidate did not converge", "Rollback history changed",
      "Inactive upload failed. Traffic unchanged.", "Invalid staged version", "Rollback not confirmed", "Live version changed during verification", "Unexpected version response"];
    console.error("Glim release stopped", safe.includes(reason) ||
      /^Cloudflare operation returned HTTP [0-9]{3}$/.test(reason) ? reason : "verification failed");
    process.exitCode = 1;
  });
}
