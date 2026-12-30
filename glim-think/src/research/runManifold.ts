import { ELASTIC_PROPERTY_FILTER, type ManifoldRecord, type ManifoldSelection } from "./observedManifoldMatrix";
import { analyzeElasticMatrix, type NoiseBaseline } from "./elasticManifold";
import { cleanRecordSqlPredicate } from "./recordValidation";

export interface RunManifoldResult {
  vectorCount: number;
  descriptiveOnly: true;
  error?: string;
  matrix?: ManifoldSelection;
  properties?: string[];
  means?: number[];
  covarianceMatrix?: number[][];
  topEigenvalue?: number | null;
  traceCovariance?: number;
  participationRatio?: number | null;
  hyperRibbon?: boolean;
  noiseBaseline?: NoiseBaseline;
  participationRatioMethod?: string;
  principalDirection?: number[] | null;
  principalDirectionMethod?: string;
}

/** Existing POST /run calculation. Selection counts start after the explicit property, element and style filters. */
export async function analyzeRunManifold(db: D1Database, opts: {
  element?: string | null; excludeStyles?: string[]; onlyStyles?: string[];
} = {}): Promise<RunManifoldResult> {
  const element = opts.element ?? null;
  const excludeStyles = opts.excludeStyles ?? [];
  const onlyStyles = opts.onlyStyles ?? [];
  const conditions = [ELASTIC_PROPERTY_FILTER, cleanRecordSqlPredicate()];
  const bindings: string[] = [];
  const bind = (value: string) => { bindings.push(value); return "?" + bindings.length; };
  if (element && element !== "all") conditions.push("element = " + bind(element));
  if (excludeStyles.length > 0) conditions.push("pair_style NOT IN (" + excludeStyles.map(bind).join(",") + ")");
  if (onlyStyles.length > 0) conditions.push("pair_style IN (" + onlyStyles.map(bind).join(",") + ")");
  const errorRows = await db.prepare(
    `SELECT element, potential_id, potential_label, property, reference, predicted, unit
     FROM records WHERE ${conditions.join(" AND ")}
     ORDER BY element, potential_id, property`
  ).bind(...bindings).all<ManifoldRecord>();

  // Keep the fixed elastic basis and each element/model identity.
  // Missing, invalid or conflicting observations cannot complete a vector.
  const observed = analyzeElasticMatrix(errorRows.results);
  if (!observed.ok) {
    return {
      error: observed.error,
      vectorCount: observed.selection?.complete_row_count ?? 0,
      matrix: observed.selection,
      descriptiveOnly: true,
    };
  }

  const { means, covariance: cov, selection: matrix, pr, noiseBaseline, hyperRibbon } = observed;
  const properties = matrix.properties;
  const traceC = cov.reduce((s, row, i) => s + row[i], 0);

  return {
    vectorCount: matrix.complete_row_count,
    matrix,
    properties,
    means,
    covarianceMatrix: cov,
    topEigenvalue: observed.eigenvalues[0],
    traceCovariance: traceC,
    participationRatio: pr,
    noiseBaseline,
    hyperRibbon,
    descriptiveOnly: true,
    participationRatioMethod: "trace-squared-over-full-covariance-frobenius-squared",
    principalDirection: observed.principalDirection,
    principalDirectionMethod: "symmetric Jacobi rotations, unavailable for tied leading modes",
  };
}
