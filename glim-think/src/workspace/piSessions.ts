import { piProfile, profileFingerprint } from "../../evals/piProfile";
import { completedHour } from "../../evals/evidence";
import { boundChat, type Caller } from "../agents/piBinding";
import { timingSafeEqual, verifiedPiOperator } from "../middleware/access";
import { readBounded } from "../middleware/boundedBody";
import { WORKSPACE_PRIVATE_HEADERS } from "../middleware/workspaceAccess";
import type { Env } from "../types";

const json = (body: unknown, status = 200) => Response.json(body, { status, headers: WORKSPACE_PRIVATE_HEADERS });
const deny = (status: number) => json({ error: "Pi request declined" }, status);
type Client = Exclude<Caller, "worker">;
const slot = (client: Client) => "private:pi:session:v1:" + client;

async function digest(key: string) {
  const hash = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(key));
  return Array.from(new Uint8Array(hash), n => n.toString(16).padStart(2, "0")).join("");
}

// One replaceable slot per client in the existing D1 state table. No bearer,
// prompt, user identity or provider credential is stored in this database.
async function grant(env: Env, client: Client, hash: string, fingerprint: string) {
  const seconds = client === "check" ? 120 : client === "eval" ? 900 : 3600;
  const remaining = client === "check" ? 2 : client === "eval" ? 192 : 24;
  const expires = Date.now() + seconds * 1000;
  const period = client === "eval" ? completedHour().sample_start : null;
  const result = await env.LEDGER.prepare(`INSERT INTO orchestrator_state (key,value) VALUES (?,?)
    ON CONFLICT(key) DO UPDATE SET value=excluded.value, updated_at=datetime('now')
    WHERE json_extract(orchestrator_state.value,'$.hash') IS NOT json_extract(excluded.value,'$.hash')
      AND (? IS NULL OR json_extract(orchestrator_state.value,'$.period') IS NOT ?)`)
    .bind(slot(client), JSON.stringify({ hash, expires, remaining, fingerprint, period }), period, period).run();
  if (!result.success || result.meta.changes !== 1) return deny(409);
  return json({ ok: true, client, expiresAt: new Date(expires).toISOString(), fingerprint, period });
}

async function operator(request: Request, env: Env, fingerprint: string) {
  if (request.headers.get("Origin") !== env.RHIZO_PI_ORIGIN || !await verifiedPiOperator(request, env))
    return deny(403);
  const body = JSON.parse(await readBounded(request, 512));
  if (body?.action === "revoke" && (body.client === "pi" || body.client === "roam")) {
    const result = await env.LEDGER.prepare(`UPDATE orchestrator_state SET value=json_set(value,'$.remaining',0),updated_at=datetime('now') WHERE key=?`)
      .bind(slot(body.client)).run();
    return result.success ? json({ ok: true, client: body.client, expiresAt: null }) : deny(503);
  }
  const code = typeof body?.code === "string" && /^(pi|roam)-([a-f0-9]{64})$/.exec(body.code);
  if (body?.action !== "approve" || !code) return deny(400);
  return grant(env, code[1] as "pi" | "roam", code[2], fingerprint);
}

async function service(request: Request, env: Env, fingerprint: string) {
  const secret = env.INTERNAL_TASK_TOKEN?.trim();
  if (!secret || !timingSafeEqual(request.headers.get("X-Internal-Token") ?? "", secret) ||
      request.headers.has("Origin")) return deny(403);
  if (request.headers.get("X-Rhizo-Profile") !== fingerprint) return deny(409);
  const body = JSON.parse(await readBounded(request, 512));
  if ((body?.client !== "eval" && body?.client !== "check") ||
      typeof body.hash !== "string" || !/^[a-f0-9]{64}$/.test(body.hash)) return deny(400);
  if (body.client === "eval") {
    if (env.RHIZO_EVAL_CAPTURE !== "1") return deny(403);
    if (body.period !== completedHour().sample_start) return deny(409);
  }
  return grant(env, body.client, body.hash, fingerprint);
}

async function clientResponse(request: Request, env: Env, list: boolean, fingerprint: string) {
  if (request.headers.has("Origin") || request.headers.has("X-Internal-Token")) return deny(403);
  const token = /^Bearer (rhz_(pi|roam|eval|check)_[a-f0-9]{64})$/.exec(request.headers.get("Authorization") ?? "");
  if (!token) return deny(401);
  const client = token[2] as Client;
  if (client === "eval" && env.RHIZO_EVAL_CAPTURE !== "1") return deny(403);
  const hash = await digest(token[1]);
  const valid = `key=? AND json_extract(value,'$.hash')=? AND json_extract(value,'$.fingerprint')=?
    AND json_extract(value,'$.expires') > ? AND json_extract(value,'$.remaining') > 0`;
  const key = slot(client);
  const current = await env.LEDGER.prepare("SELECT 1 AS ok FROM orchestrator_state WHERE " + valid)
    .bind(key, hash, fingerprint, Date.now()).first();
  if (!current) return deny(401);
  if (list) {
    const profile = piProfile(env)!;
    const ids = client === "eval" ? [profile.judge] : [profile.primary, profile.judge];
    return json({ object: "list", data: ids.map(id => ({ id, object: "model", owned_by: "rhizo" })) });
  }
  const body = JSON.parse(await readBounded(request, 128 * 1024));
  // The conditional update, not the early check, authorizes the call. It is
  // atomic across isolates, including simultaneous re-pairing or revocation.
  const result = await env.LEDGER.prepare(`UPDATE orchestrator_state
    SET value=json_set(value,'$.remaining',json_extract(value,'$.remaining')-1,'$.next',?), updated_at=datetime('now')
    WHERE ${valid} AND coalesce(json_extract(value,'$.next'),0) <= ?`)
    .bind(Date.now() + (client === "pi" || client === "roam" ? 1000 : 0),
      key, hash, fingerprint, Date.now(), Date.now()).run();
  if (!result.success || result.meta.changes !== 1) return deny(429);
  return boundChat(env, body, client, request.signal);
}

export async function piResponse(request: Request, env: Env): Promise<Response | null> {
  const url = new URL(request.url);
  const device = url.pathname === "/workspace/model-ops/session";
  const machine = url.pathname === "/admin/pi/session";
  if (!device && !machine && !url.pathname.startsWith("/pi/")) return null;
  if (env.DEV_MODE === "true" || !env.AI || url.origin !== env.RHIZO_PI_ORIGIN || !piProfile(env))
    return deny(404);
  const list = url.pathname === "/pi/v1/models";
  if (!device && !machine && !list && url.pathname !== "/pi/v1/chat/completions") return deny(404);
  if (url.search || request.method !== (list ? "GET" : "POST")) return deny(405);
  if (!list && request.headers.get("Content-Type")?.split(";")[0].trim() !== "application/json") return deny(415);
  try {
    const fingerprint = await profileFingerprint(env);
    if (device) return await operator(request, env, fingerprint);
    if (machine) return await service(request, env, fingerprint);
    return await clientResponse(request, env, list, fingerprint);
  } catch (error) {
    if (error instanceof RangeError) return deny(413);
    return deny(error instanceof SyntaxError ? 400 : 503);
  }
}
