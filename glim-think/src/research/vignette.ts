import { renderLatticeGif } from "./lattice-gif";
import type { Env } from "../types";
import { generateAndStoreImage } from "../agents/image";

const TABLE_DDL = `
  CREATE TABLE IF NOT EXISTS daily_vignettes (
    vignette_id TEXT PRIMARY KEY,
    date_key TEXT NOT NULL,
    task_id TEXT,
    file_id TEXT,
    r2_key TEXT,
    prompt TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'submitted',
    claim_ids TEXT,
    error TEXT,
    poll_attempts INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    completed_at TEXT
  )
`;

const DATE_INDEX = `
  CREATE INDEX IF NOT EXISTS idx_daily_vignettes_date
    ON daily_vignettes(date_key DESC)
`;

const STATUS_INDEX = `
  CREATE INDEX IF NOT EXISTS idx_daily_vignettes_status
    ON daily_vignettes(status, created_at DESC)
`;

const initialized = new WeakSet<D1Database>();
async function ensureSchema(env: Env) {
  if (initialized.has(env.LEDGER)) return;
  await env.LEDGER.batch([TABLE_DDL, DATE_INDEX, STATUS_INDEX].map(sql => env.LEDGER.prepare(sql)));
  initialized.add(env.LEDGER);
}

interface VignetteOptions {
  prompt: string;
  claim_ids?: string[];
  first_frame_image?: string;
  model?: string;
  duration?: number;
}

function recordedStatus(row: { status: string; stored: number | null }) {
  if (row.status === "complete" && !row.stored) return "missing_artifact";
  return ["complete", "processing", "submitted", "failed"].includes(row.status) ? row.status : "unknown";
}

export function dailyRenderer(env: Env) {
  const choice = env.DAILY_VIGNETTE_RENDERER?.trim() || "lattice";
  return choice === "lattice" || choice === "gpt-image" ? choice : "invalid";
}

// The date varies the illustration. No experimental results are encoded in the scene.
async function storeLattice(env: Env, date: string, key: string) {
  let error = "Lattice render failed";
  try {
    const bytes = renderLatticeGif(Number(date.replaceAll("-", "")));
    error = "storage unavailable";
    const object = await env.ARTIFACTS.put(key, bytes, {
      httpMetadata: { contentType: "image/gif", cacheControl: "public, max-age=31536000, immutable" },
      customMetadata: { renderer: "lattice-v1", date },
    });
    if (!object || object.size !== bytes.length) throw new Error(error);
    return { ok: true, renderer: "lattice", r2_key: key, r2_url: "/artifacts/" + key };
  } catch {
    return { ok: false, renderer: "lattice", error };
  }
}

async function generate(env: Env, date: string, opts: VignetteOptions, daily: boolean) {
  await ensureSchema(env);
  const duration = opts.duration ?? 6;
  if (!Number.isFinite(duration) || duration < 1 || duration > 30) throw new Error("Invalid vignette duration");
  const now = new Date().toISOString();
  const renderer = daily ? dailyRenderer(env) : "gpt-image";
  const id = `vignette-${date}-${renderer === "lattice" ? "lattice-" : ""}${crypto.randomUUID()}`;
  // A legacy task has no remaining provider. A new request cannot still be
  // running after 15 minutes. Leave terminal attempts untouched.
  await env.LEDGER.prepare(
    `UPDATE daily_vignettes SET status='failed', error='provider retired or generation interrupted', completed_at=?1
       WHERE status IN ('submitted','processing')
         AND (task_id IS NOT NULL OR datetime(created_at) < datetime(?1, '-15 minutes'))`,
  ).bind(now).run();
  const insert = await env.LEDGER.prepare(
    `INSERT INTO daily_vignettes (vignette_id, date_key, prompt, status, claim_ids, created_at)
     SELECT ?1, ?2, ?3, 'processing', ?4, ?5
      WHERE ?6 = 0 OR NOT EXISTS (
        SELECT 1 FROM daily_vignettes WHERE date_key = ?2 AND status IN ('processing','complete')
      )`,
  ).bind(id, date, opts.prompt, JSON.stringify(opts.claim_ids ?? []), now, daily ? 1 : 0).run();
  if (!insert.meta.changes) {
    const existing = await env.LEDGER.prepare(
      `SELECT vignette_id, status, r2_key, length(trim(r2_key)) AS stored FROM daily_vignettes
       WHERE date_key=?1 AND status IN ('processing','complete') ORDER BY rowid DESC LIMIT 1`,
    ).bind(date).first<{ vignette_id: string; status: string; r2_key: string; stored: number | null }>();
    if (!existing) throw new Error("Vignette reservation lost");
    let status = recordedStatus(existing);
    if (status === "complete" && !(await env.ARTIFACTS.head(existing.r2_key))?.size) status = "missing_artifact";
    const error = status === "processing" ? "Generation in progress" : status === "missing_artifact" ? "Missing artifact" : undefined;
    return { ok: status === "complete", status, vignette_id: existing.vignette_id, date, date_key: date, error };
  }
  const storageKey = `vignettes/${id}.gif`;
  const result = renderer === "lattice" ? await storeLattice(env, date, storageKey)
    : renderer === "invalid" ? { ok: false, error: "Invalid daily renderer", r2_key: undefined }
    : await generateAndStoreImage(env, {
      prompt: opts.prompt,
      model: opts.model,
      animation: { duration, firstFrame: opts.first_frame_image },
      storageKey,
    });
  const status = result.ok ? "complete" : "failed";
  await env.LEDGER.prepare(
    `UPDATE daily_vignettes SET status=?1, r2_key=?2, error=?3, completed_at=?4 WHERE vignette_id=?5`,
  ).bind(status, result.r2_key ?? null, result.error ?? null, new Date().toISOString(), id).run();
  return { ...result, vignette_id: id, date, date_key: date, status };
}

export async function submitDailyVignette(env: Env, scheduledAt = Date.now()) {
  const date = new Date(scheduledAt - 86_400_000).toISOString().slice(0, 10);
  if (dailyRenderer(env) !== "gpt-image") {
    return generate(env, date, { prompt: "Decorative rotating lattice. No measured values." }, true);
  }
  const rows = await env.LEDGER.prepare(
    `SELECT claim_id, json_extract(claim_data, '$.test_name') AS test_name
       FROM claims
      WHERE created_at >= ?1 AND created_at < date(?1, '+1 day')
        AND claim_type='AutoHypothesisEvaluation' AND json_valid(claim_data)
        AND json_extract(claim_data, '$.verdict')='measured'
        AND json_extract(claim_data, '$.test_name') IS NOT NULL
      ORDER BY created_at DESC LIMIT 3`,
  ).bind(date).all<{ claim_id: string; test_name: string }>();
  const tests = rows.results.map(c => c.test_name).join(", ").slice(0, 300);
  return generate(env, date, {
    prompt: [
      "Create a seamless six-second looping scientific illustration in 16:9, cyan on deep navy.",
      "An abstract crystal lattice slowly rotates, light pulsing through its elastic modes.",
      tests ? "Context for the illustration: " + tests : "Quiet lab interlude.",
      "No human figures, text, plots, numerical results or implication of scientific validation.",
    ].join(" "),
    claim_ids: rows.results.map(c => c.claim_id),
  }, true);
}

export async function submitCustomVignette(env: Env, opts: VignetteOptions & { round_label: string }) {
  const slug = opts.round_label.toLowerCase().replace(/[^a-z0-9]+/g, "-").slice(0, 32);
  return generate(env, new Date().toISOString().slice(0, 10) + "-" + (slug || "custom"), opts, false);
}

// Only return known labels. Historical errors can include raw provider output.
function failureReason(error: string | null) {
  switch (error) {
    case "OpenAI image billing": case "OpenAI image HTTP 402": return "billing";
    case "OpenAI image access": case "OpenAI image HTTP 401": case "OpenAI image HTTP 403": return "access";
    case "OpenAI image HTTP 429": return "rate_limit_or_quota";
    case "OpenAI image HTTP 404": return "model_unavailable";
    case "Invalid daily renderer": case "OPENAI_API_KEY unset": case "Expected a GPT Image model": return "configuration";
    case "Invalid gif output": case "Missing OpenAI image output": return "invalid_output";
    case "storage unavailable": return "storage";
    case "Image timeout": return "timeout";
    case "provider retired or generation interrupted": return "interrupted";
    default: return "generation";
  }
}

/** The console must not create media tables or confuse custom renders with the daily job. */
export async function dailyVignetteStatus(env: Env) {
  try {
    const row = await env.LEDGER.prepare(
      `SELECT date_key, status, error, length(trim(r2_key)) AS stored
       FROM daily_vignettes WHERE date(date_key) = date_key
       ORDER BY date_key DESC, rowid DESC LIMIT 1`,
    ).first<{ date_key: string; status: string; error: string | null; stored: number | null }>();
    if (!row) return null;
    const status = recordedStatus(row);
    return { date: row.date_key, status, reason: status === "failed" ? failureReason(row.error) : null };
  } catch (error) {
    if (error instanceof Error && /no such table: daily_vignettes/i.test(error.message)) return null;
    return { status: "unavailable" };
  }
}

export interface VignetteSummary {
  renderer?: "lattice";
  vignette_id: string;
  date_key: string;
  status: string;
  error: string | null;
  r2_url: string | null;
  claim_ids: string[];
  created_at: string;
  completed_at: string | null;
}

export async function latestVignette(env: Env): Promise<VignetteSummary | null> {
  await ensureSchema(env);
  const row = await env.LEDGER
    .prepare(
      `SELECT vignette_id, date_key, status, error, r2_key, claim_ids,
              created_at, completed_at
         FROM daily_vignettes
        ORDER BY created_at DESC, rowid DESC LIMIT 1`,
    )
    .first<{
      vignette_id: string;
      date_key: string;
      status: string;
      error: string | null;
      r2_key: string | null;
      claim_ids: string;
      created_at: string;
      completed_at: string | null;
    }>();
  if (!row) return null;
  return {
    renderer: row.vignette_id.startsWith(`vignette-${row.date_key}-lattice-`) ? "lattice" : undefined,
    vignette_id: row.vignette_id,
    date_key: row.date_key,
    status: row.status,
    error: row.error,
    r2_url: row.r2_key
      ? `https://glim-think-v1.aw-ab5.workers.dev/artifacts/${row.r2_key}`
      : null,
    claim_ids: (() => {
      try { return JSON.parse(row.claim_ids) as string[]; } catch { return []; }
    })(),
    created_at: row.created_at,
    completed_at: row.completed_at,
  };
}
