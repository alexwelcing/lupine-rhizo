import { afterEach, describe, expect, it, vi } from "vitest";
import { buildStubEnv, stubLedger } from "../../testing/envStub";
import { trace } from "@opentelemetry/api";
import { BasicTracerProvider, InMemorySpanExporter, SimpleSpanProcessor } from "@opentelemetry/sdk-trace-base";
import { evaluationConfig } from "../../telemetry/evaluation";
import { GlimThinkAgent } from "../base";
import { providerRefusal } from "../providerRefusal";

vi.mock("@cloudflare/think", () => ({
  Think: class {
    env: unknown;
    constructor(_ctx: unknown, env: unknown) { this.env = env; }
  },
}));
class Orchestrator extends GlimThinkAgent {}
function request(provider: "anthropic" | "openai") {
  const env = buildStubEnv({ ANTHROPIC_API_KEY: "test", OPENAI_API_KEY: "test" });
  return new Orchestrator({} as DurableObjectState, env).synthesize({
    provider, prompt: "Private question", systemPrompt: "Reply",
  });
}
afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe("pinned critique requests through the AI SDK", () => {
  it("keeps an actual SDK diagnostic out of private samples and D1 quality history", async () => {
    const exporter = new InMemorySpanExporter();
    const tracer = new BasicTracerProvider({ spanProcessors: [new SimpleSpanProcessor(exporter)] });
    const writes: string[] = [];
    const put = vi.fn().mockResolvedValue(undefined);
    const ingest = vi.fn().mockResolvedValue({ ok: true });
    const env = buildStubEnv({
      LEDGER: stubLedger({ onPrepare(sql) { if (sql.includes("INSERT INTO evaluations")) writes.push(sql); } }),
      RHIZO_PI_ORIGIN: "https://worker.example", RHIZO_EVAL_CAPTURE: "1", INTERNAL_TASK_TOKEN: "fixture",
      CONFIG: { put } as unknown as KVNamespace, AGENT_TRACES: { ingest },
      AI: { run: vi.fn(async () => ({ choices: [{ index: 0, finish_reason: "stop",
        message: { role: "assistant", content: "Answer" } }] })) } as unknown as Ai,
    });
    const agent = new Orchestrator({} as DurableObjectState, env);
    trace.setGlobalTracerProvider(tracer);
    try {
      const common = { provider: "pi" as const, systemPrompt: "private system instructions" };
      await agent.synthesize({ ...common, prompt: "fixed diagnostic", diagnostic: true });
      await agent.synthesize({ ...common, prompt: "real question" });
      await tracer.forceFlush();
      const saved = await new Promise<number>(resolve => evaluationConfig(env).exporter.export(
        exporter.getFinishedSpans(), result => resolve(result.code),
      ));
      expect(saved).toBe(0);
      expect(put).toHaveBeenCalledOnce();
      const rows = JSON.parse(put.mock.calls[0][1]);
      expect(rows).toHaveLength(1);
      expect(rows[0]?.attributes).toMatchObject({ "input.value": "real question", "output.value": "Answer" });
      expect(JSON.stringify(rows)).not.toContain("private system instructions");
      expect(writes).toHaveLength(1);
      expect(ingest).toHaveBeenCalledOnce();
      const sent = ingest.mock.calls[0][0];
      expect(sent.resourceSpans[0].scopeSpans[0].spans).toMatchObject([
        { name: "chat", traceId: rows[0].traceId, spanId: rows[0].id },
        { name: "invoke_agent agent.Orchestrator", traceId: rows[0].traceId },
      ]);
      expect(JSON.stringify(sent)).not.toMatch(/question|diagnostic|Answer|private|worker.example|fixture/);
    } finally {
      trace.disable();
      await tracer.shutdown();
    }
  });

  it.each([
    ["anthropic", 400, "invalid_request_error", "Your credit balance is too low to access the Anthropic API.", "billing"],
    ["openai", 429, "insufficient_quota", "Private provider details", "billing"],
    ["openai", 429, "rate_limit_exceeded", "Too many requests", "rate_limit_or_quota"],
    ["openai", 401, "invalid_api_key", "Private provider details", "access"],
  ] as const)("returns a sanitized refusal on %s HTTP %i", async (provider, status, code, message, refusal) => {
    const fetchMock = vi.fn(async () => Response.json({
      type: "error", error: { message, code, type: code },
    }, { status }));
    vi.stubGlobal("fetch", fetchMock);
    const result = await request(provider);
    expect(result).toEqual({ text: "", text_with_reasoning: "", refusal, latency_ms: expect.any(Number) });
    expect(fetchMock).toHaveBeenCalledTimes(1);
  });

  it("defers a bare 429 without retrying, even with an unparseable response", async () => {
    const fetchMock = vi.fn(async () => new Response("throttled", { status: 429 }));
    vi.stubGlobal("fetch", fetchMock);
    expect(await request("openai")).toMatchObject({ text: "", refusal: "rate_limit_or_quota" });
    expect(fetchMock).toHaveBeenCalledOnce();
  });

  it("does not retry or reclassify a transient service failure", async () => {
    const status = 503;
    const timer = vi.spyOn(AbortSignal, "timeout");
    const fetchMock = vi.fn(async () => Response.json({
      error: { message: "Too many requests", code: "rate_limit_exceeded" },
    }, { status }));
    vi.stubGlobal("fetch", fetchMock);
    await expect(request("openai")).rejects.toMatchObject({ statusCode: status });
    expect(timer).toHaveBeenCalledWith(30_000);
    expect(fetchMock).toHaveBeenCalledTimes(1);
  });

  it("does not infer a hard rejection from an ambiguous RPC, message or timeout", () => {
    expect(providerRefusal(new Error("insufficient_quota"))).toBeNull();
    expect(providerRefusal({ statusCode: 429, message: "temporary quota" })).toBeNull();
    expect(providerRefusal({ statusCode: 504, message: "credit balance" })).toBeNull();
    expect(providerRefusal({ statusCode: 400, message: "invalid model" })).toBeNull();
    expect(providerRefusal({ statusCode: 402 })).toBe("billing");
    expect(providerRefusal({ statusCode: 403 })).toBe("access");
  });
});
