import { timingSafeEqual } from "../middleware/access";
import { WORKSPACE_PRIVATE_HEADERS } from "../middleware/workspaceAccess";
import type { Env } from "../types";
import type { ResearchJobRow, ResearchTaskKind } from "./queue";
import { canonicalRecurringClaimId } from "./recurringClaims";
import { fingerprint, identity, inspection } from "./jobManifest";

// #235 deployment 52156073996. Keep both boundary seconds in the
// uncertain interval. One runner's read-back cannot date a retry.
const rollout = {
  uploadSecond: "2026-12-27T18:59:30.000Z",
  lastMismatchSecond: "2026-12-27T18:59:33.000Z",
  firstMatchSecond: "2026-12-27T18:59:39.000Z",
};
const kinds: ResearchTaskKind[] = [
  "round", "literature", "evaluate", "broadcast", "claim-image", "claim-audio",
  "manifold_analysis", "causal_screen", "causal_structure_property", "causal_structure_scalefree",
  "causal_data_integrity", "data_purge", "corpus_audit", "multiproperty_seed",
  "model_geometry_distill", "mlip_cell_run",
];
const outcomes = ["pending", "success", "failed", "duplicate"];
const take = 8;
const windowSize = 128;
const span = "rowid AS ref, kind, outcome, attempts, enqueued_at, started_at, finished_at";
type Receipt = Pick<ResearchJobRow, "kind" | "outcome" | "attempts" | "enqueued_at" | "started_at" | "finished_at"> & { ref: number };
type Job = Receipt & { job_id: string | null; dedup_key: string | null; intent: string | null; stored?: string | null };

// Linkage queries and routine status inspect only the required dimensions.
// The opt-in export separately hashes bounded stored bytes inside the Worker.
const intent = `CASE WHEN kind IN ('round','causal_screen','manifold_analysis','claim-image','claim-audio','mlip_cell_run')
  AND length(CAST(payload AS BLOB)) <= 16384 AND json_valid(payload)
  THEN CASE WHEN json_extract(payload, '$.kind') = kind
    AND json_extract(payload, '$.dedup_key') = dedup_key AND json_extract(payload, '$.enqueued_at') = enqueued_at
  THEN json_object('element',json_extract(payload,'$.element'), 'family',json_extract(payload,'$.family'),
    'analyses',json_extract(payload,'$.analysis_types'), 'grouping',json_extract(payload,'$.grouping'),
    'claim',json_extract(payload,'$.claim_id'), 'campaign',json_extract(payload,'$.campaign_id'),
    'run',json_extract(payload,'$.run_id'), 'cell',json_extract(payload,'$.cell_id'),
    'row',json_extract(payload,'$.row_id'), 'model',json_extract(payload,'$.mlip_id'),
    'variant',json_extract(payload,'$.variant_id')) END END AS intent`;

function utc(raw: unknown) {
  if (typeof raw !== "string" || !/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d{3})?Z$/.test(raw)) return null;
  const stamp = raw.length === 20 ? raw.slice(0, -1) + ".000Z" : raw;
  return Number.isFinite(Date.parse(stamp)) && new Date(stamp).toISOString() === stamp ? stamp : null;
}
const cohort = (time: string | null) => !time ? "unknown" : time < rollout.uploadSecond ? "before_upload" :
  Date.parse(time) < Date.parse(rollout.firstMatchSecond) + 1000 ? "rollout_window" : "after_first_match";
const positive = (n: number) => Number.isSafeInteger(n) && n > 0;
const tag = (v: unknown): v is string => typeof v === "string" && /^[a-zA-Z0-9_:.+-]{1,180}$/.test(v);

export function receipt(row: Receipt) {
  const enqueued = utc(row.enqueued_at), started = utc(row.started_at), finished = utc(row.finished_at);
  const attempts = Number.isSafeInteger(row.attempts) && row.attempts >= 0 ? row.attempts : null;
  const outcome = outcomes.includes(row.outcome) ? row.outcome : "unknown";
  const began = attempts !== null && attempts > 0 && started && enqueued && started >= enqueued;
  const unstarted = row.started_at === null && attempts === 0;
  let phase = "inconsistent";
  if (enqueued && (unstarted || began)) {
    if (outcome === "pending" && row.finished_at === null) phase = began ? "started_pending" : "reservation_only";
    if (finished && finished >= (started ?? enqueued)) {
      if (outcome === "success" && began) phase = "success_recorded";
      if (outcome === "failed") phase = began ? "failure_recorded" : "failure_without_start";
      if (outcome === "duplicate") phase = "duplicate_recorded";
    }
  }
  return { ref: row.ref, outcome, phase, enqueued, started, finished, attempts,
    enqueueCohort: cohort(enqueued), firstStartCohort: cohort(started) };
}

async function rows<T>(query: D1PreparedStatement) {
  const result = await query.all<T>();
  if (!result.success || !Array.isArray(result.results) || result.results.length > take + 1 ||
      result.results.some(r => !positive((r as Receipt).ref))) throw Error();
  return result.results;
}

// The producer deduplicates across kinds. An arbitrary caller can reuse a
// key, so even a subsequent same-kind success never resolves this job.
async function reservations(db: D1Database, job: Job, ceiling: number) {
  if (!job.dedup_key) return { coverage: "unknown" };
  const found = await rows<Receipt>(db.prepare(`SELECT ${span} FROM research_jobs
    WHERE dedup_key = ? AND outcome != 'failed' AND rowid <= ?
    ORDER BY outcome, rowid LIMIT ?`).bind(job.dedup_key, ceiling, take + 1));
  const sample = found.slice(0, take);
  const success = sample.find(peer => peer.ref > job.ref && peer.kind === job.kind &&
    receipt(peer).phase === "success_recorded");
  return { coverage: found.length > take ? "truncated" : "complete", wouldDeduplicateWithinFence: found.length > 0,
    nonFailedRefs: sample.map(peer => peer.ref), laterInsertedSameKindSuccessRef: success?.ref ?? null };
}

async function artifact(env: Env, job: Job, ceiling: number, manifest: boolean) {
  const db = env.LEDGER;
  if (!["round", "claim-image", "claim-audio", "mlip_cell_run", "manifold_analysis"].includes(job.kind))
    return { relation: "no_direct_link" };
  const task = job.intent && JSON.parse(job.intent);
  const unknown = { relation: "unverifiable" };
  if (!task || !job.job_id) return unknown;
  if (job.kind === "round") {
    const requested = task.analyses ?? ["manifold", "causal"];
    if (!tag(task.element) || !Array.isArray(requested) || !requested.length ||
        !requested.every(a => a === "manifold" || a === "causal")) return unknown;
    const children = [];
    for (const analysis of new Set(requested)) {
      const manifold = analysis === "manifold";
      const key = manifold ? `round-manifold:${task.element}:${job.job_id}` : `round-causal:element:${job.job_id}`;
      const kind = manifold ? "manifold_analysis" : "causal_screen";
      const matches = await rows<Receipt & { intent: string | null }>(db.prepare(`SELECT ${span}, ${intent}
        FROM research_jobs WHERE dedup_key = ? AND kind = ? AND rowid > ? AND rowid <= ?
        ORDER BY rowid LIMIT ?`).bind(key, kind, job.ref, ceiling, take + 1));
      const refs = matches.slice(0, take).map(child => {
        const data = child.intent && JSON.parse(child.intent);
        const consistent = data && (manifold ? data.element === task.element : data.grouping === "element");
        return { ref: child.ref, phase: consistent ? receipt(child).phase : "unverifiable" };
      });
      children.push({ kind, refs, truncated: matches.length > take });
    }
    return { relation: "parent_key_matches", children };
  }
  if (job.kind === "mlip_cell_run") {
    if (![task.campaign, task.cell, task.row, task.model, task.variant].every(tag) ||
        task.campaign !== task.run || job.dedup_key !== `mlip-campaign:${task.campaign}:${task.cell}`) return unknown;
    // recordMlipCampaignResult can retain prior fields with COALESCE. This
    // describes what is present on the linked cell, never a job's authorship.
    const cell = await db.prepare(`SELECT status,
      typeof(accuracy_score) IN ('integer','real') AND length(trim(accuracy_unit)) > 0 AS accuracy,
      typeof(speed_score) IN ('integer','real') AND length(trim(speed_unit)) > 0 AS speed
      FROM mlip_campaign_cells WHERE cell_id=? AND campaign_id=? AND job_id=?
      AND row_id=? AND mlip_id=? AND variant_id=?`)
      .bind(task.cell, task.campaign, job.job_id, task.row, task.model, task.variant)
      .first<{ status: string; accuracy: number; speed: number }>();
    if (!cell) return { relation: "no_exact_cell_match" };
    return { relation: "linked_cell_snapshot", status: ["queued", "enqueued", "running", "completed", "failed", "retired"]
      .includes(cell.status) ? cell.status : "unknown", accuracyWithUnit: cell.accuracy === 1, speedWithUnit: cell.speed === 1 };
  }
  if (job.kind === "manifold_analysis") {
    // Pair styles such as eam/alloy are exact DB dimensions. The canonical
    // ID encoder escapes the slash. Keep the stricter R2 key check below.
    const family = task.family ?? "all";
    if (!tag(task.element) || typeof family !== "string" || !family.trim() || family.length > 180) return unknown;
    const id = canonicalRecurringClaimId("ManifoldAnalysis", { element: task.element, family });
    const state = await db.prepare(`SELECT json_type(claim_data,'$.current_state.canonical') AS flag,
      json_array_length(evidence_ids) AS n
      ${manifest ? ", CASE WHEN json_type(evidence_ids)='array' AND length(CAST(evidence_ids AS BLOB)) <= 16384 THEN evidence_ids END AS ids" : ""}
      FROM claims WHERE claim_id=? AND claim_type='ManifoldAnalysis'
      AND json_extract(claim_data,'$.current_state.dimensions.element')=?
      AND json_extract(claim_data,'$.current_state.dimensions.family')=?`)
      .bind(id, task.element, family).first<{flag: string; n: number; ids?: string}>();
    return { relation: "same_dimensions_only",
      ...(manifest ? { referenceListSha256: await fingerprint(state?.ids ?? null) } : {}),
      state: !state ? "no_match" : state.flag === "false" ? "withdrawn"
      : state.flag === "true" && state.n > 0 ? "canonical_with_references" : "unverified" };
  }
  if (!tag(task.claim)) return unknown;
  const image = job.kind === "claim-image";
  const key = image ? `claim-images/${task.claim}.png` : `claim-audio/${task.claim}.wav`;
  const [link, object] = await Promise.all([
    db.prepare("SELECT json_extract(claim_data, ?) = ? AS linked FROM claims WHERE claim_id=?")
      .bind(image ? "$.image_key" : "$.audio_key", key, task.claim).first<{ linked: number }>().catch(() => undefined),
    env.ARTIFACTS?.head(key).catch(() => undefined),
  ]);
  return { relation: "same_claim_path_only",
    ...(manifest ? { objectVersionSha256: await fingerprint(object?.version ?? null) } : {}),
    claim: link === undefined ? "unavailable" : !link ? "absent" : link.linked === 1 ? "linked" : "unlinked",
    object: object === undefined ? "unavailable" : !object ? "absent" : object.size > 0 ? "nonempty" : "empty" };
}

function selection(url: URL) {
  const p = url.searchParams;
  for (const key of p.keys()) if (!["row", "kind", "outcome", "cursor"].includes(key) || p.getAll(key).length !== 1) return;
  if (p.has("row")) {
    const row = Number(p.get("row"));
    if (!positive(row) || String(row) !== p.get("row") || [...p].length !== 1) return;
    return { row, after: row - 1, kind: null, outcome: null };
  }
  const kind = p.get("kind") as ResearchTaskKind | null, outcome = p.get("outcome");
  if ((kind !== null && !kinds.includes(kind)) || (outcome !== null && !outcomes.includes(outcome))) return;
  const scope = `v1.${kind ?? "all"}.${outcome ?? "all"}`;
  if (!p.has("cursor")) return { kind, outcome, scope, after: 0 };
  const cursor = p.get("cursor")!;
  const [cap, after] = cursor.split(".").slice(3).map(Number);
  if (!positive(cap) || !positive(after) || after >= cap || cursor !== `${scope}.${cap}.${after}`) return;
  return { kind, outcome, scope, cap, after };
}

export async function jobStatus(request: Request, env: Env) {
  const headers = WORKSPACE_PRIVATE_HEADERS;
  const deny = (status: number) => new Response(null, { status, headers });
  const expected = env.INTERNAL_TASK_TOKEN?.trim();
  if (!expected || !timingSafeEqual(request.headers.get("X-Internal-Token") ?? "", expected)) return deny(403);
  const url = new URL(request.url);
  const id = request.headers.get("X-Rhizo-Job-Id");
  const mode = request.headers.get("X-Rhizo-Job-Manifest");
  const cursor = request.headers.get("X-Rhizo-Job-After");
  const manifest = mode === "1";
  if (!manifest && (mode !== null || cursor !== null)) return deny(400);
  if (manifest) {
    if (request.headers.has("Origin") || request.headers.has("Sec-Fetch-Site")) return deny(403);
    if (id !== null || (request.method === "HEAD" && cursor !== null)) return deny(400);
    if (!/^[a-f0-9]{40}$/.test(env.COMMIT_SHA ?? "")) return deny(503);
  }
  if (id !== null && (url.search || !/^job-[a-z_-]{1,48}-\d{13}-[a-z0-9]{1,6}$/.test(id))) return deny(400);
  if (request.method === "HEAD" && !url.search && !id) return new Response(null, { status: 204,
    headers: { ...headers, "X-Rhizo-Job-Status": "1", "X-Rhizo-Revision": env.COMMIT_SHA ?? "",
      ...(manifest ? { "X-Rhizo-Job-Manifest": "1" } : {}) } });
  if (request.method !== "GET") return deny(405);
  const filter = selection(url);
  if (!filter) return deny(400);
  try {
    if (manifest) {
      // The only continuation in this mode is the signed header. Reject
      // mixed, duplicated, escaped or silently ignored query parameters.
      const query = new URLSearchParams();
      if (filter.kind) query.set("kind", filter.kind);
      if (filter.outcome) query.set("outcome", filter.outcome);
      if (url.search !== (query.toString() ? "?" + query : "")) return deny(400);
    }
    const report = manifest ? await inspection(expected, url.origin, env.COMMIT_SHA!, filter) : null;
    const position = report ? await report.resume(cursor) : filter;
    if (!position) return deny(400);
    const readAt = new Date().toISOString();
    const db = env.LEDGER;
    const max = await db.prepare("SELECT coalesce(max(rowid),0) AS n FROM research_jobs").first<number>("n");
    if (max === null || !Number.isSafeInteger(max) || max < 0) return deny(503);
    const ceiling = position.cap ?? max;
    if (ceiling > max) return deny(409);
    if (filter.row && filter.row > ceiling) return deny(404);
    const end = filter.row ?? Math.min(position.after + windowSize, ceiling);
    // Only an authenticated manifest reads bounded intent bytes for hashing.
    // The ordinary status projection still never selects a full task.
    const select = `SELECT ${span},
      CASE WHEN typeof(job_id)='text' AND length(CAST(job_id AS BLOB)) BETWEEN 1 AND 256 THEN job_id END AS job_id,
      CASE WHEN typeof(dedup_key)='text' AND length(CAST(dedup_key AS BLOB)) BETWEEN 1 AND 1024 THEN dedup_key END AS dedup_key,
      ${manifest ? "CASE WHEN typeof(payload)='text' AND length(CAST(payload AS BLOB)) BETWEEN 1 AND 16384 THEN payload END AS stored," : ""}
      ${intent} FROM research_jobs`;
    const page = await rows<Job>(id
      ? db.prepare(select + " WHERE job_id = ? AND rowid <= ? LIMIT 1").bind(id, ceiling)
      : db.prepare(select + `
      WHERE rowid > ? AND rowid <= ? AND (? IS NULL OR kind = ?) AND (? IS NULL OR outcome = ?)
      ORDER BY rowid LIMIT ?`).bind(position.after, end, filter.kind, filter.kind, filter.outcome, filter.outcome, take + 1));
    if ((id || filter.row) && !page.length) return deny(404);
    const through = id ? page[0].ref : page.length > take ? page[take - 1].ref : end;
    const jobs = await Promise.all(page.slice(0, take).map(async job => {
      const kind = kinds.includes(job.kind as ResearchTaskKind) ? job.kind : "unknown";
      const extra = manifest ? await identity(job, kind) : null;
      const [dedup, evidence] = await Promise.all([
        reservations(db, job, ceiling).catch(() => ({ coverage: "unavailable" })),
        extra && extra.envelope !== "matches" ? { relation: "unverifiable" } :
          artifact(env, job, ceiling, manifest).catch(() => ({ relation: "unavailable" })),
      ]);
      const completionScope = kind === "round" ? "fanout" :
        ["mlip_cell_run", "model_geometry_distill"].includes(kind) ? "dispatch" : "handler";
      return { ...receipt(job), kind, jobIdSha256: await fingerprint(job.job_id), ...extra, completionScope, dedup, evidence };
    }));
    if (report) return Response.json(await report.seal(position, readAt, { ceiling, through, rollout, jobs }),
      { headers: { ...headers, "X-Rhizo-Job-Manifest": "1", "X-Rhizo-Revision": env.COMMIT_SHA!,
        "Content-Disposition": "attachment; filename=job-manifest.json" } });
    return Response.json({ readAt, rollout, pendingCause: "unknown", ceiling, through,
      nextCursor: !id && !filter.row && through < ceiling ? `${filter.scope}.${ceiling}.${through}` : null, jobs }, { headers });
  } catch { return deny(503); }
}
