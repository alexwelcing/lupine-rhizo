import { z } from "zod";
import { archiveUrl, panelAttempt, panelHypothesis, panelId, panelQuery, replayUrl } from "../../src/workspace/panelReview";
import { panelPlan } from "../src/panelPlan";

// Accept the exact advisory projection of 'glim hypothesis review' for
// the Ag C11 conflict. Don't relay the input, its URLs or validation errors.
const handoff = z.strictObject({
  hypothesis_id: z.literal(panelHypothesis), test_name: z.literal("error_orthogonality"),
  claim_id: z.string().max(128), created_at: z.string().length(24), state: z.literal("abstained"),
  first_gap: z.strictObject({ kind: z.literal("conflicting_measurements"), element: z.literal("Ag"),
    component: z.literal("C11"), model: z.literal("chgnet") }),
  scope: z.literal("First reported blocker only. Other observations can still be missing or incompatible."),
  proposed_review: z.strictObject({
    status: z.literal("not_run"), archive: z.literal(archiveUrl), replay: z.literal(replayUrl),
    check: z.literal("Compare all 18 Ag/Nb/Pd components against source receipts for MACE-MP-0 and CHGNet."),
    stop: z.literal("Keep the attempt unresolved if identities, units, references, checkpoints, cells or strain protocols cannot be reconciled."),
    limit: z.literal("A public archive match cannot establish ledger provenance or resolve the hypothesis."),
  }),
});

export async function panelLookup(input: unknown) {
  const parsed = handoff.safeParse(input);
  if (!parsed.success) return;
  const attemptSha256 = await panelAttempt(parsed.data.claim_id, parsed.data.created_at);
  if (attemptSha256) return { kind: "panel", id: panelId, attemptSha256 } as const;
}

const digest = z.string().regex(/^[a-f0-9]{64}$/);
export const panelOffer = z.strictObject({
  action: z.literal("propose"), requestId: z.uuidv4(), work: digest, archiveSha256: digest, query: panelQuery,
  plan: z.strictObject({ kind: z.literal("activity"), hypothesis: z.literal(panelPlan.hypothesis),
    falsifier: z.literal(panelPlan.falsifier), cites: z.tuple([z.literal(0), z.literal(1)]) }),
});
