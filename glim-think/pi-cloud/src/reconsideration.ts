// One side review per delivery in the same team object. A task can never
// satisfy a prerequisite, replace a finding or advance the source review.
import type { z } from "zod";
import type { Access, Command, Review } from "./agentNotebook";
import { notice, type Head } from "./affectedWork";
import { limit, lineage, observe, readiness } from "./decisionGate";
import { impactNotice, leaseMs, type result, type verification } from "./impactContracts";
import { deny, json } from "./common";

type Write = Extract<Command, { action: "reconsider" }>;
type Mark = { actor: string; version: number; at: number };
type Task = {
  work: string; version: number; notice: z.infer<typeof impactNotice>;
  evidence: Awaited<ReturnType<Head>>["source"];
  original: { actor: string; version: number; outcome: Review["outcome"] } | null;
  reservation?: { actor: string; authority: string; until: number; claimId?: string };
  result?: Mark & z.infer<typeof result>;
  reviewerGrant?: string;
  verification?: Mark & z.infer<typeof verification>;
};
const key = (work: string) => "reconsider:" + work;
const event = (work: string, version: number) => "recheck:" + work + ":" + String(version).padStart(16, "0");
const conflict = (error: string) => json({ error }, 409);
const size = 12;

function status(task: Task, access: Access, now: number) {
  const { work, version, notice, reservation, result, verification } = task;
  const valid = reservation && reservation.until > now && access.agents.get(reservation.actor) === reservation.authority;
  const assigned = valid && reservation.actor === access.actor;
  return { work, version, notice, state: verification ? (verification.verdict === "agree" ? "verified" : "challenged") :
    result ? "completed" : !valid ? "available" : reservation.claimId ? "claimed" : "assigned",
    assignee: valid ? reservation.actor : undefined, until: valid ? reservation.until : undefined,
    mine: !!(assigned && reservation.claimId), claimable: !result && (!valid || (assigned && !reservation.claimId)),
    verifiable: !!result && !verification && result.actor !== access.actor && task.reviewerGrant !== access.authority };
}

export function readTasks(storage: DurableObjectStorage, access: Access,
    cmd: Extract<Command, { action: "tasks" | "task" }>) {
  const now = Date.now();
  if (cmd.action === "tasks") {
    const rows = [...storage.kv.list<Task>({ prefix: "reconsider:", limit: size + 1,
      ...(cmd.after && { startAfter: key(cmd.after) }) })];
    const items = rows.slice(0, size).map(([, task]) => status(task, access, now));
    return json({ items, next: rows.length > size ? items.at(-1)!.work : null });
  }
  const task = storage.kv.get<Task>(key(cmd.work));
  if (!task) return deny(404);
  const after = cmd.after ?? 0;
  if (after > task.version) return deny(400);
  const page = status(task, access, now);
  const events = [...storage.kv.list({ prefix: "recheck:" + cmd.work + ":",
    startAfter: event(cmd.work, after), limit: size })].map(([, item]) => item);
  const last = after + events.length;
  return json({ ...page, evidence: task.evidence, original: task.original, result: task.result,
    verification: task.verification, claimId: page.mine ? task.reservation?.claimId : undefined,
    events, next: last < task.version ? last : null });
}

function check(task: Task | undefined, change: Write["change"], access: Access, now: number) {
  if ("to" in change && !access.agents.has(change.to)) return deny(400);
  if (change.step === "assign") return task ? conflict("task_exists") : undefined;
  if (!task || task.version !== change.version) return conflict("stale_task");
  const state = status(task, access, now);
  if (change.step === "claim") return state.claimable ? undefined : conflict("unavailable");
  if (change.step === "verify") {
    if (!state.verifiable) return conflict("independent_review_required");
  } else {
    if (!state.mine || task.reservation?.claimId !== change.claimId) return conflict("claim_required");
    if (change.step === "handoff") return change.to === access.actor ? deny(400) : undefined;
    if ((change.impact === "no_prior_finding") !== !task.original) return deny(400);
  }
  if (change.cites.some(index => index >= task.evidence.activity.sources.length)) return deny(400);
}

// Acquire no lock over Glim. Return a synchronous local mutation to the
// notebook's existing receipt transaction. Only handoff is possible offline.
export async function prepareTask(storage: DurableObjectStorage, access: Access, cmd: Write, head: Head,
    load: (id: string) => Review | undefined, reviewEvent: (work: string, version: number) => string) {
  const { change, work } = cmd;
  const current = () => storage.kv.get<Task>(key(work));
  const before = current();
  const failure = check(before, change, access, Date.now());
  if (failure) return () => failure;
  const item = change.step === "assign" ? change.notice : before!.notice;
  if (item.delivery !== work) return () => conflict("invalid_notice");
  const { distance, origin } = item;
  // Only the named cause can be under reconsideration. Every other link
  // retains the normal gate, including readiness and live source checks.
  const path = () => {
    const root = load(item.work);
    if (!root || root.work !== item.work) return;
    return lineage(root, load, limit, row => row.work === origin.work ? undefined : readiness(root, row));
  };
  let verify: Awaited<ReturnType<typeof observe>> | undefined;
  let evidence: Task["evidence"] | undefined;
  let invalid: string | undefined;
  if (change.step !== "handoff") {
    const prior = path();
    if (!prior || prior.issue?.reason === "limit" || distance >= limit)
      return () => conflict("unsafe_path");
    if (prior.issue) return () => json({ error: "prerequisite", gate: prior.issue },
      prior.issue?.status === "unknown" ? 503 : 409);
    const root = prior.rows[0], row = prior.rows[distance];
    if (row?.work !== origin.work || row.source.kind !== "activity") return () => conflict("invalid_notice");
    verify = await observe(prior, async link => {
      if (link.source.kind !== "activity") return true;
      const latest = await head(link.source);
      if (link.work !== origin.work) return latest.work === link.work;
      if (item.reason === "disputed" && latest.work !== origin.work) return false;
      if (item.reason === "superseded" && latest.work !== item.replacement.work) return false;
      const observed = await notice({ root, row, distance }, item.reason, async () => latest);
      if (!latest.source.activity.sources.length) invalid = "uncitable";
      else if (observed?.delivery !== work ||
          (change.step === "assign" && JSON.stringify(impactNotice.parse(observed)) !== JSON.stringify(item)))
        invalid = "notice_changed";
      if (invalid) return false;
      evidence = latest.source;
      return true;
    }, true);
  }
  return () => {
    const now = Date.now();
    let task = current();
    const refused = check(task, change, access, now);
    if (refused) return refused;
    if (invalid) return conflict(invalid);
    if (verify) {
      const latest = path();
      if (!latest) return conflict("unsafe_path");
      const issue = verify(latest);
      if (issue) return json({ error: "evidence_changed", gate: issue }, issue.status === "unknown" ? 503 : 409);
      if (!evidence) return conflict("invalid_notice");
      const root = latest.rows[0];
      if (!task) {
        const version = root.sensitivity?.finishVersion ?? root.version;
        const finish = root.state === "reviewed" ?
          storage.kv.get<{ action: string; actor: string }>(reviewEvent(root.work, version)) : null;
        if (root.state === "reviewed" && (finish?.action !== "finish" || !finish.actor)) return conflict("missing_finish");
        task = { work, version: 0, notice: item, evidence,
          original: finish ? { actor: finish.actor, version, outcome: root.outcome } : null };
      } else if ((root.state === "reviewed") !== !!task.original || evidence.archiveSha256 !== task.evidence.archiveSha256)
        return conflict("evidence_changed");
    }
    if (!task) return conflict("stale_task");
    const mark = { actor: access.actor, version: ++task.version, at: now };
    // Do not include request IDs, grants or claim tokens in team history.
    const { step } = change;
    let entry: object;
    if (step === "assign" || step === "handoff") {
      task.reservation = { actor: change.to, authority: access.agents.get(change.to)!, until: now + leaseMs };
      entry = { to: change.to, ...(step === "handoff" && { text: change.text }) };
    } else if (step === "claim") {
      task.reservation = { actor: access.actor, authority: access.authority, until: now + leaseMs, claimId: cmd.requestId };
      entry = {};
    } else if (step === "complete") {
      delete task.reservation;
      task.reviewerGrant = access.authority;
      task.result = { ...mark, impact: change.impact, finding: change.finding, cites: change.cites };
      entry = task.result;
    } else {
      task.verification = { ...mark, verdict: change.verdict, finding: change.finding, cites: change.cites };
      entry = task.verification;
    }
    storage.kv.put(event(work, task.version), { ...mark, step, ...entry });
    storage.kv.put(key(work), task);
    return task.version;
  };
}
