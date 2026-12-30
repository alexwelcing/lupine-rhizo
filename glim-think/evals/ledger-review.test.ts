import { test } from "node:test";
import assert from "node:assert/strict";
import { ledgerReview } from "./ledger-review.js";
import { completedHour } from "./evidence.js";

const now = Date.parse("2026-12-27T10:05Z");
const env = { INTERNAL_TASK_TOKEN: "fixture", WORKER_URL: "https://worker.example" };
function card(offset: number, pass_rate = 0.8) {
  const sample = completedHour(now - offset * 3_600_000);
  return {
    claim_id: "hour-" + offset, agent_id: "agent_eval_harness", claim_type: "ModelScorecard",
    created_at: sample.sample_end,
    claim_data: JSON.stringify({ ...sample, window: "per_run", judge_model: "pi/judge",
      scorecard: { "model-a": { completeness: { n: 10, pass_rate } } } }),
  };
}
test("only two comparable measured scorecards including the latest closed hour decide the result", async t => {
  let claims = [card(0), card(1)];
  t.mock.method(globalThis, "fetch", async (url: URL, init: RequestInit) => {
    assert.equal(url.origin, "https://worker.example");
    assert.equal(init.method ?? "GET", "GET");
    assert.equal(init.redirect, "error");
    if (url.pathname === "/admin/evals/summary") {
      assert.equal(new Headers(init.headers).get("X-Internal-Token"), "fixture");
      return Response.json({ days: 1, summary: [{ count: 70, label: "private" }] });
    }
    assert.equal(url.pathname, "/claims");
    assert.equal(new Headers(init.headers).has("X-Internal-Token"), false);
    return Response.json({ claims });
  });
  const review = () => ledgerReview(env, now);
  assert.equal((await review()).status, "pass");
  claims = [card(0, 0.1), card(1)];
  assert.equal((await review()).status, "regression");
  for (claims of [[], [card(0)], [card(1), card(2)], [card(0), card(0)]]) {
    const result = await review();
    assert.equal(result.status, "inconclusive");
    assert.equal(result.evaluationsLastDay, 70);
    assert.doesNotMatch(JSON.stringify(result), /private|fixture/);
  }
});
test("invalid summaries and insecure targets fail closed", async t => {
  const fetch = t.mock.method(globalThis, "fetch", async () => Response.json({ days: 1, summary: [{ count: -1 }] }));
  await assert.rejects(ledgerReview({ ...env, WORKER_URL: "http://worker.example" }), /HTTPS/);
  assert.equal(fetch.mock.callCount(), 0);
  await assert.rejects(ledgerReview(env), /Invalid evaluation summary/);
});
