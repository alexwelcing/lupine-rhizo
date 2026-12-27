/** Shared by the standalone eval job and Worker. Do not import Node libraries. */
export const MANAGED_PRIMARY = "@cf/deepseek-ai/deepseek-v4.1-flash-1214";
const HOUR = 3_600_000;

export function completedHour(now = Date.now()) {
  const end = Math.floor(now / HOUR) * HOUR;
  return {
    sample_start: new Date(end - HOUR).toISOString(),
    sample_end: new Date(end).toISOString(),
  };
}

export function retiredModel(id: string): boolean {
  return /(?:^|[-@_.:/])minimax(?:ai)?(?:$|[-@_.:/])/i.test(id.trim());
}

export function measuredModel(id: string): boolean {
  if (id === MANAGED_PRIMARY) return true;
  return !!id.trim() && !id.includes("|") && !retiredModel(id) &&
    !/^(?:unknown$|workers-ai$|@cf\/)/i.test(id.trim());
}

/** Labels can come from experiment requests. Only first-party research call sites
 * set this marker. Check both when capturing and when consuming the KV window. */
export function productionGeneration(name: string, attrs: Readonly<Record<string, unknown>>) {
  return name === "ai.generateText" && attrs["ai.telemetry.metadata.productionSample"] === true &&
    /^(?:agent\.[\w.-]+|research\.(?:comprehend-paper|reason-on-hypothesis)|AutoDiary|DiaryDraft)$/
      .test(String(attrs["ai.telemetry.functionId"] ?? ""));
}

/** Omit unnamed stages, aborted tests and descriptive screens. Only resolved
 * verdicts carry a terminal outcome. Confidence and timing are independent. */
export function measuredLifecycleStage(name: string, attrs: Readonly<Record<string, unknown>>) {
  const test = attrs["hypothesis.test_name"];
  const stage = attrs["hypothesis.stage"];
  if (typeof test !== "string" || !test.trim() || test.trim().toLowerCase() === "unregistered" ||
      name !== "hypothesis." + stage) return null;
  if (stage === "verdict") {
    const outcome = attrs["hypothesis.outcome"];
    return attrs["hypothesis.resolved"] === true && (outcome === "confirmed" || outcome === "refuted")
      ? stage : null;
  }
  if (stage !== "formation" && stage !== "experiment_design") return null;
  const text = attrs[stage === "formation" ? "hypothesis.text" : "hypothesis.design"];
  return typeof text === "string" && text.trim() ? stage : null;
}

export interface CardDates {
  generated_at?: unknown;
  sample_start?: unknown;
  sample_end?: unknown;
  judge_model?: unknown;
}

function timestamp(value: unknown): number {
  return typeof value === "string" ? Date.parse(value) : NaN;
}

/** Older hourly jobs used the preceding rolling hour. Never refresh a
 * measurement by re-inserting the same record with a new timestamp. */
export function evidencePeriod(data: CardDates, createdAt: string, now: number, maxHours = 24) {
  const created = timestamp(createdAt);
  const generated = data.generated_at === undefined ? created : timestamp(data.generated_at);
  const legacy = data.sample_start === undefined && data.sample_end === undefined;
  const start = legacy ? generated - HOUR : timestamp(data.sample_start);
  const end = legacy ? generated : timestamp(data.sample_end);
  if (!(created <= now && generated <= created && end <= generated &&
        end >= now - maxHours * HOUR && end - start === HOUR)) return null;
  if (data.judge_model !== undefined && (typeof data.judge_model !== "string" ||
      !measuredModel(data.judge_model))) return null;
  return { start, end, judge: data.judge_model };
}

export function throughputScores(row: { claim_data: string; created_at: string }) {
  const data = JSON.parse(row.claim_data) as CardDates & {
    window?: string;
    scorecard?: Record<string, { n: number; mean_score?: number; pass_rate?: number }>;
  };
  const scores: Record<string, { score: number; n: number }> = {};
  if (!data?.scorecard || Array.isArray(data.scorecard) ||
      (data.window !== undefined && data.window !== "per_run") ||
      !evidencePeriod(data, row.created_at, Date.now())) return scores;
  for (const [name, cell] of Object.entries(data.scorecard)) {
    const score = cell?.mean_score ?? cell?.pass_rate;
    if (name.trim() && typeof score === "number" && score >= 0 && score <= 1 &&
        Number.isSafeInteger(cell.n) && cell.n > 0) scores[name] = { score, n: cell.n };
  }
  return scores;
}
