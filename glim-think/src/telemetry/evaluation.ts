/** First-party, opt-in evaluation samples. Never use the public artifact bucket. */
import type { ReadableSpan, SpanExporter } from "@opentelemetry/sdk-trace-base";
import type { ExportResult } from "@opentelemetry/core";
import type { Env } from "../types";
import { managedModels, profileFingerprint } from "../../evals/piProfile";
import { evaluationCaptureEnabled, prefix, evaluationRow } from "./evaluationWindow";
import { makeOpenInferencePostProcessor } from "./openinference";

const project = makeOpenInferencePostProcessor("glim-think");
class EvaluationExporter implements SpanExporter {
  constructor(private readonly store?: KVNamespace, private readonly models?: string) {}
  export(items: ReadableSpan[], done: (result: ExportResult) => void) {
    this.save(items).then(() => done({ code: 0 }), () => {
      console.warn("Private evaluation sample write failed");
      done({ code: 1 });
    });
  }
  private async save(items: ReadableSpan[]) {
    if (!this.store || !this.models) return;
    const groups = new Map<string, unknown[]>();
    for (const span of project(items)) {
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
  exporter: evaluationCaptureEnabled(env)
    ? new EvaluationExporter(env.CONFIG, env.RHIZO_PI_ORIGIN ? managedModels(env.RHIZO_PI_ORIGIN) : env.RHIZO_PI_MODELS) : new EvaluationExporter(),
});
