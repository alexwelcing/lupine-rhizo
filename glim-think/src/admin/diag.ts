/** Admin probes share production routing and never return credentials. */
import type { Env } from "../types";
import { getNamedAgentStub } from "../agents/named-stub";
import { generateResearchText } from "../agents/models";
import { getModelCatalog, critiqueProvider } from "../agents/modelProfiles";

export async function runDiag(env: Env) {
  const catalog = getModelCatalog(env);
  return { catalog, probe: await exerciseDeepTier(env) };
}

export async function exerciseDeepTier(env: Env) {
  const start = Date.now();
  const forceProvider = critiqueProvider(env);
  if (!forceProvider) return { ok: false, error: "Claude or OpenAI credentials required" };
  try {
    const { provider, model, routing } = await generateResearchText(env, {
      forceProvider, prompt: "Reply only with OK.", agentClass: "models.health-check", maxOutputTokens: 256,
    });
    return { ok: true, provider, model, routing, latency_ms: Date.now() - start };
  } catch {
    return { ok: false, error: "Deep model generation failed", latency_ms: Date.now() - start };
  }
}

export async function probeDOKV(env: Env) {
  const stub = await getNamedAgentStub(env.THEORIST_AGENT, "diag-kv");
  return (stub as unknown as { kvProbe(): Promise<unknown> }).kvProbe();
}

export async function probeDOSynthesize(env: Env) {
  const stub = await getNamedAgentStub(env.THEORIST_AGENT, "diag-synthesis");
  const result = await (stub as unknown as {
    synthesize(opts: { prompt: string; maxOutputTokens: number }): Promise<{
      provider?: string; modelId?: string; usage?: unknown; text: string;
    }>;
  }).synthesize({ prompt: "Define participation ratio in one sentence.", maxOutputTokens: 512 });
  return { ok: Boolean(result.text.trim()), provider: result.provider, model: result.modelId,
    do_returned_usage: result.usage, text_preview: result.text.slice(0, 200) };
}
