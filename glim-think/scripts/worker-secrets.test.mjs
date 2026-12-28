import test from "node:test";
import assert from "node:assert/strict";
import { prune, summary } from "./worker-secrets.mjs";

const secret = name => ({ name, type: "secret_text" });
function simulate() {
  const resources = { script_runtime: { compatibility_date: "2026-04-25" }, bindings: [
    { name: "CONFIG", type: "kv_namespace" }, { name: "LEDGER", type: "d1" },
    { name: "COMMIT_SHA", type: "plain_text", text: "revision" },
    { name: "HF_MODEL", type: "plain_text", text: "untouched" },
    ...["INTERNAL_TASK_TOKEN", "OPENAI_API_KEY", "PHOENIX_PROJECT_NAME", "UNKNOWN",
      "MINIMAX_API_KEY", "PHOENIX_SYNC_TOKEN"].map(secret),
  ] };
  const versions = [{ id: "live", resources }];
  let live = "live";
  const switches = [];
  const ops = {
    active: () => live,
    resources: id => versions.find(v => v.id === id).resources,
    latest: () => versions,
    stage(name, tag) {
      const parent = versions[0].resources;
      versions.unshift({ id: "candidate-" + versions.length, annotations: { "workers/tag": tag },
        resources: { ...parent, bindings: parent.bindings.filter(b => b.name !== name) } });
    },
    switchTo(id) { live = id; switches.push(id); },
    verify() {},
  };
  return { ops, versions, switches, resources };
}

test("only reviewed secret_text names appear, with one activation and idempotent reruns", async () => {
  const { ops, resources, switches } = simulate();
  assert.deepEqual(summary(resources), { count: 6, openai: true, retired: ["MINIMAX_API_KEY", "PHOENIX_SYNC_TOKEN"] });
  assert.deepEqual(await prune(ops, "revision"), { count: 4, openai: true, retired: [] });
  await prune(ops, "revision");
  assert.deepEqual(switches, ["candidate-2"]);
});

test("reject an inactive upload, a concurrent change, a missing OpenAI key or a changed binding", async () => {
  for (const kind of ["inactive", "concurrent", "missing", "drift", "revision"]) {
    const { ops, resources, versions, switches } = simulate();
    if (kind === "missing") resources.bindings = resources.bindings.filter(b => b.name !== "OPENAI_API_KEY");
    if (kind === "inactive") versions.unshift({ id: "other" });
    const stage = ops.stage;
    ops.stage = (key, tag) => {
      stage(key, tag);
      if (kind === "concurrent") versions.splice(1, 0, { id: "other" });
      if (kind === "drift") versions[0].resources.bindings.push(secret("UNEXPECTED"));
    };
    await assert.rejects(prune(ops, kind === "revision" ? "other" : "revision"),
      /Concurrent release|Unverified staged|Missing encrypted|drift|revision/);
    assert.deepEqual(switches, []);
  }
});

test("a failed post-deployment health check restores the prior version", async () => {
  const { ops, switches } = simulate();
  ops.verify = () => { if (switches.length) throw new Error("unhealthy"); };
  await assert.rejects(prune(ops, "revision"), /unhealthy/);
  assert.deepEqual(switches, ["candidate-2", "live"]);
});
