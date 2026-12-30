/**
 * Phoenix Cloud REST client for the eval runner.
 *
 * `@arizeai/phoenix-client` (getSpans / logSpanAnnotations) issues requests
 * that 301→HTML against space-scoped Phoenix Cloud URLs (`…/s/<space>`), so
 * the runner silently found "0 spans" and never wrote annotations. The plain
 * REST API works with `Authorization: Bearer <key>`:
 *   GET  /v1/projects/{project}/spans?limit=&sort=-start_time
 *   POST /v1/span_annotations            { data: [ … ] }
 *
 * This module is the single source of truth for Phoenix I/O in evals/.
 */

export class PhoenixResponseError extends Error {}

function apiBase(): string {
  const e = (process.env.PHOENIX_ENDPOINT?.trim() || process.env.PHOENIX_COLLECTOR_ENDPOINT?.trim())
    ?.replace(/^['"]|['"]$/g, "");
  if (!e) throw new Error("PHOENIX_COLLECTOR_ENDPOINT must be set");
  return e.replace(/\/$/, "").replace(/\/v1\/traces$/, "");
}

function project(): string {
  return process.env.PHOENIX_PROJECT_NAME || "glim-think";
}

function authHeaders(json = false): Record<string, string> {
  const key = process.env.PHOENIX_API_KEY?.trim().replace(/^['"]|['"]$/g, "");
  if (!key) throw new Error("PHOENIX_API_KEY not set");
  // Explicit Node identity avoids HTML redirects (Arize Phoenix #13742).
  return {
    "User-Agent": "node",
    Authorization: `Bearer ${key}`,
    accept: "application/json",
    ...(json ? { "content-type": "application/json" } : {}),
  };
}

export interface PhoenixSpan {
  id: string;
  name: string;
  span_kind: string;
  span_id: string;
  trace_id: string;
  start_time: string;
  end_time: string;
  attributes: Record<string, unknown>;
}

/**
 * Fetch spans newest-first, optionally only spans starting in [since, until)
 * (ISO string). Paginates until the window is covered or `max` is reached.
 */
export async function fetchProjectSpans(
  opts: { max?: number; since?: string; until?: string } = {},
): Promise<PhoenixSpan[]> {
  const max = opts.max ?? 500;
  const out: PhoenixSpan[] = [];
  const since = opts.since ? Date.parse(opts.since) : -Infinity;
  const until = opts.until ? Date.parse(opts.until) : Date.now();
  if (!(since < until)) throw new Error("Invalid Phoenix time window");
  const seen = new Set<string>();
  let cursor: string | null = null;

  while (out.length < max) {
    const u = new URL(`${apiBase()}/v1/projects/${encodeURIComponent(project())}/spans`);
    u.searchParams.set("limit", String(Math.min(100, max - out.length)));
    if (opts.since) u.searchParams.set("start_time", new Date(since).toISOString());
    if (opts.until) u.searchParams.set("end_time", new Date(until).toISOString());
    if (cursor) u.searchParams.set("cursor", cursor);

    const r = await fetch(u, { headers: authHeaders(), redirect: "manual", signal: AbortSignal.timeout(30_000) });
    if (!r.ok) {
      const location = r.headers.get("location") ?? "";
      const redirect = r.status >= 300 && r.status < 400
        ? (/\/(login|sign-in|auth)\b/i.test(location) ? " sign-in redirect" : " redirect") : "";
      throw new PhoenixResponseError(`Phoenix spans REST ${r.status}${redirect}`);
    }
    if (!r.headers.get("content-type")?.toLowerCase().includes("application/json")) {
      throw new PhoenixResponseError("Phoenix spans REST non-JSON response");
    }
    const j = (await r.json().catch(() => null)) as {
      data?: Array<Record<string, unknown>>;
      next_cursor?: string | null;
    } | null;
    if (!Array.isArray(j?.data)) throw new PhoenixResponseError("Phoenix spans REST invalid page");
    const batch = j.data;
    if (batch.length === 0) break;

    let reachedWindow = false;
    for (const s of batch) {
      const ctx = (s.context as { span_id?: string; trace_id?: string }) ?? {};
      const start = String(s.start_time ?? "");
      const started = Date.parse(start);
      if (!Number.isFinite(started) || started >= until) continue;
      if (started < since) {
        reachedWindow = true;
        continue;
      }
      const id = String(ctx.span_id ?? s.span_id ?? s.id ?? "").trim();
      if (!id || seen.has(id)) continue;
      seen.add(id);
      out.push({
        id: String(s.id ?? ctx.span_id ?? ""),
        name: String(s.name ?? ""),
        span_kind: String(s.span_kind ?? "UNKNOWN"),
        span_id: String(ctx.span_id ?? s.span_id ?? ""),
        trace_id: String(ctx.trace_id ?? s.trace_id ?? ""),
        start_time: start,
        end_time: String(s.end_time ?? ""),
        attributes: (s.attributes as Record<string, unknown>) ?? {},
      });
    }
    // Spans are newest-first; once we cross `since` further pages are older.
    if (opts.since && reachedWindow) break;
    if (!j.next_cursor || j.next_cursor === cursor) break;
    cursor = j.next_cursor;
  }
  return out;
}

export interface SpanAnnotation {
  span_id: string;
  name: string;
  annotator_kind: "CODE" | "LLM" | "HUMAN";
  label?: string;
  score?: number;
  explanation?: string;
  metadata?: Record<string, unknown>;
}

export interface DatasetExample {
  input: Record<string, unknown>;
  output: Record<string, unknown>;
  metadata: Record<string, unknown>;
}

/**
 * Create a dataset and upload examples via REST
 * (POST /v1/datasets/upload, action=create then append). Parallel-array
 * payload shape is what Phoenix Cloud expects.
 */
export async function uploadDataset(
  name: string,
  description: string,
  examples: DatasetExample[],
): Promise<void> {
  const BATCH = 100;
  for (let i = 0; i < examples.length; i += BATCH) {
    const batch = examples.slice(i, i + BATCH);
    const body = {
      action: i === 0 ? "create" : "append",
      name,
      description,
      inputs: batch.map((e) => e.input),
      outputs: batch.map((e) => e.output),
      metadata: batch.map((e) => e.metadata),
    };
    const r = await fetch(`${apiBase()}/v1/datasets/upload`, {
      method: "POST",
      redirect: "error",
      signal: AbortSignal.timeout(30_000),
      headers: authHeaders(true),
      body: JSON.stringify(body),
    });
    if (!r.ok) {
      throw new PhoenixResponseError(`Phoenix dataset upload REST ${r.status}`);
    }
  }
}

/** Write annotations back to Phoenix in batches (POST /v1/span_annotations). */
export async function logAnnotations(annotations: SpanAnnotation[]): Promise<number> {
  let written = 0;
  for (let i = 0; i < annotations.length; i += 100) {
    const batch = annotations.slice(i, i + 100).map((a) => ({
      span_id: a.span_id,
      name: a.name,
      annotator_kind: a.annotator_kind,
      result: {
        label: a.label ?? null,
        score: a.score ?? null,
        explanation: a.explanation ?? null,
      },
      metadata: a.metadata ?? {},
    }));
    const r = await fetch(`${apiBase()}/v1/span_annotations`, {
      method: "POST",
      redirect: "error",
      signal: AbortSignal.timeout(30_000),
      headers: authHeaders(true),
      body: JSON.stringify({ data: batch }),
    });
    if (!r.ok) {
      throw new PhoenixResponseError(`Phoenix annotations REST ${r.status}`);
    }
    written += batch.length;
  }
  return written;
}
