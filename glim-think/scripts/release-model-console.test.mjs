import test from "node:test";
import assert from "node:assert/strict";
import { soleVersion, unchanged, activate } from "./release-model-console.mjs";

const before = "12345678-1234-1234-1234-123456789abc";
const after = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee";
function resources(text, id = "fixture") {
  return { script_runtime: { compatibility_date: "2026-04-25" }, bindings: [
    {name: "CONFIG", type: "kv_namespace", namespace_id: id},
    {name: "LEDGER", type: "d1"}, {name: "INTERNAL_TASK_TOKEN", type: "secret_text"},
    {name: "COMMIT_SHA", type: "plain_text", text},
  ] };
}

test("a staging upload may change only the revision, never a resource binding", () => {
  assert.equal(soleVersion({ versions: [{version_id:before,percentage:100}] }), before);
  assert.throws(() => soleVersion({ versions: [{version_id:before,percentage:95}] }));
  unchanged(resources("previous"), resources("next"), "previous", "next");
  assert.throws(() => unchanged(resources("previous"), resources("next","drift"), "previous", "next"), /drift/);
  assert.throws(() => unchanged(resources("other"), resources("next"), "previous", "next"), /revision/);
});

test("never replace a release already in progress", async () => {
  await assert.rejects(activate({ active: async () => "other" }, before, after), /Concurrent/);
});

test("roll back only the exact version we switched", async () => {
  for (const concurrent of [true, false]) {
    let live = before;
    const changes = [];
    await assert.rejects(activate({
      active: async () => live,
      switchTo: async id => { live = id; changes.push(id); },
      verify: async () => {
        if (concurrent) live = "other";
        throw new Error("canary failed");
      },
    }, before, after), /canary failed/);
    assert.deepEqual(changes, concurrent ? [after] : [after, before]);
  }
});
