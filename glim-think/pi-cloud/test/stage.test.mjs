import test from "node:test";
import assert from "node:assert/strict";
import { route, stage, revision as release } from "../stage.mjs";
import { path } from "../account.mjs";

const revision = {name:"PILOT_REVISION",text:release};
const staged = {bindings: [revision, {name:"PI"},{name:"ROAM"},{name:"AI"}]};

test("wait only for a pending closure and never repeat a routing write", async () => {
  const closed = { enabled: false, previews_enabled: false };
  const open = { ...closed, enabled: true };
  for (const [enabled, sequence, success] of [
    [false, [open, closed], true], [false, [open, open, open], false],
    [false, [{ ...open, previews_enabled: true }], false], [false, [{ enabled: true }], false],
    [false, [{}], false], [true, [closed], false], [false, [null], false],
  ]) {
    let writes = 0, reads = 0;
    const api = async (resource, options) => {
      assert.equal(resource, path + "/subdomain");
      if (options.method) {
        assert.equal(options.method, "POST");
        assert.deepEqual(options.body, { enabled, previews_enabled: false });
        writes++;
        return {};
      }
      const next = sequence[reads++];
      if (!next) throw Error("Read unavailable");
      return next;
    };
    if (success) await route(api, enabled);
    else await assert.rejects(route(api, enabled), /Unexpected hostname state|Read unavailable/);
    assert.equal(writes, 1);
    assert.equal(reads, sequence.length);
  }
});

test("stage only this pilot and keep the hostname closed even when deployment fails", async t => {
  t.mock.method(globalThis, "fetch", async () => Response.redirect("https://test.cloudflareaccess.com/cdn-cgi/access/login/glim-think-v1.fixture.workers.dev",302));
  function fixture(before, permitted, error) {
    let settings = before, enabled = false;
    const writes = [];
    const api = async (resource, opts = {}) => {
      if (resource === "/workers/subdomain") return {subdomain:"fixture"};
      if (resource.includes("glim-think-v1/settings"))
        return {bindings:["ADMIN_EMAIL","CF_ACCESS_AUD","CF_ACCESS_TEAM_DOMAIN","AI"].map(name=>({name}))};
      if (resource === path + "/settings") return settings;
      if (resource === "/containers/me") {
        if (!permitted) throw Error();
        return {};
      }
      if (resource === path + "/subdomain") {
        if (opts.method) { writes.push(opts.body); enabled = opts.body.enabled; }
        return {enabled,previews_enabled:false};
      }
      if (resource === path + "/routes" || resource.startsWith("/workers/domains/records?")) return [];
      throw Error("Unexpected API request");
    };
    return {writes, run:()=>stage(api, full=>{
      assert.equal(full, permitted);
      writes.push("upload");
      settings = staged;
      enabled = true;
      return !error;
    })};
  }
  const expected = ["upload",{enabled:false,previews_enabled:false}];
  for (const permitted of [true,false]) {
    const first = fixture(null, permitted, false);
    await first.run();
    assert.deepEqual(first.writes, expected);
  }
  const partial = fixture(staged, true, true);
  await assert.rejects(partial.run(), /incomplete/);
  assert.deepEqual(partial.writes, expected);
  const other = fixture({bindings:[]}, true, false);
  await assert.rejects(other.run(), /Occupied/);
  assert.deepEqual(other.writes, []);
});
