// No deploy, invocation, credential creation or private data reads here.
import { pathToFileURL } from "node:url";
import { soleVersion } from "../../scripts/release-model-console.mjs";
import { check, client, worker } from "../account.mjs";
import { complete } from "../activate.mjs";

export const board = "public-pilot-v1";
export const callers = ["scout", "critic"].map(agent => ({
  agent, name: "rhizo-review-" + agent, workflow: "rhizo-review-" + agent + "-once",
  binding: { name: "REVIEWS", type: "service", service: worker,
    entrypoint: "AgentNotebook", props: { team: board, agent } },
}));
export const evidence = { name: "AGENDA_EVIDENCE", type: "service", service: "glim-think-v1",
  entrypoint: "AgendaEvidence", props: { scope: "agenda-review-v1" } };
export const pins = {
  kind: "pinned", activityId: "common-error-20261006", versions: [
    { id: "common-error-20261006-completed-v1", sha256: "213c8f1da5a965942d1c4c0374563409b16995a76a2fe5a4b15641121d13649f" },
    { id: "common-error-20261006-completed-v2", sha256: "4f285911691c6ad5f20d5deb485cb7f565b853010611fdfe1b235cd84b41a292" },
  ],
};
export const piRevision = "34370e642845d121265c4a7cc491272600544cf7";
export const workspaceRevision = "5a804a45ac132a6ea3309d1de7b5623f094426b3";

export async function current(api, name) {
  const base = "/workers/scripts/" + name;
  const id = soleVersion((await api(base + "/deployments", { label: "Deployments" })).deployments[0]);
  const version = await api(base + "/versions/" + id, { label: "Active version" });
  const { resources } = version;
  check(version.id === id && resources?.script_runtime &&
    new Set(resources.bindings.map(b => b.name)).size === resources.bindings.length, "Unexpected version");
  return { id, resources };
}

export function disabled(resources, name) {
  const { bindings } = resources;
  if (name === worker) return complete(resources, piRevision) && !bindings.some(b => b.type === "service");
  return name === evidence.service &&
    bindings.some(b => b.name === "COMMIT_SHA" && b.type === "plain_text" && b.text === workspaceRevision) &&
    !bindings.some(b => b.name.startsWith("RHIZO_AGENDA_EVIDENCE") ||
      (b.name === "RHIZO_EVAL_CAPTURE" && (b.type !== "plain_text" || b.text !== "0")));
}

export async function checkPins(api, resources) {
  const ledger = resources.bindings.find(b => b.name === "LEDGER" && b.type === "d1");
  check(/^[0-9a-f-]{36}$/.test(ledger?.id), "Missing ledger");
  // D1 uses POST even for SELECT. Only read the lineage metadata, with
  // one extra row so a newer head or an unexpected fork blocks this pilot.
  const result = await api("/d1/database/" + ledger.id + "/query", { label: "Public pins",
    method: "POST", body: { sql: `SELECT id, supersedes_id, payload_sha256
      FROM public_research_activity WHERE activity_id = ? ORDER BY reviewed_at, id LIMIT 3`,
    params: [pins.activityId] } });
  const rows = result[0]?.results;
  check(result.length === 1 && result[0].success && result[0].meta?.changes === 0 &&
    rows?.length === 2 && pins.versions.every(({ id, sha256 }, i) => rows[i].id === id &&
      rows[i].payload_sha256 === sha256 && rows[i].supersedes_id === (pins.versions[i - 1]?.id ?? null)),
    "Archive pair mismatch");
}

export async function vacant(api, caller) {
  check(await api("/workers/scripts/" + caller.name + "/settings", {
    absent: true, label: "Caller name" }) === null, "Caller name occupied");
  check(await api("/workflows/" + caller.workflow, {
    absent: true, label: "Private trigger" }) === null, "Workflow name occupied");
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  let phase = "settings";
  try {
    check(process.env.GITHUB_REF === "refs/heads/main", "Expected main");
    const api = client(process.env.CLOUDFLARE_ACCOUNT_ID, process.env.CLOUDFLARE_API_TOKEN);
    const mode = process.argv[2];
    check(["pi", "sources"].includes(mode), "Unexpected inspection");
    const name = mode === "pi" ? worker : evidence.service;
    phase = "active version";
    const { id, resources } = await current(api, name);
    phase = "disabled predecessor";
    check(disabled(resources, name), "Unexpected predecessor");
    console.log("Pilot preflight", mode, "version", id, "disabled");
    if (mode === "sources") {
      phase = "public pins";
      await checkPins(api, resources);
      console.log("Pilot preflight verified both archived hashes and exact lineage");
      for (const caller of callers) {
        phase = caller.agent;
        await vacant(api, caller);
        console.log("Pilot preflight", caller.agent, "Worker and private Workflow names vacant");
      }
    }
  } catch {
    console.error("Pilot inspection stopped at", phase);
    process.exitCode = 1;
  }
}
