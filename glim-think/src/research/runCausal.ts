import { ELASTIC_PROPERTY_FILTER, isElasticUnit } from "./observedManifoldMatrix";
import { isContaminatedRecord } from "./recordValidation";

interface ElasticRow {
  element: string;
  potential_id: string;
  pair_style: string;
  property: string;
  reference: number;
  predicted: number;
  unit: string;
}

function pearson(data: ElasticRow[]): number | null {
  const n = data.length;
  if (n < 3) return null;
  // The rounded mean of repeated decimals (e.g. 101.1) can differ from
  // every observation. Check the actual columns before centering.
  if (data.every(r => r.reference === data[0].reference) ||
      data.every(r => r.predicted === data[0].predicted)) return null;
  const mx = data.reduce((s, r) => s + r.reference, 0) / n;
  const my = data.reduce((s, r) => s + r.predicted, 0) / n;
  let num = 0, dx = 0, dy = 0;
  for (const r of data) {
    const x = r.reference - mx;
    const y = r.predicted - my;
    num += x * y;
    dx += x ** 2;
    dy += y ** 2;
  }
  if (dx === 0 || dy === 0) return null;
  const r = num / Math.sqrt(dx * dy);
  return Number.isFinite(r) ? +r.toFixed(4) : null;
}

/** Screen the same observations for pooled and within-group correlations. */
export async function analyzeRunCausal(db: D1Database, {
  element, excludeStyles = [], onlyStyles = [],
}: { element?: string | null; excludeStyles?: string[]; onlyStyles?: string[] } = {}) {
  const conditions = [ELASTIC_PROPERTY_FILTER];
  const bindings: string[] = [];
  if (element) {
    conditions.push("element = ?");
    bindings.push(element);
  }
  // Bind each list as one value so long style lists fit D1's parameter limit.
  if (excludeStyles.length) {
    conditions.push("pair_style NOT IN (SELECT value FROM json_each(?))");
    bindings.push(JSON.stringify(excludeStyles.map(String)));
  }
  if (onlyStyles.length) {
    conditions.push("pair_style IN (SELECT value FROM json_each(?))");
    bindings.push(JSON.stringify(onlyStyles.map(String)));
  }

  const { results } = await db.prepare(
    `SELECT element, potential_id, pair_style, property, reference, predicted, unit
       FROM records WHERE ${conditions.join(" AND ")}
       ORDER BY element, potential_id, property, pair_style`,
  ).bind(...bindings).all<ElasticRow>();

  // One sample here is an observed stiffness component, not a full tensor.
  // Filter before checking identities. Never infer a missing value or unit.
  const cells = new Map<string, ElasticRow>();
  const references = new Map<string, number>();
  const seen = new Set<string>();
  const selection = { inputRecords: results.length, invalidRecords: 0, duplicates: 0 };
  let referenceConflict = false;
  let cellConflict = false;
  for (const row of results) {
    if (!row.element?.trim() || !row.potential_id?.trim() || !row.pair_style?.trim() ||
        !isElasticUnit(row.unit) || !Number.isFinite(row.predicted) || !Number.isFinite(row.reference) ||
        isContaminatedRecord(row)) {
      selection.invalidRecords++;
      continue;
    }
    const axis = JSON.stringify([row.element, row.property]);
    if (references.has(axis) && references.get(axis) !== row.reference) referenceConflict = true;
    references.set(axis, row.reference);
    const key = JSON.stringify([row.element, row.potential_id, row.property]);
    const observation = JSON.stringify([key, row.pair_style, row.reference, row.predicted]);
    if (seen.has(observation)) {
      selection.duplicates++;
      continue;
    }
    seen.add(observation);
    const prior = cells.get(key);
    if (!prior) cells.set(key, row);
    else if (prior.predicted !== row.predicted || prior.pair_style !== row.pair_style) cellConflict = true;
  }
  const conflict = referenceConflict ? "inconsistent_references" : cellConflict ? "conflicting_measurements" : null;
  const rows = conflict ? [] : [...cells.values()];
  const pooledCorrelation = pearson(rows);
  const error = conflict ?? (rows.length < 3 ? "insufficient_observations"
    : pooledCorrelation === null ? "undefined_correlation" : null);
  const byElement: Record<string, ElasticRow[]> = Object.create(null);
  const byStyle: Record<string, ElasticRow[]> = Object.create(null);
  for (const row of rows) {
    (byElement[row.element] ??= []).push(row);
    (byStyle[row.pair_style] ??= []).push(row);
  }
  const withinElement = Object.entries(byElement).map(([element, data]) => ({
    element, n: data.length, r: pearson(data),
  }));
  const withinPairStyle = Object.entries(byStyle).sort(([a], [b]) => a.localeCompare(b)).map(([pair_style, data]) => ({
    pair_style, n: data.length, r: pearson(data),
  }));
  // A reversal requires strictly opposite signs on the displayed numbers.
  // No between-element decision exists for a single or incomplete group set.
  const comparable = pooledCorrelation !== null && withinElement.length >= 2 && withinElement.every(w => w.r !== null);
  const simpsonsParadoxes = comparable ? withinElement
    .filter(w => w.r !== null && w.r * pooledCorrelation < 0)
    .map(w => ({ element: w.element, withinR: w.r, pooledR: pooledCorrelation })) : [];
  return {
    descriptiveOnly: true, selection, ...(error ? { error } : {}),
    pooledCorrelation, pooledN: rows.length, withinElement, withinPairStyle,
    simpsonsParadoxes, paradoxDetected: comparable ? simpsonsParadoxes.length > 0 : null,
  };
}
