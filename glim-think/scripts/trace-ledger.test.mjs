import { DatabaseSync } from "node:sqlite";
import { test } from "node:test";
import assert from "node:assert/strict";
import { project, query } from "./trace-ledger.mjs";

test("cf lookup reads a bounded projection of existing D1 rows and keeps IDs out of CI", () => {
  const db = new DatabaseSync(":memory:");
  try {
    db.exec("CREATE TABLE evaluations(id INTEGER PRIMARY KEY, trace_id, agent_class, action_taken, created_at, explanation)");
    const id = "a".repeat(32);
    const insert = db.prepare("INSERT INTO evaluations VALUES(NULL,?,?,?,datetime('now'),'private')");
    insert.run(id, "Causal", "accepted");
    for (let i = 0; i < 52; i++) insert.run("b".repeat(32), "private", "failed");
    const read = id => db.prepare(query(id)).all();
    assert.deepEqual(project(read(), true), { source: "d1", recentEvaluations: 50, linkedIds: 1, failedActions: 50 });
    assert.equal(project(read(id), false)[0].agent, "Causal");
    assert.doesNotMatch(JSON.stringify(project(read(), false)), /private/);
    assert.deepEqual(project([], false), []);
    assert.throws(() => query(id + "' OR 1=1"));
  } finally {
    db.close();
  }
});
