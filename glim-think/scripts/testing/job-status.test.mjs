// Real packaged Worker with local D1 and R2. No queue, model or network binding.
import assert from "node:assert/strict";
import { createHash, randomUUID } from "node:crypto";
import { readFileSync } from "node:fs";
import test from "node:test";
import { Miniflare, convertV4MiniflareOptions, Response } from "miniflare";
import { unstable_readConfig } from "wrangler";

const before = "2026-12-27T18:59:29.999Z";
const upload = "2026-12-27T18:59:30.000Z";
const match = "2026-12-27T18:59:39.000Z";
const later = "2026-12-27T19:00:00.000Z";
const config = unstable_readConfig({});
const origin = "https://fixture.example/admin/research/job-status";
const revision = randomUUID();
const token = randomUUID();
const headers = { "X-Internal-Token": token };

async function fixture(t) {
  const outbound = [];
  const worker = new Miniflare(convertV4MiniflareOptions({
    cf: false, modules: true, scriptPath: ".wrangler/ci-build/server.js",
    compatibilityDate: config.compatibility_date, compatibilityFlags: config.compatibility_flags,
    d1Databases: ["LEDGER"], r2Buckets: ["ARTIFACTS"], bindings: { INTERNAL_TASK_TOKEN: token, COMMIT_SHA: revision },
    outboundService() { outbound.push(1); return new Response(null, { status: 403 }); },
  }));
  t.after(async () => { await worker.dispose(); assert.deepEqual(outbound, []); });
  const db = await worker.getD1Database("LEDGER"), bucket = await worker.getR2Bucket("ARTIFACTS");
  const send = (params = "", opts = {}) => worker.dispatchFetch(origin + params, { headers, ...opts });
  const read = async (params = "") => {
    const response = await send(params);
    assert.equal(response.status, 200);
    assert.match(response.headers.get("cache-control"), /private.*no-store/);
    const body = await response.text();
    assert.doesNotMatch(body, /sensitive|secret|prompt|claim-images|hypothesis_id|payload|dedup_key/);
    assert.ok(!body.includes(token));
    return JSON.parse(body);
  };
  const schema = async () => {
    const sql = (name, which) => readFileSync("src/research/" + name + ".ts", "utf8")
      .split("const " + which + " = `")[1].split("`")[0];
    for (const definition of ["TABLE_DDL", "DEDUP_INDEX", "KIND_INDEX"]) await db.prepare(sql("queue", definition)).run();
    await db.prepare(sql("mlipCampaign", "CELLS_DDL")).run();
    await db.prepare(readFileSync("migrations/0004_claims.sql", "utf8")
      .match(/CREATE TABLE IF NOT EXISTS claims_migrated [^;]+/)[0].replace("claims_migrated", "claims")).run();
  };
  function job(id, kind, { key = "sensitive:" + id, time = before, attempts = 0,
    start = attempts ? time : null, outcome = "pending", finish = outcome === "pending" ? null : later, task = {} } = {}) {
    const payload = JSON.stringify({ kind, dedup_key: key, enqueued_at: time, prompt: "sensitive", ...task });
    return db.prepare(`INSERT INTO research_jobs
      (job_id,kind,dedup_key,payload,enqueued_at,started_at,finished_at,attempts,outcome,error)
      VALUES(?,?,?,?,?,?,?,?,?,?)`).bind(id, kind, key, payload, time, start, finish, attempts, outcome, "sensitive error");
  }
  return { db, bucket, job, schema, read, send };
}

test("job status rejects invalid access and inputs, HEAD and missing storage never bootstrap the ledger", async t => {
  const { db, send, schema, read } = await fixture(t);
  for (const method of ["GET", "HEAD"]) {
    for (const bad of [{}, { "X-Internal-Token": "wrong" }]) {
      const r = await send("", { method, headers: bad });
      assert.equal(r.status, 403);
      assert.match(r.headers.get("cache-control"), /no-store/);
    }
  }
  const probe = await send("", { method: "HEAD" });
  assert.equal(probe.status, 204);
  assert.equal(probe.headers.get("X-Rhizo-Job-Status"), "1");
  assert.equal(probe.headers.get("X-Rhizo-Revision"), revision);
  assert.equal((await send("", { method: "POST" })).status, 405);
  for (const bad of ["?row=0", "?row=5&kind=round", "?row=1&row=2", "?outcome=", "?kind=secret",
    "?cursor=v1.all.all.5.5", "?cursor=v1.round.all.8.2", "?limit=-1", "?row=9007199254740992"])
    assert.equal((await send(bad)).status, 400);
  assert.equal((await send()).status, 503);
  assert.equal(await db.prepare("SELECT count(*) AS n FROM sqlite_schema WHERE name='research_jobs'").first("n"), 0);
  await schema();
  assert.deepEqual((await read()).jobs, []);
  assert.equal((await send("?row=1")).status, 404);
  assert.equal((await send("?cursor=v1.all.all.9.1")).status, 409);
});

test("pending cause stays unknown across deployment, reservations and later successes stay distinct", async t => {
  const { db, job, read, schema } = await fixture(t);
  await schema();
  const key = "secret-key";
  await db.batch([
    job("sensitive-1", "literature", { key, attempts: 4 }),
    job("sensitive-2", "evaluate", { key, time: upload, attempts: 1, outcome: "success" }),
    job("sensitive-3", "literature", { key, time: match, attempts: 1, outcome: "success" }),
    job("sensitive-4", "literature", { attempts: 4, start: later }),
    job("sensitive-5", "literature", { time: later, attempts: 4, outcome: "failed" }),
    job("sensitive-6", "round"),
    job("sensitive-7", "broadcast", { outcome: "failed" }),
    job("sensitive-8", "sensitive", { outcome: "success", attempts: 1, finish: null }),
  ]);
  const snapshot = () => db.prepare("SELECT * FROM research_jobs ORDER BY rowid").all().then(r => r.results);
  const original = await snapshot();
  const report = await read();
  assert.deepEqual(report.rollout, { uploadSecond: upload, lastMismatchSecond: "2026-12-27T18:59:33.000Z", firstMatchSecond: match });
  assert.equal(report.pendingCause, "unknown");
  const jobs = report.jobs;
  assert.deepEqual(jobs.map(r => r.phase), ["started_pending", "success_recorded", "success_recorded",
    "started_pending", "failure_recorded", "reservation_only", "failure_without_start", "inconsistent"]);
  assert.equal(jobs[0].attempts, 4);
  assert.equal(jobs[0].firstStartCohort, "before_upload");
  assert.equal(jobs[1].firstStartCohort, "rollout_window");
  assert.equal(jobs[2].firstStartCohort, "rollout_window");
  assert.equal(jobs[3].enqueueCohort, "before_upload");
  assert.equal(jobs[3].firstStartCohort, "after_first_match");
  assert.equal(jobs[4].enqueueCohort, "after_first_match");
  assert.equal(jobs[7].kind, "unknown");
  assert.equal(jobs[0].jobIdSha256, createHash("sha256").update("sensitive-1").digest("hex"));
  assert.deepEqual(jobs[0].dedup, { coverage: "complete", wouldDeduplicateWithinFence: true,
    nonFailedRefs: [1, 2, 3], laterInsertedSameKindSuccessRef: 3 });
  assert.equal(jobs[0].evidence.relation, "no_direct_link");
  assert.equal(jobs[2].dedup.laterInsertedSameKindSuccessRef, null);
  assert.equal(jobs[4].dedup.wouldDeduplicateWithinFence, false);
  assert.equal(jobs[5].dedup.wouldDeduplicateWithinFence, true);
  assert.deepEqual((await read("?row=1")).jobs, [jobs[0]]);
  assert.deepEqual(await snapshot(), original);
});

test("bounded scans cross an empty filtered page, preserve ties, cap peers and fence new inserts", async t => {
  const { db, job, read, send, schema } = await fixture(t);
  await schema();
  const id = "job-literature-1798400000000-abc123";
  const byId = { headers: { ...headers, "X-Rhizo-Job-Id": id } };
  assert.equal((await send("", byId)).status, 404);
  assert.equal((await send("?kind=literature", byId)).status, 400);
  assert.equal((await send("", { headers: { ...headers, "X-Rhizo-Job-Id": "sensitive" } })).status, 400);
  await db.prepare(`WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i < 128)
    INSERT INTO research_jobs(job_id,kind,dedup_key,payload,enqueued_at)
    SELECT 'other-'||i,'evaluate','sensitive:'||i,'{}',? FROM n`).bind(before).run();
  const one = i => job(i === 0 ? id : "tie-" + i, "literature", { key: "sensitive-tie" });
  await db.batch(Array.from({ length: 10 }, (_, i) => one(i)));
  const filter = "?kind=literature&outcome=pending";
  const first = await read(filter);
  assert.deepEqual(first.jobs, []);
  assert.equal(first.through, 128);
  assert.equal(first.ceiling, 138);
  await one(10).run();
  assert.equal((await send("?kind=round&outcome=pending&cursor=" + first.nextCursor)).status, 400);
  const next = filter + "&cursor=" + first.nextCursor;
  const second = await read(next);
  assert.deepEqual((await read(next)).jobs, second.jobs);
  assert.equal(second.jobs[0].dedup.coverage, "truncated");
  assert.equal(second.jobs[0].dedup.nonFailedRefs.length, 8);
  const third = await read(filter + "&cursor=" + second.nextCursor);
  assert.equal(third.nextCursor, null);
  assert.deepEqual([...second.jobs, ...third.jobs].map(j => j.ref), Array.from({ length: 10 }, (_, i) => i + 129));
  assert.equal((await read("?row=139")).jobs[0].ref, 139);
  const response = await send("", byId);
  assert.equal(response.status, 200);
  const text = await response.text();
  assert.ok(!text.includes(id));
  assert.equal(JSON.parse(text).nextCursor, null);
  assert.deepEqual(JSON.parse(text).jobs, [second.jobs[0]]);
});

test("successful fan-out can have one missing child and a current claim can be withdrawn independently", async t => {
  const { db, job, read, schema } = await fixture(t);
  await schema();
  const success = { attempts: 1, outcome: "success" };
  const task = { element: "Cu" };
  await db.batch([
    job("sensitive-parent", "round", { ...success, task }),
    job("sensitive-child", "manifold_analysis", { ...success, task, key: "round-manifold:Cu:sensitive-parent" }),
    job("sensitive-other", "causal_screen", { ...success, key: "round-causal:element:old-timestamp" }),
    job("sensitive-other-round", "round", { ...success, task: { element: "Ni", analysis_types: ["causal"] } }),
    job("sensitive-legacy", "round", { ...success, task }),
    job("sensitive-family", "manifold_analysis", { ...success, task: { element: "Cu", family: "eam/alloy" } }),
  ]);
  const id = "current:ManifoldAnalysis:element=Cu:family=all";
  const claim = (canonical, family = "all") => JSON.stringify({ current_state: { canonical, dimensions: { element: "Cu", family } },
    previous_success: { description: "sensitive" } });
  await db.prepare("INSERT INTO claims (claim_id,claim_type,claim_data,evidence_ids) VALUES (?,'ManifoldAnalysis',?,?)")
    .bind(id, claim(true), '["sensitive-reference"]').run();
  await db.prepare("INSERT INTO claims (claim_id,claim_type,claim_data,evidence_ids) VALUES (?,'ManifoldAnalysis',?,?)")
    .bind("current:ManifoldAnalysis:element=Cu:family=eam%2Falloy", claim(false, "eam/alloy"), "[]").run();
  const { jobs } = await read();
  assert.equal(jobs[0].completionScope, "fanout");
  assert.equal(jobs[0].phase, "success_recorded");
  assert.deepEqual(jobs[0].evidence, { relation: "parent_key_matches", children: [
    { kind: "manifold_analysis", refs: [{ ref: 2, phase: "success_recorded" }], truncated: false },
    { kind: "causal_screen", refs: [], truncated: false },
  ] });
  assert.deepEqual(jobs[1].evidence, { relation: "same_dimensions_only", state: "canonical_with_references" });
  assert.equal(jobs[3].evidence.children.length, 1);
  assert.ok(jobs[4].evidence.children.every(child => !child.refs.length));
  assert.deepEqual(jobs[5].evidence, { relation: "same_dimensions_only", state: "withdrawn" });
  await db.prepare("UPDATE claims SET claim_data=?, evidence_ids='[]' WHERE claim_id=?").bind(claim(false), id).run();
  const child = (await read("?row=2")).jobs[0];
  assert.equal(child.evidence.state, "withdrawn");
  assert.equal(child.phase, "success_recorded");
});

test("dispatch success cannot substitute for missing cell metrics, and a reassigned cell loses the match", async t => {
  const { db, job, schema, read } = await fixture(t);
  await schema();
  const campaign = "sensitive-campaign", cell = "sensitive-cell";
  const task = { campaign_id: campaign, run_id: campaign, cell_id: cell, row_id: "row", mlip_id: "model", variant_id: "baseline" };
  await job("sensitive-dispatch", "mlip_cell_run", { key: "mlip-campaign:" + campaign + ":" + cell,
    attempts: 1, outcome: "success", task }).run();
  const current = async () => (await read()).jobs[0];
  assert.equal((await current()).evidence.relation, "no_exact_cell_match");
  await db.prepare(`INSERT INTO mlip_campaign_cells
    (cell_id,campaign_id,row_id,mlip_id,variant_id,status,job_id,accuracy_score,accuracy_unit,speed_score,created_at,updated_at)
    VALUES(?,?,'row','model','baseline','completed','sensitive-dispatch',0,'eV',20,?,?)`)
    .bind(cell, campaign, before, later).run();
  const row = await current();
  assert.equal(row.completionScope, "dispatch");
  assert.deepEqual(row.evidence, { relation: "linked_cell_snapshot", status: "completed",
    accuracyWithUnit: true, speedWithUnit: false });
  await db.prepare("UPDATE mlip_campaign_cells SET speed_unit='sensitive'").run();
  assert.equal((await current()).evidence.speedWithUnit, true);
  await db.prepare("UPDATE mlip_campaign_cells SET job_id='replacement'").run();
  assert.equal((await current()).evidence.relation, "no_exact_cell_match");
  await db.prepare("DROP TABLE mlip_campaign_cells").run();
  const missing = await current();
  assert.equal(missing.phase, "success_recorded");
  assert.equal(missing.evidence.relation, "unavailable");
});

test("media object and claim pointer can exist separately without a completion receipt", async t => {
  const { db, bucket, job, schema, read } = await fixture(t);
  await schema();
  const task = { claim_id: "sensitive-claim" };
  await db.batch([
    job("sensitive-image", "claim-image", { attempts: 4, task }),
    job("sensitive-audio", "claim-audio", { attempts: 1, outcome: "failed", task }),
    job("sensitive-bad", "claim-image", { task: { claim_id: "../sensitive" } }),
    job("sensitive-invalid", "claim-image", { task }),
  ]);
  await db.prepare("UPDATE research_jobs SET payload='{' WHERE rowid=4").run();
  await db.prepare("INSERT INTO claims(claim_id,claim_data) VALUES(?,?)")
    .bind(task.claim_id, JSON.stringify({ audio_key: "claim-audio/sensitive-claim.wav" })).run();
  const key = "claim-images/sensitive-claim.png";
  await bucket.put(key, "synthetic bytes");
  const { jobs } = await read();
  assert.equal(jobs[0].phase, "started_pending");
  assert.deepEqual(jobs[0].evidence, { relation: "same_claim_path_only", claim: "unlinked", object: "nonempty" });
  assert.deepEqual(jobs[1].evidence, { relation: "same_claim_path_only", claim: "linked", object: "absent" });
  assert.equal(jobs[2].evidence.relation, "unverifiable");
  assert.equal(jobs[3].evidence.relation, "unverifiable");
  await db.prepare("DROP TABLE claims").run();
  assert.deepEqual((await read("?row=1")).jobs[0].evidence,
    { relation: "same_claim_path_only", claim: "unavailable", object: "nonempty" });
  assert.equal(await (await bucket.get(key)).text(), "synthetic bytes");
});
