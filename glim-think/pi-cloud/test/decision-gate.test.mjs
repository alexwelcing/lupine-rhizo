import assert from "node:assert/strict";
import { test } from "node:test";
import { observe, prerequisites } from "../src/decisionGate.ts";

const id = n => n.toString(16).padStart(64, "0");
const node = (n, parent) => ({ work: id(n), version: 3, state: "reviewed",
  source: { kind: "activity" }, outcome: { kind: "agent_review" },
  dependsOn: parent == null ? undefined : id(parent) });

test("decision gate bounds a long path independently of fan-out and ignores historical revisits", async () => {
  const graph = new Map();
  for (let i = 0; i < 12; i++) graph.set(id(i), node(i, i ? i - 1 : null));
  for (let i = 12; i < 1012; i++) graph.set(id(i), { ...node(i, 0), dispute: { finishVersion: 2, count: 1 } });
  let reads = 0, heads = 0;
  const walk = root => prerequisites(root, key => { reads++; return graph.get(key); });
  const root = { ...node(11, 10), revisits: { work: id(12), version: 3 } };
  const path = walk(root);
  assert.equal(path.rows.length, 12);
  assert.equal(reads, 11);
  const verify = await observe(path, async () => { heads++; return true; }, true);
  assert.equal(verify(walk(root)), undefined);
  assert.equal(reads, 22);
  assert.equal(heads, 24);
  reads = 0;
  const long = walk(node(1300, 11));
  assert.equal(reads, 11);
  assert.deepEqual(long.issue, { status: "unknown", reason: "limit", affected: id(0) });
  await observe(long, async () => { heads++; return true; }, true);
  assert.equal(heads, 24);
  graph.set(id(0), { ...node(0), version: 4, dispute: { finishVersion: 3, count: 1 } });
  assert.deepEqual(verify(walk(root)), { status: "blocked", reason: "disputed", affected: id(0) });
  assert.equal(walk(node(2000)).issue, undefined);
});

test("cycles, missing or invalid state and incomplete reviews cannot authorize a decision", () => {
  const root = node(1, 2);
  for (const [row, reason] of [[node(2, 1), "cycle"], [node(2, 2), "cycle"], [undefined, "missing"],
    [node(3), "invalid"], [{ ...node(2), outcome: undefined }, "invalid"],
    [{ ...node(2), state: "claimed" }, "pending"]]) {
    const result = prerequisites(root, () => row);
    assert.equal(result.issue.reason, reason);
    assert.equal(result.issue.status, reason === "pending" ? "blocked" : "unknown");
  }
});

test("local edge and version changes invalidate a clear assessment and slow reads expire", async t => {
  t.mock.timers.enable({ apis: ["Date"], now: 10 });
  const walk = row => prerequisites(node(1, 2), work => work === id(2) ? row : node(3));
  const path = walk(node(2));
  const confirm = await observe(path, async () => true, true);
  assert.equal(confirm(walk({ ...node(2), version: 4 })).reason, "changed");
  assert.equal(confirm(walk(node(2, 3))).reason, "changed");
  const outage = await observe(path, async () => { throw Error("unavailable"); }, true);
  assert.equal(outage(path).reason, "unavailable");
  t.mock.timers.tick(15_000);
  assert.equal(confirm(path).reason, "timeout");
});
