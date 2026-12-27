/** First-party, opt-in evaluation samples. Never use the public artifact bucket. */
import type { ResolveConfigFn } from "@microlabs/otel-cf-workers";
import type { ReadableSpan, SpanExporter } from "@opentelemetry/sdk-trace-base";
import type { ExportResult } from "@opentelemetry/core";
import type { Env } from "../types";
import { prefix, evaluationRow } from "./evaluationWindow";
import { makeOpenInferencePostProcessor } from "./openinference";

const project = makeOpenInferencePostProcessor("glim-think");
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
