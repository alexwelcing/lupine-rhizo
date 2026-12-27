import { providerKey } from "./providerKey";
/**
 * Cloudflare AI Gateway integration for glim-think.
 *
 * Provides unified routing, caching, retries, and cost tracking for
 * OpenAI, Anthropic, and Google model calls through Cloudflare AI Gateway.
 *
 * URL format:
 *   https://gateway.ai.cloudflare.com/v1/{account_id}/{gateway_id}/{provider}
 *
 * Supported providers: openai, anthropic, google-ai-studio, workers-ai
 * The gateway exposes provider-native endpoints (e.g. /v1/chat/completions
 * for OpenAI, /v1/messages for Anthropic).
 */
import { createOpenAICompatible } from "@ai-sdk/openai-compatible";
import { createOpenAI } from "@ai-sdk/openai";
import { createAnthropic } from "@ai-sdk/anthropic";
import { createGoogleGenerativeAI } from "@ai-sdk/google";
import type { LanguageModel } from "ai";
import type { Env } from "../types";
import { resolveModelId } from "./modelProfiles";

const GATEWAY_BASE = "https://gateway.ai.cloudflare.com/v1";

export type GatewayProvider = "openai" | "anthropic" | "google-ai-studio" | "google-vertex-ai" | "workers-ai";

function gatewayBaseURL(env: Env, provider: GatewayProvider): string | undefined {
  const accountId = env.AI_GATEWAY_ACCOUNT_ID?.trim();
  const gatewayId = env.AI_GATEWAY_ID?.trim();
  if (!accountId || !gatewayId) return undefined;
  // Retain the old resolver name as an alias; GOOGLE_API_KEY is an AI Studio
  // API key, not the service-account access token required by Vertex AI.
  const nativeProvider = provider === "google-vertex-ai" ? "google-ai-studio" : provider;
  return `${GATEWAY_BASE}/${accountId}/${gatewayId}/${nativeProvider}`;
}

export function gatewayEnabled(env: Env): boolean {
  return !!(env.AI_GATEWAY_ACCOUNT_ID?.trim() && env.AI_GATEWAY_ID?.trim());
}

/** Build headers for authenticated gateway (cf-aig-authorization). */
function gatewayHeaders(env: Env): Record<string, string> | undefined {
  const token = env.AI_GATEWAY_TOKEN?.trim();
  if (!token) return undefined;
  return { "cf-aig-authorization": `Bearer ${token}` };
}

// ---------------------------------------------------------------------------
// Provider-specific gateway wrappers
// ---------------------------------------------------------------------------

/** OpenAI via AI Gateway. */
export function openaiViaGateway(env: Env, modelId?: string): LanguageModel | undefined {
  const baseURL = gatewayBaseURL(env, "openai");
  if (!baseURL || !providerKey(env.OPENAI_API_KEY)) return undefined;
  const headers = gatewayHeaders(env);
  return createOpenAI({
    apiKey: providerKey(env.OPENAI_API_KEY),
    baseURL,
    ...(headers ? { headers } : {}),
  }).responses(modelId || resolveModelId(env, "openai"));
}

/** Anthropic via AI Gateway. */
export function anthropicViaGateway(env: Env, modelId?: string): LanguageModel | undefined {
  const baseURL = gatewayBaseURL(env, "anthropic");
  if (!baseURL || !providerKey(env.ANTHROPIC_API_KEY)) return undefined;
  const headers = gatewayHeaders(env);
  return createAnthropic({
    apiKey: providerKey(env.ANTHROPIC_API_KEY),
    baseURL: `${baseURL}/v1`,
    ...(headers ? { headers } : {}),
  }).languageModel(modelId || resolveModelId(env, "anthropic"));
}

/** Google AI Studio via its native Gemini endpoint in AI Gateway. */
export function googleViaGateway(env: Env, modelId?: string): LanguageModel | undefined {
  const baseURL = gatewayBaseURL(env, "google-ai-studio");
  if (!baseURL || !env.GOOGLE_API_KEY) return undefined;
  const headers = gatewayHeaders(env);
  return createGoogleGenerativeAI({
    apiKey: env.GOOGLE_API_KEY,
    baseURL: `${baseURL}/v1beta`,
    ...(headers ? { headers } : {}),
  }).languageModel(modelId || resolveModelId(env, "google"));
}

/** Workers AI via AI Gateway (unified compat endpoint). */
export function workersAiViaGateway(env: Env, modelId?: string): LanguageModel | undefined {
  const baseURL = gatewayBaseURL(env, "workers-ai");
  if (!baseURL) return undefined;
  const headers = gatewayHeaders(env);
  return createOpenAICompatible({
    name: "workers-ai",
    apiKey: "", // Workers AI binding auth is handled by gateway
    baseURL,
    ...(headers ? { headers } : {}),
  }).chatModel(modelId || resolveModelId(env, "workers-ai"));
}

// ---------------------------------------------------------------------------
// Unified gateway model resolver
// ---------------------------------------------------------------------------

export interface GatewayRoute {
  model: LanguageModel;
  provider: GatewayProvider | "direct";
  modelId: string;
}

/**
 * Resolve a model through AI Gateway when credentials and gateway config
 * are present. Falls back to `undefined` so the caller can use the direct
 * provider path.
 */
export function gatewayModel(
  env: Env,
  provider: GatewayProvider,
  modelId?: string,
): GatewayRoute | undefined {
  if (!gatewayEnabled(env)) return undefined;

  switch (provider) {
    case "openai": {
      const m = openaiViaGateway(env, modelId);
      if (!m) return undefined;
      return { model: m, provider: "openai", modelId: modelId || resolveModelId(env, "openai") };
    }
    case "anthropic": {
      const m = anthropicViaGateway(env, modelId);
      if (!m) return undefined;
      return { model: m, provider: "anthropic", modelId: modelId || resolveModelId(env, "anthropic") };
    }
    case "google-ai-studio":
    case "google-vertex-ai": {
      const m = googleViaGateway(env, modelId);
      if (!m) return undefined;
      return { model: m, provider: "google-ai-studio", modelId: modelId || resolveModelId(env, "google") };
    }
    case "workers-ai": {
      const m = workersAiViaGateway(env, modelId);
      if (!m) return undefined;
      return { model: m, provider: "workers-ai", modelId: modelId || resolveModelId(env, "workers-ai") };
    }
    default:
      return undefined;
  }
}

// ---------------------------------------------------------------------------
// Diagnostics
// ---------------------------------------------------------------------------

export interface GatewayProbeResult {
  ok: boolean;
  provider: GatewayProvider;
  base_url: string;
  latency_ms: number;
  status?: number;
  error?: string;
}

/**
 * Probe a single provider through AI Gateway with a minimal request.
 * Uses the provider's native health/model-list endpoint where possible.
 */
export async function probeGatewayProvider(
  env: Env,
  provider: GatewayProvider,
): Promise<GatewayProbeResult> {
  const baseURL = gatewayBaseURL(env, provider);
  if (!baseURL) {
    return { ok: false, provider, base_url: "", latency_ms: 0, error: "AI Gateway not configured (missing AI_GATEWAY_ACCOUNT_ID or AI_GATEWAY_ID)" };
  }

  const start = Date.now();
  try {
    // Use the provider's models endpoint as a lightweight probe
    const google = provider === "google-ai-studio" || provider === "google-vertex-ai";
    const probeURL = `${baseURL}${google ? "/v1beta/models" : provider === "openai" ? "/models" : "/v1/models"}`;

    const headers: Record<string, string> = {
      "Content-Type": "application/json",
    };

    // Attach provider API key
    if (provider === "openai" && providerKey(env.OPENAI_API_KEY)) {
      headers["Authorization"] = `Bearer ${providerKey(env.OPENAI_API_KEY)}`;
    } else if (provider === "anthropic" && providerKey(env.ANTHROPIC_API_KEY)) {
      headers["x-api-key"] = providerKey(env.ANTHROPIC_API_KEY);
      headers["anthropic-version"] = "2023-06-01";
    } else if (google && env.GOOGLE_API_KEY) {
      headers["x-goog-api-key"] = env.GOOGLE_API_KEY;
    }

    const gatewayHeaders_ = gatewayHeaders(env);
    if (gatewayHeaders_) {
      Object.assign(headers, gatewayHeaders_);
    }

    const res = await fetch(probeURL, { method: "GET", headers });
    const latency = Date.now() - start;

    // 200 = models list available; 404 = routed correctly but no models endpoint
    // Both indicate the gateway is reachable and routing.
    if (res.ok || res.status === 404) {
      return {
        ok: true,
        provider,
        base_url: baseURL,
        latency_ms: latency,
        status: res.status,
      };
    }

    const text = await res.text().catch(() => "");
    return {
      ok: false,
      provider,
      base_url: baseURL,
      latency_ms: latency,
      status: res.status,
      error: `HTTP ${res.status}: ${text.slice(0, 500)}`,
    };
  } catch (e) {
    return {
      ok: false,
      provider,
      base_url: baseURL,
      latency_ms: Date.now() - start,
      error: e instanceof Error ? e.message : String(e),
    };
  }
}

/**
 * Probe all configured gateway providers and return a summary.
 */
export async function probeGateway(env: Env): Promise<{
  gateway_enabled: boolean;
  account_id?: string;
  gateway_id?: string;
  results: GatewayProbeResult[];
}> {
  const enabled = gatewayEnabled(env);
  const providers: GatewayProvider[] = ["openai", "anthropic", "google-ai-studio", "workers-ai"];
  const results = await Promise.all(
    providers.map((p) => probeGatewayProvider(env, p)),
  );
  return {
    gateway_enabled: enabled,
    account_id: env.AI_GATEWAY_ACCOUNT_ID?.trim(),
    gateway_id: env.AI_GATEWAY_ID?.trim(),
    results,
  };
}
