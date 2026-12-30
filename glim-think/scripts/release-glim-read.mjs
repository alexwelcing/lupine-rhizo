// Version-only upgrade plus one authenticated deployment report after verification.
// No migrations, research publication, trigger changes, provider probes or new grants.
import { setTimeout as delay } from "node:timers/promises";
import { pathToFileURL } from "node:url";
import { check, client, path, target } from "../pi-cloud/account.mjs";
import { challenges, checkContainer, complete } from "../pi-cloud/activate.mjs";
import { inspectAgentTraces, wantsBinding } from "./inspect-agent-traces.mjs";
import { reportOps } from "./report-ops.mjs";
import { activate, active, api, script, soleVersion, unchanged, uploadVersion, worker } from "./release-model-console.mjs";

export const previous = "d8900009a56a2dd465f714510c1159c10cc06756";
export const prior = "b35e4efb-5811-4f80-8032-a3c56614dbed";
export const revision = "da3e907251db76ef5e2596bfaa3542adb41b2573";
const piRevision = "537e6afca0622e0916a687cfaeb1adf167e0bcca";
const piVersion = "5136ca5f-dd2e-45a8-b446-b0827d3249d7";
const message = "Check elastic references and project public hypotheses with private panel review #316 #317";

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

// Match the public /health degradation predicates. Keep the independent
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
    last?.overall_outcome === "pass" ? "passed" : last?.overall_outcome === "pending" ? "pending" : "unknown";
  const progress = data.observability.evaluator;
  if (expected === revision) {
    check(progress?.name === "evaluator-progress" && ["unknown", "fail", "pass", "pending"].includes(progress.outcome),
      "Public health unconfirmed");
  }
  const single = rows.filter(row => row.cron_name === "research-orchestrator").length === 1;
  const failures = rows.filter(row => ["failed", "failure", "fail"].includes(row.last_outcome))
    .map(row => failureSummary(row, single ? data.observability.recent_errors : undefined));
  const scheduled = failures.length ? "failure_visible" : rows.length ? "no_failure_visible" : "unknown";
  const status = smoke === "failed" || scheduled === "failure_visible" ||
    ["fail", "unknown"].includes(progress?.outcome) ? "degraded" : "ok";
  check(status === data.status, "Public health unconfirmed");
  const receipt = { status, smoke, scheduled, failures };
  if (expected === revision) {
    const states = {
      pass: ["completed", "abstained", "reproduced", "no registered test"],
      pending: ["pending within grace"], unknown: ["unlinked evaluation"], fail: [],
    };
    receipt.evaluator = states[progress.outcome].includes(progress.notes) ? progress.notes : progress.outcome;
  }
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
  check(["inspect-version", "inspect-job-manifest", "release-operational-evidence"].includes(operation), "Unknown operation");
  const publishing = operation === "release-operational-evidence";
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
  // Reporting is outside the activation rollback handler. An ambiguous POST
  // must never trigger a second switch, automatic retry or invented outcome.
  await ops.report();
  check(await ops.active() === candidate, "Concurrent release");
}

export async function deploymentReceipt(origin, env, publish, send = fetch) {
  const error = "Verified deployment report unconfirmed";
  const { GITHUB_REPOSITORY: repo, GITHUB_WORKFLOW: workflow, GITHUB_RUN_ID: run } = env;
  check(repo === "alexwelcing/lupine-rhizo" && workflow === "Release reviewed Glim versions" &&
    env.GITHUB_SERVER_URL === "https://github.com" && env.GITHUB_REF_NAME === "main" && /^[0-9]{1,20}$/.test(run), error);
  if (publish) {
    await reportOps("glim-think", {
      WORKER_URL: origin, INTERNAL_TASK_TOKEN: env.INTERNAL_TASK_TOKEN,
      GITHUB_REPOSITORY: repo, GITHUB_WORKFLOW: workflow, GITHUB_RUN_ID: run,
      GITHUB_REF_NAME: "main", GITHUB_SERVER_URL: env.GITHUB_SERVER_URL,
      GITHUB_SHA: revision, JOB_STATUS: "success",
    }, send).catch(() => { throw new Error(error); });
  }
  const reply = await send(origin + "/ops/deployments?service=glim-think&limit=1&check=" + Date.now(), {
    method: "GET", credentials: "omit", redirect: "error", signal: AbortSignal.timeout(10000),
  });
  check(reply.status === 200 && !reply.redirected, error);
  const { deployments } = await reply.json();
  const row = deployments?.[0];
  check(Array.isArray(deployments) && deployments.length === 1 && row?.repo === repo &&
    row.workflow === workflow && row.status === "success" && row.service === "glim-think" &&
    row.commit_sha === revision && row.branch === "main" && typeof row.run_id === "string" &&
    /^[0-9]{1,20}$/.test(row.run_id) && (!publish || row.run_id === run) &&
    row.run_url === `https://github.com/${repo}/actions/runs/${row.run_id}` &&
    Number.isFinite(utc(row.completed_at)), error);
  return { run: row.run_id, completedAt: row.completed_at, revision };
}

async function run(operation, env) {
  check(env.GITHUB_REF === "refs/heads/main", "Expected main");
  if (operation === "inspect-pi") return companion(env);
  check(/^[a-f0-9]{32}$/.test(env.CLOUDFLARE_ACCOUNT_ID) && env.CLOUDFLARE_API_TOKEN &&
    env.INTERNAL_TASK_TOKEN && env.GLIM_READ_REVISION === revision, "Missing release identity");
  const { subdomain } = await api("subdomain");
  check(/^[a-z0-9-]{1,63}$/.test(subdomain), "Unexpected account");
  const origin = "https://" + worker + "." + subdomain + ".workers.dev";
  const report = async publish => {
    const receipt = await deploymentReceipt(origin, env, publish);
    console.log("Verified release report", JSON.stringify(receipt));
  };
  await rollout(operation, {
    report: () => report(true),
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
      // inspect-version uses only control-plane metadata and protected HEADs.
      if (operation === "inspect-job-manifest") {
        const { status, smoke, scheduled, failures, lastHourlySuccess, evaluator } = await healthSignals(origin, deployed ? revision : previous);
        console.log("Public health", status, "latest smoke", smoke, "scheduled sample", scheduled);
        if (deployed) {
          console.log("Public evaluator", evaluator);
          await report(false);
        }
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
    const safe = ["Verified deployment report unconfirmed", "Unexpected Pi version", "Pi boundary changed", "Pi access or identity changed",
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
