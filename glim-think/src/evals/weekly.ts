import active from "../registry/active.json";
import { timingSafeEqual } from "../middleware/access";
import { WORKSPACE_PRIVATE_HEADERS } from "../middleware/workspaceAccess";
import type { Env } from "../types";

const agents = Object.keys(active).sort();
const week = 7 * 86400000;
const pageSize = 100;
const limit = 500;

// Only the unscoped initial heuristic written by agents/base.ts belongs in
// the prompt review. Match before limiting. Trace IDs stay in SQL. Repeated
// copies of a sample share the first ID, even across a page boundary.
// Canonicalize UTC seconds and milliseconds before comparing timestamps.
const page = `
  WITH eligible AS (
    SELECT id, trace_id, score, retry_count, action_taken, created_at,
           strftime('%Y-%m-%dT%H:%M:%fZ', created_at, '+0 days') AS stamp
      FROM evaluations
     WHERE agent_class = ?1 AND evaluator_name = 'self-eval.completeness'
       AND task_kind IS NULL AND span_id IS NULL
       AND action_taken IN ('accepted', 'retried', 'failed')
       AND typeof(trace_id) = 'text' AND length(trim(trace_id)) > 0
       AND typeof(score) IN ('real', 'integer') AND score BETWEEN 0 AND 1
       AND retry_count IN (0,1) AND id > 0 AND id <= ?2
       AND created_at >= substr(?3, 1, 19) AND created_at <= substr(?4, 1, 19) || 'Z'
  ), samples AS (
    SELECT min(id) AS first_id, stamp, score, retry_count
      FROM eligible
     WHERE stamp BETWEEN ?3 AND ?4
       AND (created_at = stamp OR created_at = substr(stamp, 1, 19) || 'Z')
     GROUP BY stamp, trace_id, score, retry_count, action_taken
  )
  SELECT first_id, stamp, score, retry_count
    FROM samples
   WHERE (stamp, first_id) < (?5, ?6)
   ORDER BY stamp DESC, first_id DESC LIMIT ?7`;

type Sample = { first_id: number; stamp: string; score: number; retry_count: number };

async function source(db: D1Database, agent: string, ceiling: number, now: number) {
  const end = new Date(now).toISOString();
  const start = new Date(now - week).toISOString();
  const result = { agent, status: "empty", samples: 0, belowHalf: 0, retries: 0, overflow: false };
  let before = new Date(now + 1).toISOString(), id = 0;
  // Read at most five pages per source, retaining one lookahead row.
  // Only the first page can need the previous week to distinguish stale
  // from empty. An older sample never contributes to this week's totals.
  for (let offset = 0; offset < limit; offset += pageSize) {
    const since = offset ? start : new Date(now - 2 * week).toISOString();
    const batch = await db.prepare(page).bind(agent, ceiling, since, end, before, id, pageSize + 1).all<Sample>();
    const rows = batch.results;
    if (!batch.success || !Array.isArray(rows) || rows.length > pageSize + 1) throw Error();
    for (const row of rows.slice(0, pageSize)) {
      if (!(row.stamp < before || (row.stamp === before && row.first_id < id)) ||
          !Number.isSafeInteger(row.first_id) || row.first_id < 1 || row.first_id > ceiling) throw Error();
      if (row.stamp < start) {
        if (!result.samples) result.status = "stale";
        return result;
      }
      before = row.stamp;
      id = row.first_id;
      result.status = "live";
      result.samples++;
      if (row.score < 0.5) result.belowHalf++;
      result.retries += row.retry_count;
    }
    if (rows.length <= pageSize || rows[pageSize].stamp < start) return result;
  }
  result.overflow = true;
  return result;
}

export async function weeklyEvidence(db: D1Database, now = Date.now()) {
  // No ensureSchema here. Missing storage is a failure, never a quiet week.
  // The high-water mark fences appends, including backdated ones. It cannot
  // provide snapshot isolation for edits or deletions between SELECTs.
  if (!agents.length || agents.length > 8) throw Error();
  const ceiling = await db.prepare("SELECT coalesce(max(id), 0) AS ceiling FROM evaluations").first<number>("ceiling");
  if (ceiling === null || !Number.isSafeInteger(ceiling) || ceiling < 0) throw Error();
  const groups = await Promise.all(agents.map(async agent => {
    try { return await source(db, agent, ceiling, now); }
    catch { return { agent, status: "unavailable" }; } // discard an incomplete source
  }));
  return { asOf: new Date(now).toISOString(), groups };
}

export async function weeklyResponse(request: Request, env: Env) {
  const headers = WORKSPACE_PRIVATE_HEADERS;
  const deny = (status: number) => new Response(null, { status, headers });
  const expected = env.INTERNAL_TASK_TOKEN?.trim();
  if (!expected || !timingSafeEqual(request.headers.get("X-Internal-Token") ?? "", expected)) return deny(403);
  if (new URL(request.url).search) return deny(400);
  // Release probes verify the protected handler without touching D1.
  if (request.method === "HEAD") return new Response(null, { status: 204,
    headers: { ...headers, "X-Rhizo-Weekly": "1", "X-Rhizo-Revision": env.COMMIT_SHA ?? "" } });
  if (request.method !== "GET") return deny(405);
  try {
    const report = await weeklyEvidence(env.LEDGER);
    if (report.groups.every(g => g.status === "unavailable")) return deny(503);
    return Response.json(report, { headers });
  } catch { return deny(503); }
}
