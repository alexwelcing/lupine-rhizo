import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { buildStubEnv } from "../../testing/envStub";
import { createSqliteD1 } from "../../testing/sqliteD1";
import { evaluateHypothesis } from "../evaluate";
import { hypothesisTest, latestHypothesisTest, publicHypothesis, testClaimPrefix } from "../hypothesisTests";

const synthesize = vi.hoisted(() => vi.fn());
vi.mock("../../agents/named-stub", () => ({
  getNamedAgentStub: async () => ({ synthesize }),
}));

const fs = (globalThis as unknown as {
  process: { getBuiltinModule(name: string): { readFileSync(path: string, encoding: string): string } };
}).process.getBuiltinModule("node:fs");
const seed = fs.readFileSync("migrations/0001_hypotheses.sql", "utf8")
  + fs.readFileSync("migrations/0008_seed_research_hypotheses.sql", "utf8");
const lam = { id: "h_lam_consistency_Cu", title: "MACE+CHGNet+Orb agree on Cu elastic constants" };
let ledger: ReturnType<typeof createSqliteD1>;
const evaluate = (id = lam.id) => evaluateHypothesis(buildStubEnv({ LEDGER: ledger.db }), id);
const models = ["mace-mp-0", "chgnet", "orb-v3"];

function insert(element: string, model: string, values: number[], style = "mlip") {
  const statement = ledger.raw.prepare("INSERT INTO records VALUES (?,?,?,?,?,?,?,?,?)");
  values.forEach((predicted, i) => {
    const property = ["C11", "C12", "C44"][i];
    statement.run(`${element}-${model}-${property}`, element, model, model, style, property, 100, predicted, "GPa");
  });
}

describe("named hypothesis screens", () => {
  beforeEach(() => {
    ledger = createSqliteD1();
    ledger.exec(seed + `
      CREATE TABLE records(record_id TEXT PRIMARY KEY, element, potential_id, potential_label,
        pair_style, property, reference REAL, predicted REAL, unit);
      CREATE TABLE claims(claim_id TEXT PRIMARY KEY, agent_id, claim_type, claim_data,
        evidence_ids, confidence REAL, status, description, created_at);
    `);
    synthesize.mockReset().mockResolvedValue({ text: "Interpretation", provider: "anthropic", modelId: "claude-test" });
  });
  afterEach(() => ledger.close());

  it("binds only matching statements in the real seed and hides legacy confidence", () => {
    const rows = ledger.raw.prepare("SELECT id, title FROM hypotheses").all() as typeof lam[];
    expect(rows.filter(hypothesisTest)).toHaveLength(74);
    expect(publicHypothesis({ ...lam, confidence: 0.85 })).toMatchObject({ confidence: null, test_name: "elastic_spread" });
    expect(hypothesisTest({ ...lam, title: "Cu melts" })).toBeUndefined();
    expect(hypothesisTest({ ...lam, id: "other" })).toBeUndefined();
  });

  it("accepts the evaluator's unscored panel receipt privately without adding evidence to public detail", async () => {
    const id = "h_orthogonal_mlip_errors_mace_chgnet";
    const h = ledger.raw.prepare("SELECT id, title FROM hypotheses WHERE id=?").get(id) as typeof lam;
    insert("Ag", "chgnet", [100]);
    ledger.exec("INSERT INTO records SELECT 'other', element, potential_id, potential_label, pair_style, property, reference, 101, unit FROM records");
    const result = await evaluate(id);
    expect(synthesize).not.toHaveBeenCalled();
    const detail = { claim_id: result.claim_id, created_at: expect.any(String),
      verdict: "insufficient_data", reason: "conflicting measurements: Ag/C11/chgnet" };
    expect(await latestHypothesisTest(ledger.db, h)).toEqual(detail);
    expect(await latestHypothesisTest(ledger.db, h, "boundedReview")).toEqual({
      ...detail, inputProof: expect.stringMatching(/^[0-9a-f]{64}$/),
    });
    for (const field of ["agent_id='another-writer'", "confidence=0.5", "status='withdrawn'"]) {
      ledger.exec("UPDATE claims SET agent_id='glim-think:auto-evaluator', confidence=NULL, status='proposed'");
      ledger.exec("UPDATE claims SET " + field);
      expect(await latestHypothesisTest(ledger.db, h, "boundedReview")).toBeNull();
      expect(await latestHypothesisTest(ledger.db, h)).toEqual(detail);
    }
  });

  it("reads only the exact claim prefix and never skips a newer invalid attempt", async () => {
    const id = "h_orthogonal_mlip_errors_mace_chgnet";
    const h = ledger.raw.prepare("SELECT id, title FROM hypotheses WHERE id=?").get(id) as typeof lam;
    const prefix = testClaimPrefix(id);
    expect(new TextEncoder().encode(prefix + "*").length).toBe(51);
    const original = await evaluate(id);
    expect(synthesize).not.toHaveBeenCalled();
    const add = ledger.raw.prepare(`INSERT INTO claims (claim_id, claim_type, claim_data, created_at)
      SELECT ?, ?, '{}', created_at FROM claims WHERE claim_id = ?`);
    for (const key of [prefix.slice(0, -1), prefix.slice(0, -1) + "\x60", prefix.toUpperCase() + "other"]) {
      add.run(key, "AutoHypothesisEvaluation", original.claim_id);
    }
    add.run(prefix + "annotation", "Other", original.claim_id);
    expect(await latestHypothesisTest(ledger.db, h)).toMatchObject({
      claim_id: original.claim_id, verdict: "insufficient_data",
    });
    // Same timestamp, higher rowid. The malformed attempt supersedes the old one.
    add.run(prefix + "later", "AutoHypothesisEvaluation", original.claim_id);
    expect(await latestHypothesisTest(ledger.db, h)).toBeNull();
  });

  it("bounds the claims search by both ends of the ID range on the shipped schema", async () => {
    const scratch = createSqliteD1({ bootstrapEvaluations: false });
    try {
      scratch.exec(fs.readFileSync("schema.sql", "utf8"));
      await latestHypothesisTest(scratch.db, lam);
      const [lookup] = scratch.readQueries();
      const plan = scratch.raw.prepare("EXPLAIN QUERY PLAN " + lookup.sql).all(...lookup.bindings as string[]);
      expect(plan.some(r => /SEARCH claims .*claim_id>\? AND claim_id<\?/.test(String(r.detail)))).toBe(true);
    } finally {
      scratch.close();
    }
  });

  it("abstains without loading records, scoring or calling a model for unregistered hypotheses", async () => {
    ledger.exec("DROP TABLE records");
    expect(await evaluate("h_classical_outlier_Cu")).toMatchObject({
      test_name: null, verdict: "no_test", confidence: null, tested_hypotheses: [],
    });
    expect(synthesize).not.toHaveBeenCalled();
    expect(ledger.raw.prepare("SELECT claim_type, confidence FROM claims").get())
      .toMatchObject({ claim_type: "HypothesisEvaluationAbstention", confidence: null });
  });

  it("measures model spread by property only on the named element and links the source observations", async () => {
    insert("Cu", models[0], [100, 105, 100]);
    insert("Cu", models[1], [100, 110, 130]);
    insert("Cu", models[2], [100, 100, 100]);
    insert("Ag", models[0], [400, 400, 400]);
    insert("Cu", "unrelated", [200, 200, 200]);
    ledger.exec("INSERT INTO records SELECT 'repeat', element, potential_id, potential_label, pair_style, property, reference, predicted, unit FROM records WHERE record_id = 'Cu-chgnet-C11'");
    const result = await evaluate();
    expect(result).toMatchObject({
      test_name: "elastic_spread", verdict: "measured", tested_hypotheses: [lam.id],
      metrics: { C11_spread_over_reference: 0, C12_spread_over_reference: 0.1, C44_spread_over_reference: 0.3 },
      confidence: null, n_records: 9, provider: "anthropic", model_id: "claude-test",
    });
    expect(synthesize).toHaveBeenCalledTimes(1);
    const claim = ledger.raw.prepare("SELECT * FROM claims").get()!;
    expect(claim).toMatchObject({ agent_id: "theorist+claude-test", confidence: null });
    expect(JSON.parse(String(claim.evidence_ids))).toContain("record:Cu-chgnet-C44");
    expect(await latestHypothesisTest(ledger.db, lam)).toMatchObject({ claim_id: result.claim_id, verdict: "measured" });
    ledger.exec("DELETE FROM records WHERE potential_id = 'orb-v3'");
    await evaluate();
    expect(await latestHypothesisTest(ledger.db, lam)).toMatchObject({ verdict: "insufficient_data" });
    expect(synthesize).toHaveBeenCalledTimes(1);
  });

  it("invalidates stale measurements even if the count and spread stay the same", async () => {
    for (const model of models) insert("Cu", model, [100, 110, 120]);
    const result = await evaluate();
    insert("Ag", models[0], [105, 110, 120]);
    expect(await latestHypothesisTest(ledger.db, lam)).toMatchObject({ claim_id: result.claim_id });
    ledger.exec("UPDATE records SET predicted = predicted + 1 WHERE element = 'Cu'");
    expect(await latestHypothesisTest(ledger.db, lam)).toBeNull();
    const fresh = await evaluate();
    expect(await latestHypothesisTest(ledger.db, lam)).toMatchObject({ claim_id: fresh.claim_id });
    ledger.exec("DELETE FROM records WHERE element = 'Cu' AND property = 'C44'");
    expect(await latestHypothesisTest(ledger.db, lam)).toBeNull();
    await evaluate();
    expect(await latestHypothesisTest(ledger.db, lam)).toMatchObject({ verdict: "insufficient_data" });
    ledger.exec("UPDATE records SET predicted = predicted - 1 WHERE element = 'Cu'");
    expect(await latestHypothesisTest(ledger.db, lam)).toBeNull();
    expect(synthesize).toHaveBeenCalledTimes(2);
  });

  it.each([
    "UPDATE claims SET claim_data = json_set(claim_data, '$.metrics.C11_spread_over_reference', 0.999)",
    "UPDATE claims SET claim_data = json_remove(claim_data, '$.inputs_sha256')",
    "UPDATE claims SET claim_type = 'HypothesisEvaluationAbstention'",
    "UPDATE claims SET evidence_ids = '[]'",
  ])("rejects unsupported or altered results (%s)", async sql => {
    for (const model of models) insert("Cu", model, [100, 110, 120]);
    await evaluate();
    ledger.exec(sql);
    expect(await latestHypothesisTest(ledger.db, lam)).toBeNull();
  });

  it("avoids advancing or publishing a superseded result during synthesis", async () => {
    for (const model of models) insert("Cu", model, [100, 110, 120]);
    synthesize.mockImplementationOnce(async () => {
      ledger.exec("DELETE FROM records WHERE property = 'C44'");
      return { text: "Outdated interpretation" };
    });
    await expect(evaluate()).rejects.toThrow("observations changed");
    expect(ledger.raw.prepare("SELECT status FROM hypotheses WHERE id = ?").get(lam.id)).toMatchObject({ status: "proposed" });
    expect(ledger.raw.prepare("SELECT count(*) AS n FROM claims").get()).toMatchObject({ n: 0 });
  });

  it.each([
    "DELETE FROM records WHERE property = 'C44'",
    "UPDATE records SET predicted = NULL WHERE property = 'C44'",
    "UPDATE records SET unit = 'Pa' WHERE property = 'C11'",
    "UPDATE records SET reference = 70 WHERE potential_id = 'chgnet'",
    "INSERT INTO records VALUES ('extra','Cu','chgnet','chgnet','mlip','C11',100,101,'GPa')",
  ])("does not substitute unrelated observations for missing or conflicting data (%s)", async sql => {
    for (const model of models) insert("Cu", model, [100, 110, 120]);
    ledger.exec(sql);
    for (const model of models) insert("Ag", model, [100, 110, 120]);
    expect(await evaluate()).toMatchObject({ verdict: "insufficient_data", confidence: null });
    expect(synthesize).not.toHaveBeenCalled();
  });

  it("tests signed error directions on both elements and skips zero vectors", async () => {
    for (const model of models) {
      insert("Cu", model, [110, 100, 100]);
      insert("Ag", model, [90, 100, 100]);
    }
    synthesize.mockRejectedValueOnce(new Error("model unavailable"));
    const result = await evaluate("h_pair_Cu_Ag");
    expect(result).toMatchObject({
      test_name: "element_pair_alignment", n_records: 18,
      metrics: { chgnet_cosine: -1 }, narrative_error: "Theorist synthesis failed",
    });
    ledger.exec("UPDATE records SET predicted = reference WHERE element = 'Ag'");
    expect(await evaluate("h_pair_Cu_Ag")).toMatchObject({ verdict: "insufficient_data" });
  });

  it("distinguishes orthogonal from coherent MLIP errors", async () => {
    for (const el of ["Ag", "Nb", "Pd"]) {
      insert(el, models[0], [105, 100, 100]);
      insert(el, models[1], [100, 110, 100]);
    }
    insert("Pd", models[2], [130, 100, 100]);
    expect(await evaluate("h_orthogonal_mlip_errors_mace_chgnet")).toMatchObject({
      test_name: "error_orthogonality", metrics: { Ag_cosine: 0, Nb_cosine: 0, Pd_cosine: 0 },
    });
    expect(await evaluate("h_pd_coherent_mlip_error_mode")).toMatchObject({
      test_name: "error_coherence", metrics: { "mace-mp-0_orb-v3_cosine": 1, "chgnet_orb-v3_cosine": 0 },
    });
  });

  it("compares equal-dimensional projections on the same complete classical cohort", async () => {
    for (let i = 0; i < 12; i++) {
      const shared = i % 2 === 0 ? 90 : 110;
      insert("Cu", `e${i}`, [shared, shared, i % 4 < 2 ? 90 : 110], "eam");
    }
    insert("Cu", "incomplete", [500, 500], "eam");
    insert("Cu", "chgnet", [130, 130, 130]);
    const result = await evaluate("h_property_split_Cu");
    expect(result).toMatchObject({
      verdict: "measured", n_records: 36, test_name: "axis_sensitivity",
      metrics: { classical_n: 12, pr_without_C11: 2, pr_without_C12: 2, pr_without_C44: 1 },
    });
  });

  it.each([
    ["h_ribbon_persistence_Cu", "85c4060bf8da7617006c4fcf40344491152badf142d1c371f12453b7153e2dbd"],
    ["h_mlip_escape_Cu", "add626b1aa839e053be9b98196c07479dd98d22a554ba3eeda7a1636430d296a"],
  ])("keeps the input digest but refuses mismatched classical and MLIP references for %s", async (id, digest) => {
    for (let i = 0; i < 12; i++) insert("Cu", `e${i}`, [90+i, 90+i, 90+i], "eam");
    for (const model of models) insert("Cu", model, [100, 100, 100]);
    ledger.exec("UPDATE records SET reference=120 WHERE pair_style='mlip'");
    const h = ledger.raw.prepare("SELECT id, title FROM hypotheses WHERE id=?").get(id) as typeof lam;
    // Fingerprints from 703ef0a. All three MLIPs agree internally.
    const result = await evaluate(id);
    expect(result).toMatchObject({
      inputs_sha256: digest, verdict: "insufficient_data", n_records: 0,
      tested_hypotheses: [], reason: "augmented: inconsistent_references",
    });
    expect(synthesize).not.toHaveBeenCalled();
    expect(ledger.raw.prepare("SELECT claim_type, evidence_ids FROM claims").get())
      .toMatchObject({ claim_type: "HypothesisEvaluationAbstention", evidence_ids: "[]" });
    expect(await latestHypothesisTest(ledger.db, h)).toMatchObject({ verdict: "insufficient_data" });
    ledger.exec(`UPDATE claims SET claim_type='AutoHypothesisEvaluation',
      claim_data=json_set(claim_data,'$.verdict','measured')`);
    expect(await latestHypothesisTest(ledger.db, h)).toBeNull();
    ledger.exec("UPDATE records SET reference=100 WHERE pair_style='mlip'");
    insert("Cu", "partial", [90], "eam");
    ledger.exec("UPDATE records SET reference=120 WHERE potential_id='partial'");
    expect(await evaluate(id)).toMatchObject({ verdict: "measured", n_records: 45 });
  });

  it("rejects discordant classical axes and invalid-unit duplicates without a model", async () => {
    for (let i = 0; i < 12; i++) insert("Cu", `e${i}`, [90+i, 90+i, i % 2 ? 95 : 105], "eam");
    ledger.exec("UPDATE records SET reference=105 WHERE record_id='Cu-e1-C12'");
    expect(await evaluate("h_property_split_Cu")).toMatchObject({
      verdict: "insufficient_data", reason: "inconsistent_references",
    });
    ledger.exec("UPDATE records SET reference=100");
    ledger.exec(`INSERT INTO records SELECT 'repeat', element, potential_id, potential_label, pair_style,
      property, reference, predicted, 'K' FROM records WHERE record_id='Cu-e1-C12'`);
    expect(await evaluate("h_property_split_Cu")).toMatchObject({
      verdict: "insufficient_data", reason: "insufficient_complete_observations",
    });
    expect(synthesize).not.toHaveBeenCalled();
  });

  it("requires a classical baseline above the sample floor and compares MLIP additions separately", async () => {
    for (const model of models) insert("Cu", model, [100, 100, 100]);
    for (let i = 0; i < 11; i++) insert("Cu", `e${i}`, [90+i, 90+i, 90+i], "eam");
    expect(await evaluate("h_ribbon_persistence_Cu")).toMatchObject({ verdict: "insufficient_data" });
    insert("Cu", "e11", [101, 101, 101], "eam");
    expect(await evaluate("h_ribbon_persistence_Cu")).toMatchObject({
      verdict: "measured", metrics: { classical_n: 12, augmented_n: 15, chgnet_ribbon: true, augmented_ribbon: true },
    });
    expect(await evaluate("h_mlip_escape_Cu")).toMatchObject({ metrics: { crossed_pr_2: false } });
  });

  it("propagates write failures and never resets resolved statuses", async () => {
    for (const model of models) insert("Cu", model, [105, 110, 115]);
    ledger.exec(`UPDATE hypotheses SET status='refuted' WHERE id = '${lam.id}'`);
    await evaluate();
    expect(ledger.raw.prepare("SELECT status FROM hypotheses WHERE id = ?").get(lam.id)).toMatchObject({ status: "refuted" });
    ledger.exec("DROP TABLE claims");
    await expect(evaluate()).rejects.toThrow(/claims/);
  });
});
