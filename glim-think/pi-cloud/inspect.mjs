import { access, check, client, path, target, workspaceHealth } from "./account.mjs";
import { challenges, checkContainer, complete } from "./activate.mjs";
import { offline, ours, previous, revision } from "./stage.mjs";
import { servingVersion } from "./upgrade.mjs";
try {
  const api = client(process.env.CLOUDFLARE_ACCOUNT_ID, process.env.CLOUDFLARE_API_TOKEN);
  const dest = await target(api);
  const settings = await api(path + "/settings", {absent:true, label:"Worker name"});
  const pinned = [previous, revision].find(value => ours(settings, value));
  console.log("Pilot revision", pinned || (settings ? "unrecognized" : "absent"));
  let active = false;
  if (settings) {
    const routing = await api(path + "/subdomain");
    console.log("Hostname enabled", routing.enabled === true, "previews disabled", routing.previews_enabled === false);
    if (routing.enabled) {
      active = true;
      check(await challenges(dest), "Missing challenge");
      console.log("Confirmed Access challenge on console, owner and socket paths");
      check(pinned && complete(settings, pinned) && routing.previews_enabled === false, "Unexpected active pilot");
      await servingVersion(api, pinned);
      await offline(api);
    }
  }
  const selected = await access(api, dest, process.env.RHIZO_PI_ADMIN);
  if (process.argv[2] === "require-active") check(active && pinned === revision, "Missing active pilot");
  check(!active || selected.existing, "Missing dedicated policy");
  console.log("Named operator plan verified");
  await api("/containers/me", {label:"Containers"});
  if (pinned && complete(settings, pinned)) {
    await checkContainer(api);
    console.log("Verified container isolation");
    const workspace = await workspaceHealth(api, dest);
    console.log("Workspace revision verified", workspace.revision, "health", workspace.status);
    console.log("Agent notebook and evidence grants absent");
    console.log("Google provider settings and federated bindings absent");
  }
} catch (error) {
  console.error(["No visible Access applications", "Access application or operator policy requires review"].includes(error.message) ? error.message : "Preflight incomplete");
  process.exitCode = 1;
}
