import { describe, expect, it } from "vitest";
import { buildStubEnv, stubQueue } from "../../testing/envStub";
import { createSqliteD1 } from "../../testing/sqliteD1";
import { FleetOrchestrator } from "../orchestrator";

describe("fleet dispatch and execution status", () => {
  it("links new dispatches to D1 outcomes in one read and preserves historical rows", async () => {
    const ledger = createSqliteD1();
    const local = createSqliteD1();
    try {
      local.exec(`CREATE TABLE fleets (
        fleet_id TEXT PRIMARY KEY, element TEXT, status TEXT, claims_count INTEGER,
        records_count INTEGER, started_at TEXT, completed_at TEXT
      );
      INSERT INTO fleets (fleet_id, element, status) VALUES ('old', 'Cu', 'enqueued')`);
      const state = {
        storage: { sql: { exec: (sql: string, ...args: string[]) => {
          const rows = local.raw.prepare(sql).all(...args);
          return { toArray: () => rows };
        } } },
      } as unknown as DurableObjectState;
      const env = buildStubEnv({ LEDGER: ledger.db, RESEARCH_QUEUE: stubQueue() });
      const fleet = new FleetOrchestrator(state, env);
      await fleet.ensureStarted();
      const { results } = await fleet.runFleet({ elements: ["Cu", "Ni", "Al"] });
      const [cu, ni, al] = results.map(r => r.manifold_job!);
      ledger.raw.prepare(
        "UPDATE research_jobs SET outcome='failed', error='insufficient rows', attempts=1, finished_at='then' WHERE job_id=?",
      ).run(cu);
      ledger.raw.prepare(
        "UPDATE research_jobs SET outcome='success', attempts=1, finished_at='now' WHERE job_id=?",
      ).run(ni);
      // Reopen the same DO to exercise the idempotent schema upgrade.
      ledger.resetQueryLog();
      const res = await new FleetOrchestrator(state, env).fetch(new Request("http://internal/fleet/status"));
      expect(res.status).toBe(200);
      expect(await res.json()).toMatchObject({
        fleets: [
          { manifold_job: al, dispatch_status: "enqueued", status: "pending", completed_at: null },
          { manifold_job: ni, status: "success", attempts: 1, completed_at: "now" },
          { manifold_job: cu, status: "failed", error: "insufficient rows", completed_at: "then" },
          { manifold_job: null, status: "enqueued", fleet_id: "old" },
        ],
      });
      expect(ledger.readQueries()).toHaveLength(1);
    } finally {
      ledger.close();
      local.close();
    }
  });
});
