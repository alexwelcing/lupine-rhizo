import { evidencePeriod, measuredModel } from "./evidence.js";

/** The dashboard feed omits claim_data. Read the evaluation harness's D1 claims. */
export interface EvalClaim {
  claim_id: string;
  claim_type: "ModelScorecard" | "ScienceThroughput";
  agent_id: string;
  claim_data: string;
  created_at: string;
}

export async function readEvalClaims(worker: string, type: EvalClaim["claim_type"]): Promise<EvalClaim[]> {
  const url = new URL("/claims", worker);
  url.searchParams.set("claim_type", type);
  url.searchParams.set("agent_id", "agent_eval_harness");
  // ModelScorecard also includes A/B experiments interleaved with hourly runs.
  url.searchParams.set("limit", type === "ModelScorecard" ? "20" : "1");
  const response = await fetch(url, { redirect: "error", signal: AbortSignal.timeout(15_000) });
  if (!response.ok) throw new Error(`GET /claims returned HTTP ${response.status}`);
  const body = await response.json() as { claims?: EvalClaim[] };
  if (!Array.isArray(body.claims)) throw new Error("GET /claims did not return claims");
  return body.claims.filter(r => r.agent_id === "agent_eval_harness" && r.claim_type === type);
}

/** /claims/ingest returns HTTP 200 even when D1 rejected individual rows. */
export async function persistEvalClaim(worker: string, token: string, claim: EvalClaim): Promise<void> {
  const response = await fetch(new URL("/claims/ingest", worker), {
    method: "POST",
    redirect: "error",
    signal: AbortSignal.timeout(15_000),
    headers: { "Content-Type": "application/json", "X-Internal-Token": token },
    body: JSON.stringify({ claims: [claim] }),
  });
  if (!response.ok) throw new Error(`${claim.claim_type} write returned HTTP ${response.status}`);
  const result = await response.json() as { ingested?: number; errors?: unknown[] };
  if (result.ingested !== 1 || !Array.isArray(result.errors) || result.errors.length) {
    throw new Error(`Worker did not confirm ${claim.claim_type} ingestion`);
  }
}

interface Comparison {
  model: string;
  previous: number;
  current: number;
  delta: number;
  regressed: boolean;
}

type GateResult =
  | { status: "inconclusive"; reason: string }
  | { status: "pass" | "regression"; comparisons: Comparison[]; previousAt: string; currentAt: string };

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function validCell(value: unknown): value is { n: number; pass_rate: number } {
  return isRecord(value) && typeof value.n === "number" && Number.isSafeInteger(value.n) &&
    value.n > 0 && typeof value.pass_rate === "number" && value.pass_rate >= 0 && value.pass_rate <= 1;
}

/** Compare consecutive production runs, never A/B means or duplicate model|agent buckets. */
export function compareScorecards(
  claims: EvalClaim[],
  { threshold, expectedId, expectedEnd, now = Date.now() }: { threshold: number; expectedId?: string; expectedEnd?: string; now?: number },
): GateResult {
  if (!Number.isFinite(threshold) || threshold < 0 || threshold > 1) {
    return { status: "inconclusive", reason: "Regression threshold must be between 0 and 1." };
  }
  const runs: { id: string; start: number; end: number; judge?: string; scores: Record<string, unknown> }[] = [];
  // /claims orders by created_at DESC. Never silently substitute an older pair for a broken run.
  for (const row of claims) {
    if (row.claim_type !== "ModelScorecard" || row.agent_id !== "agent_eval_harness") continue;
    let data: unknown;
    try {
      data = JSON.parse(row.claim_data);
    } catch {
      return { status: "inconclusive", reason: "Invalid ModelScorecard JSON." };
    }
    if (isRecord(data) && data.window === "experiment") continue;
    if (!isRecord(data) || (data.window !== undefined && data.window !== "per_run") ||
        !isRecord(data.scorecard) || !row.claim_id?.trim()) {
      return { status: "inconclusive", reason: "Malformed production scorecard." };
    }
    const period = evidencePeriod(data, row.created_at, now);
    if (!period) {
      return { status: "inconclusive", reason: "Need valid hourly scorecards from the last 24 hours." };
    }
    // Read-only monitoring has no run ID. Require an explicitly measured,
    // attributed and aligned period, never legacy rolling-window estimates.
    if (expectedEnd && (!period.judge || data.window !== "per_run" ||
        (runs.length === 0 && data.sample_end !== expectedEnd) ||
        typeof data.sample_start !== "string" || typeof data.sample_end !== "string" ||
        period.end % 3_600_000 !== 0)) {
      return { status: "inconclusive", reason: "Need a judged scorecard for the latest closed UTC hour and a comparable baseline." };
    }
    runs.push({ id: row.claim_id, ...period, scores: data.scorecard });
    if (runs.length === 2) break;
  }
  if (runs.length < 2) {
    return { status: "inconclusive", reason: `Found ${runs.length} production scorecard(s), need two.` };
  }
  const [current, previous] = runs;
  if (expectedId && current.id !== expectedId) {
    return { status: "inconclusive", reason: "The latest scorecard does not belong to this eval run." };
  }
  if (current.id === previous.id || current.start < previous.end) {
    return { status: "inconclusive", reason: "Need two distinct, non-overlapping production hours." };
  }
  if (current.judge !== previous.judge) {
    return { status: "inconclusive", reason: "The scorecards used different evaluation models." };
  }

  const comparisons: Comparison[] = [];
  for (const [model, cur] of Object.entries(current.scores)) {
    if (!measuredModel(model)) continue;
    const prev = previous.scores[model];
    if (!isRecord(cur) || !isRecord(prev)) continue;
    const names = Object.keys(cur).filter(name => name.trim());
    if (!names.length || names.length !== Object.keys(prev).length) continue;
    // A different evaluator mix can shift the mean even if no score changed.
    const curCells = names.map(name => cur[name]);
    const prevCells = names.map(name => prev[name]);
    if (!curCells.every(validCell) || !prevCells.every(validCell)) continue;
    const curMean = curCells.reduce((sum, cell) => sum + cell.pass_rate, 0) / names.length;
    const prevMean = prevCells.reduce((sum, cell) => sum + cell.pass_rate, 0) / names.length;
    const delta = curMean - prevMean;
    comparisons.push({
      model, previous: prevMean, current: curMean, delta,
      regressed: delta < -threshold - Number.EPSILON,
    });
  }
  if (!comparisons.length) {
    return { status: "inconclusive", reason: "No shared model with matching evaluators and measured pass rates." };
  }
  return {
    status: comparisons.some(c => c.regressed) ? "regression" : "pass",
    comparisons, previousAt: new Date(previous.end).toISOString(), currentAt: new Date(current.end).toISOString(),
  };
}
