import test from "node:test";
import assert from "node:assert/strict";
import { completedHour, measuredModel } from "./evidence.js";
import { classify, judgeIdentity, judgeModel, judgeText } from "./piJudge.js";
import { compareScorecards, type EvalClaim } from "./scorecards.js";
import { fetchSpans } from "./spans.js";
import { THROUGHPUT_EVALUATORS } from "./throughput-evaluators.js";

function profile(ids: string[], baseUrl = "https://gateway.example/v1") {
  return JSON.stringify({ providers: { rhizo: {
    api: "openai-completions", apiKey: "$RHIZO_PI_API_KEY", baseUrl,
    models: ids.map(id => ({ id })),
  } } });
}

test("a retired primary or judge invalidates the whole Pi profile", () => {
  process.env.RHIZO_PI_API_KEY = "fixture";
  for (const id of ["MiniMax-M3", "minimax/M2", "gateway:MiniMaxAI/M2", "vendor.minimax_m2"]) {
    assert.equal(measuredModel(id), false);
    for (const ids of [[id, "judge"], ["primary", id]]) {
      process.env.RHIZO_PI_MODELS = profile(ids);
      assert.throws(judgeModel, /Pi profile/);
    }
  }
});

test("judge identity follows the configured route across key rotations and blocks cross-profile passes", async () => {
  const ids = ["primary", "judge"];
  process.env.RHIZO_PI_API_KEY = "fixture";
  process.env.RHIZO_PI_MODELS = profile(ids);
  const first = await judgeIdentity();
  assert.match(first, /^pi\/judge@[0-9a-f]{64}$/);
  process.env.RHIZO_PI_API_KEY = "rotated";
  assert.equal(await judgeIdentity(), first);
  process.env.RHIZO_PI_MODELS = profile(ids, "https://other.example/v1");
  const second = await judgeIdentity();
  assert.notEqual(first, second);
  const now = Date.parse("2026-04-16T12:32:12Z");
  const card = (at: number, judge_model: string): EvalClaim => ({
    claim_id: "run_" + at, claim_type: "ModelScorecard", agent_id: "agent_eval_harness",
    created_at: new Date(at).toISOString(),
    claim_data: JSON.stringify({ window: "per_run", generated_at: new Date(at).toISOString(), ...completedHour(at),
      judge_model, scorecard: { primary: { completeness: { n: 10, pass_rate: 1 } } } }),
  });
  const compare = (judge: string) => compareScorecards([card(now, judge), card(now - 3600000, first)], { now, threshold: 0.1 });
  assert.equal(compare(first).status, "pass");
  assert.equal(compare(second).status, "inconclusive");
  assert.equal(compare("pi/judge").status, "inconclusive");
});

test("Pi uses only the approved judge endpoint and accepts a complete streamed reply", async t => {
  process.env.RHIZO_PI_API_KEY = "fixture";
  process.env.RHIZO_PI_MODELS = profile(["primary", "judge"]);
  assert.equal(judgeModel(), "judge");
  let calls = 0;
  t.mock.method(globalThis, "fetch", async (input: RequestInfo | URL, init?: RequestInit) => {
    calls++;
    const request = new Request(input, init);
    assert.equal(request.redirect, "error");
    assert.equal(request.url, "https://gateway.example/v1/chat/completions");
    assert.equal(request.headers.get("authorization"), "Bearer fixture");
    const body = await request.json() as { model: string; stream: boolean };
    assert.equal(body.model, "judge");
    assert.equal(body.stream, true);
    const chunk = (delta: object, finish_reason: string | null) => "data: " + JSON.stringify({
      object: "chat.completion.chunk", id: "fixture", created: 1, model: "judge",
      choices: [{ index: 0, delta, finish_reason }],
    }) + "\n\n";
    return new Response(chunk({ role: "assistant", content: "sound" }, null) +
      chunk({}, "stop") + "data: [DONE]\n\n", { headers: { "Content-Type": "text/event-stream" } });
  });
  assert.equal(await judgeText("Review", "fixture"), "sound");
  assert.equal(calls, 1);
});

test("invalid labels or injection cannot assign credit", async () => {
  await assert.rejects(classify("rubric", { pass: 1 }, "input", "pass", async () => "constructor"), /Unknown/);
  assert.deepEqual(await classify("rubric", { pass: 1, fail: 0 }, "pass", "pass", async () => "fail"), { label: "fail", score: 0 });
});

test("reader checks window, deduplicates, and rejects a partial batch", async t => {
  process.env.RHIZO_PI_MODELS = profile(["primary"]);
  process.env.WORKER_URL = "https://worker.example";
  process.env.INTERNAL_TASK_TOKEN = "fixture";
  const sample = completedHour();
  const row = { id: "s1", name: "ai.generateText", traceId: "t1", startTime: sample.sample_start, attributes: {} };
  const pages = [
    { ...sample, rows: [row, row] },
    { ...sample, rows: [row, { ...row, name: "changed" }] },
    { ...sample, rows: [{ ...row, startTime: sample.sample_end }] },
    { ...sample, sample_start: "older", rows: [] },
  ];
  t.mock.method(globalThis, "fetch", async (url: URL, init: RequestInit) => {
    assert.equal(url.pathname, "/admin/evals/window");
    assert.match(new Headers(init.headers).get("x-rhizo-profile")!, /^[0-9a-f]{64}$/);
    assert.equal(init.redirect, "error");
    assert.equal(new Headers(init.headers).get("x-internal-token"), "fixture");
    return Response.json(pages.shift());
  });
  const read = () => fetchSpans(500, sample.sample_start, sample.sample_end);
  assert.equal((await read()).length, 1);
  await assert.rejects(read(), /Conflicting/);
  await assert.rejects(read(), /Invalid sample row/);
  await assert.rejects(read(), /Invalid sample window/);
});

import { openSession } from "./managed.js";
import { profileFingerprint, MANAGED_PRIMARY, MANAGED_JUDGE } from "./piProfile.js";
import { createHash } from "node:crypto";

test("the managed judge uses a one-hour-window grant, never the Worker secret", async t => {
  const worker = "https://worker.example";
  const env = { WORKER_URL: worker, INTERNAL_TASK_TOKEN: "private", RHIZO_PI_API_KEY: undefined as string | undefined,
    RHIZO_PI_MODELS: undefined as string | undefined };
  const fingerprint = await profileFingerprint({ RHIZO_PI_ORIGIN: worker });
  const status = { ok: true, mode: "pi", managed: true, capture: false, fingerprint };
  let hash = "";
  let reads = 0;
  t.mock.method(globalThis, "fetch", async (url: string, init: RequestInit) => {
    reads++;
    assert.equal(init.redirect, "error");
    assert.equal(new Headers(init.headers).get("X-Internal-Token"), "private");
    if (url === worker + "/admin/model-console-health") return Response.json(status);
    assert.equal(url, worker + "/admin/pi/session");
    const body = JSON.parse(String(init.body));
    assert.equal(body.client, "eval");
    assert.equal(body.period, completedHour().sample_start);
    hash = body.hash;
    return Response.json({ ...status, client: body.client, period: body.period });
  });
  assert.equal(await openSession(env, "eval"), "disabled");
  assert.equal(env.RHIZO_PI_API_KEY, undefined);
  status.capture = true;
  await assert.rejects(openSession(env, "check"));
  await assert.rejects(openSession({ ...env, WORKER_URL: worker + "/other" }, "eval"));
  status.fingerprint = "wrong";
  await assert.rejects(openSession(env, "eval"));
  status.fingerprint = fingerprint;
  assert.equal(reads, 3);
  assert.equal(await openSession(env, "eval"), "ready");
  assert.equal(reads, 5);
  assert.equal(hash, createHash("sha256").update(String(env.RHIZO_PI_API_KEY)).digest("hex"));
  assert.equal(await profileFingerprint(env), fingerprint);
  assert.deepEqual(JSON.parse(env.RHIZO_PI_MODELS!).providers.rhizo.models, [{id:MANAGED_PRIMARY},{id:MANAGED_JUDGE}]);
});

test("throughput omits unnamed tests, inconclusive screens and absent metrics", async () => {
  const verdict = {
    "hypothesis.test_name": "mlip_triplet.delta_verdict", "hypothesis.stage": "verdict",
    "hypothesis.resolved": true, "hypothesis.outcome": "refuted",
  };
  async function grades(changes: Record<string, unknown>) {
    const span = { id: "fixture", name: "hypothesis.verdict", attributes: { ...verdict, ...changes } };
    const scores = await Promise.all(THROUGHPUT_EVALUATORS.map(evaluate => evaluate(span)));
    return Object.fromEntries(scores.flatMap(s => s ? [[s.name, s.score]] : []));
  }
  for (const testName of [undefined, null, "", "  ", "unregistered"]) {
    assert.deepEqual(await grades({ "hypothesis.test_name": testName }), {});
  }
  assert.deepEqual(await grades({ "hypothesis.resolved": false }), {});
  assert.deepEqual(await grades({ "hypothesis.outcome": "inconclusive" }), {});
  assert.deepEqual(await grades({}), { refutation_health: 1 });
  assert.deepEqual(await grades({ "hypothesis.resolution_latency_ms": 0, "hypothesis.confidence_delta": false }),
    { refutation_health: 1 });
  assert.deepEqual(await grades({ "hypothesis.resolution_latency_ms": 60_000, "hypothesis.confidence_delta": 0 }),
    { refutation_health: 1, resolution_latency: 1, information_gain: 0.1 });
});
