import { afterEach, describe, expect, it, vi } from "vitest";
import { buildStubEnv } from "../../testing/envStub";
import { GlimThinkAgent } from "../base";
import { providerRefusal } from "../providerRefusal";

vi.mock("@cloudflare/think", () => ({
  Think: class {
    env: unknown;
    constructor(_ctx: unknown, env: unknown) { this.env = env; }
  },
}));
class TestAgent extends GlimThinkAgent {}
function request(provider: "anthropic" | "openai") {
  const env = buildStubEnv({ ANTHROPIC_API_KEY: "test", OPENAI_API_KEY: "test" });
  return new TestAgent({} as DurableObjectState, env).synthesize({
    provider, prompt: "Private question", systemPrompt: "Reply",
  });
}
afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe("pinned critique requests through the AI SDK", () => {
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
