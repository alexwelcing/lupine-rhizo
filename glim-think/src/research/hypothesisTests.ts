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

export function hypothesisTest(h: { id: string; title: string }): HypothesisTest | undefined {
  const test = tests.get(h.id);
  return test?.title === h.title ? test : undefined;
}

/** Legacy confidence fields have no calibrated interpretation. Preserve
 * manual ledger entries and existing JSON shape without advertising scores. */
export function publicHypothesis<T extends { id: string; title: string }>(h: T) {
  return { ...h, confidence: null, test_name: hypothesisTest(h)?.name ?? null };
}

export const CLAIM_CONFIDENCE_SQL = `CASE WHEN claim_type IN (
  'AutoHypothesisEvaluation', 'HypothesisEvaluationAbstention', 'LiteratureGroundedReasoning'
) THEN NULL ELSE confidence END AS confidence`;

/** The versioned prefix enables a bounded primary-key lookup without
 * parsing every historical claim. Only registered IDs reach the lookup. */
export function testClaimPrefix(id: string) {
  return `auto_eval_v1_${id}_`;
}

/** Read only the latest attempt. An abstention supersedes an older measurement. */
export async function latestHypothesisTest(db: D1Database, h: { id: string; title: string }) {
  const test = hypothesisTest(h);
  if (!test) return null;
  const row = await db.prepare(
    `SELECT claim_id, created_at, claim_data FROM claims
      WHERE claim_id GLOB ? AND claim_type IN ('AutoHypothesisEvaluation', 'HypothesisEvaluationAbstention')
      ORDER BY created_at DESC, rowid DESC LIMIT 1`,
  ).bind(testClaimPrefix(h.id) + "*").first<{ claim_id: string; created_at: string; claim_data: string }>();
  if (!row) return null;
  let data: Record<string, unknown>;
  try { data = JSON.parse(row.claim_data); } catch { return null; }
  if (data?.hypothesis_id !== h.id || data.test_name !== test.name || data.descriptive_only !== true) return null;
  const attempt = { claim_id: row.claim_id, created_at: row.created_at, verdict: data.verdict };
  if (data.verdict === "insufficient_data" && typeof data.reason === "string") {
    return { ...attempt, reason: data.reason };
  }
  if (data.verdict !== "measured" || typeof data.n_records !== "number" || data.n_records <= 0
      || !data.metrics || typeof data.metrics !== "object" || Array.isArray(data.metrics)) return null;
  const values = Object.values(data.metrics);
  if (!values.some(Number.isFinite) || !values.every(v => Number.isFinite(v) || typeof v === "boolean")) return null;
  return { ...attempt, metrics: data.metrics, n_records: data.n_records, descriptive_only: true };
}
