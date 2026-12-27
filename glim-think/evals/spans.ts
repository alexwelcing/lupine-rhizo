/** Private Worker sample. Only a complete, previous UTC hour may be scored. */
import { profileFingerprint } from "./piProfile.js";

export interface LLMSpan {
  id: string;
  name: string;
  traceId: string;
  projectName: string;
  startTime: string;
  endTime: string;
  spanKind: string;
  attributes: Record<string, unknown>;
}

export async function fetchSpans(limit: number, since: string, until: string): Promise<LLMSpan[]> {
  const token = process.env.INTERNAL_TASK_TOKEN?.trim();
  const worker = process.env.WORKER_URL;
  if (!token || !worker) throw new Error("Worker URL and internal access required");
  const url = new URL("/admin/evals/window", worker);
  if (url.protocol !== "https:" || url.username || url.password) throw new Error("HTTPS Worker required");
  url.searchParams.set("since", since);
  const fingerprint = await profileFingerprint({ RHIZO_PI_MODELS: process.env.RHIZO_PI_MODELS });
  const response = await fetch(url, {
    redirect: "error", headers: { "X-Internal-Token": token, "X-Rhizo-Profile": fingerprint }, signal: AbortSignal.timeout(20000),
  });
  if (!response.ok || !response.headers.get("content-type")?.includes("application/json")) {
    throw new Error("Private sample unavailable");
  }
  const window = await response.json() as { sample_start: string; sample_end: string; rows: LLMSpan[] };
  if (window.sample_start !== since || window.sample_end !== until ||
      !Array.isArray(window.rows) || window.rows.length > limit) throw new Error("Invalid sample window");
  const unique = new Map<string, LLMSpan>();
  for (const row of window.rows) {
    const at = Date.parse(row.startTime);
    if (!row.id || !row.traceId || typeof row.name !== "string" || !row.attributes ||
        typeof row.attributes !== "object" || Array.isArray(row.attributes) ||
        !(at >= Date.parse(since) && at < Date.parse(until))) throw new Error("Invalid sample row");
    const key = row.traceId + ":" + row.id;
    const prior = unique.get(key);
    if (prior && JSON.stringify(prior) !== JSON.stringify(row)) throw new Error("Conflicting sample rows");
    unique.set(key, row);
  }
  return [...unique.values()];
}
