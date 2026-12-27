/** First-party, opt-in evaluation samples. Never use the public artifact bucket. */
import type { ResolveConfigFn } from "@microlabs/otel-cf-workers";
import type { ReadableSpan, SpanExporter } from "@opentelemetry/sdk-trace-base";
import type { ExportResult } from "@opentelemetry/core";
import type { Env } from "../types";
import { profileFingerprint } from "../../evals/piProfile";
import { completedHour } from "../../evals/evidence";
import { timingSafeEqual } from "../middleware/access";
import { makeOpenInferencePostProcessor } from "./openinference";

const project = makeOpenInferencePostProcessor("glim-think");
const prefix = (start: string) => "internal:eval:v1:" + start.slice(0, 13) + ":";
const time = ([s, ns]: [number, number]) => new Date(s * 1000 + Math.floor(ns / 1e6)).toISOString();
const selected = new Set([
  "ai.model.provider", "ai.model.id", "ai.response.model", "ai.telemetry.functionId",
  "llm.model_name", "input.value", "output.value",
  "hypothesis.stage", "hypothesis.test_name", "hypothesis.text", "hypothesis.design",
  "hypothesis.discriminative_property", "hypothesis.resolved", "hypothesis.resolution_latency_ms",
  "hypothesis.outcome", "hypothesis.status", "hypothesis.confidence_delta",
  "queue.task.success", "queue.task.latency_ms", "queue.task.latency_anomaly",
  "gateway.provider", "gateway.fallback_index", "gateway.cache_hit",
  "gateway.latency_ms", "gateway.quality_gate_triggered",
]);

export function evaluationRow(span: ReadableSpan) {
  const { name, attributes: attrs } = span;
  // Exclude workspace chat, nested doGenerate calls, tools, health probes and HTTP spans.
  if (name === "ai.generateText") {
    if (!/^(?:agent\.[\w.-]+|research\.[\w.-]+|AutoDiary|DiaryDraft)$/.test(String(attrs["ai.telemetry.functionId"] ?? ""))) return null;
  } else if (!/^(?:Causal\.run(?:Screen|DBandAnalysis)|Manifold\.runAnalysis|Experiment\.|queue\.task|gateway\.complete|hypothesis\.)/.test(name)) {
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
    copy("input.value", attrs["input.value"] ?? attrs["ai.prompt"]);
    copy("output.value", attrs["output.value"] ?? attrs["ai.response.text"] ?? attrs["ai.text"]);
    if (!attributes["input.value"] || !attributes["output.value"]) return null;
  }
  const { traceId, spanId: id } = span.spanContext();
  const row = { id, name, traceId, startTime: time(span.startTime), endTime: time(span.endTime),
    projectName: "glim-think", spanKind: name === "ai.generateText" ? "LLM" : "DOMAIN", attributes };
  // Discard oversize samples intact. Truncating a response distorts its grade.
  return new TextEncoder().encode(JSON.stringify(row)).byteLength <= 32768 ? row : null;
}

class EvaluationExporter implements SpanExporter {
  constructor(private readonly store?: KVNamespace) {}
  export(items: ReadableSpan[], done: (result: ExportResult) => void) {
    this.save(items).then(() => done({ code: 0 }), () => {
      console.warn("Private evaluation sample write failed");
      done({ code: 1 });
    });
  }
  private async save(items: ReadableSpan[]) {
    if (!this.store) return;
    const groups = new Map<string, unknown[]>();
    for (const span of project(items)) {
      const row = evaluationRow(span);
      if (!row) continue;
      const key = prefix(row.startTime);
      if (!groups.has(key)) groups.set(key, []);
      groups.get(key)!.push(row);
    }
    for (const [key, rows] of groups) {
      for (let start = 0; start < rows.length; start += 16) {
        await this.store.put(key + crypto.randomUUID(), JSON.stringify(rows.slice(start, start + 16)),
          { expirationTtl: 3 * 3600 });
      }
    }
  }
  async shutdown() {}
}

export const evaluationConfig: ResolveConfigFn<Env> = env => ({
  service: { name: "glim-think" },
  exporter: new EvaluationExporter(env.RHIZO_EVAL_CAPTURE === "1" && env.INTERNAL_TASK_TOKEN?.trim()
    ? env.CONFIG : undefined),
});

// This handler also sits behind the existing /admin Access middleware.
// Never accept arbitrary KV keys, time ranges or public/session credentials.
export async function readEvaluationWindow(env: Env, request: Request) {
  const token = env.INTERNAL_TASK_TOKEN?.trim();
  const headers = { "Cache-Control": "private, no-store" };
  const respond = (status: number, body: unknown) => Response.json(body, { status, headers });
  if (!token || !timingSafeEqual(request.headers.get("X-Internal-Token") ?? "", token)) {
    return respond(403, { error: "forbidden" });
  }
  if (env.RHIZO_EVAL_CAPTURE !== "1") return respond(503, { error: "capture disabled" });
  const profile = await profileFingerprint(env).catch(() => null);
  if (!profile || profile !== request.headers.get("X-Rhizo-Profile")) {
    return respond(409, { error: "Pi profile mismatch" });
  }
  const sample = completedHour();
  if (new URL(request.url).searchParams.get("since") !== sample.sample_start) {
    return respond(409, { error: "expected previous UTC hour" });
  }
  try {
    const page = await env.CONFIG.list({ prefix: prefix(sample.sample_start), limit: 32 });
    if (!page.list_complete) return respond(413, { error: "evaluation window exceeds batch limit" });
    const rows: unknown[] = [];
    for (const { name } of page.keys) {
      const group = await env.CONFIG.get(name, "json");
      if (!Array.isArray(group) || group.length > 16 || group.length === 0) throw new Error();
      rows.push(...group);
    }
    if (rows.length > 500) return respond(413, { error: "evaluation window exceeds sample limit" });
    return respond(200, { ...sample, rows });
  } catch {
    return respond(503, { error: "evaluation window unavailable" });
  }
}
