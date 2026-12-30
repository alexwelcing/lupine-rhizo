import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { buildStubEnv, stubQueue, stubArtifacts } from "../testing/envStub";
import { createSqliteD1 } from "../testing/sqliteD1";
import { scheduled } from "../scheduled";
import { FleetOrchestrator } from "../fleet/orchestrator";
import { evaluatorProgress, withFleetExecution } from "../ops/dispatchOutcomes";
import { runSmoketest } from "../ops/observability";
import { evaluateHypothesis } from "../research/evaluate";
import { consumeBatch, enqueueTask } from "../research/queue";
import { checkAccess, isGatedRoute } from "../middleware/access";
import type { Env } from "../types";

const { synthesize, named, search } = vi.hoisted(() => ({
  synthesize: vi.fn(), named: vi.fn(), search: vi.fn(),
}));
vi.mock("../agents/named-stub", () => ({ getNamedAgentStub: named }));
vi.mock("../literature", async original => ({
  ...await original<typeof import("../literature")>(), searchLiterature: search,
}));

const fs = (globalThis as unknown as {
  process: { getBuiltinModule(name: string): { readFileSync(path: string, encoding: string): string } };
}).process.getBuiltinModule("node:fs");
const schema = fs.readFileSync("schema.sql", "utf8");
const migration = fs.readFileSync("migrations/0026_critique_outcomes.sql", "utf8");
let db: ReturnType<typeof createSqliteD1>;
let env: Env;
let artifacts: R2Bucket;
const row = (sql: string) => db.raw.prepare(sql).get();

beforeEach(() => {
  db = createSqliteD1({ bootstrapEvaluations: false });
  db.exec(schema + migration);
  artifacts = stubArtifacts();
  env = buildStubEnv({ LEDGER: db.db, ARTIFACTS: artifacts, ANTHROPIC_API_KEY: "configured", OPENAI_API_KEY: "available" });
  named.mockReset().mockResolvedValue({ synthesize });
  synthesize.mockReset().mockResolvedValue({ text: "  Draft reply  " });
  search.mockReset();
});
afterEach(() => db.close());

async function trigger(cron: string) {
  const tasks: Promise<unknown>[] = [];
  const ctx = { waitUntil: (p: Promise<unknown>) => tasks.push(p) } as unknown as ExecutionContext;
  await scheduled({ cron, scheduledTime: Date.now() } as ScheduledController, env, ctx);
  return Promise.all(tasks);
}

describe("weekly critiques", () => {
  const monday = "0 9 * * MON";
  beforeEach(() => db.exec(`
    INSERT INTO critiques (id, source, question, target_hypothesis_id, created_at)
      VALUES ('c1', 'review', 'What was measured?', 'h_property_split_Cu', '2026-12-26');
    INSERT INTO hypotheses (id, title, status, created_at, updated_at) VALUES
      ('h_property_split_Cu', 'Cu ribbon behavior splits across PR axes', 'testing', '2026-12-25', '2026-12-25');
    INSERT INTO claims (claim_id, description, claim_type, claim_data) VALUES
      ('auto_eval_v1_h_property_split_Cu_measured', 'measurement', 'AutoHypothesisEvaluation',
        '{"hypothesis_id":"h_property_split_Cu","test_name":"axis_sensitivity","descriptive_only":true,"verdict":"measured","metrics":{"pr":1.234},"n_records":12}'),
      ('b', 'obsolete score', 'AutoHypothesisEvaluation', '{"hypothesis_id":"h_property_split_Cu"}');
  `));

  async function measure() {
    for (let i = 0; i < 12; i++) {
      for (const property of ["C11", "C12", "C44"]) {
        db.raw.prepare(`INSERT INTO records (record_id, element, potential_id, potential_label, pair_style, property, reference, predicted, unit)
          VALUES (?, 'Cu', ?, 'EAM', 'eam', ?, 100, ?, 'GPa')`).run(i + property, "eam-" + i, property, 90 + i);
      }
    }
    const result = await evaluateHypothesis(env, "h_property_split_Cu");
    expect(result.verdict).toBe("measured");
    synthesize.mockClear();
    named.mockClear();
  }

  it("ignores invented metrics without source observations", async () => {
    await trigger(monday);
    expect(synthesize.mock.calls[0][0].prompt).not.toContain("1.234");
  });

  it("uses a named Orchestrator, supplies real observations and stores a single clean reply", async () => {
    await measure();
    await trigger(monday);
    await trigger(monday);
    expect(named).toHaveBeenCalledWith(env.ORCHESTRATOR, "critique-drain-c1");
    expect(synthesize).toHaveBeenCalledTimes(1);
    const call = synthesize.mock.calls[0][0];
    expect(call.provider).toBe("anthropic");
    expect(call.prompt).toContain('"classical_n":12');
    expect(call.prompt).not.toContain("obsolete score");
    expect(row("SELECT * FROM critique_results")).toMatchObject({
      provider: "anthropic", status: "completed", response_md: "Draft reply", response_artifact_key: expect.stringMatching(/^critiques\/c1\/critique-drain-.+\.md$/), error: null,
    });
    expect(artifacts.put).toHaveBeenCalledWith(expect.stringMatching(/^critiques\/c1\/critique-drain-.+\.md$/), "Draft reply", expect.anything());
  });

  it("falls back once and records the provider that actually answered", async () => {
    synthesize.mockRejectedValueOnce(new Error("private provider payload"));
    env.OPENAI_MODEL = "gpt-test";
    await trigger(monday);
    await trigger(monday);
    expect(synthesize.mock.calls.map(([call]) => call.provider)).toEqual(["anthropic", "openai"]);
    expect(row("SELECT * FROM critique_results")).toMatchObject({
      status: "completed", provider: "openai", model: "gpt-test", response_md: "Draft reply", error: null,
    });
    expect(artifacts.put).toHaveBeenCalledTimes(1);
  });

  it("chooses configured OpenAI and propagates partial failure through both status tables", async () => {
    env.DEEP_PROVIDER = "openai";
    env.ANTHROPIC_API_KEY = undefined;
    db.exec("INSERT INTO critiques (id, source, question, created_at) VALUES ('c2','test','why?','2026-12-27')");
    synthesize.mockResolvedValueOnce({ text: "" });
    await expect(trigger(monday)).rejects.toThrow("orchestrator_empty_response");
    expect(row("SELECT * FROM critique_results WHERE id='c1'")).toMatchObject({
      provider: "openai", status: "failed", error: "orchestrator_empty_response", response_md: null,
    });
    expect(row("SELECT status FROM critique_results WHERE id='c2'")).toEqual({ status: "completed" });
    expect(row("SELECT status FROM deployments")?.status).toBe("failure");
    expect(row("SELECT outcome FROM cron_runs")?.outcome).toBe("failed");
  });

  function secondCritique() {
    db.exec("INSERT INTO critiques (id, source, question, created_at) VALUES ('c2','review','What changed?','2026-12-27')");
  }

  it.each(["missing credentials", "partial Pi configuration"])("leaves the batch pending on %s", async reason => {
    secondCritique();
    if (reason === "missing credentials") env.OPENAI_API_KEY = env.ANTHROPIC_API_KEY = undefined;
    else env.RHIZO_PI_API_KEY = "test";
    await expect(trigger(monday)).rejects.toThrow("Configure a critique model");
    expect(named).not.toHaveBeenCalled();
    expect(row("SELECT count(*) n FROM critiques WHERE status='pending'")?.n).toBe(2);
    expect(row("SELECT count(*) n FROM critique_attempts")?.n).toBe(0);
    expect(row("SELECT outcome FROM cron_runs")?.outcome).toBe("failed");
    expect(row("SELECT status FROM deployments")?.status).toBe("failure");
  });

  it.each([
    ["billing", "access"],
    ["access", "rate_limit_or_quota"],
  ])("defers Claude %s and GPT %s, then recovers on a later invocation", async (anthropic, openai) => {
    secondCritique();
    synthesize.mockResolvedValueOnce({ text: "", refusal: anthropic })
      .mockResolvedValueOnce({ text: "", refusal: openai });
    await expect(trigger(monday)).rejects.toThrow("batch deferred");
    expect(synthesize).toHaveBeenCalledTimes(2);
    expect(named).toHaveBeenCalledTimes(1);
    expect(row("SELECT count(*) n FROM critiques WHERE status='pending'")?.n).toBe(2);
    expect(row("SELECT count(*) n FROM critique_attempts")?.n).toBe(0);
    expect(row("SELECT error FROM cron_runs")?.error).toContain(`anthropic ${anthropic}, openai ${openai}`);
    expect(JSON.parse(String(row("SELECT logs FROM deployments")?.logs))).toMatchObject({
      processed: 0, failed: 0, deferred: expect.stringContaining("batch deferred"),
      refused: { anthropic, openai },
    });
    expect(artifacts.put).not.toHaveBeenCalled();
    await trigger(monday);
    await trigger(monday);
    expect(row("SELECT count(*) n FROM critique_results WHERE status='completed'")?.n).toBe(2);
    expect(artifacts.put).toHaveBeenCalledTimes(2);
    expect(synthesize).toHaveBeenCalledTimes(4);
  });

  it("keeps a Pi denial exclusive even when direct credentials exist", async () => {
    env.RHIZO_PI_API_KEY = "test";
    env.RHIZO_PI_MODELS = JSON.stringify({ providers: { rhizo: {
      api: "openai-completions", baseUrl: "https://gateway.example/v1", apiKey: "$RHIZO_PI_API_KEY", models: [{ id: "primary" }],
    } } });
    synthesize.mockResolvedValueOnce({ text: "", refusal: "access" });
    await expect(trigger(monday)).rejects.toThrow("pi access");
    expect(synthesize.mock.calls.map(([call]) => call.provider)).toEqual(["pi"]);
    expect(row("SELECT status FROM critique_results")?.status).toBe("pending");
  });

  it("uses the accepted fallback directly for remaining critiques", async () => {
    secondCritique();
    synthesize.mockResolvedValueOnce({ text: "", refusal: "billing" });
    await trigger(monday);
    expect(synthesize.mock.calls.map(([call]) => call.provider)).toEqual(["anthropic", "openai", "openai"]);
    expect(row("SELECT count(*) n FROM critique_results WHERE status='completed' AND provider='openai'")?.n).toBe(2);
    expect(artifacts.put).toHaveBeenCalledTimes(2);
  });

  it("preserves ambiguous attempts even if fallback reports a confirmed refusal", async () => {
    synthesize.mockRejectedValueOnce(new Error("timeout")).mockResolvedValueOnce({ text: "", refusal: "billing" });
    await expect(trigger(monday)).rejects.toThrow("openai critique rejected");
    await trigger(monday);
    expect(synthesize).toHaveBeenCalledTimes(2);
    expect(row("SELECT status FROM critique_results")?.status).toBe("failed");
    expect(row("SELECT count(*) n FROM critique_attempts")?.n).toBe(1);
  });

  it("never reopens a manual resolution during a refusal", async () => {
    env.OPENAI_API_KEY = undefined;
    synthesize.mockImplementationOnce(async () => {
      db.exec("UPDATE critiques SET status='completed',response_md='manual',response_artifact_key='critiques/c1.md'");
      return { text: "", refusal: "access" };
    });
    await expect(trigger(monday)).rejects.toThrow("batch deferred");
    expect(row("SELECT * FROM critique_results")).toMatchObject({ status: "completed", response_md: "manual" });
    await trigger(monday);
    expect(synthesize).toHaveBeenCalledTimes(1);
  });

  it("keeps a manual resolution if an operator replies during synthesis", async () => {
    synthesize.mockImplementationOnce(async () => {
      db.exec("UPDATE critiques SET status='completed',response_md='manual',response_artifact_key='critiques/c1.md'");
      return { text: "Draft" };
    });
    await expect(trigger(monday)).rejects.toThrow("persistence failed");
    expect(row("SELECT * FROM critique_results")).toMatchObject({ provider: null, status: "completed", response_md: "manual" });
    expect(artifacts.delete).toHaveBeenCalledOnce();
    expect(synthesize).toHaveBeenCalledTimes(1);
  });

  it("does not supply an older measurement superseded by an abstention", async () => {
    await measure();
    db.exec("DELETE FROM records WHERE property='C44'");
    await evaluateHypothesis(env, "h_property_split_Cu");
    await trigger(monday);
    const prompt = synthesize.mock.calls[0][0].prompt;
    expect(prompt).not.toContain("classical_n");
    expect(prompt).toContain("insufficient_complete_observations");
  });

  it.each([true, false])("checks for superseding manifold failures when a queue exists (%s)", async queued => {
    db.exec(`INSERT INTO claims (claim_id, claim_type, claim_data, timestamp, description) VALUES
      ('current:test','ManifoldAnalysis',
       '{"element":"Al","family":"all","matrix":{"contract":"elastic-complete-cases-v3"},"current_state":{"canonical":true}}',
       strftime('%Y-%m-%dT%H:%M:%fZ','now','-1 hour'),'Al measurement'),
      ('current:legacy','ManifoldAnalysis',
       '{"element":"Cu","family":"all","matrix":{"contract":"elastic-complete-cases-v2"},"current_state":{"canonical":true}}',
       strftime('%Y-%m-%dT%H:%M:%fZ','now','-1 hour'),'stale legacy measurement')`);
    if (queued) db.exec(`
      CREATE TABLE research_jobs (payload, kind, outcome, enqueued_at, finished_at);
      INSERT INTO research_jobs VALUES ('{"element":"Al"}','manifold_analysis','failed',
        strftime('%Y-%m-%dT%H:%M:%fZ','now'),strftime('%Y-%m-%dT%H:%M:%fZ','now'))`);
    await trigger(monday);
    expect(synthesize.mock.calls[0][0].prompt.includes("Al measurement")).toBe(!queued);
    expect(synthesize.mock.calls[0][0].prompt).not.toContain("stale legacy measurement");
  });

  it("does not expose raw provider errors", async () => {
    synthesize.mockRejectedValue(new Error("private provider payload"));
    await expect(trigger(monday)).rejects.toThrow("synthesis failed");
    expect(row("SELECT error FROM critique_results")?.error).toBe("openai critique synthesis failed");
    expect(synthesize).toHaveBeenCalledTimes(2);
    expect(row("SELECT error FROM cron_runs")?.error).not.toContain("private provider");
  });
});

describe("scheduled evaluator progress", () => {
  it("fails the four otherwise green smoke probes on an orchestrator failure, including while replacing it", async () => {
    db.exec(`
      INSERT INTO records (record_id) VALUES ('fixture');
      INSERT INTO hypotheses (id,title,status,created_at,updated_at)
        VALUES ('h_lam_consistency_Cu','MACE+CHGNet+Orb agree on Cu elastic constants','testing','2026-01-01','2026-01-01');
      DROP TABLE claims;`);
    await expect(trigger("0 * * * *")).rejects.toThrow("Registered test lookup failed");
    const run = await runSmoketest(env);
    expect(run.probes.map(p => p.outcome)).toEqual(["pass", "pass", "pass", "pass", "fail"]);
    expect(run.overall_outcome).toBe("fail");
    expect(run.probes.at(-1)?.error).toBe("orchestrator failed or incomplete");
    const now = Date.now() + 1000;
    db.raw.prepare("INSERT INTO cron_runs(run_id, cron_name, started_at) VALUES('new','research-orchestrator',?)")
      .run(new Date(now).toISOString());
    expect((await evaluatorProgress(db.db, now)).outcome).toBe("fail");
    expect((await evaluatorProgress(db.db, now + 16 * 60_000)).error).toBe("stale heartbeat");
  });

  it("checks the exact job, bounded times, explicit skips, terminal abstention, ambiguity and safe failure", async () => {
    db.exec(`INSERT INTO hypotheses (id,title,status,created_at,updated_at)
      VALUES ('h_lam_consistency_Cu','MACE+CHGNet+Orb agree on Cu elastic constants','testing','2026-01-01','2026-01-01')`);
    await trigger("0 * * * *");
    const now = Date.now();
    const probe = (offset = 0) => evaluatorProgress(db.db, now + offset * 60_000);
    const key = row("SELECT job_id FROM research_jobs WHERE kind='evaluate'")?.job_id;
    expect(row("SELECT notes FROM cron_runs WHERE cron_name='research-orchestrator'")?.notes).toBe(key);
    db.resetQueryLog();
    expect((await probe()).notes).toBe("pending within grace");
    expect((await probe(16)).error).toBe("stalled evaluation");
    expect((await probe(76)).error).toBe("stale heartbeat");
    expect(db.businessWrites()).toEqual([]);
    db.raw.prepare(`UPDATE research_jobs SET outcome='failed', finished_at=?, error='private diagnostic'
      WHERE kind='evaluate'`).run(new Date(now).toISOString());
    db.exec(`INSERT INTO research_jobs(job_id,dedup_key,kind,payload,enqueued_at,outcome,finished_at)
      SELECT 'other',dedup_key,kind,payload,enqueued_at,'success',finished_at FROM research_jobs WHERE kind='evaluate'`);
    expect(await probe()).toEqual({ name: "evaluator-progress", outcome: "fail", error: "evaluation failed" });
    db.exec(`UPDATE research_jobs SET error='Hypothesis evaluation abstained (insufficient_data): private reason'`);
    expect(await probe()).toEqual({ name: "evaluator-progress", outcome: "pass", notes: "abstained" });
    db.exec("UPDATE research_jobs SET error='Hypothesis evaluation abstained (insufficient_data): '");
    expect((await probe()).outcome).toBe("fail");
    db.exec("UPDATE research_jobs SET outcome='success' WHERE kind='evaluate'");
    expect((await probe()).notes).toBe("completed");
    db.exec("DELETE FROM research_jobs WHERE job_id <> 'other'");
    expect((await probe()).error).toBe("missing evaluation");
    db.exec("UPDATE cron_runs SET notes=NULL");
    expect(await probe()).toMatchObject({ outcome: "unknown", notes: "unlinked evaluation" });
    db.exec("UPDATE cron_runs SET notes='reproduced'");
    expect((await probe()).notes).toBe("reproduced");
    db.exec(`INSERT INTO cron_runs(run_id,cron_name,started_at,outcome)
      SELECT 'tie',cron_name,started_at,'failed' FROM cron_runs WHERE cron_name='research-orchestrator'`);
    expect((await probe()).error).toBe("ambiguous heartbeat");
    db.exec("DROP TABLE cron_runs");
    expect((await probe()).error).toBe("unavailable");
  });
});

describe("nightly fleet", () => {
  const elements = "Al Cu Ni Ag Au Pt Pd Pb Fe Cr Mo W V Nb Ta".split(" ");
  const results = elements.map(element => ({ element, status: "enqueued", manifold_job: "job-" + element }));
  function fleet(response: object) {
    env.FLEET_ORCHESTRATOR = {
      idFromName: vi.fn(), get: () => ({ fetch: async () => Response.json(response) }),
    } as unknown as DurableObjectNamespace;
  }
  it("joins a real dispatch to every job, keeps legacy and broken links unknown and never emits private IDs", async () => {
    const state = { storage: { sql: { exec: (sql: string, ...args: string[]) => {
      const rows = db.raw.prepare(sql).all(...args);
      return { toArray: () => rows };
    } } } } as unknown as DurableObjectState;
    const dispatcher = new FleetOrchestrator(state, env);
    await dispatcher.ensureStarted();
    const batch = await dispatcher.runFleet({ elements });
    fleet(batch);
    await trigger("0 7 * * *");
    const dispatch = row("SELECT * FROM deployments")!;
    const read = () => withFleetExecution(db.db, [dispatch, { ...dispatch, id: 99 }]);
    db.resetQueryLog();
    const pending = await read();
    expect(pending).toMatchObject([
      { status: "dispatched", execution: { state: "pending", pending: 25, total: 25 } },
      { execution: { state: "unknown" } },
    ]);
    expect(db.readQueries()).toHaveLength(2);
    expect(db.businessWrites()).toEqual([]);
    expect(JSON.stringify(pending)).not.toContain("job-");
    const query = db.readQueries()[1];
    const plan = db.raw.prepare("EXPLAIN QUERY PLAN " + query.sql).all(String(query.bindings[0]));
    expect(plan.some(r => String(r.detail).includes("SEARCH r USING INDEX"))).toBe(true);
    db.exec(`UPDATE research_jobs SET outcome='success',finished_at='2026-12-26T10:01:00.000Z';`);
    expect((await read())[0]).toMatchObject({ execution: { state: "success", success: 25 } });
    db.exec("UPDATE research_jobs SET outcome='failed',error='private' WHERE kind='data_purge'");
    expect((await read())[0]).toMatchObject({ execution: { state: "failed", success: 24, failed: 1 } });
    const saved = JSON.parse(String(row("SELECT notes FROM cron_runs")?.notes));
    db.raw.prepare("UPDATE cron_runs SET notes=?").run(JSON.stringify({ ...saved, ids: saved.ids.map(() => saved.ids[0]) }));
    expect((await read())[0]).toMatchObject({ execution: { state: "unknown" } });
    db.raw.prepare("UPDATE cron_runs SET notes=?").run(JSON.stringify(saved));
    db.exec("DELETE FROM research_jobs WHERE kind='data_purge'");
    expect((await read())[0]).toMatchObject({ execution: { state: "unknown" } });
    db.exec("DROP TABLE research_jobs");
    expect((await read())[0]).toMatchObject({ execution: { state: "unknown" } });
  });
  it("records dispatch separately from completion, without counting 15 failures", async () => {
    fleet({ results });
    await trigger("0 7 * * *");
    expect(row("SELECT * FROM deployments")).toMatchObject({ status: "dispatched", logs: expect.stringContaining("enqueued=15 duplicates=0 failed=0") });
    expect(row("SELECT outcome FROM cron_runs")?.outcome).toBe("success");
    expect(artifacts.put).toHaveBeenCalledWith(expect.any(String), expect.stringContaining("job-Al"), expect.anything());
  });
  it.each([{ results: [] }, { results, data_purge: { status: "failed" } }])("fails on missing elements or auxiliary dispatch failures", async response => {
    fleet(response);
    await expect(trigger("0 7 * * *")).rejects.toThrow("fleet enqueued");
    expect(row("SELECT status FROM deployments")?.status).toBe("failed");
    expect(row("SELECT outcome FROM cron_runs")?.outcome).toBe("failed");
  });
});

describe("queued literature", () => {
  it.each([false, true])("uses direct search, with total outage=%s", async outage => {
    const queue = stubQueue();
    env.RESEARCH_QUEUE = queue;
    search.mockResolvedValue({ results: {}, errors: outage ? { arxiv: "offline", openalex: "offline" } : { openalex: "offline" } });
    await enqueueTask(env, {
      kind: "literature", dedup_key: "search", enqueued_at: new Date().toISOString(),
      query: "elastic constants", max: 4, sources: ["arxiv", "openalex"],
    });
    const message = { body: queue.sent[0], attempts: 4, ack: vi.fn(), retry: vi.fn() };
    await consumeBatch({ messages: [message] } as unknown as Parameters<typeof consumeBatch>[0], env);
    expect(search).toHaveBeenCalledWith(env, "elastic constants", { max: 4, sources: ["arxiv", "openalex"] });
    expect(row("SELECT outcome FROM research_jobs")?.outcome).toBe(outage ? "failed" : "success");
  });
});

it("protects scorecard and deployment writes with service auth", async () => {
  env.INTERNAL_TASK_TOKEN = "configured";
  for (const route of ["/ops/report", "/claims/ingest", "/critiques", "/research/vignette/submit"]) {
    expect(isGatedRoute(route, "POST")).toBe(true);
    const request = new Request("https://worker.example" + route, { method: "POST" });
    expect((await checkAccess(request, env, []))?.status).toBe(403);
    request.headers.set("X-Internal-Token", "configured");
    expect(await checkAccess(request, env, [])).toBeNull();
  }
});

describe("daily illustration recovery", () => {
  it("keeps the failure and recovers only the last due date before 06:00 UTC", async () => {
    const { runDailyVignette } = await import("../scheduled");
    const clock = vi.spyOn(Date, "now").mockReturnValue(Date.parse("2026-12-28T05:59:59Z"));
    const put = vi.mocked(artifacts.put);
    put.mockRejectedValueOnce(new Error("sensitive storage details")).mockImplementation(async (_key, bytes) =>
      ({ size: (bytes as Uint8Array).byteLength }) as R2Object);
    try {
      await expect(runDailyVignette(env, Date.parse("2026-12-27T06:00:00Z"))).rejects.toThrow("storage unavailable");
      const recovered = await runDailyVignette(env);
      expect(recovered).toMatchObject({ ok: true, date: "2026-12-26" });
      expect(db.raw.prepare("SELECT date_key,status,error FROM daily_vignettes ORDER BY rowid").all()).toEqual([
        { date_key: "2026-12-26", status: "failed", error: "storage unavailable" },
        { date_key: "2026-12-26", status: "complete", error: null },
      ]);
      expect(db.raw.prepare("SELECT cron_expression,outcome FROM cron_runs ORDER BY rowid").all()).toEqual([
        { cron_expression: "0 6 * * *", outcome: "failed" }, { cron_expression: "manual:recovery", outcome: "success" },
      ]);
      vi.mocked(artifacts.head).mockResolvedValueOnce({ size: 300000 } as R2Object);
      expect((await runDailyVignette(env)).vignette_id).toBe(recovered.vignette_id);
      await expect(runDailyVignette(env)).rejects.toThrow("Missing artifact");
      expect(put).toHaveBeenCalledTimes(2);
      expect(put.mock.calls[1][2]?.customMetadata).toMatchObject({ renderer: "lattice-v1" });
    } finally {
      clock.mockRestore();
    }
  });

  it("runs on the actual cron without credentials and stores a six-second animation", async () => {
    env.OPENAI_API_KEY = undefined;
    vi.mocked(artifacts.put).mockImplementation(async (_key, bytes) => ({ size: (bytes as Uint8Array).byteLength }) as R2Object);
    await trigger("0 6 * * *");
    expect(row("SELECT cron_name,outcome FROM cron_runs")).toEqual({ cron_name: "daily-vignette", outcome: "success" });
    expect(row("SELECT status,claim_ids FROM daily_vignettes")).toEqual({ status: "complete", claim_ids: "[]" });
    expect(artifacts.put).toHaveBeenCalledTimes(1);
  });
});
