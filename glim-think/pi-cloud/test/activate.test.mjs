import {test} from "node:test";
import assert from "node:assert/strict";
import { activate, challenges } from "../activate.mjs";
import { access, client, path, worker, workspaceHealth } from "../account.mjs";

test("only transient Access reads retry with per-request and per-release limits", async t => {
  const api = client("0".repeat(32), "fixture");
  const inventory = "/access/apps?per_page=50";
  const app = "/access/apps/00000000-0000-4000-8000-000000000001";
  let queue = [];
  let calls = [];
  t.mock.method(console, "log", () => {});
  t.mock.method(globalThis, "fetch", async (url, options) => {
    assert.equal(options.redirect, "error");
    calls.push([url.split("0".repeat(32))[1], options.method]);
    const status = queue.shift();
    if (!status) throw Error("Unexpected retry");
    return Response.json({ success: status === 200, result: ["fresh"] }, { status });
  });
  for (const [endpoint, method, status] of [[app,"GET",403],[app,"GET",429],
    [inventory,"POST",504],[app,"PATCH",504],[path + "/deployments","GET",504]]) {
    calls = [];
    queue = [status];
    await assert.rejects(api(endpoint, { method }), /unavailable/);
    assert.deepEqual(calls, [[endpoint, method]]);
  }
  calls = [];
  queue = [504, 200, 503, 502, 504, 504];
  assert.deepEqual(await api(inventory), ["fresh"]);
  await assert.rejects(api(app), /unavailable/);
  await assert.rejects(api(app + "/policies"), /unavailable/);
  assert.deepEqual(calls, [inventory,inventory,app,app,app,app + "/policies"].map(url => [url, "GET"]));
  assert.deepEqual(queue, []);
});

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

function fixture({create = false, dropMfa = false, active = false} = {}) {
  const email = "operator@example.test";
  const existing = { bindings: [
    {name:"PILOT_REVISION",text:revision},
    {name:"PILOT_MODE",text:"full"}, {name:"PI"}, {name:"ROAM"}, {name:"AI"},
  ] };
  const source = {
    type:"self_hosted", id:"00000000-0000-4000-8000-000000000002", name:"Console",
    domain:dest.source, aud:"2".repeat(64), allowed_idps:["private-idp"], enable_binding_cookie:true,
    session_duration:"24h", mfa_config:{allowed_authenticators:["totp"]},
    policies:[{ decision:"allow",include:[{email:{email}}], require:[{auth_method:{auth_method:"mfa"}}] }],
  };
  let created = !create;
  const app = {
    ...structuredClone(source), http_only_cookie_attribute:true, session_duration:"1h",
    type:"self_hosted", id:"00000000-0000-4000-8000-000000000001", name:"Rhizo Pi",
    domain:dest.host, aud:"1".repeat(64),
  };
  let enabled = active;
  const writes = [];
  const container = {name:worker + "-roambox", configuration:{wrangler_ssh:{enabled:false}},
    observability:{logs:{enabled:false}}};
  const api = async (url, options = {}) => {
    const ns = "d".repeat(32);
    if (url === "/workers/durable_objects/namespaces?per_page=1000")
      return [{script:worker, class:"RoamBox", id:ns}];
    if (url === "/containers/applications/" + ns)
      return {...container, id:ns, durable_objects:{namespace_id:ns}, scheduling_policy:"durable_object"};
    if (url === path + "/routes" || url.startsWith("/workers/domains/records?")) return [];
    if (url === path + "/subdomain") {
      if (options.body) {
        assert.equal(options.body.previews_enabled, false);
        writes.push(options.body.enabled);
        enabled = options.body.enabled;
      }
      return { enabled, previews_enabled:false };
    }
    if (url.startsWith("/access/apps?")) return created ? [source, app] : [source];
    if (url === "/access/apps") {
      assert.equal(options.method, "POST");
      assert.equal(created, false);
      writes.push("create");
      Object.assign(app, structuredClone(options.body));
      created = true;
      if (dropMfa) delete app.mfa_config;
      return structuredClone(app);
    }
    for (const item of [source, app]) {
      if (url === "/access/apps/" + item.id) return structuredClone(item);
      if (url === "/access/apps/" + item.id + "/policies") return structuredClone(item.policies);
    }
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
  return { api, writes, source, container, args: {dest,existing,containers:true,selected:{ existing:true, email, app }} };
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

test("create once and reject weakened restrictions, including retries and operator overrides", async () => {
  for (const dropMfa of [true,false]) {
    const { api, args, writes } = fixture({create:true, dropMfa});
    args.selected = await access(api,dest);
    const result = activate(api,args,async()=>true);
    if (dropMfa) {
      await assert.rejects(result,/requires review/);
      await assert.rejects(access(api,dest,args.selected.email),/requires review/);
      assert.deepEqual(writes,["create"]);
    } else {
      await result;
      assert.deepEqual(writes,["create","settings",true]);
    }
  }
  const { api, args, source } = fixture();
  const alternate = "other@example.test";
  args.selected.app.policies[0].include = [{email:{email:alternate}}];
  await assert.rejects(access(api,dest,alternate), /requires review/);
  assert.equal(source.policies[0].include[0].email.email, args.selected.email);
});

test("reject drift in workspace or pilot factors, container settings and app identity", async () => {
  for (const mutate of [
    ({source}) => source.policies[0].exclude = [{country:{country_code:"AA"}}],
    ({app}) => app.policies[0].require = [],
    ({app}) => app.enable_binding_cookie = false,
    ({app}) => app.session_duration = "3601s",
    ({app}) => app.allowed_idps = [],
    ({app}) => app.aud = "9".repeat(64),
    ({container}) => container.configuration.wrangler_ssh.enabled = true,
    ({container}) => container.observability.logs.enabled = true,
    ({container}) => container.name = "other",
  ]) {
    const {api, args, writes, source, container} = fixture();
    const app = args.selected.app;
    args.selected = await access(api,dest);
    mutate({app, source, container});
    await assert.rejects(activate(api,args,async()=>true), /requires review|readback failed|Container/);
    assert.deepEqual(writes, []);
  }
});

test("recheck restrictions immediately before enabling the hostname", async () => {
  const { api, args, writes } = fixture();
  const update = async (url,opts) => {
    const result = await api(url,opts);
    if (url === path + "/secrets-bulk") delete args.selected.app.mfa_config;
    return result;
  };
  await assert.rejects(activate(update,args,async()=>true), /requires review/);
  assert.deepEqual(writes, ["settings"]);
});

import { upgrade } from "../upgrade.mjs";
import { previous, revision } from "../stage.mjs";

test("upgrade checks the live release before writes, then stages privately and verifies activation", async t => {
  t.mock.method(globalThis, "fetch", async () =>
    Response.redirect("https://example.cloudflareaccess.com/cdn-cgi/access/login/glim-think-v1.fixture.workers.dev",302));
  for (const scenario of ["missing permission", "unknown revision", "missing challenge", "bad upload",
    "split traffic", "serving drift", "serving grant",
    "AGENT_NOTEBOOK", "AGENDA_EVIDENCE_GRANT", "AGENDA_EVIDENCE", "PI_GOOGLE_MODE", "PI_GOOGLE_POLICY",
    "PI_GOOGLE_WIF", "GOOGLE_API_KEY", "GEMINI_API_KEY", "federated_credential", "oidc_token", "service", "success"]) {
    const {api, args, source, writes} = fixture({active:true});
    source.domain = "glim-think-v1.fixture.workers.dev";
    args.selected.app.domain = worker + ".fixture.workers.dev";
    const pin = args.existing.bindings[0];
    if (/^(AG|PI_GOOGLE_|GOOGLE_|GEMINI_)/.test(scenario)) args.existing.bindings.push({name:scenario});
    if (["service", "federated_credential", "oidc_token"].includes(scenario))
      args.existing.bindings.push({name:"unexpected", type:scenario});
    pin.text = scenario === "unknown revision" ? "unknown" : previous;
    const version = "00000000-0000-4000-8000-000000000003";
    const pilot = async (url,opts) => {
      if (url === path + "/deployments") return { deployments: [{ versions: [
        { version_id: version, percentage: scenario === "split traffic" ? 90 : 100 },
      ] }] };
      if (url === path + "/versions/" + version) {
        const bindings = structuredClone(args.existing.bindings);
        if (scenario === "serving drift") bindings[0].text = revision;
        if (scenario === "serving grant") bindings.push({ name: "AGENT_NOTEBOOK" });
        return { id: version, resources: { script_runtime: {}, bindings } };
      }
      if (url === "/workers/subdomain") return {subdomain:"fixture"};
      if (url.includes("glim-think-v1/settings"))
        return {bindings:["ADMIN_EMAIL","CF_ACCESS_AUD","CF_ACCESS_TEAM_DOMAIN","AI"].map(name=>({name}))};
      if (url === "/containers/me") {
        if (scenario === "missing permission") throw Error();
        return {};
      }
      return api(url,opts);
    };
    const result = upgrade(pilot, () => {
      writes.push("upload");
      if (scenario !== "bad upload") pin.text = revision;
      return true;
    }, async () => scenario !== "missing challenge");
    if (scenario === "success") {
      await result;
      assert.deepEqual(writes,[false,"upload",false,"settings",true]);
    } else {
      await assert.rejects(result, /Expected a running|hostname unconfirmed|No staged pilot|Expected one active version|Unexpected serving revision/);
      assert.deepEqual(writes, scenario === "bad upload" ? [false,"upload"] : []);
    }
  }
});

test("read-back matches the public health result against the deployed workspace pin without sending credentials", async () => {
  const api = async () => ({ bindings: [{ name:"COMMIT_SHA", type:"plain_text", text:revision }] });
  const send = async (url, options) => {
    assert.match(url, /^https:\/\/workspace\.example\/health\?check=\d+$/);
    assert.deepEqual(options.headers, { Accept:"application/json" });
    assert.equal(options.redirect, "error");
    return Response.json({ commit_sha:revision, status:"ok", extra:"omitted" });
  };
  assert.deepEqual(await workspaceHealth(api, dest, send), { revision, status:"ok" });
  await assert.rejects(workspaceHealth(api, dest, async () => Response.json({commit_sha:previous, status:"ok"})),
    /read-back mismatch/);
});
