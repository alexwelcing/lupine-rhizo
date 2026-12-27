import { expect, it } from "vitest";
import { getHealthSnapshot } from "../observability";
import { buildStubEnv } from "../../testing/envStub";
import { createSqliteD1 } from "../../testing/sqliteD1";

it("reads health counts together and preserves available metrics on a partial ledger", async () => {
  const ledger = createSqliteD1();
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
    expect(snapshot).toMatchObject(counts);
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
  } finally {
    ledger.close();
  }
});
