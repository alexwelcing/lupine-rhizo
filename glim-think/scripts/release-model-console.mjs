// Single code-only rollout of #239. Run from the locked Worker project.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readFileSync, writeFileSync, unlinkSync } from "node:fs";
import { resolve } from "node:path";
import { setTimeout as wait } from "node:timers/promises";
import { pathToFileURL } from "node:url";

const baseline = "82951e50e477bb0395fedea17ebd2ff3517582c2";
const revision = process.env.GITHUB_SHA;
const worker = "glim-think-v1";
const uuid = /^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/;
const { CLOUDFLARE_ACCOUNT_ID: account, CLOUDFLARE_API_TOKEN: token, INTERNAL_TASK_TOKEN: internal } = process.env;
const scope = "https://api.cloudflare.com/client/v4/accounts/" + account + "/workers/";
const script = "scripts/" + worker + "/";

function requireState(ok, message) { if (!ok) throw new Error(message); }

async function api(path, payload) {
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
async function active() { return soleVersion((await api(script + "deployments")).deployments[0]); }

function inventory(resources, sha) {
  const bindings = new Map(resources.bindings.map(b => [b.name, b]));
  requireState(bindings.size === resources.bindings.length && resources.script_runtime &&
    bindings.get("LEDGER")?.type === "d1" && bindings.get("CONFIG")?.type === "kv_namespace" &&
    bindings.get("INTERNAL_TASK_TOKEN")?.type === "secret_text" &&
    bindings.get("COMMIT_SHA")?.text === sha, "Unexpected binding inventory or revision");
  bindings.delete("COMMIT_SHA");
  return { bindings, runtime: resources.script_runtime };
}
export function unchanged(previous, next, before, after) {
  const prior = inventory(previous, before);
  const candidate = inventory(next, after);
  // Do not print assertion diffs containing deployment settings.
  try { assert.deepStrictEqual(prior, candidate); }
  catch { throw new Error("Binding or runtime drift. Candidate remains inactive."); }
}

export async function activate(ops, prior, candidate) {
  requireState(prior !== candidate && await ops.active() === prior, "Concurrent release");
  try {
    await ops.switchTo(candidate);
    await ops.verify(); // No paid inference.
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

function stage() {
  const output = resolve("console-version.jsonl");
  const config = "console-release.toml";
  writeFileSync(config, "keep_vars = true\n" + readFileSync("wrangler.toml", "utf8"), { flag: "wx" });
  try {
    const env = { PATH: process.env.PATH, HOME: process.env.HOME, CI: "true",
      CLOUDFLARE_ACCOUNT_ID: account, CLOUDFLARE_API_TOKEN: token };
    const result = spawnSync("node_modules/.bin/wrangler", [
      "versions", "upload", "--config", config, "--message", "Rhizo model console #239", "--var", "COMMIT_SHA:" + revision,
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

async function release() {
  requireState(/^[a-f0-9]{40}$/.test(revision) && /^[a-f0-9]{32}$/.test(account) &&
    token && internal, "Missing release configuration");
  const { subdomain } = await api("subdomain");
  requireState(/^[a-z0-9-]+$/.test(subdomain), "Invalid target");
  const origin = "https://" + worker + "." + subdomain + ".workers.dev";
  const read = (path, authorized = false) => fetch(origin + path, {
    headers: authorized ? { "X-Internal-Token": internal } : {},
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
  requireState(await health() === baseline, "Unexpected production baseline");
  const previous = (await api(script + "versions/" + prior)).resources;
  inventory(previous, baseline);
  console.log("Verified existing deployment " + prior);
  const candidate = stage();
  unchanged(previous, (await api(script + "versions/" + candidate)).resources, baseline, revision);
  console.log("Verified unchanged bindings for inactive version " + candidate);
  await activate({
    active,
    switchTo: id => api(script + "deployments", { strategy: "percentage",
      versions: [{ version_id: id, percentage: 100 }], annotations: { "workers/message": "Rhizo model console #239" } }),
    verify: async () => {
      for (let i = 0; i < 12; i++) {
        if (await health() === revision) {
          const anon = await read("/workspace/model-console");
          requireState([401, 403, 302].includes(anon.status), "Private console access check failed");
          const page = await read("/workspace/model-console", true);
          requireState(page.ok && (await page.text()).includes("Model operations"), "Console verification failed");
          const r = await read("/workspace/model-ops", true);
          requireState(r.ok && r.headers.get("cache-control")?.includes("no-store"), "Console data unavailable");
          const report = await r.json();
          requireState(["pi", "direct"].includes(report.mode) && Array.isArray(report.profiles), "Invalid model report");
          for (const path of ["/research/causal-geometry", "/research/hits?limit=2", "/feed/swarm", "/knowledge/library/graph?limit=15", "/graph.json"]) {
            const response = await read(path);
            requireState(response.status === 200, "Public route unavailable");
            await response.body?.cancel();
          }
          console.log("Verified private console and public routes. Mode " + report.mode + ", capture " + !!report.capture);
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
