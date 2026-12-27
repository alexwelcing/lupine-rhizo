import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { createLabBroadcast } from "../scheduled";
import { buildStubEnv } from "../testing/envStub";
import { createSqliteD1, type SqliteD1Harness } from "../testing/sqliteD1";

describe("lab broadcast counts", () => {
  let ledger: SqliteD1Harness;

  beforeEach(() => {
    ledger = createSqliteD1();
    ledger.exec(`
      CREATE TABLE records (id INTEGER);
      CREATE TABLE claims (id INTEGER);
      CREATE TABLE hypotheses (status TEXT);
      INSERT INTO records VALUES (1), (2), (3), (4);
      INSERT INTO claims VALUES (1), (2), (3);
      INSERT INTO hypotheses VALUES ('proposed'), ('testing'), ('confirmed'), ('refuted');
    `);
  });
  afterEach(() => ledger.close());

  it.each([
    { source: "smoketest", hasCritiques: true, reads: 1 },
    { source: "cron-hourly", hasCritiques: false, reads: 5 },
  ])("publishes available counts with critiques table present=$hasCritiques", async ({ source, hasCritiques, reads }) => {
    if (hasCritiques) {
      ledger.exec(`
        CREATE TABLE critiques (status TEXT);
        INSERT INTO critiques VALUES ('pending'), ('completed');
      `);
    }
    const env = buildStubEnv({ LEDGER: ledger.db });
    const broadcast = await createLabBroadcast(env, source);
    const summary = { records: 4, claims: 3, hypotheses: 2, pending_critiques: hasCritiques ? 1 : 0 };
    expect(broadcast.summary).toEqual(summary);
    expect(ledger.raw.prepare("SELECT * FROM lab_broadcasts").get()).toMatchObject({
      broadcast_id: broadcast.id,
      cadence: source,
      created_at: broadcast.timestamp,
      status: "published",
      metrics: JSON.stringify(summary),
      summary: `4 records · 3 claims · 2 active hypotheses · ${summary.pending_critiques} pending critiques`,
    });
    expect(ledger.businessWrites()).toHaveLength(1);
    expect(ledger.readQueries()).toHaveLength(reads);
  });
});
