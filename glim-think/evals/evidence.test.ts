import { test } from "node:test";
import assert from "node:assert/strict";
import { completedHour } from "./evidence.js";
import { judgeModel } from "./judge.js";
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
