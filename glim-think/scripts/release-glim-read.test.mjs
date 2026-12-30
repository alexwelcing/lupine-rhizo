import assert from "node:assert/strict";
import test from "node:test";
import { deploymentReceipt, healthSignals, previous, prior, probe, revision, rollout } from "./release-glim-read.mjs";

const candidate = "12345678-aaaa-4abc-aaaa-123456789abc";
const origin = "https://fixture.example";

test("a public failure identifies its workload without exposing heartbeat rows", async () => {
  const components = new Map([
    ["daily-vignette", "daily illustration"], ["proof-jobs", "proof coordination"],
    ["smoketest", "smoke check"], ["durable-lease-reconciler", "lease reconciliation"],
    ["hourly-broadcast", "lab broadcast"], ["research-orchestrator", "research orchestration"],
    ["critique-drain", "critique processing"], ["nightly-fleet", "fleet dispatch"],
  ]);
  const at = "2026-12-29T09:00:13.457Z";
  const row = (name, outcome = "failed") => ({
    cron_name: name, last_outcome: outcome, last_started_at: at, last_duration_ms: 42,
    run_id: "private", error: "sensitive",
  });
  const read = rows => healthSignals(origin, previous, async () => Response.json({
    commit_sha: previous, status: "degraded", active_hypotheses: ["sensitive"],
    observability: { cron_runs: rows, last_smoketest: { overall_outcome: "pass" }, recent_errors: ["private"] },
  }));
  for (const [name, workload] of components) {
    const receipt = await read([...components.keys()].map(k => row(k, k === name ? "failed" : "success")));
    assert.deepEqual(receipt.failures, [{ workload, startedAt: at, durationMs: 42 }]);
    assert.doesNotMatch(JSON.stringify(receipt), /private|sensitive|cron_name|run_id|error/);
  }
  const mixed = await read([
    row("nightly-fleet", "running"), row("research-orchestrator", "fail"),
    { ...row("hourly-broadcast", "failure"), last_started_at: "2026-02-30T00:00:00.000Z", last_duration_ms: -1 },
    { ...row("proof-jobs"), last_started_at: at + "\nprivate", last_duration_ms: "42" },
    row("private"), row("__proto__"), row(["nightly-fleet"]),
  ]);
  assert.deepEqual(mixed.failures, [
    { workload: "research orchestration", startedAt: at, durationMs: 42 },
    { workload: "lab broadcast", startedAt: null, durationMs: null },
    { workload: "proof coordination", startedAt: null, durationMs: null },
    { workload: "unknown" }, { workload: "unknown" }, { workload: "unknown" },
  ]);
});

test("hourly diagnostics require a single adjacent public signal and never repeat its text", async () => {
  const at = "2026-01-01T03:00:17.342Z";
  const row = { cron_name: "research-orchestrator", last_outcome: "failed", last_started_at: at, last_duration_ms: 739 };
  const signal = { source: "cron:research-orchestrator", occurred_at: "2026-01-01T03:00:18.081Z",
    message: "D1_ERROR: no such column: sensitive", context_json: "sensitive" };
  const read = async (errors, rows = [row]) => {
    let requests = 0;
    const result = await healthSignals(origin, previous, async (url, options) => {
      assert.equal(new URL(url).pathname, "/health");
      assert.equal(options.credentials, "omit");
      requests++;
      return Response.json({ commit_sha: previous, status: "degraded",
        observability: { cron_runs: rows, recent_errors: errors } });
    });
    assert.equal(requests, 1);
    assert.doesNotMatch(JSON.stringify(result), /sensitive|cron:|context_json|message|column|occurred_at|D1_ERROR/);
    return result.failures[0].adjacentSignal;
  };
  const other = { ...signal, source: "cron:hourly-broadcast" };
  assert.equal(await read([other, signal]), "D1 schema");
  for (const [message, label] of [
    ["D1_TYPE_ERROR: sensitive", "D1 binding"], ["D1_ERROR: sensitive", "D1"],
    ["D1_ERROR: too many SQL variables", "D1 limit"], ["D1_ERROR: sensitive: SQLITE_CONSTRAINT_UNIQUE", "D1 constraint"],
    ["Cannot read private member #sensitive", "runtime receiver"],
    ["Cannot read properties of null (reading 'element_idx')", "null rotation"],
    ["Queue send failed: sensitive", "queue send"], ["KV PUT failed: 429 sensitive", "KV write 429"],
    ["KV PUT failed: 500 sensitive", "KV write"], ["Concurrent research job reservation failed", "reservation conflict"],
    ["Too many subrequests.", "subrequest limit"], ["sensitive D1_ERROR: sensitive", "unclassified"],
  ]) assert.equal(await read([{ ...signal, message }]), label);
  assert.equal(await read([{ ...signal, occurred_at: "2026-01-01T03:00:20.081Z" }]), "D1 schema");
  for (const errors of [null, [], [other], [signal, signal], [signal, ...Array(5).fill(other)],
    [{ ...signal, message: ["D1_ERROR: sensitive"] }], [{ ...signal, message: "x".repeat(2001) }],
    [{ ...signal, occurred_at: "2026-01-01T03:00:18.080Z" }],
    [{ ...signal, occurred_at: "2026-01-01T03:00:20.082Z" }],
    [signal, { ...signal, occurred_at: signal.occurred_at + "sensitive" }]]) assert.equal(await read(errors), undefined);
  for (const rows of [[row, row], [{ ...row, last_duration_ms: null }], [{ ...row, last_started_at: "bad" }],
    [{ ...row, cron_name: "hourly-broadcast" }]]) assert.equal(await read([signal], rows), undefined);
});

test("public health reasons are revision-bound, credential-free and independent of job causes", async () => {
  const read = (status, smoke, outcomes, sha = previous) => healthSignals(origin, previous, async (url, opts) => {
    assert.equal(new URL(url).origin, origin);
    assert.equal(new URL(url).pathname, "/health");
    assert.equal(opts.method, "GET");
    assert.equal(opts.credentials, "omit");
    assert.equal(opts.redirect, "error");
    assert.equal(opts.headers, undefined);
    return Response.json({ status, commit_sha: sha, observability: {
      last_smoketest: smoke && { overall_outcome: smoke, run_id: "sensitive" },
      cron_runs: outcomes.map(last_outcome => ({ last_outcome, cron_name: "sensitive" })),
      recent_errors: ["sensitive"],
    } });
  });
  assert.deepEqual(await read("ok", null, []), { status: "ok", smoke: "unknown", scheduled: "unknown", failures: [] });
  assert.deepEqual(await read("degraded", "fail", ["success"]),
    { status: "degraded", smoke: "failed", scheduled: "no_failure_visible", failures: [] });
  for (const failure of ["failed", "failure", "fail"]) {
    assert.deepEqual(await read("degraded", "pass", ["success", failure]),
      { status: "degraded", smoke: "passed", scheduled: "failure_visible", failures: [{ workload: "unknown" }] });
  }
  assert.deepEqual(await read("degraded", "fail", ["failed"]),
    { status: "degraded", smoke: "failed", scheduled: "failure_visible", failures: [{ workload: "unknown" }] });
  await assert.rejects(read("ok", "pass", [], revision));
  await assert.rejects(read("ok", "fail", []));
  await assert.rejects(read("degraded", "pass", []));
  await assert.rejects(read("ok", "pass", Array(11).fill("success")));
  await assert.rejects(healthSignals(origin, previous, async () => new Response("sensitive", { status: 500 })));
});

test("only a unique completed hourly success has a public start receipt", async () => {
  const at = "2026-01-01T03:01:02.003Z";
  const row = { cron_name: "research-orchestrator", last_started_at: at, last_outcome: "success", error: "private" };
  const read = rows => healthSignals(origin, previous, async () => Response.json({
    commit_sha: previous, status: "ok", observability: { cron_runs: rows },
  }));
  const receipt = await read([row]);
  assert.equal(receipt.lastHourlySuccess, at);
  assert.doesNotMatch(JSON.stringify(receipt), /private/);
  for (const rows of [[], [row, row], [{ ...row, last_outcome: "running" }],
    [{ ...row, last_started_at: at + "private" }], [{ ...row, cron_name: "other" }]]) {
    assert.equal((await read(rows)).lastHourlySuccess, undefined);
  }
});

function fixture() {
  const resources = sha => ({
    script_runtime: { compatibility_date: "2026-04-25" },
    bindings: [
      { name: "COMMIT_SHA", type: "plain_text", text: sha },
      { name: "RHIZO_PI_ORIGIN", type: "plain_text", text: origin },
      { name: "LEDGER", type: "d1", id: "ledger" }, { name: "CONFIG", type: "kv_namespace" },
      { name: "AI", type: "ai" }, { name: "AGENT_TRACES", type: "otlp" },
      ...["INTERNAL_TASK_TOKEN", "ADMIN_EMAIL", "CF_ACCESS_TEAM_DOMAIN", "CF_ACCESS_AUD"]
        .map(name => ({ name, type: "secret_text" })),
    ],
  });
  const versions = new Map([[prior, resources(previous)], [candidate, resources(revision)]]);
  const deployment = (id, created_on) => ({ created_on, versions: [{ version_id: id, percentage: 100 }] });
  const history = [deployment(prior)];
  const state = { reports: 0, current: prior, top: prior, uploads: 0, writes: [], probes: [], versions, history, waits: 0 };
  const ops = {
    origin, active: async () => state.current,
    report: async () => { assert.equal(state.current, candidate); state.reports++; }, resources: async id => versions.get(id),
    latest: async () => [{ id: state.top }, { id: prior }],
    history: async () => state.history,
    upload: async () => { state.uploads++; state.top = candidate; return candidate; },
    policy: async () => {}, wait: async () => { state.waits++; }, probe: async deployed => { state.probes.push(deployed); },
    switchTo: async id => {
      state.writes.push(id);
      state.current = id;
      history.unshift(deployment(id, "2026-12-29T18:00:00Z"));
    },
  };
  return { state, ops };
}

test("version inspection verifies the pinned baseline, upgrade and rollback without reporting or staging", async () => {
  assert.equal(previous, "d8900009a56a2dd465f714510c1159c10cc06756");
  assert.equal(prior, "b35e4efb-5811-4f80-8032-a3c56614dbed");
  assert.equal(revision, "da3e907251db76ef5e2596bfaa3542adb41b2573");
  for (const fail of [false, true]) {
    const { state, ops } = fixture();
    ops.probe = async deployed => {
      const sha = deployed ? revision : previous;
      await probe(origin, "fixture", deployed, syntheticHead(sha, deployed && fail ? "manifest" : undefined));
    };
    await rollout("inspect-version", ops);
    const release = rollout("release-operational-evidence", ops);
    if (fail) await assert.rejects(release, /Private route unconfirmed/);
    else await release;
    await rollout("inspect-version", ops);
    assert.equal(state.current, fail ? prior : candidate);
    assert.deepEqual(state.writes, fail ? [candidate, prior] : [candidate]);
    assert.equal(state.uploads, 1);
    assert.equal(state.reports, fail ? 0 : 1);
  }
});

test("inspection never uploads and a verified release cannot be repeated", async () => {
  const { state, ops } = fixture();
  for (const old of ["release-evidence-screens", "release-job-manifest", "release-claim-lookup", "activate-claim-lookup"]) {
    await assert.rejects(rollout(old, ops), /Unknown operation/);
  }
  await rollout("inspect-job-manifest", ops);
  assert.deepEqual(state.writes, []);
  assert.deepEqual(state.probes, [false]);
  assert.equal(state.uploads, 0);
  await rollout("release-operational-evidence", ops);
  assert.equal(state.current, candidate);
  assert.deepEqual(state.probes, [false, false, true, true]);
  await rollout("inspect-job-manifest", ops);
  assert.equal(state.probes.at(-1), true);
  await assert.rejects(rollout("release-operational-evidence", ops), /Baseline changed/);
  assert.deepEqual(state.writes, [candidate]);
  assert.equal(state.reports, 1);
});

test("another upload, active version or concurrent switch prevents staging", async () => {
  for (const fault of ["upload", "live", "concurrent"]) {
    const { state, ops } = fixture();
    if (fault === "upload") state.top = candidate;
    if (fault === "live") state.current = "other";
    if (fault === "concurrent") ops.probe = async () => { state.top = "other"; };
    await assert.rejects(rollout("release-operational-evidence", ops), /Concurrent|ancestry|Baseline/);
    assert.equal(state.uploads, 0);
    assert.deepEqual(state.writes, []);
  }
});

test("a failed or ambiguous upload cannot be retried automatically", async () => {
  const { state, ops } = fixture();
  ops.upload = async () => { state.uploads++; throw Error("upload"); };
  await assert.rejects(rollout("release-operational-evidence", ops), /upload/);
  assert.equal(state.uploads, 1);
  assert.deepEqual(state.writes, []);
});

test("a verified earlier response on either sweep resets both passes without another upload or switch", async () => {
  for (const sequence of [[previous, revision, revision], [revision, previous, revision, revision]]) {
    const { state, ops } = fixture();
    let count = 0;
    ops.probe = async deployed => {
      if (deployed) await probe(origin, "fixture", true, syntheticHead(sequence[count++]));
    };
    await rollout("release-operational-evidence", ops);
    assert.equal(count, sequence.length);
    assert.equal(state.waits, sequence.length - 1);
    assert.equal(state.uploads, 1);
    assert.deepEqual(state.writes, [candidate]);
  }
});

test("propagation is bounded and bad protection, wrong revision or missing markers force immediate rollback", async () => {
  for (const fault of ["lag", "unknown", "open", "marker", "manifest", "cache", "status"]) {
    const { state, ops } = fixture();
    let count = 0;
    ops.probe = async deployed => {
      if (deployed) {
        count++;
        await probe(origin, "fixture", true, syntheticHead(fault === "unknown" ? "other" : previous, fault));
      }
    };
    await assert.rejects(rollout("release-operational-evidence", ops), /converge|denial|unconfirmed/);
    assert.equal(count, fault === "lag" ? 12 : 1);
    assert.equal(state.waits, fault === "lag" ? 11 : 0);
    assert.deepEqual(state.writes, [candidate, prior]);
    await rollout("inspect-job-manifest", ops);
    await assert.rejects(rollout("release-operational-evidence", ops), /ancestry/);
    assert.equal(state.uploads, 1);
    state.history[1].versions[0].percentage = 50;
    await assert.rejects(rollout("inspect-job-manifest", ops), /history|active version/);
    assert.deepEqual(state.writes, [candidate, prior]);
  }
});

function syntheticHead(sha, fault) {
  return async (url, { headers }) => {
    const manifest = headers["X-Rhizo-Job-Manifest"] === "1";
    if (!headers["X-Internal-Token"]) return new Response(null, { status: fault === "open" && manifest ? 200 : 403 });
    return new Response(null, { status: fault === "status" ? 403 : 204, headers: {
      "Cache-Control": fault === "cache" ? "no-store-other" : "private, no-store",
      "X-Rhizo-Revision": sha,
      [url.endsWith("weekly") ? "X-Rhizo-Weekly" : "X-Rhizo-Job-Status"]: fault === "marker" ? "0" : "1",
      ...(manifest && fault !== "manifest" ? { "X-Rhizo-Job-Manifest": "1" } : {}),
    } });
  };
}

test("scope drift, changed ancestry or an unreviewed upload never reach traffic", async () => {
  for (const name of ["RHIZO_AGENDA_EVIDENCE_SHA256", "RHIZO_EVAL_CAPTURE", "DEV_MODE"]) {
    const { ops, state } = fixture();
    state.versions.get(prior).bindings.push({ name, type: "plain_text", text: "1" });
    await assert.rejects(rollout("release-operational-evidence", ops), /boundary/);
    assert.deepEqual(state.writes, []);
  }
  for (const fault of ["binding", "ancestry", "concurrent", "policy"]) {
    const { ops, state } = fixture();
    if (fault === "binding") state.versions.get(candidate).bindings.find(b => b.name === "LEDGER").id = "other";
    if (fault === "policy") ops.policy = async () => { throw Error("policy"); };
    if (fault === "ancestry") ops.latest = async () => [{ id: state.top }, { id: "other" }];
    if (fault === "concurrent") ops.upload = async () => { state.current = "other"; return state.top = candidate; };
    await assert.rejects(rollout("release-operational-evidence", ops));
    assert.deepEqual(state.writes, []);
  }
});

test("rollback on lost protection only when the candidate still owns traffic", async () => {
  for (const concurrent of [false, true]) {
    const { state, ops } = fixture();
    ops.probe = async deployed => {
      if (deployed) {
        if (concurrent) state.current = "other";
        throw Error("Expected anonymous denial");
      }
    };
    await assert.rejects(rollout("release-operational-evidence", ops), /anonymous/);
    assert.deepEqual(state.writes, concurrent ? [candidate] : [candidate, prior]);
  }
});

test("private HEAD requires the opt-in manifest marker and exact revision on both versions", async () => {
  const weekly = origin + "/admin/evals/weekly";
  const status = origin + "/admin/research/job-status";
  const calls = [];
  const responder = (sha, fault) => async (url, { method, headers, redirect }) => {
    const auth = headers["X-Internal-Token"] === "fixture";
    const manifest = headers["X-Rhizo-Job-Manifest"] === "1";
    calls.push([url, method, redirect, auth, manifest]);
    if (!auth) return new Response(null, { status: manifest && fault === "open" ? 200 : 403 });
    if (url === status && fault === "redirect") return new Response(null, { status: 302 });
    return new Response(null, { status: 204, headers: {
      "X-Rhizo-Revision": manifest && fault === "stale" ? previous : sha,
      ...((manifest && fault !== "missing") || fault === "extra" ? { "X-Rhizo-Job-Manifest": "1" } : {}),
      [url === weekly || fault === "wrong" ? "X-Rhizo-Weekly" : "X-Rhizo-Job-Status"]: "1",
      "Cache-Control": "private, no-store",
    } });
  };
  const expected = [weekly, status, status].flatMap((url, i) => [false, true].map(auth => [url, "HEAD", "manual", auth, i === 2]));
  await probe(origin, "fixture", false, responder(previous));
  assert.deepEqual(calls, expected);
  calls.length = 0;
  await probe(origin, "fixture", true, responder(revision));
  assert.deepEqual(calls, expected);
  for (const fault of ["open", "wrong", "stale", "redirect", "missing", "extra"])
    await assert.rejects(probe(origin, "fixture", true, responder(revision, fault)), /denial|unconfirmed/);
  await assert.rejects(probe(origin, "fixture", false, responder(revision)), /unconfirmed/);
  await assert.rejects(probe(origin, "fixture", false, responder(previous, "missing")), /unconfirmed/);
  await assert.rejects(probe(origin, "fixture", false, responder(previous, "extra")), /unconfirmed/);
});

test("evaluator failures and unknown links degrade health without copying private details", async () => {
  const read = (status, evaluator) => healthSignals(origin, revision, async () => Response.json({
    status, commit_sha: revision, observability: {
      cron_runs: [], last_smoketest: { overall_outcome: "pass" },
      evaluator: { name: "evaluator-progress", notes: "private", error: "sensitive", ...evaluator },
    },
  }));
  for (const outcome of ["unknown", "fail"]) {
    const data = await read("degraded", { outcome });
    assert.equal(data.evaluator, outcome);
    assert.doesNotMatch(JSON.stringify(data), /private|sensitive/);
    await assert.rejects(read("ok", { outcome }));
  }
  assert.equal((await read("degraded", { outcome: "fail", notes: "completed" })).evaluator, "fail");
  assert.equal((await read("ok", { outcome: "pass", notes: "abstained" })).evaluator, "abstained");
  assert.equal((await read("ok", { outcome: "pending" })).evaluator, "pending");
  await assert.rejects(read("ok", { outcome: "unexpected" }));
  await assert.rejects(healthSignals(origin, revision, async () => Response.json({
    status: "ok", commit_sha: revision, observability: { cron_runs: [] },
  })));
});

test("only a confirmed switch publishes a single report and a lost reply cannot roll it back", async () => {
  const { state, ops } = fixture();
  ops.report = async () => {
    assert.deepEqual(state.probes, [false, true, true]);
    state.reports++;
    throw new Error("lost reply");
  };
  await assert.rejects(rollout("release-operational-evidence", ops), /lost reply/);
  assert.equal(state.current, candidate);
  await rollout("inspect-job-manifest", ops);
  await assert.rejects(rollout("release-operational-evidence", ops), /Baseline changed/);
  assert.equal(state.reports, 1);
  assert.deepEqual(state.writes, [candidate]);
  const broken = fixture();
  broken.ops.probe = async deployed => { if (deployed) throw new Error("denied"); };
  await assert.rejects(rollout("release-operational-evidence", broken.ops), /denied/);
  assert.equal(broken.state.reports, 0);
  assert.equal(broken.state.current, prior);
});

test("release log uses the deployed revision and an independent credential-free read", async () => {
  const env = {
    GITHUB_REPOSITORY: "alexwelcing/lupine-rhizo", GITHUB_SERVER_URL: "https://github.com",
    GITHUB_REF_NAME: "main", GITHUB_RUN_ID: "123", GITHUB_WORKFLOW: "Release reviewed Glim versions",
    GITHUB_SHA: "control", INTERNAL_TASK_TOKEN: "fixture", WORKER_URL: "https://wrong.example",
  };
  let writes = 0;
  let entry;
  const completedAt = "2026-12-29T12:00:00.000Z";
  const request = async (url, options) => {
    const u = new URL(url);
    assert.equal(u.origin, origin);
    assert.equal(options.redirect, "error");
    if (options.method === "POST") {
      assert.equal(u.pathname, "/ops/report");
      assert.equal(options.headers["X-Internal-Token"], "fixture");
      entry = { ...JSON.parse(options.body), completed_at: completedAt, logs: "private" };
      assert.equal(entry.commit_sha, revision);
      assert.equal(entry.run_id, "123");
      assert.equal(entry.service, "glim-think");
      assert.equal(entry.status, "success");
      writes++;
      return Response.json({ reported: true });
    }
    assert.equal(options.method, "GET");
    assert.equal(u.pathname, "/ops/deployments");
    assert.equal(u.searchParams.get("limit"), "1");
    assert.equal(u.searchParams.get("service"), "glim-think");
    assert.equal(options.credentials, "omit");
    assert.equal(options.headers, undefined);
    return Response.json({ deployments: [entry] });
  };
  const receipt = { run: "123", completedAt, revision };
  assert.deepEqual(await deploymentReceipt(origin, env, true, request), receipt);
  const inspection = { ...env, GITHUB_RUN_ID: "456" };
  assert.deepEqual(await deploymentReceipt(origin, inspection, false, request), receipt);
  const good = entry;
  for (const bad of [{ commit_sha: "control" }, { service: "other" }, { status: "failed" },
    { run_id: "888" }, { completed_at: "private" }, { workflow: "untrusted" }]) {
    entry = { ...good, ...bad };
    await assert.rejects(deploymentReceipt(origin, inspection, false, request), /unconfirmed/);
  }
  assert.equal(writes, 1);
});
