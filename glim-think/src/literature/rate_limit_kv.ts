/**
 * Per-provider spacing and backoff. KV is eventually consistent, so this
 * cannot serialize different colos. Retain known deadlines in the isolate
 * too. Each of the three fixed sources uses three expiring keys: reserving
 * a slot, recording a 429 and recording a success must not compete for KV's
 * one-write-per-key-per-second allowance.
 */
import type { Env } from "../types";

const MAX_BACKOFF_MS = 600_000; // exponential fallback only
const MAX_RETRY_MS = 12 * 3_600_000; // Cloudflare Queues delay limit
const STATE_TTL_S = 3_600;

export class LiteratureCooldown extends Error {
  constructor(readonly retryAfterMs: number) {
    super(`Literature HTTP 429 cooldown (retry-after ${Math.ceil(retryAfterMs / 1000)}s)`);
    this.name = "LiteratureCooldown";
  }
}

interface RateState {
  notBefore: number;
  consecutive429: number;
  lastSuccessAt?: number;
}

interface Clock extends RateState {
  cooldownUntil: number;
}

// Never save promises or request-bound resources across Worker invocations.
const clocks = new WeakMap<object, Map<string, Clock>>();

async function read(env: Env, key: string): Promise<Partial<RateState>> {
  try {
    const raw = await env.CONFIG?.get("ratelimit:" + key);
    if (!raw) return {};
    const data = JSON.parse(raw) as Partial<RateState>;
    return {
      notBefore: Number.isSafeInteger(data.notBefore) ? data.notBefore : 0,
      consecutive429: Number.isSafeInteger(data.consecutive429) ? data.consecutive429 : 0,
      lastSuccessAt: Number.isSafeInteger(data.lastSuccessAt) ? data.lastSuccessAt : 0,
    };
  } catch {
    // A missing replica or a legacy value must not discard a local deadline.
    console.warn("[rate_limit_kv] read failed for " + key);
    return {};
  }
}

async function readState(env: Env, source: string): Promise<Clock> {
  // The original key still carries active 429s across deployments.
  const [prior, slot, success] = await Promise.all([
    read(env, source), read(env, "slot:" + source), read(env, "ok:" + source),
  ]);
  const namespace = env.CONFIG ?? env;
  if (!clocks.has(namespace)) clocks.set(namespace, new Map());
  const local = clocks.get(namespace)!;
  const state: Clock = local.get(source) ?? { notBefore: 0, cooldownUntil: 0, consecutive429: 0 };
  local.set(source, state);
  const lastSuccess = Math.max(state.lastSuccessAt ?? 0, success.lastSuccessAt ?? 0, prior.lastSuccessAt ?? 0);
  if (lastSuccess) state.lastSuccessAt = lastSuccess;
  state.notBefore = Math.max(state.notBefore, slot.notBefore ?? 0, prior.notBefore ?? 0);
  if (prior.consecutive429 && prior.notBefore && prior.notBefore > state.cooldownUntil) {
    state.cooldownUntil = prior.notBefore;
    state.consecutive429 = prior.consecutive429;
  }
  if (lastSuccess >= state.cooldownUntil || Date.now() - state.cooldownUntil >= STATE_TTL_S * 1000) {
    state.consecutive429 = 0;
  }
  return state;
}

async function write(env: Env, key: string, state: Partial<RateState>): Promise<void> {
  if (!env.CONFIG) return;
  const remaining = Math.max(0, (state.notBefore ?? 0) - Date.now());
  try {
    await env.CONFIG.put("ratelimit:" + key, JSON.stringify(state), {
      expirationTtl: STATE_TTL_S + Math.ceil(remaining / 1000),
    });
  } catch {
    // The local clock still protects callers if a concurrent KV write loses.
    console.warn("[rate_limit_kv] write failed for " + key);
  }
}

/** Wait only for ordinary request spacing. A queue can defer any known
 * 429 without sleeping in a Worker or probing an upstream prematurely. */
export async function claimSlot(env: Env, source: string, minIntervalMs: number): Promise<void> {
  for (;;) {
    const state = await readState(env, source);
    const now = Date.now();
    const remaining = state.notBefore - now;
    if (state.cooldownUntil > now) throw new LiteratureCooldown(remaining);
    if (remaining > 0) {
      await new Promise(resolve => setTimeout(resolve, remaining));
      continue; // A 429 or another reservation may have arrived while waiting.
    }
    state.notBefore = now + minIntervalMs;
    await write(env, "slot:" + source, { notBefore: state.notBefore });
    const reservedAt = Date.now();
    if (state.cooldownUntil > reservedAt) throw new LiteratureCooldown(state.notBefore - reservedAt);
    return;
  }
}

/** Retry-After is delay-seconds or an HTTP date. */
export function parseRetryAfter(value: string | null): number | null {
  const trimmed = value?.trim();
  if (!trimmed) return null;
  if (/^\d+$/.test(trimmed)) return Math.min(Number(trimmed) * 1000, MAX_RETRY_MS);
  // Date.parse also accepts invalid delay-seconds such as "-1" and "1.5".
  if (!/^[a-z]{3}/i.test(trimmed)) return null;
  const date = Date.parse(trimmed);
  return Number.isFinite(date) ? Math.max(0, Math.min(date - Date.now(), MAX_RETRY_MS)) : null;
}

/** Return the effective delay including any longer reservation or cooldown. */
export async function record429(env: Env, source: string, retryAfterMs: number | null): Promise<number> {
  const state = await readState(env, source);
  const now = Date.now();
  const fallback = Math.min(5_000 * 3 ** state.consecutive429, MAX_BACKOFF_MS);
  const delay = retryAfterMs !== null && Number.isFinite(retryAfterMs)
    ? Math.min(MAX_RETRY_MS, Math.max(0, Math.ceil(retryAfterMs))) : fallback;
  const deadline = Math.max(state.notBefore, now + delay);
  if (deadline > state.cooldownUntil) {
    state.cooldownUntil = state.notBefore = deadline;
    state.consecutive429++;
    await write(env, source, { notBefore: deadline, consecutive429: state.consecutive429 });
  }
  return deadline - now;
}

/** A late success from a parallel request cannot cancel an active cooldown. */
export async function recordSuccess(env: Env, source: string): Promise<void> {
  const state = await readState(env, source);
  const now = Date.now();
  if (state.cooldownUntil > now) return;
  if (!state.consecutive429 && state.lastSuccessAt && now - state.lastSuccessAt < 60_000) return;
  state.lastSuccessAt = now;
  state.consecutive429 = 0;
  await write(env, "ok:" + source, { lastSuccessAt: now });
}

export async function getRateLimitSnapshot(env: Env, sources: string[]): Promise<Record<string, RateState & { now_ms: number; healthy: boolean }>> {
  const out: Record<string, RateState & { now_ms: number; healthy: boolean }> = {};
  const now = Date.now();
  for (const s of sources) {
    const { notBefore, consecutive429, lastSuccessAt } = await readState(env, s);
    out[s] = {
      notBefore, consecutive429, lastSuccessAt,
      now_ms: now,
      healthy: consecutive429 === 0 && notBefore <= now,
    };
  }
  return out;
}
