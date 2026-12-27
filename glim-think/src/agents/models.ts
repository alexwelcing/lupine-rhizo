import { providerKey } from "./providerKey";
/**
 * Tiered model selection for GLIM agents.
 *
 * - `fast` uses WORKERS_AI_MODEL, with Scout as its compatibility default.
 * - `deep` honors a configured DEEP_PROVIDER preference, otherwise consulting
 *   the quality scorecard and then balancing available providers.
 * - The workspace can explicitly choose generation profiles from the shared
 *   modelProfiles catalog. Clef is a decision model, never a chat generator.
 *
 * Provider model overrides remain deployment settings. Explicit experiment
 * pins preserve the existing A/B behavior. Credential or binding presence is
 * configuration evidence only; account access has not been verified here.
 *
 * Automatic deep selection falls back to the configured fast tier when no
 * eligible deep provider remains. Automatic research generation prefers
 * Claude and OpenAI. Experiments and explicit workspace choices stay pinned.
 * Usage counters are best-effort, keyed by month and actual provider.
 */
import { boundChat, modelSettings } from "./piBinding";
import { piMode, piProfile, requirePi } from "../../evals/piProfile";
import { createWorkersAI } from "workers-ai-provider";
import { createOpenAICompatible } from "@ai-sdk/openai-compatible";
import { createOpenAI } from "@ai-sdk/openai";
import { createAnthropic } from "@ai-sdk/anthropic";
import { createGoogleGenerativeAI } from "@ai-sdk/google";
import { generateText, wrapLanguageModel, type LanguageModel, type LanguageModelMiddleware } from "ai";
import type { Env } from "../types";
import { getModelQualityTrend } from "../evals/store";
import { openaiViaGateway, anthropicViaGateway, googleViaGateway } from "./gateway";
import {
  MODEL_DEFAULTS, DEEP_PROVIDERS, WORKERS_DEEP_PROFILE,
  configuredProvider, resolveModelId, preferredDeepProvider, getInteractiveDeepSelection,
  getModelCatalog, type DeepProviderId,
} from "./modelProfiles";

export type ReasoningTier = "fast" | "deep";

export const FAST_MODEL = MODEL_DEFAULTS["workers-ai"];

function monthKey(): string {
  return new Date().toISOString().slice(0, 7);
}

async function recordSpend(
  env: Env,
  provider: DeepProvider,
  tokens: number,
): Promise<void> {
  try {
    const key = `budget:${monthKey()}:${provider}`;
    const raw = await env.CONFIG.get(key);
    const stats = raw
      ? (JSON.parse(raw) as { tokens: number; calls: number })
      : { tokens: 0, calls: 0 };
    stats.tokens += tokens;
    stats.calls += 1;
    await env.CONFIG.put(
      key,
      JSON.stringify({ ...stats, last_at: new Date().toISOString() }),
    );
  } catch (e) {
    console.warn("recordSpend failed:", e);
  }
}

export function fastModel(env: Env) {
  return workersModel(env, resolveModelId(env, "workers-ai"));
}

function workersModel(env: Env, modelId: string) {
  return createWorkersAI({ binding: env.AI })(modelId, modelSettings(modelId));
}

function emptyModelOutputError(provider: string, model: string, finishReason: unknown, usage: unknown): Error {
  const finish = typeof finishReason === "string" ? finishReason : "unknown";
  return new Error(`empty model output from ${provider}/${model}; finish=${finish}; tokens=${extractUsageTokens(usage)}`);
}

function coordinationOutputBudget(provider: DeepProvider | "workers-ai", requested?: number): number {
  const cleanRequested =
    typeof requested === "number" && Number.isFinite(requested) && requested > 0
      ? Math.trunc(requested)
      : undefined;
  const floors: Record<DeepProvider | "workers-ai", number> = {
    "workers-ai": 256,
    zai: 2048,
    openai: 512,
    anthropic: 512,
    google: 512,
    pi: 512,
  };
  const defaults: Record<DeepProvider | "workers-ai", number> = {
    "workers-ai": 768,
    zai: 2048,
    openai: 2048,
    anthropic: 2048,
    google: 2048,
    pi: 2048,
  };
  return Math.max(cleanRequested ?? defaults[provider], floors[provider]);
}

/** Both SDK-level and v3 adapter usage are supported. Reasoning is included
 * in output tokens, so it must not be counted a second time. */
export function extractUsageTokens(usage: unknown): number {
  if (!usage || typeof usage !== "object") return 0;
  const u = usage as Record<string, unknown>;
  const count = (v: unknown) => typeof v === "number" && Number.isFinite(v) && v > 0 ? v : 0;
  const total = (v: unknown) => count(v) || count((v as { total?: unknown } | null)?.total);
  const raw = u.raw as Record<string, unknown> | undefined;
  return count(u.totalTokens) || total(u.inputTokens) + total(u.outputTokens)
    || count(raw?.total_tokens) || count(raw?.prompt_tokens) + count(raw?.completion_tokens);
}

function spendMiddleware(env: Env, provider: DeepProvider): LanguageModelMiddleware {
  return {
    specificationVersion: "v3",
    wrapGenerate: async ({ doGenerate }) => {
      const result = await doGenerate();
      const tokens = extractUsageTokens(result.usage);
      if (tokens > 0) {
        await recordSpend(env, provider, tokens);
      }
      return result;
    },
    wrapStream: async ({ doStream }) => {
      const { stream, ...rest } = await doStream();
      let lastFinishUsage: unknown = null;
      const wrappedStream = stream.pipeThrough(
        new TransformStream({
          transform(chunk, controller) {
            if (chunk.type === "finish") {
              lastFinishUsage = chunk.usage;
            }
            controller.enqueue(chunk);
          },
          async flush() {
            const tokens = extractUsageTokens(lastFinishUsage);
            if (tokens > 0) {
              await recordSpend(env, provider, tokens);
            }
          },
        }),
      );
      return { stream: wrappedStream, ...rest };
    },
  };
}

/**
 * Synchronous selector. Use when the caller can't await
 * (e.g. inside @cloudflare/think `getModel()`).
 *
 * Async beforeTurn hooks enforce the eval decision for actual turns.
 * The synchronous path honors configured credentials and DEEP_PROVIDER.
 */
export function selectModel(env: Env, tier: ReasoningTier) {
  if (tier !== "deep") return fastModel(env);
  const selected = getInteractiveDeepSelection(env);
  return selected.provider === "workers-ai"
    ? workersModel(env, selected.modelId)
    : buildDeepRoute(env, selected.provider).model;
}

/**
 * Async selector with scorecard steering. Prefer this when the caller
 * is in async code (cron handlers, queue consumers) — it falls back
 * to fast tier if no deep provider is configured.
 */
export async function selectModelChecked(
  env: Env,
  tier: ReasoningTier,
): Promise<ReturnType<typeof selectModel>> {
  return tier === "deep" ? (await selectDeepRoute(env)).model : fastModel(env);
}

// ---------------------------------------------------------------------------
// Canonical deep-tier model layer (replaces the deleted src/gateway/ stack).
//
// One path for every research LLM call: AI-SDK-native, so each call emits an
// `ai.generateText` span the OpenInference projector + eval scorecard can see
// and steer. The legacy hand-rolled gateway (ModelRouter/providers) was 0/300
// spans in Phoenix — unobservable and unsteerable. This is its replacement.
//
// Current model identities live in modelProfiles.ts. Configuration indicates
// credential/binding presence; account entitlement requires separate validation.
// ---------------------------------------------------------------------------

export type DeepProvider = DeepProviderId;

/** A resolved deep route: the AI-SDK model plus its identity for spans/scorecard. */
export interface DeepRoute {
  model: LanguageModel;
  provider: DeepProvider | "workers-ai";
  modelId: string;
  /** Safe routing explanation; never includes provider error bodies or secrets. */
  reason: string;
}

// Minimum scorecard sample size before a measured pass-rate is allowed to
// steer routing (mirrors the conservative gate in evals/store.ts).
const MODEL_SCORE_MIN_N = 8;

// Round-robin counter for the un-scored provider pool (the "get better
// at the science" intent: spread deep load until the scorecard has signal).
// Durable via KV (env.CONFIG `rr:deep`) so break-in survives Worker isolate
// restarts — otherwise an unsampled provider can be starved indefinitely.
// The in-memory value is a best-effort fallback when KV is unavailable.
let rrCounter = 0;

async function nextRoundRobin(env: Env, mod: number): Promise<number> {
  if (mod <= 0) return 0;
  try {
    const raw = await env.CONFIG.get("rr:deep");
    const cur = raw ? parseInt(raw, 10) || 0 : 0;
    const next = (cur + 1) % 1_000_000;
    await env.CONFIG.put("rr:deep", String(next));
    return cur % mod;
  } catch {
    return rrCounter++ % mod;
  }
}

function zaiModel(env: Env) {
  return createOpenAICompatible({
    baseURL: env.ZAI_BASE_URL?.trim() || "https://api.z.ai/api/coding/paas/v4",
    apiKey: env.ZAI_API_KEY!,
    name: "zai",
  }).chatModel(resolveModelId(env, "zai"));
}

function googleModel(env: Env) {
  // Prefer AI Gateway when configured
  const gateway = googleViaGateway(env);
  if (gateway) return gateway;
  return createGoogleGenerativeAI({ apiKey: env.GOOGLE_API_KEY! })
    .languageModel(resolveModelId(env, "google"));
}

/** Deep providers whose credentials are present, in safe-default order. */
export function availableDeepProviders(env: Env): DeepProvider[] {
  return DEEP_PROVIDERS.filter((p) => configuredProvider(env, p));
}

function buildDeepRoute(env: Env, provider: DeepProvider, modelOverride?: string, reason = "configured-provider"): DeepRoute {
  const modelId = modelOverride ?? resolveModelId(env, provider);
  let model: LanguageModel;
  if (piMode(env) && provider !== "pi") throw new Error("Direct deep providers disabled in Pi mode");
  switch (provider) {
    case "pi": {
      if (env.RHIZO_PI_ORIGIN !== undefined) {
        const profile = piProfile(env);
        if (!profile || modelId !== profile.primary || !env.AI) throw new Error("Managed Pi unavailable");
        // Same compatible protocol as Pi and Roam. The binding is the authority.
        // No loopback request, service token or ambient provider credential.
        model = createOpenAICompatible({
          name: "pi", baseURL: profile.baseURL,
          fetch: async (url, init) => {
            if (String(url) !== profile.baseURL + "/chat/completions" || typeof init?.body !== "string")
              throw new Error("Unexpected Pi operation");
            const body = JSON.parse(init.body);
            if (body.model !== profile.primary) throw new Error("Unexpected Pi model");
            return boundChat(env, body, "worker", init.signal ?? undefined);
          },
        }).chatModel(modelId);
        break;
      }
      const { apiKey, baseURL, primary } = requirePi(env);
      if (modelId !== primary) throw new Error("Model outside the Pi profile");
      model = createOpenAICompatible({
        name: "pi", apiKey, baseURL,
        // Workers supports "manual" and "follow". Never forward the service
        // token or research body to a redirect target.
        fetch: async (url, init) => {
          const response = await fetch(url, { ...init, redirect: "manual" });
          if (response.status >= 300 && response.status < 400) throw new Error("Pi redirect refused");
          return response;
        },
      }).chatModel(modelId);
      break;
    }
    case "zai": model = zaiModel(env); break;
    case "google": model = googleModel(env); break;
    case "openai":
      model = openaiViaGateway(env, modelId)
        ?? createOpenAI({ apiKey: providerKey(env.OPENAI_API_KEY) }).responses(modelId);
      break;
    case "anthropic":
      model = anthropicViaGateway(env, modelId)
        ?? createAnthropic({ apiKey: providerKey(env.ANTHROPIC_API_KEY) }).languageModel(modelId);
      break;
  }
  if (typeof model !== "string" && model.specificationVersion === "v3") {
    model = wrapLanguageModel({ model, middleware: spendMiddleware(env, provider) });
  }
  return { model, provider, modelId, reason };
}

function fastRoute(env: Env, reason: string): DeepRoute {
  return { model: fastModel(env), provider: "workers-ai", modelId: resolveModelId(env, "workers-ai"), reason };
}

/** Explicit workspace choice: reject unavailable/decision profiles rather than
 * silently substituting a different model. No model calls or metadata probes. */
export async function selectModelProfile(env: Env, profileId: string): Promise<DeepRoute> {
  const profile = getModelCatalog(env).profiles.find((p) => p.id === profileId);
  if (!profile) throw new Error("Unknown model profile.");
  if (profile.role === "decision") throw new Error("Decision profiles cannot generate chat replies.");
  if (!profile.configured) throw new Error("This model provider is not configured.");
  return profile.provider === "workers-ai"
    ? { model: workersModel(env, profile.modelId), provider: "workers-ai", modelId: profile.modelId, reason: "selected-profile" }
    : buildDeepRoute(env, profile.provider, undefined, "selected-profile");
}

/**
 * Eval-aware deep-tier selection. Consults the latest ModelScorecard
 * (written hourly by the eval harness) and routes to the highest-scoring
 * well-sampled provider. Balance configured Claude/OpenAI models when
 * unscored. Explicit deployment preferences and experiment pins take priority.
 */
export async function selectDeepRoute(
  env: Env,
  opts?: { force?: DeepProvider; modelOverride?: string },
): Promise<DeepRoute> {
  const selected = await selectDeepIdentity(env, opts);
  return selected.provider === "workers-ai"
    ? { ...selected, model: workersModel(env, selected.modelId) }
    : buildDeepRoute(env, selected.provider, selected.modelId, selected.reason);
}

async function selectDeepIdentity(env: Env, opts?: { force?: DeepProvider; modelOverride?: string }) {
  const candidates = availableDeepProviders(env);
  const modelOverride = opts?.modelOverride?.trim();
  const identity = (provider: DeepProvider | "workers-ai", reason: string, modelId?: string) => ({
    provider, modelId: modelId ?? resolveModelId(env, provider), reason,
  });
  if (modelOverride) {
    const inferred = modelOverride.startsWith("claude-") ? "anthropic"
      : modelOverride.startsWith("gpt-") ? "openai" : undefined;
    if (!inferred || (opts?.force && inferred !== opts.force)) {
      throw new Error("Expected a matching Claude or GPT model id");
    }
    if (!candidates.includes(inferred)) throw new Error("Experiment provider is not configured");
    return identity(inferred, "experiment-model-override", modelOverride);
  }
  if (opts?.force) {
    if (!candidates.includes(opts.force)) throw new Error("Experiment provider is not configured");
    return identity(opts.force, "experiment-provider-override");
  }

  const preferred = preferredDeepProvider(env);
  if (preferred === "workers-ai") {
    return identity("workers-ai", "preferred-provider", env.WORKERS_AI_DEEP_MODEL?.trim() || WORKERS_DEEP_PROFILE);
  }
  if (piMode(env) && !preferred) throw new Error("Pi profile or service credential unavailable");
  const missingPreference = Boolean(env.DEEP_PROVIDER?.trim()) && !preferred;
  if (candidates.length === 0) {
    return identity("workers-ai", missingPreference ? "preferred-provider-unavailable" : "no-deep-provider-configured");
  }
  if (preferred) return identity(preferred, "preferred-provider");
  const primary = candidates.filter(p => p === "anthropic" || p === "openai");
  const pool: DeepProvider[] = primary.length ? primary : candidates;
  const fallbackReason = missingPreference ? "preferred-provider-unavailable" : null;
  const trend = await getModelQualityTrend(env);
  const scored = pool.map((p) => ({ p, s: trend[resolveModelId(env, p)] ?? trend[p] }))
    .filter((x): x is { p: DeepProvider; s: { score: number; n: number } } => !!x.s && x.s.n >= MODEL_SCORE_MIN_N)
    .sort((a, b) => b.s.score - a.s.score);
  if (scored.length > 0) return identity(scored[0].p, fallbackReason ?? "quality-scorecard");
  const index = pool.length === 1 ? 0 : await nextRoundRobin(env, pool.length);
  return identity(pool[index], fallbackReason ?? "round-robin");
}

export interface ResearchTextOpts {
  prompt: string;
  system?: string;
  /** OpenInference functionId — the model×agent scorecard buckets on this. */
  agentClass: string;
  /** Set only by first-party callers. Experiment and coordination labels come from requests. */
  productionSample?: true;
  tier?: ReasoningTier;
  maxOutputTokens?: number;
  temperature?: number;
  /** Controlled A/B: pin the deep-tier provider (bypasses scorecard). */
  forceProvider?: DeepProvider;
  /** Pin a Claude or GPT model for a controlled comparison. */
  modelOverride?: string;
  /** Opt into multi-model coordination (Omnigents) instead of single-model
   * selection. When set, the call fans out across the provider pool and
   * reconciles per the resolved strategy (see src/agents/coordinator.ts).
   * Costs more tokens; reserve for high-stakes reasoning. */
  coordination?: {
    intent?: "trivial" | "reasoning" | "expert" | "classified" | "unknown";
    priority?: "low" | "normal" | "high";
    strategy?: "race" | "fan_out_merge" | "ensemble_of_experts" | "waterfall" | "specialist";
    confidenceThreshold?: number;
  };
}

/**
 * The single entry point for research narrative / hypothesis text. Replaces
 * `new ModelRouter(env).complete(...)`. Returns `{ text, provider, model }`
 * so existing call sites swap with no shape change, and every call lands as
 * an `ai.generateText` span attributed to `agentClass` (functionId) — which
 * is exactly what the OpenInference projector and eval scorecard consume.
 */
export async function generateResearchText(
  env: Env,
  opts: ResearchTextOpts,
): Promise<{ text: string; provider: string; model: string; routing?: { reason: string; fallbackFrom?: string } }> {
  const tier = opts.tier ?? "deep";

  // Opt-in multi-model coordination (Omnigents). Loaded lazily via dynamic
  // import to avoid a static models↔coordinator cycle. When requested, the
  // call fans out across the provider pool and reconciles per the resolved
  // strategy, then returns in the same {text, provider, model} shape so call
  // sites need no change. The coordination trace is persisted by coordinate().
  if (opts.coordination) {
    const { coordinate } = await import("./coordinator");
    const result = await coordinate(env, {
      prompt: opts.prompt,
      system: opts.system,
      agentClass: opts.agentClass,
      maxOutputTokens: opts.maxOutputTokens,
      temperature: opts.temperature,
      intent: opts.coordination.intent,
      priority: opts.coordination.priority,
      strategy: opts.coordination.strategy,
      confidenceThreshold: opts.coordination.confidenceThreshold,
    });
    return { text: result.text, provider: result.provider, model: result.model, routing: { reason: "coordination" } };
  }

  const route: DeepRoute =
    tier === "deep"
      ? await selectDeepRoute(env, { force: opts.forceProvider, modelOverride: opts.modelOverride })
      : fastRoute(env, "fast-tier");

  async function generate(route: DeepRoute) {
    const result = await generateText({
      model: route.model,
      system: opts.system,
      prompt: opts.prompt,
      maxOutputTokens: opts.maxOutputTokens ?? 2048,
      ...(opts.agentClass === "models.health-check"
        ? { maxRetries: 0, abortSignal: AbortSignal.timeout(20_000) } : {}),
      // Reasoning models may reject sampling settings; omit for OpenAI.
      ...(route.provider === "openai" || opts.temperature === undefined
        ? {}
        : { temperature: opts.temperature }),
      experimental_telemetry: {
        isEnabled: true, functionId: opts.agentClass,
        metadata: { productionSample: opts.productionSample === true },
      },
    });
    const text = (result.text ?? "").trim();
    if (!text) {
      throw emptyModelOutputError(route.provider, route.modelId, result.finishReason, result.usage);
    }
    return {
      text,
      provider: route.provider,
      model: route.modelId,
      routing: { reason: route.reason },
    };
  }
  try {
    return await generate(route);
  } catch (error) {
    if (piMode(env) || tier !== "deep" || opts.forceProvider || opts.modelOverride) throw error;
    const fallback = availableDeepProviders(env).find(p =>
      p !== route.provider && (p === "anthropic" || p === "openai"));
    if (!fallback) throw error;
    const result = await generate(buildDeepRoute(env, fallback));
    return { ...result, routing: { reason: "provider-failure", fallbackFrom: route.provider } };
  }
}

// ---------------------------------------------------------------------------
// Per-provider primitive for the Omnigents coordinator
// (src/agents/coordinator.ts).
//
// Pins a SINGLE provider, calls it through the AI SDK with telemetry + spend
// recording, and returns the raw result WITHOUT generateResearchText's
// automatic fallback. The coordinator needs clean per-provider outcomes
// (succeeded / failed / timed_out) to score coordination effectiveness — a
// masked failure would corrupt that signal.
// ---------------------------------------------------------------------------

export interface ProviderCallOpts {
  prompt: string;
  system?: string;
  /** OpenInference functionId — the model×agent scorecard buckets on this. */
  agentClass: string;
  maxOutputTokens?: number;
  temperature?: number;
  /** Hard wall-clock budget per provider call (ms). */
  timeoutMs?: number;
}

export interface ProviderCallResult {
  text: string;
  provider: DeepProvider | "workers-ai";
  model: string;
  tokens: number;
  latencyMs: number;
  finishReason?: string;
}

/** The credentialed deep providers plus the always-on Workers AI fast tier. */
export function coordinatorPool(env: Env): Array<DeepProvider | "workers-ai"> {
  const pool: Array<DeepProvider | "workers-ai"> = ["workers-ai"];
  for (const p of availableDeepProviders(env)) {
    if (!pool.includes(p)) pool.push(p);
  }
  return pool;
}

/**
 * Call exactly one provider through the AI SDK. Used by the Omnigents
 * coordinator to fan out across the pool and reconcile. Throws on failure
 * (coordinator records the outcome); never silently falls back to another
 * provider.
 */
export async function generateForProvider(
  env: Env,
  provider: DeepProvider | "workers-ai",
  opts: ProviderCallOpts,
): Promise<ProviderCallResult> {
  const start = Date.now();
  const route: DeepRoute =
    provider === "workers-ai"
      ? fastRoute(env, "explicit-provider")
      : buildDeepRoute(env, provider);
  const result = await generateText({
    model: route.model,
    system: opts.system,
    prompt: opts.prompt,
    maxOutputTokens: coordinationOutputBudget(route.provider, opts.maxOutputTokens),
    ...(route.provider === "openai" || opts.temperature === undefined
      ? {}
      : { temperature: opts.temperature }),
    experimental_telemetry: { isEnabled: true, functionId: opts.agentClass },
    ...(opts.timeoutMs ? { abortSignal: AbortSignal.timeout(opts.timeoutMs) } : {}),
  });
  const tokens = extractUsageTokens(result.usage);
  return {
    text: (result.text ?? "").trim(),
    provider: route.provider,
    model: route.modelId,
    tokens,
    latencyMs: Date.now() - start,
    finishReason: result.finishReason,
  };
}

/** Resolve the single "strongest" provider for judge/critic roles. */
export function pickStrongProvider(env: Env): DeepProvider | "workers-ai" {
  const pool = availableDeepProviders(env);
  // Prefer the strength-first last decider (OpenAI), then Anthropic, then GLM, then Google.
  if (pool.includes("pi")) return "pi";
  if (pool.includes("openai")) return "openai";
  if (pool.includes("anthropic")) return "anthropic";
  if (pool.includes("zai")) return "zai";
  if (pool.includes("google")) return "google";
  return "workers-ai";
}

/**
 * The scorecard-aware routing DECISION without the (eager) model construction
 * that selectDeepRoute performs. Used by the coordinator's specialist strategy
 * so it can pick a provider identity and then call it through the injected
 * callProvider (which builds the model once) instead of building it twice.
 * Shares the same decision implementation as selectDeepRoute.
 */
export async function selectDeepProviderId(
  env: Env,
  opts?: { force?: DeepProvider; modelOverride?: string },
): Promise<DeepProvider | "workers-ai"> {
  return (await selectDeepIdentity(env, opts)).provider;
}
