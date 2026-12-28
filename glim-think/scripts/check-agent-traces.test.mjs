import test from "node:test";
import assert from "node:assert/strict";
import { checkReceipt } from "./check-agent-traces.mjs";
import { worker } from "./release-model-console.mjs";

function fixture() {
  const env = { WORKER_URL: "https://worker.example", INTERNAL_TASK_TOKEN: "service", GITHUB_SHA: "a".repeat(40),
    CLOUDFLARE_ACCOUNT_ID: "b".repeat(32), CLOUDFLARE_API_TOKEN: "cloud" };
  const health = { ok: true, revision: env.GITHUB_SHA, mode: "pi", capture: false };
  const batch = { ok: true, revision: env.GITHUB_SHA, conversationId: "c".repeat(32),
    traceIds: Array.from({ length: 32 }, (_, i) => (i + 1).toString(16).padStart(32, "0")) };
  const row = { services: [worker], agents: ["rhizo-trace-check"], traceId: batch.traceIds[0],
    conversationIds: [batch.conversationId], llmCallCount: 0, toolCallCount: 0, errorCount: 0 };
  const calls = [], logs = [], pages = [[], [row]];
  const run = () => checkReceipt(env, async (url, init) => {
    calls.push(init.method);
    assert.equal(init.redirect, "error");
    assert.equal(init.body, undefined);
    if (url.startsWith(env.WORKER_URL)) {
      assert.deepEqual(init.headers, { "X-Internal-Token": "service" });
      assert.equal(url, env.WORKER_URL + (init.method === "POST" ? "/ops/agent-trace-check" : "/admin/model-console-health"));
      return Response.json(init.method === "POST" ? batch : health);
    }
    assert.deepEqual(init.headers, { Authorization: "Bearer cloud" });
    const parsed = new URL(url);
    assert.equal(parsed.origin, "https://api.cloudflare.com");
    assert.equal(parsed.searchParams.get("conversation_id"), batch.conversationId);
    assert.equal(parsed.searchParams.get("agent"), "rhizo-trace-check");
    assert.equal(parsed.searchParams.get("service"), worker);
    const result = pages.shift() ?? [];
    return Response.json({ success: true, result, result_info: { count: result.length } });
  }, async () => {}, counts => logs.push(counts));
  return { health, batch, row, calls, logs, pages, run };
}

test("one synthetic batch, independently matched receipt, scoped credentials and no printed identifiers", async () => {
  const f = fixture();
  assert.deepEqual(await f.run(), { receipt: "confirmed", distinctTraces: 1, llmCalls: 0, toolCalls: 0, errors: 0 });
  assert.deepEqual(f.calls, ["GET", "POST", "GET", "GET"]);
  assert.deepEqual(f.logs, [{ capture: false, accepted: true, submitted: 32 }]);
});

test("no submission on stale release or private capture, no receipt on a different run or real inference", async () => {
  for (const patch of [{ capture: true }, { revision: "other" }, { ok: false }]) {
    const f = fixture();
    Object.assign(f.health, patch);
    await assert.rejects(f.run());
    assert.deepEqual(f.calls, ["GET"]);
  }
  for (const patch of [{ agents: ["other"] }, { conversationIds: [] }, { services: ["other"] },
    { traceId: "0".repeat(32) }, { llmCallCount: 1 }, { errorCount: 1 }, { toolCallCount: 1 }]) {
    const f = fixture();
    Object.assign(f.row, patch);
    await assert.rejects(f.run());
    assert.equal(f.calls.filter(v => v === "POST").length, 1);
  }
});

test("an accepted batch with no matching trace stays inconclusive and never triggers another write", async () => {
  const f = fixture();
  f.pages.length = 0;
  assert.deepEqual(await f.run(), { receipt: "inconclusive", distinctTraces: 0 });
  assert.equal(f.calls.filter(v => v === "POST").length, 1);
  assert.equal(f.calls.length, 8);
});
