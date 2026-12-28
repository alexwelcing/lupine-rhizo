// Delivery check. Only one bodyless, service-authenticated POST. Reads
// after that are scoped to the fresh synthetic batch and never log IDs.
import { setTimeout as pause } from "node:timers/promises";
import { pathToFileURL } from "node:url";
import { active, api, script, worker } from "./release-model-console.mjs";
import { inspectAgentTraces, probeAgent, wantsBinding } from "./inspect-agent-traces.mjs";

const hex = id => typeof id === "string" && /^(?!0+$)[0-9a-f]{32}$/.test(id);
const only = (list, expected) => Array.isArray(list) && list.length === 1 && list[0] === expected;

export async function checkReceipt(env, request = fetch, wait = pause, log = console.log) {
  const { WORKER_URL: origin, INTERNAL_TASK_TOKEN: token, GITHUB_SHA: revision,
    CLOUDFLARE_ACCOUNT_ID: account, CLOUDFLARE_API_TOKEN: cf } = env;
  if (!token || !cf || !/^[0-9a-f]{40}$/.test(revision) || !/^[0-9a-f]{32}$/.test(account)) throw new Error();
  const service = (path, method) => request(origin + path, {
    method, headers: { "X-Internal-Token": token }, redirect: "error", signal: AbortSignal.timeout(20000),
  });
  const health = await service("/admin/model-console-health", "GET");
  const state = health.ok && await health.json();
  if (state.ok !== true || state.revision !== revision || state.capture !== false || state.mode !== "pi")
    throw new Error();

  const from = Date.now() - 60000;
  const response = await service("/ops/agent-trace-check", "POST");
  if (!response.ok) {
    log({ accepted: false, status: response.status });
    throw new Error();
  }
  const batch = await response.json();
  if (batch.ok !== true || batch.revision !== revision || !hex(batch.conversationId) ||
      !Array.isArray(batch.traceIds) || batch.traceIds.length !== 32 ||
      !batch.traceIds.every(hex) || new Set(batch.traceIds).size !== 32) throw new Error();
  log({ capture: false, accepted: true, submitted: batch.traceIds.length });
  const url = "https://api.cloudflare.com/client/v4/accounts/" + account + "/observability/agents/traces?";
  // Indexing can take minutes. Poll with a moving end time and no re-emission.
  for (const delay of [5000, 10000, 20000, 30000, 45000, 60000]) {
    await wait(delay);
    const query = new URLSearchParams({ service: worker, agent: probeAgent, conversation_id: batch.conversationId,
      from: String(from), to: String(Date.now()), per_page: "20" });
    const res = await request(url + query, {
      method: "GET", headers: { Authorization: "Bearer " + cf }, redirect: "error", signal: AbortSignal.timeout(15000),
    });
    const page = res.ok && await res.json();
    if (!page.success || !Array.isArray(page.result) || page.result.length > 20 ||
        page.result_info?.count !== page.result.length) throw new Error();
    if (!page.result.length) continue;
    for (const row of page.result) {
      if (!batch.traceIds.includes(row.traceId) || !only(row.services, worker) ||
          !only(row.agents, probeAgent) || !only(row.conversationIds, batch.conversationId) ||
          row.llmCallCount !== 0 || row.toolCallCount !== 0 || row.errorCount !== 0) throw new Error();
    }
    return { receipt: "confirmed", distinctTraces: new Set(page.result.map(r => r.traceId)).size,
      llmCalls: 0, toolCalls: 0, errors: 0 };
  }
  return { receipt: "inconclusive", distinctTraces: 0 };
}

async function main() {
  const env = process.env;
  if (env.GITHUB_REF !== "refs/heads/main") throw new Error();
  const { subdomain } = await api("subdomain");
  if (env.WORKER_URL !== "https://" + worker + "." + subdomain + ".workers.dev") throw new Error();
  const version = await active();
  const { bindings } = (await api(script + "versions/" + version)).resources;
  if (!wantsBinding("preserve", bindings)) throw new Error();
  const report = await inspectAgentTraces(env);
  console.log(JSON.stringify({ bound: true, ...report }));
  if (!report.datasetReady || await active() !== version) throw new Error();
  const receipt = await checkReceipt(env, fetch, pause, counts => console.log(JSON.stringify(counts)));
  if (await active() !== version) throw new Error();
  console.log(JSON.stringify(receipt));
  if (receipt.receipt !== "confirmed") process.exitCode = 2;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main().catch(() => {
    console.error("Agent trace receipt unverified");
    process.exitCode = 2;
  });
}
