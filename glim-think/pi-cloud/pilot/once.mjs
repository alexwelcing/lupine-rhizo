// A single fixed exercise. No polling schedule, no new endpoints, no external
// workflow parameters and no credentials persisted by the runner.
import { setTimeout as wait } from "node:timers/promises";
import { pathToFileURL } from "node:url";
import { access, check, client, path, target, worker, workspaceHealth } from "../account.mjs";
import { challenges, checkContainer } from "../activate.mjs";
import { offline } from "../stage.mjs";
import { phases } from "../tools/pilotSpec.ts";
import { callers, checkPins, current, disabled, evidence, pilotVersions, workspaceRevision } from "./plan.mjs";
import { moduleFor, script, verifyCaller, verifyModule } from "./prepare.mjs";
import { close, grants, patch, publish, unchanged } from "./versions.mjs";
import { handoff, receipt } from "./instances.mjs";

const approved = [
  "bc1d01db-3157-46ca-aaf8-4b971f58ded8",
  "7b02cdee-e7b7-41a4-aad4-5a433ccdde8d",
  pilotVersions.sources, pilotVersions.pi,
];

// Independent readback 52354933130. A continuation must start from the
// exact closed versions after the first handoff. Never run Scout twice.
const afterHandoff = [
  "27f17364-909b-4dab-9070-d5c7ed923056",
  "d4bd6c8f-aa15-4cdc-9d75-1b08fffaff1a",
  "d26570ea-cd16-4b00-a3ec-8848ea02bd50",
  "5ead0626-3ca7-4e53-84d6-242a650ab607",
];

export async function confirmResume(targets, cloud) {
  check(targets.length === 4 && targets.every((item, i) => item.base.id === afterHandoff[i]),
    "Unexpected active versions");
  await handoff(cloud);
}

async function protectedRoute(pi, dest, admin) {
  const selected = await access(pi, dest, admin);
  const routing = await pi(path + "/subdomain");
  check(selected.existing && routing.enabled && routing.previews_enabled === false &&
    await challenges(dest), "Operator boundary changed");
  await checkContainer(pi);
  await offline(pi);
  const health = await workspaceHealth(pi, dest);
  check(health.revision === workspaceRevision && health.status === "ok", "Workspace changed");
  console.log("Operator Access, challenges, container and workspace verified");
}

// Deploy only previously validated binding deltas. Close the notebook first,
// then the read grant. On failure still attempt to close each participant.
export async function exercise(targets, verify, invoke, progress, drain = () => wait(12_000)) {
  check(phases.reduce((n, [, , calls]) => n + calls, 0) <= 32 && targets.length === 4, "Unexpected scope");
  const extras = grants();
  let reviewed = false;
  try {
    for (const [i, item] of targets.entries()) {
      progress("stage " + item.name);
      item.extra = extras[i];
      item.candidate = await patch(item);
    }
    for (const item of targets) {
      progress("activate " + item.name);
      await publish(item);
    }
    // Prove a clean forward version is available on every target before
    // issuing the first request. Never need a forced secret rollback.
    for (const item of [...targets].reverse()) {
      progress("stage closure " + item.name);
      item.closed = await patch(item, true);
    }
    progress("verify active grants");
    await drain();
    await verify(true);
    for (const phase of phases.slice(1, 6)) {
      progress(phase[0] + " " + phase[1]);
      await invoke(phase);
    }
    reviewed = true;
  } finally {
    let failed = false;
    async function revoke(items) {
      for (const item of items) {
        try { await close(item); }
        catch { failed = true; console.error("Pilot closure requires inspection", item.name); }
      }
    }
    await revoke(targets.slice(2).reverse());
    try {
      if (reviewed && !failed) {
        await drain();
        for (const phase of phases.slice(6)) {
          progress(phase[0] + " " + phase[1]);
          await invoke(phase);
        }
      }
    } finally {
      await revoke(targets.slice(0, 2).reverse());
      check(!failed, "Incomplete closure");
    }
  }
  progress("verify closure");
  await verify(false);
}

async function run(pi, cloud, admin, mode, progress) {
  const apply = mode === "resume-agents";
  check(apply || mode === "receipts-agents" || mode === "handoff-agents", "Unexpected operation");
  const dest = await target(pi);
  await protectedRoute(pi, dest, admin);
  const targets = [];
  for (const caller of callers) {
    progress("check " + caller.agent);
    if (apply) moduleFor(caller);
    const base = await verifyCaller(cloud, caller);
    await verifyModule(cloud, caller);
    targets.push({ api: cloud, name: caller.name, base });
  }
  for (const [api, name] of [[cloud, evidence.service], [pi, worker]]) {
    progress("check " + name);
    const base = await current(api, name);
    check(disabled(base.resources, name), "Receiver already active");
    targets.push({ api, name, base });
  }
  progress("check archive and deployment pins");
  await checkPins(cloud, targets[2].base.resources);
  for (const [i, item] of targets.entries()) {
    const original = await item.api(script(item.name) + "/versions/" + approved[i], { label: "Prior version" });
    check(original.id === approved[i] && original.id !== item.base.id, "Missing distinct closed version");
    unchanged(original.resources, item.base.resources);
    console.log("Pilot readback", item.name, item.base.id, "closed");
  }
  if (apply) {
    progress("verify isolated handoff");
    await confirmResume(targets, cloud);
    const verify = async enabled => {
      await protectedRoute(pi, dest, admin);
      for (const [i, item] of targets.entries()) {
        const state = i < 2 ? await verifyCaller(cloud, callers[i], { grant: enabled }) :
          await current(item.api, item.name);
        check(state.id === (enabled ? item.candidate : item.closed), "Unrecognized version");
        unchanged(item.base.resources, state.resources, enabled ? item.extra : {});
        if (i < 2) await verifyModule(cloud, callers[i]);
        if (i === 2) await checkPins(cloud, state.resources);
      }
    };
    await exercise(targets, verify, phase => receipt(cloud, phase, true), progress);
  } else {
    if (mode === "handoff-agents") {
      progress("verify isolated handoff");
      await handoff(cloud);
      console.log("Pilot verified one Scout handoff, 7 calls, no Critic instance, no active grants");
      return;
    }
    for (const phase of phases) await receipt(cloud, phase);
  }
  console.log("Pilot verified 29 calls, 6 events, 2 denied after closure, public hashes unchanged");
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  let phase = "private preflight";
  try {
    const { GITHUB_REF, CLOUDFLARE_ACCOUNT_ID: account, CLOUDFLARE_API_TOKEN: cloud, PI_TOKEN, RHIZO_PI_ADMIN } = process.env;
    check(GITHUB_REF === "refs/heads/main", "Expected main");
    await run(client(account, PI_TOKEN), client(account, cloud), RHIZO_PI_ADMIN, process.argv[2],
      value => { phase = value; console.log("Pilot step", value); });
  } catch (error) {
    const reasons = ["Deployment fence", "Concurrent upload", "Concurrent deployment", "Unexpected version ancestry",
      "Missing staged version", "Inconsistent staged version", "Other bindings changed", "Runtime changed",
      "Incorrect verifier or capability", "Unexpected service", "Deployment not confirmed", "Already invoked",
      "Incomplete closure", "Receipt mismatch", "Unexpected instance", "Private phase incomplete", "Missing receipt",
      "Unrecognized version", "Unexpected active versions"];
    console.error("Pilot run stopped at", phase, reasons.includes(error?.message) ? error.message : "unconfirmed");
    process.exitCode = 1;
  }
}
