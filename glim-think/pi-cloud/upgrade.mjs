// Only upgrade the known, already active private pilot. Never let a failed
// preflight close the hostname or fall back to a storage-only deployment.
import { pathToFileURL } from "node:url";
import { check, client, inventory, path, worker } from "./account.mjs";
import { current } from "./pilot/plan.mjs";
import { activate, challenges, checkContainer, complete } from "./activate.mjs";
import { offline, previous, revision, route, stage, upload } from "./stage.mjs";

// Script settings alone don't establish which version is serving traffic.
export async function servingVersion(api, expected) {
  const { id, resources } = await current(api, worker);
  check(complete(resources, expected), "Unexpected serving revision or bindings");
  console.log("Active private Worker version", id, "100% revision", expected);
}

export async function upgrade(api, deploy, verify = challenges) {
  const before = await inventory(api);
  check(before.containers && before.selected.existing && complete(before.existing, previous),
    "Expected a running previous release");
  await checkContainer(api);
  await offline(api);
  const routing = await api(path + "/subdomain");
  check(routing.enabled === true && routing.previews_enabled === false && await verify(before.dest),
    "Private hostname unconfirmed");
  await servingVersion(api, previous);
  await route(api, false);
  await stage(api, full => {
    check(full, "Container permission lost");
    return deploy();
  });
  const staged = await inventory(api);
  check(staged.selected.existing && staged.selected.app.id === before.selected.app.id &&
    staged.selected.app.aud === before.selected.app.aud && staged.selected.email === before.selected.email,
    "Operator policy changed");
  await activate(api, staged, verify);
  console.log("Verified active private pilot revision", revision);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const { CLOUDFLARE_ACCOUNT_ID: account, CLOUDFLARE_API_TOKEN: token } = process.env;
  try {
    await upgrade(client(account, token), () => upload({account,token,containers:true}));
  } catch {
    console.error("Upgrade incomplete. Inspect routing and staged revision before resuming.");
    process.exitCode = 1;
  }
}
