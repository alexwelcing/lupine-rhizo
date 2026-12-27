import assert from "node:assert/strict";
import { test } from "node:test";
import { weeklyReview } from "./weekly-review.mjs";

const env = { WORKER_URL: "https://worker.example", INTERNAL_TASK_TOKEN: "fixture" };
const now = Date.parse("2026-01-08T00:00:00Z");
const sample = {
  evaluator_name: "self-eval.completeness", agent_class: "Causal",
  created_at: "2026-01-01T00:00:00Z", score: 0.4, retry_count: 1,
  explanation: "sensitive", trace_id: "private", prompt: "private",
};

test("only the authenticated read runs, even if the legacy evolver is armed", async () => {
  let calls = 0;
  const report = await weeklyReview({ ...env, EVOLVER_ENABLED: "true" }, async (url, options) => {
    calls++;
    assert.equal(url.href, "https://worker.example/admin/evals/recent?limit=500");
    assert.equal(options.method, "GET");
    assert.equal(options.redirect, "error");
    assert.equal(options.headers["X-Internal-Token"], env.INTERNAL_TASK_TOKEN);
    assert.equal(options.body, undefined);
    return Response.json({ rows: [
      sample, { ...sample, score: 0.5, retry_count: 0 },
      { ...sample, agent_class: "private" }, { ...sample, score: null },
      { ...sample, evaluator_name: "other" }, { ...sample, created_at: "invalid" },
      { ...sample, created_at: "2025-12-31T23:59:59Z" },
      { ...sample, created_at: "2026-01-08T00:00:01Z" },
    ] });
  }, now);
  assert.equal(calls, 1);
  assert.deepEqual(report, { atPageLimit: false, groups: [
    { agent: "Causal", samples: 2, belowHalf: 1, retries: 1 },
    { agent: "other", samples: 1, belowHalf: 1, retries: 1 },
  ] });
});

test("a quiet week and a capped sample remain distinguishable", async () => {
  const run = rows => weeklyReview(env, async () => Response.json({ rows }), now);
  assert.deepEqual(await run([]), { atPageLimit: false, groups: [] });
  assert.equal((await run(Array(500).fill(sample))).atPageLimit, true);
  await assert.rejects(run(Array(501).fill(sample)), /Invalid evaluation page/);
});

test("rejects missing access, insecure URLs and invalid responses", async () => {
  let calls = 0;
  const request = async () => { calls++; return Response.json({ rows: [] }); };
  await assert.rejects(weeklyReview({ ...env, INTERNAL_TASK_TOKEN: " " }, request));
  await assert.rejects(weeklyReview({ ...env, WORKER_URL: "http://worker.example" }, request));
  assert.equal(calls, 0);
  await assert.rejects(weeklyReview(env, async () => new Response("private", { status: 403 })), /rejected/);
  await assert.rejects(weeklyReview(env, async () => new Response("<html>private")), /Invalid evaluation page/);
});
