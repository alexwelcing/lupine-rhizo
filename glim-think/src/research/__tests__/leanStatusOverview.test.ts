import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { buildStubEnv } from "../../testing/envStub";
import { createSqliteD1, type SqliteD1Harness } from "../../testing/sqliteD1";
import { leanStatusOverview } from "../insights";

describe("leanStatusOverview", () => {
  let ledger: SqliteD1Harness;
  const overview = () => leanStatusOverview(buildStubEnv({ LEDGER: ledger.db }));

  beforeEach(() => {
    ledger = createSqliteD1();
    ledger.exec(`
      CREATE TABLE hypotheses (id TEXT PRIMARY KEY, title TEXT, status TEXT, confidence REAL, updated_at TEXT);
      CREATE TABLE literature_insights (hypothesis_id TEXT, relevance_score REAL, paper_doi TEXT);
      CREATE INDEX idx_insights_hypothesis ON literature_insights(hypothesis_id, relevance_score DESC);
      CREATE TABLE claims (claim_id TEXT PRIMARY KEY, claim_type TEXT, claim_data TEXT, created_at TEXT);
      CREATE INDEX idx_claims_type ON claims(claim_type);
      CREATE INDEX idx_claims_created_at ON claims(created_at DESC);
      INSERT INTO hypotheses VALUES
        ('a', 'First', 'proposed', NULL, '2026-01-01'),
        ('b', 'Second', 'testing', 0.7, '2026-01-02'),
        ('c', 'Closed', 'confirmed', 1, '2026-01-03');
      INSERT INTO literature_insights (hypothesis_id, relevance_score) VALUES
        ('a', 0.149), ('a', 0.15), ('a', 0.399), ('a', 0.4), ('a', NULL), ('c', 1);
      INSERT INTO claims VALUES
        ('old', 'LiteratureGroundedReasoning', '{"hypothesis_id":"a"}', '2026-01-01'),
        ('recent', 'LiteratureGroundedReasoning', '{"hypothesis_id":"a"}', '2026-01-02'),
        ('also-recent', 'LiteratureGroundedReasoning', '{"hypothesis_id":"a"}', '2026-01-02'),
        ('other', 'Other', '{"hypothesis_id":"a"}', '2026-01-03');
    `);
  });

  afterEach(() => ledger.close());

  it("keeps active order, inclusive relevance thresholds and one latest claim per hypothesis", async () => {
    expect(await overview()).toEqual([
      { hypothesis_id: "b", hypothesis_title: "Second", status: "testing", confidence: null,
        insight_count: 0, high_relevance_count: 0, recent_claim_id: null },
      { hypothesis_id: "a", hypothesis_title: "First", status: "proposed", confidence: null,
        insight_count: 3, high_relevance_count: 1, recent_claim_id: "recent" },
    ]);
  });

  it.each([[8, 3], [20, 3], [101, 5]])("bounds reads for %i active hypotheses", async (size, reads) => {
    const insert = ledger.raw.prepare("INSERT INTO hypotheses VALUES (?, 'extra', 'testing', NULL, '2026-01-04')");
    for (let i = 2; i < size; i++) insert.run(`extra-${i}`);
    const rows = await overview();
    expect(rows).toHaveLength(size);
    expect(rows.at(-1)).toMatchObject({ hypothesis_id: "a", insight_count: 3, recent_claim_id: "recent" });
    expect(ledger.readQueries()).toHaveLength(reads);
    expect(ledger.readQueries().every(q => q.bindings.length <= 100)).toBe(true);
  });

  it("skips both secondary reads when no hypotheses are active", async () => {
    ledger.exec("UPDATE hypotheses SET status = 'confirmed'");
    expect(await overview()).toEqual([]);
    expect(ledger.readQueries()).toHaveLength(1);
  });

  it.each([
    "DROP TABLE claims",
    "INSERT INTO claims VALUES ('invalid', 'LiteratureGroundedReasoning', '{', NULL)",
  ])("keeps counts on claim failure (%s)", async sql => {
    ledger.exec(sql);
    expect((await overview())[1]).toMatchObject({ insight_count: 3, recent_claim_id: null });
  });

  it("keeps claims on insight failure", async () => {
    ledger.exec("ALTER TABLE literature_insights RENAME COLUMN relevance_score TO other");
    expect((await overview())[1]).toMatchObject({ insight_count: 0, high_relevance_count: 0, recent_claim_id: "recent" });
  });
});
