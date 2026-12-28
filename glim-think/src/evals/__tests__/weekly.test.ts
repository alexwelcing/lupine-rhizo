import { describe, expect, it } from "vitest";
import { weeklyEvidence } from "../weekly";

const now = Date.parse("2026-01-08T00:00:00.000Z");
const stamp = new Date(now - 7 * 86400000).toISOString();
const row = (first_id: number) => ({ first_id, score: 0.1, retry_count: 0, stamp });
function fixture(failure?: string) {
  const queries: string[] = [];
  const pages: { agent: string; ceiling: number; before: string; id: number; limit: number }[] = [];
  const db = {
    prepare(sql: string) {
      queries.push(sql);
      return {
        first: async () => 501,
        bind(agent: string, ceiling: number, _since: string, _end: string, before: string, id: number, limit: number) {
          pages.push({ agent, ceiling, before, id, limit });
          return { async all() {
            if (agent === failure && id) throw Error("sensitive backend error");
            if (agent === "Theorist" && id && failure) return { success: false, results: [] };
            if (agent === "Literaturist" && id && failure) return { success: true, results: [row(id)] };
            return { success: true, results: Array.from({ length: 101 }, (_, i) => row((id || 502) - 1 - i)) };
          } };
        },
      };
    },
  } as unknown as D1Database;
  return { db, queries, pages };
}

describe("weekly ledger coverage", () => {
  it("shares an append ceiling and bounds reads even on a full week of ties at the cutoff", async () => {
    const { db, queries, pages } = fixture();
    const report = await weeklyEvidence(db, now);
    expect(queries).toHaveLength(26);
    expect(queries.every(sql => /^(SELECT|WITH)/.test(sql.trim()))).toBe(true);
    expect(pages.every(p => p.limit === 101 && p.ceiling === 501)).toBe(true);
    for (const group of report.groups) {
      expect(group).toMatchObject({ status: "live", samples: 500, overflow: true, belowHalf: 500 });
      const seen = pages.filter(p => p.agent === group.agent);
      expect(seen.map(p => p.id)).toEqual([0, 402, 302, 202, 102]);
      expect(seen.slice(1).every(p => p.before === stamp)).toBe(true);
    }
  });

  it("drops partial totals after a second-page exception, failure or non-advancing cursor", async () => {
    const { db } = fixture("Causal");
    const report = await weeklyEvidence(db, now);
    for (const group of report.groups) {
      if (["Causal", "Theorist", "Literaturist"].includes(group.agent)) {
        expect(group).toEqual({ agent: group.agent, status: "unavailable" });
      } else expect(group).toMatchObject({ status: "live", samples: 500, overflow: true });
    }
    expect(JSON.stringify(report)).not.toContain("sensitive");
  });
});
