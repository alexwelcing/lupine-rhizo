/**
 * GlimThinkAgent: base class for all glim-think agents.
 *
 * Extends @cloudflare/think's Think class to gain:
 * - Built-in agentic loop (plan → tool → observe → respond)
 * - Persistent SQLite-backed sessions with context blocks
 * - Workspace (virtual filesystem) with read/write/edit/list/find/grep/delete
 * - MCP integration (addMcpServer / removeMcpServer)
 * - Sub-agent RPC via this.subAgent() + child.chat()
 * - Tool approval, per-turn overrides, lifecycle hooks
 *
 * Each specialist agent overrides getTools() and getSystemPrompt()
 * to inject domain-specific capabilities.
 */

import { Think, Session } from "@cloudflare/think";
import type { TurnConfig } from "@cloudflare/think";
import { generateText, type LanguageModel, type ToolSet } from "ai";
import { trace, SpanStatusCode } from "@opentelemetry/api";
import type { Env } from "../types";
import { critiqueRefusal, type CritiqueRefusal } from "./providerRefusal";
import { critiqueProviders, type CritiqueProvider } from "./modelProfiles";
import { selectDeepRoute, fastModel } from "./models";
import { getPrompt } from "../registry/promptRegistry";
import { runHeuristics } from "../evals/heuristics";
import { insertEval, getAgentQualityTrend } from "../evals/store";
import { traceEnv } from "../telemetry/storage";
import {
  groundableFormalBasis,
  loadFacetState,
  loadFacetTheorems,
  summarizeInventory,
  type FacetState,
  type TheoremRef,
  type FormalBasis,
  type TheoremInventory,
} from "../research/theorems";
import { canonicalFacetForAgentClass } from "../research/facetRegistry";

export abstract class GlimThinkAgent extends Think<Env> {
  constructor(ctx: DurableObjectState, env: Env) {
    traceEnv(env);
    super(ctx, env);
  }
  /**
   * Default model: the configured Workers AI fast tier.
   * Subclasses override for specific model requirements.
   */
  getModel(): LanguageModel {
    return fastModel(this.env);
  }

  /**
   * Deep specialists use the same eval-aware selector for
   * synthesis and interactive Think turns. The synchronous getModel() is
   * only the initial fallback before the asynchronous turn hook resolves.
   */
  protected deepTier = false;

  override async beforeTurn(): Promise<TurnConfig | void> {
    if (!this.deepTier) return;
    const route = await selectDeepRoute(this.env);
    return { model: route.model };
  }

  /**
   * Default system prompt. Overridden by each specialist.
   */
  getSystemPrompt(): string {
    return getPrompt(this.constructor.name);
  }

  /**
   * Session configuration: persistent memory + search.
   * All GLIM agents share the same context block structure.
   */
  configureSession(session: Session): Session {
    return session
      .withContext("soul", {
        provider: {
          get: async () => this.getSystemPrompt(),
        },
      })
      .withContext("memory", {
        description: "Important findings, claims, and hypotheses discovered during this research session.",
        maxTokens: 4000,
      })
      .withCachedPrompt();
  }

  /**
   * Base toolset — empty. Each specialist adds its own.
   * These merge with built-in workspace tools automatically.
   */
  getTools(): ToolSet {
    return {};
  }

  /**
   * Maximum agentic steps per turn.
   */
  override maxSteps = 15;

  /**
   * Helper: query D1 ledger.
   * Available to all agents for cross-agent data access.
   */
  protected async queryLedger<T = Record<string, unknown>>(sql: string, ...bindings: unknown[]): Promise<T[]> {
    const stmt = this.env.LEDGER.prepare(sql);
    const bound = bindings.length > 0 ? stmt.bind(...bindings) : stmt;
    const result = await bound.all();
    return result.results as T[];
  }

  /**
   * Storage-stats RPC. Returns the row counts of any DO-local SQL tables
   * this agent owns. Default is empty; subclasses with private tables
   * override to declare them. Surfaced by /graph/agents.json so the FE
   * can render the dark-matter store alongside env.LEDGER.
   */
  async getStorageStats(): Promise<Record<string, number>> {
    return {};
  }

  // ─── Formal proof context (§8.4) ───
  //
  // A facet imports/verifies/extends a bounded set of theorems from the
  // formal proof layer. The agent keeps only REFERENCES in memory (name + module
  // + revision + status) — never proof bodies — so DO state stays bounded.

  /**
   * The canonical proof facet this agent maps to. Theorem inventory rows are
   * keyed by canonical lowercase facets (`causal`, `experiment`, `manifold`,
   * `theorist`) — NOT by agent class name — so this resolves through the
   * explicit registry mapping (`canonicalFacetForAgentClass`) instead of
   * returning `constructor.name`. Unmanaged agents fall back to lowercase
   * normalization and simply resolve to an empty inventory. Override only if
   * a facet's theorem inventory is keyed differently from the registry map.
   */
  getFacet(): string {
    return canonicalFacetForAgentClass(this.constructor.name);
  }

  /**
   * Bounded in-memory cache of this facet's theorem REFERENCES. Populated by
   * loadTheoremContext(); intentionally references only (no proofs) so the DO's
   * heap footprint is bounded by the inventory cap, not by proof size.
   * `loadError` is non-null when the inventory READ failed — kept separate
   * from an empty inventory so a failed load is never mistaken for "this
   * facet has no theorems".
   */
  private theoremContext: {
    readonly state: FacetState | null;
    readonly theorems: ReadonlyArray<TheoremRef>;
    readonly inventory: TheoremInventory;
    readonly loadError: string | null;
  } | null = null;

  /**
   * Load (and cache) the theorem references + per-facet reference state
   * for this agent's facet from the shared ledger. Idempotent: pass
   * `{ refresh: true }` to re-read after the inventory changes. Never throws —
   * an unprovisioned facet resolves to an empty inventory, and a failed read
   * resolves to an empty inventory with `loadError` set.
   *
   * Only groundable rows are loaded (`verified` + policy-approved `extended`,
   * active lifecycle, SQL-bounded) — `imported` / `failed` rows are never
   * held in agent memory.
   */
  async loadTheoremContext(opts?: { refresh?: boolean }): Promise<{
    readonly state: FacetState | null;
    readonly theorems: ReadonlyArray<TheoremRef>;
    readonly inventory: TheoremInventory;
    readonly loadError: string | null;
  }> {
    if (this.theoremContext && !opts?.refresh) return this.theoremContext;
    const facet = this.getFacet();
    const [load, state] = await Promise.all([
      loadFacetTheorems(this.env, facet),
      loadFacetState(this.env, facet),
    ]);
    const inventory: TheoremInventory = {
      ...summarizeInventory(facet, load.rows),
      load_error: load.error,
    };
    this.theoremContext = { state, theorems: load.rows, inventory, loadError: load.error };
    return this.theoremContext;
  }

  /**
   * The cached theorem references for this facet, or an empty list if
   * loadTheoremContext() has not run yet. Synchronous accessor for callers that
   * have already loaded context (e.g. inside a turn).
   */
  getTheorems(): ReadonlyArray<TheoremRef> {
    return this.theoremContext?.theorems ?? [];
  }

  /**
   * The inventory-load error from the last loadTheoremContext() run, or null
   * when the read succeeded (or context has not been loaded yet). Use this to
   * distinguish "inventory read failed" from "inventory is genuinely empty".
   */
  getTheoremLoadError(): string | null {
    return this.theoremContext?.loadError ?? null;
  }

  /**
   * Build the `formal_basis[]` array for a facet-to-facet RPC payload (§8.4):
   * compact theorem references (+ optional helper) drawn from this facet's
   * loaded inventory. Loads context on demand if not already cached.
   *
   * Only groundable theorems are attached — `verified` rows and
   * registry-approved `extended` rows. `failed` / `imported` rows never
   * ground an agent, even if they somehow reached the loaded inventory.
   *
   * Pass `theoremNames` to scope the basis to the theorems actually relied on
   * for a given dispatch (recommended — keeps payloads minimal); omit to attach
   * the whole groundable facet inventory. `helpers` maps a theorem name to its
   * grounding note.
   */
  async buildFormalBasis(opts?: {
    theoremNames?: ReadonlyArray<string>;
    helpers?: Readonly<Record<string, string>>;
  }): Promise<FormalBasis[]> {
    const { theorems } = await this.loadTheoremContext();
    return groundableFormalBasis(theorems, opts);
  }

  /**
   * Helper: store an artifact in R2.
   */
  protected async storeArtifact(key: string, data: string | ArrayBuffer): Promise<void> {
    await this.env.ARTIFACTS.put(key, data);
  }

  /**
   * Helper: retrieve an artifact from R2.
   */
  protected async loadArtifact(key: string): Promise<string | null> {
    const obj = await this.env.ARTIFACTS.get(key);
    if (!obj) return null;
    return obj.text();
  }

  /**
   * Diagnostic — does this DO instance see the CONFIG KV binding and
   * can it write/read? Returns the actual binding name + a round-trip
   * probe result. Used by /admin/diag-do-kv to isolate whether the
   * /budget bug is a KV-binding issue or a middleware issue.
   */
  async kvProbe(): Promise<{
    binding_present: boolean;
    write_ok: boolean;
    read_back?: string | null;
    error?: string;
  }> {
    if (!this.env.CONFIG) {
      return { binding_present: false, write_ok: false, error: "this.env.CONFIG is undefined inside the DO" };
    }
    const probeKey = `kv-probe:${Date.now()}-${Math.random().toString(36).slice(2, 6)}`;
    const probeValue = `do-write-at-${new Date().toISOString()}`;
    try {
      await this.env.CONFIG.put(probeKey, probeValue);
      const readBack = await this.env.CONFIG.get(probeKey);
      return {
        binding_present: true,
        write_ok: readBack === probeValue,
        read_back: readBack,
      };
    } catch (e) {
      return {
        binding_present: true,
        write_ok: false,
        error: e instanceof Error ? e.message : String(e),
      };
    }
  }

  /**
   * One-shot synthesis call. RPC-callable from the worker handler / queue
   * consumer (DO methods are auto-exposed via stub since
   * compatibility_date >= 2024-04-03).
   *
   * Deep agents resolve their route once, including for any quality retry.
   */
  async synthesize(opts: {
    diagnostic?: true;
    provider?: CritiqueProvider;
    systemPrompt?: string;
    prompt: string;
    maxOutputTokens?: number;
  }): Promise<{
    text: string;
    text_with_reasoning: string;
    refusal?: CritiqueRefusal;
    provider?: string;
    modelId?: string;
    usage?: {
      inputTokens?: number;
      outputTokens?: number;
      reasoningTokens?: number;
      totalTokens?: number;
    };
    finish_reason?: string;
    latency_ms: number;
  }> {
    const tracer = trace.getTracer("glim-think.agent");
    return tracer.startActiveSpan(`${this.constructor.name}.synthesize`, async (span) => {
      span.setAttribute("agent.class", this.constructor.name);
      const start = Date.now();
      try {
        let route = this.deepTier || opts.provider ? await selectDeepRoute(this.env, { force: opts.provider }) : undefined;
        let maxOutputTokens = opts.maxOutputTokens ?? 768;
        try {
          const trend = await getAgentQualityTrend(this.env, this.constructor.name, 1);
          if (trend.count >= 3 && trend.pass_rate < 0.6) {
            if (!route && critiqueProviders(this.env).length > 0) {
              route = await selectDeepRoute(this.env);
              span.setAttribute("agent.escalated", true);
              span.setAttribute("agent.escalation_reason", "low_pass_rate");
            } else {
              maxOutputTokens = Math.max(maxOutputTokens, Math.min(Math.round(maxOutputTokens * 1.5), 2048));
              span.setAttribute("agent.boosted_tokens", true);
            }
          }
        } catch (e) {
          console.warn(`[agent] quality trend lookup failed for ${this.constructor.name}:`, e);
        }

        const model: LanguageModel = route?.model ?? this.getModel();
        if (route) {
          span.setAttribute("llm.provider", route.provider);
          span.setAttribute("llm.model", route.modelId);
        }
        const result = await generateText({
          model,
          system: opts.systemPrompt ?? this.getSystemPrompt(),
          prompt: opts.prompt,
          maxOutputTokens,
          // The cron owns fallback. Keep each pinned provider to one bounded
          // request, even when the SDK considers a 429 or 5xx retryable.
          ...(opts.provider ? { maxRetries: 0, abortSignal: AbortSignal.timeout(30_000) } : {}),
          experimental_telemetry: {
            isEnabled: true,
            functionId: `agent.${this.constructor.name}`,
            metadata: { agent: this.constructor.name, productionSample: !opts.diagnostic },
          },
        }).catch((error: unknown) => {
          const refusal = opts.provider && critiqueRefusal(error);
          if (!refusal) throw error;
          // Error properties can disappear over DO RPC. Return only a fixed
          // category and never score a rejected request as an empty response.
          return { refusal };
        });
        if ("refusal" in result) {
          span.setStatus({ code: SpanStatusCode.ERROR, message: result.refusal });
          return { text: "", text_with_reasoning: "", refusal: result.refusal, latency_ms: Date.now() - start };
        }
        // Anthropic Messages API: text is already clean; thinking is structured.
        const cleaned = (result.text ?? "").trim();
        const reasoningText = (result.reasoningText ?? "").trim();
        const raw = reasoningText ? `<think>${reasoningText}</think>\n${cleaned}` : cleaned;

        // A diagnostic must neither change routing history nor trigger a quality retry.
        if (opts.diagnostic) {
          span.setStatus({ code: SpanStatusCode.OK });
          return { text: cleaned, text_with_reasoning: raw, provider: route?.provider, modelId: route?.modelId,
            usage: result.usage, finish_reason: result.finishReason, latency_ms: Date.now() - start };
        }

        // ─── Self-evaluation + feedback loop ───
        // A tracing outage must not change the retry policy or lose the D1 record.
        const activeTrace = span.spanContext().traceId;
        const traceId = activeTrace && !/^0+$/.test(activeTrace) ? activeTrace : crypto.randomUUID();
        const evalResult = runHeuristics(cleaned);
        let finalText = cleaned;
        let finalRaw = raw;
        let action = "accepted";
        span.setAttribute("eval.score", evalResult.score);
        span.setAttribute("eval.label", evalResult.label);

        // A pinned critique may correctly report missing evidence.
        if (!opts.provider && evalResult.score < 0.5) {
          try {
            const retryResult = await generateText({
              model,
              system: `${opts.systemPrompt ?? this.getSystemPrompt()}\n\nIMPORTANT: Your previous response was flagged as incomplete. Be more thorough, specific, and quantitative. Include units, numerical values, and detailed reasoning.`,
              prompt: opts.prompt,
              maxOutputTokens: Math.min(maxOutputTokens * 2, 2048),
              experimental_telemetry: {
                isEnabled: true,
                functionId: `agent.${this.constructor.name}.retry`,
                metadata: { agent: this.constructor.name, productionSample: true, retry_reason: evalResult.explanation },
              },
            });
            finalText = (retryResult.text ?? "").trim();
            const retryReasoning = (retryResult.reasoningText ?? "").trim();
            finalRaw = retryReasoning ? `<think>${retryReasoning}</think>\n${finalText}` : finalText;

            const retryEval = runHeuristics(finalText);
            action = retryEval.score < 0.5 ? "failed" : "retried";
            span.setAttribute("eval.retry_score", retryEval.score);
            span.setAttribute("eval.retry_label", retryEval.label);
          } catch {
            action = "failed";
            console.warn("Quality retry failed, keeping the first response.");
          }
        }

        // Store eval history in D1
        try {
          await insertEval(this.env, {
            trace_id: traceId,
            agent_class: this.constructor.name,
            evaluator_name: "self-eval.completeness",
            score: evalResult.score,
            label: evalResult.label,
            explanation: evalResult.explanation,
            action_taken: action,
            retry_count: action === "retried" ? 1 : action === "failed" ? 1 : 0,
            created_at: new Date().toISOString(),
          });
        } catch (storeErr) {
          console.warn("Eval storage failed:", storeErr);
        }

        span.setStatus({ code: SpanStatusCode.OK });
        return {
          text: finalText,
          provider: route?.provider,
          modelId: route?.modelId,
          text_with_reasoning: finalRaw,
          usage: result.usage,
          finish_reason: result.finishReason,
          latency_ms: Date.now() - start,
        };
      } catch (err) {
        span.recordException(err as Error);
        span.setStatus({ code: SpanStatusCode.ERROR, message: String(err) });
        throw err;
      } finally {
        span.end();
      }
    });
  }
}
