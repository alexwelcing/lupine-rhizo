import { z } from "zod";
import type { Env } from "../types";
import type { evidenceQuery } from "./reviewSources";
import { getPublicResearchActivity } from "./researchActivity";
import { publicActivityIdSchema, publicActivitySha256 } from "./researchActivityContracts";

// The receiving Worker selects scope. Neither an incoming request nor
// service binding selectors can opt into the full indexed projection.
const policy = z.discriminatedUnion("kind", [
  z.strictObject({ kind: z.literal("indexed") }),
  z.strictObject({
    kind: z.literal("pinned"), activityId: publicActivityIdSchema,
    // An archive-only pin never authorizes an evaluator input check.
    panelReview: z.literal("ag-c11-v1").optional(),
    versions: z.array(z.strictObject({
      id: publicActivityIdSchema, sha256: z.string().regex(/^[0-9a-f]{64}$/),
    })).min(1).max(12),
  }),
]);

export function agendaAccess(raw: string | undefined, query: z.infer<typeof evidenceQuery>) {
  if (!raw || raw.length > 4096) return;
  let value: unknown;
  try { value = JSON.parse(raw); } catch { return; }
  const parsed = policy.safeParse(value);
  if (!parsed.success) return;
  const scope = parsed.data;
  if (scope.kind === "indexed") return query.kind === "panel" ? undefined : scope;
  if (query.kind === "panel" &&
      (scope.panelReview !== "ag-c11-v1" || scope.activityId !== "elastic-cohort-01")) return;
  if (query.kind === "elastic" || !query.id) return;
  const pins = new Map(scope.versions.map(v => [v.id, v.sha256]));
  if (pins.size !== scope.versions.length || !pins.has(query.id)) return;
  if (query.kind === "head" && pins.get(query.id) !== query.archiveSha256) return;
  return { kind: scope.kind, activityId: scope.activityId, pins };
}

export async function scopedActivity(env: Pick<Env, "LEDGER">,
    scope: NonNullable<ReturnType<typeof agendaAccess>>, id: string) {
  // A newer, unapproved head must never be returned or masked by an
  // older approved version. Don't read its payload, even for a head check.
  if (scope.kind === "pinned" && !scope.pins.has(id)) return null;
  const row = await getPublicResearchActivity(env, id);
  if (scope.kind === "pinned" && (!row || row.activityId !== scope.activityId ||
      await publicActivitySha256(JSON.stringify(row)) !== scope.pins.get(id))) return null;
  return row;
}
