import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, writeFileSync, unlinkSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { resolve, join } from "node:path";
import { pathToFileURL } from "node:url";
import { setTimeout as wait } from "node:timers/promises";
import { check, client, path, target, worker } from "./account.mjs";

export const previous = "471def23371182cb320e1295676262cd5700b0c7";
export const revision = "537e6afca0622e0916a687cfaeb1adf167e0bcca";

export async function route(api, enabled) {
  await api(path + "/subdomain", { method:"POST", body:{enabled, previews_enabled:false}, label:"Pilot hostname" });
  const read = () => api(path + "/subdomain", {label:"Pilot route status"});
  let current = await read();
  // One close can briefly read back as still enabled. Never retry the POST,
  // an activation, an API error, or a response with unknown preview state.
  for (const delay of [500, 1500]) {
    if (enabled !== false || current.enabled !== true || current.previews_enabled !== false) break;
    console.log("Waiting for private hostname closure");
    await wait(delay);
    current = await read();
  }
  check(current.enabled === enabled && current.previews_enabled === false, "Unexpected hostname state");
}

export async function offline(api) {
  const [routes, domains] = await Promise.all([
    api(path + "/routes", {label:"Worker routes"}),
    api("/workers/domains/records?service=" + worker + "&environment=production", {label:"Custom domains"}),
  ]);
  check(routes.length === 0 && domains.length === 0, "Route conflict");
}

export function upload({account, token, containers}) {
  const config = JSON.parse(readFileSync("wrangler.jsonc", "utf8"));
  check(!config.services?.length && !config.vars, "Unexpected pilot service or settings");
  check(config.name === worker && config.workers_dev === false && config.preview_urls === false &&
    !config.routes && !config.route && config.containers.length === 1 && config.containers[0].class_name === "RoamBox",
    "Unexpected Worker target");
  check(!config.federated_credentials?.length && !config.oidc_tokens?.length &&
    !config.containers[0].images.base.build_vars, "Google profile must remain off");
  if (!containers) delete config.containers;
  const temp = mkdtempSync(join(tmpdir(), "rhizo-release-"));
  const manifest = ".pi-stage.json";
  writeFileSync(manifest, JSON.stringify(config), { flag:"wx", mode:0o600 });
  try {
    const env = { HOME:temp, DOCKER_CONFIG:join(temp, ".docker"), PATH:process.env.PATH, CI:"true",
      WRANGLER_SEND_METRICS:"false", WRANGLER_LOG_SANITIZE:"true", WRANGLER_HIDE_BANNER:"true",
      CLOUDFLARE_ACCOUNT_ID:account, CLOUDFLARE_API_TOKEN:token };
    for (const key of ["NODE_EXTRA_CA_CERTS", "HTTPS_PROXY", "HTTP_PROXY", "NO_PROXY", "NODE_USE_ENV_PROXY"]) {
      if (process.env[key]) env[key] = process.env[key];
    }
    const result = spawnSync(resolve("node_modules/.bin/wrangler"), ["deploy","--config",manifest,
      "--var","PILOT_REVISION:" + revision,
      "--var","PILOT_MODE:" + (containers ? "full" : "storage")], {
      encoding: "utf8", timeout: 540000, env, maxBuffer: 16 * 1024 * 1024,
    });
    if (result.status) {
      const output = result.stdout + result.stderr;
      const codes = output.match(/\[code: \d+\]/g) ?? [];
      const phase = ["upload", "migration", "registry", "container", "permission", "authentication", "build"]
        .filter(word => output.toLowerCase().includes(word));
      console.error("Wrangler declined deployment", ...phase, ...codes);
    }
    return result.status === 0;
  } finally {
    unlinkSync(manifest);
    rmSync(temp, { recursive:true, force:true });
  }
}

export function ours(settings, expected = revision) {
  const bindings = settings?.bindings;
  return bindings?.some(b => b.name === "PILOT_REVISION" && b.text === expected) &&
    !bindings.some(b => b.type === "service" || b.type === "oidc_token" || b.type?.startsWith("federated_credential") ||
      b.name?.startsWith("PI_GOOGLE_") || ["GOOGLE_API_KEY", "GEMINI_API_KEY",
        "AGENT_NOTEBOOK", "AGENDA_EVIDENCE", "AGENDA_EVIDENCE_GRANT"].includes(b.name));
}

export async function stage(api, deploy) {
  await target(api);
  const existing = await api(path + "/settings", {absent:true, label:"Pilot settings"});
  if (existing) {
    check(ours(existing) || ours(existing, previous), "Occupied Worker name");
    const before = await api(path + "/subdomain", {label:"Pilot route status"});
    check(before.enabled === false && before.previews_enabled === false, "Refusing a routed Worker");
    await offline(api);
  }
  const containers = await api("/containers/me", {label:"Containers"}).then(() => true, () => false);
  console.log(containers ? "Staging Worker with container" : "Container permission unavailable. Staging Worker and storage only.");
  if (existing && !containers) throw Error("Container access required to advance staged pilot");
  let deployed = false;
  try { deployed = await deploy(containers); }
  finally {
    const after = await api(path + "/settings", {absent:true, label:"Pilot inspection"});
    check(ours(after), "No staged pilot");
    await route(api, false);
    await offline(api);
    console.log("Confirmed workers.dev and previews disabled, no routes or custom domains");
    check(["PI","ROAM","AI"].every(name => after.bindings.some(b => b.name === name)), "Incomplete bindings");
  }
  check(deployed, "Deployment incomplete");
  console.log(containers ? "Worker and container staged privately" : "Worker and both Durable Objects staged privately");
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const { CLOUDFLARE_ACCOUNT_ID: account, CLOUDFLARE_API_TOKEN: token } = process.env;
  try { await stage(client(account, token), containers => upload({account, token, containers})); }
  catch { console.error("Staging did not complete. Check safe status messages above."); process.exitCode = 1; }
}
