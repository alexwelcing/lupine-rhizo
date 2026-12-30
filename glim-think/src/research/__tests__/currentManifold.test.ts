import { describe, expect, it, vi } from "vitest";
import { Manifold } from "../../agents/manifold";
import { createSqliteD1 } from "../../testing/sqliteD1";
import { buildStubEnv, stubQueue } from "../../testing/envStub";
import { analyzeElasticMatrix } from "../elasticManifold";
import { analyzeRunManifold } from "../runManifold";
import { latestEvidenceRecordTimestamp, listRecurringCurrentClaims } from "../recurringClaims";
import { enqueueTask } from "../queue";

vi.mock("../../agents/base", () => ({ GlimThinkAgent: class {} }));

describe("current elastic results", () => {
  it("matches an independent pairwise Gram calculation and satisfies the eigenvector equation", () => {
    // Deterministic pseudo-random fixtures, including mixed-sign covariances.
    let seed = 173;
    const random = () => (seed = seed * 16807 % 2147483647) / 2147483647;
    const dot = (x: number[], y: number[]) => x.reduce((sum, v, i) => sum + v * y[i], 0);
    for (const n of [12, 17, 31]) {
      const errors = Array.from({ length: n }, () => [random(), random() - 0.5, random() / 2]);
      const centered = errors.map(x => x.map((v, i) =>
        errors.reduce((sum, y) => sum + (v - y[i]) / n, 0)));
      const gram = centered.map(x => centered.map(y => dot(x, y)));
      const trace = gram.reduce((sum, row, i) => sum + row[i], 0);
      const expected = trace ** 2 / gram.reduce((sum, row) => sum + dot(row, row), 0);
      const rows = errors.flatMap((row, i) => row.map((v, j) => ({
        element: "Cu", potential_label: String(i), property: ["C11", "C12", "C44"][j],
        reference: 200, predicted: 200 * (1 + v), unit: "GPa",
      })));
      const result = analyzeElasticMatrix(rows);
      if (!result.ok) throw new Error(result.error);
      expect(result.pr).toBeCloseTo(expected, 12);
      const v = result.principalDirection!;
      expect(dot(v, v)).toBeCloseTo(1, 12);
      for (const [i, row] of result.covariance.entries()) {
        expect(dot(row, v)).toBeCloseTo(result.eigenvalues[0] * v[i], 12);
      }
    }
  });

  it("retires a stale canonical claim on abstention, leaves another family intact and recovers", async () => {
    const ledger = createSqliteD1();
    const local = createSqliteD1();
    try {
      ledger.exec(`
        CREATE TABLE records(record_id TEXT PRIMARY KEY, element, potential_id, potential_label,
          property, reference REAL, predicted REAL, unit, pair_style, timestamp);
        CREATE INDEX records_element ON records(element, pair_style);
        CREATE TABLE claims(claim_id TEXT PRIMARY KEY, agent_id, claim_type, claim_data,
          evidence_ids, confidence REAL, status, description, created_at, timestamp);
      `);
      const agent = Object.create(Manifold.prototype) as Manifold;
      Object.assign(agent, {
        env: { LEDGER: ledger.db },
        sql: (parts: TemplateStringsArray, ...args: string[]) => local.raw.prepare(parts.join("?")).all(...args),
        queryLedger: (sql: string, ...args: string[]) => ledger.raw.prepare(sql).all(...args),
      });
      const insert = ledger.raw.prepare("INSERT INTO records VALUES (?,?,?,?,?,?,?,?,?,?)");
      for (let i = 0; i < 12; i++) {
        for (const prop of ["C11", "C12", "C44"]) {
          const model = "m" + i;
          insert.run(model + prop, "Cu", model, model, prop, 100, 100 + i, "GPa", "eam", "2026-01-02 15:00:00");
        }
      }
      insert.run("outlier", "Cu", "m0", "m0", "C11", 100, 9999, "GPa", "eam", "2026-01-03");
      const run = () => agent.runAnalysis({ element: "Cu", force: true });
      const first = await run();
      expect(first.ok).toBe(true);
      await agent.runAnalysis({ element: "Cu", family: "eam", force: true });
      expect(await analyzeRunManifold(ledger.db, { element: "all" })).toMatchObject({
        participationRatio: first.pr, matrix: first.matrix, noiseBaseline: first.noise_baseline,
      });
      ledger.exec("DELETE FROM records WHERE record_id = 'm0C44'");
      expect(await run()).toMatchObject({ ok: false, error: "insufficient_complete_observations" });
      const current = await listRecurringCurrentClaims(ledger.db);
      expect(current.map(row => row.recurring_key)).toEqual(["element=Cu|family=eam"]);
      const retired = ledger.raw.prepare("SELECT * FROM claims WHERE claim_id=?").get(first.claim_id!)!;
      expect(retired).toMatchObject({ confidence: null, evidence_ids: "[]" });
      const data = JSON.parse(String(retired.claim_data));
      expect(data).not.toHaveProperty("pr");
      expect(data).not.toHaveProperty("matrix");
      expect(data.previous_success.claim_data.pr).toBe(first.pr);
      expect(data.previous_success.evidence_ids).toHaveLength(36);
      expect((await run()).ok).toBe(false);
      insert.run("m0C44", "Cu", "m0", "m0", "C44", 100, 100, "GPa", "eam", "2026-01-02 15:00:00");
      expect(await run()).toMatchObject({ ok: true, claim_id: first.claim_id });
      expect(await listRecurringCurrentClaims(ledger.db)).toHaveLength(2);
    } finally {
      local.close();
      ledger.close();
    }
  });

  it("only skips an exact scheduled replay, across object restarts and independent element scopes", async () => {
    const ledger = createSqliteD1();
    const locals = new Map<string, ReturnType<typeof createSqliteD1>>();
    try {
      ledger.exec(`
        CREATE TABLE records(record_id TEXT PRIMARY KEY, element, potential_id, potential_label,
          property, reference REAL, predicted REAL, unit, pair_style, timestamp);
        CREATE TABLE claims(claim_id TEXT PRIMARY KEY, agent_id, claim_type, claim_data,
          evidence_ids, confidence REAL, status, description, created_at, timestamp);
      `);
      const insert = ledger.raw.prepare("INSERT INTO records VALUES (?,?,?,?,?,?,?,?,?,?)");
      const elements = "Al Cu Ni Ag Au Pt Pd Pb Fe Cr Mo W V Nb Ta".split(" ");
      for (const element of elements) {
        locals.set(element, createSqliteD1());
        for (let i = 0; i < 12; i++) {
          for (const p of ["C11", "C12", "C44"]) {
            insert.run(element + i + p, element, "m" + i, "m" + i, p, 100, 100 + i, "GPa", "eam", "2026-01-02");
          }
        }
      }
      let revision = "a".repeat(40);
      const run = (element = "Cu", scheduled = true) => {
        const local = locals.get(element)!;
        const agent = Object.create(Manifold.prototype) as Manifold;
        Object.assign(agent, {
          env: { LEDGER: ledger.db, COMMIT_SHA: revision },
          sql: (parts: TemplateStringsArray, ...args: string[]) => local.raw.prepare(parts.join("?")).all(...args),
          queryLedger: (sql: string, ...args: string[]) => ledger.raw.prepare(sql).all(...args),
        });
        return agent.runAnalysis({ element, force: true, reuseUnchanged: scheduled });
      };
      const sweep = async (scheduled = true) => {
        ledger.resetQueryLog();
        const results = await Promise.all(elements.map(el => run(el, scheduled)));
        expect(results.every(r => r.ok)).toBe(true);
        return [results.filter(r => r.cached).length, ledger.businessWrites().length];
      };
      // The legacy force-only path writes all 15 claims again without new inputs.
      expect(await sweep(false)).toEqual([0, 15]);
      expect(await sweep(false)).toEqual([0, 15]);
      expect(await sweep()).toEqual([0, 15]);
      const before = ledger.raw.prepare("SELECT * FROM claims ORDER BY claim_id").all();
      expect(await sweep()).toEqual([15, 0]);
      expect(ledger.raw.prepare("SELECT * FROM claims ORDER BY claim_id").all()).toEqual(before);
      for (const [mutation, error] of [
        ["unit='K'", "insufficient_complete_observations"],
        ["reference=120", "inconsistent_references"],
      ]) {
        ledger.exec("UPDATE records SET " + mutation + " WHERE record_id='Cu0C12'");
        expect(await run()).toMatchObject({ ok: false, error });
        expect(await listRecurringCurrentClaims(ledger.db)).toHaveLength(14);
        expect((await run("Ag")).cached).toBe(true);
        ledger.exec("UPDATE records SET unit='GPa', reference=100 WHERE record_id='Cu0C12'");
        expect((await run()).cached).toBe(false);
        expect((await run()).cached).toBe(true);
      }
      ledger.exec(`UPDATE claims SET claim_data=json_set(claim_data,'$.matrix.contract','elastic-complete-cases-v2')
        WHERE claim_id='current:ManifoldAnalysis:element=Cu:family=all'`);
      expect(await listRecurringCurrentClaims(ledger.db, { claimType: "ManifoldAnalysis" })).toHaveLength(14);
      expect(ledger.raw.prepare("SELECT count(*) AS n FROM claims").get()).toMatchObject({ n: 15 });
      expect(await sweep()).toEqual([14, 1]);
      // Same row count, IDs and timestamps. An evidence edit still invalidates.
      ledger.exec("UPDATE records SET predicted=110 WHERE record_id='Cu0C11'");
      expect(await sweep()).toEqual([14, 1]);
      const hit = await run();
      expect(hit.cached).toBe(true);
      expect(await run("Cu", false)).toEqual({ ...hit, cached: false });
      revision = "b".repeat(40);
      expect((await run()).cached).toBe(false);
      const claim = "WHERE claim_id='current:ManifoldAnalysis:element=Cu:family=all'";
      for (const mutation of [
        "UPDATE records SET timestamp='2026-01-03' WHERE record_id='Cu0C11'",
        "UPDATE records SET potential_label='different' WHERE record_id='Cu0C11'",
        "UPDATE records SET record_id='new-id' WHERE record_id='Cu0C11'",
        "UPDATE claims SET evidence_ids='[]' " + claim,
        "UPDATE claims SET claim_data=json_set(claim_data,'$.pr',42) " + claim,
        "DELETE FROM claims " + claim,
      ]) {
        expect((await run()).cached).toBe(true);
        ledger.exec(mutation);
        expect((await run()).cached, mutation).toBe(false);
      }
      insert.run("copy", "Cu", "m0", "different", "C11", 100, 110, "GPa", "eam", "2026-01-03");
      expect(await run()).toMatchObject({ cached: false, matrix: { duplicate_record_count: 1 } });
      ledger.exec("UPDATE records SET predicted=115 WHERE record_id='copy'");
      expect(await run()).toMatchObject({ ok: false, error: "insufficient_complete_observations" });
      expect(await listRecurringCurrentClaims(ledger.db)).toHaveLength(14);
      ledger.exec("DELETE FROM records WHERE record_id='copy'");
      expect((await run()).cached).toBe(false);
      ledger.exec("CREATE TRIGGER abort_write BEFORE INSERT ON claims BEGIN SELECT RAISE(ABORT,'fixture'); END");
      ledger.exec("UPDATE records SET predicted=109 WHERE record_id='new-id'");
      await expect(run()).rejects.toThrow("fixture");
      ledger.exec("DROP TRIGGER abort_write");
      expect((await run()).cached).toBe(false);
      expect((await run()).cached).toBe(true);
      revision = "";
      expect((await run()).cached).toBe(false);
      expect((await run()).cached).toBe(false);
    } finally {
      for (const local of locals.values()) local.close();
      ledger.close();
    }
  });

  it("compares ISO offsets and SQLite UTC timestamps chronologically", () => {
    const source = ["2026-04-01T09:15:00+03:00", "2026-04-01 08:00:00", "unknown", null];
    expect(latestEvidenceRecordTimestamp(source)).toBe("2026-04-01T08:00:00.000Z");
    expect(latestEvidenceRecordTimestamp(source.reverse())).toBe("2026-04-01T08:00:00.000Z");
    expect(latestEvidenceRecordTimestamp(["not a date", ""])).toBeNull();
  });

  it("reserves one queue job for concurrent producers sharing a dedup key", async () => {
    const ledger = createSqliteD1();
    const queue = stubQueue();
    const env = buildStubEnv({ LEDGER: ledger.db, RESEARCH_QUEUE: queue });
    try {
      const submit = () => enqueueTask(env, {
        kind: "manifold_analysis", element: "Cu", dedup_key: "one-sweep", enqueued_at: new Date().toISOString(),
      });
      const results = await Promise.all([submit(), submit(), submit()]);
      expect(new Set(results.map(r => r.job_id)).size).toBe(1);
      expect(results.filter(r => r.status === "enqueued")).toHaveLength(1);
      expect(queue.sent).toHaveLength(1);
      expect(ledger.raw.prepare("SELECT COUNT(*) AS n FROM research_jobs").get()?.n).toBe(1);
    } finally {
      ledger.close();
    }
  });
});
