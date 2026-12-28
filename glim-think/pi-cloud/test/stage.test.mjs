import test from "node:test";
import assert from "node:assert/strict";
import { stage } from "../stage.mjs";
import { path } from "../account.mjs";

const revision = {name:"PILOT_REVISION",text:"0b7984a103dc923854d17fe67d159f81cccd288c"};
const staged = {bindings: [revision, {name:"PI"},{name:"ROAM"},{name:"AI"}]};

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
