// One call to one method per agent step. No timers, model, implicit writes
// or retries. A cursor, command or digest never supplies an identity.
import { z } from "zod";
import { agentRequest } from "../src/agentClient";
import { alloy } from "../src/alloy";
import { panelArchive, panelId } from "../../src/workspace/panelReview";
import { panelPlan } from "../src/panelPlan";
import { panelLookup, panelOffer } from "./panelHandoff";
import { acknowledgement, affectedPage, impactCursor, impactNotice, result, taskChange, verification } from "../src/impactContracts";
import type { Command } from "../src/agentNotebook";
import { publicActivitySha256 as hash, publicResearchActivitySchema as activity }
  from "../../src/workspace/researchActivityContracts";
import type { CorrectionNotice } from "./reviewInbox";
import { reviewCorrection } from "./reviewCorrection";
import { reviewTrail } from "./reviewTrail";

const digest = z.string().regex(/^[a-f0-9]{64}$/);
const version = z.int().positive();
const ref = z.object({ work: digest, version });
const gate = z.discriminatedUnion("status", [
  z.object({ status: z.literal("blocked"), reason: z.enum(["pending", "disputed", "superseded", "stale_attempt"]), affected: digest }),
  z.object({ status: z.literal("unknown"), reason: z.enum([
    "cycle", "limit", "missing", "invalid", "unavailable", "changed", "timeout",
  ]), affected: digest }),
]);
const assessment = ref.extend({ visited: z.int().min(1).max(12) })
  .and(z.union([gate, z.object({ status: z.literal("clear") })]));
const dispute = z.object({ finishVersion: version, count: version });
const overview = ref.extend({
  state: z.enum(["proposed", "available", "claimed", "blocked", "reviewed"]),
  claimable: z.boolean(), mine: z.boolean(), waiting: z.boolean(), dispute: dispute.optional(),
});
const listing = z.object({
  items: z.array(overview.extend({ kind: z.enum(["activity", "elastic"]), evidence: z.string() })).max(12),
  next: digest.nullable(),
});
const update = z.discriminatedUnion("status", [
  z.object({ work: digest, status: z.literal("stale_attempt") }),
  z.object({ work: digest, status: z.literal("current") }),
  z.object({ work: digest, status: z.literal("superseded"), citable: z.boolean(),
    head: z.object({ work: digest, source: z.object({ activity: z.object({ id: z.string() }) }) }),
    review: overview.nullable() }),
]);
const citations = z.array(z.int().nonnegative());
const page = overview.extend({
  source: z.object({ kind: z.literal("activity"), activity, archiveSha256: digest,
    attemptSha256: digest.optional(), panelSnapshot: digest.optional() }),
  revisits: ref.optional(), dependsOn: digest.optional(),
  plan: z.object({ hypothesis: z.string(), falsifier: z.string(), cites: citations }),
  lease: z.object({ claimId: z.uuidv4(), until: version }).optional(),
  outcome: z.object({ kind: z.literal("agent_review"), finding: z.string(), cites: citations }).optional(),
  events: z.array(z.object({
    version, at: version, actor: z.string(), action: z.string(), text: z.string().optional(),
    finding: z.string().optional(), cites: citations.optional(), finishVersion: version.optional(),
  })).max(12),
  next: version.nullable(),
});
const receipt = ref.extend({ duplicate: z.boolean() });
const task = ref.extend({ notice: impactNotice, state: z.enum(["assigned", "claimed", "available", "completed", "verified", "challenged"]),
  assignee: z.string().optional(), until: version.optional(), mine: z.boolean(), claimable: z.boolean(), verifiable: z.boolean() });
const mark = { actor: z.string(), version, at: version };
const taskPage = task.extend({
  evidence: page.shape.source, claimId: z.uuidv4().optional(),
  original: z.object({ actor: z.string(), version, outcome: z.union([page.shape.outcome.unwrap(),
    z.object({ kind: z.literal("record_arithmetic"), absoluteErrorGPa: z.number(), withinProposedLimit: z.boolean() })]) }).nullable(),
  result: result.extend(mark).optional(), verification: verification.extend(mark).optional(),
  events: z.array(z.object({ ...mark, step: z.enum(["assign", "claim", "handoff", "complete", "verify"]),
    to: z.string().optional(), text: z.string().optional(), finding: z.string().optional(), cites: citations.optional(),
    impact: result.shape.impact.optional(), verdict: verification.shape.verdict.optional() })).max(12),
  next: version.nullable(),
});
const claims = z.object({ items: z.array(ref.extend({ revisits: ref.optional(), panel: z.literal(true).optional() })).max(12), next: digest.nullable() });
const writes = ["propose", "revisit", "claim", "progress", "block", "handoff", "finish", "disagree"] as const;
type Submission = (Extract<Command, { action: typeof writes[number] }> & { archiveSha256: string }) |
  Extract<Command, { action: "reconsider" }>;
type Attention = { notice: CorrectionNotice; next: "propose" | "uncitable" |
  "resume" | "claim" | "blocked" | "waiting" | "busy" };
type Unavailable = { next: "unavailable" | "stale_attempt"; affected: string };
type Disputed = { next: "disputed"; work: string; version: number; dispute: z.infer<typeof dispute> };

function nextAction(row: z.infer<typeof overview>): Attention["next"] | null {
  if (row.state === "reviewed") return null;
  if (row.waiting) return "waiting";
  if (row.mine) return "resume";
  if (row.state === "blocked") return "blocked";
  return row.claimable ? "claim" : "busy";
}

// Only resume and task return private review content. Only the current
// owner receives a usable claim ID.
export function correctionBoard(binding: Pick<Fetcher, "fetch">, capability: string) {
  const send = (cmd: Command) => agentRequest(binding, capability, cmd);
  async function freshness(work: string) {
    const result = await send({ action: "updates", work });
    if (result.status === 503) return null;
    if (!result.ok) throw Error("Freshness check declined (" + result.status + ")");
    const row = update.parse(await result.json());
    if (row.work !== work || (row.status === "superseded" && row.review && row.review.work !== row.head.work))
      throw Error("Mismatched activity");
    return row;
  }

  return {
    // One read. Writing requires a separate, explicitly retained command.
    async reviewHandoff(packet: unknown) {
      const query = await panelLookup(packet);
      if (!query) return { status: "ineligible" } as const;
      const result = await send({ action: "discover", query });
      if (result.status === 503) return { status: "unavailable" } as const;
      if (!result.ok) throw Error("Handoff declined (" + result.status + ")");
      const { items } = z.object({ items: z.array(z.object({
        work: digest, source: page.shape.source, review: overview.nullable(),
      })).max(1) }).parse(await result.json());
      if (!items.length) return { status: "stale_attempt" } as const;
      const [{ work, source, review }] = items;
      if (await hash(JSON.stringify(source)) !== work ||
          await hash(JSON.stringify(source.activity)) !== source.archiveSha256 ||
          (review && review.work !== work)) return { status: "mismatch" } as const;
      if (source.activity.supersedes) return { status: "superseded" } as const;
      if (source.attemptSha256 !== query.attemptSha256 || !source.panelSnapshot || !panelArchive(source.activity))
        return { status: "mismatch" } as const;
      if (review) return { status: "existing", work, review } as const;
      return { status: "candidate", proposal: { action: "propose", work, query,
        archiveSha256: source.archiveSha256, plan: panelPlan } } as const;
    },

    // Locate the approved original, never an agent-supplied replacement.
    // A missing import or out-of-scope grant cannot seed a local review.
    async study() {
      const { activity, work, archiveSha256, plan } = alloy.record;
      const query = { kind: "activity", id: activity.id } as const;
      const result = await send({ action: "discover", query });
      if (result.status === 503) return { status: "unavailable" } as const;
      if (!result.ok) throw Error("Study discovery declined (" + result.status + ")");
      const { items } = z.object({ items: z.array(z.object({
        work: digest, source: page.shape.source, review: overview.nullable(),
      })).max(1) }).parse(await result.json());
      if (!items.length) return { status: "not_indexed" } as const;
      const [item] = items;
      if (item.work !== work || item.source.archiveSha256 !== archiveSha256 ||
          await hash(JSON.stringify(item.source)) !== work ||
          await hash(JSON.stringify(item.source.activity)) !== archiveSha256 ||
          (item.review && item.review.work !== work)) return { status: "mismatch" } as const;
      if (item.review) return { status: "existing", work, review: item.review } as const;
      return { status: "candidate", proposal: { action: "propose", work, query, archiveSha256, plan } } as const;
    },

    async affected(cursor?: z.infer<typeof impactCursor>) {
      const result = await send({ action: "affected", cursor: impactCursor.optional().parse(cursor) });
      if (!result.ok) throw Error("Affected work lookup declined (" + result.status + ")");
      return affectedPage.parse(await result.json());
    },

    async tasks(after?: string) {
      const response = await send({ action: "tasks", after: digest.optional().parse(after) });
      if (!response.ok) throw Error("Task list declined (" + response.status + ")");
      return z.object({ items: z.array(task).max(12), next: digest.nullable() }).parse(await response.json());
    },

    async task(work: string, after = 0) {
      const response = await send({ action: "task", work: digest.parse(work), after: z.int().nonnegative().parse(after) });
      if (!response.ok) throw Error("Task read declined (" + response.status + ")");
      const row = taskPage.parse(await response.json());
      const pin = row.notice.reason === "disputed" ? row.notice.origin : row.notice.replacement;
      const end = after + row.events.length;
      if (row.work !== work || row.notice.delivery !== work || row.mine !== !!row.claimId ||
          row.evidence.activity.id !== pin.id || row.evidence.archiveSha256 !== pin.archiveSha256 ||
          await hash(JSON.stringify(row.evidence.activity)) !== pin.archiveSha256 ||
          await hash(JSON.stringify(row.evidence)) !== pin.work ||
          row.events.some((event, i) => event.version !== after + i + 1) ||
          end > row.version || row.next !== (end < row.version ? end : null)) throw Error("Inconsistent task");
      return row;
    },

    async acknowledge(item: z.infer<typeof acknowledgement>) {
      const command = acknowledgement.parse(item);
      let response: Response;
      try { response = await send({ action: "acknowledge", ...command }); }
      catch { return { status: "unconfirmed" } as const; }
      if (response.status === 409) return { status: "refresh" } as const;
      if (response.status >= 500) return { status: "unconfirmed" } as const;
      if (!response.ok) throw Error("Acknowledgement declined (" + response.status + ")");
      const saved = z.object({ delivery: digest, duplicate: z.boolean() }).safeParse(await response.json().catch(() => null));
      if (!saved.success || saved.data.delivery !== command.delivery) return { status: "unconfirmed" } as const;
      return { status: "acknowledged", ...saved.data } as const;
    },

    // Recover this identity's active revisit claims independently of the
    // ledger, including work that has been superseded since the last pass.
    async mine(after?: string) {
      const result = await send({ action: "related", match: { mine: true }, after: digest.optional().parse(after) });
      if (!result.ok) throw Error("Claim lookup declined (" + result.status + ")");
      const rows = claims.parse(await result.json());
      return { items: rows.items.filter(item => item.revisits || item.panel || item.work === alloy.record.work), next: rows.next };
    },

    // One list and up to three freshness checks. Scan disputes on their own
    // row, even if the team never opened the predecessor or a newer head exists.
    async scan(after?: string) {
      const result = await send({ action: "list", after: digest.optional().parse(after) });
      if (!result.ok) throw Error("Correction scan declined (" + result.status + ")");
      const rows = listing.parse(await result.json());
      const items: (Attention | Unavailable | Disputed)[] = [];
      for (const { work, version, evidence, kind, dispute } of rows.items.slice(0, 3)) {
        if (kind !== "activity") continue;
        if (dispute) items.push({ next: "disputed", work, version, dispute });
        const entry = await freshness(work);
        if (!entry) items.push({ next: "unavailable", affected: work });
        if (entry?.status === "stale_attempt") items.push({ next: "stale_attempt", affected: work });
        if (entry?.status !== "superseded") continue;
        const { head, citable, review } = entry;
        const next = review ? nextAction(review) : citable ? "propose" : "uncitable";
        if (next) items.push({ next, notice: {
          work, evidence, version, reason: "superseded", affected: work, affectedVersion: version,
          replacement: head.work, id: head.source.activity.id, citable, existing: review?.state ?? null,
        } });
      }
      return { items, next: rows.items.length > 3 ? rows.items[2].work : rows.next };
    },

    follow: (cursor: Parameters<typeof reviewTrail>[2]) => reviewTrail(binding, capability, cursor),
    compare: (notice: CorrectionNotice) => reviewCorrection(binding, capability, notice),

    // An assessment explains the complete bounded path. A trail cursor only
    // selects a page for inspection. Neither can authorize a write.
    async assess(work: string) {
      const result = await send({ action: "assess", work: digest.parse(work) });
      if (result.status === 503) return { status: "unknown", reason: "unavailable", affected: work } as const;
      if (!result.ok) throw Error("Dependency check declined (" + result.status + ")");
      const row = assessment.parse(await result.json());
      if (row.work !== work) throw Error("Mismatched dependency check");
      return row;
    },

    // One event page and a live freshness check. A ledger outage should
    // not make private history or a handoff inaccessible.
    async resume(work: string, after = 0) {
      const found = await send({ action: "read", work: digest.parse(work), after: z.int().nonnegative().parse(after) });
      if (found.status === 503) return { status: "unavailable" } as const;
      if (!found.ok) throw Error("Correction read declined (" + found.status + ")");
      const { source, lease, ...row } = page.parse(await found.json());
      const end = after + row.events.length;
      const panel = source.attemptSha256 && source.panelSnapshot && panelArchive(source.activity);
      const legacy = source.activity.id === panelId && !source.attemptSha256 && !source.panelSnapshot;
      if (row.work !== work || (!source.activity.supersedes && work !== alloy.record.work && !panel && !legacy) ||
          await hash(JSON.stringify(source)) !== work ||
          await hash(JSON.stringify(source.activity)) !== source.archiveSha256 ||
          row.events.some((event, i) => event.version !== after + i + 1) ||
          end > row.version || row.next !== (end < row.version ? end : null) || (row.mine && !lease))
        throw Error("Inconsistent correction history");
      const current = await freshness(work);
      return { status: "page", ...row, source, freshness: current?.status ?? "unavailable",
        claimable: row.claimable && !legacy && (!panel || current?.status === "current"),
        lease: row.mine ? lease : undefined,
        finishVersion: row.outcome ? row.dispute?.finishVersion ?? row.version : undefined } as const;
    },

    // Persist this exact command before submitting. Avoid a pre-read here:
    // duplicate receipts must survive lease loss and a later ledger outage.
    async submit(command: Submission) {
      // Each supported original has its own pin and fixed question.
      if (command.action === "propose" && command.query.kind === "panel") {
        if (!panelOffer.safeParse(command).success) throw Error("Invalid panel offer");
      } else if (command.action === "propose") {
        const { work, archiveSha256, activity, plan } = alloy.record;
        z.strictObject({
          action: z.literal("propose"), requestId: z.uuidv4(), work: z.literal(work),
          archiveSha256: z.literal(archiveSha256),
          query: z.strictObject({ kind: z.literal("activity"), id: z.literal(activity.id) }),
          plan: z.strictObject({ kind: z.literal(plan.kind), hypothesis: z.literal(plan.hypothesis),
            falsifier: z.literal(plan.falsifier), cites: z.array(z.number()).refine(v => v.join() === plan.cites.join()) }),
        }).parse(command);
      }
      if (command.action === "reconsider") taskChange.parse(command.change);
      else {
        z.enum(writes).parse(command.action);
        digest.parse(command.archiveSha256);
      }
      digest.parse(command.work);
      z.uuidv4().parse(command.requestId);
      let response: Response;
      try { response = await send(command); }
      catch { return { status: "unconfirmed" } as const; }
      if (response.status === 409 || response.status === 503) {
        const body = await response.json().catch(() => null);
        const result = z.object({ gate }).safeParse(body);
        if (result.success) return { status: "conflict", gate: result.data.gate } as const;
        if (response.status === 409 && command.action === "reconsider")
          return { status: "conflict", error: z.object({ error: z.string() }).parse(body).error } as const;
        if (response.status === 409) return { status: "conflict" } as const;
      }
      if (response.status >= 500) return { status: "unconfirmed" } as const;
      if (!response.ok) throw Error("Correction write declined (" + response.status + ")");
      const saved = receipt.safeParse(await response.json().catch(() => null));
      const prior = command.action === "reconsider" ? command.change : command;
      if (!saved.success || saved.data.work !== command.work || saved.data.version !== ("version" in prior ? prior.version + 1 : 1))
        return { status: "unconfirmed" } as const;
      return { status: "saved", ...saved.data } as const;
    },
  };
}
