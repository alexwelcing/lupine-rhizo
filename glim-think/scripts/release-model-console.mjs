// Single managed Pi rollout of #242. Run from the locked Worker project.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readFileSync, writeFileSync, unlinkSync } from "node:fs";
import { resolve } from "node:path";
import { setTimeout as wait } from "node:timers/promises";
import { pathToFileURL } from "node:url";

const baselines = new Set(["405ebeec930312a7e91a8bd63378ef060a6184f7", "19b4f6317551f343c1ae8fccc79a89ba622283d8"]);
const revision = process.env.GITHUB_SHA;
export const worker = "glim-think-v1";
const uuid = /^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/;
const { CLOUDFLARE_ACCOUNT_ID: account, CLOUDFLARE_API_TOKEN: token, INTERNAL_TASK_TOKEN: internal } = process.env;
const scope = "https://api.cloudflare.com/client/v4/accounts/" + account + "/workers/";
export const script = "scripts/" + worker + "/";

function requireState(ok, message) { if (!ok) throw new Error(message); }

export async function api(path, payload) {
  const response = await fetch(scope + path, {
    method: payload ? "POST" : "GET", redirect: "error", signal: AbortSignal.timeout(30000),
    headers: { Authorization: "Bearer " + token, "Content-Type": "application/json" },
    body: payload ? JSON.stringify(payload) : undefined,
  });
  requireState(response.ok, "Cloudflare operation returned HTTP " + response.status);
  const data = await response.json();
  requireState(data.success === true, "Cloudflare operation failed");
  return data.result;
}

export function soleVersion(deployment) {
  const entries = deployment?.versions;
  requireState(entries?.length === 1 && entries[0].percentage === 100 && uuid.test(entries[0].version_id),
    "Expected one active version at 100%");
  return entries[0].version_id;
}
export async function active() { return soleVersion((await api(script + "deployments")).deployments[0]); }

function inventory(resources, sha) {
  const bindings = new Map(resources.bindings.map(b => [b.name, b]));
  requireState(bindings.size === resources.bindings.length && resources.script_runtime &&
    bindings.get("LEDGER")?.type === "d1" && bindings.get("CONFIG")?.type === "kv_namespace" &&
    bindings.get("INTERNAL_TASK_TOKEN")?.type === "secret_text" &&
    bindings.get("COMMIT_SHA")?.type === "plain_text" && bindings.get("COMMIT_SHA")?.text === sha, "Unexpected binding inventory or revision");
  bindings.delete("COMMIT_SHA");
  return { bindings, runtime: resources.script_runtime };
}
export function unchanged(previous, next, before, after, origin) {
  const prior = inventory(previous, before);
  const candidate = inventory(next, after);
  if (origin) {
    const capture = prior.bindings.get("RHIZO_EVAL_CAPTURE");
    requireState(!capture || (capture.type === "plain_text" && capture.text === "0"),
      "Private capture must be verifiably disabled before activation");
    const managed = candidate.bindings.get("RHIZO_PI_ORIGIN");
    requireState(!prior.bindings.has("RHIZO_PI_ORIGIN") &&
      managed?.type === "plain_text" && managed.text === origin, "Invalid managed Pi origin");
    candidate.bindings.delete("RHIZO_PI_ORIGIN");
  }
  // Do not print assertion diffs containing deployment settings.
  try { assert.deepStrictEqual(prior, candidate); }
  catch { throw new Error("Binding or runtime drift. Candidate remains inactive."); }
}

export async function activate(ops, prior, candidate) {
  requireState(prior !== candidate && await ops.active() === prior, "Concurrent release");
  try {
    await ops.switchTo(candidate);
    await ops.verify();
    requireState(await ops.active() === candidate, "Live version changed during verification");
  } catch (error) {
    const current = await ops.active();
    if (current === candidate) {
      await ops.switchTo(prior);
      requireState(await ops.active() === prior, "Rollback not confirmed");
      console.log("Restored previous version");
    }
    throw error;
  }
}

export function uploadVersion(message, variables, extraConfig = "") {
  const output = resolve("console-version.jsonl");
  const config = "console-release.toml";
  writeFileSync(config, "keep_vars = true\n" + readFileSync("wrangler.toml", "utf8") + extraConfig, { flag: "wx" });
  try {
    const env = { PATH: process.env.PATH, HOME: process.env.HOME, CI: "true",
      CLOUDFLARE_ACCOUNT_ID: account, CLOUDFLARE_API_TOKEN: token };
    const result = spawnSync("node_modules/.bin/wrangler", [
      "versions", "upload", "--config", config, "--message", message,
      ...variables.flatMap(value => ["--var", value]),
    ], { timeout: 120000, encoding: "utf8",
      env: { ...env, WRANGLER_SEND_METRICS: "false", WRANGLER_OUTPUT_FILE_PATH: output } });
    requireState(result.status === 0, "Inactive upload failed. Traffic unchanged.");
    const rows = readFileSync(output, "utf8").trim().split("\n").map(s => JSON.parse(s))
      .filter(r => r.type === "version-upload");
    requireState(rows.length === 1 && rows[0].worker_name === worker && !rows[0].worker_name_overridden &&
      uuid.test(rows[0].version_id), "Invalid staged version");
    return rows[0].version_id;
  } finally { unlinkSync(config); }
}

export function serviceHeaders(secret, id, key) {
  requireState(!!id === !!key, "Incomplete Access service configuration");
  return { "X-Internal-Token": secret, ...(id ? { "CF-Access-Client-Id": id, "CF-Access-Client-Secret": key } : {}) };
}

// A browser Access challenge is healthy only if the same policy is already
// applied to the old workspace. Never treat a Worker denial or a 404 as healthy.
export function policy(response) {
  if (response.status === 302) {
    const location = new URL(response.headers.get("location") ?? "/", "https://invalid.example");
    if (location.protocol === "https:" && location.hostname.endsWith(".cloudflareaccess.com") &&
        location.pathname.startsWith("/cdn-cgi/access/login/")) return "interactive";
  }
  return response.ok ? "readable" : "failed";
}

export function samePolicy(baseline, response) {
  const expected = policy(baseline);
  if (expected === "failed" || policy(response) !== expected) return false;
  if (expected === "readable") return true;
  const a = new URL(baseline.headers.get("location"));
  const b = new URL(response.headers.get("location"));
  return a.origin === b.origin && a.pathname === b.pathname;
}

async function release() {
  requireState(/^[a-f0-9]{40}$/.test(revision) && /^[a-f0-9]{32}$/.test(account) &&
    token && internal, "Missing release configuration");
  const { subdomain } = await api("subdomain");
  requireState(/^[a-z0-9-]+$/.test(subdomain), "Invalid target");
  const origin = "https://" + worker + "." + subdomain + ".workers.dev";
  const headers = serviceHeaders(internal, process.env.CF_ACCESS_CLIENT_ID, process.env.CF_ACCESS_CLIENT_SECRET);
  const read = (path, authorized = false) => fetch(origin + path, {
    headers: authorized ? headers : {},
    redirect: "manual", signal: AbortSignal.timeout(10000),
  });
  const health = async () => {
    const r = await read("/health");
    requireState(r.ok, "Health unavailable");
    const data = await r.json();
    requireState(data.service === "glim-think-v2", "Unexpected service");
    return data.commit_sha;
  };
  const prior = await active();
  const baseline = await health();
  requireState(baselines.has(baseline), "Unexpected production baseline");
  const priorModels = await read("/workspace/models", true);
  const priorPolicy = policy(priorModels);
  console.log("Preflight workspace policy", priorPolicy, priorModels.status);
  requireState(priorPolicy !== "failed", "Baseline workspace rejected service access");
  if (priorPolicy === "readable") {
    requireState(Array.isArray((await priorModels.json()).profiles), "Invalid prior catalog");
  }
  // Confirm service authentication before changing traffic, separately from
  // any interactive login policy on workspace routes.
  const before = await read("/admin/evals/summary?days=1", true);
  requireState(before.ok && Array.isArray((await before.json()).summary), "Admin preflight failed HTTP " + before.status);
  const service = await fetch(origin + "/admin/model-console-health", {
    headers: { "X-Internal-Token": internal }, redirect: "error", signal: AbortSignal.timeout(10000),
  });
  const current = service.ok && await service.json();
  requireState(current?.ok === true && current.revision === baseline && current.mode === "direct" &&
    current.capture === false, "Private service preflight failed");
  const previous = (await api(script + "versions/" + prior)).resources;
  const { bindings } = inventory(previous, baseline);
  requireState(bindings.has("AI") && !["RHIZO_PI_MODELS", "RHIZO_PI_API_KEY", "RHIZO_PI_ORIGIN"].some(k => bindings.has(k)),
    "Unexpected Pi configuration");
  requireState(["ADMIN_EMAIL", "CF_ACCESS_TEAM_DOMAIN", "CF_ACCESS_AUD"].every(k => bindings.has(k)),
    "Missing interactive operator policy");
  console.log("Verified existing deployment " + prior);
  const candidate = uploadVersion("Rhizo managed Pi #242", ["COMMIT_SHA:" + revision, "RHIZO_PI_ORIGIN:" + origin]);
  unchanged(previous, (await api(script + "versions/" + candidate)).resources, baseline, revision, origin);
  console.log("Verified isolated origin change for inactive version " + candidate);
  await activate({
    active,
    switchTo: id => api(script + "deployments", { strategy: "percentage",
      versions: [{ version_id: id, percentage: 100 }], annotations: { "workers/message": "Rhizo managed Pi #242" } }),
    verify: async () => {
      for (let i = 0; i < 12; i++) {
        if (await health() === revision) {
          const anon = await read("/workspace/model-console");
          requireState([401, 403, 302].includes(anon.status), "Private console access check failed");
          const page = await read("/workspace/model-console", true);
          const r = await read("/workspace/model-ops", true);
          if ((page.status === 404 || r.status === 404) && i < 11) {
            await wait(5000);
            continue;
          }
          console.log("Workspace policy", policy(page), page.status, "data", policy(r), r.status);
          requireState(samePolicy(priorModels, page) && samePolicy(priorModels, r), "Workspace policy changed");
          if (priorPolicy === "readable") {
            requireState((await page.text()).includes("Model operations"), "Console verification failed");
            requireState(r.headers.get("cache-control")?.includes("no-store") &&
              Array.isArray((await r.json()).profiles), "Console data unavailable");
          }
          const check = await read("/admin/model-console-health", true);
          requireState(check.ok && check.headers.get("cache-control")?.includes("no-store"),
            "Private readiness check failed HTTP " + check.status);
          const report = await check.json();
          requireState(report.ok === true && report.revision === revision && report.mode === "pi" &&
            report.managed === true && report.capture === false,
            "Private readiness check failed");
          for (const path of ["/research/causal-geometry", "/research/hits?limit=2", "/feed/swarm", "/knowledge/library/graph?limit=15", "/graph.json"]) {
            const response = await read(path);
            requireState(response.status === 200, "Public route unavailable");
            await response.body?.cancel();
          }
          const denied = await read("/pi/v1/models");
          requireState(denied.status === 401, "Unauthenticated model list policy failed HTTP " + denied.status);
          // The Pi SDK gets a two-call grant restricted to the fixed OK prompt.
          // Only this subprocess needs the existing Worker service credential.
          const probe = spawnSync(process.execPath, ["--import", "tsx", "piCanary.ts"], {
            cwd: "evals", env: { PATH: process.env.PATH, WORKER_URL: origin, INTERNAL_TASK_TOKEN: internal },
            encoding: "utf8", timeout: 105000,
          });
          for (const line of (probe.stdout ?? "").split("\n")) {
            if (/^Verified (matching Pi profile and temporary grant|Pi streamed completion for (primary|judge))$/.test(line))
              console.log(line);
          }
          requireState(probe.status === 0, "Pi release check failed");
          console.log("Verified console readiness and public routes. Mode " + report.mode + ", capture " + !!report.capture);
          return;
        }
        await wait(5000);
      }
      throw new Error("New revision did not become healthy");
    },
  }, prior, candidate);
}
if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  release().catch(e => {
    console.error("Release stopped:", String(e.message).split("\n")[0].slice(0,120));
    process.exitCode = 1;
  });
}
