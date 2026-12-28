import test from "node:test";
import assert from "node:assert/strict";
import { createHash, randomUUID } from "node:crypto";
import { readFileSync } from "node:fs";
import { client, worker } from "../account.mjs";
import { callers, checkPins, current, disabled, evidence, piRevision, pins, vacant, workspaceRevision } from "../pilot/plan.mjs";

test("pilot checks both pinned archived records with one bounded metadata SELECT", async () => {
  const rows = JSON.parse(readFileSync(new URL("fixtures/common-error.json", import.meta.url)))
    .map(row => ({ id: row.id, supersedes_id: row.supersedes,
      payload_sha256: createHash("sha256").update(JSON.stringify(row)).digest("hex") }));
  const id = randomUUID();
  const probe = results => checkPins(async (path, { method, body }) => {
    assert.equal(path, "/d1/database/" + id + "/query");
    assert.equal(method, "POST");
    assert.deepEqual(body.params, ["common-error-20261006"]);
    assert.match(body.sql.replace(/\s+/g, " "),
      /^SELECT id, supersedes_id, payload_sha256 FROM public_research_activity WHERE activity_id = \? ORDER BY reviewed_at, id LIMIT 3$/);
    return [{ success: true, meta: { changes: 0 }, results }];
  }, { bindings: [{ name: "LEDGER", type: "d1", id }] });
  await probe(rows);
  for (const bad of [rows.slice(1), [...rows, rows[1]], [rows[0], { ...rows[1], supersedes_id: null }],
    [rows[0], { ...rows[1], payload_sha256: pins.versions[0].sha256 }]])
    await assert.rejects(probe(bad), /Archive/);
});

test("only the reviewed, disabled predecessors at full traffic qualify", async () => {
  const pi = { bindings: [{ name: "PILOT_REVISION", text: piRevision }, { name: "PILOT_MODE", text: "full" },
    ...["AI","PI","ROAM"].map(name => ({ name }))], script_runtime: {} };
  const glim = { bindings: [{ name: "COMMIT_SHA", type: "plain_text", text: workspaceRevision }] };
  assert.ok(disabled(pi, worker) && disabled(glim, evidence.service));
  const id = randomUUID();
  const probe = percentage => current(async path => path.endsWith("/deployments") ?
    { deployments: [{ versions: [{ version_id: id, percentage }] }] } : { id, resources: pi }, worker);
  assert.equal((await probe(100)).id, id);
  await assert.rejects(probe(90));
  pi.bindings.push(evidence);
  glim.bindings.push({ name: "RHIZO_AGENDA_EVIDENCE_POLICY", text: '{"kind":"indexed"}' });
  assert.ok(!disabled(pi, worker) && !disabled(glim, evidence.service));
});

test("exact private names, no writes, no replacement or permission fallback", async t => {
  const paths = [];
  let status = 404;
  t.mock.method(globalThis, "fetch", async (url, options) => {
    assert.equal(options.method, "GET");
    const path = url.split("/accounts/" + "0".repeat(32))[1];
    paths.push(path);
    const code = path.startsWith("/workflows/") ? 10200 : 10007;
    return Response.json(status === 200 ? { success: true, result: {} } : { errors: [{ code }] }, { status });
  });
  const api = client("0".repeat(32), "fixture");
  for (const caller of callers) await vacant(api, caller);
  assert.deepEqual(paths, ["scout", "critic"].flatMap(role =>
    ["/workers/scripts/rhizo-review-" + role + "/settings", "/workflows/rhizo-review-" + role + "-once"]));
  status = 403;
  await assert.rejects(vacant(api, callers[0]), /unavailable/);
  status = 200;
  await assert.rejects(vacant(api, callers[1]), /occupied/);
});
