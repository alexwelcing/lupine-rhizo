import type { Env, LiteratureSource } from "../types";
import { ALL_SOURCES, isLiteratureSource, searchLiterature } from "./index";

type Deadlines = Partial<Record<LiteratureSource, number>>;
type SearchJob = { job_id?: string; query: string; max?: number; sources?: string[] };

/** Persist only the requested source names, safe failure categories and
 * eligibility times. The original queue payload and dedup key are immutable. */
export class LiteratureRetry extends Error {
  constructor(readonly delaySeconds: number, errors: object, retryAt: Deadlines) {
    super(JSON.stringify({ reason: "Literature search failed", errors, retryAt }));
  }
}

async function retryWindow(env: Env, jobId: string): Promise<Deadlines | null> {
  const row = await env.LEDGER.prepare("SELECT error FROM research_jobs WHERE job_id=?1")
    .bind(jobId).first<{ error: string | null }>();
  if (!row?.error) return null;
  try {
    const prior = JSON.parse(row.error);
    if (prior.reason === "Literature search failed" && prior.retryAt && typeof prior.retryAt === "object") {
      return prior.retryAt;
    }
  } catch { /* Pre-deployment errors are plain text. */ }
  return null;
}

export async function queuedSearch(env: Env, task: SearchJob, attempt: number, finalNext: boolean) {
  const requested = task.sources?.length ? [...new Set(task.sources.filter(isLiteratureSource))] : [...ALL_SOURCES];
  if (!requested.length || !task.query.trim()) throw new Error("Invalid literature query or sources");
  const previous = attempt > 1 && task.job_id ? await retryWindow(env, task.job_id) : null;
  const sources: LiteratureSource[] = [];
  const retryAt: Deadlines = {};
  const now = Date.now();
  for (const source of requested) {
    // Only retry a source which previously returned a transient failure.
    const deadline = previous?.[source];
    if (previous && !Number.isFinite(deadline)) continue;
    if (deadline && deadline > now) retryAt[source] = deadline;
    else sources.push(source);
  }
  const errors: Partial<Record<LiteratureSource, string>> = {};
  if (sources.length) {
    const result = await searchLiterature(env, task.query, { max: task.max ?? 10, sources });
    // A real response with no hits is a successful search.
    if (sources.some(source => !result.errors[source])) return;
    for (const source of sources) {
      errors[source] = result.errors[source];
      const delay = result.retryAfterSeconds?.[source];
      if (delay) retryAt[source] = Date.now() + delay * 1000;
    }
  }
  const deadlines = Object.values(retryAt);
  // Try an available sibling first. Reserve the last attempt until all
  // recovering providers are eligible, including those with long Retry-After.
  const next = finalNext ? Math.max(...deadlines) : Math.min(...deadlines);
  const seconds = Math.min(43_200, Math.max(30, Math.ceil((next - Date.now()) / 1000)));
  throw new LiteratureRetry(deadlines.length ? seconds : 0, errors, retryAt);
}
