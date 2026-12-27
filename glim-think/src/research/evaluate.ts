/**
 * A named screen produces a measurement, never a calibrated probability or
 * a terminal status. Failed preconditions produce an explicit abstention.
 */
import { getNamedAgentStub } from "../agents/named-stub";
import type { Env, HypothesisRecord } from "../types";
import { traceHypothesisStage, annotateHypothesisVerdict } from "../telemetry/hypothesisTrace";
import { recordEvidenceId } from "./evidenceIds";
import {
  hypothesisTest, hypothesisInputs, measureHypothesis, testClaimPrefix, type HypothesisTest, type Measurement,
} from "./hypothesisTests";
import { MANIFOLD_PROPERTIES } from "./observedManifoldMatrix";

interface Interpretation {
  narrative?: string;
  narrative_error?: string;
  provider?: string;
  model_id?: string;
}

async function interpret(env: Env, id: string, title: string, test: HypothesisTest, metrics: object): Promise<Interpretation> {
  try {
    const stub = await getNamedAgentStub(env.THEORIST_AGENT, `auto-eval:${id}`);
    const result = await (stub as unknown as {
      synthesize(opts: { prompt: string; maxOutputTokens: number }): Promise<{
        text: string; error?: string; provider?: string; modelId?: string;
      }>;
    }).synthesize({
      prompt: [
        `Hypothesis: ${title}`,
        `Descriptive test on C11/C12/C44 relative errors: ${JSON.stringify(test)}`,
        `Measurements: ${JSON.stringify(metrics)}`,
        "Interpret these observations in 2–3 sentences. Cite numbers and limitations.",
        "Classical and augmented cohorts overlap. Never claim confirmation, causation or a confidence score.",
      ].join("\n"),
      maxOutputTokens: 768,
    });
    if (result.error || !result.text?.trim()) return { narrative_error: "No usable synthesis" };
    return { narrative: result.text.trim(), provider: result.provider, model_id: result.modelId };
  } catch {
    // This claim is public. Never relay raw provider diagnostics or credentials.
    return { narrative_error: "Theorist synthesis failed" };
  }
}

export async function evaluateHypothesis(env: Env, hypothesisId: string) {
  const hyp = await env.LEDGER.prepare("SELECT id, title, status FROM hypotheses WHERE id = ?")
    .bind(hypothesisId).first<Pick<HypothesisRecord, "id" | "title" | "status">>();
  if (!hyp) throw new Error(`Hypothesis ${hypothesisId} not found`);
  const test = hypothesisTest(hyp);
  const attributes = { test_name: test?.name ?? "unregistered" };
  const result = await traceHypothesisStage<Measurement & { inputs_sha256?: string }>(
    { hypothesisId, stage: "evidence", attributes },
    async span => {
      const inputs = test && await hypothesisInputs(env.LEDGER, test);
      const outcome: Measurement = inputs && test ? measureHypothesis(test, inputs.rows)
        : { verdict: "no_test", reason: "No registered test for this hypothesis and statement" };
      span.setAttribute("hypothesis.evidence_verdict", outcome.verdict);
      return { ...outcome, inputs_sha256: inputs?.inputs_sha256 };
    },
  );
  const measured = result.verdict === "measured";
  const evidence = measured ? result.evidence : [];
  const interpretation: Interpretation = test && measured
    ? await interpret(env, hypothesisId, hyp.title, test, result.metrics) : {};
  // A model call can take seconds. Do not advance a hypothesis using
  // observations superseded while the optional narrative was being written.
  if (test && measured && (await hypothesisInputs(env.LEDGER, test)).inputs_sha256 !== result.inputs_sha256) {
    throw new Error("Hypothesis observations changed during synthesis. Retry with current records.");
  }
  const summary = {
    inputs_sha256: result.inputs_sha256,
    hypothesis_id: hyp.id, test_name: test?.name ?? null, confidence: null,
    verdict: result.verdict, descriptive_only: true, tested_hypotheses: measured ? [hyp.id] : [],
    elements: test?.elements, models: test?.models, properties: test && MANIFOLD_PROPERTIES,
    n_records: evidence.length,
    ...(measured ? { metrics: result.metrics } : { reason: result.reason }),
    ...interpretation,
  };
  const claimId = testClaimPrefix(test ? hyp.id : "unregistered") + crypto.randomUUID();
  const description = measured
    ? `${hyp.title} — descriptive ${test?.name}. ` + Object.entries(result.metrics)
      .map(([name, value]) => `${name}=${typeof value === "number" ? value.toPrecision(4) : value}`).join(", ")
    : `Unscored (${hyp.id}): ${result.reason}`;
  const now = new Date().toISOString();
  // Keep terminal decisions and operator-entered evidence intact. A failed
  // claim write must roll back the update and reach the queue's failure path.
  await traceHypothesisStage(
    { hypothesisId, stage: "verdict", attributes },
    async span => {
      await env.LEDGER.batch([
        env.LEDGER.prepare(
          `INSERT INTO claims
           (claim_id, agent_id, claim_type, claim_data, evidence_ids, confidence, status, description, created_at)
           VALUES (?, ?, ?, ?, ?, NULL, 'proposed', ?, ?)`,
        ).bind(
          claimId, interpretation.model_id ? `theorist+${interpretation.model_id}` : "glim-think:auto-evaluator",
          measured ? "AutoHypothesisEvaluation" : "HypothesisEvaluationAbstention",
          JSON.stringify(summary), JSON.stringify(evidence.map(recordEvidenceId)), description, now,
        ),
        env.LEDGER.prepare(
          `UPDATE hypotheses SET status = CASE WHEN ? THEN 'testing' ELSE status END, updated_at = ?
           WHERE id = ? AND status IN ('proposed','testing')`,
        ).bind(measured ? 1 : 0, now, hypothesisId),
      ]);
      annotateHypothesisVerdict(span, {
        hypothesisId, resolved: false, outcome: "inconclusive",
        discriminativePropertyTested: measured ? MANIFOLD_PROPERTIES.join("/") : null,
      });
    },
  );
  return { ...summary, claim_id: claimId };
}
