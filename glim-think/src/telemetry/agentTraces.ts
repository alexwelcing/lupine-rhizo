/** Cloudflare Agent Tracing accepts GenAI spans only. Construct them from
 * scratch. SDK spans can contain private prompts, completions and errors. */
import { SpanStatusCode } from "@opentelemetry/api";
import { productionGeneration } from "../../evals/evidence";
import { MODEL_DEFAULTS, WORKERS_DEEP_PROFILE, WORKERS_FAST_PROFILE } from "../agents/modelProfiles";
import type { EvaluationSpan } from "./evaluationWindow";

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
