// Reserve new names or resume an exact, byte-verified private upload.
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { isDeepStrictEqual } from "node:util";
import { pathToFileURL } from "node:url";
import { check, client } from "../account.mjs";
import { callers, checkPins, current, disabled, evidence, pilotVersions, vacant } from "./plan.mjs";

const digests = {
  scout: "9574ab0282a66c727b1593f293f3500177e9a9a94874866808ed3d7905862386",
  critic: "b1e2f1204b9be069502d2b29abc52a7201139136a116baa892f31f0b9f32703a",
};
export const script = name => "/workers/scripts/" + name;
const marker = caller => ({ name: "PILOT_MODULE_SHA256", type: "plain_text", text: digests[caller.agent] });
const privateRoute = data => data?.enabled === false && data.previews_enabled === false;
const trigger = caller => "/workflows/" + caller.workflow;
const uuid = /^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/;

export async function closedRoutes(api, caller) {
  const base = script(caller.name);
  const route = await api(base + "/subdomain", { label: "Caller routing" });
  const settings = await api(base + "/settings", { label: "Caller settings" });
  const obs = settings.observability;
  console.log("Private routes", caller.agent, "hostname off", route.enabled === false,
    "previews off", route.previews_enabled === false, "telemetry", !!obs?.enabled,
    "logs", !!obs?.logs?.enabled, "traces", !!obs?.traces?.enabled, "logpush", !!settings.logpush);
  check(privateRoute(route) && !obs?.enabled && !obs?.logs?.enabled &&
    !obs?.traces?.enabled && !settings.logpush &&
    !settings.tail_consumers?.length && !settings.streaming_tail_consumers?.length &&
    (await api(base + "/routes", { label: "Caller routes" })).length === 0 &&
    (await api("/workers/domains/records?service=" + caller.name + "&environment=production",
      { label: "Caller domains" })).length === 0, "Caller routing or telemetry");
  return settings;
}

export async function privateTrigger(api, caller) {
  const flow = await api(trigger(caller), { label: "Private trigger" });
  check(flow.name === caller.workflow && flow.script_name === caller.name &&
    flow.class_name === "PanelReview" && !flow.schedules?.length, "Unexpected trigger");
}

export function checkService(actual, expected, { allowUnreported = false } = {}) {
  const props = typeof actual?.props === "string" ? JSON.parse(actual.props) : actual?.props;
  check(actual?.name === expected.name && actual.type === "service" && actual.service === expected.service &&
    (!actual.environment || actual.environment === "production") && !actual.cross_account_grant &&
    actual.entrypoint === expected.entrypoint &&
    (isDeepStrictEqual(props, expected.props) || (allowUnreported && actual.props === undefined)),
    "Unexpected service");
  return actual.props === undefined ? "unreported" : "confirmed";
}

function serviceFor(bindings, caller, source) {
  const b = bindings?.find(b => b.name === "REVIEWS");
  console.log("Private service", source, "target", b?.service === caller.binding.service,
    "production", !b?.environment || b.environment === "production", "entrypoint", b?.entrypoint === caller.binding.entrypoint,
    "props", typeof b?.props, "exact", isDeepStrictEqual(b?.props, caller.binding.props));
  return b;
}

export async function verifyCaller(api, caller, { grant = false, workflow = true } = {}) {
  const state = await current(api, caller.name);
  const bindings = state.resources.bindings;
  const settings = await closedRoutes(api, caller);
  console.log("Private version", caller.agent, state.id, "binding count", bindings.length);
  check(bindings.length === (grant ? 3 : 2) && bindings.some(b => b.name === marker(caller).name &&
    b.type === "plain_text" && b.text === digests[caller.agent]) &&
    (!grant || bindings.some(b => b.name === "REVIEW_GRANT" && b.type === "secret_text")), "Unknown caller");
  const fromVersion = serviceFor(bindings, caller, "version");
  const active = serviceFor(settings.bindings, caller, "settings");
  const checks = [checkService(fromVersion, caller.binding, { allowUnreported: true })];
  if (active) checks.push(checkService(active, caller.binding, { allowUnreported: true }));
  if (!checks.includes("confirmed")) {
    check(active, "Missing active binding");
    const detail = await api("/workers/workers/" + caller.name + "/versions/" + state.id, { label: "Version environment" });
    check(detail.id === state.id && detail.env?.REVIEWS, "Missing binding properties");
    const env = serviceFor([{ ...detail.env.REVIEWS, name: "REVIEWS" }], caller, "environment");
    checks.push(checkService(env, caller.binding, { allowUnreported: true }));
  }
  check((await current(api, caller.name)).id === state.id, "Caller changed");
  // All three Cloudflare views can omit props. That is not proof of identity.
  // The pinned caller must pass a scoped read before writing. Both the Pi
  // entrypoint and object reject absent selectors and cross-role secrets.
  const selector = checks.includes("confirmed") ? "confirmed" : "unreported";
  console.log("Private selector metadata", caller.agent, selector);
  if (workflow) await privateTrigger(api, caller);
  return { ...state, selector };
}

export function moduleFor(caller, read = readFileSync) {
  const code = read(".wrangler/pilot/" + caller.agent + ".js");
  check(createHash("sha256").update(code).digest("hex") === digests[caller.agent], "Module changed");
  return code;
}

export async function verifyModule(api, caller) {
  const response = await api(script(caller.name) + "/content/v2", { label: "Private module" });
  const entry = response.headers.get("cf-entrypoint");
  check(!entry || entry === "caller.js", "Unexpected entrypoint");
  const entries = [...(await response.formData()).entries()];
  console.log("Private module count", entries.length, "entrypoint confirmed", entry === "caller.js");
  check(entries.length === 1 && entries[0][0] === "caller.js", "Extra or unknown module");
  const file = entries[0][1];
  const code = typeof file === "string" ? file : new Uint8Array(await file.arrayBuffer());
  moduleFor(caller, () => code);
}

async function prepare(api, caller, code, progress) {
  progress("reserve");
  // The account API reserves an undeployed Worker with both hostnames off
  // atomically. Never PUT over a name whose creation was not acknowledged.
  const fresh = await api("/workers/workers", { method: "POST", label: "Private reservation",
    body: { name: caller.name, subdomain: { enabled: false, previews_enabled: false } } });
  check(fresh.name === caller.name && fresh.id, "Unconfirmed reservation");
  const owner = await api("/workers/workers/" + caller.name, { label: "Private reservation" });
  check(owner.id === fresh.id && owner.name === caller.name && privateRoute(owner.subdomain), "Reservation changed");
  progress("upload");
  const form = new FormData();
  form.set("metadata", JSON.stringify({ main_module: "caller.js", compatibility_date: "2026-12-01",
    bindings: [marker(caller), caller.binding], observability: { enabled: false }, logpush: false }));
  form.set("caller.js", new Blob([code], { type: "application/javascript+module" }), "caller.js");
  await api(script(caller.name) + "?excludeScript=true&bindings_inherit=strict",
    { method: "PUT", body: form, label: "Private caller upload" });
}

async function finish(api, caller, progress) {
  progress("binding validation");
  const before = await verifyCaller(api, caller, { workflow: false });
  progress("module proof");
  await verifyModule(api, caller);
  check((await current(api, caller.name)).id === before.id, "Changed caller");
  console.log("Private caller verified", caller.agent, before.id, "no grant or routes");
  if (await api(trigger(caller), { absent: true, label: "Private trigger" }) !== null)
    return privateTrigger(api, caller);
  progress("register private trigger");
  check(await api(trigger(caller), { absent: true, label: "Private trigger" }) === null, "Occupied trigger");
  await api(trigger(caller), { method: "PUT", label: "Register private trigger",
    body: { script_name: caller.name, class_name: "PanelReview" } });
  await privateTrigger(api, caller);
}

export async function prepareCallers(api, mode, progress, read) {
  check(["prepare-agents", "audit-agents"].includes(mode), "Unknown action");
  progress("public archive");
  const source = await current(api, evidence.service);
  check(source.id === pilotVersions.sources && disabled(source.resources, evidence.service), "Glim changed");
  await checkPins(api, source.resources);
  if (mode === "prepare-agents") {
    const modules = callers.map(caller => moduleFor(caller, read));
    for (const [i, caller] of callers.entries()) {
      const step = p => progress(caller.agent + " " + p);
      step("inventory");
      if (await api(script(caller.name) + "/settings", { absent: true, label: "Caller name" }) === null) {
        await vacant(api, caller);
        await prepare(api, caller, modules[i], step);
      }
      await finish(api, caller, step);
    }
  }
  for (const caller of callers) {
    progress(caller.agent + " readback");
    const { id } = await verifyCaller(api, caller);
    await verifyModule(api, caller);
    check(uuid.test(id), "Unrecognized version");
    console.log("Private caller", caller.name, id, caller.workflow, "no grant, routes, subdomain or previews");
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  let phase = "settings";
  try {
    check(process.env.GITHUB_REF === "refs/heads/main", "Expected main");
    const api = client(process.env.CLOUDFLARE_ACCOUNT_ID, process.env.CLOUDFLARE_API_TOKEN);
    await prepareCallers(api, process.argv[2], p => phase = p);
  } catch {
    console.error("Pilot preparation stopped at", phase);
    process.exitCode = 1;
  }
}
