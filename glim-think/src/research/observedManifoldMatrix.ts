/** Observed rows for the existing manifold consumer; no missing-value imputation. */
export const MANIFOLD_MATRIX_CONTRACT = "elastic-complete-cases-v3" as const;
export const MANIFOLD_PROPERTIES = ["C11", "C12", "C44"] as const;
export const MIN_COMPLETE_ROWS = 12;
// Static property names only. Both ledger paths should avoid transferring unrelated properties.
export const ELASTIC_PROPERTY_FILTER = `property IN ('${MANIFOLD_PROPERTIES.join("','")}')`;

/** Use the named screens' existing unit convention. Never infer or convert. */
export function isElasticUnit(unit: unknown): boolean {
  return typeof unit === "string" && unit.toLowerCase() === "gpa";
}

export interface ManifoldRecord {
  element: string;
  potential_label: string;
  potential_id?: string | null;
  property: string;
  reference: number;
  predicted: number;
  unit?: string;
}

export interface ManifoldSelection {
  contract: typeof MANIFOLD_MATRIX_CONTRACT;
  row_unit: "element-and-potential-identity";
  scaling: "relative-error-by-reference";
  input_record_count: number;
  input_row_count: number;
  complete_row_count: number;
  minimum_complete_rows: number;
  excluded_row_count: number;
  missing_cell_count: number;
  invalid_cell_count: number;
  invalid_unit_cell_count: number;
  conflicting_reference_count: number;
  conflicting_cell_count: number;
  duplicate_record_count: number;
  label_identity_row_count: number;
  properties: string[];
  centered_rank_ceiling: number;
}

export type ObservedMatrix =
  | { ok: false; error: string; selection?: ManifoldSelection }
  | { ok: true; errors: number[][]; included_indices: number[]; selection: ManifoldSelection };

/**
 * One row per element and supplied potential ID (label fallback is disclosed).
 * Identical repeated cells do not add samples. Conflicting cells exclude their row.
 * Selection counts and evidence start after the fixed elastic filter. Indices
 * refer to the original input. An explicit basis still requires matching inputs.
 * This establishes an observed matrix, not artifact independence or compatibility.
 */
export function buildObservedManifoldMatrix(records: readonly ManifoldRecord[], requiredProperties?: readonly string[]): ObservedMatrix {
  const properties: string[] = [...MANIFOLD_PROPERTIES];
  if (requiredProperties && (requiredProperties.length !== properties.length
    || !properties.every(p => requiredProperties.includes(p))
    || records.some(r => !properties.includes(r.property)))) {
    return { ok: false, error: "invalid_required_properties" };
  }
  const groups = new Map<string, { cells: Map<string, number[]>; labelIdentity: boolean }>();
  let recordCount = 0;
  for (const [index, r] of records.entries()) {
    if (!properties.includes(r.property)) continue;
    if (!r.element || !r.potential_label) return { ok: false, error: "missing_observation_identity" };
    recordCount++;
    const id = r.potential_id || r.potential_label;
    const key = JSON.stringify([r.element, r.potential_id ? "id" : "label", id]);
    if (!groups.has(key)) groups.set(key, { cells: new Map(), labelIdentity: !r.potential_id });
    const group = groups.get(key)!;
    const cell = group.cells.get(r.property) ?? [];
    cell.push(index);
    group.cells.set(r.property, cell);
  }
  const selection: ManifoldSelection = {
    contract: MANIFOLD_MATRIX_CONTRACT,
    row_unit: "element-and-potential-identity",
    scaling: "relative-error-by-reference",
    input_record_count: recordCount,
    input_row_count: groups.size,
    complete_row_count: 0,
    minimum_complete_rows: MIN_COMPLETE_ROWS,
    excluded_row_count: 0,
    missing_cell_count: 0,
    invalid_cell_count: 0,
    invalid_unit_cell_count: 0,
    conflicting_reference_count: 0,
    conflicting_cell_count: 0,
    duplicate_record_count: 0,
    label_identity_row_count: 0,
    properties,
    centered_rank_ceiling: 0,
  };
  const errors: number[][] = [];
  const included_indices: number[] = [];
  for (const [, group] of [...groups.entries()].sort(([a], [b]) => a.localeCompare(b))) {
    const row: number[] = [];
    const indices: number[] = [];
    let eligible = true;
    for (const property of properties) {
      const cell = group.cells.get(property);
      if (!cell) {
        selection.missing_cell_count++;
        eligible = false;
        continue;
      }
      selection.duplicate_record_count += cell.length - 1;
      const first = records[cell[0]];
      if (cell.some(i => !isElasticUnit(records[i].unit))) {
        selection.invalid_unit_cell_count++;
        selection.invalid_cell_count++;
        eligible = false;
        continue;
      }
      const valid = cell.every(i => {
        const r = records[i];
        return Number.isFinite(r.reference) && r.reference !== 0
          && Number.isFinite(r.predicted)
          && Number.isFinite((r.predicted - r.reference) / r.reference);
      });
      if (!valid) {
        selection.invalid_cell_count++;
        eligible = false;
        continue;
      }
      if (cell.some(i => records[i].reference !== first.reference
        || records[i].predicted !== first.predicted)) {
        selection.conflicting_cell_count++;
        eligible = false;
        continue;
      }
      row.push((first.predicted - first.reference) / first.reference);
      indices.push(...cell);
    }
    if (eligible) {
      errors.push(row);
      included_indices.push(...indices);
      if (group.labelIdentity) selection.label_identity_row_count++;
    }
  }
  selection.complete_row_count = errors.length;
  selection.excluded_row_count = selection.input_row_count - errors.length;
  selection.centered_rank_ceiling = Math.min(properties.length, Math.max(0, errors.length - 1));
  // A denominator belongs to an element and axis, not to a potential.
  // Only complete rows participate. Count each contested axis once and
  // abstain on the pool rather than choosing a preferred reference.
  const references = new Map<string, number>();
  const conflicts = new Set<string>();
  for (const index of included_indices) {
    const { element, property, reference } = records[index];
    const key = JSON.stringify([element, property]);
    if (references.has(key) && references.get(key) !== reference) conflicts.add(key);
    references.set(key, reference);
  }
  selection.conflicting_reference_count = conflicts.size;
  if (errors.length < MIN_COMPLETE_ROWS) {
    return { ok: false, error: "insufficient_complete_observations", selection };
  }
  if (conflicts.size) return { ok: false, error: "inconsistent_references", selection };
  if (!properties.some((_, j) => errors.some(row => row[j] !== errors[0][j]))) {
    return { ok: false, error: "no_observed_variation", selection };
  }
  return { ok: true, errors, included_indices, selection };
}

/**
 * Participation ratio of a supplied covariance matrix:
 * (tr C)^2 / tr(C^2) = (tr C)^2 / sum_ij C_ij^2 for symmetric C.
 * Off-diagonal terms are essential. Scaling avoids squaring large/small units.
 * This calculation does not establish that a source matrix is a valid covariance.
 */
export function covarianceParticipationRatio(cov: readonly (readonly number[])[]): number | null {
  const dim = cov.length;
  if (!dim || cov.some(row => row.length !== dim || row.some(x => !Number.isFinite(x)))) return null;
  const scale = Math.max(...cov.flatMap(row => [...row].map(Math.abs)));
  if (scale === 0) return null;
  let trace = 0;
  let frobeniusSquared = 0;
  for (let i = 0; i < dim; i++) {
    trace += cov[i][i] / scale;
    for (let j = 0; j < dim; j++) frobeniusSquared += (cov[i][j] / scale) ** 2;
  }
  const pr = trace ** 2 / frobeniusSquared;
  // Remove last-bit summation noise at exact rank boundaries (especially
  // the strict PR < 2 comparison) before reporting or thresholding.
  return trace > 0 && Number.isFinite(pr) && pr > 0 ? Number(pr.toPrecision(15)) : null;
}
