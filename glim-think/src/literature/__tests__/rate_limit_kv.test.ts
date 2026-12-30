import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Env } from "../../types";
import { requestLedger } from "../../requestLedger";
import { traceEnv } from "../../telemetry/storage";
import {
  claimSlot, getRateLimitSnapshot, LiteratureCooldown, parseRetryAfter, record429, recordSuccess,
} from "../rate_limit_kv";

const start = Date.parse("2026-01-01T00:00:00Z");
const maxDelay = 12 * 3_600_000;
const source = "arxiv";
const prefix = "ratelimit:" + source;

function setup() {
  const rows = new Map<string, { value: string; written: number; expires: number }>();
  const put = vi.fn(async (key: string, value: string, options: { expirationTtl: number }) => {
    const written = Date.now();
    if (written - (rows.get(key)?.written ?? 0) < 1000) throw new Error("KV write too frequent");
    rows.set(key, { value, written, expires: written + options.expirationTtl * 1000 });
  });
  // A new binding simulates another isolate seeing the same persisted keys.
  const isolate = () => ({ CONFIG: {
    put,
    get: async (key: string) => {
      const row = rows.get(key);
      return row && row.expires > Date.now() ? row.value : null;
    },
  } }) as unknown as Env;
  return { rows, put, isolate, env: isolate() };
}

describe("literature cooldowns", () => {
  beforeEach(() => { vi.useFakeTimers(); vi.setSystemTime(start); });
  afterEach(() => { vi.useRealTimers(); });

  it("keeps local backoff across request-scoped ledger wrappers when KV lags", async () => {
    const { rows, isolate, env } = setup();
    const raw = {} as D1Database;
    env.LEDGER = raw;
    const invoke = (bindings: Env) => {
      const local = requestLedger(bindings);
      traceEnv(local);
      return local;
    };
    const first = invoke(env);
    await record429(first, source, 120_000);
    rows.clear(); // next read observes a stale replica
    const second = invoke(env);
    expect(env.LEDGER).toBe(raw);
    expect(second.LEDGER).not.toBe(first.LEDGER);
    await expect(claimSlot(second, source, 3000)).rejects.toBeInstanceOf(LiteratureCooldown);
    await expect(claimSlot(invoke(isolate()), source, 3000)).resolves.toBeUndefined();
  });

  it("honors long explicit seconds and dates up to the queue delay limit", () => {
    expect(parseRetryAfter("7200")).toBe(7_200_000);
    expect(parseRetryAfter(new Date(start + 7_200_000).toUTCString())).toBe(7_200_000);
    expect(parseRetryAfter("86400")).toBe(maxDelay);
    expect(parseRetryAfter(new Date(start + 86_400_000).toUTCString())).toBe(maxDelay);
    for (const invalid of [null, "", "1.5", "-1", "not a date"]) expect(parseRetryAfter(invalid)).toBeNull();
  });

  it("keeps a legacy cooldown after 60 seconds and defers without a timer or a new slot", async () => {
    const { env, put } = setup();
    await put(prefix, JSON.stringify({ notBefore: start + 90_000, consecutive429: 2 }), { expirationTtl: 3600 });
    await expect(claimSlot(env, source, 3000)).rejects.toBeInstanceOf(LiteratureCooldown);
    vi.setSystemTime(start + 60_000);
    await expect(claimSlot(env, source, 3000)).rejects.toMatchObject({ retryAfterMs: 30_000 });
    expect(vi.getTimerCount()).toBe(0);
    expect(put).toHaveBeenCalledTimes(1);
  });

  it("persists a 429 immediately after a slot, retains the longest delay, and ignores a late success", async () => {
    const { env, rows, isolate } = setup();
    await claimSlot(env, source, 3000);
    expect(await record429(env, source, maxDelay)).toBe(maxDelay);
    expect(rows.size).toBe(2);
    vi.setSystemTime(start + 100);
    await recordSuccess(isolate(), source);
    expect(await record429(isolate(), source, 5000)).toBe(maxDelay - 100);
    vi.setSystemTime(start + maxDelay - 1);
    await expect(claimSlot(isolate(), source, 3000)).rejects.toMatchObject({ retryAfterMs: 1 });
    vi.setSystemTime(start + maxDelay);
    await claimSlot(isolate(), source, 3000);
    await recordSuccess(isolate(), source);
    expect((await getRateLimitSnapshot(isolate(), [source]))[source]).toMatchObject({
      consecutive429: 0, lastSuccessAt: start + maxDelay, notBefore: start + maxDelay + 3000,
    });
    expect(rows.size).toBe(3);
    expect([...rows.values()].every(row => row.expires <= Date.now() + 3_603_000)).toBe(true);
  });

  it("protects a local deadline during stale reads and keeps providers independent", async () => {
    const { env, rows } = setup();
    await claimSlot(env, source, 3000);
    expect(await record429(env, source, 1000)).toBe(3000);
    rows.clear();
    await expect(claimSlot(env, source, 3000)).rejects.toMatchObject({ retryAfterMs: 3000 });
    await claimSlot(env, "openalex", 1000);
    vi.setSystemTime(start + 3000);
    expect(await record429(env, source, null)).toBe(15_000);
    vi.setSystemTime(start + 18_000);
    await recordSuccess(env, source);
    expect(await record429(env, source, null)).toBe(5000);
  });

  it("waits for ordinary spacing and rechecks a 429 arriving during the wait", async () => {
    const { env, isolate } = setup();
    await claimSlot(env, source, 3000);
    const next = claimSlot(env, source, 3000);
    await vi.advanceTimersByTimeAsync(2999);
    expect(vi.getTimerCount()).toBe(1);
    await vi.advanceTimersByTimeAsync(1);
    await next;
    const waiting = expect(claimSlot(env, source, 3000)).rejects.toMatchObject({ retryAfterMs: 4000 });
    await vi.advanceTimersByTimeAsync(2000);
    await record429(isolate(), source, 5000);
    await vi.advanceTimersByTimeAsync(1000);
    await waiting;
  });

  it("does not authorize a request if another response reports a 429 while reserving its slot", async () => {
    const { env, put } = setup();
    put.mockImplementationOnce(async () => { await record429(env, source, 75_000); });
    await expect(claimSlot(env, source, 3000)).rejects.toMatchObject({ retryAfterMs: 75_000 });
  });
});
