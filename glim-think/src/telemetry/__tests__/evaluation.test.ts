import { describe, expect, it, vi } from "vitest";
import type { ReadableSpan } from "@opentelemetry/sdk-trace-base";
import { completedHour } from "../../../evals/evidence";
import { profileFingerprint } from "../../../evals/piProfile";
import { evaluationRow, readEvaluationWindow } from "../evaluation";
import type { Env } from "../../types";

function span(name = "ai.generateText", agent = "agent.Orchestrator", output = "answer") {
  return { name, startTime: [1700000000, 0], endTime: [1700000001, 0],
    spanContext: () => ({ traceId: "trace", spanId: "span" }), attributes: {
      "ai.model.id": "model", "ai.telemetry.functionId": agent, "ai.prompt": "input", "ai.response.text": output,
      "http.request.header.authorization": "forbidden", "ai.response.reasoning": "forbidden",
    } } as unknown as ReadableSpan;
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

  it("requires capture, internal authentication and matching Pi profiles before KV reads", async () => {
    const list = vi.fn().mockResolvedValue({ list_complete: true, keys: [{name: "batch"}] });
    const get = vi.fn().mockResolvedValue([evaluationRow(span())]);
    const env = { INTERNAL_TASK_TOKEN: "fixture", RHIZO_PI_MODELS: JSON.stringify({ providers: {rhizo: {
      baseUrl: "https://gateway.example/v1", api: "openai-completions", apiKey: "$RHIZO_PI_API_KEY", models: [{id:"model"}],
    }} }), CONFIG: { list, get } } as unknown as Env;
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
    const response = await request();
    expect(response.headers.get("Cache-Control")).toContain("no-store");
    expect(await response.json()).toMatchObject({ ...sample, rows: [{id:"span"}] });
    list.mockResolvedValueOnce({ list_complete: false, keys: [] });
    expect((await request()).status).toBe(413);
    get.mockResolvedValueOnce(null);
    expect((await request()).status).toBe(503);
  });
});
