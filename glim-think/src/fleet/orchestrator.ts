/**
 * FleetOrchestrator: parallel research fleet commander.
 *
 * Dispatch to the research queue. The local fleet row tracks handoff,
 * while D1 research_jobs records each manifold execution and its outcome.
 */

import type { Env } from "../types";
import { enqueueTask } from "../research/queue";
import { fleetGroupings as GROUPINGS } from "../ops/dispatchOutcomes";

const ELEMENTS = ["Al", "Cu", "Ni", "Ag", "Au", "Pt", "Pd", "Pb", "Fe", "Cr", "Mo", "W", "V", "Nb", "Ta"];

export class FleetOrchestrator implements DurableObject {
  private state: DurableObjectState;
  private env: Env;
  private started = false;

  constructor(state: DurableObjectState, env: Env) {
    this.state = state;
    this.env = env;
  }

  async ensureStarted() {
    if (this.started) return;
    const sql = this.state.storage.sql;
    sql.exec(`
      CREATE TABLE IF NOT EXISTS fleets (
        fleet_id TEXT PRIMARY KEY,
        element TEXT,
        status TEXT,
        claims_count INTEGER DEFAULT 0,
        records_count INTEGER DEFAULT 0,
        started_at TEXT,
        completed_at TEXT,
        manifold_job TEXT
      )
    `);
    // Existing Durable Objects have no join key. Never infer an execution
    // outcome for those historical dispatches from the element name alone.
    const columns = sql.exec("PRAGMA table_info(fleets)").toArray();
    if (!columns.some(column => column.name === "manifold_job")) {
      sql.exec("ALTER TABLE fleets ADD COLUMN manifold_job TEXT");
    }
    this.started = true;
  }

  private async fleetStatus() {
    const rows = this.state.storage.sql.exec(
      "SELECT * FROM fleets ORDER BY started_at DESC, rowid DESC LIMIT 50",
    ).toArray();
    const ids = rows.flatMap(row => typeof row.manifold_job === "string" ? [row.manifold_job] : []);
    if (!ids.length) return rows;
    // One primary-key lookup batch, independent of the size of the jobs ledger.
    const jobs = await this.env.LEDGER.prepare(
      `SELECT job_id, outcome, error, attempts, finished_at FROM research_jobs
       WHERE kind = 'manifold_analysis' AND job_id IN (${ids.map(() => "?").join(",")})`,
    ).bind(...ids).all<{
      job_id: string; outcome: string; error: string | null; attempts: number; finished_at: string | null;
    }>();
    const byId = new Map(jobs.results.map(job => [job.job_id, job]));
    return rows.map(row => {
      if (typeof row.manifold_job !== "string") return row;
      const job = byId.get(row.manifold_job);
      return {
        ...row, dispatch_status: row.status,
        status: job?.outcome ?? "unknown", completed_at: job?.finished_at ?? null,
        attempts: job?.attempts ?? null, error: job ? job.error : "Missing research job",
      };
    });
  }

  async fetch(request: Request): Promise<Response> {
    try {
      await this.ensureStarted();
      const url = new URL(request.url);

      if (url.pathname === "/fleet/run") {
        let body: Record<string, unknown>;
        try {
          body = await request.json() as Record<string, unknown>;
        } catch (e) {
          console.error("Malformed JSON body:", e);
          return Response.json({ error: "Invalid JSON body" }, { status: 400 });
        }
        const result = await this.runFleet({
          elements: Array.isArray(body.elements) ? body.elements as string[] : undefined,
          // The public POST proxy constructs a fresh request without this header.
          scheduled: request.headers.get("X-Scheduled-Fleet") === "1",
          iterations: typeof body.iterations === "number" ? body.iterations : 1,
        });
        return Response.json(result);
      }

      if (url.pathname === "/fleet/status") {
        return Response.json({ fleets: await this.fleetStatus() });
      }

      if (url.pathname === "/fleet/schedule" && request.method === "POST") {
        let body: Record<string, unknown>;
        try {
          body = await request.json() as Record<string, unknown>;
        } catch (e) {
          console.error("Malformed JSON body:", e);
          return Response.json({ error: "Invalid JSON body" }, { status: 400 });
        }
        const intervalMs = typeof body.intervalMs === "number" ? body.intervalMs : 24 * 3600_000;
        await this.scheduleNextRun(intervalMs);
        return Response.json({ scheduled: true, nextRunMs: intervalMs });
      }

      return new Response("Not found", { status: 404 });
    } catch (e) {
      console.error("FleetOrchestrator error:", e);
      return new Response(JSON.stringify({ error: String(e) }), { status: 500, headers: { "Content-Type": "application/json" } });
    }
  }

  async runFleet(opts: { elements?: string[]; iterations?: number; scheduled?: boolean }) {
    await this.ensureStarted();
    let elements = [...new Set(opts.elements ?? ELEMENTS)];
    if (elements.length === 1 && elements[0].toLowerCase() === "all") {
      elements = ELEMENTS;
    }
    const fleetBatchId = `fleet-batch-${crypto.randomUUID()}`;
    const dateHour = new Date().toISOString().slice(0, 13);
    const results: Array<{ element: string; status: string; manifold_job?: string; error?: string }> = [];

    // 0. Durable corpus cleanup first — every screen below then runs on clean
    //    data (idempotent; no-op once the corpus is clean).
    let dataPurge: { status: string; job_id?: string; error?: string };
    try {
      const enq = await enqueueTask(this.env, {
        kind: "data_purge",
        // Per-run (not hourly): idempotent + cheap hygiene must run every
        // fleet cycle, never dedup-blocked.
        dedup_key: `auto-datapurge:${new Date().toISOString()}`,
        enqueued_at: new Date().toISOString(),
      });
      dataPurge = { status: enq.status, job_id: enq.job_id };
    } catch (e) {
      dataPurge = { status: "failed", error: String(e) };
    }

    // 0.5 Property-aware audit — verifies the purge resolved contamination
    //     corpus-wide (scale-free, every property) each cycle.
    let corpusAudit: { status: string; job_id?: string; error?: string };
    try {
      const enq = await enqueueTask(this.env, {
        kind: "corpus_audit",
        dedup_key: `auto-corpusaudit:${new Date().toISOString()}`,
        enqueued_at: new Date().toISOString(),
      });
      corpusAudit = { status: enq.status, job_id: enq.job_id };
    } catch (e) {
      corpusAudit = { status: "failed", error: String(e) };
    }

    // 0.7 Recover lattice constants for separate multi-property analyses.
    let multiSeed: { status: string; job_id?: string; error?: string };
    try {
      const enq = await enqueueTask(this.env, {
        kind: "multiproperty_seed",
        dedup_key: `auto-multiseed:${new Date().toISOString()}`,
        enqueued_at: new Date().toISOString(),
      });
      multiSeed = { status: enq.status, job_id: enq.job_id };
    } catch (e) {
      multiSeed = { status: "failed", error: String(e) };
    }

    // 1. One manifold_analysis task per element.
    for (const el of elements) {
      const fleetId = `${fleetBatchId}-${el}`;
      this.state.storage.sql.exec(
        `INSERT INTO fleets (fleet_id, element, status, started_at) VALUES (?, ?, 'dispatched', datetime('now'))`,
        fleetId, el
      );
      try {
        const enq = await enqueueTask(this.env, {
          kind: "manifold_analysis",
          // Keep the job and current-input check on every sweep. Only a
          // scheduled run may reuse a verified, unchanged calculation.
          dedup_key: `auto-manifold:${el}:${new Date().toISOString()}`,
          enqueued_at: new Date().toISOString(),
          element: el,
          force: true,
          ...(opts.scheduled ? { reuseUnchanged: true } : {}),
        });
        this.state.storage.sql.exec(
          `UPDATE fleets SET status = ?, manifold_job = ? WHERE fleet_id = ?`,
          enq.status, enq.job_id, fleetId
        );
        results.push({ element: el, status: enq.status, manifold_job: enq.job_id });
      } catch (e) {
        this.state.storage.sql.exec(
          `UPDATE fleets SET status = 'failed', completed_at = datetime('now') WHERE fleet_id = ?`,
          fleetId
        );
        results.push({ element: el, status: "failed", error: String(e) });
      }
    }

    // 2. One causal_screen task per grouping variable (independent of element).
    const causalResults: Array<{ grouping: string; status: string; job_id?: string; error?: string }> = [];
    for (const grouping of GROUPINGS) {
      try {
        const enq = await enqueueTask(this.env, {
          kind: "causal_screen",
          dedup_key: `auto-causal:${grouping}:${dateHour}`,
          enqueued_at: new Date().toISOString(),
          grouping,
        });
        causalResults.push({ grouping, status: enq.status, job_id: enq.job_id });
      } catch (e) {
        causalResults.push({ grouping, status: "failed", error: String(e) });
      }
    }

    // 3. Round C2 — property-resolved BCC/FCC screen (one per run).
    let structureProperty: { status: string; job_id?: string; error?: string };
    try {
      const enq = await enqueueTask(this.env, {
        kind: "causal_structure_property",
        dedup_key: `auto-structprop:${dateHour}`,
        enqueued_at: new Date().toISOString(),
      });
      structureProperty = { status: enq.status, job_id: enq.job_id };
    } catch (e) {
      structureProperty = { status: "failed", error: String(e) };
    }

    // 4. Round C3′ — scale-free BCC/FCC screen (range-restriction test).
    let structureScaleFree: { status: string; job_id?: string; error?: string };
    try {
      const enq = await enqueueTask(this.env, {
        kind: "causal_structure_scalefree",
        dedup_key: `auto-scalefree:${dateHour}`,
        enqueued_at: new Date().toISOString(),
      });
      structureScaleFree = { status: enq.status, job_id: enq.job_id };
    } catch (e) {
      structureScaleFree = { status: "failed", error: String(e) };
    }

    // 5. Round C4 — data-integrity remediation (contamination quarantine).
    let dataIntegrity: { status: string; job_id?: string; error?: string };
    try {
      const enq = await enqueueTask(this.env, {
        kind: "causal_data_integrity",
        dedup_key: `auto-dataintegrity:${dateHour}`,
        enqueued_at: new Date().toISOString(),
      });
      dataIntegrity = { status: enq.status, job_id: enq.job_id };
    } catch (e) {
      dataIntegrity = { status: "failed", error: String(e) };
    }

    return {
      fleets: results.length,
      results,
      data_purge: dataPurge,
      corpus_audit: corpusAudit,
      multiproperty_seed: multiSeed,
      causal_screens: causalResults,
      structure_property: structureProperty,
      structure_scalefree: structureScaleFree,
      data_integrity: dataIntegrity,
    };
  }

  async scheduleNextRun(delayMs: number = 3600_000) {
    const alarm = await this.state.storage.getAlarm();
    if (alarm === null) {
      await this.state.storage.setAlarm(Date.now() + delayMs);
    }
  }

  async alarm() {
    console.log("FleetOrchestrator alarm fired — enqueueing fleet sweep");
    await this.runFleet({ iterations: 1, scheduled: true });
    await this.scheduleNextRun();
  }

  /**
   * Storage-stats RPC for /graph/agents.json. Returns DO-local row counts.
   */
  async getStorageStats(): Promise<Record<string, number>> {
    await this.ensureStarted();
    try {
      const cursor = this.state.storage.sql.exec(`SELECT COUNT(*) AS n FROM fleets`);
      const rows = cursor.toArray();
      return { fleets: Number((rows[0] as { n?: number })?.n ?? 0) };
    } catch {
      return { fleets: 0 };
    }
  }
}
