import { expect, it, vi } from "vitest";
import { getHealthSnapshot } from "../observability";
import { buildStubEnv } from "../../testing/envStub";
import { createSqliteD1 } from "../../testing/sqliteD1";

it("reads health counts together and preserves available metrics on a partial ledger", async () => {
  const ledger = createSqliteD1();
  const batch = vi.spyOn(ledger.db, "batch");
  const env = buildStubEnv({ LEDGER: ledger.db });
  try {
    ledger.exec(`
      CREATE TABLE records (id INTEGER);
      CREATE TABLE hypotheses (status TEXT);
      CREATE TABLE claims (id INTEGER);
      CREATE TABLE pending_experiments (status TEXT);
      CREATE TABLE critiques (status TEXT);
      INSERT INTO records VALUES (1), (2), (3);
      INSERT INTO hypotheses VALUES ('proposed'), ('refuted');
      INSERT INTO pending_experiments VALUES ('completed'), ('pending');
      INSERT INTO critiques VALUES ('pending'), ('completed'), ('pending'), ('pending'), ('pending');
    `);
    const counts = { records: 3, hypotheses: 2, claims: 0, pending_experiments: 1, pending_critiques: 4 };
    const snapshot = await getHealthSnapshot(env);
    expect(snapshot).toEqual({ ...counts, cron_runs: [], last_smoketest: null, recent_errors: [] });
    expect(batch).toHaveBeenCalledOnce();
    expect(batch.mock.calls[0][0]).toHaveLength(3);
    const healthyReads = ledger.readQueries().length;

    ledger.exec(`
      ALTER TABLE critiques RENAME TO unavailable_critiques;
      INSERT INTO smoketest_runs (run_id, started_at, overall_outcome) VALUES ('smoke', '2026-01-01', 'fail');
    `);
    ledger.resetQueryLog();
    const partial = await getHealthSnapshot(env);
    expect(partial).toMatchObject({
      ...counts, pending_critiques: null,
      last_smoketest: { run_id: "smoke", overall_outcome: "fail" },
    });
    expect([healthyReads, ledger.readQueries().length]).toEqual([4, 9]);

    ledger.exec(`
      ALTER TABLE unavailable_critiques RENAME TO critiques;
      INSERT INTO cron_runs (run_id, cron_name, started_at, outcome, duration_ms) VALUES
        ('1', 'daily', '2026-01-01', 'ok', 50), ('2', 'daily', '2026-01-02', 'fail', 23);
      INSERT INTO smoketest_runs (run_id, started_at, overall_outcome) VALUES ('prior', '2025-01-01', 'ok');
      INSERT INTO ops_errors (error_id, source, message, occurred_at) VALUES ('1', 'daily', 'late', '2026-01-02');
    `);
    const populated = await getHealthSnapshot(env);
    expect(populated).toEqual({
      ...counts,
      cron_runs: [{ cron_name: "daily", last_started_at: "2026-01-02", last_outcome: "fail", last_duration_ms: 23 }],
      last_smoketest: { run_id: "smoke", started_at: "2026-01-01", overall_outcome: "fail", duration_ms: null },
      recent_errors: [{ source: "daily", message: "late", occurred_at: "2026-01-02" }],
    });
    for (const [table, missing] of [
      ["cron_runs", { cron_runs: [] }],
      ["smoketest_runs", { last_smoketest: null }],
      ["ops_errors", { recent_errors: [] }],
    ] as const) {
      ledger.exec(`ALTER TABLE ${table} RENAME TO unavailable`);
      expect(await getHealthSnapshot(env)).toEqual({ ...populated, ...missing });
      ledger.exec(`ALTER TABLE unavailable RENAME TO ${table}`);
    }
    expect(ledger.businessWrites()).toEqual([]);
  } finally {
    ledger.close();
  }
});
