import { z } from "zod";
import { agendaTaskId } from "../agenda";
import { recordEvidenceId } from "../research/evidenceIds";
import { isContaminatedRecord } from "../research/recordValidation";
import { panelQuery } from "./panelReview";
import { isPublicText, publicActivityIdSchema, publicActivitySha256, publicResearchActivitySchema } from "./researchActivityContracts";

export const evidenceEndpoint = "https://rhizo.internal/agenda/evidence";

// Binding props are selectors chosen by the caller's deployer. Independently
// authenticate possession of a dedicated capability against its pinned digest.
export async function hasReviewGrant(request: Request, expected: string | undefined) {
  if (!expected || !/^[0-9a-f]{64}$/.test(expected) || request.method !== "POST" ||
      request.headers.get("Content-Type") !== "application/json" ||
      ["Origin", "Cookie", "X-Internal-Token", "Cf-Access-Jwt-Assertion", "Cf-Access-Client-Id",
        "Cf-Access-Client-Secret"].some(h => request.headers.has(h))) return false;
  const value = /^Bearer ([0-9a-f]{64})$/.exec(request.headers.get("Authorization") ?? "");
  return !!value && await publicActivitySha256(value[1]) === expected;
}

const element = z.string().regex(/^[A-Z][a-z]?$/);
const identifier = z.string().regex(/^[a-zA-Z0-9][a-zA-Z0-9_.:-]{0,159}$/).refine(isPublicText);
export const sourceQuery = z.discriminatedUnion("kind", [
  z.strictObject({ kind: z.literal("elastic"), element, recordId: identifier.optional() }),
  z.strictObject({ kind: z.literal("activity"), id: publicActivityIdSchema.optional() }),
]);

// Only Pi can request this lookup, using an already frozen activity ID.
export const evidenceQuery = z.union([sourceQuery, panelQuery, z.strictObject({
  kind: z.literal("head"), id: publicActivityIdSchema, archiveSha256: z.string().regex(/^[0-9a-f]{64}$/),
})]);

export const record = z.strictObject({
  recordId: identifier, element, potential: identifier, property: z.enum(["C11", "C12", "C44"]),
  unit: z.literal("GPa"), reference: z.number(), predicted: z.number(),
}).refine(input => !isContaminatedRecord(input));

// Derive links exactly as the OKF library does. No agent-supplied task or concept IDs.
export function elasticSource(row: z.infer<typeof record>) {
  const taskId = agendaTaskId("verification", row.element, "now");
  return {
    kind: "elastic" as const, taskId, agendaConcept: "agenda/" + taskId,
    evidenceId: recordEvidenceId(row.recordId)!, concept: "records/" + row.recordId, ...row,
  };
}

export const sourcePage = z.discriminatedUnion("kind", [
  z.strictObject({ kind: z.literal("elastic"), items: z.array(record).max(12) }),
  z.strictObject({ kind: z.literal("activity"), items: z.array(publicResearchActivitySchema).max(6),
    panelSnapshot: z.string().regex(/^[a-f0-9]{64}$/).optional() }),
]);
