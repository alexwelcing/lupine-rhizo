import test from "node:test";
import assert from "node:assert/strict";
import { inspectAgentTraces, exitCode, wantsBinding } from "./inspect-agent-traces.mjs";
import { worker } from "./release-model-console.mjs";

const env = {
  GITHUB_REF: "refs/heads/main", CLOUDFLARE_ACCOUNT_ID: "a".repeat(32),
  CLOUDFLARE_API_TOKEN: "private-fixture",
};
const now = 100_000_000;
const name = "fixture-agents-traces";
const approved = { dataset: "agent-traces-catalog-match", accountDefaultOff: true, onlyThisWorker: true, cloudflareOnly: true, sampleRate: 0.1 };
const local = [{ type: "cloudflare" }];
const exported = [{ type: "destination", name: "private-destination" }];
const row = {
  services: [worker], agents: ["private-agent"], errors: ["private-error"],
  conversationIds: ["private-conversation"], traceId: "private-trace",
  llmCallCount: 3, toolCallCount: 2, errorCount: 1,
};

function fixture() {
  const dataset = { name, description: "Agent traces", destination_dataset: "opentelemetry-traces" };
  const datasets = [dataset, { ...dataset, name: "workers-traces", description: "Worker traces" }];
  const config = { dataset: name, enabled: false, send_to: [], overrides: [
    { match: { resources: [worker] }, enabled: true, head_sampling_rate: 0.1, send_to: local },
  ] };
  const effective = {
    dataset: name, resource: worker, enabled: { value: true },
    head_sampling_rate: { value: 0.1 }, send_to: { value: local },
  };
  const rows = [row, row];
  const calls = [];
  const responses = [{ datasets }, config, effective, rows];
  async function run(options) {
    const report = await inspectAgentTraces(env, async (url, options) => {
      calls.push({ url: new URL(url), options });
      const result = responses[calls.length - 1];
      if (result instanceof Error) throw result;
      if (result instanceof Response) return result;
      return Response.json({ success: true, result, result_info: {
        count: rows.length, cursors: { after: rows.length ? "private-cursor" : null },
      } });
    }, now, options);
    const output = JSON.stringify(report);
    for (const value of ["private", worker, name, env.CLOUDFLARE_ACCOUNT_ID]) {
      assert.ok(!output.includes(value), "inspection leaked a private value");
    }
    return report;
  }
  return { calls, config, effective, datasets, responses, rows, run };
}

test("policy-only release preflight never reads trace summaries", async () => {
  const { run, calls } = fixture();
  assert.deepEqual(await run({ policyOnly: true }), { status: "policy_verified", ...approved });
  assert.equal(calls.length, 3);
  assert.ok(calls.every(c => c.options.method === "GET"));
});

test("uses only scoped GETs and returns aggregate counts for a bounded Worker trace page", async () => {
  const { run, calls } = fixture();
  const result = await run();
  assert.deepEqual(result, {
    status: "ready", datasetReady: true, ...approved, hasData: true, hasMore: true,
    traces: 2, llmCalls: 6, toolCalls: 4, errors: 2,
  });
  assert.equal(exitCode(result), 0);
  const scope = "https://api.cloudflare.com/client/v4/accounts/" + env.CLOUDFLARE_ACCOUNT_ID + "/observability/";
  assert.deepEqual(calls.map(c => c.url.href), [
    scope + "datasets", scope + "config/datasets/" + name,
    scope + "config/effective?dataset=" + name + "&resource=" + worker,
    scope + "agents/traces?service=" + worker + "&from=13600000&to=100000000&per_page=20",
  ]);
  for (const { options } of calls) {
    assert.equal(options.method, "GET");
    assert.equal(options.redirect, "error");
    assert.equal(options.headers.Authorization, "Bearer " + env.CLOUDFLARE_API_TOKEN);
    assert.ok(options.signal instanceof AbortSignal);
  }
});

test("separates an empty page from an absent or disabled dataset", async () => {
  const empty = fixture();
  empty.rows.length = 0;
  assert.deepEqual(await empty.run(), {
    status: "ready", datasetReady: true, ...approved, hasData: false, hasMore: false,
    traces: 0, llmCalls: 0, toolCalls: 0, errors: 0,
  });
  for (const [status, edit] of [
    ["absent", f => f.datasets.shift()],
    ["disabled", f => { f.config.overrides = []; }],
    ["disabled", f => { f.effective.enabled.value = false; }],
    ["disabled", f => { f.effective.head_sampling_rate.value = 0; }],
    ["export", f => { f.config.send_to = [...local, ...exported]; }],
    ["export", f => { f.config.overrides = [{ send_to: exported }]; }],
    ["export", f => { f.effective.send_to.value = exported; }],
  ]) {
    const f = fixture();
    edit(f);
    const result = await f.run();
    assert.deepEqual(result, { status, datasetReady: false });
    assert.equal(exitCode(result), 0);
    assert.ok(f.calls.length < 4);
  }
});

test("uncertain configuration never proceeds to the trace list", async () => {
  for (const edit of [
    f => f.datasets.push(f.datasets[0]),
    f => { f.datasets[0].name = "../agent-traces"; },
    f => { f.config.send_to = [{ type: "unknown" }]; },
    f => { f.config.overrides = [{ match: { tags: { env: "private" } } }]; },
    f => { f.effective.resource = "private-other"; },
    f => { delete f.effective.send_to; },
    f => { f.effective.head_sampling_rate.value = -1; },
  ]) {
    const f = fixture();
    edit(f);
    const report = await f.run();
    assert.equal(report.status, "unverified");
    assert.equal(exitCode(report), 2);
    assert.ok(f.calls.length < 4);
  }
});

test("never prints errors, mis-scoped records, or non-numeric counts", async () => {
  for (const [response, status] of [
    [new Response("private-message", { status: 403 }), "permission"],
    [new Response("private-message", { status: 500 }), "unverified"],
    [new Error("private-message"), "unverified"],
    [{ ...row, services: ["private-other"] }, "unverified"],
    [{ ...row, llmCallCount: "private" }, "unverified"],
  ]) {
    const f = fixture();
    if (response instanceof Response || response instanceof Error) f.responses[3] = response;
    else f.rows[0] = response;
    const report = await f.run();
    assert.equal(report.status, status);
    if (response instanceof Response) assert.equal(report.http, response.status);
    assert.equal(exitCode(report), 2);
  }
});

test("does not send a token outside the main-branch workflow or for an invalid account", async () => {
  let calls = 0;
  for (const patch of [{ GITHUB_REF: "refs/heads/topic" }, { CLOUDFLARE_ACCOUNT_ID: "../" },
    { CLOUDFLARE_API_TOKEN: "" }]) {
    const result = await inspectAgentTraces({ ...env, ...patch }, () => { calls++; });
    assert.equal(result.status, "unverified");
  }
  assert.equal(calls, 0);
});

test("deploy preserves an existing OTLP binding and rejects name collisions", () => {
  const bound = [{ name: "AGENT_TRACES", type: "otlp" }];
  assert.equal(wantsBinding("preserve", []), false);
  assert.equal(wantsBinding("preserve", bound), true);
  assert.equal(wantsBinding("enable", []), true);
  assert.equal(wantsBinding("disable", bound), false);
  assert.throws(() => wantsBinding("enable", [{ name: "AGENT_TRACES", type: "secret_text" }]));
  assert.throws(() => wantsBinding("invalid", []));
});

test("requires account off, the named Worker alone and an effective ten percent sample", async () => {
  for (const edit of [
    f => { f.config.enabled = true; f.config.send_to = local; },
    f => { f.config.overrides[0].match.resources = ["another"]; },
    f => { f.config.overrides[0].match.resources.push("another"); },
    f => { f.config.overrides.push({ match: { resources: ["another"] }, enabled: true }); },
    f => { f.effective.head_sampling_rate.value = 1; },
  ]) {
    const f = fixture();
    edit(f);
    const result = await f.run();
    assert.equal(result.datasetReady, false);
    assert.equal(result.status, "scope_mismatch");
    assert.equal(exitCode(result), 2);
    assert.equal(f.calls.length, 3);
  }
});

test("synthetic runs cannot count as production data", async () => {
  const f = fixture();
  f.rows.splice(0, 2, { ...row, agents: ["rhizo-trace-check"] });
  const result = await f.run();
  assert.equal(result.hasData, false);
  assert.equal(result.traces, 0);
  assert.equal(result.llmCalls, 0);
});
