import { describe, expect, it, vi } from "vitest";
import { SpanStatusCode } from "@opentelemetry/api";
import type { ReadableSpan } from "@opentelemetry/sdk-trace-base";
import { completedHour } from "../../../evals/evidence";
import { profileFingerprint } from "../../../evals/piProfile";
import { evaluationConfig } from "../evaluation";
import { evaluationCaptureEnabled, evaluationRow, prefix, readEvaluationWindow, type EvaluationSpan } from "../evaluationWindow";
import type { Env } from "../../types";

const models = (judge: string) => JSON.stringify({ providers: { rhizo: {
  baseUrl: "https://gateway.example/v1", api: "openai-completions", apiKey: "$RHIZO_PI_API_KEY",
  models: [{ id: "model" }, { id: judge }],
} } });

function span(name = "ai.generateText", agent = "agent.Orchestrator", output = "answer") {
  return { name, startTime: [1700000000, 0], endTime: [1700000001, 0],
    spanContext: () => ({ traceId: "trace", spanId: "span" }), attributes: {
      "ai.model.id": "model", "ai.telemetry.functionId": agent, "ai.telemetry.metadata.productionSample": true,
      "ai.prompt": JSON.stringify({ prompt: "input", system: "forbidden", messages: ["forbidden"] }),
      "ai.response.text": output, "input.value": "forbidden", "output.value": "forbidden",
      "http.request.header.authorization": "forbidden", "ai.response.reasoning": "forbidden",
    } } as EvaluationSpan;
}

describe("private evaluation capture", () => {
  it("selects top-level research calls, excludes chat, probes, reasoning, headers and oversize rows", () => {
    const accepted = evaluationRow(span());
    expect(accepted?.attributes).toMatchObject({ "input.value": "input", "output.value": "answer" });
    expect(JSON.stringify(accepted)).not.toContain("forbidden");
    expect(evaluationRow(span("ai.generateText.doGenerate"))).toBeNull();
    expect(evaluationRow(span("ai.generateText", "workspace.chat"))).toBeNull();
    expect(evaluationRow(span("ai.streamText"))).toBeNull();
    expect(evaluationRow(span("ai.generateText", "models.health-check"))).toBeNull();
    expect(evaluationRow(span("ai.generateText", "agent.Orchestrator", "x".repeat(32768)))).toBeNull();
  });

  it("attributes approved SDK calls to the configured model without mutating the original span", () => {
    const sdk = span();
    const attributes = Object.freeze({ ...sdk.attributes, "ai.response.model": "provider-snapshot" });
    const row = evaluationRow({ ...sdk, attributes });
    expect(row?.attributes).toMatchObject({
      "llm.model_name": "model", "ai.model.id": "model", "ai.response.model": "provider-snapshot",
    });
    expect(attributes).not.toHaveProperty("llm.model_name");
    expect(evaluationRow({ ...sdk, attributes: { ...attributes, "ai.telemetry.metadata.productionSample": false } })).toBeNull();
  });

  it("keeps experiment labels, diagnostics, history and unmeasured lifecycle data out of private capture", () => {
    const agent = span();
    expect(evaluationRow({ ...agent, status: { code: SpanStatusCode.ERROR } })).toBeNull();
    for (const flag of [false, undefined, "true"]) {
      expect(evaluationRow({ ...agent, attributes: { ...agent.attributes, "ai.telemetry.metadata.productionSample": flag } })).toBeNull();
    }
    for (const prompt of ["malformed", '{"messages":["forbidden"]}', '{"prompt":["forbidden"]}']) {
      expect(evaluationRow({ ...agent, attributes: { ...agent.attributes, "ai.prompt": prompt } })).toBeNull();
    }
    for (const id of ["research.comprehend-paper", "research.reason-on-hypothesis", "AutoDiary", "DiaryDraft", "agent.Theorist.retry"]) {
      expect(evaluationRow(span("ai.generateText", id))?.attributes["input.value"]).toBe("input");
    }
    const verdict = { "hypothesis.stage": "verdict", "hypothesis.resolved": true, "hypothesis.outcome": "refuted" };
    const row = (fields: Record<string, unknown>) =>
      evaluationRow({ ...span("hypothesis.verdict"), attributes: { ...verdict, ...fields } });
    expect(row({})).toBeNull();
    expect(row({ "hypothesis.test_name": "screen", "hypothesis.resolved": false })).toBeNull();
    expect(row({ "hypothesis.test_name": "mlip_triplet.delta_verdict" })?.attributes).toMatchObject(verdict);
  });

  it("captures only for an opted-in, complete Pi configuration and binds the original judge", async () => {
    const put = vi.fn().mockResolvedValue(undefined);
    const env = { INTERNAL_TASK_TOKEN: "fixture", RHIZO_PI_API_KEY: "fixture-key",
      RHIZO_PI_MODELS: models("original"), RHIZO_EVAL_CAPTURE: "1", CONFIG: { put } } as unknown as Env;
    const input = span() as ReadableSpan;
    const save = (exporter: ReturnType<typeof evaluationConfig>["exporter"]) =>
      new Promise<number>(resolve => exporter.export([input], result => resolve(result.code)));
    for (const override of [{ RHIZO_EVAL_CAPTURE: undefined }, { INTERNAL_TASK_TOKEN: " " },
      { RHIZO_PI_API_KEY: undefined }, { RHIZO_PI_API_KEY: "malformed key" },
      { RHIZO_PI_MODELS: undefined }, { RHIZO_PI_MODELS: "{}" }]) {
      const disabled = { ...env, ...override };
      expect(evaluationCaptureEnabled(disabled)).toBe(false);
      expect(await save(evaluationConfig(disabled).exporter)).toBe(0);
    }
    expect(put).not.toHaveBeenCalled();
    expect(evaluationCaptureEnabled(env)).toBe(true);
    const digest = await profileFingerprint(env);
    const { exporter } = evaluationConfig(env);
    env.RHIZO_PI_MODELS = models("next");
    expect(await save(exporter)).toBe(0);
    expect(put).toHaveBeenCalledOnce();
    expect(put.mock.calls[0][0]).toMatch(new RegExp("^" + prefix(evaluationRow(input)!.startTime) + digest + ":"));
    expect(JSON.parse(put.mock.calls[0][1])).toMatchObject([{ attributes: {
      "llm.model_name": "model", "input.value": "input", "output.value": "answer",
    } }]);
    expect(JSON.stringify(put.mock.calls)).not.toMatch(/fixture-key|gateway\.example|forbidden/);
  });

  it("requires capture, internal authentication and matching Pi profiles before KV reads", async () => {
    const list = vi.fn();
    const get = vi.fn().mockResolvedValue([evaluationRow(span())]);
    const env = { INTERNAL_TASK_TOKEN: "fixture", RHIZO_PI_MODELS: models("judge"),
      RHIZO_PI_API_KEY: "fixture-key", CONFIG: { list, get } } as unknown as Env;
    const digest = await profileFingerprint(env);
    const sample = completedHour();
    const request = (key = "fixture", at = sample.sample_start, profile = digest) =>
      readEvaluationWindow(env, new Request("https://worker.example/admin/evals/window?since=" + at,
        { headers: { "X-Internal-Token": key, "X-Rhizo-Profile": profile } }));
    expect((await request("wrong")).status).toBe(403);
    expect((await request()).status).toBe(503);
    env.RHIZO_EVAL_CAPTURE = "1";
    expect((await request("fixture", sample.sample_end)).status).toBe(409);
    expect((await request("fixture", sample.sample_start, "stale")).status).toBe(409);
    expect(list).not.toHaveBeenCalled();
    const hour = prefix(sample.sample_start);
    const own = { name: hour + digest + ":batch" };
    const other = { name: hour + await profileFingerprint({ RHIZO_PI_MODELS: models("other") }) + ":batch" };
    for (const keys of [[other], [own, other], [{ name: hour + "untagged" }]]) {
      list.mockResolvedValueOnce({ list_complete: true, keys });
      expect((await request()).status).toBe(409);
    }
    expect(get).not.toHaveBeenCalled();
    list.mockResolvedValue({ list_complete: true, keys: [own] });
    const response = await request();
    expect(response.headers.get("Cache-Control")).toContain("no-store");
    expect(await response.json()).toMatchObject({ ...sample, rows: [{id:"span"}] });
    list.mockResolvedValueOnce({ list_complete: false, keys: [] });
    expect((await request()).status).toBe(413);
    get.mockResolvedValueOnce(null);
    expect((await request()).status).toBe(503);
  });
});
