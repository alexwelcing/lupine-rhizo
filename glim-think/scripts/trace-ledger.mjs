// Read existing D1 evaluations with cf, even when no Agent Traces dataset
// is active. Never print explanations, SQL errors or raw CLI output.
import { spawnSync } from "node:child_process";
import { pathToFileURL } from "node:url";

const validId = /^(?!0+$)[a-f0-9]{32}$/;
const actions = new Set(["accepted", "retried", "failed", "escalated"]);
const agents = new Set(["Orchestrator", "Causal", "Manifold", "Theorist", "Experiment", "Literaturist"]);

export function query(id) {
  if (id !== undefined && !validId.test(id)) throw new Error("Expected a 32-digit trace ID");
  return "SELECT trace_id,agent_class,action_taken,created_at FROM evaluations " +
    (id === undefined ? "" : "WHERE trace_id='" + id + "' ") + "ORDER BY id DESC LIMIT 50";
}

export function project(rows, summary) {
  if (!Array.isArray(rows) || rows.length > 50) throw new Error("Unexpected ledger result");
  const runs = rows.filter(r => typeof r.trace_id === "string" && validId.test(r.trace_id));
  if (summary) return {
    source: "d1", recentEvaluations: rows.length, linkedIds: new Set(runs.map(r => r.trace_id)).size,
    failedActions: rows.filter(r => r.action_taken === "failed").length,
  };
  return runs.map(row => ({
    time: new Date(row.created_at).toISOString(), traceId: row.trace_id,
    agent: agents.has(row.agent_class) ? row.agent_class : "other",
    action: actions.has(row.action_taken) ? row.action_taken : "other",
  }));
}

async function main() {
  const { unstable_readConfig } = await import("wrangler");
  const id = unstable_readConfig({}).d1_databases.find(d => d.binding === "LEDGER")?.database_id;
  const arg = process.argv[2];
  const summary = arg === "--summary" || process.env.GITHUB_ACTIONS === "true";
  if (!id || process.argv.length > 3) throw new Error();
  const sql = query(arg === "--summary" ? undefined : arg);
  const run = spawnSync("node_modules/.bin/cf", ["d1", "query", id, "--sql", sql],
    { encoding: "utf8", timeout: 30000, stdio: ["ignore", "pipe", "pipe"] });
  if (run.status !== 0) throw new Error();
  const result = JSON.parse(run.stdout);
  if (result.length !== 1 || result[0].success !== true) throw new Error();
  console.log(JSON.stringify(project(result[0].results, summary)));
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main().catch(() => {
    console.error("D1 lookup failed. Check the trace ID, cf login and ledger read access.");
    process.exitCode = 1;
  });
}
