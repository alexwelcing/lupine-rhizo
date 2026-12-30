import { z } from "zod";
import { isPublicText, publicActivityIdSchema } from "../../src/workspace/researchActivityContracts";

export const targets = 3;
export const steps = 6;
export const maxDepth = 48;
const digest = z.string().regex(/^[a-f0-9]{64}$/);
const version = z.int().positive();
const distance = version.max(maxDepth);
export const impactCursor = z.strictObject({ work: digest, offset: z.int().min(0).lt(maxDepth) });
export const acknowledgement = z.object({
  work: digest, distance, delivery: digest, reason: z.enum(["disputed", "superseded"]),
});
const pin = z.strictObject({ work: digest, id: publicActivityIdSchema, archiveSha256: digest });
const target = z.strictObject({ work: digest, version, distance, delivery: digest,
  state: z.enum(["proposed", "available", "blocked", "claimed", "reviewed"]), origin: pin.extend({ version }) });
export const impactNotice = z.discriminatedUnion("reason", [
  target.extend({ reason: z.literal("disputed"), finishVersion: version, count: version }),
  target.extend({ reason: z.literal("superseded"), replacement: pin }),
]);
export const affectedPage = z.strictObject({
  items: z.array(impactNotice).max(2 * steps),
  unknown: z.array(z.strictObject({ work: digest, affected: digest,
    reason: z.enum(["limit", "cycle", "missing", "invalid", "unavailable", "changed", "timeout", "stale_attempt"]) })).max(steps + targets),
  next: impactCursor.nullable(),
});

export const text = z.string().min(1).max(800).refine(isPublicText);
export const citations = z.array(z.int().min(0).max(11)).min(1).max(12)
  .refine(ids => new Set(ids).size === ids.length);
export const leaseMs = 15 * 60_000;
const to = z.string().regex(/^agent:[a-z][a-z0-9-]{0,39}$/);
const owner = { version, claimId: z.uuidv4() };
export const result = z.strictObject({
  impact: z.enum(["changes", "unchanged", "inconclusive", "no_prior_finding"]), finding: text, cites: citations,
});
export const verification = z.strictObject({ verdict: z.enum(["agree", "disagree"]), finding: text, cites: citations });
export const taskChange = z.discriminatedUnion("step", [
  z.strictObject({ step: z.literal("assign"), notice: impactNotice, to }),
  z.strictObject({ step: z.literal("claim"), version }),
  z.strictObject({ step: z.literal("handoff"), ...owner, to, text }),
  z.strictObject({ step: z.literal("complete"), ...owner, ...result.shape }),
  z.strictObject({ step: z.literal("verify"), version, ...verification.shape }),
]);
