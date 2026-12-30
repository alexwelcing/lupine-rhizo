import { z } from "zod";
import { agentRequest } from "../src/agentClient";
import { publicActivitySha256 as sha256, publicResearchActivitySchema as activity,
  type PublicResearchActivity } from "../../src/workspace/researchActivityContracts";
import type { CorrectionNotice } from "./reviewInbox";

const brief = z.object({ publicActivity: activity });
const digest = z.string().regex(/^[0-9a-f]{64}$/);
const panelBinding = z.strictObject({ attemptSha256: digest, panelSnapshot: digest });
const update = z.object({
  status: z.literal("superseded"), work: z.string(),
  panelBinding: panelBinding.optional(),
  head: z.object({ work: z.string(), source: z.object({ activity, archiveSha256: z.string() }) }),
  review: z.object({ work: z.string() }).nullable(),
});

async function identify(row: PublicResearchActivity, binding?: z.infer<typeof panelBinding>) {
  const archiveSha256 = await sha256(JSON.stringify(row));
  // Only the private work ID includes this attempt. Compare public fields
  // and discard the digests before returning the correction.
  const work = await sha256(JSON.stringify({ kind: "activity", activity: row, archiveSha256, ...binding }));
  return { work, archiveSha256, id: row.id, reviewedAt: row.reviewedAt,
    state: row.state, verification: row.verification };
}

// A notice can describe a dependent rather than the corrected review.
// Only compare validated public projections. Never reproduce a team note,
// carry citations across versions, infer a finding or submit a proposal.
export async function reviewCorrection(binding: Pick<Fetcher, "fetch">, capability: string, notice: CorrectionNotice) {
  const work = notice.affected;
  const version = z.int().positive().parse(notice.affectedVersion);
  const current = await agentRequest(binding, capability, { action: "updates", work });
  if (current.status === 503) return { status: "unavailable" } as const;
  if (!current.ok) throw Error("Correction lookup failed (" + current.status + ")");
  const result = update.safeParse(await current.json());
  if (!result.success || result.data.work !== work || result.data.head.work !== notice.replacement)
    return { status: "refresh" } as const;
  const { head, review } = result.data;
  const response = await agentRequest(binding, capability, { action: "brief", work });
  if (response.status === 503) return { status: "unavailable" } as const;
  if (!response.ok) throw Error("Original lookup failed (" + response.status + ")");
  const before = brief.parse(await response.json()).publicActivity;
  const after = head.source.activity;
  const [from, to] = await Promise.all([identify(before, result.data.panelBinding), identify(after)]);
  if (from.work !== work || to.work !== head.work || to.archiveSha256 !== head.source.archiveSha256 ||
      to.id !== notice.id || before.activityId !== after.activityId || before.evidenceKind !== after.evidenceKind ||
      !after.supersedes || to.reviewedAt <= from.reviewedAt || (review && review.work !== to.work))
    throw Error("Inconsistent correction");

  const fields = ["state","verification","title","summary","observedAt","datasets","findings","limitations",
    "nextStep","sources","hashes","repositoryLinks","releaseLinks"] as const;
  const changes = fields.filter(key => JSON.stringify(before[key]) !== JSON.stringify(after[key]))
    .map(key => ({ field: key, before: before[key], after: after[key] }));
  return {
    status: "compared", activityId: after.activityId, evidenceKind: after.evidenceKind,
    from, to, changes, supersedes: after.supersedes, reason: after.correctionReason,
    revisits: { work, version }, sources: after.sources,
    next: review ? "open" : after.sources.length ? "propose" : "uncitable",
  } as const;
}
