// Fixed resource names only. Keep Cloudflare responses, identity and auth out of CI logs.
import { planAccess, selectAccess } from "./access-plan.mjs";

export const worker = "rhizo-pi-cloud";
export const path = "/workers/scripts/" + worker;
export function check(ok, reason) { if (!ok) throw new Error(reason); }

export function client(account, token) {
  check(/^[0-9a-f]{32}$/.test(account) && token, "Missing Cloudflare settings");
  const base = "https://api.cloudflare.com/client/v4/accounts/" + account;
  return async function api(resource, { method = "GET", body, absent = false, label = "Cloudflare" } = {}) {
    check(resource.startsWith("/") && !resource.includes(".."), "Invalid API path");
    const result = await fetch(base + resource, {
      method, redirect: "error", signal: AbortSignal.timeout(30000),
      headers: { Authorization: "Bearer " + token, "Content-Type": "application/json",
        ...(resource.endsWith("/subdomain") ? {"Cloudflare-Workers-Script-Api-Date": "2025-08-01"} : {}) },
      body: body && JSON.stringify(body),
    });
    const data = await result.json().catch(() => ({}));
    const codes = (data.errors ?? []).map(e => e.code).filter(Number.isInteger);
    if (absent && result.status === 404 && codes.some(n => n === 10007 || n === 10090)) return null;
    if (!result.ok || !data.success) {
      console.log(label, method, "HTTP", result.status, ...codes);
      throw Error("Account operation unavailable");
    }
    if (Array.isArray(data.result) && data.result_info?.total_count > data.result.length)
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
  const challenge = await fetch("https://" + source + "/workspace/model-console", {
    redirect: "manual", headers: { Accept: "text/html" }, signal: AbortSignal.timeout(15000),
  });
  const login = new URL(challenge.headers.get("location") || "/", "https://invalid.example");
  const team = /^([a-z0-9-]+)\.cloudflareaccess\.com$/.exec(login.hostname)?.[1];
  check(challenge.status === 302 && team && login.protocol === "https:" &&
    login.pathname.startsWith("/cdn-cgi/access/login/"), "Workspace challenge unavailable");
  console.log("Baseline verified", "login matches", login.pathname.startsWith("/cdn-cgi/access/login/" + source),
    "plain identity", settings.bindings.some(b => b.name === "ADMIN_EMAIL" && b.type === "plain_text"));
  return { source, host, team };
}

export async function access(api, {source, host}, admin) {
  const apps = await api("/access/apps?per_page=50", { label: "Access inventory" });
  console.log("Inventory size", apps.length, "hosts", apps.filter(a => a.domain).length,
    "self hosted", apps.filter(a => a.type === "self_hosted").length,
    "workspace candidates", apps.filter(a => a.domain?.includes("/workspace")).length,
    "Workers domains", apps.filter(a => a.domain?.includes(".workers.dev")).length);
  for (const app of apps) {
    const targets = [app.domain, ...(app.self_hosted_domains ?? []), ...(app.destinations ?? []).map(d => d.uri)];
    const matches = targets.filter(d => d && (d.startsWith(source) || d.startsWith(host) || d.startsWith("*.")));
    const worker = app.destinations?.some(d => ["worker", "all_workers"].includes(d.type));
    if (matches.length || worker || targets.some(d => d?.includes(".workers.dev"))) {
      const paths = new Set(matches.map(d => d.startsWith("*.") ? "wildcard" : d.includes("/workspace") ?
        "workspace" : d.includes("/") ? "other path" : "root"));
      console.log("Application shape", ...paths, worker ? "Worker target" : "host",
        app.type === "self_hosted" ? "self-hosted" : "other", "overrides", !!app.destinations?.some(d => d.overrides?.length));
    }
  }
  const { app, existing } = selectAccess(apps, source, host);
  check(/^[a-f0-9-]{36}$/.test(app.id), "Invalid Access app ID");
  const resource = "/access/apps/" + app.id;
  const full = await api(resource, { label: "Access application" });
  check(full.id === app.id && full.domain === app.domain && /^[a-f0-9]{64}$/.test(full.aud), "Application changed");
  const policies = full.policies?.length && full.policies.every(p => p.include) ?
    full.policies : await api(resource + "/policies", { label: "Access policies" });
  console.log(existing ? "Dedicated application" : "Workspace baseline",
    "allow policies", policies.filter(p => p.decision === "allow").length,
    "named selectors", policies.filter(p => p.decision === "allow").flatMap(p => p.include || []).filter(r => r.email).length);
  const plan = planAccess({apps: apps.map(a => a.id === full.id ? full : a), source, host, policies, admin});
  return { ...plan, app: full, existing };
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
