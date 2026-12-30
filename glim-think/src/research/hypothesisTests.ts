import { analyzeElasticMatrix } from "./elasticManifold";
import { recordEvidenceId } from "./evidenceIds";
import { covarianceParticipationRatio, ELASTIC_PROPERTY_FILTER, isElasticUnit, MANIFOLD_PROPERTIES, type ManifoldRecord } from "./observedManifoldMatrix";
import { isContaminatedRecord } from "./recordValidation";

/**
 * Named, descriptive screens for the seeded hypotheses (migration 0008).
 * A title mentioning an element is never enough to select a test. Each
 * definition binds the ID, statement, cohort and observable together.
 */
const ELEMENTS = ["Al", "Cu", "Ni", "Ag", "Au", "Pt", "Pd", "Pb", "Fe", "Cr", "Mo", "W", "V", "Nb", "Ta"];
const MODELS = ["mace-mp-0", "chgnet", "orb-v3"] as const;
type Model = (typeof MODELS)[number];

export interface HypothesisTest {
  title: string;
  name: "elastic_spread" | "element_pair_alignment" | "error_orthogonality" | "error_coherence"
    | "ribbon_persistence" | "mlip_escape" | "axis_sensitivity";
  elements: string[];
  models: readonly Model[];
}

const tests = new Map<string, HypothesisTest>();
for (const element of ELEMENTS) {
  tests.set(`h_lam_consistency_${element}`, {
    title: `MACE+CHGNet+Orb agree on ${element} elastic constants`,
    name: "elastic_spread", elements: [element], models: MODELS,
  });
  tests.set(`h_property_split_${element}`, {
    title: `${element} ribbon behavior splits across PR axes`,
    name: "axis_sensitivity", elements: [element], models: [],
  });
  tests.set(`h_ribbon_persistence_${element}`, {
    title: `${element} hyper-ribbon persistence across MLIP families`,
    name: "ribbon_persistence", elements: [element], models: MODELS,
  });
  tests.set(`h_mlip_escape_${element}`, {
    title: `${element} manifold escape under MACE+CHGNet+Orb`,
    name: "mlip_escape", elements: [element], models: MODELS,
  });
}

for (const [a, b, group] of [
  ["Cu", "Ag", "group 11 d10"], ["Ag", "Au", "group 11 d10"],
  ["Pt", "Pd", "group 10 d9-d10"], ["Fe", "Ni", "3d transition"],
  ["Cr", "Mo", "group 6"], ["Mo", "W", "group 6 4d/5d"],
  ["V", "Nb", "group 5"], ["Nb", "Ta", "group 5 4d/5d"],
  ["Al", "Pb", "sp main group"], ["Au", "Pt", "5d late TM"],
]) {
  tests.set(`h_pair_${a}_${b}`, {
    title: `${a} and ${b} share MLIP error structure (${group})`,
    name: "element_pair_alignment", elements: [a, b], models: MODELS,
  });
}

tests.set("h_pd_coherent_mlip_error_mode", {
  title: "Pd shows a coherent error mode across all three MLIPs",
  name: "error_coherence", elements: ["Pd"], models: MODELS,
});
tests.set("h_orthogonal_mlip_errors_mace_chgnet", {
  title: "MACE and CHGNet have orthogonal error directions on Ag/Nb/Pd",
  name: "error_orthogonality", elements: ["Ag", "Nb", "Pd"], models: ["mace-mp-0", "chgnet"],
});
tests.set("h_orthogonal_mlip_errors_mace_orb", {
  title: "MACE and Orb-v3 have orthogonal error directions",
  name: "error_orthogonality", elements: ELEMENTS, models: ["mace-mp-0", "orb-v3"],
});
tests.set("h_orthogonal_mlip_errors_chgnet_orb", {
  title: "CHGNet and Orb-v3 have orthogonal error directions",
  name: "error_orthogonality", elements: ELEMENTS, models: ["chgnet", "orb-v3"],
});

/** The cron can select one active exact statement with a single D1 bind. */
export const registeredHypotheses = JSON.stringify(Object.fromEntries(
  Array.from(tests, ([id, test]) => [id, test.title]),
));

export function hypothesisTest(h: { id: string; title: string }): HypothesisTest | undefined {
  const test = tests.get(h.id);
  return test?.title === h.title ? test : undefined;
}

// Public metadata is an allowlist. In particular, operator-entered evidence
// strings and agent IDs are separate from the named test's public claim ID.
export function publicHypothesis<T extends {
  id: string; title: string; status?: string; created_at?: string; updated_at?: string;
}>(h: T) {
  return {
    id: h.id, title: h.title, status: h.status, confidence: null,
    created_at: h.created_at, updated_at: h.updated_at,
    test_name: hypothesisTest(h)?.name ?? null,
  };
}

export const CLAIM_CONFIDENCE_SQL = `CASE WHEN claim_type IN (
  'AutoHypothesisEvaluation', 'HypothesisEvaluationAbstention', 'LiteratureGroundedReasoning'
) THEN NULL ELSE confidence END AS confidence`;

/** The versioned prefix enables a bounded primary-key lookup without
 * parsing every historical claim. Only registered IDs reach the lookup. */
export function testClaimPrefix(id: string) {
  return `auto_eval_v1_${id}_`;
}

type Row = ManifoldRecord & { record_id: string; potential_id: string; pair_style: string };
export type Measurement =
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

export async function hypothesisInputs(db: D1Database, test: HypothesisTest, mode?: "boundedReview") {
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
     ORDER BY element, potential_id, property, record_id${mode === "boundedReview" ? " LIMIT 65" : ""}`,
  ).bind(...test.elements, ...test.models).all<Row>();
  // A private review may reproduce up to 64 observations. Never adjudicate a
  // truncated cohort. The evaluator and public detail reader keep their scope.
  if (mode === "boundedReview" && (!rows.success || rows.results.length > 64))
    throw Error("Panel review unavailable");

  // Bind to the entire cohort, including incomplete rows and duplicates.
  // Selecting columns explicitly keeps this stable across D1 column ordering.
  const values = rows.results.map(r => [r.record_id, r.element, r.potential_id, r.potential_label,
    r.pair_style, r.property, r.reference, r.predicted, r.unit]);
  // Preserve the input encoding independently of the matrix result version.
  // latestHypothesisTest re-runs the current screen on matching inputs.
  const snapshot = JSON.stringify(["elastic-complete-cases-v2", MANIFOLD_PROPERTIES, test, values]);
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(snapshot));
  const inputs_sha256 = Array.from(new Uint8Array(digest), b => b.toString(16).padStart(2, "0")).join("");
  return { inputs_sha256, rows: rows.results };
}

export function measureHypothesis(test: HypothesisTest, rows: Row[]): Measurement {
  const ribbon = test.name === "ribbon_persistence" || test.name === "mlip_escape";
  // One observation per element/model/axis. Never break ties by cherry-picking
  // a preferred run, combine unlike units, or count duplicates as replication.
  const cells = new Map<string, Row>();
  const references = new Map<string, number>();
  const classical: Row[] = [];
  for (const row of rows) {
    const mlip = test.models.some(m => m === row.potential_id);
    if (!row.record_id || !row.potential_id || isContaminatedRecord(row)) {
      if (mlip) return insufficient(`invalid observation: ${row.element}/${row.potential_id}/${row.property}`);
      continue;
    }
    if (!mlip) {
      // Leave unit validation to the entire classical cell. Dropping the
      // incompatible duplicate here would make an ambiguous cell eligible.
      classical.push(row);
      continue;
    }
    if (!isElasticUnit(row.unit)) return insufficient(`invalid observation: ${row.element}/${row.potential_id}/${row.property}`);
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

/** Validate only the latest attempt. Never fall back past an abstention,
 * an obsolete test or an altered observation. Reproduce the measurement
 * instead of trusting arbitrary numbers or a purported digest in a claim. */
export async function latestHypothesisTest(db: D1Database, h: { id: string; title: string }, mode?: "boundedReview") {
  const test = hypothesisTest(h);
  if (!test) return null;
  // D1 caps GLOB patterns at 50 bytes. All versioned prefixes end in
  // "_" (0x5f), so the next byte gives an exclusive binary upper bound.
  // Within this prefix the type filter usually matches. Tell SQLite so
  // it favors the ID range over searching both types across all tests.
  const prefix = testClaimPrefix(h.id);
  const upper = prefix.slice(0, -1) + "\x60";
  // Check the latest row after selection. Filtering by author/status in
  // WHERE could silently resurrect an older, now ineligible abstention.
  const receiptFields = mode === "boundedReview" ? ", agent_id, status, confidence" : "";
  const row = await db.prepare(
    `SELECT claim_id, created_at, claim_type, claim_data, evidence_ids${receiptFields} FROM claims
      WHERE claim_id COLLATE BINARY >= ? AND claim_id COLLATE BINARY < ?
        AND likely(claim_type IN ('AutoHypothesisEvaluation', 'HypothesisEvaluationAbstention'))
      ORDER BY created_at DESC, rowid DESC LIMIT 1`,
  ).bind(prefix, upper).first<{
    claim_id: string; created_at: string; claim_type: string; claim_data: string; evidence_ids: string;
    agent_id?: string; status?: string; confidence?: number | null;
  }>();
  if (!row) return null;
  let data: Record<string, unknown>;
  try { data = JSON.parse(row.claim_data); } catch { return null; }
  if (data?.hypothesis_id !== h.id || data.test_name !== test.name || data.descriptive_only !== true
      || typeof data.inputs_sha256 !== "string") return null;
  const current = await hypothesisInputs(db, test, mode);
  if (data.inputs_sha256 !== current.inputs_sha256) return null;
  const result = measureHypothesis(test, current.rows);
  if (result.verdict !== data.verdict) return null;
  const attempt = { claim_id: row.claim_id, created_at: row.created_at };
  if (result.verdict !== "measured") {
    if (row.claim_type !== "HypothesisEvaluationAbstention" || result.reason !== data.reason) return null;
    // A board offer requires the complete evaluator receipt. Older public
    // attempts keep the existing descriptive reader and expose no input hash.
    if (mode === "boundedReview") {
      if (row.agent_id !== "glim-think:auto-evaluator" || row.status !== "proposed" || row.confidence !== null ||
          row.evidence_ids !== "[]" || data.n_records !== 0 || "metrics" in data || data.confidence !== null ||
          JSON.stringify(data.tested_hypotheses) !== "[]" || JSON.stringify(data.elements) !== JSON.stringify(test.elements) ||
          JSON.stringify(data.models) !== JSON.stringify(test.models) ||
          JSON.stringify(data.properties) !== JSON.stringify(MANIFOLD_PROPERTIES)) return null;
      return { ...attempt, ...result, inputProof: current.inputs_sha256 };
    }
    return { ...attempt, ...result };
  }
  if (row.claim_type !== "AutoHypothesisEvaluation" || data.n_records !== result.evidence.length
      || row.evidence_ids !== JSON.stringify(result.evidence.map(recordEvidenceId))
      || JSON.stringify(data.metrics) !== JSON.stringify(result.metrics)) return null;
  return { ...attempt, verdict: result.verdict, metrics: result.metrics, n_records: result.evidence.length, descriptive_only: true };
}
