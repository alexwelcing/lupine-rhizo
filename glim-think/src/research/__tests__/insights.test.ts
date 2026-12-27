import { expect, it, vi } from "vitest";
import { buildStubEnv } from "../../testing/envStub";
import { createSqliteD1 } from "../../testing/sqliteD1";
import { comprehendPaper } from "../insights";

const generate = vi.hoisted(() => vi.fn());
vi.mock("ai", () => ({ generateText: generate }));
vi.mock("../../agents/models", () => ({
  selectDeepRoute: async () => ({ model: {}, modelId: "stub" }),
  extractMiniMaxTokens: () => 7,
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
    expect(generate.mock.calls[0][0].prompt).toContain("Current status: proposed, confidence: n/a");
    ledger.exec("UPDATE hypotheses SET status='testing', confidence=0.5");
    await comprehendPaper(env, pair);
    expect(generate.mock.calls[1][0].prompt).toContain("Current status: testing, confidence: 0.5");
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
