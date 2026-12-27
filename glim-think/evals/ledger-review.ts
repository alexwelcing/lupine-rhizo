/** Read-only monitoring while private judging is disabled. Never infer model
 * quality from heuristic self-evals or publish a synthetic ModelScorecard. */
import { fileURLToPath } from "node:url";
import { resolve } from "node:path";
import { completedHour } from "./evidence.js";
import { compareScorecards, readEvalClaims } from "./scorecards.js";

export async function ledgerReview(env: NodeJS.ProcessEnv, now = Date.now()) {
  const token = env.INTERNAL_TASK_TOKEN?.trim();
  if (!token || !env.WORKER_URL) throw new Error("Missing Worker configuration");
  const url = new URL("/admin/evals/summary?days=1", env.WORKER_URL);
  if (url.protocol !== "https:" || url.username || url.password) throw new Error("HTTPS Worker required");
  const response = await fetch(url, {
    headers: { "X-Internal-Token": token }, redirect: "error", signal: AbortSignal.timeout(15_000),
  });
  if (!response.ok) throw new Error("Evaluation summary unavailable");
  const body = await response.json() as { days: number; summary: { count: number }[] };
  if (body?.days !== 1 || !Array.isArray(body.summary) ||
      body.summary.some(r => !Number.isSafeInteger(r?.count) || r.count < 0)) {
    throw new Error("Invalid evaluation summary");
  }
  const evaluationsLastDay = body.summary.reduce((n, row) => n + row.count, 0);
  const cards = await readEvalClaims(url.origin, "ModelScorecard");
  const { sample_end } = completedHour(now);
  const gate = compareScorecards(cards, {
    threshold: Number(env.EVAL_REGRESSION_THRESHOLD?.trim() || "0.10"), now, expectedEnd: sample_end,
  });
  return { sample_end, evaluationsLastDay, status: gate.status,
    reason: gate.status === "inconclusive" ? gate.reason : undefined };
}

if (process.argv[1] && fileURLToPath(import.meta.url) === resolve(process.argv[1])) {
  ledgerReview(process.env).then(result => {
    // Only bounded counts, times and fixed categories may reach Cloud Logging.
    console.log(JSON.stringify({ mode: "ledger", ...result }));
    process.exitCode = result.status === "inconclusive" ? 2 : result.status === "regression" ? 1 : 0;
  }).catch(() => {
    console.error("Hourly ledger read failed");
    process.exitCode = 1;
  });
}
