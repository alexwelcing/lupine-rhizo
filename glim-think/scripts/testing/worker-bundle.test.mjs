// Exercise the production entry point and actual Worker bindings. Only network
// providers are simulated, and every unexpected request fails the test.
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { readFileSync, readdirSync } from "node:fs";
import { test } from "node:test";
import { setTimeout as delay } from "node:timers/promises";
import { convertV4MiniflareOptions, Miniflare, Response } from "miniflare";
import { unstable_readConfig, unstable_splitSqlQuery } from "wrangler";
import { reportOps } from "../report-ops.mjs";
import { recover } from "../recover-research.mjs";
import { weeklyReview } from "../../evals/weekly-review.mjs";
import "./job-status.test.mjs";
import "./hypothesis-privacy.test.mjs";

const config = unstable_readConfig({});
const base = "https://worker.example";
const token = randomUUID();
const revision = process.env.GITHUB_SHA || randomUUID();

test("hourly rotation passes the longest registered claim prefix on local D1", async t => {
  const outbound = [];
  const worker = new Miniflare(convertV4MiniflareOptions({
    cf: false, modules: true, scriptPath: ".wrangler/ci-build/server.js",
    compatibilityDate: config.compatibility_date, compatibilityFlags: config.compatibility_flags,
    d1Databases: ["LEDGER"], kvNamespaces: ["CONFIG"],
    durableObjects: { FLEET_ORCHESTRATOR: { className: "FleetOrchestrator", useSQLite: true } },
    r2Buckets: ["ARTIFACTS"],
    // Local producer only. No consumer, model binding or external work.
    queueProducers: { RESEARCH_QUEUE: "fixture-research" },
    outboundService() { outbound.push(1); return new Response(null, { status: 403 }); },
  }));
  t.after(async () => { await worker.dispose(); assert.deepEqual(outbound, []); });
  const db = await worker.getD1Database("LEDGER");
  for (const file of ["schema.sql", "migrations/0008_seed_research_hypotheses.sql"]) {
    const sql = unstable_splitSqlQuery(readFileSync(file, "utf8"));
    await db.batch(sql.map(s => db.prepare(s)));
  }
  const id = "h_orthogonal_mlip_errors_mace_chgnet";
  await db.prepare("UPDATE hypotheses SET status='refuted' WHERE id<>?").bind(id).run();
  // An existing attempt forces SQLite to evaluate the old 51-byte GLOB.
  // An unreproducible attempt must still lead to a fresh evaluation.
  const claim = "auto_eval_v1_" + id + "_fixture";
  await db.prepare(`INSERT INTO claims (claim_id, claim_type, claim_data, created_at)
    VALUES (?, 'HypothesisEvaluationAbstention', '{}', '2026-01-01')`).bind(claim).run();
  const isolate = await worker.getWorker();
  const tick = await isolate.scheduled({ cron: "0 * * * *", scheduledTime: Date.now() });
  assert.equal(tick.outcome, "ok");
  const rotation = await (await worker.getKVNamespace("CONFIG")).get("research:rotation", "json");
  assert.equal(rotation.test_idx, 1);
  const jobs = await db.prepare("SELECT kind FROM research_jobs ORDER BY kind").all();
  assert.deepEqual(jobs.results.map(r => r.kind), ["evaluate", "literature", "round"]);
  assert.equal(await db.prepare("SELECT claim_data FROM claims WHERE claim_id=?").bind(claim).first("claim_data"), "{}");
  const response = await worker.dispatchFetch(base + "/hypotheses/" + id);
  assert.equal(response.status, 200);
  assert.equal((await response.json()).latest_test, null);

  const read = async path => (await worker.dispatchFetch(base + path)).json();
  assert.equal((await read("/health")).observability.evaluator.notes, "pending within grace");
  await db.prepare(`UPDATE research_jobs SET outcome='failed',finished_at=?,error='private fixture'
                    WHERE kind='evaluate'`).bind(new Date().toISOString()).run();
  const failed = await read("/health");
  assert.equal(failed.status, "degraded");
  assert.equal(failed.observability.evaluator.error, "evaluation failed");
  assert.doesNotMatch(JSON.stringify(failed), /private fixture|job-evaluate-/);
  await db.prepare(`UPDATE research_jobs SET error='Hypothesis evaluation abstained (insufficient_data): private fixture'
                    WHERE kind='evaluate'`).run();
  const terminal = await read("/health");
  assert.equal(terminal.status, "ok");
  assert.equal(terminal.observability.evaluator.notes, "abstained");

  const sweep = await isolate.scheduled({ cron: "0 7 * * *", scheduledTime: Date.now() });
  assert.equal(sweep.outcome, "ok");
  const nightly = async () => (await read("/ops/deployments?service=cron-fleet")).deployments[0];
  assert.equal((await nightly()).execution.pending, 25);
  const optedIn = await db.prepare(`SELECT count(*) AS n FROM research_jobs
    WHERE kind='manifold_analysis' AND json_extract(payload,'$.reuseUnchanged')=1`).first("n");
  assert.equal(optedIn, 15);
  await db.prepare(`UPDATE research_jobs SET finished_at=?,
    outcome=CASE WHEN kind='data_purge' THEN 'failed' ELSE 'success' END
    WHERE outcome='pending'`).bind(new Date().toISOString()).run();
  const deployment = await nightly();
  assert.equal(deployment.status, "dispatched");
  assert.deepEqual(deployment.execution, { state: "failed", total: 25, pending: 0, failed: 1, success: 24 });
  assert.doesNotMatch(JSON.stringify([deployment, await read("/ops/cron-runs")]), /job-(manifold|evaluate)|private fixture/);
});

test("weekly CLI through the packaged Worker isolates registered sources and applies limits after eligibility", async t => {
  const outbound = [];
  const worker = new Miniflare(convertV4MiniflareOptions({
    cf: false, modules: true, scriptPath: ".wrangler/ci-build/server.js",
    compatibilityDate: config.compatibility_date, compatibilityFlags: config.compatibility_flags,
    d1Databases: ["LEDGER"], bindings: { INTERNAL_TASK_TOKEN: token, COMMIT_SHA: revision },
    outboundService() { outbound.push(1); return new Response(null, { status: 403 }); },
  }));
  t.after(async () => { await worker.dispose(); assert.deepEqual(outbound, []); });
  const db = await worker.getD1Database("LEDGER");
  const url = base + "/admin/evals/weekly";
  const headers = { "X-Internal-Token": token };
  for (const method of ["GET", "HEAD"]) {
    const denied = await worker.dispatchFetch(url, { method });
    assert.equal(denied.status, 403);
    assert.match(denied.headers.get("cache-control"), /no-store/);
  }
  const probe = await worker.dispatchFetch(url, { method: "HEAD", headers });
  assert.equal(probe.status, 204);
  assert.equal(probe.headers.get("X-Rhizo-Revision"), revision);
  assert.equal(probe.headers.get("X-Rhizo-Weekly"), "1");
  assert.equal((await worker.dispatchFetch(url + "?limit=1", { headers })).status, 400);
  assert.equal((await worker.dispatchFetch(url, { method: "POST", headers })).status, 405);
  assert.equal((await worker.dispatchFetch(url, { headers })).status, 503);
  assert.equal(await db.prepare("SELECT count(*) AS n FROM sqlite_schema WHERE name='evaluations'").first("n"), 0);
  // Only the old endpoint initializes the real schema in this empty local database.
  assert.equal((await worker.dispatchFetch(base + "/admin/evals/recent?limit=1", { headers })).status, 200);
  const now = Date.now();
  const current = new Date(now - 60000).toISOString();
  const age = days => new Date(now - days * 86400000).toISOString();
  const insert = (agent, trace, { stamp = current, evaluator = "self-eval.completeness",
    task = null, span = null, score = 0.4 } = {}) => db.prepare(`
      INSERT INTO evaluations (agent_class, trace_id, task_kind, span_id, evaluator_name, score,
      action_taken, retry_count, created_at, label, explanation)
      VALUES (?, ?, ?, ?, ?, ?, 'retried', 1, ?, 'sensitive', 'sensitive')`)
    .bind(agent, trace, task, span, evaluator, score, stamp);
  const many = (agent, evaluator, n) => db.prepare(`
    WITH RECURSIVE seq(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM seq WHERE x < ?)
    INSERT INTO evaluations (agent_class, trace_id, evaluator_name, score, action_taken, retry_count, created_at)
    SELECT ?, 'synthetic-' || x, ?, 0.5, 'accepted', 0, ? FROM seq`).bind(n, agent, evaluator, current);
  const run = () => weeklyReview({ WORKER_URL: base, INTERNAL_TASK_TOKEN: token },
    (target, opts) => worker.dispatchFetch(target.href, { method: opts.method, headers: opts.headers }), now);
  await db.batch([
    insert("Causal", "sensitive", { stamp: age(1) }), many("Causal", "other", 500),
    insert("Causal", "hidden", { task: "private" }), insert("Causal", "hidden2", { span: "private" }),
    insert("private", "unregistered"), insert("Causal", "bad", { score: 2 }),
    insert("Causal", "bad", { stamp: age(-1) }), insert("Causal", "bad", { stamp: current + "x" }),
    insert("Theorist", "stale", { stamp: age(8) }), insert("GlimThinkAgent", "old", { stamp: age(15) }),
    insert("Literaturist", "oldest"), many("Literaturist", "self-eval.completeness", 499),
    insert("Literaturist", "oldest"), insert("Orchestrator", "seconds", { stamp: current.slice(0, 19) + "Z" }),
  ]);
  const count = () => db.prepare("SELECT count(*) AS n FROM evaluations").first("n");
  const before = await count();
  const quiet = { samples: 0, belowHalf: 0, retries: 0, overflow: false };
  const one = { status: "live", samples: 1, belowHalf: 1, retries: 1, overflow: false };
  const first = await run();
  assert.equal(first.coverage, "complete");
  assert.deepEqual(first.groups, [
    { agent: "Causal", ...one }, { agent: "GlimThinkAgent", status: "empty", ...quiet },
    { agent: "Literaturist", ...one, samples: 500 }, { agent: "Orchestrator", ...one },
    { agent: "Theorist", status: "stale", ...quiet },
  ]);
  assert.equal(await count(), before);
  // Tied timestamps on all five pages. The duplicate of the oldest sample
  // must not move it to the front when the 501st distinct sample arrives.
  await insert("Literaturist", "new", { score: 0.8 }).run();
  const after = await run();
  assert.equal(after.coverage, "truncated");
  assert.deepEqual(after.groups[2], { agent: "Literaturist", status: "live", samples: 500,
    belowHalf: 0, retries: 1, overflow: true });
  assert.deepEqual((await run()).groups, after.groups);
  const response = await worker.dispatchFetch(url, { headers });
  assert.match(response.headers.get("cache-control"), /no-store/);
  assert.deepEqual(Object.keys(await response.clone().json()).sort(), ["asOf", "groups"]);
  assert.doesNotMatch(await response.text(), /sensitive|synthetic|private|trace_id|explanation/);
  assert.equal(await count(), before + 1);
});

async function boot(t, provider, openaiProbe = false) {
  const calls = [];
  const mockBodies = [];
  const unexpected = [];
  const reply = openaiProbe ? "OK" : "The measurements do not establish this claim.";
  const worker = new Miniflare(convertV4MiniflareOptions({
    modules: true, scriptPath: ".wrangler/ci-build/server.js",
    compatibilityDate: config.compatibility_date, compatibilityFlags: config.compatibility_flags,
    durableObjects: {
      ORCHESTRATOR: { className: "Orchestrator", useSQLite: true },
      MANIFOLD_AGENT: { className: "Manifold", useSQLite: true },
      CAUSAL_AGENT: { className: "Causal", useSQLite: true },
    },
    d1Databases: ["LEDGER"], r2Buckets: ["ARTIFACTS"], kvNamespaces: ["CONFIG"],
    queueProducers: { RESEARCH_QUEUE: "research" }, queueConsumers: { research: { maxBatchSize: 1 } },
    bindings: {
      INTERNAL_TASK_TOKEN: token, COMMIT_SHA: revision,
      [provider === "openai" ? "OPENAI_API_KEY" : "ANTHROPIC_API_KEY"]: "fixture",
      ...(provider === "pi" ? {
        OPENAI_API_KEY: "old", RHIZO_PI_API_KEY: "service-test", RHIZO_EVAL_CAPTURE: "1",
        RHIZO_PI_MODELS: JSON.stringify({ providers: { rhizo: {
          api: "openai-completions", apiKey: "$RHIZO_PI_API_KEY",
          baseUrl: "https://pi.example/v1", models: [{ id: "vendor/research" }],
        } } }),
      } : {}),
    },
    outboundService: async request => {
      const url = new URL(request.url);
      const target = url.hostname + url.pathname;
      calls.push(target);
      if (target === "export.arxiv.org/api/query") {
        assert.equal(url.protocol, "https:");
        return new Response("untrusted quota message", { status: 429, headers: { "Retry-After": "900" } });
      }
      if (target === "api.openalex.org/works") {
        return Response.json({ results: [{ title: "Test paper", doi: "https://doi.org/10.0000/sample" }] });
      }
      const body = await request.json().catch(() => ({}));
      mockBodies.push(body);
      const model = body.model;
      if (openaiProbe) {
        assert.equal(url.protocol, "https:");
        assert.equal(target, "api.openai.com/v1/responses");
        assert.equal(request.headers.get("authorization"), "Bearer old");
        assert.equal(body.input[0].content[0].text, "Reply only with OK.");
        assert.equal(body.store, false);
        assert.equal(body.max_output_tokens, 128);
        if (calls.length > 1) {
          return Response.json({ error: { message: "private billing information", type: "insufficient_quota",
            code: "insufficient_quota", param: null } }, { status: 429 });
        }
      }
      if (target === "pi.example/v1/chat/completions") {
        assert.equal(model, "vendor/research");
        assert.equal(request.headers.get("Authorization"), "Bearer service-test");
        return Response.json({ id: "reply", model, object: "chat.completion", created: 1,
          choices: [{ index: 0, message: { role: "assistant", content: reply }, finish_reason: "stop" }],
          usage: { prompt_tokens: 10, completion_tokens: 8, total_tokens: 18 } });
      }
      if (target === "api.anthropic.com/v1/messages") {
        return Response.json({ id: "msg_fixture", model, type: "message", role: "assistant",
          content: [{ type: "text", text: reply }], stop_reason: "end_turn", stop_sequence: null,
          usage: { input_tokens: 10, output_tokens: 8 } });
      }
      if (target === "api.openai.com/v1/responses") {
        return Response.json({ id: "resp_fixture", object: "response", model, status: "completed",
          created_at: Math.floor(Date.now() / 1000), usage: { input_tokens: 10, output_tokens: 8, total_tokens: 18 },
          output: [{ type: "message", id: "msg_fixture", role: "assistant", status: "completed",
            content: [{ type: "output_text", text: reply, annotations: [] }] }] });
      }
      unexpected.push(target);
      return new Response(null, { status: 404 });
    },
  }));
  t.after(async () => {
    await worker.dispose();
    assert.deepEqual(unexpected, []);
  });
  const db = await worker.getD1Database("LEDGER");
  const migrations = readdirSync("migrations").filter(f => f.endsWith(".sql")).sort();
  for (const file of ["schema.bootstrap.sql", ...migrations.map(f => "migrations/" + f)]) {
    const statements = unstable_splitSqlQuery(readFileSync(file, "utf8"));
    if (statements.length) await db.batch(statements.map(sql => db.prepare(sql)));
  }
  async function api(path, body, expected = 200) {
    const response = await worker.dispatchFetch(base + path, body ? {
      method: "POST", headers: { "X-Internal-Token": token, "Content-Type": "application/json" },
      body: JSON.stringify(body),
    } : {});
    const text = await response.text();
    assert.equal(response.status, expected, path + " " + text.slice(0, 200));
    return JSON.parse(text);
  }
  async function completedJob(id) {
    const read = db.prepare("SELECT outcome,error,payload FROM research_jobs WHERE job_id=?1").bind(id);
    let status = await read.first();
    for (let i = 0; i < 100 && status.outcome === "pending"; i++) {
      await delay(50);
      status = await read.first();
    }
    assert.equal(status.outcome, "success", status.error);
    return JSON.parse(status.payload);
  }
  return { worker, db, api, calls, mockBodies, reply, completedJob };
}

for (const [provider, endpoint] of [["pi", "pi.example/v1/chat/completions"], ["anthropic", "api.anthropic.com/v1/messages"], ["openai", "api.openai.com/v1/responses"]]) {
  test("Monday cron reaches " + provider + " once through a named Orchestrator and persists the reply", async t => {
    const { worker, db, calls, reply } = await boot(t, provider);
    const cron = "0 9 * * MON";
    assert.ok(config.triggers.crons.includes(cron));
    await db.prepare("DELETE FROM critiques").run();
    const id = randomUUID();
    await db.prepare("INSERT INTO critiques(id,source,question,created_at) VALUES (?1,'test','Evidence?',datetime('now'))").bind(id).run();
    const isolate = await worker.getWorker();
    for (let i = 0; i < 2; i++) {
      const result = await isolate.scheduled({ cron, scheduledTime: Date.now() });
      assert.equal(result.outcome, "ok", JSON.stringify({ calls, errors: (await db.prepare("SELECT error FROM critique_attempts WHERE critique_id=?1").bind(id).all()).results }));
    }
    const row = await db.prepare("SELECT * FROM critique_results WHERE id=?1").bind(id).first();
    assert.equal(row.status, "completed", row.error);
    assert.equal(row.provider, provider);
    assert.equal(row.response_md, reply);
    const bucket = await worker.getR2Bucket("ARTIFACTS");
    assert.equal(await (await bucket.get(row.response_artifact_key)).text(), reply);
    assert.deepEqual(calls, [endpoint]);
    if (provider === "pi") {
      // Verify the real telemetry wrapper emits the intended private sample.
      const store = await worker.getKVNamespace("CONFIG");
      let batches;
      for (let i = 0; i < 20; i++) {
        batches = await store.list({ prefix: "internal:eval:v1:" });
        if (batches.keys.length) break;
        await delay(50);
      }
      assert.ok(batches.keys.length, "missing private sample");
      const packets = await Promise.all(batches.keys.map(key => store.get(key.name, "json")));
      const top = packets.flat().filter(row => row.name === "ai.generateText");
      assert.equal(top.length, 1);
      assert.ok(top[0].attributes["input.value"]);
      assert.ok(top[0].attributes["output.value"].includes(reply));
      assert.doesNotMatch(JSON.stringify(packets), /service-test|pi\.example/);
      assert.ok(batches.keys.every(k => k.expiration > Date.now() / 1000 + 10000 && k.expiration <= Date.now() / 1000 + 10801));
    }
  });
}

test("the shipped reporting client authenticates, and a queued search persists a retrievable paper", async t => {
  const { worker, api, completedJob, calls } = await boot(t, "anthropic");
  assert.equal((await api("/health")).commit_sha, revision);
  const denied = await worker.dispatchFetch(base + "/ops/report", { method: "POST", body: "{}" });
  assert.equal(denied.status, 403);
  await reportOps("glim-think", {
    WORKER_URL: base, INTERNAL_TASK_TOKEN: token, GITHUB_SHA: revision, JOB_STATUS: "success",
    GITHUB_REPOSITORY: "example/test", GITHUB_WORKFLOW: "deploy", GITHUB_RUN_ID: randomUUID(),
  }, (url, init) => worker.dispatchFetch(url.href, init));
  const deployed = await api("/ops/deployments?service=glim-think");
  assert.equal(deployed.deployments[0].commit_sha, revision);
  const job = await api("/research/literature", { query: "elastic constants", sources: ["openalex"] });
  await completedJob(job.job_id);
  assert.equal((await api("/literature/papers?source=openalex")).papers[0].doi, "10.0000/sample");
  assert.deepEqual(calls, ["api.openalex.org/works"]);
});

test("authenticated recovery enqueues only one seed or forced manifold per task and UTC day", async t => {
  const { worker, api, db, completedJob, calls } = await boot(t, "openai");
  const route = "/admin/recover-research";
  assert.equal((await worker.dispatchFetch(base + route + "?task=Al", { method: "POST" })).status, 403);
  for (const query of ["", "?task=data_purge", "?task=claim-image", "?task=Al&task=Cu", "?task=all"]) {
    await api(route + query, {}, 400);
  }
  const records = Array.from({ length: 12 }, (_, i) =>
    ["C11", "C12", "C44"].map((property, j) => ({
      recordId: randomUUID(), element: "Al", potentialId: "test-" + i, pairStyle: "mlip",
      property, reference: 100, predicted: 100 + i * (j + 1), unit: "GPa",
      provenance: i === 0 ? { a0_optimized: 4.02 } : {},
    }))).flat();
  await api("/ingest/batch", { records });
  await db.prepare("UPDATE records SET provenance='legacy text' WHERE potential_id='test-1'").run();
  for (const task of ["multiproperty_seed", "Al"]) {
    const path = route + "?task=" + task;
    const job = await api(path, { kind: "data_purge", force: false });
    assert.equal(job.status, "enqueued");
    const payload = await completedJob(job.job_id);
    assert.equal(payload.dedup_key, "recovery:" + task + ":" + payload.enqueued_at.slice(0, 10));
    if (task === "Al") {
      assert.equal(payload.kind, "manifold_analysis");
      assert.equal(payload.element, "Al");
      assert.equal(payload.family, "all");
      assert.equal(payload.force, true);
    } else {
      assert.equal(payload.kind, task);
    }
    assert.deepEqual(await api(path, {}), { job_id: job.job_id, status: "duplicate" });
  }
  assert.equal(await db.prepare("SELECT COUNT(*) AS n FROM research_jobs").first("n"), 2);
  assert.equal(await db.prepare("SELECT predicted FROM records WHERE property='a0'").first("predicted"), 4.02);
  const current = await api("/claims/current?claim_type=ManifoldAnalysis");
  assert.equal(JSON.parse(current.claims[0].claim_data).matrix.complete_row_count, 12);
  assert.deepEqual(calls, []);
});

test("manual daily recovery stores and serves an animated GIF without a model request", async t => {
  const { worker, api, calls } = await boot(t, "openai");
  const route = "/admin/submit-vignette?recover=1";
  assert.equal((await worker.dispatchFetch(base + route, { method: "POST" })).status, 403);
  const result = await api(route, {});
  assert.equal(result.ok, true);
  assert.match(result.date, /^\d{4}-\d{2}-\d{2}$/);
  assert.ok(result.vignette_id.startsWith("vignette-" + result.date + "-lattice-"));
  const artifact = await worker.dispatchFetch(base + "/artifacts/vignettes/" + result.vignette_id + ".gif");
  assert.equal(artifact.status, 200);
  assert.equal(artifact.headers.get("Content-Type"), "image/gif");
  const bytes = Buffer.from(await artifact.arrayBuffer());
  assert.equal(bytes.subarray(0, 6).toString(), "GIF89a");
  assert.equal(bytes.at(-1), 0x3b);
  assert.deepEqual(await api(route, {}), result);
  assert.deepEqual(calls, []);
});

test("partial writes are retryable and a new conflict withdraws the current measurement", async t => {
  const { api, db } = await boot(t, "openai");
  const records = Array.from({ length: 12 }, (_, i) =>
    ["C11", "C12", "C44"].map((property, j) => ({
      recordId: randomUUID(), potentialId: "potential-" + i, element: "Al", pairStyle: "eam",
      property, reference: 100, predicted: 100 + i * (j + 1), unit: "GPa",
    }))).flat();
  await db.prepare("CREATE TRIGGER fail_one BEFORE INSERT ON records WHEN NEW.potential_id='potential-0' AND NEW.property='C11' BEGIN SELECT RAISE(ABORT, 'test'); END").run();
  const partial = await api("/ingest/batch", { records }, 503);
  assert.equal(partial.ingested, 35);
  assert.deepEqual(partial.failed_ids, [records[0].recordId]);
  await db.prepare("DROP TRIGGER fail_one").run();
  const retried = await api("/ingest/batch", { records });
  assert.equal(retried.ingested, 1);
  assert.equal(retried.skipped_existing, 35);
  const recompute = async () => (await api("/admin/manifold-recompute", { elements: ["Al"] })).results[0];
  const current = async () => (await api("/claims/current?claim_type=ManifoldAnalysis")).claims;
  const result = await recompute();
  assert.equal(result.potential_count, 12, result.error);
  assert.equal((await current()).length, 1);
  await api("/ingest/batch", { records: [{ ...records[0], recordId: randomUUID(), predicted: 110 }] });
  assert.equal((await recompute()).error, "insufficient_complete_observations");
  assert.equal((await current()).length, 0);
});

test("the Worker withholds an incompatible elastic result, preserves the prior evidence and recovers", async t => {
  const { api, calls, db } = await boot(t, "openai");
  const records = Array.from({ length: 12 }, (_, i) =>
    ["C11", "C12", "C44"].map((property, j) => ({
      recordId: i + property, potentialId: "p" + i, element: "Cu", pairStyle: "eam",
      property, reference: 100, predicted: 100 + i * (j + 1) % 7, unit: "GPa",
    }))).flat();
  records[1].unit = "K";
  assert.equal((await api("/ingest/batch", { records })).ingested, 36);
  const recompute = async () => (await api("/admin/manifold-recompute", { elements: ["Cu"] })).results[0];
  const current = async () => (await api("/claims/current?claim_type=ManifoldAnalysis&status=proposed")).claims;
  const incompatible = await recompute();
  assert.equal(incompatible.error, "insufficient_complete_observations");
  assert.equal(incompatible.matrix.complete_row_count, 11);
  assert.equal(incompatible.matrix.invalid_unit_cell_count, 1);
  assert.deepEqual(await current(), []);
  await db.prepare("UPDATE records SET unit='GPa' WHERE record_id='0C12'").run();
  const first = await recompute();
  assert.equal(first.matrix.contract, "elastic-complete-cases-v3");
  assert.equal(first.potential_count, 12);
  assert.equal((await current()).length, 1);
  await db.prepare("UPDATE records SET reference=120 WHERE record_id='0C12'").run();
  const conflict = await recompute();
  assert.equal(conflict.error, "inconsistent_references");
  assert.equal(conflict.matrix.conflicting_reference_count, 1);
  assert.equal(conflict.pr, undefined);
  assert.deepEqual(await current(), []);
  const retired = await db.prepare("SELECT claim_data FROM claims WHERE claim_id=?").bind(first.claim_id).first("claim_data");
  assert.equal(JSON.parse(retired).previous_success.evidence_ids.length, 36);
  await db.prepare("UPDATE records SET reference=100 WHERE record_id='0C12'").run();
  assert.deepEqual(await recompute(), first);
  assert.equal((await current()).length, 1);
  assert.deepEqual(calls, []);
});

test("CLI preview and abstention skip both generation and diary writes through gated /run", async t => {
  const { api, calls, db, worker, mockBodies } = await boot(t, "openai");
  const bucket = await worker.getR2Bucket("ARTIFACTS");
  const preview = { element: "Cu", analysis_types: [], preview_analysis_types: ["manifold", "causal"] };
  const denied = await worker.dispatchFetch(base + "/run", { method: "POST", body: JSON.stringify(preview) });
  assert.equal(denied.status, 403);
  await api("/run", { analysis_types: ["typo"] }, 400);
  await api("/run", { preview_analysis_types: ["causal"] }, 400);
  await api("/run", { ...preview, analysis_types: ["causal"] }, 400);
  for (const invalid of [{ element: "" }, { only_styles: [] }, { only_styles: "eam" }, { exclude_styles: [null] }]) {
    await api("/run", invalid, 400);
  }
  const records = ["C11", "C12", "C44"].map((property, j) => ({
    recordId: property, potentialId: "p", pairStyle: "eam", element: "Cu", property,
    reference: [180, 120, 80][j], predicted: [180, 120, 80][j], unit: "GPa",
  }));
  await api("/ingest/batch", { records: [records[0]] });
  const sparse = await api("/run", { element: "Cu" });
  assert.equal(sparse.diary.reason, "no_estimate");
  assert.equal(sparse.causal.pooledCorrelation, null);
  assert.equal(sparse.causal.paradoxDetected, null);
  await api("/ingest/batch", { records: [...records.slice(1),
    { ...records[0], recordId: "kelvin", potentialId: "k", reference: 350, predicted: 10, unit: "K" }] });
  const checked = await api("/run", preview);
  assert.deepEqual(checked.diary, { status: "skipped", reason: "preview", narrative: null });
  assert.equal(checked.causal.pooledCorrelation, 1);
  assert.equal(checked.causal.pooledN, 3);
  assert.equal(checked.manifold.error, "insufficient_complete_observations");
  await db.prepare("UPDATE records SET unit='GPa' WHERE record_id='kelvin'").run();
  const disputed = await api("/run", { element: "Cu" });
  assert.equal(disputed.causal.error, "inconsistent_references");
  assert.equal(disputed.diary.reason, "no_estimate");
  assert.deepEqual(calls, []);
  assert.equal((await bucket.list()).objects.length, 0);
  await db.prepare("UPDATE records SET unit='K' WHERE record_id='kelvin'").run();
  const normal = await api("/run", { element: "Cu" });
  assert.equal(normal.diary.status, "stored");
  assert.deepEqual(calls, ["api.openai.com/v1/responses"]);
  assert.match(JSON.stringify(mockBodies), /Within-element sign reversal: unavailable/);
  assert.doesNotMatch(JSON.stringify(mockBodies), /NaN|Infinity|-0\.5683/);
  assert.ok(await bucket.get(normal.diary.articleId));
});

test("private console never calls a model on read, checks only its primary and stores a redacted result", async t => {
  const { worker, calls } = await boot(t, "pi");
  const headers = { "X-Internal-Token": token };
  const root = base + "/workspace/";
  const inspect = () => worker.dispatchFetch(root + "model-ops", { headers });
  assert.equal((await worker.dispatchFetch(base + "/admin/evals/window")).status, 403);
  const denied = await worker.dispatchFetch(root + "model-console");
  assert.equal(denied.status, 403);
  const readyUrl = base + "/admin/model-console-health";
  assert.equal((await worker.dispatchFetch(readyUrl)).status, 403);
  const ready = await worker.dispatchFetch(readyUrl, {headers});
  assert.equal(ready.status, 200);
  assert.deepEqual(await ready.json(), {ok: true, mode: "pi", capture: true, revision});
  const page = await worker.dispatchFetch(root + "model-console", { headers });
  assert.equal(page.status, 200);
  const nonce = page.headers.get("Content-Security-Policy").match(/'nonce-([^']+)'/)[1];
  assert.ok((await page.text()).includes('<script nonce="' + nonce + '">'));
  const response = await inspect();
  assert.equal(response.status, 200);
  assert.match(response.headers.get("Cache-Control"), /private, no-store/);
  const report = await response.json();
  assert.equal(report.mode, "pi");
  assert.equal(report.primary, "vendor/research");
  assert.deepEqual(report.history, []);
  assert.doesNotMatch(JSON.stringify(report), /service-test|pi\.example/);
  const post = origin => worker.dispatchFetch(root + "model-ops/probe", {
    method: "POST", headers: { ...headers, Origin: origin, "Content-Type": "application/json" }, body: "{}",
  });
  assert.equal((await post("https://other.example")).status, 403);
  assert.equal((await inspect()).status, 200);
  assert.deepEqual(calls, []);
  const result = await (await post(base)).json();
  assert.equal(result.reason, "unexpected_reply", JSON.stringify({ calls, result }));
  assert.equal(result.saved, true);
  const history = (await (await inspect()).json()).history;
  assert.equal(history[0].reason, "unexpected_reply");
  assert.doesNotMatch(JSON.stringify(history), /fixture|service-test|measurements|pi\.example/);
  assert.deepEqual(calls, ["pi.example/v1/chat/completions"]);
});

test("a throttled literature source stays quiet while another source is searchable", async t => {
  const { api, calls } = await boot(t, "openai");
  const first = await api("/literature/search", { query: "elastic constants", sources: ["arxiv", "openalex"] });
  assert.equal(first.results.openalex.length, 1);
  assert.equal(first.errors.arxiv, "HTTP 429");
  assert.equal(first.retryAfterSeconds.arxiv, 900);
  const next = await api("/literature/search", { query: "lattice spacings", sources: ["arxiv"] });
  assert.equal(next.errors.arxiv, "HTTP 429");
  assert.ok(next.retryAfterSeconds.arxiv > 850);
  assert.deepEqual(calls.sort(), ["api.openalex.org/works", "export.arxiv.org/api/query"]);
});

test("service checks OpenAI independently from Pi without relaying prompts or retrying denials", async t => {
  const { worker, calls } = await boot(t, "pi", true);
  const endpoint = base + "/ops/openai-selftest";
  const headers = { "X-Internal-Token": token };
  const post = { method: "POST", headers };
  assert.equal((await worker.dispatchFetch(endpoint, { method: "POST" })).status, 403);
  assert.equal((await worker.dispatchFetch(endpoint, { ...post, headers: { ...headers, Origin: base } })).status, 403);
  assert.equal((await worker.dispatchFetch(endpoint + "?model=custom", post)).status, 400);
  assert.equal((await worker.dispatchFetch(endpoint, { ...post, body: "custom input" })).status, 400);
  assert.deepEqual(calls, []);
  const runtime = { WORKER_URL: base, INTERNAL_TASK_TOKEN: token, GITHUB_SHA: revision };
  await recover("check-openai", runtime, (url, init) => worker.dispatchFetch(url, init));
  assert.deepEqual(calls, ["api.openai.com/v1/responses"]);
  const denied = await worker.dispatchFetch(endpoint, post);
  assert.deepEqual(await denied.json(), { ok: false, status: 429, reason: "billing" });
  assert.equal(calls.length, 2);
  const ready = await worker.dispatchFetch(base + "/admin/model-console-health", { headers });
  assert.equal((await ready.json()).mode, "pi");
});

test("trace check requires a bodyless, origin-free service POST and fails closed without OTLP", async t => {
  const { worker, calls } = await boot(t, "openai");
  const endpoint = base + "/ops/agent-trace-check";
  const headers = { "X-Internal-Token": token };
  const post = { method: "POST", headers };
  for (const [path, options, status] of [
    [endpoint, { method: "POST" }, 403], [endpoint, { headers }, 405],
    [endpoint, { ...post, headers: { ...headers, Origin: base } }, 403],
    [endpoint + "?agent=synthetic", post, 400], [endpoint, { ...post, body: "{}" }, 400],
    [endpoint, post, 503],
  ]) {
    const response = await worker.dispatchFetch(path, options);
    assert.equal(response.status, status);
    assert.equal(response.headers.get("Cache-Control"), "no-store");
    assert.doesNotMatch(await response.text(), /conversationId|traceIds/);
  }
  assert.deepEqual(calls, []);
});
