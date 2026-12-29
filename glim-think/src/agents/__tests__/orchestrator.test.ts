/**
 * Critical-path test: orchestrator dispatch.
 *
 * Pivot note: the plan called for testing the `Orchestrator` Think
 * agent's LLM hypothesis-dispatch path. That agent is a
 * `@cloudflare/think` Durable Object whose tool-call surface only
 * exercises in a workerd runtime (subAgent + ai.tool() require the
 * Think framework + DO bindings). The hourly cron-driven dispatch
 * loop in `src/research/orchestrator.ts::runOrchestratorTick` is
 * the actual orchestrator surface that drives the swarm forward —
 * it has no LLM dependency, just D1 reads + queue writes — so it's
 * the right unit to pin behaviour around.
 *
 * We assert:
 *   1. With a fresh KV state and one registered hypothesis, the
 *      tick enqueues exactly three tasks: round + evaluate + literature.
 *   2. Each enqueued task carries the expected dedup_key shape so the
 *      consumer's idempotency check fires correctly.
 *   3. Rotation state is persisted to KV after the tick.
 */
import { describe, it, expect, vi } from "vitest";
import { searchArxiv } from "../../literature/arxiv";
import { recordCronRun } from "../../ops/observability";
import { runOrchestratorTick } from "../../research/orchestrator";
import { createSqliteD1 } from "../../testing/sqliteD1";
import { evaluateHypothesis } from "../../research/evaluate";
import { buildStubEnv, stubLedger, stubConfig, stubQueue } from "../../testing/envStub";

describe("runOrchestratorTick", () => {
  it("enqueues round + evaluate + literature when a registered hypothesis exists", async () => {
    const queue = stubQueue();
    const config = stubConfig();
    const env = buildStubEnv({
      RESEARCH_QUEUE: queue,
      CONFIG: config,
      LEDGER: stubLedger({
        queries: [
          {
            // research_jobs dedup lookup — return null so each task enqueues fresh.
            match: "FROM research_jobs",
            first: null,
          },
          {
            match: "FROM hypotheses",
            first: { id: "h_lam_consistency_Al", title: "MACE+CHGNet+Orb agree on Al elastic constants" },
          },
        ],
      }),
    });

    const result = await runOrchestratorTick(env);

    expect(result.enqueued).toHaveLength(3);
    const kinds = result.enqueued.map((e) => e.kind).sort();
    expect(kinds).toEqual(["evaluate", "literature", "round"]);

    // Each task should have produced a queue message (research_jobs dedup miss → send).
    expect(queue.sent).toHaveLength(3);
    const sentKinds = (queue.sent as Array<{ kind: string }>).map((m) => m.kind).sort();
    expect(sentKinds).toEqual(["evaluate", "literature", "round"]);

    // dedup_keys follow the auto-* naming convention.
    const dedupKeys = result.enqueued.map((e) => e.dedup_key);
    expect(dedupKeys.some((k) => k.startsWith("auto-round:"))).toBe(true);
    expect(dedupKeys.some((k) => k.startsWith("auto-eval:h_lam_consistency_Al:"))).toBe(true);
    expect(dedupKeys.some((k) => k.startsWith("auto-lit:h_lam_consistency_Al:"))).toBe(true);
  });

  it("uses whole search terms for auto jobs while preserving elements and formulas", async () => {
    const queue = stubQueue();
    const title = "The W/Cu and Fe₂O₃ (C11 + c11) elastic constants ANDNOT [β] field: " + "strain ".repeat(14);
    const env = buildStubEnv({ RESEARCH_QUEUE: queue, LEDGER: stubLedger({ queries: [
      { match: "json_each", first: null }, { match: "FROM hypotheses", first: { id: "synthetic", title } },
    ] }) });
    await runOrchestratorTick(env);
    expect(queue.sent[1]).toMatchObject({ kind: "literature", query: "W Cu Fe2O3 C11 elastic constants β field" });
  });

  it("never slices a token or retries a punctuation-only hypothesis in place", async () => {
    const prefix = ["a", "b", "c"].map(c => c.repeat(38)).join(" ");
    for (const title of [prefix + " (zirconia)", "[]! AND (1234)"]) {
      const queue = stubQueue();
      const result = await runOrchestratorTick(buildStubEnv({ RESEARCH_QUEUE: queue, LEDGER: stubLedger({ queries: [
        { match: "json_each", first: null }, { match: "FROM hypotheses", first: { id: "synthetic", title } },
      ] }) }));
      expect(result.rotation.hypothesis_idx).toBe(1);
      if (title.startsWith(prefix)) {
        expect(queue.sent[1]).toMatchObject({ kind: "literature", query: prefix });
      } else {
        expect(result.enqueued.map(task => task.kind)).toEqual(["round"]);
        expect(result.notes.join(" ")).toContain("no searchable terms");
      }
    }
  });

  it("passes a manual arXiv expression through unchanged over HTTPS", async () => {
    const manual = 'Cu AND ("stacking faults" OR Al)';
    const send = vi.fn(async (_url: string) => new Response("<feed></feed>"));
    vi.stubGlobal("fetch", send);
    try {
      await searchArxiv(buildStubEnv(), manual);
      const url = new URL(send.mock.calls[0][0]);
      expect(url.protocol).toBe("https:");
      expect(url.searchParams.get("search_query")).toBe("all:" + manual);
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it("skips evaluate + literature when no active hypothesis is available", async () => {
    const queue = stubQueue();
    const env = buildStubEnv({
      RESEARCH_QUEUE: queue,
      LEDGER: stubLedger({
        queries: [
          { match: "FROM research_jobs", first: null },
          { match: "FROM hypotheses", first: null },
        ],
      }),
    });

    const result = await runOrchestratorTick(env);

    expect(result.enqueued).toHaveLength(1);
    expect(result.enqueued[0].kind).toBe("round");
    expect(result.notes.some((n) => n.includes("no active hypotheses"))).toBe(true);
  });

  it("keeps literature running without sending unregistered hypotheses to a nonexistent test", async () => {
    const result = await runOrchestratorTick(buildStubEnv({
      LEDGER: stubLedger({ queries: [
        { match: "json_each", first: null },
        { match: "FROM hypotheses", first: { id: "custom", title: "Aluminium MEAM under-predicts E_coh by 4%" } },
      ] }),
    }));
    expect(result.enqueued.map(task => task.kind)).toEqual(["round", "literature"]);
    expect(result.notes.join(" ")).toContain("no registered test");
    expect(result.rotation.hypothesis_idx).toBe(1);
  });

  it("advances literature separately and requeues only when the evidence changes", async () => {
    const ledger = createSqliteD1();
    const env = buildStubEnv({ LEDGER: ledger.db });
    try {
      ledger.exec(`
        CREATE TABLE hypotheses(id TEXT PRIMARY KEY, title, status, created_at, updated_at);
        INSERT INTO hypotheses VALUES ('custom','Other idea','proposed',1,1),
          ('h_lam_consistency_Al','Changed statement','testing',2,2),
          ('h_lam_consistency_Cu','MACE+CHGNet+Orb agree on Cu elastic constants','testing',3,3);
        CREATE TABLE records(record_id TEXT PRIMARY KEY, element, potential_id, potential_label,
          pair_style, property, reference REAL, predicted REAL, unit);
        CREATE TABLE claims(claim_id TEXT PRIMARY KEY, agent_id, claim_type, claim_data,
          evidence_ids, confidence REAL, status, description, created_at);
      `);
      await evaluateHypothesis(env, "h_lam_consistency_Cu");
      const first = await runOrchestratorTick(env);
      expect(first.enqueued.map(t => t.kind)).toEqual(["round", "literature"]);
      expect(first.enqueued[1].dedup_key).toContain("custom");
      expect(first.notes.join(" ")).toContain("current test reproduced");
      ledger.exec(`INSERT INTO records VALUES ('x','Cu','chgnet','chgnet','mlip','C11',100,112,'GPa')`);
      const next = await runOrchestratorTick(env);
      expect(next.enqueued[1].dedup_key).toContain("auto-eval:h_lam_consistency_Cu:");
      expect(next.enqueued[2].dedup_key).toContain("auto-lit:h_lam_consistency_Al:");
    } finally {
      ledger.close();
    }
  });

  it("records a registered lookup failure without retrying it ahead of an independent test", async () => {
    const ledger = createSqliteD1();
    const config = stubConfig();
    const queue = stubQueue();
    const failed = "h_orthogonal_mlip_errors_mace_chgnet";
    const next = "h_lam_consistency_Cu";
    try {
      ledger.exec(`
        CREATE TABLE hypotheses(id TEXT PRIMARY KEY, title, status, created_at);
        INSERT INTO hypotheses VALUES
          ('h_orthogonal_mlip_errors_mace_chgnet','MACE and CHGNet have orthogonal error directions on Ag/Nb/Pd','proposed',1),
          ('h_lam_consistency_Cu','MACE+CHGNet+Orb agree on Cu elastic constants','testing',2);
        CREATE TABLE claims(claim_id TEXT PRIMARY KEY, claim_type, claim_data, evidence_ids, created_at);
      `);
      const prepare = ledger.db.prepare.bind(ledger.db);
      let fault = true;
      const lookup = vi.spyOn(ledger.db, "prepare").mockImplementation(sql => {
        if (sql.includes("FROM claims") && fault) {
          fault = false;
          throw new Error("sensitive storage diagnostic");
        }
        return prepare(sql);
      });
      const invoke = () => runOrchestratorTick(buildStubEnv({ LEDGER: ledger.db, CONFIG: config, RESEARCH_QUEUE: queue }));
      const message = "Registered test lookup failed for " + failed;
      await expect(recordCronRun(buildStubEnv({ LEDGER: ledger.db }), "research-orchestrator",
        "0 * * * *", invoke)).rejects.toThrow(new Error(message));
      expect(ledger.raw.prepare("SELECT outcome, error FROM cron_runs").get()).toMatchObject({
        outcome: "failed", error: message,
      });
      expect(ledger.raw.prepare("SELECT message FROM ops_errors").get()).toMatchObject({ message });
      expect((queue.sent as { kind: string }[]).map(m => m.kind)).toEqual(["round", "literature"]);
      expect(JSON.parse(await config.get("research:rotation") as string)).toMatchObject({
        element_idx: 1, hypothesis_idx: 1, test_idx: 1,
      });
      expect((await invoke()).enqueued.find(t => t.kind === "evaluate")?.dedup_key).toContain(next);
      // A fresh invocation wraps naturally. No synthesized retry or new schedule.
      expect((await invoke()).enqueued.find(t => t.kind === "evaluate")?.dedup_key).toContain(failed);
      expect((queue.sent as { kind: string }[]).filter(m => m.kind === "evaluate")).toHaveLength(2);
      expect(lookup.mock.calls.filter(([sql]) => sql.includes("FROM claims"))).toHaveLength(3);
    } finally {
      ledger.close();
    }
  });

  it("does not convert a shared selection outage into an item failure or advance the cursor", async () => {
    const config = stubConfig(), queue = stubQueue();
    const env = buildStubEnv({ RESEARCH_QUEUE: queue, CONFIG: config, LEDGER: stubLedger({
      onPrepare(sql) { if (sql.includes("json_each")) throw new Error("selection unavailable"); },
    }) });
    await expect(runOrchestratorTick(env)).rejects.toThrow("selection unavailable");
    expect((queue.sent as { kind: string }[]).map(m => m.kind)).toEqual(["round"]);
    expect(await config.get("research:rotation")).toBeNull();
  });

  it("advances rotation state in KV so the next tick picks a different element", async () => {
    const config = stubConfig();
    const env = buildStubEnv({
      CONFIG: config,
      LEDGER: stubLedger({
        queries: [
          { match: "FROM research_jobs", first: null },
          { match: "FROM hypotheses", first: null },
        ],
      }),
    });

    await runOrchestratorTick(env);

    const stored = await config.get("research:rotation");
    expect(stored).not.toBeNull();
    const parsed = JSON.parse(stored as string) as {
      element_idx: number;
      last_tick: string;
    };
    expect(parsed.element_idx).toBe(1);
    expect(parsed.last_tick).toMatch(/^\d{4}-\d{2}-\d{2}T/);
  });
});
