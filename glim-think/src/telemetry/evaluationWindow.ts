import { SpanStatusCode } from "@opentelemetry/api";
import type { Env } from "../types";
import { piProfile, profileFingerprint, requirePi } from "../../evals/piProfile";
import { completedHour, productionGeneration, measuredLifecycleStage } from "../../evals/evidence";
import { timingSafeEqual } from "../middleware/access";

export interface EvaluationSpan {
  name: string;
  status?: { code: SpanStatusCode };
  attributes: Readonly<Record<string, unknown>>;
  spanContext(): { traceId: string; spanId: string };
  startTime: [number, number];
  endTime: [number, number];
}

export const prefix = (start: string) => "internal:eval:v1:" + start.slice(0, 13) + ":";
export function evaluationCaptureEnabled(env: Env): boolean {
  if (env.RHIZO_EVAL_CAPTURE !== "1" || !env.INTERNAL_TASK_TOKEN?.trim() || !env.CONFIG) return false;
  try {
    if (env.RHIZO_PI_ORIGIN !== undefined) return !!env.AI && !!piProfile(env);
    requirePi(env);
    return true;
  } catch {
    return false;
  }
}

const time = ([s, ns]: [number, number]) => new Date(s * 1000 + Math.floor(ns / 1e6)).toISOString();
const selected = new Set([
  "ai.model.provider", "ai.model.id", "ai.response.model", "ai.telemetry.functionId", "ai.telemetry.metadata.productionSample",
  "llm.model_name", "input.value", "output.value",
  "hypothesis.stage", "hypothesis.test_name", "hypothesis.text", "hypothesis.design",
  "hypothesis.discriminative_property", "hypothesis.resolved", "hypothesis.resolution_latency_ms",
  "hypothesis.outcome", "hypothesis.status", "hypothesis.confidence_delta",
  "queue.task.success", "queue.task.latency_ms", "queue.task.latency_anomaly",
  "gateway.provider", "gateway.fallback_index", "gateway.cache_hit",
  "gateway.latency_ms", "gateway.quality_gate_triggered",
]);

export function evaluationRow(span: EvaluationSpan) {
  const { name, attributes: attrs } = span;
  // Exclude workspace chat, nested doGenerate calls, tools, health probes and HTTP spans.
  if (name === "ai.generateText") {
    if (span.status?.code === SpanStatusCode.ERROR || !productionGeneration(name, attrs)) return null;
  } else if (name.startsWith("hypothesis.")) {
    if (span.status?.code === SpanStatusCode.ERROR || !measuredLifecycleStage(name, attrs)) return null;
  } else if (!/^(?:Causal\.run(?:Screen|DBandAnalysis)|Manifold\.runAnalysis|Experiment\.|queue\.task|gateway\.complete)/.test(name)) {
    return null;
  }
  const attributes: Record<string, string | boolean | number> = {};
  function copy(k: string, value: unknown) {
    if (typeof value === "string" || typeof value === "boolean" || typeof value === "number") attributes[k] = value;
  }
  for (const [key, value] of Object.entries(attrs)) {
    if (selected.has(key) || /^eval\.code\.experiment\.[a-z_]+$/.test(key)) copy(key, value);
  }
  if (name === "ai.generateText") {
    // The SDK envelope also contains system instructions and message history.
    // All eligible calls use a plain prompt. Reject other shapes intact.
    let prompt: unknown;
    try {
      prompt = JSON.parse(String(attrs["ai.prompt"]))?.prompt;
    } catch {
      return null;
    }
    const output = attrs["ai.response.text"] ?? attrs["ai.text"];
    if (typeof prompt !== "string" || !prompt.trim() || typeof output !== "string" || !output.trim()) return null;
    // Preserve the configured model's scorecard bucket when a provider
    // reports a different snapshot or alias in ai.response.model.
    const model = attrs["ai.model.id"];
    if (typeof model === "string" && model.trim()) attributes["llm.model_name"] = model;
    attributes["input.value"] = prompt;
    attributes["output.value"] = output;
  }
  const { traceId, spanId: id } = span.spanContext();
  const row = { id, name, traceId, startTime: time(span.startTime), endTime: time(span.endTime),
    projectName: "glim-think", spanKind: name === "ai.generateText" ? "LLM" : "DOMAIN", attributes };
  // Discard oversize samples intact. Truncating a response distorts its grade.
  return new TextEncoder().encode(JSON.stringify(row)).byteLength <= 32768 ? row : null;
}

// This handler also sits behind the existing /admin Access middleware.
// Never accept arbitrary KV keys, time ranges or public/session credentials.
export async function readEvaluationWindow(env: Env, request: Request) {
  const token = env.INTERNAL_TASK_TOKEN?.trim();
  const headers = { "Cache-Control": "private, no-store" };
  const respond = (status: number, body: unknown) => Response.json(body, { status, headers });
  if (!token || !timingSafeEqual(request.headers.get("X-Internal-Token") ?? "", token)) {
    return respond(403, { error: "forbidden" });
  }
  if (!evaluationCaptureEnabled(env)) return respond(503, { error: "capture disabled" });
  const profile = await profileFingerprint(env).catch(() => null);
  if (!profile || profile !== request.headers.get("X-Rhizo-Profile")) {
    return respond(409, { error: "Pi profile mismatch" });
  }
  const sample = completedHour();
  if (new URL(request.url).searchParams.get("since") !== sample.sample_start) {
    return respond(409, { error: "expected previous UTC hour" });
  }
  try {
    const hour = prefix(sample.sample_start);
    const page = await env.CONFIG.list({ prefix: hour, limit: 64 });
    if (!page.list_complete) return respond(413, { error: "evaluation window exceeds batch limit" });
    // Inspect the whole hour before reading any content. A profile change or
    // an older, untagged batch makes the entire window ineligible.
    if (page.keys.some(({ name }) => !name.startsWith(hour + profile + ":"))) {
      return respond(409, { error: "evaluation window profile mismatch" });
    }
    const rows: unknown[] = [];
    for (const { name } of page.keys) {
      const group = await env.CONFIG.get(name, "json");
      if (!Array.isArray(group) || group.length > 16 || group.length === 0) throw new Error();
      rows.push(...group);
      if (rows.length > 64) return respond(413, { error: "evaluation window exceeds sample limit" });
    }
    return respond(200, { ...sample, rows });
  } catch {
    return respond(503, { error: "evaluation window unavailable" });
  }
}
