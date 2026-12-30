// Activation is separate from provisioning. Never publish while policy
// discovery, the container upload or post-deployment verification is pending.
import { setTimeout as wait } from "node:timers/promises";
import { pathToFileURL } from "node:url";
import { access, check, client, inventory, path, worker } from "./account.mjs";
import { offline, ours, route } from "./stage.mjs";

export function complete(settings, expected) {
  return ours(settings, expected) && settings.bindings.some(b => b.name === "PILOT_MODE" && b.text === "full") &&
    ["PI","ROAM","AI"].every(key => settings.bindings.some(b => b.name === key));
}

export async function challenges({host,team}, send = fetch) {
  for (const route of ["/rhizo", "/_pi-roam/sign-in/owner/", "/chord"]) {
    const response = await send("https://" + host + route, {
      redirect:"manual", headers:{Accept:"text/html"}, signal:AbortSignal.timeout(10000),
    });
    const target = new URL(response.headers.get("location") || "/", "https://invalid.example");
    if (response.status !== 302 || target.origin !== "https://" + team + ".cloudflareaccess.com" ||
        target.pathname !== "/cdn-cgi/access/login/" + host) return false;
  }
  return true;
}

export async function checkContainer(api) {
  const namespaces = await api("/workers/durable_objects/namespaces?per_page=1000", {label:"Object namespaces"});
  const hosted = namespaces.filter(n => n.script === worker && n.class === "RoamBox" &&
    !n.preview && !n.dispatch_namespace);
  check(hosted.length === 1 && /^[a-f0-9-]{32,36}$/.test(hosted[0].id), "Unknown container namespace");
  const namespace = hosted[0].id;
  const container = await api("/containers/applications/" + namespace, {label:"Roam container"});
  check(container.id === namespace && container.durable_objects?.namespace_id === namespace &&
    container.name === worker + "-roambox" && container.scheduling_policy === "durable_object",
    "Container application is not provisioned");
  check(container.configuration?.wrangler_ssh?.enabled === false &&
    !container.configuration.authorized_keys?.length && container.observability?.logs?.enabled === false &&
    !container.configuration.observability?.logs?.enabled, "Container isolation unconfirmed");
}

export async function activate(api, { dest, existing, containers, selected }, verify = challenges) {
  check(complete(existing) && containers, "Full pilot must be staged first");
  await checkContainer(api);
  const prior = await api(path + "/subdomain");
  check(prior.enabled === false && prior.previews_enabled === false, "Already routed");
  await offline(api);
  let pinned = selected.app;
  if (!selected.existing) {
    pinned = await api("/access/apps", {method:"POST",body:selected.payload,label:"Dedicated Access application"});
    check(pinned.id && pinned.domain === dest.host && pinned.aud !== selected.app.aud, "Missing dedicated application");
    console.log("Created dedicated Access policy");
  }
  const policy = await access(api, dest, selected.email);
  check(policy.existing && policy.app.domain === dest.host && policy.email === selected.email &&
    policy.app.id === pinned.id && policy.app.aud === pinned.aud, "Policy readback failed");
  const values = {
    CF_ACCESS_AUD: policy.app.aud, ADMIN_EMAIL: policy.email,
    CF_ACCESS_TEAM_DOMAIN: dest.team, PI_CLOUD_ORIGIN: "https://" + dest.host,
  };
  const secrets = Object.fromEntries(Object.entries(values).map(([name, text]) => [name, {type:"secret_text",name,text}]));
  await api(path + "/secrets-bulk", {method:"PATCH",body:{secrets},label:"Pilot identity"});
  const settings = await api(path + "/settings");
  check(complete(settings) && Object.keys(values).every(name =>
    settings.bindings.some(b => b.name === name && b.type === "secret_text")), "Pilot settings unconfirmed");
  const current = await access(api, dest, selected.email);
  check(current.existing && current.app.aud === values.CF_ACCESS_AUD && current.app.id === policy.app.id, "Policy changed");
  try {
    await route(api, true);
    for (let i = 0; i < 8; i++) {
      if (await verify(dest)) {
        console.log("Confirmed Access challenge on console, owner and socket paths");
        return;
      }
      await wait(3000);
    }
    throw Error("Access verification incomplete");
  } catch (error) {
    await route(api, false);
    console.log("Restored disabled hostname after failed verification");
    throw error;
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    const api = client(process.env.CLOUDFLARE_ACCOUNT_ID, process.env.CLOUDFLARE_API_TOKEN);
    await activate(api, await inventory(api));
  } catch { console.error("Activation incomplete. Verify routing and account permissions."); process.exitCode = 1; }
}
