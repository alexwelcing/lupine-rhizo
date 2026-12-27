/** Admin probes share production routing and never return credentials. */
import type { Env } from "../types";
import { getNamedAgentStub } from "../agents/named-stub";
import { generateResearchText } from "../agents/models";
import { getModelCatalog, critiqueProviders } from "../agents/modelProfiles";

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
      const { provider, model, routing } = await generateResearchText(env, {
        forceProvider, prompt: "Reply only with OK.", agentClass: "models.health-check", maxOutputTokens: 256,
      });
      return { ok: true, provider, model, routing, failures, latency_ms: Date.now() - start };
    } catch (error) {
      const e = error as { statusCode?: unknown; message?: unknown } | null;
      const status = typeof e?.statusCode === "number" ? e.statusCode : undefined;
      // Only return fixed categories. Messages can contain credentials or private input.
      const msg = typeof e?.message === "string" ? e.message : "";
      const reason = /billing|quota|credit balance|balance is too low/i.test(msg) ? "billing"
        : status === 401 || status === 403 ? "access"
        : status === 404 ? "model_unavailable"
        : status === 429 ? "rate_limit"
        : /empty|no output/i.test(msg) ? "empty_output" : "generation";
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
    synthesize(opts: { prompt: string; maxOutputTokens: number }): Promise<{
      provider?: string; modelId?: string; usage?: unknown; text: string;
    }>;
  }).synthesize({ prompt: "Define participation ratio in one sentence.", maxOutputTokens: 512 });
  return { ok: Boolean(result.text.trim()), provider: result.provider, model: result.modelId,
    do_returned_usage: result.usage, text_preview: result.text.slice(0, 200) };
}
