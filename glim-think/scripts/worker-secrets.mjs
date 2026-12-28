// Only operator-reviewed, retired bindings on this Worker. Never enumerate
// unrelated names in job output or revoke upstream or shared credentials.
import { readFileSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { randomUUID } from "node:crypto";
import { pathToFileURL } from "node:url";
import { activate, active, api, script, unchanged, worker } from "./release-model-console.mjs";

const retired = [
  "MINIMAX_API_KEY", "MINIMAX_MODEL", "MINIMAX_BASE_URL", "MINIMAX_ANTHROPIC_BASE_URL",
  "PHOENIX_SYNC_TOKEN", "PHOENIX_RELAY_URL", "PHOENIX_RELAY_TOKEN", "PHOENIX_API_KEY",
  "PHOENIX_COLLECTOR_ENDPOINT", "HF_API_KEY", "HF_MODEL",
];

class MaintenanceError extends Error {}
function requireState(ok, message) { if (!ok) throw new MaintenanceError(message); }

export function summary(resources) {
  const secrets = new Set(resources.bindings.filter(b => b.type === "secret_text").map(b => b.name));
  return { count: secrets.size, openai: secrets.has("OPENAI_API_KEY"), retired: retired.filter(k => secrets.has(k)) };
}

export async function prune(ops, sha) {
  const prior = await ops.active();
  let base = prior;
  let resources = await ops.resources(base);
  const plan = summary(resources);
  requireState(plan.openai, "Missing encrypted OpenAI binding");
  unchanged(resources, resources, sha, sha);
  if (!plan.retired.length) return plan;
  await ops.verify();
  for (const key of plan.retired) {
    // Wrangler copies the newest upload, which need not be live. Check
    // both ends of each stage and refuse an intervening upload or rollout.
    requireState(await ops.active() === prior && (await ops.latest())[0]?.id === base, "Concurrent release");
    const tag = randomUUID().slice(0, 18);
    await ops.stage(key, tag);
    const [next, parent] = await ops.latest();
    requireState(next?.annotations?.["workers/tag"] === tag && parent?.id === base, "Unverified staged version");
    const candidate = await ops.resources(next.id);
    const bindings = resources.bindings.filter(b => b.name !== key);
    requireState(bindings.length === resources.bindings.length - 1, "Unexpected removal");
    unchanged({ ...resources, bindings }, candidate, sha, sha);
    resources = candidate;
    base = next.id;
  }
  const result = summary(resources);
  requireState(result.openai && !result.retired.length && result.count === plan.count - plan.retired.length,
    "Incomplete cleanup");
  requireState((await ops.latest())[0]?.id === base, "Concurrent release");
  await activate(ops, prior, base);
  return result;
}

const { CLOUDFLARE_ACCOUNT_ID, CLOUDFLARE_API_TOKEN, INTERNAL_TASK_TOKEN, GITHUB_SHA, WORKER_URL } = process.env;
const ops = {
  active,
  latest: async () => (await api(script + "versions")).items,
  resources: async id => (await api(script + "versions/" + id)).resources,
  stage(key, tag) {
    const result = spawnSync("node_modules/.bin/wrangler", [
      "versions", "secret", "delete", key, "--name", worker, "--tag", tag, "--message", "Retire unused Worker binding",
    ], {
      timeout: 90000, stdio: "ignore", env: {
        PATH: process.env.PATH, HOME: process.env.HOME, CI: "true", WRANGLER_SEND_METRICS: "false",
        CLOUDFLARE_ACCOUNT_ID, CLOUDFLARE_API_TOKEN,
      },
    });
    requireState(result.status === 0, "Inactive upload failed");
  },
  switchTo: id => api(script + "deployments", { strategy: "percentage",
    versions: [{ version_id: id, percentage: 100 }], annotations: { "workers/message": "Worker binding maintenance" } }),
  async verify() {
    for (const path of ["/health", "/admin/model-console-health"]) {
      const response = await fetch(WORKER_URL + path, {
        headers: { "X-Internal-Token": INTERNAL_TASK_TOKEN }, redirect: "error", signal: AbortSignal.timeout(15000),
      });
      const data = response.ok && await response.json();
      requireState(path === "/health" ? data.status === "ok" && data.commit_sha === GITHUB_SHA :
        data.ok === true && data.revision === GITHUB_SHA && data.mode === "pi" && data.capture === false,
        "Readiness check failed");
    }
  },
};

async function run(operation) {
  requireState(/^[a-f0-9]{32}$/.test(CLOUDFLARE_ACCOUNT_ID) && CLOUDFLARE_API_TOKEN, "Missing account");
  const resources = await ops.resources(await active());
  const before = summary(resources);
  const declared = new Set(readFileSync("src/types.ts", "utf8").match(/\b[A-Z][A-Z_0-9]+(?=\??:)/g));
  const unclassified = resources.bindings.filter(b =>
    b.type === "secret_text" && !retired.includes(b.name) && !declared.has(b.name)).length;
  console.log(JSON.stringify({ ...before, unclassified }));
  if (operation === "inspect-secrets") return;
  requireState(operation === "prune-secrets" && process.env.GITHUB_REF === "refs/heads/main" &&
    /^[a-f0-9]{40}$/.test(GITHUB_SHA) && INTERNAL_TASK_TOKEN, "Invalid release");
  const { subdomain } = await api("subdomain");
  requireState(WORKER_URL === "https://" + worker + "." + subdomain + ".workers.dev", "Unexpected target");
  const bundle = readFileSync(".wrangler/ci-build/server.js", "utf8");
  requireState(!retired.some(name => bundle.includes(name)), "Retired binding referenced in current bundle");
  const result = await prune(ops, GITHUB_SHA);
  console.log(JSON.stringify(result));
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  run(process.argv[2]).catch(error => {
    console.error("Worker binding maintenance stopped.", error instanceof MaintenanceError ? error.message : "Unverified version or Cloudflare operation.");
    process.exitCode = 1;
  });
}
