// These three screens summarize ledger rows. Even a complete panel cannot
// identify a mechanism, validate model provenance or establish independence.
import { MANIFOLD_PROPERTIES } from "./observedManifoldMatrix";

const FCC = new Set(["Al", "Cu", "Ni", "Ag", "Au", "Pt", "Pd", "Pb"]);
export interface ScreenRow {
  record_id: string;
  element: string;
  potential_id: string;
  struct: string;
  reference: number;
  predicted: number;
  unit: string;
  timestamp: string | null;
}

export const screenColumns = "record_id, element, potential_id, reference, predicted, unit, timestamp";

export function screenIssues(rows: ScreenRow[], issues: Set<string>) {
  // Called once per axis. Never pool unlike references or implicitly weight
  // one potential more than once in a threshold decision. Preserve raw counts.
  const references = new Map<string, number>();
  const predictions = new Map<string, number>();
  for (const r of rows) {
    if (r.struct !== "bcc" && !FCC.has(r.element)) issues.add("unknown_structure");
    if (!r.potential_id?.trim()) issues.add("missing_identity");
    if (r.unit?.toLowerCase() !== "gpa" || !Number.isFinite(r.reference) || r.reference <= 0 ||
        !Number.isFinite(r.predicted)) issues.add("invalid_observation");
    if (references.has(r.element) && references.get(r.element) !== r.reference) {
      issues.add("inconsistent_references");
    }
    references.set(r.element, r.reference);
    const key = JSON.stringify([r.element, r.potential_id]);
    if (predictions.has(key)) {
      issues.add("repeated_identity");
      if (predictions.get(key) !== r.predicted) issues.add("conflicting_measurements");
    }
    predictions.set(key, r.predicted);
  }
}

export const round4 = (x: number) => Number.isFinite(x) ? Math.round(x * 10000) / 10000 : null;

export function axisMean(values: unknown[]) {
  if (values.length !== MANIFOLD_PROPERTIES.length ||
      !values.every((x): x is number => typeof x === "number" && Number.isFinite(x))) return null;
  return round4(values.reduce((a, b) => a + b, 0) / values.length);
}

// Decisions are reproducible from the published four-decimal summaries.
// Work in integer ticks so e.g. 0.7 − 0.4 meets an inclusive 0.30 cutoff.
export const ticks = (x: number) => Math.round(x * 10000);

export function describeScreen(issues: Set<string>, conditions: Record<string, boolean | null>) {
  const checks = Object.values(conditions);
  if (checks.includes(null)) issues.add("incomplete_or_undefined_statistic");
  const met = issues.size ? null : checks.every(Boolean);
  const screen_result = met === null ? "insufficient_data" : met ? "threshold_met" : "threshold_not_met";
  const verdict = met === null
    ? "Insufficient data for this descriptive screen."
    : "Descriptive conditions " + (met ? "met" : "not met") + " on the recorded rows.";
  return { met, report: { descriptive_only: true, screen_result, conditions, issues: [...issues].sort(), verdict } };
}
