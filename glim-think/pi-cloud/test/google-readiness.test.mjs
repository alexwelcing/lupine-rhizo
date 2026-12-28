import assert from "node:assert/strict";
import { createHash, randomBytes, randomUUID } from "node:crypto";
import { readFileSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { test } from "node:test";
import { disabled, verify } from "../google-readiness.mjs";
import { worker } from "../account.mjs";
import { benchmark } from "../src/benchmark.ts";

const hash = text => createHash("sha256").update(text).digest("hex");
const id = () => randomBytes(16).toString("hex");
const source = JSON.parse(readFileSync("wrangler.jsonc","utf8"));
const text = (name,value) => ({type:"plain_text",name,text:value});
const provider = "google-vertex", model = "gemini-3.1-flash-lite";
function fixture() {
  const caller = {agent:"scout", id:id(), name:"sample-caller", workflow:"sample-step", version:randomUUID()};
  const p = {project:"example-project", number:"123456789", account:id(), pool:"example-pool", oidc:"example-oidc",
    role:"predictOnly", gateway:id(), version:randomUUID(), revision:randomBytes(20).toString("hex"), callers:[caller]};
  const pool = "projects/" + p.number + "/locations/global/workloadIdentityPools/" + p.pool;
  const name = pool + "/providers/" + p.oidc;
  const role = "projects/" + p.project + "/roles/" + p.role;
  const member = "principal://iam.googleapis.com/" + pool + "/subject/worker:" + p.gateway;
  const gcp = {
    "projects describe": {projectId:p.project,projectNumber:p.number,lifecycleState:"ACTIVE"},
    "iam workload-identity-pools describe": {name:pool,state:"ACTIVE"},
    "iam workload-identity-pools providers list": [{name,state:"ACTIVE",
      oidc:{issuerUri:"https://oidc.cloudflare.com/accounts/" + p.account + "/federated"},
      attributeMapping:{"google.subject":"assertion.sub"},
      attributeCondition:"assertion.sub == 'worker:" + p.gateway + "' && assertion.execution == 'deployed'"}],
    "iam roles describe": {name:role,includedPermissions:["aiplatform.endpoints.predict"]},
    "projects get-iam-policy": {bindings:[{role, members:[member]}]},
  };
  const packet = { id:randomUUID(),account:p.account,gateway:p.gateway,agenda:"agenda:verification:ni:now",
    digest:hash(benchmark), tasks:[{id:randomUUID(),agent:caller.agent,worker:caller.id}] };
  const limit = {budgetMicros:0,attempts:0,expiresAt:Date.now()+600000,concurrent:1};
  const policy = {project:p.project,provider,model,revision:1,location:"global",data:"public-text",...limit,
    agents:[{agent:"scout",...limit}], packet};
  const raw = JSON.stringify(policy);
  p.policySha256 = hash(raw);
  const wif = { name:"PI_GOOGLE_WIF",type:"federated_credential",provider:"gcp",workload_identity_provider:name,
    scopes:["https://www.googleapis.com/auth/cloud-platform"] };
  const bindings = [wif, text("PILOT_REVISION",p.revision),text("PI_GOOGLE_MODE","check"),
    text("PI_GOOGLE_PACKETS","check"), text("PI_GOOGLE_POLICY",raw)];
  const identity = {name:"PACKET_IDENTITY",type:"oidc_token",audience:
    ["urn:rhizo:pi-google",p.gateway,1,packet.id,packet.tasks[0].id,"check"].join(":")};
  const gate = {name:"PACKET_GATE",type:"service",service:worker,entrypoint:"AgentGoogle",props:{agent:"scout"}};
  const assignment = text("ASSIGNMENT",JSON.stringify({action:"check",provider,model,agenda:packet.agenda,
    digest:packet.digest,revision:1,packet:packet.id,task:packet.tasks[0].id}));
  const cloud = {"/workers/subdomain":{subdomain:"fixture"}};
  const root = "/workers/scripts/" + caller.name;
  cloud[root+"/settings"] = {};
  cloud[root+"/subdomain"] = {enabled:false, previews_enabled:false};
  cloud[root+"/routes"] = [];
  cloud["/workers/domains/records?service="+caller.name+"&environment=production"] = [];
  const resource = "/workflows/" + caller.workflow;
  cloud[resource] = {name:caller.workflow,script_name:caller.name,class_name:"GooglePacket"};
  const receipt = {status:"complete",success:true,trigger:{source:"api"},steps:[
    {name:"review public benchmark-1",type:"step",success:true,attempts:[{success:true}],
      output:{...JSON.parse(assignment.text),agent:"scout",kind:"dry-run",attempts:0,micros:0}}]};
  cloud[resource+"/instances/"+packet.tasks[0].id] = receipt;
  for (const [script, workerId, version, rows] of [[worker,p.gateway,p.version,bindings],
    [caller.name,caller.id,caller.version,[identity,gate,assignment]]]) {
    cloud["/workers/workers/" + script] = {id:workerId};
    const base = "/workers/scripts/" + script;
    cloud[base+"/deployments"] = {deployments:[{versions:[{version_id:version,percentage:100}]}]};
    cloud[base+"/versions/"+version] = {id:version,resources:{bindings:rows,script_runtime:{}}};
  }
  const used = {attempts:0,micros:0};
  const status = {provider,model,mode:"check",revision:1,packet:true,stopped:false,total:{...used},active:0,...limit,
    agents:[{agent:"scout",...limit,used:{...used}}]};
  const probe = {predictPermission:true};
  const actions = [];
  const ports = {
    google(args) {
      const key = Object.keys(gcp).find(k => args.join(" ").startsWith(k + " "));
      assert.ok(key);
      return gcp[key];
    },
    api(resource,options) {
      assert.equal(options?.method,undefined);
      assert.ok(Object.hasOwn(cloud,resource));
      return cloud[resource];
    },
    operator(origin,action) {
      actions.push(action);
      assert.equal(origin,"https://" + worker + ".fixture.workers.dev");
      assert.ok(["status","probe"].includes(action));
      return action === "probe" ? probe : status;
    },
  };
  return {p,ports,gcp,cloud,status,probe,wif,bindings,gate,identity,assignment,actions,receipt,
    oidc:gcp["iam workload-identity-pools providers list"][0],grant:gcp["projects get-iam-policy"].bindings[0]};
}

test("offline gate cannot represent a live permission, approval mismatch blocks before access", () => {
  assert.deepEqual(disabled(source),{mode:"off",configuredAttempts:0,configuredMicros:0,liveVerified:false});
  for (const change of [{vars:{}},{services:[{}]},{oidc_tokens:[{}]},{federated_credentials:[{}]},{unsafe:{}}])
    assert.throws(() => disabled({...source,...change}));
  const result = spawnSync(process.execPath,["google-readiness.mjs","--verify"],{
    input:"sensitive example",encoding:"utf8",env:{}});
  assert.equal(result.status,1);
  assert.equal(result.stdout,"");
  assert.doesNotMatch(result.stderr,/sensitive example/);
});

test("exact project, deployed identity, audience, permission and zero balances bracket a single probe",async () => {
  const f = fixture();
  assert.deepEqual(await verify(f.p,f.ports),
    {mode:"check",directPermission:true,attempts:0,micros:0,inferenceVerified:false,billingVerified:false});
  assert.deepEqual(f.actions,["status","probe","status"]);
});

test("drift in grants, WIF, endpoints, caller or meter blocks before any permission check",async () => {
  for (const alter of [
    f=>f.gcp["projects describe"].projectNumber="99999",
    f=>f.gcp["iam workload-identity-pools describe"].disabled=true,
    f=>f.gcp["iam workload-identity-pools providers list"].push(f.oidc),
    f=>f.oidc.attributeCondition="true", f=>f.oidc.attributeMapping={},
    f=>f.oidc.oidc.allowedAudiences=["untrusted"], f=>f.oidc.oidc.issuerUri+="/other",
    f=>f.oidc.oidc.jwksJson="custom",
    f=>f.grant.members.push("allUsers"), f=>f.grant.condition={},
    f=>f.gcp["projects get-iam-policy"].bindings.push({...f.grant,role:"roles/editor"}),
    f=>f.gcp["iam roles describe"].includedPermissions.push("resourcemanager.projects.setIamPolicy"),
    f=>f.p.gateway=id(), f=>f.p.account=id(), f=>f.p.version=randomUUID(), f=>f.p.policySha256=hash("other"),
    f=>f.cloud["/workers/scripts/"+worker+"/deployments"].deployments[0].versions[0].percentage=90,
    f=>f.bindings[2].text="enabled", f=>f.bindings.shift(), f=>f.bindings.push(text("GOOGLE_API_KEY","invalid")),
    f=>f.wif.audience="other", f=>f.wif.scopes.push("other"), f=>f.wif.service_account="other",
    f=>f.wif.workload_identity_provider+="/other", f=>f.wif.subject="other",
    f=>f.identity.audience+=":execute", f=>f.gate.props.agent="other", f=>f.assignment.text="{}",
    f=>f.gate.cross_account_grant="other", f=>f.cloud["/workflows/sample-step"].schedules=[{}],
    f=>f.cloud["/workers/scripts/sample-caller/subdomain"].enabled=true,
    f=>f.receipt.steps[0].output.micros=1, f=>f.receipt.steps[0].attempts.push({success:true}),
    f=>f.status.total.attempts++, f=>f.status.total.micros++, f=>f.status.agents[0].used.micros++,
    f=>f.status.attempts++, f=>f.status.active++, f=>f.status.stopped=true,
    f=>f.status.model="other", f=>f.status.mode="enabled",
  ]) {
    const f=fixture();
    alter(f);
    await assert.rejects(verify(f.p,f.ports),String(alter));
    assert.ok(!f.actions.includes("probe"),String(alter));
  }
});

test("permission failure and concurrent spending or deploy never pass a stale readback",async () => {
  for (const change of [f=>f.probe.predictPermission=false, f=>f.status.total.attempts++,
    f=>f.cloud["/workers/workers/"+worker].id=id()]) {
    const f=fixture(), read=f.ports.operator;
    f.ports.operator=(origin, action)=>{
      if (action==="probe") change(f);
      return read(origin,action);
    };
    await assert.rejects(verify(f.p,f.ports));
    assert.equal(f.actions.filter(a=>a==="probe").length,1);
  }
});
