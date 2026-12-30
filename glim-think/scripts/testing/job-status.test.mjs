// Real packaged Worker with local D1 and R2. No queue, model or network binding.
import assert from "node:assert/strict";
import { createHash, randomUUID } from "node:crypto";
import { chmodSync, linkSync, mkdtempSync, readFileSync, rmSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { Miniflare, convertV4MiniflareOptions, Response } from "miniflare";
import { unstable_readConfig } from "wrangler";
import { manifest } from "../job-manifest.mjs";

const before = "2026-12-27T18:59:29.999Z";
const upload = "2026-12-27T18:59:30.000Z";
const match = "2026-12-27T18:59:39.000Z";
const later = "2026-12-27T19:00:00.000Z";
const config = unstable_readConfig({});
const origin = "https://fixture.example/admin/research/job-status";
const sha = text => createHash("sha256").update(text).digest("hex");
const revision = sha(randomUUID()).slice(0, 40);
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
  const dispatch = (url, options) => worker.dispatchFetch(url, options);
  return { db, bucket, job, schema, read, send, dispatch };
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

const manifestHeaders = { ...headers, "X-Rhizo-Job-Manifest": "1" };
const settings = { WORKER_URL: new URL(origin).origin, GLIM_REVISION: revision, INTERNAL_TASK_TOKEN: token };

function files(t) {
  const dir = mkdtempSync(join(tmpdir(), "rhizo-private-test-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  return name => join(dir, name + ".json");
}

test("manifest HEAD works without a ledger, refuses browser, mixed selectors and anonymous access", async t => {
  const { send, db } = await fixture(t);
  for (const method of ["HEAD", "GET"]) {
    for (const extra of [{}, { ...headers, Origin: "https://fixture.example" }, { ...headers, "Sec-Fetch-Site": "cross-site" },
      { "X-Internal-Token": "other" }]) {
      const res = await send("", { method, headers: { "X-Rhizo-Job-Manifest": "1", ...extra } });
      assert.equal(res.status, 403);
      assert.match(res.headers.get("cache-control"), /no-store/);
    }
  }
  const head = await send("", { method: "HEAD", headers: manifestHeaders });
  assert.equal(head.status, 204);
  assert.equal(head.headers.get("X-Rhizo-Job-Manifest"), "1");
  assert.equal(head.headers.get("X-Rhizo-Revision"), revision);
  assert.equal((await send("", { method: "HEAD" })).headers.has("X-Rhizo-Job-Manifest"), false);
  assert.equal((await send("", { method: "POST", headers: manifestHeaders })).status, 405);
  for (const params of ["?kind=literature&kind=literature", "?row=1", "?cursor=v1.all.all.2.1", "?kind=%72ound", "?kind=round&"])
    assert.equal((await send(params, { headers: manifestHeaders })).status, 400);
  for (const extra of [{ "X-Rhizo-Job-Manifest": "1, 1" }, { "X-Rhizo-Job-Id": "job-round-1798400000000-abc123" },
    { "X-Rhizo-Job-After": "v1.all.all.2.1" }])
    assert.equal((await send("", { headers: { ...manifestHeaders, ...extra } })).status, 400);
  assert.equal((await send("", { headers: manifestHeaders })).status, 503);
  assert.equal(await db.prepare("SELECT count(*) AS n FROM sqlite_schema WHERE name='research_jobs'").first("n"), 0);
});

test("private export distinguishes byte intent, key reuse, recorded finishes and independently changing evidence", async t => {
  const { schema, db, bucket, dispatch, job, read } = await fixture(t);
  await schema();
  const file = files(t), beforeFile = file("before"), again = file("again"), after = file("after");
  const key = "literature:sensitive search:Δ", task = { claim_id: "sensitive-claim" };
  const id = "job-literature-1798400000000-abc123";
  const done = { time: later, attempts: 1, outcome: "success" };
  await db.batch([
    job(id, "literature", { key, attempts: 4 }),
    job("sensitive-later", "literature", { key, ...done }),
    job("sensitive-media", "claim-image", { task, attempts: 4 }),
    job("sensitive-voice", "claim-audio", { task, ...done, outcome: "failed" }),
    job("sensitive-canonical", "manifold_analysis", { task: { element: "Cu" }, ...done }),
    job("job-round-1798400000000-abcdef", "literature", { task: { kind: "evaluate" } }),
    job("sensitive-large", "broadcast", { key: "x".repeat(1025), task: { source: "x".repeat(17000) } }),
    job("sensitive-malformed", "round"),
    db.prepare("UPDATE research_jobs SET payload='{' WHERE rowid=8"),
    db.prepare("INSERT INTO claims(claim_id,claim_data) VALUES(?,?)").bind(task.claim_id,
      JSON.stringify({ audio_key: "claim-audio/sensitive-claim.wav" })),
    db.prepare("INSERT INTO claims(claim_id,claim_type,claim_data,evidence_ids) VALUES (?,'ManifoldAnalysis',?,?)")
      .bind("current:ManifoldAnalysis:element=Cu:family=all",
        JSON.stringify({ current_state: { canonical: true, dimensions: { element: "Cu", family: "all" } } }), '["sensitive-reference"]'),
  ]);
  const object = "claim-images/sensitive-claim.png";
  await bucket.put(object, "first synthetic bytes");
  const initial = await db.prepare("SELECT * FROM research_jobs ORDER BY rowid").all();
  const run = (...args) => manifest(args, settings, dispatch);
  const baseline = await run("export", beforeFile);
  assert.deepEqual(await run("export", again), baseline);
  assert.equal(baseline.rows, 8);
  assert.equal(baseline.repeatedKeyRows, 1);
  assert.equal(baseline.uncertainIntents, 3);
  assert.equal((await run("compare", beforeFile, again)).changedRows, 0);
  assert.equal(statSync(beforeFile).mode & 0o777, 0o600);
  const text = readFileSync(beforeFile, "utf8");
  assert.doesNotMatch(text, /sensitive|literature:|prompt|claim-images|error|payload|dedup_key|fixture\.example|xxxx/);
  assert.ok(!text.includes(token));
  const [{ page, sha256 }] = JSON.parse(text);
  assert.equal(sha(JSON.stringify(page)), sha256);
  assert.equal(page.pendingCause, "unknown");
  assert.equal(page.consistency, "non_atomic");
  const [old, newer, image, voice, canonical, wrong, large, broken] = page.jobs;
  assert.equal(old.jobId, id);
  assert.equal(old.jobIdSha256, sha(id));
  assert.equal(old.keySha256, sha(key));
  assert.equal(old.intentSha256, sha(initial.results[0].payload));
  assert.equal(old.phase, "started_pending");
  assert.equal(old.attempts, 4);
  assert.equal(old.enqueueCohort, "before_upload");
  assert.equal(old.dedup.laterInsertedSameKindSuccessRef, 2);
  assert.equal(newer.keySha256, old.keySha256);
  assert.equal(newer.jobId, null);
  assert.equal(newer.phase, "success_recorded");
  assert.equal(newer.enqueueCohort, "after_first_match");
  assert.equal(image.evidence.claim, "unlinked");
  assert.equal(image.evidence.object, "nonempty");
  assert.equal(image.evidence.objectVersionSha256, sha((await bucket.head(object)).version));
  assert.equal(voice.evidence.claim, "linked");
  assert.equal(voice.evidence.object, "absent");
  assert.equal(canonical.evidence.referenceListSha256, sha('["sensitive-reference"]'));
  assert.equal(wrong.jobId, null);
  assert.equal(wrong.envelope, "unverified");
  assert.equal(large.keySha256, null);
  assert.equal(large.intentSha256, null);
  assert.equal(large.envelope, "unavailable");
  assert.equal(broken.intentSha256, sha("{"));
  assert.equal(broken.evidence.relation, "unverifiable");
  assert.deepEqual((await db.prepare("SELECT * FROM research_jobs ORDER BY rowid").all()).results, initial.results);
  assert.ok(!(await read()).jobs.some(j => "keySha256" in j || "jobId" in j || "objectVersionSha256" in j.evidence));

  await db.prepare("UPDATE research_jobs SET payload=json_set(payload,'$.prompt','changed') WHERE rowid=2").run();
  await db.prepare("UPDATE research_jobs SET outcome='failed', finished_at=? WHERE rowid=1").bind(later).run();
  await db.prepare("UPDATE claims SET evidence_ids='[]' WHERE claim_type='ManifoldAnalysis'").run();
  await bucket.put(object, "replaced");
  await run("export", after);
  const diff = await manifest(["compare", beforeFile, after], settings, () => assert.fail("offline comparison"));
  assert.notEqual(diff.before.sha256, diff.after.sha256);
  assert.equal(diff.changedIntent, 1);
  assert.equal(diff.changedReceipt, 1);
  assert.equal(diff.changedEvidence, 2);
  assert.equal(diff.changedDedup, 2);
  assert.equal(diff.matched, 8);
  assert.equal(readFileSync(beforeFile, "utf8"), text);
});

test("manifest resumes a sparse scan, fences new inserts and rejects swapped filters, cursor edits and duplicate IDs", async t => {
  const { db, job, dispatch, send, schema } = await fixture(t);
  await schema();
  await db.prepare("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<128) " +
    "INSERT INTO research_jobs(job_id,kind,dedup_key,payload,enqueued_at) " +
    "SELECT 'skip-'||i,'broadcast','other-'||i,'{}',? FROM n").bind(before).run();
  await db.batch(Array.from({ length: 26 }, (_, i) => job("legacy-" + i, "literature", { key: "same-key" })));
  const requests = [];
  const checked = (url, options) => {
    assert.equal(url, origin + "?kind=literature&outcome=pending");
    assert.equal(options.method, "GET");
    assert.equal(options.redirect, "error");
    requests.push(url);
    return dispatch(url, options);
  };
  const file = files(t);
  const run = (...args) => manifest(args, settings, checked);
  const a = await run("export", file("a"), "literature", "pending");
  assert.equal(a.rows, 24);
  assert.equal(a.scan, "partial");
  assert.equal(a.canResume, true);
  assert.equal(a.repeatedKeyRows, 23);
  assert.equal(requests.length, 4);
  const saved = readFileSync(file("a"), "utf8");
  const pages = JSON.parse(saved);
  assert.deepEqual(pages[0].page.jobs, []);
  assert.equal(pages[1].page.jobs[0].dedup.coverage, "truncated");
  const cursor = pages.at(-1).nextCursor;
  const resume = (c, params = "?kind=literature&outcome=pending", h = manifestHeaders) =>
    send(params, { headers: { ...h, "X-Rhizo-Job-After": c } });
  assert.equal((await resume(cursor, "?kind=literature")).status, 400);
  assert.equal((await resume(cursor, undefined, headers)).status, 400);
  assert.equal((await resume(cursor, undefined, { ...manifestHeaders, "X-Internal-Token": "revoked" })).status, 403);
  for (const bad of [cursor + ", " + cursor, cursor.replace("154.152", "154.151"), cursor.slice(0, -1),
    cursor.replace("154.", "0154."), cursor.slice(0, -1) + (cursor.endsWith("f") ? "a" : "f")])
    assert.equal((await resume(bad)).status, 400);
  await job("late", "literature").run();
  const b = await run("resume", file("a"), file("b"));
  assert.equal(b.pages, 5);
  assert.equal(b.scan, "at_ceiling");
  assert.equal(b.rows, 26);
  assert.equal(b.canResume, false);
  assert.deepEqual(await run("resume", file("a"), file("retry")), b);
  const joined = JSON.parse(readFileSync(file("b"), "utf8")).flatMap(p => p.page.jobs);
  assert.deepEqual(joined.map(j => j.ref), Array.from({ length: 26 }, (_, i) => i + 129));
  assert.equal(new Set(joined.map(j => j.jobIdSha256)).size, 26);
  await assert.rejects(run("resume", file("b"), file("invalid")));
  // A reused job ID beyond the first page cannot silently replace an earlier receipt.
  await db.prepare("UPDATE research_jobs SET job_id='moved' WHERE rowid=129").run();
  await db.prepare("UPDATE research_jobs SET job_id='legacy-0' WHERE rowid=153").run();
  await assert.rejects(run("resume", file("a"), file("duplicate")));
  await db.prepare("DELETE FROM research_jobs WHERE rowid>152").run();
  assert.equal((await resume(cursor)).status, 409);
  await assert.rejects(run("resume", file("a"), file("shortened")));
  assert.equal(readFileSync(file("a"), "utf8"), saved);
});

test("manifest verifies the file and source before resuming and never follows redirects or persists partial failures", async t => {
  const { db, schema, job, dispatch } = await fixture(t);
  await schema();
  const file = files(t), a = file("first");
  const start = await manifest(["export", file("empty")], settings, dispatch);
  assert.equal(start.rows, 0);
  assert.equal(start.canResume, false);
  await db.batch(Array.from({ length: 33 }, (_, i) => job("job-" + i, "literature")));
  await manifest(["export", a], settings, dispatch);
  const raw = readFileSync(a, "utf8");
  const invalid = async (args, override = {}) => {
    let calls = 0;
    await assert.rejects(manifest(args, { ...settings, ...override }, () => { calls++; }));
    assert.equal(calls, 0);
  };
  const next = input => ["resume", input, file("new")];
  for (const change of [
    p => p.reverse(), p => p.splice(1, 1), p => p.push(p[3]), p => { p[0].readAt = later; },
    p => { p[0].page.jobs[0].attempts = 10; p[0].sha256 = sha(JSON.stringify(p[0].page)); },
    p => { p[3].nextCursor = p[2].nextCursor; }, p => { p[0].unapproved = "sensitive"; },
  ]) {
    const pages = JSON.parse(raw);
    change(pages);
    writeFileSync(file("edited"), JSON.stringify(pages) + "\n", { mode: 0o600 });
    await invalid(next(file("edited")));
  }
  for (const override of [{ GLIM_REVISION: "f".repeat(40) }, { INTERNAL_TASK_TOKEN: "other" },
    { WORKER_URL: "https://other.example" }, { WORKER_URL: "http://fixture.example" },
    { WORKER_URL: "https://private@fixture.example" }, { WORKER_URL: settings.WORKER_URL + "/admin/recover-research" }])
    await invalid(next(a), override);
  await invalid(["export", a]);
  await invalid(["export", "relative.json"]);
  await invalid(["export", file("x"), "arbitrary", "pending"]);
  await invalid(["recover", file("x")]);
  symlinkSync(a, file("symlink"));
  await invalid(next(file("symlink")));
  writeFileSync(file("unsafe"), "[]");
  chmodSync(file("unsafe"), 0o644);
  await invalid(next(file("unsafe")));
  linkSync(a, file("hardlink"));
  await invalid(next(a));

  let calls = 0;
  const failed = async (url, options) => {
    assert.equal(options.redirect, "error");
    return ++calls === 1 ? dispatch(url, options) : new globalThis.Response("sensitive", { status: 302 });
  };
  await assert.rejects(manifest(["export", file("out")], settings, failed));
  assert.equal(calls, 2);
  const untrusted = async (url, options) => {
    const reply = await dispatch(url, options);
    const entry = await reply.json();
    entry.page.jobs[0].query = "sensitive";
    entry.sha256 = sha(JSON.stringify(entry.page));
    return new globalThis.Response(JSON.stringify(entry), { headers: reply.headers });
  };
  await assert.rejects(manifest(["export", file("out")], settings, untrusted));
  assert.throws(() => statSync(file("out")), { code: "ENOENT" });
  assert.equal(readFileSync(a, "utf8"), raw);
});

test("offline triage separates reservations, starts, terminal and ambiguous receipts without attributing retries", async t => {
  const { schema, db, job, dispatch } = await fixture(t);
  await schema();
  const file = files(t), a = file("left"), b = file("right");
  const shared = "sensitive:shared";
  await db.batch([
    job("reserved", "literature", {}),
    job("busy", "literature", { attempts: 4, key: shared }),
    job("distinct", "literature", { attempts: 1, outcome: "success", key: shared }),
    job("before-start", "literature", {}),
    job("after-start", "literature", { attempts: 1 }),
    job("dispatch", "mlip_cell_run", { attempts: 1 }),
    job("changed-time", "evaluate", {}),
    job("fan-out", "round", { attempts: 1 }),
    job("legacy", "literature", {}),
    db.prepare("UPDATE research_jobs SET payload='{}' WHERE job_id='legacy'"),
  ]);
  const run = (...args) => manifest(args, settings, dispatch);
  const baseline = await run("export", a);
  await run("export", file("pending1"), "all", "pending");
  await db.batch([
    db.prepare("UPDATE research_jobs SET finished_at=?, outcome='failed' WHERE job_id IN ('before-start','after-start')").bind(later),
    db.prepare("UPDATE research_jobs SET finished_at=?, outcome='success' WHERE job_id IN ('dispatch','fan-out')").bind(later),
    db.prepare("UPDATE research_jobs SET enqueued_at=? WHERE job_id='changed-time'").bind(later),
  ]);
  await run("export", b);
  const compare = (first, second) => manifest(["compare", first, second], settings, () => assert.fail("offline only"));
  const delta = await compare(a, b);
  assert.equal(delta.changedReceipt, 5, "a different enqueue time is a changed receipt too");
  assert.equal(baseline.pages, 2);
  assert.deepEqual(delta.before.phases, { reservation_only: 4, started_pending: 4, success_recorded: 1,
    failure_recorded: 0, failure_without_start: 0, duplicate_recorded: 0, inconsistent: 0 });
  assert.deepEqual(delta.after.successScope, { handler: 1, fanout: 1, dispatch: 1, unknown: 0 });
  assert.deepEqual(delta.pendingAtLeft, {
    reservationOnly: 1, startedPending: 1, successRecorded: 2, failedWithoutStart: 1, failedAfterStart: 1,
    duplicateRecorded: 0, ambiguous: 2, absentFromRight: 0,
  });
  assert.equal(delta.pendingCause, "unknown");
  assert.equal(delta.delivery, "unknown");
  assert.equal((await compare(b, a)).pendingAtLeft.successRecorded, 0);
  assert.doesNotMatch(JSON.stringify(delta), /sensitive|shared|legacy|literature|changed-time|prompt/);
  assert.deepEqual((await compare(a, b)), delta);
  await run("export", file("pending2"), "all", "pending");
  const filtered = await compare(file("pending1"), file("pending2"));
  assert.equal(filtered.pendingAtLeft.absentFromRight, 4);
  assert.equal(filtered.pendingAtLeft.successRecorded, 0);
  assert.equal(filtered.pendingAtLeft.ambiguous, 2);
  assert.equal(Object.values(filtered.pendingAtLeft).reduce((a, b) => a + b), 8);
  await db.batch([
    db.prepare("UPDATE research_jobs SET attempts=1 WHERE job_id='busy'"),
    db.prepare("UPDATE research_jobs SET payload=json_set(payload,'$.prompt','replacement') WHERE job_id='reserved'"),
  ]);
  await run("export", file("replaced"));
  const changed = await compare(a, file("replaced"));
  assert.equal(changed.pendingAtLeft.ambiguous, 4);
  assert.equal(changed.pendingAtLeft.startedPending, 0);
});
