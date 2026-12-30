import { createHash, randomUUID } from "node:crypto";
import { test } from "node:test";
import assert from "node:assert/strict";
import { worker } from "../account.mjs";
import { callers, evidence, pins } from "../pilot/plan.mjs";
import { grants, patch, publish, close } from "../pilot/versions.mjs";
import { handoff, receipt } from "../pilot/instances.mjs";
import { confirmResume, exercise } from "../pilot/once.mjs";
import { phases } from "../tools/pilotSpec.ts";

function fixture(extra, name) {
  const state = { versions: [], versionsById: new Map(), changes: [] };
  function create(bindings) {
    const id = randomUUID();
    state.versions.unshift({ id });
    state.versionsById.set(id, { id, resources: { script_runtime: { date: "fixture" }, bindings } });
    return id;
  }
  state.live = create([{ type: "secret_text", name: "OTHER" }]);
  const base = state.versionsById.get(state.live);
  const api = async (path, { method = "GET", body }) => {
    const script = "/workers/scripts/" + name;
    if (method === "GET") {
      if (path === script + "/versions") return { items: state.versions };
      if (path === script + "/deployments") return { deployments: [{ versions: [{ version_id: state.live, percentage: 100 }] }] };
      if (path.startsWith(script + "/versions/")) return state.versionsById.get(path.split("/").pop());
    }
    if (method === "PATCH" && path === "/workers/workers/" + name + "/versions/latest") {
      const items = new Map(state.versionsById.get(state.versions[0].id).resources.bindings.map(b => [b.name, b]));
      for (const [key, value] of Object.entries(body.env)) {
        if (value === null) items.delete(key);
        else items.set(key, value.type === "secret_text" ? { name: key, type: value.type } : { ...value, name: key });
      }
      if (state.drift) items.delete("OTHER");
      return { id: create([...items.values()]) };
    }
    if (method === "POST" && path === script + "/deployments") {
      assert.equal(body.versions.length, 1);
      assert.equal(body.versions[0].percentage, 100);
      state.live = body.versions[0].version_id;
      state.changes.push(state.live);
      if (state.lost) { state.lost = false; throw Error("ack lost"); }
      return {};
    }
    throw Error("Unexpected operation");
  };
  return { state, target: { name, base, api, extra } };
}

test("two distinct callers, one team and an independent read-only pair of pins", () => {
  const [scout, critic, receiver, pi] = grants();
  const privateValues = [scout.REVIEW_GRANT.text, critic.REVIEW_GRANT.text, pi.AGENDA_EVIDENCE_GRANT.text];
  assert.equal(new Set(privateValues).size, 3);
  const [a, b, read] = privateValues.map(v => createHash("sha256").update(v).digest("hex"));
  assert.deepEqual(JSON.parse(pi.AGENT_NOTEBOOK.text), { team: "public-pilot-v1",
    agents: [{ agent: "scout", sha256: a }, { agent: "critic", sha256: b }] });
  assert.equal(receiver.RHIZO_AGENDA_EVIDENCE_SHA256.text, read);
  assert.deepEqual(JSON.parse(receiver.RHIZO_AGENDA_EVIDENCE_POLICY.text), pins);
  assert.deepEqual(pi.AGENDA_EVIDENCE, { type: "service", service: "glim-think-v1",
    entrypoint: "AgendaEvidence", props: { scope: "agenda-review-v1" } });
});

test("lost deployment acknowledgements are reconciled with fresh closed versions", async t => {
  t.mock.method(console, "log", () => {});
  const names = [...callers.map(c => c.name), evidence.service, worker];
  for (const [i, extra] of grants().entries()) {
    const { target, state } = fixture(extra, names[i]);
    target.candidate = await patch(target);
    assert.equal(state.live, target.base.id);
    state.lost = true;
    await assert.rejects(publish(target), /ack lost/);
    await close(target);
    await close(target);
    assert.deepEqual(state.changes, [target.candidate, target.closed]);
    assert.deepEqual(state.versionsById.get(state.live).resources, target.base.resources);
  }
});

test("fixed private receipt requires a successful API invocation, exact counts and no other output", async t => {
  t.mock.method(console, "log", () => {});
  const [phase] = phases, [role, instance, calls] = phase;
  const output = { role, instance, calls, passed: true };
  const detail = { status: "complete", success: true, trigger: { source: "api" },
    steps: [{ type: "step", name: "verified review", output, success: true, attempts: [{ success: true }] }] };
  let starts = 0;
  async function api(path, options) {
    const base = "/workflows/rhizo-review-scout-once/instances";
    if (path === "/workflows/rhizo-review-critic-once/instances") return [];
    if (path === base && !options.method) return [{ id: instance, status: "complete" }];
    if (options.method === "POST") {
      starts++;
      assert.equal(path, base);
      assert.deepEqual(options.body, { instance_id: instance, params: {} });
      return { id: instance };
    }
    assert.equal(path, base + "/" + instance);
    return detail;
  }
  await receipt(api, phase, true);
  detail.steps[0].name = "verified review-1";
  await handoff(api);
  const targets = ["27f17364-909b-4dab-9070-d5c7ed923056", "d4bd6c8f-aa15-4cdc-9d75-1b08fffaff1a",
    "d26570ea-cd16-4b00-a3ec-8848ea02bd50", "5ead0626-3ca7-4e53-84d6-242a650ab607"].map(id => ({ base: { id } }));
  await confirmResume(targets, api);
  await assert.rejects(confirmResume(targets.toReversed(), api), /Unexpected active versions/);
  await assert.rejects(confirmResume(targets, async (path, opts) => path.includes("critic") ? [{}] : api(path, opts)), /Already/);
  await assert.rejects(confirmResume(targets, async (path, opts) =>
    path.endsWith("/instances") ? [{ id: "other", status: "complete" }] : api(path, opts)), /Unexpected instance/);
  await assert.rejects(handoff(async (path, opts) => path.includes("critic") ? [{}] : api(path, opts)), /Already/);
  detail.steps[0].name = "verified review-2";
  await assert.rejects(handoff(api), /Receipt mismatch/);
  detail.steps[0].name = "verified review-1";
  detail.steps[0].output = JSON.stringify(output);
  await receipt(api, phase);
  detail.steps[0].output = output;
  detail.steps[0].attempts.push({ success: true });
  await assert.rejects(receipt(api, phase), /Receipt mismatch/);
  detail.steps[0].attempts.pop();
  output.secret = "fixture";
  await assert.rejects(receipt(api, phase), /Receipt mismatch/);
  await assert.rejects(receipt(api, ["critic", instance, 99], true), /Invalid/);
  assert.equal(starts, 1);
});

test("briefly stale deployment reads do not cause a second deployment", async t => {
  t.mock.method(console, "log", () => {});
  const { state, target } = fixture(grants()[1], callers[1].name);
  target.candidate = await patch(target);
  const api = target.api;
  let stale = true;
  target.api = async (path, opts) => {
    if (state.changes.length && stale && path.endsWith("/deployments")) {
      stale = false;
      return { deployments: [{ versions: [{ version_id: target.base.id, percentage: 100 }] }] };
    }
    return api(path, opts);
  };
  await publish(target);
  assert.deepEqual(state.changes, [target.candidate]);
});

test("early failure, denial failure and success all close grants in reverse order", async t => {
  t.mock.method(console, "log", () => {});
  for (const fail of [1, 4, 6, 7, 0]) {
    const entries = [...callers.map(c => c.name), evidence.service, worker].map(name => fixture({}, name));
    const issued = [], verified = [];
    const run = exercise(entries.map(e => e.target), async enabled => verified.push(enabled),
      async phase => {
        issued.push(phase);
        const live = entries.map(e => e.state.live === e.target.candidate);
        assert.deepEqual(live, [true, true, issued.length <= 5, issued.length <= 5]);
        if (issued.length === fail) throw Error("stop");
      }, () => {}, async () => {});
    if (fail) await assert.rejects(run, /stop/);
    else await run;
    assert.deepEqual(verified, fail ? [true] : [true, false]);
    assert.deepEqual(issued, phases.slice(1, 1 + (fail || 7)));
    if (!fail) assert.equal(issued.reduce((n, [, , calls]) => n + calls, 0), 22);
    for (const { state, target } of entries) {
      assert.deepEqual(state.changes, [target.candidate, target.closed]);
      assert.deepEqual(state.versionsById.get(state.live).resources, target.base.resources);
    }
  }
});

test("unexpected bindings, concurrent uploads and third-party deployments fence writes", async () => {
  const { state, target } = fixture(grants()[3], worker);
  state.drift = true;
  await assert.rejects(patch(target), /bindings changed/);
  assert.deepEqual(state.changes, []);
  await assert.rejects(patch(target), /Concurrent upload/);
  const second = fixture(grants()[0], callers[0].name);
  second.target.candidate = await patch(second.target);
  second.state.live = randomUUID();
  second.state.versionsById.set(second.state.live, { id: second.state.live, resources: second.target.base.resources });
  await assert.rejects(publish(second.target), /fence/);
  await assert.rejects(close(second.target), /Unexpected version/);
  assert.deepEqual(second.state.changes, []);
});
