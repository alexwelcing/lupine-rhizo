// On-demand scan for an authorized agent Worker. No polling, claims or
// inference. Return IDs only where a consumer needs to open a private review.
import { z } from "zod";
import { agentRequest } from "../src/agentClient";

const digest = z.string().regex(/^[a-f0-9]{64}$/);
const item = z.object({
  work: digest, version: z.int().positive(), kind: z.enum(["elastic", "activity"]),
  evidence: z.string(), state: z.enum(["proposed", "claimed", "available", "blocked", "reviewed"]),
  claimable: z.boolean(), mine: z.boolean().optional(), dependsOn: digest.optional(),
});
const page = z.object({ items: z.array(item).max(12), next: digest.nullable() });
const update = z.discriminatedUnion("status", [
  z.object({ work: digest, status: z.literal("stale_attempt") }),
  z.object({ work: digest, status: z.literal("current") }),
  z.object({ work: digest, status: z.literal("superseded"), citable: z.boolean(),
    head: z.object({ work: digest, source: z.object({ activity: z.object({ id: z.string() }) }) }),
    review: item.nullable() }),
]);
type Item = z.infer<typeof item>;
type Alert = { reason: "unavailable" | "stale_attempt"; affected: string } |
  { reason: "superseded"; affected: string; affectedVersion: number; replacement: string; id: string;
    citable: boolean; existing: Item["state"] | null };
type Notice = Pick<Item, "work" | "version" | "evidence"> & (Alert |
  { reason: "handoff" | "blocked" | "reclaim" | "proposed" | "resume" });
export type CorrectionNotice = Extract<Notice, { reason: "superseded" }>;

// Three candidates per pass. At most one list, three activity checks,
// three prerequisite reads and three prerequisite checks. No recursive walk.
export async function reviewInbox(binding: Pick<Fetcher, "fetch">, capability: string, after?: string) {
  const response = await agentRequest(binding, capability, { action: "list", after });
  if (!response.ok) throw Error("Notebook list failed (" + response.status + ")");
  const { items, next } = page.parse(await response.json());
  const seen = new Map(items.map(row => [row.work, row]));
  const alerts = new Map<string, Alert | null>();
  function unavailable(work: string): Alert {
    const alert: Alert = { reason: "unavailable", affected: work };
    alerts.set(work, alert);
    return alert;
  }

  async function check(work: string): Promise<Alert | null> {
    if (alerts.has(work)) return alerts.get(work)!;
    let row = seen.get(work);
    if (!row) {
      const result = await agentRequest(binding, capability, { action: "read", work });
      if (result.status === 503) return unavailable(work);
      if (!result.ok) throw Error("Prerequisite read failed (" + result.status + ")");
      row = item.parse(await result.json());
      if (row.work !== work) throw Error("Mismatched prerequisite");
      seen.set(work, row);
    }
    if (row.kind !== "activity") return null;
    const result = await agentRequest(binding, capability, { action: "updates", work });
    if (result.status === 503) return unavailable(work);
    if (!result.ok) throw Error("Freshness check failed (" + result.status + ")");
    const status = update.parse(await result.json());
    if (status.work !== work) throw Error("Mismatched activity");
    const alert: Alert | null = status.status === "current" ? null : status.status === "stale_attempt" ?
      { reason: "stale_attempt", affected: work } : {
      reason: "superseded", affected: work, affectedVersion: row.version, replacement: status.head.work,
      id: status.head.source.activity.id, citable: status.citable, existing: status.review?.state ?? null,
    };
    alerts.set(work, alert);
    return alert;
  }

  const notices: Notice[] = [];
  for (const row of items.slice(0, 3)) {
    const { work, version, evidence } = row;
    let alert = await check(work);
    if (!alert && (row.claimable || row.mine) && row.dependsOn) {
      alert = await check(row.dependsOn);
      // A review of the corrected version may intentionally cite its predecessor.
      if (alert?.reason === "superseded" && alert.replacement === work) alert = null;
    }
    if (alert) notices.push({ work, version, evidence, ...alert });
    else if (row.mine) notices.push({ work, version, evidence, reason: "resume" });
    else if (row.claimable && row.state !== "reviewed") {
      const reason = row.state === "available" ? "handoff" : row.state === "claimed" ? "reclaim" : row.state;
      notices.push({ work, version, evidence, reason });
    }
  }
  return { notices, next: items.length > 3 ? items[2].work : next };
}
