import { z } from "zod";
import { publicActivityIdSchema } from "../../src/workspace/researchActivityContracts";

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
export const affectedPage = z.strictObject({
  items: z.array(z.discriminatedUnion("reason", [
    target.extend({ reason: z.literal("disputed"), finishVersion: version, count: version }),
    target.extend({ reason: z.literal("superseded"), replacement: pin }),
  ])).max(2 * steps),
  unknown: z.array(z.strictObject({ work: digest, affected: digest,
    reason: z.enum(["limit", "cycle", "missing", "invalid", "unavailable", "changed", "timeout"]) })).max(steps + targets),
  next: impactCursor.nullable(),
});
