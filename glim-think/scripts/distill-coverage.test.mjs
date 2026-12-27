import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { readFileSync } from "node:fs";
import { plan, benchmark, insertSql, elements } from "./distill-coverage.mjs";
import { recover } from "./recover-research.mjs";

test("reviewed OpenKIM measurements replay atomically without replacing any cell", () => {
  const db = new DatabaseSync(":memory:");
  db.exec(readFileSync(new URL("../schema.sql", import.meta.url), "utf8"));
  const { insert, summary } = plan([]);
  assert.equal(benchmark().length, 245);
  assert.equal(summary.reduce((n, s) => n + s.rejected, 0), 6);
  assert.equal(summary.reduce((n, s) => n + s.repeated, 0), 60);
  assert.equal(insert.length, 179);
  const sql = insertSql(insert);
  db.exec(sql);
  const read = () => db.prepare("SELECT * FROM records ORDER BY rowid").all();
  const stored = read();
  assert.equal(stored.length, 3 * insert.length);
  assert.equal(plan(stored).insert.length, 0);
  db.exec(sql);
  assert.deepEqual(read(), stored);
  assert.equal(new Set(stored.map(r => r.record_id)).size, stored.length);
  for (const row of stored) {
    const metadata = JSON.parse(row.provenance);
    assert.equal(metadata.kim_model, row.potential_id);
    assert.match(metadata.sha256, /^[a-f0-9]{64}$/);
    assert.equal(row.unit, "GPa");
  }
  db.exec("DELETE FROM records WHERE property='C44'");
  db.exec(sql);
  assert.equal(read().length, 2 * insert.length);
  db.close();
});

test("a partial known identity, legacy NIST alias or repeated tensor blocks the whole group", () => {
  const [first] = benchmark();
  const [row] = first;
  for (const prior of [
    [row], [{ ...row, potential_id: "other", predicted: 1, potential_label: JSON.parse(row.provenance).nist_id, provenance: "legacy" }],
    first.map(cell => ({ ...cell, potential_id: "other", potential_label: "other", provenance: null })),
  ]) assert.equal(plan(prior, [first]).insert.length, 0);
});

const env = { INTERNAL_TASK_TOKEN: "fixture", WORKER_URL: "https://worker.example", GITHUB_SHA: "reviewed" };
const immediate = async () => {};
test("live coverage checks require the deployed revision and completed jobs for every element", async () => {
  let polls = 0;
  const api = async (url, opts) => {
    assert.equal(opts.redirect, "error");
    assert.equal(!!opts.headers["X-Internal-Token"], opts.method === "POST");
    if (url.includes("/health")) return Response.json({ commit_sha: "reviewed" });
    if (url.includes("/admin/")) return Response.json({ job_id: new URL(url).searchParams.get("task") });
    polls++;
    return Response.json({ jobs: elements.map(job_id => ({ job_id, outcome: "success", finished_at: polls > 1 ? "now" : null })) });
  };
  await assert.rejects(recover("restore-coverage", { ...env, GITHUB_SHA: "other" }, api, immediate), /revision/);
  await recover("restore-coverage", env, api, immediate);
  assert.equal(polls, 2);
  await assert.rejects(recover("recover-seed", env, api, immediate), /timeout/);
  await assert.rejects(recover("recover-daily", env, api, immediate), /daily run/);
});
