// Walk the immutable prerequisite chain in bounded, independently readable
// pages. An anchor is a navigation hint. It never conveys authority, a
// freshness guarantee for earlier pages, or permission to complete a claim.
import { z } from "zod";
import { agentRequest } from "../src/agentClient";
import { publicActivitySha256 as hash } from "../../src/workspace/researchActivityContracts";
import type { CorrectionNotice } from "./reviewInbox";

const digest = z.string().regex(/^[0-9a-f]{64}$/);
const reference = z.strictObject({ work: digest, version: z.int().positive() });
const cursor = z.strictObject({ work: digest, after: reference.optional() });
const state = z.enum(["proposed", "available", "blocked", "claimed", "reviewed"]);
const row = z.object({
  work: digest, version: z.int().positive(), kind: z.enum(["elastic", "activity"]), state,
  evidence: z.string(), dependsOn: digest.optional(), revisits: reference.optional(),
  dispute: z.object({ finishVersion: z.int().positive(), count: z.int().positive() }).optional(),
  source: z.record(z.string(), z.unknown()),
});
const snapshot = z.object({ kind: z.literal("activity"), archiveSha256: digest,
  activity: z.object({ id: z.string(), activityId: z.string(), reviewedAt: z.string() }).passthrough() });
const update = z.discriminatedUnion("status", [
  z.object({ work: digest, status: z.literal("stale_attempt") }),
  z.object({ work: digest, status: z.literal("current") }),
  z.object({ work: digest, status: z.literal("superseded"), citable: z.boolean(),
    head: z.object({ work: digest, source: snapshot }), review: z.object({ work: digest, state }).nullable() }),
]);
type Link = Omit<z.infer<typeof row>, "source"> & {
  freshness: "snapshot" | "current" | "superseded" | "stale_attempt";
  archiveSha256?: string;
  correction?: CorrectionNotice;
};

export async function reviewTrail(binding: Pick<Fetcher, "fetch">, capability: string, start: z.infer<typeof cursor>) {
  const { work, after } = cursor.parse(start);
  const read = async (id: string) => {
    const response = await agentRequest(binding, capability, { action: "read", work: id });
    if (response.status === 503) return null;
    if (!response.ok) throw Error("Review lookup failed (" + response.status + ")");
    const item = row.parse(await response.json());
    if (item.work !== id || await hash(JSON.stringify(item.source)) !== id || item.kind !== item.source.kind)
      throw Error("Inconsistent review");
    return item;
  };
  // Check the boundary edge again, including its event version. The new
  // caller needs its own grant and learns no predecessor session or claim.
  if (after) {
    const anchor = await read(after.work);
    if (!anchor) return { status: "unavailable", affected: after.work } as const;
    if (anchor.version !== after.version || anchor.dependsOn !== work)
      return { status: "refresh", affected: after.work } as const;
  }
  const items: Link[] = [];
  let id = work;
  for (;;) {
    const current = await read(id);
    if (!current) return { status: "unavailable", affected: id } as const;
    const { source, ...link } = current;
    const item: Link = { ...link, freshness: "snapshot" };
    if (link.kind === "activity") {
      const before = snapshot.parse(source);
      if (before.activity.id !== link.evidence || await hash(JSON.stringify(source.activity)) !== before.archiveSha256)
        throw Error("Inconsistent archive");
      item.archiveSha256 = before.archiveSha256;
      const response = await agentRequest(binding, capability, { action: "updates", work: id });
      if (response.status === 503) return { status: "unavailable", affected: id } as const;
      if (!response.ok) throw Error("Activity lookup failed (" + response.status + ")");
      const raw = await response.json<{ head?: { source?: { activity?: unknown } } }>();
      const result = update.parse(raw);
      if (result.work !== id) throw Error("Mismatched activity");
      item.freshness = result.status;
      if (result.status === "superseded") {
        const { head, review } = result;
        const latest = head.source.activity;
        if (latest.activityId !== before.activity.activityId || latest.reviewedAt <= before.activity.reviewedAt ||
            await hash(JSON.stringify(raw.head?.source)) !== head.work ||
            await hash(JSON.stringify(raw.head?.source?.activity)) !== head.source.archiveSha256 ||
            (review && review.work !== head.work)) throw Error("Mismatched correction");
        item.correction = { reason: "superseded", work: id, version: link.version, evidence: link.evidence,
          affected: id, affectedVersion: link.version, replacement: head.work, id: latest.id,
          citable: result.citable, existing: review?.state ?? null };
      }
    }
    items.push(item);
    // A revisits edge describes historical context. Never turn it into a
    // prerequisite or silently retarget dependsOn to a replacement review.
    if (!link.dependsOn) return { status: "page", items, next: null } as const;
    if (items.length === 3) return { status: "page", items,
      next: { work: link.dependsOn, after: { work: id, version: link.version } } } as const;
    id = link.dependsOn;
  }
}
