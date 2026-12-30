// Use the same merge-patch version API as Wrangler versions secret. A
// version is inactive until a separate, explicit deployment at 100%.
import { createHash, randomBytes } from "node:crypto";
import { isDeepStrictEqual } from "node:util";
import { setTimeout as wait } from "node:timers/promises";
import { check, worker } from "../account.mjs";
import { board, callers, current, evidence, pins } from "./plan.mjs";
import { checkService, script } from "./prepare.mjs";

const plain = text => ({ type: "plain_text", text });
const secret = text => ({ type: "secret_text", text });
const digest = value => createHash("sha256").update(value).digest("hex");
const uuid = /^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/;

// Keep capabilities in process memory only. Each outgoing request contains
// at most one value. Neither receiver stores its callers' original secrets.
export function grants() {
  const [scout, critic, read] = Array.from({ length: 3 }, () => randomBytes(32).toString("hex"));
  check(new Set([scout, critic, read]).size === 3, "Duplicate grant");
  const { name, ...service } = evidence;
  return [
    { REVIEW_GRANT: secret(scout) }, { REVIEW_GRANT: secret(critic) },
    { RHIZO_AGENDA_EVIDENCE_SHA256: plain(digest(read)),
      RHIZO_AGENDA_EVIDENCE_POLICY: plain(JSON.stringify(pins)) },
    { [name]: service, AGENDA_EVIDENCE_GRANT: secret(read),
      AGENT_NOTEBOOK: plain(JSON.stringify({ team: board, agents: callers.map(({ agent }, i) =>
        ({ agent, sha256: digest([scout, critic][i]) })) })) },
  ];
}

export function unchanged(base, next, extra = {}) {
  const bindings = new Map(next.bindings.map(b => [b.name, b]));
  check(bindings.size === next.bindings.length && isDeepStrictEqual(base.script_runtime, next.script_runtime),
    "Runtime changed");
  for (const [name, value] of Object.entries(extra)) {
    const b = bindings.get(name);
    if (value.type === "service") {
      // Both pinned discoveries must succeed through AgendaEvidence before
      // the first write. An omitted metadata field proves no runtime scope.
      const status = checkService(b, evidence, { allowUnreported: true });
      console.log("Pilot evidence selector metadata", status);
    }
    else check(b?.type === value.type && (value.type === "secret_text" ? !b.text : b.text === value.text),
      "Incorrect verifier or capability");
    bindings.delete(name);
  }
  check(isDeepStrictEqual(bindings, new Map(base.bindings.map(b => [b.name, b]))), "Other bindings changed");
}

const latest = async ({ api, name }) => (await api(script(name) + "/versions", { label: "Version order" })).items;
const active = async target => (await current(target.api, target.name)).id;
export async function patch(target, remove = false) {
  const { api, name, base, extra } = target;
  const parent = remove ? target.candidate : base.id;
  check([worker, evidence.service, ...callers.map(c => c.name)].includes(name) &&
    uuid.test(parent) && (await latest(target))[0].id === parent, "Concurrent upload");
  check(await active(target) === parent, "Concurrent deployment");
  const env = remove ? Object.fromEntries(Object.keys(extra).map(key => [key, null])) : extra;
  const created = await api("/workers/workers/" + name + "/versions/latest", {
    method: "PATCH", label: "Version settings", body: { env, annotations: {
      "workers/message": remove ? "Close synthetic review" : "Private synthetic review" } },
  });
  check(uuid.test(created.id) && created.id !== parent, "Missing staged version");
  const [top, prior] = await latest(target);
  check(top.id === created.id && prior.id === parent, "Unexpected version ancestry");
  const candidate = await api(script(name) + "/versions/" + top.id, { label: "Staged version" });
  check(candidate.id === created.id, "Inconsistent staged version");
  unchanged(base.resources, candidate.resources, remove ? {} : extra);
  return created.id;
}

export async function publish(target, remove = false) {
  const { api, name, base, candidate, closed, extra } = target;
  const id = remove ? closed : candidate;
  const expected = remove ? candidate : base.id;
  check(uuid.test(id) && (await latest(target))[0].id === id && await active(target) === expected,
    "Deployment fence");
  await api(script(name) + "/deployments", { method: "POST", label: "Version deployment", body: {
    strategy: "percentage", versions: [{ version_id: id, percentage: 100 }],
    annotations: { "workers/message": remove ? "Close synthetic review" : "Private synthetic review" },
  } });
  let after = await current(api, name);
  // A just-accepted deployment can still show the known predecessor.
  // Retry only GETs. Refuse a different active version immediately.
  for (let i = 0; i < 6 && after.id === expected; i++) {
    await wait(1000);
    after = await current(api, name);
  }
  check(after.id === id, "Deployment not confirmed");
  unchanged(base.resources, after.resources, remove ? {} : extra);
  console.log("Pilot version", name, id, remove ? "closed" : "scoped");
}

// On a lost acknowledgement, check the actual version before touching it.
// Never redeploy an old secret, overwrite a third-party version or force.
export async function close(target) {
  if (!target.candidate) return;
  const id = await active(target);
  if (id === target.base.id || id === target.closed) return;
  check(id === target.candidate, "Unexpected version at closure");
  target.closed ??= await patch(target, true);
  await publish(target, true);
}
