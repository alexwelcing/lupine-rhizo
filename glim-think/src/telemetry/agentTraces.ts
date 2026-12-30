/** Cloudflare Agent Tracing accepts GenAI spans only. Construct them from
 * scratch. SDK spans can contain private prompts, completions and errors. */
import { SpanStatusCode } from "@opentelemetry/api";
import { productionGeneration } from "../../evals/evidence";
import { MODEL_DEFAULTS, WORKERS_DEEP_PROFILE, WORKERS_FAST_PROFILE } from "../agents/modelProfiles";
import type { EvaluationSpan } from "./evaluationWindow";
import type { Env } from "../types";
import { timingSafeEqual } from "../middleware/access";
import { readBounded } from "../middleware/boundedBody";

const names = new Set([
  "agent.Orchestrator", "agent.Causal", "agent.Manifold", "agent.Theorist",
  "agent.Experiment", "agent.Literaturist", "AutoDiary", "DiaryDraft",
  "research.comprehend-paper", "research.reason-on-hypothesis",
]);
const models = new Set<string>([...Object.values(MODEL_DEFAULTS), WORKERS_DEEP_PROFILE, WORKERS_FAST_PROFILE]);
const providers = new Set(["pi", "openai", "anthropic", "google", "zai", "workers-ai"]);

function attributes(fields: Record<string, string | number>) {
  return Object.entries(fields).map(([key, value]) => ({
    key, value: typeof value === "number" ? { intValue: String(value) } : { stringValue: value },
  }));
}

const nanos = ([s, ns]: [number, number]) => BigInt(s) * 1_000_000_000n + BigInt(ns);

// One run per research agent in a local trace. Include quality retries as
// sibling model calls. The same opaque trace ID links back to D1 evaluations.
export function agentPayload(items: EvaluationSpan[]) {
  const groups = new Map<string, { traceId: string; name: string; calls: EvaluationSpan[] }>();
  for (const span of items) {
    if (!productionGeneration(span.name, span.attributes)) continue;
    const name = String(span.attributes["ai.telemetry.functionId"]).replace(/\.retry$/, "");
    if (!names.has(name)) continue;
    const { traceId, spanId } = span.spanContext();
    if (!/^(?!0+$)[a-f0-9]{32}$/.test(traceId) || !/^(?!0+$)[a-f0-9]{16}$/.test(spanId)) continue;
    const key = traceId + name;
    const group = groups.get(key) ?? { traceId, name, calls: [] };
    group.calls.push(span);
    groups.set(key, group);
  }
  if (!groups.size) return null;
  const spans = [];
  for (const { traceId, name, calls } of groups.values()) {
    const run = crypto.randomUUID().replaceAll("-", "").slice(0, 16);
    const identity = {
      "gen_ai.agent.name": name, "gen_ai.agent.id": name, "gen_ai.conversation.id": traceId,
    };
    let start = nanos(calls[0].startTime);
    let end = nanos(calls[0].endTime);
    let failed = false;
    for (const call of calls) {
      const attrs = call.attributes;
      const model = String(attrs["ai.model.id"] ?? "");
      const provider = String(attrs["ai.model.provider"] ?? "").split(".")[0];
      const fields: Record<string, string | number> = { ...identity, "gen_ai.operation.name": "chat" };
      if (model && models.has(model)) fields["gen_ai.request.model"] = model;
      if (providers.has(provider)) fields["gen_ai.provider.name"] = provider;
      for (const side of ["input", "output"]) {
        const count = attrs[`ai.usage.${side}Tokens`];
        if (typeof count === "number" && Number.isSafeInteger(count) && count >= 0)
          fields[`gen_ai.usage.${side}_tokens`] = count;
      }
      const from = nanos(call.startTime), to = nanos(call.endTime);
      if (from < start) start = from;
      if (to > end) end = to;
      const error = call.status?.code === SpanStatusCode.ERROR;
      failed ||= error;
      spans.push({
        traceId, spanId: call.spanContext().spanId, parentSpanId: run, name: "chat", kind: 3,
        startTimeUnixNano: String(from), endTimeUnixNano: String(to),
        status: { code: error ? 2 : 1 }, attributes: attributes(fields),
      });
    }
    spans.push({
      traceId, spanId: run, name: "invoke_agent " + name, kind: 1,
      startTimeUnixNano: String(start), endTimeUnixNano: String(end),
      status: { code: failed ? 2 : 1 },
      attributes: attributes({ ...identity, "gen_ai.operation.name": "invoke_agent" }),
    });
  }
  return { resourceSpans: [{ resource: { attributes: [] }, scopeSpans: [{ scope: { name: "rhizo" }, spans }] }] };
}

type ProbeEnv = Pick<Env, "AGENT_TRACES" | "DEV_MODE" | "INTERNAL_TASK_TOKEN" | "RHIZO_EVAL_CAPTURE" | "COMMIT_SHA">;

/** Independent trace IDs allow the account sampler to retain a subset. These
 * invocation-only spans must never appear as model calls or research work. */
export async function checkAgentTraces(request: Request, env: ProbeEnv): Promise<Response> {
  const headers = { "Cache-Control": "no-store" };
  const fail = (status: number, error: string) => Response.json({ ok: false, error }, { status, headers });
  if (request.method !== "POST") return fail(405, "POST required");
  const token = env.INTERNAL_TASK_TOKEN?.trim();
  if (env.DEV_MODE === "true" || request.headers.has("Origin") || !token ||
      !timingSafeEqual(request.headers.get("X-Internal-Token") ?? "", token)) return fail(403, "Forbidden");
  if (new URL(request.url).search) return fail(400, "No input accepted");
  // workerd can supply an empty stream even for a bodyless POST.
  try {
    if (request.body) await readBounded(request, 0);
  } catch {
    return fail(400, "No input accepted");
  }
  if (env.RHIZO_EVAL_CAPTURE === "1" || !env.AGENT_TRACES || !env.COMMIT_SHA?.trim()) {
    return fail(503, "Trace check unavailable");
  }
  try {
    const id = () => crypto.randomUUID().replaceAll("-", "");
    const conversationId = id();
    const traceIds = Array.from({ length: 32 }, id);
    if (new Set([...traceIds, conversationId]).size !== 33) return fail(503, "Trace check unavailable");
    const name = "rhizo-trace-check";
    const end = BigInt(Date.now()) * 1_000_000n;
    const spans = traceIds.map(traceId => ({
      traceId, spanId: id().slice(0, 16), name: "invoke_agent " + name, kind: 1,
      startTimeUnixNano: String(end - 1_000_000n), endTimeUnixNano: String(end),
      status: { code: 1 }, attributes: attributes({
        "gen_ai.operation.name": "invoke_agent", "gen_ai.agent.name": name,
        "gen_ai.agent.id": name, "gen_ai.conversation.id": conversationId,
      }),
    }));
    const result = await env.AGENT_TRACES.ingest({
      resourceSpans: [{ resource: { attributes: [] }, scopeSpans: [{ scope: { name: "rhizo" }, spans }] }],
    });
    if (result.ok === true) {
      return Response.json({ ok: true, conversationId, traceIds, revision: env.COMMIT_SHA }, { headers });
    }
  } catch {
    // No retry or disclosure of binding errors.
  }
  return fail(502, "Trace submission failed");
}
