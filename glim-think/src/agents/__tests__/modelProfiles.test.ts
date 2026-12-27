import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Env } from "../../types";

const mocks = vi.hoisted(() => ({
  generate: vi.fn(), quality: vi.fn(),
  factory: vi.fn((provider: string, config: unknown, modelId: string, settings?: unknown) => ({
    provider, config, modelId, settings,
  })),
}));
vi.mock("workers-ai-provider", () => ({ createWorkersAI: (config: unknown) =>
  (id: string, settings: unknown) => mocks.factory("workers-ai", config, id, settings) }));
vi.mock("@ai-sdk/openai", () => ({ createOpenAI: (config: unknown) => ({
  responses: (id: string) => mocks.factory("openai.responses", config, id),
}) }));
vi.mock("@ai-sdk/anthropic", () => ({ createAnthropic: (config: unknown) => ({
  languageModel: (id: string) => mocks.factory("anthropic", config, id),
}) }));
vi.mock("@ai-sdk/google", () => ({ createGoogleGenerativeAI: (config: unknown) => ({
  languageModel: (id: string) => mocks.factory("google", config, id),
}) }));
vi.mock("@ai-sdk/openai-compatible", () => ({ createOpenAICompatible: (config: unknown) => ({
  chatModel: (id: string) => mocks.factory("compatible", config, id),
}) }));
vi.mock("ai", () => ({ generateText: mocks.generate, wrapLanguageModel: ({ model }: { model: unknown }) => model }));
vi.mock("../../evals/store", () => ({ getModelQualityTrend: mocks.quality }));

import { getModelCatalog, MODEL_DEFAULTS, WORKERS_FAST_PROFILE, WORKERS_DEEP_PROFILE } from "../modelProfiles";
import { fastModel, generateForProvider, generateResearchText, selectDeepRoute, selectModel, selectModelProfile } from "../models";
import { exerciseDeepTier } from "../../admin/diag";
import { gatewayModel } from "../gateway";

function env(overrides: Partial<Env> = {}): Env {
  return { AI: {}, CONFIG: { get: vi.fn().mockResolvedValue(null), put: vi.fn() }, ...overrides } as unknown as Env;
}
const modelIdentity = (model: unknown) => model as { modelId: string; provider: string; config: { baseURL?: string }; settings?: unknown };
beforeEach(() => {
  vi.clearAllMocks();
  mocks.quality.mockResolvedValue({});
  mocks.generate.mockResolvedValue({ text: "answer", finishReason: "stop", usage: {} });
});

describe("safe model catalog", () => {
  it("exposes modern generation choices and a separate decision-only Clef role", () => {
    const catalog = getModelCatalog(env());
    expect(catalog.accountAvailability).toBe("unverified");
    expect(catalog.profiles.find(p => p.id === "workers-flash")).toMatchObject({ modelId: WORKERS_FAST_PROFILE, role: "fast", availability: "configured-unverified" });
    expect(catalog.profiles.find(p => p.id === "workers-deep")).toMatchObject({ modelId: WORKERS_DEEP_PROFILE, role: "deep" });
    expect(catalog.profiles.find(p => p.id === "clef")?.role).toBe("decision");
    expect(MODEL_DEFAULTS).toMatchObject({ openai: "gpt-6.1-sol", anthropic: "claude-sonnet-5-5", zai: "glm-5.3", google: "gemini-3.8-flash" });
  });

  it("reports credential presence without returning secrets or account metadata", () => {
    const catalog = getModelCatalog(env({ OPENAI_API_KEY: "test-private-key", AI_GATEWAY_TOKEN: "test-private-gateway", AI_GATEWAY_ACCOUNT_ID: "private-account", ZAI_API_KEY: "  " }));
    const serialized = JSON.stringify(catalog);
    expect(serialized).not.toMatch(/test-private|private-account/);
    expect(catalog.profiles.find(p => p.id === "openai")?.configured).toBe(true);
    expect(catalog.profiles.find(p => p.id === "zai")?.configured).toBe(false);
    expect(mocks.generate).not.toHaveBeenCalled();
  });
});

describe("model selection identity and policy", () => {
  it("does not let an experiment or coordinator label opt a call into production capture", async () => {
    const args = { prompt: "fixture", agentClass: "AutoDiary" };
    await generateResearchText(env(), args);
    await generateForProvider(env(), "workers-ai", args);
    await generateResearchText(env(), { ...args, productionSample: true });
    expect(mocks.generate.mock.calls.map(([call]) =>
      call.experimental_telemetry.metadata?.productionSample === true)).toEqual([false, false, true]);
  });

  it("honors Workers overrides in fast, fallback and coordinator identities", async () => {
    const configured = env({ WORKERS_AI_MODEL: "@cf/custom/model" });
    expect(modelIdentity(fastModel(configured)).modelId).toBe("@cf/custom/model");
    expect(await selectDeepRoute(configured)).toMatchObject({ provider: "workers-ai", modelId: "@cf/custom/model", reason: "no-deep-provider-configured" });
    expect(await generateForProvider(configured, "workers-ai", { prompt: "test", agentClass: "Test" })).toMatchObject({ model: "@cf/custom/model" });
  });

  it("uses an OpenAI-only credential in synchronous and async deep paths via Responses", async () => {
    const configured = env({ OPENAI_API_KEY: "test" });
    expect(modelIdentity(selectModel(configured, "deep"))).toMatchObject({ provider: "openai.responses", modelId: MODEL_DEFAULTS.openai });
    expect(await selectDeepRoute(configured)).toMatchObject({ provider: "openai", modelId: MODEL_DEFAULTS.openai });
  });

  it("honors a configured preferred provider and never grants missing credentials", async () => {
    const configured = env({ OPENAI_API_KEY: "test", ANTHROPIC_API_KEY: "test", DEEP_PROVIDER: "anthropic", ANTHROPIC_MODEL: "custom-sonnet" });
    expect(modelIdentity(selectModel(configured, "deep")).modelId).toBe("custom-sonnet");
    expect(await selectDeepRoute(configured)).toMatchObject({ provider: "anthropic", modelId: "custom-sonnet", reason: "preferred-provider" });
    expect(await selectDeepRoute(env({ DEEP_PROVIDER: "openai" }))).toMatchObject({ provider: "workers-ai", reason: "preferred-provider-unavailable" });
  });

  it("ignores retired credentials, stale defaults and stale scorecards", async () => {
    const configured = env({ DEEP_PROVIDER: "minimax", OPENAI_API_KEY: "test", ZAI_API_KEY: "z", ...{ MINIMAX_API_KEY: "old" } });
    mocks.quality.mockResolvedValue({ minimax: { score: 1, n: 80 }, zai: { score: 1, n: 80 } });
    expect(getModelCatalog(configured).profiles.map(p => p.id)).not.toContain("minimax");
    expect(await selectDeepRoute(configured)).toMatchObject({ provider: "openai", reason: "preferred-provider-unavailable" });
    await expect(selectDeepRoute(configured, { modelOverride: "MiniMax-M3" })).rejects.toThrow("Claude or GPT");
    await expect(selectModelProfile(configured, "minimax")).rejects.toThrow("Unknown");
  });

  it.each([["anthropic", "claude-test"], ["openai", "gpt-test"]])("pins %s through the actual gateway adapter", async (provider, modelOverride) => {
    const configured = env({ OPENAI_API_KEY: "test", ANTHROPIC_API_KEY: "a", AI_GATEWAY_ACCOUNT_ID: "account", AI_GATEWAY_ID: "gateway" });
    const route = await selectDeepRoute(configured, { modelOverride });
    expect(route).toMatchObject({ provider, modelId: modelOverride, model: { modelId: modelOverride } });
    mocks.generate.mockRejectedValueOnce(new Error("experiment failed"));
    await expect(generateResearchText(configured, { prompt: "test", agentClass: "Test", modelOverride })).rejects.toThrow("experiment failed");
    expect(mocks.generate).toHaveBeenCalledTimes(1);
  });

  it("keeps scorecard routing and reports its reason", async () => {
    mocks.quality.mockResolvedValue({ openai: { score: 0.95, n: 10 }, zai: { score: 0.7, n: 10 } });
    expect(await selectDeepRoute(env({ OPENAI_API_KEY: "test", ZAI_API_KEY: "test" }))).toMatchObject({ provider: "openai", reason: "quality-scorecard" });
  });

  it("ranks current model IDs ahead of legacy provider-level scores", async () => {
    mocks.quality.mockResolvedValue({
      openai: { score: 1, n: 90 }, [MODEL_DEFAULTS.openai]: { score: 0.3, n: 10 },
      [MODEL_DEFAULTS.anthropic]: { score: 0.83, n: 12 },
    });
    const route = await selectDeepRoute(env({ OPENAI_API_KEY: "test", ANTHROPIC_API_KEY: "test" }));
    expect(route).toMatchObject({ provider: "anthropic", reason: "quality-scorecard" });
  });

  it("keeps modern Workers profiles explicit and chooses low reasoning for Flash", async () => {
    const flash = await selectModelProfile(env(), "workers-flash");
    expect(flash).toMatchObject({ provider: "workers-ai", modelId: WORKERS_FAST_PROFILE, reason: "selected-profile" });
    expect(modelIdentity(flash.model).settings).toEqual({ chat_template_kwargs: { enable_thinking: false } });
    expect(await selectDeepRoute(env({ DEEP_PROVIDER: "workers-ai", WORKERS_AI_DEEP_MODEL: "@cf/custom/deep" }))).toMatchObject({ modelId: "@cf/custom/deep" });
    await expect(selectModelProfile(env(), "clef")).rejects.toThrow("Decision profiles");
    await expect(selectModelProfile(env(), "openai")).rejects.toThrow("not configured");
    await expect(selectModelProfile(env(), "invented")).rejects.toThrow("Unknown");
  });
});

describe("runtime fallback", () => {
  it("probes the alternate critique route and only returns bounded failure details", async () => {
    mocks.generate.mockRejectedValueOnce(Object.assign(new Error("Your credit balance is too low. private details"), { statusCode: 400 }))
      .mockResolvedValueOnce({ text: "OK" });
    const verdict = await exerciseDeepTier(env({ ANTHROPIC_API_KEY: "a", OPENAI_API_KEY: "b" }));
    expect(verdict).toMatchObject({
      ok: true, provider: "openai", failures: [{ provider: "anthropic", status: 400, reason: "billing" }],
    });
    expect(JSON.stringify(verdict)).not.toContain("private details");
  });

  it("rejects a non-answer and never retries a health check inside the SDK", async () => {
    mocks.generate.mockResolvedValueOnce({ text: "untrusted upstream response" });
    const verdict = await exerciseDeepTier(env({ OPENAI_API_KEY: "x" }));
    expect(verdict).toMatchObject({ ok: false, failures: [{ provider: "openai", reason: "unexpected_reply" }] });
    expect(mocks.generate).toHaveBeenCalledOnce();
    expect(mocks.generate.mock.calls[0][0]).toMatchObject({ maxRetries: 0, abortSignal: expect.any(AbortSignal) });
  });

  it("normalizes pasted direct credentials consistently in the SDK and Gateway", async () => {
    const configured = env({ ANTHROPIC_API_KEY: '  "fixture"\n', OPENAI_API_KEY: "Bearer sk-example " });
    for (const provider of ["anthropic", "openai"] as const) {
      const direct = await selectDeepRoute(configured, { force: provider });
      const gateway = gatewayModel({ ...configured, AI_GATEWAY_ACCOUNT_ID: "account", AI_GATEWAY_ID: "gateway" }, provider);
      for (const route of [direct, gateway]) {
        expect(modelIdentity(route?.model).config).toMatchObject({ apiKey: provider === "anthropic" ? "fixture" : "sk-example" });
      }
    }
    expect(getModelCatalog(env({ ANTHROPIC_API_KEY: "invalid\nsecret" })).profiles.find(p => p.id === "anthropic")?.configured).toBe(false);
  });

  it("fails visibly when no other supported provider is configured", async () => {
    mocks.generate.mockRejectedValue(new Error("primary failed"));
    await expect(generateResearchText(env({ OPENAI_API_KEY: "test", ...{ MINIMAX_API_KEY: "old" } }), { prompt: "test", agentClass: "Test" })).rejects.toThrow("primary failed");
    expect(mocks.generate).toHaveBeenCalledTimes(1);
  });

  it("reports the actual fallback provider and model when a Claude fallback succeeds", async () => {
    mocks.generate.mockRejectedValueOnce(new Error("primary failed")).mockResolvedValueOnce({ text: "fallback", usage: {} });
    expect(await generateResearchText(env({ OPENAI_API_KEY: "test", ANTHROPIC_API_KEY: "test", ANTHROPIC_MODEL: "claude-custom", DEEP_PROVIDER: "openai" }), { prompt: "test", agentClass: "Test" })).toMatchObject({ provider: "anthropic", model: "claude-custom", routing: { reason: "provider-failure", fallbackFrom: "openai" } });
    expect(mocks.generate).toHaveBeenCalledTimes(2);
  });
});

describe("gateway model identity", () => {
  it("passes an explicit model to the SDK as well as route metadata", () => {
    const route = gatewayModel(env({ OPENAI_API_KEY: "test", AI_GATEWAY_ACCOUNT_ID: "test-account", AI_GATEWAY_ID: "test-gateway" }), "openai", "custom-openai");
    expect(route?.modelId).toBe("custom-openai");
    expect(modelIdentity(route?.model)).toMatchObject({ provider: "openai.responses", modelId: "custom-openai", config: { baseURL: "https://gateway.ai.cloudflare.com/v1/test-account/test-gateway/openai" } });
  });

  it("keeps Google and Anthropic native endpoints while honoring configured models", () => {
    const configured = env({ GOOGLE_API_KEY: "test", ANTHROPIC_API_KEY: "test", AI_GATEWAY_ACCOUNT_ID: "account", AI_GATEWAY_ID: "gateway" });
    const google = gatewayModel(configured, "google-ai-studio", "custom-gemini");
    expect(google).toMatchObject({ provider: "google-ai-studio", modelId: "custom-gemini" });
    expect(modelIdentity(google?.model)).toMatchObject({ provider: "google", modelId: "custom-gemini", config: { baseURL: "https://gateway.ai.cloudflare.com/v1/account/gateway/google-ai-studio/v1beta" } });
    const anthropic = gatewayModel(configured, "anthropic");
    expect(modelIdentity(anthropic?.model).config.baseURL).toBe("https://gateway.ai.cloudflare.com/v1/account/gateway/anthropic/v1");
    expect(gatewayModel(configured, "google-vertex-ai")?.provider).toBe("google-ai-studio");
  });
});

describe("shared Pi and Pi Roam routing", () => {
  const route = {
    baseUrl: "https://gateway.example/v1", api: "openai-completions",
    apiKey: "$RHIZO_PI_API_KEY", models: [{ id: "vendor/model" }, { id: "judge" }],
  };
  const settings = (change = {}) => env({
    RHIZO_PI_MODELS: JSON.stringify({ providers: { rhizo: { ...route, ...change } } }),
    RHIZO_PI_API_KEY: "private-test-token",
    OPENAI_API_KEY: "old", ANTHROPIC_API_KEY: "old", DEEP_PROVIDER: "openai",
  });
  it("uses the same model for async, interactive, pinned and critique requests without exposing the endpoint", async () => {
    const e = settings();
    const catalog = getModelCatalog(e);
    expect(catalog.interactiveDeep.provider).toBe("pi");
    expect(catalog.profiles.filter(p => p.provider !== "workers-ai").map(p => p.id)).toEqual(["pi"]);
    expect(JSON.stringify(catalog)).not.toMatch(/private-test-token|gateway.example/);
    expect(modelIdentity(selectModel(e, "deep"))).toMatchObject({ provider: "compatible", modelId: "vendor/model" });
    expect(await selectModelProfile(e, "pi")).toMatchObject({ provider: "pi", modelId: "vendor/model" });
    mocks.generate.mockResolvedValueOnce({ text: "OK" });
    expect(await exerciseDeepTier(e)).toMatchObject({ ok: true, provider: "pi", model: "vendor/model" });
    await expect(selectDeepRoute(e, { force: "anthropic" })).rejects.toThrow(/not configured/);
    await expect(selectDeepRoute(e, { modelOverride: "gpt-test" })).rejects.toThrow(/not configured/);
    await expect(generateForProvider(e, "openai", { agentClass: "Test", prompt: "fixture" })).rejects.toThrow(/disabled/);
  });

  it("never retries a failed Pi call directly with old keys", async () => {
    mocks.generate.mockRejectedValueOnce(new Error("down"));
    await expect(generateResearchText(settings(), { prompt: "x", agentClass: "Test" })).rejects.toThrow("down");
    expect(mocks.generate).toHaveBeenCalledTimes(1);
  });

  it.each([{ apiKey: "!unsafe" }, { apiKey: "inline" }, { headers: {} },
    { baseUrl: "http://gateway.example" }, { baseUrl: "https://gateway.example/?private=1" },
    { models: [] }, { models: [{ id: "x|y" }] }])("fails closed on malformed config %j", async change => {
    await expect(selectDeepRoute(settings(change))).rejects.toThrow(/Pi profile/);
    expect(mocks.generate).not.toHaveBeenCalled();
  });
});
