// An offline release gate by default. The explicit authority check only
// reads metadata and calls the existing operator status and permission RPCs.
// It cannot assign work, deploy, approve, start Roam, or submit a prompt.
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { pathToFileURL } from "node:url";
import { isDeepStrictEqual as same } from "node:util";
import { z } from "zod";
import { check, client, worker } from "./account.mjs";
import { current } from "./pilot/plan.mjs";
import { checkService, closedRoutes } from "./pilot/prepare.mjs";
import { benchmark } from "./src/benchmark.ts";
import { agenda, generationUrl, model, packetAudience, permission, provider } from "./google/target.ts";

const hash = text => createHash("sha256").update(text).digest("hex");
const digest = z.string().regex(/^[a-f0-9]{64}$/);
const accountId = z.string().regex(/^[a-f0-9]{32}$/);
const workerId = z.union([accountId, z.uuid()]);
const resourceId = z.string().regex(/^[a-z][a-z0-9-]{3,31}$/);
const approval = z.strictObject({
  project: z.string().regex(/^[a-z][a-z0-9-]{4,28}[a-z0-9]$/),
  number: z.string().regex(/^[1-9][0-9]{4,19}$/), account: accountId,
  pool: resourceId, oidc: resourceId, role: z.string().regex(/^[a-zA-Z][a-zA-Z0-9_.]{2,63}$/),
  gateway: workerId, version: z.uuid(), revision: z.string().regex(/^[a-f0-9]{40}$/),
  policySha256: digest,
  callers: z.array(z.strictObject({ name: z.string().regex(/^[a-z][a-z0-9-]{1,62}$/),
    workflow: z.string().regex(/^[a-z][a-z0-9-]{1,62}$/),
    id: workerId, agent: z.string().regex(/^[a-z][a-z0-9-]{0,31}$/), version: z.uuid() })).min(1).max(32),
}).refine(p => new Set([worker, ...p.callers.map(c => c.name)]).size === p.callers.length + 1 &&
  new Set([p.gateway, ...p.callers.map(c => c.id)]).size === p.callers.length + 1 &&
  new Set(p.callers.map(c => c.agent)).size === p.callers.length);

export function disabled(config) {
  check(config.name === worker && !config.vars && !config.services?.length &&
    !config.oidc_tokens?.length && !config.federated_credentials?.length &&
    !config.containers[0].images.base.build_vars && config.workers_dev === false &&
    config.preview_urls === false && !config.unsafe && !config.env, "Unexpected settings");
  return { mode:"off", configuredAttempts:0, configuredMicros:0, liveVerified:false };
}

function inspectIam(p, google) {
  const pool = "projects/" + p.number + "/locations/global/workloadIdentityPools/" + p.pool;
  const name = pool + "/providers/" + p.oidc;
  const subject = "worker:" + p.gateway;
  const member = "principal://iam.googleapis.com/" + pool + "/subject/" + subject;
  const role = "projects/" + p.project + "/roles/" + p.role;
  const project = google(["projects", "describe", p.project]);
  check(project.projectId === p.project && project.projectNumber === p.number &&
    project.lifecycleState === "ACTIVE", "Project");
  const root = google(["iam","workload-identity-pools","describe",p.pool,"--location=global"]);
  check(root.name === pool && root.state === "ACTIVE" && !root.disabled, "Pool");
  const providers = google(["iam","workload-identity-pools","providers","list","--location=global",
    "--workload-identity-pool=" + p.pool,"--limit=2"]);
  const [wif] = providers;
  const issuerUri = "https://oidc.cloudflare.com/accounts/" + p.account + "/federated";
  check(providers.length === 1 && wif.name === name && wif.state === "ACTIVE" && !wif.disabled &&
    wif.oidc?.issuerUri === issuerUri && !(wif.oidc.allowedAudiences ?? []).length && !wif.oidc.jwksJson &&
    same(wif.attributeMapping, {"google.subject":"assertion.sub"}) &&
    wif.attributeCondition === "assertion.sub == '" + subject + "' && assertion.execution == 'deployed'", "Provider");
  const custom = google(["iam","roles","describe",p.role]);
  check(custom.name === role && !custom.deleted && custom.stage !== "DISABLED" &&
    same(custom.includedPermissions, [permission]), "Permission");
  const {bindings} = google(["projects","get-iam-policy",p.project]);
  const related = bindings.filter(b => b.role === role || b.members.some(m =>
    m.includes("/" + pool + "/") || ["allUsers","allAuthenticatedUsers"].includes(m)));
  check(related.length === 1 && related[0].role === role && !related[0].condition &&
    same(related[0].members, [member]), "Principal");
  return name;
}

const plain = (bindings, name) => bindings.find(b => b.name === name && b.type === "plain_text")?.text;
async function serving(api, name, expected, version) {
  const metadata = await api("/workers/workers/" + name);
  const active = await current(api, name);
  check(metadata.id === expected && active.id === version, "Unapproved Worker");
  return active.resources.bindings;
}

async function inspectBindings(p, api, name) {
  const bindings = await serving(api, worker, p.gateway, p.version);
  check(plain(bindings,"PILOT_REVISION") === p.revision && plain(bindings,"PI_GOOGLE_MODE") === "check" &&
    plain(bindings,"PI_GOOGLE_PACKETS") === "check" &&
    !bindings.some(b => ["service","oidc_token"].includes(b.type) ||
      ["AGENT_NOTEBOOK","AGENDA_EVIDENCE_GRANT","GOOGLE_API_KEY","GEMINI_API_KEY"].includes(b.name)),
    "Expected isolated check");
  const federation = bindings.filter(b => b.type.startsWith("federated_credential"));
  const [wif] = federation;
  check(federation.length === 1 && wif.name === "PI_GOOGLE_WIF" && wif.provider === "gcp" &&
    wif.workload_identity_provider === name && !wif.subject && !wif.service_account && !wif.target_url &&
    (!wif.audience || wif.audience === "https://iam.googleapis.com/" + name) &&
    same(wif.scopes, ["https://www.googleapis.com/auth/cloud-platform"]), "Federation");
  const raw = plain(bindings,"PI_GOOGLE_POLICY");
  check(hash(raw) === p.policySha256, "Approval");
  const policy = JSON.parse(raw), packet = policy.packet;
  check(policy.project === p.project && policy.model === model && policy.provider === provider &&
    policy.location === "global" && policy.data === "public-text" && packet.account === p.account &&
    packet.gateway === p.gateway && packet.agenda === agenda && packet.digest === hash(benchmark) &&
    packet.tasks.length === p.callers.length && policy.agents.length === p.callers.length &&
    [policy,...policy.agents].every(a => a.budgetMicros === 0 && a.attempts === 0 && a.expiresAt > Date.now()) &&
    generationUrl(policy.project) === "https://aiplatform.googleapis.com/v1/projects/" + p.project +
      "/locations/global/publishers/google/models/gemini-3.1-flash-lite:generateContent", "Scope");
  for (const caller of p.callers) {
    const task = packet.tasks.find(t => t.agent === caller.agent && t.worker === caller.id);
    const rows = await serving(api, caller.name, caller.id, caller.version);
    const oidc = rows.find(b => b.type === "oidc_token" && b.name === "PACKET_IDENTITY");
    const gate = rows.find(b => b.type === "service" && b.name === "PACKET_GATE");
    check(task && rows.length === 3 && oidc && (!oidc.alg || oidc.alg === "ES256") &&
      oidc.audience === packetAudience(p.gateway,policy.revision,packet.id,task.id,"check"), "Caller");
    const assignment = {action:"check",provider,model,agenda,digest:packet.digest,
      revision:policy.revision,packet:packet.id,task:task.id};
    check(same(JSON.parse(plain(rows,"ASSIGNMENT")),assignment), "Assignment");
    await closedRoutes(api,{name:caller.name,agent:"packet"});
    // Some account views omit service props. A successful, scoped check by
    // the pinned caller is mandatory even when the selector is reported.
    checkService(gate,{name:"PACKET_GATE",service:worker,entrypoint:"AgentGoogle",props:{agent:caller.agent}},
      {allowUnreported:true});
    const flow = "/workflows/" + caller.workflow;
    const trigger = await api(flow);
    check(trigger.name === caller.workflow && trigger.script_name === caller.name &&
      trigger.class_name === "GooglePacket" && !trigger.schedules?.length, "Private Workflow");
    const detail = await api(flow + "/instances/" + task.id);
    const steps = detail.steps?.filter(s => s.type === "step");
    const step = steps?.[0];
    check(detail.success === true && detail.status === "complete" && detail.trigger?.source === "api" &&
      steps?.length === 1 && ["review public benchmark","review public benchmark-1"].includes(step.name) &&
      step.success === true && step.attempts?.length === 1 && step.attempts[0].success === true &&
      same(typeof step.output === "string" ? JSON.parse(step.output) : step.output,
        {...assignment,agent:caller.agent,kind:"dry-run",attempts:0,micros:0}), "Missing dry-run receipt");
  }
  return policy;
}

export async function verify(input, {api, google, operator}) {
  const p = approval.parse(input);
  const name = inspectIam(p,google);
  const policy = await inspectBindings(p,api,name);
  const { subdomain } = await api("/workers/subdomain");
  check(/^[a-z0-9-]{1,63}$/.test(subdomain), "Unexpected subdomain");
  const origin = "https://" + worker + "." + subdomain + ".workers.dev";
  const counters = async () => {
    const s = await operator(origin,"status");
    check(s.revision === policy.revision && s.mode === "check" && s.provider === provider && s.model === model &&
      s.packet === true && s.stopped === false && s.active === 0 && s.expiresAt === policy.expiresAt &&
      s.expiresAt > Date.now() && s.agents.length === policy.agents.length &&
      policy.agents.every(a => s.agents.some(b => b.agent === a.agent && a.expiresAt === b.expiresAt &&
        b.expiresAt > Date.now())) &&
      [s,...s.agents].every(a => a.attempts === 0 && a.budgetMicros === 0) &&
      [s.total,...s.agents.map(a => a.used)].every(a => a.attempts === 0 && a.micros === 0), "Meter");
  };
  await counters();
  check((await operator(origin,"probe")).predictPermission === true, "Permission probe");
  await counters();
  await inspectBindings(p,api,name);
  return { mode:"check", directPermission:true, attempts:0, micros:0, inferenceVerified:false, billingVerified:false };
}

// Fixed executables and inputs. No shell, credential arguments, redirects,
// API enablement or raw tool output in diagnostics.
function metadata(command,args) {
  const { PATH, HOME, XDG_CONFIG_HOME, CLOUDSDK_CONFIG } = process.env;
  const result = spawnSync(command,args,{ encoding:"utf8", stdio:["ignore","pipe","ignore"],
    timeout:30000, maxBuffer:2**20, env:{ PATH, HOME, XDG_CONFIG_HOME, CLOUDSDK_CONFIG } });
  check(result.status === 0, "Metadata unavailable");
  return JSON.parse(result.stdout);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    if (process.argv.length === 2) {
      console.log(JSON.stringify(disabled(JSON.parse(readFileSync(new URL("./wrangler.jsonc",import.meta.url),"utf8")))));
    } else {
      check(process.argv.length === 3 && process.argv[2] === "--verify", "Unknown operation");
      const raw = readFileSync(0,"utf8");
      check(hash(raw) === process.env.PI_GOOGLE_REVIEW_SHA256, "Missing protected approval");
      const plan = approval.parse(JSON.parse(raw));
      check(plan.account === process.env.CLOUDFLARE_ACCOUNT_ID, "Account mismatch");
      const api = client(plan.account,process.env.CLOUDFLARE_API_TOKEN);
      const result = await verify(plan, {
        api,
        google: args => metadata("gcloud",[...args,"--project=" + plan.project,"--format=json","--no-quiet"]),
        operator: (origin, action) => metadata("cf",["access","curl",origin + "/rhizo/google","--",
          "--silent","--fail","--max-time","20","--header","Origin: " + origin,
          "--header","Content-Type: application/json","--data-raw",JSON.stringify({action})]),
      });
      console.log(JSON.stringify(result));
    }
  } catch {
    console.error("Google readiness blocked. Verify the protected pins, read access and zero-use status.");
    process.exitCode = 1;
  }
}
