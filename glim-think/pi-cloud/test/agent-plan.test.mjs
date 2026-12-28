import test from "node:test";
import assert from "node:assert/strict";
import { createHash, randomUUID } from "node:crypto";
import { readFileSync } from "node:fs";
import { client, worker } from "../account.mjs";
import { checkService, closedRoutes, moduleFor, privateTrigger, verifyCaller, verifyModule } from "../pilot/prepare.mjs";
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
  t.mock.method(console, "log", () => {});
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

test("both callers are role-specific with exact props and no fallback to public URLs", async t => {
  t.mock.method(console, "log", () => {});
  for (const c of callers) {
    const b = c.binding;
    assert.deepEqual(b, { name: "REVIEWS", type: "service", service: "rhizo-pi-cloud",
      entrypoint: "AgentNotebook", props: { team: "public-pilot-v1", agent: c.agent } });
    checkService(b, b);
    checkService({ ...b, props: JSON.stringify(b.props) }, b);
    const hidden = { ...b, props: undefined };
    assert.throws(() => checkService(hidden, b));
    assert.equal(checkService(hidden, b, { allowUnreported: true }), "unreported");
    for (const props of [null, {}, { team: "other", agent: c.agent }, { ...b.props, extra: "visitor" }])
      assert.throws(() => checkService({ ...b, props }, b, { allowUnreported: true }));
    for (const drift of [{ service: "other" }, { entrypoint: null }, { props: { ...b.props, extra: true } },
        { props: callers.find(x => x !== c).binding.props }, { environment: "staging" }, { cross_account_grant: "other" }])
      assert.throws(() => checkService({ ...b, ...drift }, b));
    assert.throws(() => moduleFor(c, () => "changed module"));
    const flow = { name: c.workflow, class_name: "PanelReview", script_name: c.name };
    await privateTrigger(async () => flow, c);
    for (const drift of [{ schedules: [{}] }, { script_name: "other" }, { class_name: "Other" }])
      await assert.rejects(privateTrigger(async () => ({ ...flow, ...drift }), c));
    const route = { enabled: false, previews_enabled: false };
    const state = path => path.endsWith("/subdomain") ? route : path.endsWith("/settings") ? {} : [];
    await closedRoutes(async path => state(path), c);
    for (const [selector, value] of [["/routes", [{}]], ["/domains/", [{}]], ["/settings", { logpush: true }],
      ["/subdomain", { ...route, previews_enabled: true }], ["/subdomain", { ...route, enabled: true }]])
      await assert.rejects(closedRoutes(async path => path.includes(selector) ? value : state(path), c));
  }
});

test("resuming a partial private upload rejects an extra file or a changed module", async t => {
  t.mock.method(console, "log", () => {});
  const response = extra => {
    const form = new FormData();
    form.set("caller.js", new Blob(["wrong"]), "caller.js");
    if (extra) form.set("extra.js", "unexpected");
    return new Response(form, { headers: { "cf-entrypoint": "caller.js" } });
  };
  await assert.rejects(verifyModule(async () => response(false), callers[0]), /Module changed/);
  await assert.rejects(verifyModule(async () => response(true), callers[0]), /Extra/);
});

test("a caller cannot have an extra binding even with a valid marker and role", async t => {
  t.mock.method(console, "log", () => {});
  const [c] = callers;
  const bindings = [c.binding, { name: "PILOT_MODULE_SHA256", type: "plain_text",
    text: "9574ab0282a66c727b1593f293f3500177e9a9a94874866808ed3d7905862386" }];
  const id = randomUUID();
  const api = async path => {
    if (path.endsWith("/deployments")) return { deployments: [{ versions: [{ version_id: id, percentage: 100 }] }] };
    if (path.endsWith("/versions/" + id)) return { id, resources: { bindings, script_runtime: {} } };
    if (path.endsWith("/subdomain")) return { enabled: false, previews_enabled: false };
    if (path.startsWith("/workflows/")) return { name: c.workflow, script_name: c.name, class_name: "PanelReview" };
    return [];
  };
  await verifyCaller(api, c);
  bindings[0] = { ...c.binding, props: undefined };
  await assert.rejects(verifyCaller(api, c));
  const hidden = async path => path.endsWith("/settings") ? { bindings } :
    path.startsWith("/workers/workers/") ? { id, env: { REVIEWS: bindings[0] } } : api(path);
  assert.equal((await verifyCaller(hidden, c)).selector, "unreported");
  await assert.rejects(verifyCaller(async path => path.startsWith("/workers/workers/") ?
    { id, env: { REVIEWS: callers[1].binding } } : hidden(path), c));
  await verifyCaller(async path => path.endsWith("/settings") ? { bindings: [c.binding] } : api(path), c);
  bindings[0] = c.binding;
  bindings.push({ name: "REVIEW_GRANT", type: "secret_text" });
  await assert.rejects(verifyCaller(api, c));
  await verifyCaller(api, c, { grant: true });
  bindings.push({ name: "AI", type: "ai" });
  await assert.rejects(verifyCaller(api, c, { grant: true }));
});
