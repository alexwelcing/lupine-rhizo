// The weekly job reads D1 self-evaluations only. Keep prompts, explanations,
// trace IDs and arbitrary agent names out of the public Actions log.
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";

const registry = JSON.parse(readFileSync(new URL("../src/registry/active.json", import.meta.url), "utf8"));
const LIMIT = 500;
const WEEK = 7 * 24 * 60 * 60 * 1000;

export async function weeklyReview(env, request = fetch, now = Date.now()) {
  const token = env.INTERNAL_TASK_TOKEN?.trim();
  if (!token || !env.WORKER_URL) throw new Error("Missing Worker configuration");
  const url = new URL("/admin/evals/recent", env.WORKER_URL);
  if (url.protocol !== "https:" || url.username || url.password) throw new Error("Invalid Worker URL");
  url.searchParams.set("limit", String(LIMIT));
  const response = await request(url, {
    method: "GET",
    headers: { "X-Internal-Token": token },
    redirect: "error",
    signal: AbortSignal.timeout(15_000),
  });
  if (!response.ok) throw new Error("Worker rejected evaluation read");
  const result = await response.json().catch(() => null);
  if (!Array.isArray(result?.rows) || result.rows.length > LIMIT) throw new Error("Invalid evaluation page");

  const groups = new Map();
  for (const row of result.rows) {
    if (row?.evaluator_name !== "self-eval.completeness") continue;
    const time = Date.parse(row.created_at);
    if (!Number.isFinite(time) || time < now - WEEK || time > now) continue;
    if (!Number.isFinite(row.score) || row.score < 0 || row.score > 1) continue;
    const agent = typeof row.agent_class === "string" && Object.hasOwn(registry, row.agent_class)
      ? row.agent_class : "other";
    const group = groups.get(agent) ?? { agent, samples: 0, belowHalf: 0, retries: 0 };
    group.samples++;
    if (row.score < 0.5) group.belowHalf++;
    if (row.retry_count > 0) group.retries++;
    groups.set(agent, group);
  }
  return { atPageLimit: result.rows.length === LIMIT, groups: [...groups.values()] };
}

if (process.argv[1] && fileURLToPath(import.meta.url) === resolve(process.argv[1])) {
  try {
    const report = await weeklyReview(process.env);
    console.log("Read-only review of initial heuristic scores from the past seven days.");
    if (report.atPageLimit) console.log("Sample limited to the latest 500 evaluation rows.");
    if (report.groups.length) console.table(report.groups);
    else console.log("No eligible self-evaluations in the sample.");
  } catch {
    // Errors can include a request URL, header values or partial response data.
    console.error("Weekly review could not read the evaluation ledger.");
    process.exitCode = 1;
  }
}
