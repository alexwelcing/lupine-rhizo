// Fixed resource names only. Keep Cloudflare responses, identity and auth out of CI logs.
import { planAccess, selectAccess, verifyRestrictions } from "./access-plan.mjs";
import { setTimeout as wait } from "node:timers/promises";

export const worker = "rhizo-pi-cloud";
export const path = "/workers/scripts/" + worker;
export function check(ok, reason) { if (!ok) throw new Error(reason); }

export function client(account, token) {
  check(/^[0-9a-f]{32}$/.test(account) && token, "Missing Cloudflare settings");
  const base = "https://api.cloudflare.com/client/v4/accounts/" + account;
  // Keep the release bounded even if several consecutive Access reads fail.
  let remaining = 3;
  return async function api(resource, { method = "GET", body, absent = false, label = "Cloudflare" } = {}) {
    check(resource.startsWith("/") && !resource.includes(".."), "Invalid API path");
    const multipart = body instanceof FormData;
    const merge = resource.endsWith("/secrets-bulk") || resource.endsWith("/versions/latest");
    const send = () => fetch(base + resource, {
      method, redirect: "error", signal: AbortSignal.timeout(30000),
      headers: { Authorization: "Bearer " + token,
        ...(!multipart && { "Content-Type": merge ? "application/merge-patch+json" : "application/json" }),
        ...(resource.endsWith("/subdomain") ? {"Cloudflare-Workers-Script-Api-Date": "2025-08-01"} : {}) },
      body: multipart ? body : body && JSON.stringify(body),
    });
    let result = await send();
    const accessRead = method === "GET" && body === undefined &&
      /^\/access\/apps(?:\?per_page=50|\/[a-f0-9-]{36}(?:\/policies)?)$/.test(resource);
    for (let n = 1; accessRead && n <= 2 && remaining && [502, 503, 504].includes(result.status); n++) {
      remaining--;
      console.log("Access read temporarily unavailable", result.status, "retry", n);
      await result.body?.cancel();
      await wait(n * 1000);
      result = await send();
    }
    if (result.ok && /^\/workers\/scripts\/rhizo-review-(scout|critic)\/content\/v2$/.test(resource))
      return result;
    const data = await result.json().catch(() => ({}));
    const codes = (data.errors ?? []).map(e => e.code).filter(Number.isInteger);
    if (absent && result.status === 404 && codes.length === 1 &&
        (resource.startsWith("/workflows/") ? codes[0] === 10200 : [10007, 10090].includes(codes[0]))) return null;
    if (!result.ok || !data.success) {
      console.log(label, method, "HTTP", result.status, ...codes);
      throw Error("Account operation unavailable");
    }
    const info = data.result_info;
    if (Array.isArray(data.result) && (info?.total_count > data.result.length ||
        info?.total_pages > 1 || info?.cursors?.after || info?.cursor))
      throw Error("Incomplete account inventory");
    return data.result;
  };
}

export async function target(api) {
  const { subdomain } = await api("/workers/subdomain", {label: "Worker subdomain"});
  check(/^[a-z0-9-]{1,63}$/.test(subdomain), "Unexpected account subdomain");
  const source = "glim-think-v1." + subdomain + ".workers.dev";
  const host = worker + "." + subdomain + ".workers.dev";
  const settings = await api("/workers/scripts/glim-think-v1/settings", {label: "Workspace"});
  check(["ADMIN_EMAIL", "CF_ACCESS_TEAM_DOMAIN", "CF_ACCESS_AUD", "AI"].every(
    key => settings.bindings?.some(binding => binding.name === key)), "Missing workspace identity bindings");
  check(!settings.bindings.some(b => b.name === "RHIZO_AGENDA_EVIDENCE_SHA256"), "Unexpected evidence grant");
  const challenge = await fetch("https://" + source + "/workspace/model-console", {
    redirect: "manual", headers: { Accept: "text/html" }, signal: AbortSignal.timeout(15000),
  });
  const login = new URL(challenge.headers.get("location") || "/", "https://invalid.example");
  const team = /^([a-z0-9-]+)\.cloudflareaccess\.com$/.exec(login.hostname)?.[1];
  check(challenge.status === 302 && team && login.protocol === "https:" &&
    login.pathname === "/cdn-cgi/access/login/" + source, "Workspace challenge unavailable");
  return { source, host, team };
}

// Read-only inspection. Return only the public revision and coarse health.
export async function workspaceHealth(api, dest, send = fetch) {
  const settings = await api("/workers/scripts/glim-think-v1/settings", {label:"Workspace revision"});
  const pin = settings.bindings?.find(b => b.name === "COMMIT_SHA" && b.type === "plain_text")?.text;
  check(/^[a-f0-9]{40}$/.test(pin), "Missing workspace revision");
  const response = await send("https://" + dest.source + "/health?check=" + Date.now(), {
    redirect:"error", headers:{ Accept:"application/json" }, signal:AbortSignal.timeout(15000),
  });
  const data = response.ok && await response.json();
  check(data.commit_sha === pin && ["ok","degraded"].includes(data.status), "Workspace read-back mismatch");
  return { revision: pin, status: data.status };
}

async function details(api, app) {
  check(/^[a-f0-9-]{36}$/.test(app.id), "Invalid Access app ID");
  const resource = "/access/apps/" + app.id;
  const full = await api(resource, { label: "Access application" });
  check(full.id === app.id && full.domain === app.domain && /^[a-f0-9]{64}$/.test(full.aud), "Application changed");
  const policies = await api(resource + "/policies", { label: "Access policies" });
  return { app: full, policies };
}

export async function access(api, {source, host}, admin) {
  const apps = await api("/access/apps?per_page=50", { label: "Access inventory" });
  check(apps.length > 0, "No visible Access applications");
  const { app, existing } = selectAccess(apps, source, host);
  // The operator must still be eligible in the workspace, even on retries
  // and when a deployment secret narrows a multi-user policy.
  const baseline = existing ? apps.filter(candidate => candidate.id !== app.id) : apps;
  const original = selectAccess(baseline, source, host);
  check(!original.existing, "Missing independent Access policy");
  const workspace = await details(api, original.app);
  const inventory = baseline.map(a => a.id === workspace.app.id ? workspace.app : a);
  const plan = planAccess({apps: inventory, source, host, policies: workspace.policies, admin});
  check(plan.payload, "Missing independent operator plan");
  if (!existing) return { ...plan, ...workspace, existing };
  const pilot = await details(api, app);
  check(pilot.app.aud !== workspace.app.aud, "Reused audience");
  const verified = planAccess({apps:[...inventory, pilot.app], source, host,
    policies:pilot.policies, admin:plan.email});
  check(verified.payload === null, "Missing dedicated application");
  verifyRestrictions(plan.payload, pilot.app, pilot.policies[0]);
  return { ...verified, ...pilot, existing };
}

export async function inventory(api) {
  const dest = await target(api);
  const existing = await api(path + "/settings", { absent: true, label: "Worker name" });
  const containers = await api("/containers/me", {label: "Containers"}).then(() => true, () => false);
  console.log("Worker", existing ? "present" : "absent", "Containers", containers ? "readable" : "unavailable");
  const selected = await access(api, dest, process.env.RHIZO_PI_ADMIN);
  console.log("Named operator plan verified");
  return {dest, existing, containers, selected};
}
