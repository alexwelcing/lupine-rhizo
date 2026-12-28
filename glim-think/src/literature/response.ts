import type { Env, LiteratureSource } from "../types";
import { LiteratureCooldown, parseRetryAfter, record429, recordSuccess } from "./rate_limit_kv";

export class LiteratureHttpError extends Error {
  constructor(readonly status: number, readonly retryAfterMs: number | null) {
    super("HTTP " + status);
  }
}

/** Upstream status text and URLs may contain the query. Keep only a status and delay. */
export async function checkResponse(env: Env, source: LiteratureSource, response: Response) {
  if (response.ok) {
    await recordSuccess(env, source);
    return;
  }
  const wait = parseRetryAfter(response.headers.get("retry-after"));
  if (response.status === 429) throw new LiteratureCooldown(await record429(env, source, wait));
  throw new LiteratureHttpError(response.status, wait);
}

export function sourceFailure(error: unknown) {
  if (error instanceof LiteratureCooldown) return { reason: "HTTP 429", retryMs: error.retryAfterMs };
  if (error instanceof LiteratureHttpError) {
    const retry = error.status >= 500 || error.status === 408 || error.status === 425;
    return { reason: error.message, retryMs: retry ? error.retryAfterMs ?? 30_000 : null };
  }
  return { reason: error instanceof Error && error.name === "TimeoutError" ? "timeout" : "source unavailable",
    retryMs: 30_000 };
}
