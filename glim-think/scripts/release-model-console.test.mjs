import test from "node:test";
import assert from "node:assert/strict";
import { soleVersion, unchanged, activate, serviceHeaders, policy, samePolicy } from "./release-model-console.mjs";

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

test("Access headers must be paired and browser challenges must be recognizable", () => {
  assert.deepEqual(serviceHeaders("fixture"), { "X-Internal-Token": "fixture" });
  assert.throws(() => serviceHeaders("fixture", "one"), /Incomplete/);
  assert.equal(serviceHeaders("fixture", "id", "key")["CF-Access-Client-Secret"], "key");
  assert.equal(policy(Response.redirect("https://team.cloudflareaccess.com/cdn-cgi/access/login/app")), "interactive");
  assert.equal(policy(Response.redirect("https://other.example/login")), "failed");
  assert.equal(policy(Response.json({error:"forbidden"}, {status:403})), "failed");
  assert.equal(policy(new Response(null, {status:404})), "failed");
  assert.equal(policy(new Response(null, {status:500})), "failed");
});

test("a generic edge block or a different Access application cannot pass preflight", () => {
  const block = new Response("denied", {status:403,headers:{"content-type":"text/html","cf-ray":"fixture"}});
  assert.equal(samePolicy(block, block), false);
  const login = "https://team.cloudflareaccess.com/cdn-cgi/access/login/app";
  const before = Response.redirect(login + "?session=before");
  assert.equal(samePolicy(before, Response.redirect(login + "?session=after")), true);
  assert.equal(samePolicy(before, Response.redirect(login + "-other")), false);
  assert.equal(samePolicy(before, Response.redirect(login.replace("team.", "other."))), false);
});

test("managed activation permits only the exact new Worker origin alongside the revision", () => {
  const origin = "https://worker.example";
  const candidate = resources("next");
  candidate.bindings.push({ name: "RHIZO_PI_ORIGIN", type: "plain_text", text: origin });
  unchanged(resources("old"), candidate, "old", "next", origin);
  assert.throws(() => unchanged(resources("old"), candidate, "old", "next", origin + ".example"), /origin/);
  for (const capture of [{type:"secret_text"}, {type:"plain_text", text:"1"}]) {
    const prior = resources("old");
    prior.bindings.push({name:"RHIZO_EVAL_CAPTURE", ...capture});
    assert.throws(() => unchanged(prior, candidate, "old", "next", origin), /capture/);
  }
  candidate.bindings.push({ name: "OTHER", type: "plain_text", text: "extra" });
  assert.throws(() => unchanged(resources("old"), candidate, "old", "next", origin), /drift/);
});
