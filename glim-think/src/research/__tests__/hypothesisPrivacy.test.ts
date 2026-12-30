import { describe, expect, it, vi } from "vitest";
import { publicHypothesis } from "../hypothesisTests";
import { buildStubEnv } from "../../testing/envStub";
import { createSqliteD1 } from "../../testing/sqliteD1";
import { readWorkspaceEvidence } from "../../workspace/evidence";
import { handleFeedRoute } from "../../feed/split";

const row = {
  id: "h_lam_consistency_Cu", title: "MACE+CHGNet+Orb agree on Cu elastic constants",
  status: "testing", agent_id: "author-marker", evidence_ids: '["link-marker"]',
  created_at: "2026-01-01", updated_at: "2026-01-02", confidence: 0.93,
};
const projected = {
  id: row.id, title: row.title, status: row.status, confidence: null,
  created_at: row.created_at, updated_at: row.updated_at, test_name: "elastic_spread",
};

describe("hypothesis field boundary", () => {
  it("never projects additional D1 properties or a stored test label", () => {
    const unknown = { ...row, test_name: "fake", future_column: "marker", latest_test: { secret: true } };
    expect(publicHypothesis(unknown)).toEqual(projected);
    expect(publicHypothesis({ ...unknown, title: "Changed" }).test_name).toBeNull();
  });

  it("leaves bounded evidence available to the existing workspace reader, never the feed", async () => {
    const ledger = createSqliteD1();
    const env = buildStubEnv({ LEDGER: ledger.db });
    const url = "https://fixture.invalid/feed/hypotheses";
    const cache = new Map<string, Response>([[url, Response.json([row])]]);
    const put = vi.fn(async (key: Request, response: Response) => { cache.set(key.url, response); });
    vi.stubGlobal("caches", { default: {
      match: async (key: Request) => cache.get(key.url)?.clone(), put,
    } });
    try {
      ledger.exec("CREATE TABLE hypotheses(id,title,status,agent_id,evidence_ids,created_at,updated_at,confidence)");
      await ledger.db.prepare("INSERT INTO hypotheses VALUES (?,?,?,?,?,?,?,?)").bind(...Object.values(row)).run();
      const view = await readWorkspaceEvidence(env, { collection: "hypotheses", query: "elastic" });
      expect(view.records).toHaveLength(1);
      expect(view.records[0]).toMatchObject({ id: row.id, evidence_ids: row.evidence_ids, confidence: null });
      expect(view.records[0]).not.toHaveProperty("agent_id");
      for (const path of [url, url + "?projection=legacy"]) {
        const response = await handleFeedRoute(new Request(path), env);
        expect(await response!.json()).toEqual([projected]);
      }
      expect(put).toHaveBeenCalledTimes(1);
      expect(put.mock.calls[0][0].url).not.toBe(url);
    } finally {
      vi.unstubAllGlobals();
      ledger.close();
    }
  });
});
