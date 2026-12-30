// The cron writes private pointers in its existing success UPDATE. Never infer
// completion from a timestamp, element, artifact, or another same-key job.
import type { ProbeResult } from "./observability";

type Tick = { started_at: string; finished_at: string | null; outcome: string; notes: string | null };
const minute = 60_000;

function validJob(id: unknown, kind: string): id is string {
  return typeof id === "string" && id.startsWith("job-" + kind + "-") &&
    /^job-[a-z_]+-\d{13}-[a-z0-9]{1,6}$/.test(id);
}

// This probe checks the latest scheduled tick, not manual work or queue depth.
// A new, still-running heartbeat cannot paper over the previous failure.
export async function evaluatorProgress(db: D1Database, now = Date.now()): Promise<ProbeResult> {
  const name = "evaluator-progress";
  const fail = (error: string): ProbeResult => ({ name, outcome: "fail", error });
  const pass = (notes: string): ProbeResult => ({ name, outcome: "pass", notes });
  try {
    const { results } = await db.prepare(
      `SELECT started_at, finished_at, outcome, CASE WHEN length(notes) <= 100 THEN notes END AS notes
       FROM cron_runs WHERE cron_name = 'research-orchestrator'
       ORDER BY started_at DESC LIMIT 3`,
    ).all<Tick>();
    const running = results[0]?.outcome === "running";
    const index = running ? 1 : 0;
    const tick = results[index];
    if (!tick) return fail("missing heartbeat");
    for (let i = 0; i <= index; i++) {
      const start = Date.parse(results[i].started_at);
      if (!Number.isFinite(start) || start > now || results[i + 1]?.started_at === results[i].started_at)
        return fail("ambiguous heartbeat");
      if (now - start > (i === index ? 75 : 15) * minute) return fail("stale heartbeat");
    }
    if (tick.outcome !== "success") return fail("orchestrator failed or incomplete");
    const finish = Date.parse(tick.finished_at ?? "");
    if (!(finish >= Date.parse(tick.started_at) && finish <= now)) return fail("invalid heartbeat");
    if (tick.notes === "reproduced" || tick.notes === "no registered test") return pass(tick.notes);
    // A pre-upgrade successful dispatch has no pointer. Surface the gap
    // without manufacturing a failed queue job or a fresh cron exception.
    if (tick.notes === null) return { name, outcome: "unknown", notes: "unlinked evaluation" };
    if (!validJob(tick.notes, "evaluate")) return fail("invalid evaluation link");
    // The consumer intentionally marks reasoned abstentions failed. Keep that
    // ledger outcome intact and never read the reason into a public response.
    const prefix = "Hypothesis evaluation abstained (insufficient_data): ";
    const job = await db.prepare(
      `SELECT outcome, finished_at, enqueued_at,
              (substr(error,1,?) = ? AND length(trim(error)) > ?) AS abstained
       FROM research_jobs WHERE job_id = ? AND kind = 'evaluate'`,
    ).bind(prefix.length, prefix, prefix.length, tick.notes)
      .first<{ outcome: string; finished_at: string | null; enqueued_at: string; abstained: number }>();
    if (!job) return fail("missing evaluation");
    const sent = Date.parse(job.enqueued_at);
    if (!(sent <= finish && sent >= finish - 60 * minute)) return fail("invalid dispatch time");
    if (job.outcome === "pending" && job.finished_at === null) {
      return now - sent <= 15 * minute
        ? { name, outcome: "pending", notes: "pending within grace" } : fail("stalled evaluation");
    }
    const done = Date.parse(job.finished_at ?? "");
    if (!(done >= sent && done <= now)) return fail("invalid terminal time");
    if (job.outcome === "success") return pass("completed");
    if (job.outcome === "failed" && job.abstained === 1) return pass("abstained");
    return fail("evaluation failed");
  } catch {
    return fail("unavailable");
  }
}

export const fleetGroupings = ["element", "pair_style", "potential_label", "structure"] as const;
const kinds = [
  ...Array<string>(15).fill("manifold_analysis"),
  "data_purge", "corpus_audit", "multiproperty_seed", "causal_structure_property",
  "causal_structure_scalefree", "causal_data_integrity", ...fleetGroupings.map(() => "causal_screen"),
];

function complete(ids: unknown): ids is string[] {
  return Array.isArray(ids) && ids.length === kinds.length && new Set(ids).size === kinds.length &&
    kinds.every((kind, i) => validJob(ids[i], kind));
}

export function fleetReceipt(id: number, run: string, ids: unknown[]): string | null {
  return Number.isSafeInteger(id) && id > 0 && complete(ids) ? JSON.stringify({ v: 1, id, run, ids }) : null;
}

type Deployment = Record<string, unknown>;
type Execution = { state: "unknown" } | {
  state: "pending" | "success" | "failed"; total: number; success: number; failed: number; pending: number;
};

// Resolve up to seven recent dispatches in two bounded reads. Keep the
// original deployment status and all historical records unchanged.
export async function withFleetExecution(db: D1Database, rows: Deployment[]) {
  const fleet = rows.filter(row => row.service === "cron-fleet" && row.status === "dispatched");
  if (!fleet.length) return rows;
  const execution = new Map<unknown, Execution>();
  try {
    const { results } = await db.prepare(
      `SELECT CASE WHEN outcome = 'success' AND length(notes) <= 4096 THEN notes END AS notes
       FROM cron_runs WHERE cron_name = 'nightly-fleet'
       ORDER BY started_at DESC LIMIT 7`,
    ).all<{ notes: string | null }>();
    const links = new Map<number, string[] | null>();
    for (const { notes } of results) {
      if (!notes) continue;
      let receipt;
      try { receipt = JSON.parse(notes); } catch { continue; }
      if (receipt?.v !== 1 || !fleet.some(r => r.id === receipt.id && r.run_id === receipt.run)) continue;
      links.set(receipt.id, !links.has(receipt.id) && complete(receipt.ids) ? receipt.ids : null);
    }
    const jobs = [...links].flatMap(([id, ids]) => ids?.map((job, i) => [id, job, kinds[i]]) ?? []);
    if (jobs.length) {
      const { results: counts } = await db.prepare(
        `SELECT json_extract(j.value,'$[0]') AS id,
                sum(r.outcome='pending' AND r.finished_at IS NULL) AS pending,
                sum(r.outcome='failed' AND r.finished_at IS NOT NULL) AS failed,
                sum(r.outcome='success' AND r.finished_at IS NOT NULL) AS success
         FROM json_each(?) j CROSS JOIN research_jobs r
         WHERE r.job_id = json_extract(j.value,'$[1]') AND r.kind = json_extract(j.value,'$[2]')
         GROUP BY 1`,
      ).bind(JSON.stringify(jobs)).all<{ id: number; pending: number; failed: number; success: number }>();
      for (const { id, pending, failed, success } of counts) {
        if (success + pending + failed !== kinds.length) continue;
        execution.set(id, { state: pending ? "pending" : failed ? "failed" : "success",
          total: kinds.length, pending, failed, success });
      }
    }
  } catch {
    // Missing legacy schema or unavailable ledger. No IDs, errors or payloads in the response.
  }
  return rows.map(row => fleet.includes(row)
    ? { ...row, execution: execution.get(row.id) ?? { state: "unknown" } } : row);
}
