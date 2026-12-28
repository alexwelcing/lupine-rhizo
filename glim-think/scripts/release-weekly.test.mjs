import assert from "node:assert/strict";
import test from "node:test";
import { previous, prior, probe, revision, rollout } from "./release-weekly.mjs";

const origin = "https://fixture.example";
const candidate = "00000000-0000-0000-0000-000000000001";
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
  const state = { current: prior, top: prior, writes: [], probes: [], versions };
  const ops = {
    origin, active: async () => state.current, resources: async id => versions.get(id),
    latest: async () => [{ id: state.top }, { id: prior }],
    policy: async () => {}, wait: async () => {}, probe: async deployed => { state.probes.push(deployed); },
    upload: async () => { state.writes.push("stage"); state.top = candidate; return candidate; },
    switchTo: async id => { state.writes.push(id); state.current = id; },
  };
  return { state, ops };
}

test("inspection is read-only on both pins, release will only advance once", async () => {
  const { state, ops } = fixture();
  await rollout("inspect-weekly", ops);
  assert.deepEqual(state.writes, []);
  assert.deepEqual(state.probes, [false]);
  await rollout("release-weekly", ops);
  assert.equal(state.current, candidate);
  await rollout("inspect-weekly", ops);
  assert.equal(state.probes.at(-1), true);
  await assert.rejects(rollout("release-weekly", ops), /Baseline changed/);
  assert.deepEqual(state.writes, ["stage", candidate]);
});

test("scope drift, changed ancestry or an unreviewed upload never reach traffic", async () => {
  for (const name of ["RHIZO_AGENDA_EVIDENCE_SHA256", "RHIZO_EVAL_CAPTURE", "DEV_MODE"]) {
    const { ops, state } = fixture();
    state.versions.get(prior).bindings.push({ name, type: "plain_text", text: "1" });
    await assert.rejects(rollout("release-weekly", ops), /boundary/);
    assert.deepEqual(state.writes, []);
  }
  for (const fault of ["binding", "ancestry", "concurrent", "policy"]) {
    const { ops, state } = fixture();
    if (fault === "binding") state.versions.get(candidate).bindings.find(b => b.name === "LEDGER").id = "other";
    if (fault === "policy") ops.policy = async () => { throw Error("policy"); };
    if (fault === "ancestry") ops.latest = async () => [{ id: state.top }, { id: "other" }];
    if (fault === "concurrent") ops.upload = async () => {
      state.current = "other"; state.top = candidate; state.writes.push("stage"); return candidate;
    };
    await assert.rejects(rollout("release-weekly", ops));
    assert.deepEqual(state.writes, fault === "policy" ? [] : ["stage"]);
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
    await assert.rejects(rollout("release-weekly", ops), /anonymous/);
    assert.deepEqual(state.writes, concurrent ? ["stage", candidate] : ["stage", candidate, prior]);
  }
});

test("weekly probes only use HEAD, reject redirects, stale revisions and an anonymous success", async () => {
  const calls = [];
  const send = async (url, { method, headers, redirect }) => {
    calls.push([url, method, redirect, !!headers["X-Internal-Token"]]);
    return headers["X-Internal-Token"] ? new Response(null, { status: 204, headers: {
      "X-Rhizo-Revision": revision, "X-Rhizo-Weekly": "1", "Cache-Control": "private, no-store",
    } }) : new Response(null, { status: 403 });
  };
  await probe(origin, "fixture", true, send);
  assert.deepEqual(calls, [false, true].map(auth => [origin + "/admin/evals/weekly", "HEAD", "manual", auth]));
  for (const status of [302, 200]) await assert.rejects(probe(origin, "fixture", true,
    async () => new Response(null, { status })), /denial/);
  await assert.rejects(probe(origin, "fixture", true, async (_, { headers }) => headers["X-Internal-Token"]
    ? new Response(null, { status: 204, headers: { "X-Rhizo-Revision": previous, "X-Rhizo-Weekly": "1",
      "Cache-Control": "no-store" } }) : new Response(null, { status: 403 })), /unconfirmed/);
});
