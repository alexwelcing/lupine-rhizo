import test from "node:test";
import assert from "node:assert/strict";
import { completedHour } from "./evidence.js";
import { classify, judgeModel, judgeText } from "./piJudge.js";
import { fetchSpans } from "./spans.js";

test("Pi uses only the approved judge endpoint and accepts a complete streamed reply", async t => {
  process.env.RHIZO_PI_API_KEY = "fixture";
  process.env.RHIZO_PI_MODELS = JSON.stringify({ providers: { rhizo: {
    api: "openai-completions", apiKey: "$RHIZO_PI_API_KEY", baseUrl: "https://gateway.example/v1",
    models: [{ id: "primary" }, { id: "judge" }],
  } } });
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
  process.env.RHIZO_PI_MODELS = JSON.stringify({ providers: { rhizo: {
    api: "openai-completions", apiKey: "$RHIZO_PI_API_KEY", baseUrl: "https://gateway.example/v1",
    models: [{ id: "primary" }],
  } } });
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
