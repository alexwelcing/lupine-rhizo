/** Independent destinations for private eval samples and Cloudflare run metadata. */
import type { ReadableSpan, SpanExporter } from "@opentelemetry/sdk-trace-base";
import type { ExportResult } from "@opentelemetry/core";
import type { Env } from "../types";
import { agentPayload } from "./agentTraces";
import { managedModels, profileFingerprint } from "../../evals/piProfile";
import { evaluationCaptureEnabled, prefix, evaluationRow } from "./evaluationWindow";

class EvaluationExporter implements SpanExporter {
  constructor(
    private readonly traces?: Env["AGENT_TRACES"],
    private readonly store?: KVNamespace,
    private readonly models?: string,
  ) {}
  export(items: ReadableSpan[], done: (result: ExportResult) => void) {
    Promise.allSettled([this.emit(items), this.save(items)]).then(([traces, samples]) => {
      if (traces.status === "rejected") console.warn("Agent trace submission failed");
      if (samples.status === "rejected") console.warn("Private evaluation sample write failed");
      done({ code: traces.status === "fulfilled" && samples.status === "fulfilled" ? 0 : 1 });
    });
  }
  private async emit(items: ReadableSpan[]) {
    if (!this.traces) return;
    const payload = agentPayload(items);
    if (payload && !(await this.traces.ingest(payload)).ok) throw new Error("Trace rejected");
  }
  private async save(items: ReadableSpan[]) {
    if (!this.store || !this.models) return;
    const groups = new Map<string, unknown[]>();
    for (const span of items) {
      const row = evaluationRow(span);
      if (!row) continue;
      const key = prefix(row.startTime);
      if (!groups.has(key)) groups.set(key, []);
      groups.get(key)!.push(row);
    }
    if (!groups.size) return;
    const profile = await profileFingerprint({ RHIZO_PI_MODELS: this.models });
    for (const [key, rows] of groups) {
      for (let start = 0; start < rows.length; start += 16) {
        await this.store.put(key + profile + ":" + crypto.randomUUID(), JSON.stringify(rows.slice(start, start + 16)),
          { expirationTtl: 3 * 3600 });
      }
    }
  }
  async shutdown() {}
}

export const evaluationConfig = (env: Env) => ({
  service: { name: "glim-think" },
  // Only locally minted IDs may link a trace to the private ledger.
  handlers: { fetch: { acceptTraceContext: false } },
  fetch: { includeTraceContext: false },
  exporter: evaluationCaptureEnabled(env)
    ? new EvaluationExporter(env.AGENT_TRACES, env.CONFIG,
      env.RHIZO_PI_ORIGIN ? managedModels(env.RHIZO_PI_ORIGIN) : env.RHIZO_PI_MODELS)
    : new EvaluationExporter(env.AGENT_TRACES),
});
