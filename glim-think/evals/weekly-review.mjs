// The public Actions log gets registry names, coverage and aggregate counts only.
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";

const registry = JSON.parse(readFileSync(new URL("../src/registry/active.json", import.meta.url), "utf8"));
const agents = Object.keys(registry).sort();
const limit = 500;

function checkedGroup(row) {
  const { agent, status, samples, belowHalf, retries, overflow } = row;
  if (status === "unavailable") return { agent, status };
  if (!["live", "stale", "empty"].includes(status) ||
      !Number.isInteger(samples) || samples < 0 || samples > limit ||
      (status === "live") !== (samples > 0) ||
      ![belowHalf, retries].every(n => Number.isInteger(n) && n >= 0 && n <= samples) ||
      typeof overflow !== "boolean" || (overflow && samples !== limit)) {
    throw new Error("Invalid weekly totals");
  }
  return { agent, status, samples, belowHalf, retries, overflow };
}

async function read(env, request, now) {
  const token = env.INTERNAL_TASK_TOKEN?.trim();
  if (!token || !env.WORKER_URL) throw new Error("Missing Worker configuration");
  const url = new URL("/admin/evals/weekly", env.WORKER_URL);
  if (url.protocol !== "https:" || url.username || url.password) throw new Error("Invalid Worker URL");
  const response = await request(url, {
    method: "GET",
    headers: { "X-Internal-Token": token },
    redirect: "error",
    signal: AbortSignal.timeout(15_000),
  });
  if (!response.ok) throw new Error("Worker rejected evaluation read");
  const { asOf, groups } = await response.json();
  if (typeof asOf !== "string" || !Number.isFinite(Date.parse(asOf)) ||
      new Date(asOf).toISOString() !== asOf || Math.abs(now - Date.parse(asOf)) > 300_000 ||
      !Array.isArray(groups) || groups.length !== agents.length) throw new Error("Invalid weekly report");
  const seen = new Map();
  for (const row of groups) {
    if (typeof row?.agent !== "string" || !agents.includes(row.agent) || seen.has(row.agent))
      throw new Error("Invalid registry coverage");
    seen.set(row.agent, checkedGroup(row));
  }
  const failed = groups.filter(g => g.status === "unavailable").length;
  if (failed === agents.length) throw new Error("No available sources");
  return {
    asOf, coverage: failed ? "partial_failure" : groups.some(g => g.overflow) ? "truncated" : "complete",
    groups: agents.map(agent => seen.get(agent)),
  };
}

export async function weeklyReview(env, request = fetch, now = Date.now()) {
  try { return await read(env, request, now); }
  catch {
    // The only static seed is the registry roster. Never substitute scores,
    // raw recent rows, error text, or the previous week's measurements.
    return { coverage: "seed_fallback", groups: agents.map(agent => ({ agent, status: "unavailable" })) };
  }
}

if (process.argv[1] && fileURLToPath(import.meta.url) === resolve(process.argv[1])) {
  const report = await weeklyReview(process.env);
  console.log("Weekly initial heuristic scores. Source coverage", report.coverage);
  if (report.asOf) {
    console.log("Seven days ending", report.asOf, "UTC. Stale means evidence only in the preceding week.");
    console.log("Overflow means more than 500 eligible samples. Only the newest 500 per source are counted.");
  } else console.error("Weekly ledger read failed. Showing the static registry only. No measurements available.");
  console.table(report.groups);
  if (["partial_failure", "seed_fallback"].includes(report.coverage)) process.exitCode = 1;
}
