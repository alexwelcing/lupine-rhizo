import {test} from "node:test";
import assert from "node:assert/strict";
import { activate, challenges } from "../activate.mjs";
import { path, worker } from "../account.mjs";

const dest = { source:"workspace.example", host:"pi.example", team:"example" };
const login = "https://example.cloudflareaccess.com/cdn-cgi/access/login/pi.example";
test("all anonymous paths must redirect to this Access team and hostname", async () => {
  let count = 0;
  assert.equal(await challenges(dest, async (_url, options) => {
    count++;
    assert.equal(options.redirect, "manual");
    return Response.redirect(login, 302);
  }), true);
  assert.equal(count, 3);
  for (const target of [login + ".other", login.replace("example.cloudflareaccess","other.cloudflareaccess")]) {
    assert.equal(await challenges(dest, async () => Response.redirect(target, 302)), false);
  }
  assert.equal(await challenges(dest, async () => new Response(null, {status:403})), false);
});

function fixture() {
  const email = "operator@example.test";
  const existing = { bindings: [
    {name:"PILOT_REVISION",text:"274a33d2cbade002987ddca71ac86d997c419adb"},
    {name:"PILOT_MODE",text:"full"}, {name:"PI"}, {name:"ROAM"}, {name:"AI"},
  ] };
  const app = {
    type:"self_hosted", id:"00000000-0000-4000-8000-000000000001", name:"Rhizo Pi",
    domain:dest.host, aud:"1".repeat(64), policies:[{ decision:"allow",include:[{email:{email}}] }],
  };
  let enabled = false;
  const writes = [];
  const api = async (url, options = {}) => {
    const ns = "d".repeat(32);
    if (url === "/workers/durable_objects/namespaces?per_page=1000")
      return [{script:worker, class:"RoamBox", id:ns}];
    if (url === "/containers/applications/" + ns)
      return {id:ns, durable_objects:{namespace_id:ns}, scheduling_policy:"durable_object"};
    if (url === path + "/routes" || url.startsWith("/workers/domains/records?")) return [];
    if (url === path + "/subdomain") {
      if (options.body) {
        assert.equal(options.body.previews_enabled, false);
        writes.push(options.body.enabled);
        enabled = options.body.enabled;
      }
      return { enabled, previews_enabled:false };
    }
    if (url.startsWith("/access/apps?")) return [app];
    if (url === "/access/apps/" + app.id) return app;
    if (url === path + "/settings") return existing;
    if (url === path + "/secrets-bulk") {
      assert.equal(options.method, "PATCH");
      const values = options.body.secrets;
      assert.equal(values.ADMIN_EMAIL.text, email);
      assert.equal(values.CF_ACCESS_AUD.text, app.aud);
      existing.bindings.push(...Object.values(values));
      writes.push("settings");
      return {};
    }
    throw Error("Unexpected API");
  };
  return { api, writes, args: {dest,existing,containers:true,selected:{ existing:true, email, app }} };
}

test("no activation without containers and a unique human policy", async () => {
  const {api, args, writes} = fixture();
  await assert.rejects(activate(api,{...args,containers:false}), /staged first/);
  args.selected.app.policies.push({decision:"bypass",include:[{everyone:{}}]});
  await assert.rejects(activate(api,args), /requires review/);
  assert.deepEqual(writes, []);
});

test("read back settings before routing and revert the hostname on failed verification", async () => {
  for (const fail of [false,true]) {
    const {api, args, writes} = fixture();
    const result = activate(api, args, async () => {
      if (fail) throw Error("fixture");
      return true;
    });
    if (fail) await assert.rejects(result,/fixture/);
    else await result;
    assert.deepEqual(writes, fail ? ["settings", true, false] : ["settings",true]);
  }
});
