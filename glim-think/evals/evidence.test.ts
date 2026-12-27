import { test } from "node:test";
import assert from "node:assert/strict";
import { completedHour } from "./evidence.js";
import { judgeModel } from "./judge.js";
import { extractLLMMeta } from "./openinference.js";
import { fetchProjectSpans } from "./phoenixRest.js";

const now = Date.parse("2026-04-16T12:32:12Z");

test("samples a completed UTC hour once even across offset timestamps and duplicate spans", async t => {
  const sample = completedHour(now);
  assert.deepEqual(sample, { sample_start: "2026-04-16T11:00:00.000Z", sample_end: "2026-04-16T12:00:00.000Z" });
  process.env.PHOENIX_COLLECTOR_ENDPOINT = "https://phoenix.example";
  process.env.PHOENIX_API_KEY = "test";
  const span = (span_id: string, start_time: string) => ({ span_id, start_time });
  t.mock.method(globalThis, "fetch", async () => Response.json({ data: [
    span("late", sample.sample_end), span("dup", "2026-04-16T13:29:00+02:00"),
    span("dup", "2026-04-16T11:29:00Z"), span("bad", "unknown"), span("first", sample.sample_start),
    span("early", "2026-04-16T12:59:00+02:00"),
  ] }));
  const spans = await fetchProjectSpans({ since: sample.sample_start, until: sample.sample_end });
  assert.deepEqual(spans.map(s => s.span_id), ["dup", "first"]);
});

test("allows the operator to configure the evaluation model independently", () => {
  delete process.env.OPENAI_EVAL_MODEL;
  assert.equal(judgeModel(), "gpt-6-luna");
  process.env.OPENAI_EVAL_MODEL = "gpt-6.2-sol";
  assert.equal(judgeModel(), "gpt-6.2-sol");
  process.env.OPENAI_EVAL_MODEL = "minimax";
  assert.throws(() => judgeModel(), /GPT model/);
});

test("queries the closed window with the Node client and never follows sign-in redirects", async t => {
  process.env.PHOENIX_COLLECTOR_ENDPOINT = "https://phoenix.example/s/test/v1/traces";
  delete process.env.PHOENIX_ENDPOINT;
  process.env.PHOENIX_PROJECT_NAME = "glim-think";
  process.env.PHOENIX_API_KEY = "test";
  const { sample_start: since, sample_end: until } = completedHour(now);
  const pages = [
    Response.redirect("https://phoenix.example/login?private=1"),
    new Response("<html>private</html>", { headers: { "content-type": "text/html" } }),
    Response.json({ error: "private" }),
  ];
  t.mock.method(globalThis, "fetch", async (url: URL, init: RequestInit) => {
    assert.equal(url.pathname, "/s/test/v1/projects/glim-think/spans");
    assert.equal(url.searchParams.get("start_time"), since);
    assert.equal(url.searchParams.get("end_time"), until);
    assert.equal(new Headers(init.headers).get("user-agent"), "node");
    assert.equal(init.redirect, "manual");
    return pages.shift();
  });
  for (const message of ["302 sign-in redirect", "non-JSON response", "invalid page"]) {
    await assert.rejects(fetchProjectSpans({ since, until }), { message: "Phoenix spans REST " + message });
  }
});

test("attributes AI SDK calls even when the OpenInference projection is missing", () => {
  const attrs = { "ai.model.id": "requested", "ai.response.model": "answered" };
  assert.equal(extractLLMMeta({ "ai.model.id": "requested" }).model, "requested");
  assert.equal(extractLLMMeta(attrs).model, "answered");
  assert.equal(extractLLMMeta({ ...attrs, "llm.model_name": "normalized" }).model, "normalized");
});
