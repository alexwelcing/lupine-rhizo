import { expect, it, vi } from "vitest";
import { buildStubEnv } from "../../testing/envStub";
import { createSqliteD1 } from "../../testing/sqliteD1";
import { listHits } from "../hits";

it("batches filtered hits with global totals and retains totals when the join fails", async () => {
  const ledger = createSqliteD1();
  const env = buildStubEnv({ LEDGER: ledger.db });
  const batch = vi.spyOn(ledger.db, "batch");
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date("2026-05-12T12:00:00Z"));
  try {
    ledger.exec("CREATE TABLE hypotheses (id TEXT PRIMARY KEY, title TEXT)");
    const empty = await listHits(env, {});
    expect(empty.hits).toEqual([]);
    ledger.exec(`
      INSERT INTO hypotheses VALUES ('h1', 'Lattice');
      INSERT INTO research_hits
        (id, hypothesis_id, kind, status, created_at, summary, dedup_key, updated_at) VALUES
        ('a', 'h1', 'surprise', 'open', '2026-05-12T10:00:00Z', 'A', 'a', 't'),
        ('b', 'h1', 'surprise', 'pursuing', '2026-05-12T11:00:00Z', 'B', 'b', 't'),
        ('c', 'h2', 'surprise', 'open', '2026-05-12T09:00:00Z', 'C', 'c', 't'),
        ('d', 'h1', 'contradiction', 'open', '2026-05-12T11:00:00Z', 'D', 'd', 't'),
        ('e', 'h1', 'reinforcement', 'resolved', '2026-05-12T11:00:00Z', 'E', 'e', 't');
    `);
    const totals = { surprise: 3, contradiction: 1, reinforcement: 0, missing_experiment: 0 };
    ledger.resetQueryLog();
    batch.mockClear();
    const filtered = await listHits(env, { kind: "surprise", status: "open", hypothesis_id: "h1" });
    expect(filtered.hits).toMatchObject([{ id: "a", hypothesis_title: "Lattice", age_hours: 2 }]);
    expect(filtered.totals_by_kind).toEqual(totals);
    expect(batch).toHaveBeenCalledTimes(1);
    expect(batch.mock.calls[0][0]).toHaveLength(2);
    expect(ledger.readQueries()).toHaveLength(2);

    const page = await listHits(env, { limit: 3 });
    expect(page.hits.map(h => h.id)).toEqual(["d", "a", "c"]);
    expect(page.hits[2].hypothesis_title).toBeNull();
    expect(page.totals_by_kind).toEqual(totals);
    batch.mockRejectedValueOnce(new Error("batch unavailable"));
    expect(await listHits(env, { limit: 3 })).toEqual(page);

    ledger.exec("DROP TABLE hypotheses");
    expect(await listHits(env, {})).toEqual({ hits: [], totals_by_kind: totals });
    ledger.exec("DROP TABLE research_hits");
    expect(await listHits(env, {})).toEqual(empty);
    expect(ledger.businessWrites()).toEqual([]);
  } finally {
    vi.useRealTimers();
    ledger.close();
  }
});
