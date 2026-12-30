/** Admin probes never return credentials. */
import { createOpenAI } from "@ai-sdk/openai";
import { generateText } from "ai";
import { providerKey } from "../agents/providerKey";
import { critiqueRefusal, providerRefusal } from "../agents/providerRefusal";
import type { Env } from "../types";
import { getNamedAgentStub } from "../agents/named-stub";
import { generateResearchText } from "../agents/models";
import { getModelCatalog, critiqueProviders, resolveModelId } from "../agents/modelProfiles";

export async function runDiag(env: Env) {
  const catalog = getModelCatalog(env);
  return { catalog, probe: await exerciseDeepTier(env) };
}

export async function exerciseDeepTier(env: Env) {
  const start = Date.now();
  const providers = critiqueProviders(env);
  if (!providers.length) return { ok: false, error: "A critique model and service credential are required" };
  const failures: { provider: string; status?: number; reason: string }[] = [];
  for (const forceProvider of providers) {
    try {
      const { text, provider, model, routing } = await generateResearchText(env, {
        forceProvider, prompt: "Reply only with OK.", agentClass: "models.health-check", maxOutputTokens: 256,
      });
      if (/^ok[.!]?$/i.test(text.trim())) {
        return { ok: true, provider, model, routing, failures, latency_ms: Date.now() - start };
      }
      failures.push({ provider: forceProvider, reason: "unexpected_reply" });
    } catch (error) {
      const e = error as { statusCode?: unknown; message?: unknown } | null;
      const status = typeof e?.statusCode === "number" ? e.statusCode : undefined;
      // Only return fixed categories. Messages can contain credentials or private input.
      const msg = typeof e?.message === "string" ? e.message : "";
      const reason = providerRefusal(error) ?? (status === 404 ? "model_unavailable"
        : status === 429 ? "rate_limit"
        : /empty|no output/i.test(msg) ? "empty_output" : "generation");
      failures.push({ provider: forceProvider, status, reason });
    }
  }
  return { ok: false, error: "Deep model generation failed", failures, latency_ms: Date.now() - start };
}

export async function probeDOKV(env: Env) {
  const stub = await getNamedAgentStub(env.THEORIST_AGENT, "diag-kv");
  return (stub as unknown as { kvProbe(): Promise<unknown> }).kvProbe();
}

export async function probeDOSynthesize(env: Env) {
  const stub = await getNamedAgentStub(env.THEORIST_AGENT, "diag-synthesis");
  const result = await (stub as unknown as {
    synthesize(opts: { prompt: string; maxOutputTokens: number; diagnostic: true }): Promise<{
      provider?: string; modelId?: string; usage?: unknown; text: string;
    }>;
  }).synthesize({ prompt: "Define participation ratio in one sentence.", maxOutputTokens: 512, diagnostic: true });
  return { ok: Boolean(result.text.trim()), provider: result.provider, model: result.modelId,
    do_returned_usage: result.usage, text_preview: result.text.slice(0, 200) };
}

/** Fixed credential check independent of the active text route. No user data,
 * gateway cache, provider fallback or evaluation samples. */
export async function checkOpenAI(env: Env) {
  const apiKey = providerKey(env.OPENAI_API_KEY);
  if (!apiKey) return { ok: false, reason: "missing_or_invalid_key" };
  try {
    const client = createOpenAI({
      apiKey, baseURL: "https://api.openai.com/v1",
      fetch: (url, init) => fetch(url, { ...init, redirect: "manual" }),
    });
    const result = await generateText({
      model: client.responses(resolveModelId(env, "openai")),
      prompt: "Reply only with OK.", maxOutputTokens: 128, maxRetries: 0,
      abortSignal: AbortSignal.timeout(20_000), providerOptions: { openai: { store: false } },
    });
    const ok = /^ok[.!]?$/i.test(result.text.trim());
    return { ok, reason: ok ? "answered" : "unexpected_reply" };
  } catch (error) {
    const { statusCode, name } = (error ?? {}) as { statusCode?: number; name?: string };
    const reason = critiqueRefusal(error) ?? (statusCode === 404 ? "model_unavailable"
      : /Abort|Timeout/.test(name ?? "") ? "timeout" : "request_failed");
    return { ok: false, reason, status: statusCode };
  }
}
