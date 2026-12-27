import { expect, it, vi } from "vitest";
import { buildStubEnv } from "../../testing/envStub";
import { createSqliteD1 } from "../../testing/sqliteD1";
import { evaluateHypothesis } from "../evaluate";
import { comprehendPaper, iterateOnHypothesis } from "../insights";

const generate = vi.hoisted(() => vi.fn());
vi.mock("../../agents/named-stub", () => ({ getNamedAgentStub: async () => ({ synthesize: async () => ({ text: "Review." }) }) }));
vi.mock("ai", () => ({ generateText: generate }));
vi.mock("../../agents/models", () => ({
  selectDeepRoute: async () => ({ model: {}, modelId: "stub", provider: "anthropic" }),
  extractUsageTokens: () => 7,
}));

it("reads fresh paper and hypothesis inputs together and never generates on missing inputs", async () => {
  const ledger = createSqliteD1();
  const env = buildStubEnv({ LEDGER: ledger.db });
  const pair = { paper_doi: "p", hypothesis_id: "h" };
  generate.mockResolvedValue({ text: "RELEVANCE: 0.8\nVERDICT: supports\nKEY_FINDING: Sample." });
  try {
    ledger.exec(`
      CREATE TABLE literature_papers (doi TEXT PRIMARY KEY, arxiv_id, title, abstract, authors_json, year, venue, source);
      CREATE TABLE hypotheses (id TEXT PRIMARY KEY, title, status, confidence);
      INSERT INTO literature_papers VALUES ('p', NULL, 'Paper A', 'Text', '[]', 2025, NULL, 'arxiv');
      INSERT INTO hypotheses VALUES ('h', 'Hypothesis A', 'proposed', NULL);
    `);
    expect(await comprehendPaper(env, pair)).toMatchObject({
      ok: true, paper_title: "Paper A", hypothesis_title: "Hypothesis A", tokens_spent: 7,
    });
    expect(generate.mock.calls[0][0].prompt).toContain("Current status: proposed");
    ledger.exec("UPDATE hypotheses SET status='testing', confidence=0.5");
    await comprehendPaper(env, pair);
    expect(generate.mock.calls[1][0].prompt).toContain("Current status: testing");
    expect(generate.mock.calls[1][0].prompt).not.toContain("confidence: 0.5");
    expect(ledger.readQueries()).toHaveLength(2);
    expect(ledger.businessWrites()[0].bindings.slice(1, 6)).toEqual(["p", "h", "Sample.", 0.8, "supports"]);

    const missingPaper = { ok: false, tokens_spent: 0, error: "paper not found: missing" };
    const missingHyp = { ok: false, tokens_spent: 0, error: "hypothesis not found: h" };
    ledger.exec("DELETE FROM hypotheses");
    expect(await comprehendPaper(env, pair)).toMatchObject(missingHyp);
    ledger.exec("DROP TABLE hypotheses");
    expect(await comprehendPaper(env, pair)).toMatchObject(missingHyp);
    expect(await comprehendPaper(env, { ...pair, paper_doi: "missing" })).toMatchObject(missingPaper);
    ledger.exec("DROP TABLE literature_papers");
    expect(await comprehendPaper(env, pair)).toMatchObject({ ...missingPaper, error: "paper not found: p" });
    expect(generate).toHaveBeenCalledTimes(2);
    expect(ledger.businessWrites()).toHaveLength(2);
  } finally {
    ledger.close();
  }
});


it("keeps model recommendations separate from measurements and propagates failed claim writes", async () => {
  const ledger = createSqliteD1();
  const env = buildStubEnv({ LEDGER: ledger.db });
  const opts = { hypothesis_id: "h_lam_consistency_Cu", max_rounds: 1 };
  generate.mockResolvedValue({ text: "VERDICT: supports\nCONFIDENCE: 0.99\nNARRATIVE: A recommendation. 0.123 1.456 2.789" });
  try {
    ledger.exec(`
      CREATE TABLE hypotheses (id TEXT PRIMARY KEY, title, status, confidence);
      INSERT INTO hypotheses VALUES ('h_lam_consistency_Cu', 'MACE+CHGNet+Orb agree on Cu elastic constants', 'testing', 0.85);
      CREATE TABLE claims (claim_id TEXT PRIMARY KEY, agent_id, claim_type, claim_data, evidence_ids, confidence, status, description, created_at);
    `);
    const result = await iterateOnHypothesis(env, opts);
    expect(result.rounds).toMatchObject([{ confidence: null, verdict: "supports" }]);
    expect(result.lean_readiness).toMatchObject({ ready: false, checklist: { named_test_measured: false, numeric_anchors_gte_3: false } });
    const claim = ledger.raw.prepare("SELECT * FROM claims").get()!;
    expect(claim).toMatchObject({ confidence: null, agent_id: "theorist+stub+literature-grounded", description: "A recommendation. 0.123 1.456 2.789" });
    expect(JSON.parse(String(claim.claim_data))).toMatchObject({ provider: "anthropic", model_id: "stub", recommendation_only: true });
    ledger.exec("CREATE TRIGGER reject BEFORE INSERT ON claims BEGIN SELECT RAISE(ABORT,'rejected'); END;");
    const failed = await iterateOnHypothesis(env, opts);
    expect(failed.rounds).toHaveLength(0);
    expect(failed.convergence_reason).toContain("claim insert failed");
    expect(failed.converged).toBe(false);
  } finally {
    ledger.close();
  }
});

it("only counts numeric anchors from the same current test used in the literature review", async () => {
  const ledger = createSqliteD1();
  const env = buildStubEnv({ LEDGER: ledger.db });
  const opts = { hypothesis_id: "h_lam_consistency_Cu", max_rounds: 1 };
  try {
    ledger.exec(`
      CREATE TABLE hypotheses (id TEXT PRIMARY KEY, title, status, updated_at);
      INSERT INTO hypotheses VALUES ('h_lam_consistency_Cu', 'MACE+CHGNet+Orb agree on Cu elastic constants', 'testing', NULL);
      CREATE TABLE claims (claim_id TEXT PRIMARY KEY, agent_id, claim_type, claim_data, evidence_ids, confidence, status, description, created_at);
      CREATE TABLE records(record_id TEXT PRIMARY KEY, element, potential_id, potential_label,
        pair_style, property, reference REAL, predicted REAL, unit);
      INSERT INTO records
        SELECT m.value || p.value, 'Cu', m.value, m.value, 'mlip', p.value, 100, 100 + m.key * p.key, 'GPa'
        FROM json_each('["mace-mp-0","chgnet","orb-v3"]') m, json_each('["C11","C12","C44"]') p;
    `);
    const original = await evaluateHypothesis(env, opts.hypothesis_id);
    const answer = { text: "VERDICT: supports\nNARRATIVE: A recommendation." };
    generate.mockResolvedValueOnce(answer);
    const first = await iterateOnHypothesis(env, opts);
    expect(first.rounds[0].test_claim_id).toBe(original.claim_id);
    expect(first.lean_readiness.checklist).toMatchObject({ named_test_measured: true, numeric_anchors_gte_3: true });
    ledger.exec("DELETE FROM claims WHERE claim_type='LiteratureGroundedReasoning'");
    generate.mockImplementationOnce(async () => {
      ledger.exec("UPDATE records SET predicted = predicted + 1");
      await evaluateHypothesis(env, opts.hypothesis_id);
      return answer;
    });
    const next = await iterateOnHypothesis(env, opts);
    expect(next.rounds[0].test_claim_id).toBe(original.claim_id);
    expect(next.lean_readiness.checklist).toMatchObject({ named_test_measured: false, numeric_anchors_gte_3: false });
  } finally {
    ledger.close();
  }
});
