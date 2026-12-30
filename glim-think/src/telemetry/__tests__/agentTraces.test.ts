import { describe, expect, it, vi } from "vitest";
import type { ReadableSpan } from "@opentelemetry/sdk-trace-base";
import { agentPayload, checkAgentTraces } from "../agentTraces";
import { evaluationConfig } from "../evaluation";
import { MANAGED_PRIMARY } from "../../../evals/evidence";
import type { Env } from "../../types";

const traceId = "1".repeat(32);
function call(name = "agent.Causal", retry = false) {
  return {
    name: "ai.generateText",
    attributes: {
      "ai.telemetry.metadata.productionSample": true,
      "ai.telemetry.functionId": name + (retry ? ".retry" : ""),
      "ai.prompt": '{"prompt":"private"}', "ai.response.text": "private",
      "url.full": "https://example.test/?q=private", "ai.model.provider": "pi.chat",
      "ai.model.id": MANAGED_PRIMARY, "ai.usage.inputTokens": 8, "ai.usage.outputTokens": 0,
    },
    spanContext: () => ({ traceId, spanId: (retry ? "b" : "a").repeat(16) }),
    startTime: [100 + Number(retry), 0], endTime: [101 + Number(retry), 0],
    status: { code: retry ? 2 : 1, message: "private" },
  } as unknown as ReadableSpan;
}

describe("Cloudflare Agent Tracing", () => {
  it("preserves timings, links, usage and errors without copying SDK payloads or statuses", () => {
    const data = agentPayload([call(), call("agent.Causal", true)])!;
    const [first, retry, parent] = data.resourceSpans[0].scopeSpans[0].spans;
    expect(parent).toMatchObject({ traceId, name: "invoke_agent agent.Causal", kind: 1,
      startTimeUnixNano: "100000000000", endTimeUnixNano: "102000000000", status: { code: 2 } });
    for (const span of [first, retry]) {
      expect(span).toMatchObject({ traceId, parentSpanId: parent.spanId, kind: 3 });
      expect(span.attributes).toEqual(expect.arrayContaining([
        { key: "gen_ai.usage.input_tokens", value: { intValue: "8" } },
        { key: "gen_ai.usage.output_tokens", value: { intValue: "0" } },
        { key: "gen_ai.provider.name", value: { stringValue: "pi" } },
        { key: "gen_ai.request.model", value: { stringValue: MANAGED_PRIMARY } },
      ]));
    }
    expect(JSON.stringify(data)).not.toMatch(/private|message|prompt|response|example/);
  });

  it("drops unknown names, user-controlled models, invalid IDs, unmarked calls and nested spans", () => {
    const sdk = call();
    expect(agentPayload([call("agent.private"), call("workspace.chat"), call("models.health-check"),
      { ...sdk, attributes: { ...sdk.attributes, "ai.telemetry.metadata.productionSample": false } },
      { ...sdk, name: "ai.generateText.doGenerate" },
      { ...sdk, spanContext: () => ({ ...sdk.spanContext(), traceId: "0".repeat(32) }) },
    ])).toBeNull();
    const unusual = { ...sdk, attributes: { ...sdk.attributes, "ai.model.provider": "private",
      "ai.model.id": "private", "ai.usage.inputTokens": -1 } };
    expect(JSON.stringify(agentPayload([unusual]))).not.toMatch(/private|input_tokens|request.model|provider.name/);
  });

  it("does not require private capture or forward a provider failure to researchers", async () => {
    const ingest = vi.fn().mockRejectedValue(new Error("private"));
    const put = vi.fn();
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    try {
      const config = evaluationConfig({ AGENT_TRACES: { ingest }, CONFIG: { put } } as unknown as Env);
      expect(config.handlers.fetch.acceptTraceContext).toBe(false);
      expect(config.fetch.includeTraceContext).toBe(false);
      const send = (spans: ReadableSpan[]) => new Promise<number>(resolve =>
        config.exporter.export(spans, res => resolve(res.code)));
      expect(await send([call("workspace.chat")])).toBe(0);
      expect(await send([call()])).toBe(1);
      expect(ingest).toHaveBeenCalledOnce();
      expect(put).not.toHaveBeenCalled();
      expect(warn.mock.calls).toEqual([["Agent trace submission failed"]]);
    } finally {
      warn.mockRestore();
    }
  });
});

describe("synthetic trace receipt", () => {
  const revision = "a".repeat(40);
  const request = () => new Request("https://worker.example/ops/agent-trace-check", {
    method: "POST", headers: { "X-Internal-Token": "private" },
  });
  const service = { COMMIT_SHA: revision, INTERNAL_TASK_TOKEN: "private" };

  it("submits one metadata-only batch and returns only fresh IDs and the deployed revision", async () => {
    const ingest = vi.fn().mockResolvedValue(new Response(null, { status: 202 }));
    const env = { ...service, AGENT_TRACES: { ingest } };
    const response = await checkAgentTraces(request(), env);
    expect(response.status).toBe(200);
    expect(response.headers.get("Cache-Control")).toBe("no-store");
    const receipt = await response.json<{ traceIds: string[]; conversationId: string }>();
    expect(receipt).toEqual({ ok: true, revision, conversationId: expect.stringMatching(/^[a-f0-9]{32}$/),
      traceIds: expect.any(Array) });
    expect(receipt.traceIds).toHaveLength(32);
    expect(new Set([...receipt.traceIds, receipt.conversationId]).size).toBe(33);
    expect(ingest).toHaveBeenCalledOnce();
    const expected = receipt.traceIds.map(traceId => {
      expect(traceId).toMatch(/^(?!0+$)[a-f0-9]{32}$/);
      return {
        traceId, spanId: expect.stringMatching(/^(?!0+$)[a-f0-9]{16}$/),
        name: "invoke_agent rhizo-trace-check", kind: 1, status: { code: 1 },
        startTimeUnixNano: expect.stringMatching(/^\d+$/), endTimeUnixNano: expect.stringMatching(/^\d+$/),
        attributes: [
          { key: "gen_ai.operation.name", value: { stringValue: "invoke_agent" } },
          { key: "gen_ai.agent.name", value: { stringValue: "rhizo-trace-check" } },
          { key: "gen_ai.agent.id", value: { stringValue: "rhizo-trace-check" } },
          { key: "gen_ai.conversation.id", value: { stringValue: receipt.conversationId } },
        ],
      };
    });
    expect(ingest.mock.calls[0]).toEqual([{
      resourceSpans: [{ resource: { attributes: [] }, scopeSpans: [{ scope: { name: "rhizo" }, spans: expected }] }],
    }]);
  });

  it("fails closed on development, missing configuration or private capture and never retries a rejection", async () => {
    const ingest = vi.fn().mockResolvedValueOnce(new Response("private", { status: 403 }))
      .mockRejectedValueOnce(new Error("private"));
    const env = { ...service, AGENT_TRACES: { ingest } };
    for (const override of [{ DEV_MODE: "true" }, { INTERNAL_TASK_TOKEN: "" }, { INTERNAL_TASK_TOKEN: "other" }]) {
      expect((await checkAgentTraces(request(), { ...env, ...override })).status).toBe(403);
    }
    for (const override of [{ RHIZO_EVAL_CAPTURE: "1" }, { COMMIT_SHA: "" }, { AGENT_TRACES: undefined }]) {
      expect((await checkAgentTraces(request(), { ...env, ...override })).status).toBe(503);
    }
    expect(ingest).not.toHaveBeenCalled();
    for (let i = 1; i <= 2; i++) {
      const response = await checkAgentTraces(request(), env);
      expect(response.status).toBe(502);
      expect(response.headers.get("Cache-Control")).toBe("no-store");
      expect(await response.json()).toEqual({ ok: false, error: "Trace submission failed" });
      expect(ingest).toHaveBeenCalledTimes(i);
    }
  });
});
