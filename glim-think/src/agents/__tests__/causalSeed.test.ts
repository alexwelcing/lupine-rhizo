import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createSqliteD1 } from "../../testing/sqliteD1";
import { Causal } from "../causal";

vi.mock("../base", () => ({ GlimThinkAgent: class {} }));

describe("causal agent on the elastic ledger", () => {
  let ledger: ReturnType<typeof createSqliteD1>;
  let agent: Causal;

  beforeEach(() => {
    ledger = createSqliteD1();
    ledger.exec(`
      CREATE TABLE records (
        record_id TEXT PRIMARY KEY, element TEXT, potential_id TEXT, potential_label TEXT,
        pair_style TEXT, property TEXT, reference REAL, predicted REAL, unit TEXT,
        provenance TEXT, agent_id TEXT, timestamp TEXT
      );
      CREATE TABLE claims (
        claim_id TEXT PRIMARY KEY, agent_id TEXT, claim_type TEXT, claim_data TEXT,
        evidence_ids TEXT, confidence REAL, status TEXT, description TEXT,
        created_at TEXT, timestamp TEXT
      );`);
    // Node's sqlite binds numbered parameters by name. Adapt D1's
    // positional bindings including the repeated timestamp in the claim.
    const prepare = ledger.db.prepare;
    ledger.db.prepare = (sql: string) => {
      const positions = [...sql.matchAll(/\?(\d+)/g)].map(m => Number(m[1]) - 1);
      if (!positions.length) return prepare(sql);
      const stmt = prepare(sql.replace(/\?\d+/g, "?"));
      const bind = stmt.bind;
      stmt.bind = (...values: unknown[]) => bind(...positions.map(p => values[p]));
      return stmt;
    };
    agent = Object.create(Causal.prototype);
    Object.assign(agent, {
      env: { LEDGER: ledger.db },
      onStart: async () => {},
      queryLedger: async (sql: string) => ledger.raw.prepare(sql).all(),
    });
  });
  afterEach(() => ledger.close());

  function source(id: string, label: string, provenance: string, axis = "C11", model = label) {
    ledger.raw.prepare(`INSERT INTO records VALUES
      (?, 'Al', ?, ?, 'mlip', ?, 100, 98, 'GPa', ?, 'agent', '2026-01-10 12:00:00')`)
      .run(id, model, label, axis, provenance);
  }
  const four = JSON.stringify({ a0_optimized: 4.02 });
  const stored = () => ledger.raw.prepare("SELECT * FROM records WHERE property='a0'").all();

  it("survives malformed legacy JSON, collapses repeated axes, and preserves source evidence on replay", async () => {
    source("legacy", "old", "{broken");
    source("legacy2", "old", "plain text", "C12");
    source("unrelated", "other", "{}");
    source("c12", "fit", four, "C12");
    source("c11", "fit", four);
    expect(await agent.runMultiPropertySeed()).toMatchObject({
      ok: true, summary: { candidates: 1, inserted: 1, already_present: 0, malformed_provenance_rows: 2 },
    });
    const first = stored();
    expect(first).toMatchObject([{ record_id: "a0::fit::Al", reference: 4.05, predicted: 4.02, unit: "angstrom" }]);
    expect(JSON.parse(String(first[0].provenance))).toMatchObject({ source_record_ids: ["c11", "c12"] });
    expect(await agent.runMultiPropertySeed()).toMatchObject({
      ok: true, summary: { inserted: 0, already_present: 1, by_element: { Al: 1 } },
    });
    expect(stored()).toEqual(first);
    const claims = ledger.raw.prepare("SELECT * FROM claims").all();
    expect(claims).toHaveLength(1);
    expect(JSON.parse(String(claims[0].evidence_ids))).toEqual(["record:c11", "record:c12"]);
    expect(JSON.parse(String(claims[0].claim_data)).current_state.evidence_record_timestamp)
      .toBe("2026-01-10T12:00:00.000Z");
  });

  it("refuses corrupt or wrongly dimensioned inputs without inventing a measurement", async () => {
    for (const value of [true, "4.2nm", null, -4, 800]) {
      source(String(value), String(value), JSON.stringify({ a0_optimized: value }));
    }
    source("wrong", "wrong", JSON.stringify({ a0_optimized: 0.402, a0_unit: "nm" }));
    source("wrong2", "wrong2", JSON.stringify({ a0_optimized: 4, a0_optimized_unit: "GPa" }));
    expect(await agent.runMultiPropertySeed()).toMatchObject({
      ok: false, summary: { invalid: 7, outcome: "insufficient_data", inserted: 0 },
    });
    expect(stored()).toEqual([]);
  });

  it("abstains on disagreements across axes, identities or existing evidence without overwrites", async () => {
    source("record", "saved", four);
    await agent.runMultiPropertySeed();
    ledger.exec("UPDATE records SET predicted=4.11 WHERE property='a0'");
    const first = stored();
    source("a", "pred", four);
    source("b", "pred", '{"a0_optimized":4.1}', "C44");
    source("c", "collision", four, "C11", "one");
    source("d", "collision", four, "C12", "two");
    source("e", "alias", four, "C11", "other");
    source("f", "alias2", four, "C12", "other");
    expect(await agent.runMultiPropertySeed()).toMatchObject({
      ok: false, summary: { conflicts: 5, already_present: 0, inserted: 0 },
    });
    expect(stored()).toEqual(first);
  });

  it("rolls back a failed record batch and surfaces claim failures to the queue", async () => {
    source("a", "fit1", four);
    source("b", "fit2", four);
    ledger.exec(`CREATE TRIGGER blocked BEFORE INSERT ON records WHEN NEW.potential_id='fit2'
      BEGIN SELECT RAISE(ABORT, 'record write failed'); END;`);
    expect(await agent.runMultiPropertySeed()).toMatchObject({ ok: false, error: expect.stringContaining("record write failed") });
    expect(stored()).toEqual([]);
    ledger.exec("DROP TRIGGER blocked; DROP TABLE claims;");
    expect(await agent.runMultiPropertySeed()).toMatchObject({ ok: false, error: expect.stringContaining("claims") });
    expect(stored()).toHaveLength(2);
  });

  function panel() {
    const insert = ledger.raw.prepare(`INSERT INTO records
      (record_id, element, property, reference, predicted, unit, provenance, potential_id)
      VALUES (?, ?, ?, ?, ?, 'GPa', 'private-marker', 'one')`);
    for (const p of ["C11", "C12", "C44"]) {
      for (const [i, el] of ["Al", "Cu", "Ag", "Mo", "V", "W"].entries()) {
        const ref = 100 + (i % 3 - 1) * (i < 3 ? 10 : 40);
        insert.run(el + p, el, p, ref, ref);
      }
    }
  }

  const screens = () => [agent.runDataIntegrityScreen(), agent.runStructureScaleFreeScreen(),
    agent.runStructurePropertyScreen()];

  it("does not infer contamination or underprediction from perfect agreement", async () => {
    panel();
    const [clean, scale] = await Promise.all(screens());
    expect(clean.summary).toMatchObject({ fcc_contam_rate: 0, bcc_contam_rate: 0, fcc_clean_r: 1, bcc_clean_r: 1 });
    expect.soft(JSON.stringify(clean.summary)).not.toMatch(/ARTIFACT|dominated|genuine/i);
    expect(scale.summary).toMatchObject({ fcc_rel_mae: 0, fcc_pearson_r: 1, range_restricted: false });
    expect(JSON.stringify(scale.summary)).not.toMatch(/large relative error|under-predict/i);
    for (const call of await Promise.all(screens())) {
      expect(call).toMatchObject({ ok: true, summary: { screen_result: "threshold_not_met", descriptive_only: true } });
    }
    const rows = ledger.raw.prepare("SELECT confidence, description, claim_data FROM claims").all();
    expect(rows).toHaveLength(3);
    expect(rows.every(row => row.confidence === null)).toBe(true);
    expect(JSON.stringify(rows)).not.toMatch(/ARTIFACT|under-predict|private-marker/i);
    expect(ledger.raw.prepare("SELECT count(*) AS n FROM records").get()).toEqual({ n: 18 });
  });

  it.each([
    "UPDATE records SET element='Cu', potential_id='two' WHERE record_id='AgC12'",
    "UPDATE records SET element='Cu', reference=100 WHERE record_id='AgC12'",
    "DELETE FROM records WHERE property='C12'",
    "UPDATE records SET predicted=100 WHERE property='C12'",
    "UPDATE records SET reference=100 WHERE property='C12'",
    "UPDATE records SET unit='Pa' WHERE record_id='AlC12'",
    "UPDATE records SET predicted=NULL WHERE record_id='AlC12'",
    "UPDATE records SET element='unknown' WHERE record_id='AlC12'",
  ])("abstains on partial, degenerate or incompatible panels (%s)", async sql => {
    panel();
    ledger.exec(sql);
    const results = await Promise.all(screens());
    for (const [i, key] of ["shield_survives_cleaning", "range_restricted", "cauchy_localized"].entries()) {
      expect(results[i]).toMatchObject({ ok: true,
        summary: { [key]: null, screen_result: "insufficient_data", descriptive_only: true } });
    }
  });

  it("reports each threshold only on its own evidence and retains no raw source text", async () => {
    panel();
    ledger.exec("UPDATE records SET predicted=CASE WHEN element='Cu' THEN 98 ELSE 101 END WHERE element IN ('Al','Cu','Ag')");
    expect(await agent.runDataIntegrityScreen()).toMatchObject({
      summary: { shield_survives_cleaning: true, screen_result: "threshold_met" },
    });
    expect(await agent.runStructureScaleFreeScreen()).toMatchObject({
      summary: { range_restricted: true, screen_result: "threshold_met" },
    });
    ledger.exec("UPDATE records SET predicted=reference WHERE property='C11'");
    expect(await agent.runStructurePropertyScreen()).toMatchObject({
      summary: { cauchy_localized: true, screen_result: "threshold_met" },
    });
    ledger.exec("UPDATE records SET predicted=2000 WHERE record_id='AlC11'");
    const clean = await agent.runDataIntegrityScreen();
    expect(clean.summary).toMatchObject({ shield_survives_cleaning: null, screen_result: "insufficient_data" });
    expect(JSON.stringify(clean)).not.toContain("private-marker");
    expect(JSON.stringify(ledger.raw.prepare("SELECT claim_data FROM claims").all())).not.toContain("private-marker");
  });
});
