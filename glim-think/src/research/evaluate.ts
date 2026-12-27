/**
 * A named screen produces a measurement, never a calibrated probability or
 * a terminal status. Failed preconditions produce an explicit abstention.
 */
import { getNamedAgentStub } from "../agents/named-stub";
import type { Env, HypothesisRecord } from "../types";
import { traceHypothesisStage, annotateHypothesisVerdict } from "../telemetry/hypothesisTrace";
import { analyzeElasticMatrix } from "./elasticManifold";
import { recordEvidenceId } from "./evidenceIds";
import { hypothesisTest, testClaimPrefix, type HypothesisTest } from "./hypothesisTests";
import { covarianceParticipationRatio, ELASTIC_PROPERTY_FILTER, MANIFOLD_PROPERTIES, type ManifoldRecord } from "./observedManifoldMatrix";
import { isContaminatedRecord } from "./recordValidation";

type Row = ManifoldRecord & { record_id: string; potential_id: string; pair_style: string };
type Measurement =
  | { verdict: "measured"; metrics: Record<string, number | boolean>; evidence: string[] }
  | { verdict: "insufficient_data" | "no_test"; reason: string };

const insufficient = (reason: string): Measurement => ({ verdict: "insufficient_data", reason });

/** Leave out one axis at a time on the same classical complete-case
 * cohort. Compare like-dimensional projections; never fit on pairwise
 * subsets with different row counts or call an individual pair a ribbon. */
function axisSensitivity(rows: Row[]): Measurement {
  const baseline = analyzeElasticMatrix(rows);
  if (!baseline.ok) return insufficient(baseline.error);
  const metrics: Record<string, number> = {
    classical_pr: baseline.pr, classical_n: baseline.selection.complete_row_count,
    classical_null_p: baseline.noiseBaseline.p_value,
  };
  for (const [i, property] of MANIFOLD_PROPERTIES.entries()) {
    const submatrix = baseline.covariance.filter((_, j) => i !== j).map(row => row.filter((_, j) => i !== j));
    const pr = covarianceParticipationRatio(submatrix);
    if (pr === null) return insufficient(`undefined PR without ${property}`);
    metrics[`pr_without_${property}`] = pr;
  }
  return { verdict: "measured", metrics, evidence: baseline.included_indices.map(i => rows[i].record_id) };
}

/** Compare overlapping cohorts to measure sensitivity to MLIP addition.
 * A change here alone cannot establish a new physical regime. */
function compareRibbons(test: HypothesisTest, classical: Row[], mlips: Row[]): Measurement {
  const baseline = analyzeElasticMatrix(classical);
  if (!baseline.ok) return insufficient(`classical: ${baseline.error}`);
  if (!baseline.hyperRibbon) return insufficient("classical baseline has no ribbon below noise");
  const combined = [...classical, ...mlips];
  const augmented = analyzeElasticMatrix(combined);
  if (!augmented.ok) return insufficient(`augmented: ${augmented.error}`);
  if (augmented.selection.complete_row_count !== baseline.selection.complete_row_count + test.models.length) {
    return insufficient("MLIPs did not add distinct complete observations");
  }
  const metrics: Record<string, number | boolean> = {
    classical_pr: baseline.pr, classical_n: baseline.selection.complete_row_count,
    classical_null_p: baseline.noiseBaseline.p_value,
    augmented_pr: augmented.pr, augmented_n: augmented.selection.complete_row_count,
    augmented_null_p: augmented.noiseBaseline.p_value,
  };
  if (test.name === "mlip_escape") {
    // Losing significance alone is not an observed rise above the PR threshold.
    metrics.pr_delta = augmented.pr - baseline.pr;
    metrics.crossed_pr_2 = augmented.pr >= 2;
  } else {
    // Check each family separately so a pooled pass cannot mask an exception.
    for (const model of test.models) {
      const single = analyzeElasticMatrix([...classical, ...mlips.filter(row => row.potential_id === model)]);
      if (!single.ok) return insufficient(`${model}: ${single.error}`);
      metrics[`${model}_pr`] = single.pr;
      metrics[`${model}_below_noise`] = single.noiseBaseline.below_noise;
      metrics[`${model}_ribbon`] = single.hyperRibbon;
    }
    metrics.augmented_ribbon = augmented.hyperRibbon;
  }
  return { verdict: "measured", metrics, evidence: augmented.included_indices.map(i => combined[i].record_id) };
}

// The signed cosine of relative errors follows the cross-MLIP alignment
// protocol. A zero error vector has no direction.
function cosine(a: number[], b: number[]): number {
  const dot = a.reduce((sum, value, i) => sum + value * b[i], 0);
  return dot / (Math.hypot(...a) * Math.hypot(...b));
}

async function measure(db: D1Database, test: HypothesisTest): Promise<Measurement> {
  const ribbon = test.name === "ribbon_persistence" || test.name === "mlip_escape";
  const cohorts: string[] = [];
  if (test.models.length) cohorts.push(`potential_id IN (${test.models.map(() => "?").join(",")})`);
  if (ribbon || test.name === "axis_sensitivity") {
    cohorts.push("pair_style IN ('eam','eam/fs','eam/alloy','adp','meam','meam/c','tersoff','tersoff/zbl')");
  }
  const rows = await db.prepare(
    `SELECT record_id, element, potential_id, potential_label, pair_style, property, reference, predicted, unit
     FROM records WHERE element IN (${test.elements.map(() => "?").join(",")})
       AND ${ELASTIC_PROPERTY_FILTER}
       AND (${cohorts.join(" OR ")})
     ORDER BY element, potential_id, property, record_id`,
  ).bind(...test.elements, ...test.models).all<Row>();

  // One observation per element/model/axis. Never break ties by cherry-picking
  // a preferred run, combine unlike units, or count duplicates as replication.
  const cells = new Map<string, Row>();
  const references = new Map<string, number>();
  const classical: Row[] = [];
  for (const row of rows.results) {
    const mlip = test.models.some(m => m === row.potential_id);
    if (!row.record_id || !row.potential_id || row.unit?.toLowerCase() !== "gpa" || isContaminatedRecord(row)) {
      if (mlip) return insufficient(`invalid observation: ${row.element}/${row.potential_id}/${row.property}`);
      continue;
    }
    if (!mlip) {
      classical.push(row);
      continue;
    }
    const property = `${row.element}/${row.property}`;
    const key = `${property}/${row.potential_id}`;
    if (references.has(property) && references.get(property) !== row.reference) {
      return insufficient(`inconsistent references: ${property}`);
    }
    references.set(property, row.reference);
    const prior = cells.get(key);
    if (prior && prior.predicted !== row.predicted) return insufficient(`conflicting measurements: ${key}`);
    if (!prior) cells.set(key, row);
  }
  if (test.name === "axis_sensitivity") return axisSensitivity(classical);
  const vectors = new Map<string, number[]>();
  for (const element of test.elements) {
    for (const model of test.models) {
      const errors: number[] = [];
      for (const property of MANIFOLD_PROPERTIES) {
        const row = cells.get(`${element}/${property}/${model}`);
        if (!row) return insufficient(`missing: ${element}/${model}/${property}`);
        errors.push((row.predicted - row.reference) / row.reference);
      }
      vectors.set(`${element}/${model}`, errors);
    }
  }
  const observations = [...cells.values()];
  if (ribbon) return compareRibbons(test, classical, observations);

  const vector = (element: string, model: string) => vectors.get(`${element}/${model}`)!;
  const [a, b] = test.elements;
  const [first, second] = test.models;
  const metrics: Record<string, number> = {};
  switch (test.name) {
    case "elastic_spread":
      MANIFOLD_PROPERTIES.forEach((property, i) => {
        const values = test.models.map(m => vector(a, m)[i]);
        metrics[`${property}_spread_over_reference`] = Math.max(...values) - Math.min(...values);
      });
      break;
    case "element_pair_alignment":
      for (const model of test.models) metrics[`${model}_cosine`] = cosine(vector(a, model), vector(b, model));
      break;
    case "error_orthogonality":
      for (const el of test.elements) metrics[`${el}_cosine`] = cosine(vector(el, first), vector(el, second));
      break;
    case "error_coherence":
      for (const [i, m] of test.models.entries()) {
        for (const other of test.models.slice(i + 1)) {
          metrics[`${m}_${other}_cosine`] = cosine(vector(a, m), vector(a, other));
        }
      }
      break;
  }
  if (!Object.values(metrics).every(Number.isFinite)) return insufficient("undefined error direction");
  return { verdict: "measured", metrics, evidence: observations.map(r => r.record_id) };
}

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
  const result = await traceHypothesisStage<Measurement>(
    { hypothesisId, stage: "evidence", attributes },
    async span => {
      const outcome: Measurement = test ? await measure(env.LEDGER, test)
        : { verdict: "no_test", reason: "No registered test for this hypothesis and statement" };
      span.setAttribute("hypothesis.evidence_verdict", outcome.verdict);
      return outcome;
    },
  );
  const measured = result.verdict === "measured";
  const evidence = measured ? result.evidence : [];
  const interpretation: Interpretation = test && measured
    ? await interpret(env, hypothesisId, hyp.title, test, result.metrics) : {};
  const summary = {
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
