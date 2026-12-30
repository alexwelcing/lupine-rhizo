// Pull downstream notices from the team's existing immutable prerequisite
// edges. No background fan-out, cross-team index or changes to review rows.
import type { z } from "zod";
import { publicActivitySha256 as sha256 } from "../../src/workspace/researchActivityContracts";
import type { Review } from "./agentNotebook";
import { lineage, StaleAttempt } from "./decisionGate";
import { deny, json } from "./common";
import { targets, steps, maxDepth, type acknowledgement, type affectedPage, type impactCursor } from "./impactContracts";

type Page = z.infer<typeof affectedPage>;
type Ack = z.infer<typeof acknowledgement>;
type Link = { root: Review; row: Review; distance: number };
type Activity = Extract<Review["source"], { kind: "activity" }>;
export type Head = (source: Activity) => Promise<{ work: string; source: Activity }>;
const pinned = (work: string, source: Activity) =>
  ({ work, id: source.activity.id, archiveSha256: source.archiveSha256 });

// A new head or another independent dissent must surface again. Changes to
// a target's lease, version or private messages do not create new evidence.
export async function notice({ root, row, distance }: Link, reason: Ack["reason"], head: Head) {
  if (row.source.kind !== "activity") return;
  const base = { work: root.work, version: root.version, state: root.state, distance,
    origin: { ...pinned(row.work, row.source), version: row.version } };
  const identify = (cause: string | number) =>
    sha256(JSON.stringify(["impact-v1", root.work, row.work, reason, cause]));
  if (reason === "disputed") {
    if (row.dispute) return { ...base, reason, finishVersion: row.dispute.finishVersion, count: row.dispute.count,
      delivery: await identify(row.version) };
    return;
  }
  const next = await head(row.source);
  if (next.work !== row.work) return { ...base, reason, replacement: pinned(next.work, next.source),
    delivery: await identify(next.work) };
}

export function affectedWork(storage: DurableObjectStorage, actor: string, authority: string, head: Head) {
  const load = (work: string) => storage.kv.get<Review>("review:" + work);
  const key = ({ work, distance, delivery, reason }: Ack) =>
    ["impact-seen", actor, authority, work, distance, reason, delivery].join(":");

  async function scan(cursor?: z.infer<typeof impactCursor>) {
    // Zero offset means strictly after that target. A positive offset resumes
    // inside it. Reconstruct the prefix from the root, never trust an edge
    // supplied by a caller. Only the first target can have a skipped prefix.
    const rows = [...storage.kv.list<Review>({ prefix: "review:", limit: targets + 1,
      ...(cursor && (cursor.offset ? { start: "review:" + cursor.work } : { startAfter: "review:" + cursor.work })) })];
    if (cursor?.offset && rows[0]?.[1].work !== cursor.work) return deny(400);
    const page: Page = { items: [], unknown: [], next: null };
    const links: Link[] = [];
    let remaining = steps;
    for (const [i, [, root]] of rows.slice(0, targets).entries()) {
      const offset = i ? 0 : cursor?.offset ?? 0;
      const { work } = root;
      const path = lineage(root, load, 1 + Math.min(maxDepth, offset + remaining));
      const depth = path.rows.length - 1;
      if (offset && depth <= offset) return deny(400);
      for (let n = offset + 1; n <= depth; n++) {
        if (path.rows[n].source.kind === "activity") links.push({ root, row: path.rows[n], distance: n });
        remaining--;
      }
      const issue = path.issue;
      if (issue?.reason === "limit" && depth < maxDepth) {
        page.next = { work, offset: depth };
        break;
      }
      if (issue?.status === "unknown") page.unknown.push({ work, reason: issue.reason, affected: issue.affected });
      page.next = i + 1 < rows.length ? { work, offset: 0 } : null;
      if (!remaining) break;
    }

    const heads = new Map<string, ReturnType<Head>>();
    const deadline = Date.now() + 15_000;
    const observations = [];
    for (const link of links) {
      const { row } = link;
      const dispute = await notice(link, "disputed", head);
      const change = Date.now() >= deadline ? null : await notice(link, "superseded", source => {
        if (!heads.has(row.work)) heads.set(row.work, head(source));
        return heads.get(row.work)!;
      }).catch(err => err instanceof StaleAttempt ? "stale_attempt" as const : null);
      observations.push({ ...link, dispute, change });
    }
    // No more awaits. Recheck every local endpoint and receipt after the
    // last evidence read, including those on the first branch.
    const expired = Date.now() >= deadline;
    for (const { row, root, dispute, change } of observations) {
      const gap = { work: root.work, affected: row.work };
      if (load(root.work)?.version !== root.version || load(row.work)?.version !== row.version) {
        page.unknown.push({ ...gap, reason: "changed" });
        continue;
      }
      if (dispute && !storage.kv.get(key(dispute))) page.items.push(dispute);
      if (expired || change === null) page.unknown.push({ ...gap, reason: expired ? "timeout" : "unavailable" });
      else if (change === "stale_attempt") page.unknown.push({ ...gap, reason: change });
      else if (change && !storage.kv.get(key(change))) page.items.push(change);
    }
    return json(page);
  }

  // The receipt only suppresses this exact cause for this grant generation.
  // No proof from a queue page is accepted by the decision gate.
  async function acknowledge(cmd: Ack) {
    const receipt = key(cmd);
    const done = (duplicate: boolean) => json({ delivery: cmd.delivery, duplicate });
    if (storage.kv.get(receipt)) return done(true);
    const origin = (root?: Review) => root?.work === cmd.work ?
      lineage(root, load, cmd.distance + 1).rows[cmd.distance] : undefined;
    const root = load(cmd.work);
    const row = origin(root);
    if (!root || !row) return deny(409);
    const observed = await notice({ root, row, distance: cmd.distance }, cmd.reason, head);
    return storage.transactionSync(() => {
      if (storage.kv.get(receipt)) return done(true);
      const latest = origin(load(cmd.work));
      if (observed?.delivery !== cmd.delivery || latest?.work !== row.work || latest.version !== row.version)
        return deny(409);
      storage.kv.put(receipt, true);
      return done(false);
    });
  }
  return { scan, acknowledge };
}
