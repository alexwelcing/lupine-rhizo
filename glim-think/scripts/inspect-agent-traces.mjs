// Read-only preflight. Agent Traces has its own dataset and sampling settings.
// Neither raw responses nor exception messages are safe for a public job log.
import { pathToFileURL } from "node:url";
import { appendFileSync } from "node:fs";
import { active, api, script, worker } from "./release-model-console.mjs";

export const probeAgent = "rhizo-trace-check";
const outcome = status => ({ status, datasetReady: status === "ready" });
const cloudOnly = routes => Array.isArray(routes) && routes.length === 1 && routes[0]?.type === "cloudflare";
const exportsData = routes => Array.isArray(routes) && routes.some(route => route?.type === "destination");

export async function inspectAgentTraces(env, request = fetch, now = Date.now(), { policyOnly = false } = {}) {
  const { GITHUB_REF, CLOUDFLARE_ACCOUNT_ID: account, CLOUDFLARE_API_TOKEN: token } = env;
  if (GITHUB_REF !== "refs/heads/main" || !/^[a-f0-9]{32}$/.test(account) || !token?.trim()) {
    return { ...outcome("unverified"), reason: "environment" };
  }
  const scope = "https://api.cloudflare.com/client/v4/accounts/" + account + "/observability/";
  let step = "discovery";
  let http;
  async function get(path) {
    http = undefined;
    const response = await request(scope + path, {
      method: "GET", redirect: "error", signal: AbortSignal.timeout(15_000),
      headers: { Authorization: "Bearer " + token },
    });
    if (!response.ok) {
      http = response.status;
      throw new Error();
    }
    const body = await response.json();
    if (body?.success !== true || body.result == null) throw new Error();
    return body;
  }

  try {
    // Discover the supported dataset name from Cloudflare's catalog. A
    // Workers Traces or other OTLP dataset cannot establish agent readiness.
    const { datasets } = (await get("datasets")).result;
    if (!Array.isArray(datasets) || !datasets.every(d => typeof d?.name === "string" &&
      typeof d.description === "string")) throw new Error();
    const matches = datasets.filter(d => {
      const label = d.name.replace(/[_-]/g, " ");
      return /\bagents?\b/i.test(label) && /\b(?:traces?|tracing)\b/i.test(label + " " + d.description);
    });
    if (!matches.length) return outcome("absent");
    const [{ name, destination_dataset }] = matches;
    if (matches.length !== 1 || !/^[a-z0-9_-]+$/.test(name) ||
        destination_dataset !== "opentelemetry-traces") throw new Error();

    step = "configuration";
    const config = (await get("config/datasets/" + name)).result;
    if (config.dataset !== name || typeof config.enabled !== "boolean") throw new Error();
    const overrides = config.overrides === undefined ? [] : config.overrides;
    if (!Array.isArray(overrides)) throw new Error();
    if ([config, ...overrides].some(item => exportsData(item?.send_to))) return outcome("export");
    // Tag overrides need a separate, authoritative resource-tag inventory.
    if (overrides.some(item => !Array.isArray(item?.match?.resources) || item.match.tags !== undefined ||
      (item.send_to !== undefined && !cloudOnly(item.send_to)))) throw new Error();
    if (!cloudOnly(config.send_to) && !(config.enabled === false &&
        Array.isArray(config.send_to) && config.send_to.length === 0)) throw new Error();
    if (!config.enabled && !overrides.length) return outcome("disabled");

    step = "effective";
    const query = new URLSearchParams({ dataset: name, resource: worker });
    const effective = (await get("config/effective?" + query)).result;
    if (effective.dataset !== name || effective.resource !== worker ||
        typeof effective.enabled?.value !== "boolean") throw new Error();
    const routes = effective.send_to?.value;
    if (exportsData(routes)) return outcome("export");
    const rate = effective.head_sampling_rate?.value;
    if (!effective.enabled.value) return outcome("disabled");
    if (!cloudOnly(routes) || !Number.isFinite(rate) || rate < 0 || rate > 1) throw new Error();
    if (rate === 0) return outcome("disabled");

    // Match the approved account policy as well as the resolved values.
    // A permissive account default can produce the right effective values
    // for this Worker while also collecting from unrelated Workers.
    const selected = overrides.filter(o => o.enabled === true);
    const policy = {
      dataset: ["agents", "agent-traces", "agents-traces", "agent_traces", "agents_traces"].includes(name)
        ? name : "agent-traces-catalog-match",
      accountDefaultOff: !config.enabled,
      onlyThisWorker: selected.length === 1 && selected[0].match.resources.length === 1 &&
        selected[0].match.resources[0] === worker,
      cloudflareOnly: true, sampleRate: rate,
    };
    if (!policy.accountDefaultOff || !policy.onlyThisWorker || rate !== 0.1)
      return { ...outcome("scope_mismatch"), ...policy };
    if (policyOnly) return { status: "policy_verified", ...policy };

    // Summaries may contain conversations, errors and other services. Only
    // count the latest page of traces involving this Worker in the last day.
    step = "summaries";
    const window = new URLSearchParams({
      service: worker, from: String(now - 86_400_000), to: String(now), per_page: "20",
    });
    const { result, result_info } = await get("agents/traces?" + window);
    const after = result_info?.cursors?.after;
    if (!(after === null || typeof after === "string") ||
        !Array.isArray(result) || result.length > 20 || result_info?.count !== result.length ||
        !result.every(row => Array.isArray(row?.services) && row.services.includes(worker))) throw new Error();
    // Never let a synthetic delivery check stand in for research activity.
    const production = result.filter(row => Array.isArray(row.agents) && !row.agents.includes(probeAgent));
    function total(key) {
      return production.reduce((sum, row) => {
        if (!Number.isSafeInteger(row[key]) || row[key] < 0 || !Number.isSafeInteger(sum + row[key])) throw new Error();
        return sum + row[key];
      }, 0);
    }
    return {
      ...outcome("ready"), ...policy, hasData: production.length > 0, hasMore: after !== null,
      traces: production.length, llmCalls: total("llmCallCount"), toolCalls: total("toolCallCount"),
      errors: total("errorCount"),
    };
  } catch {
    const status = http === 401 || http === 403 ? "permission" : "unverified";
    return { ...outcome(status), reason: step, ...(Number.isInteger(http) ? { http } : {}) };
  }
}

export function exitCode(report) {
  return ["ready", "absent", "disabled", "export"].includes(report.status) ? 0 : 2;
}

export function wantsBinding(mode, bindings) {
  if (!["preserve", "enable", "disable"].includes(mode)) throw new Error();
  const current = bindings.find(b => b.name === "AGENT_TRACES");
  if (current && current.type !== "otlp") throw new Error();
  return mode === "enable" || (mode === "preserve" && !!current);
}

async function main() {
  if (process.env.GITHUB_REF !== "refs/heads/main") throw new Error();
  const prepare = process.argv[2] === "--prepare";
  const version = await active();
  const { bindings } = (await api(script + "versions/" + version)).resources;
  const bound = wantsBinding("preserve", bindings);
  if (prepare && !wantsBinding(process.env.AGENT_TRACE_MODE, bindings)) {
    console.log("Agent trace binding disabled");
    return;
  }
  const report = await inspectAgentTraces(process.env);
  console.log(JSON.stringify({ bound, ...report }));
  if (prepare) {
    if (!report.datasetReady || !process.env.INTERNAL_TASK_TOKEN) throw new Error();
    const { subdomain } = await api("subdomain");
    const origin = "https://" + worker + "." + subdomain + ".workers.dev";
    if (process.env.WORKER_URL !== origin) throw new Error();
    const response = await fetch(origin + "/admin/model-console-health", {
      headers: { "X-Internal-Token": process.env.INTERNAL_TASK_TOKEN },
      redirect: "error", signal: AbortSignal.timeout(15000),
    });
    const state = response.ok && await response.json();
    const sha = bindings.find(b => b.name === "COMMIT_SHA" && b.type === "plain_text")?.text;
    if (!sha || state.ok !== true || state.revision !== sha || state.capture !== false ||
        await active() !== version) throw new Error();
    console.log("Verified private capture is off");
    appendFileSync("wrangler.toml", '\n[otlp]\nbinding = "AGENT_TRACES"\n');
  } else {
    process.exitCode = exitCode(report);
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main().catch(() => {
    console.error("Could not verify agent tracing configuration");
    process.exitCode = 2;
  });
}
