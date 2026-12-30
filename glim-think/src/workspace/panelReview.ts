// One registered abstention and two public source pins. No client text,
// submitted URLs, ledger keys or notebook content can select a different test.
import { z } from "zod";
import { publicActivitySha256, type PublicResearchActivity } from "./researchActivityContracts";

export const panelId = "elastic-cohort-01-v1";
export const panelHypothesis = "h_orthogonal_mlip_errors_mace_chgnet";
export const panelReason = "conflicting measurements: Ag/C11/chgnet";
export const panelQuery = z.strictObject({
  kind: z.literal("panel"), id: z.literal(panelId), attemptSha256: z.string().regex(/^[a-f0-9]{64}$/),
});
const prefix = "auto_eval_v1_" + panelHypothesis + "_";
export async function panelAttempt(claim: string, created: string) {
  if (!claim.startsWith(prefix) || !z.uuidv4().safeParse(claim.slice(prefix.length)).success ||
      !z.iso.datetime({ precision: 3 }).safeParse(created).success ||
      new Date(created).toISOString() !== created || Date.parse(created) > Date.now()) return;
  return publicActivitySha256(JSON.stringify(["panel-review-v1", panelHypothesis, "error_orthogonality",
    claim, created, "insufficient_data", panelReason]));
}

const base = "https://github.com/alexwelcing/lupine-rhizo/blob/b043c50b8a2b50a7244752d7b0edcfac9b107aa5";
export const archiveUrl = base + "/docs/science/elastic-cohorts.md";
export const replayUrl = base + "/tools/elastic-cohorts.mjs";

// The operator must separately pin the entire imported record, including
// authors' reviewed wording and actual dates. These checks cannot approve it.
export function panelArchive(row: PublicResearchActivity) {
  return row.id === panelId && row.activityId === "elastic-cohort-01" &&
    row.evidenceKind === "archived_analysis" && row.state === "completed" &&
    row.verification === "source_checked" && row.supersedes === null &&
    row.sources.length === 2 && row.sources[0].url === archiveUrl && row.sources[1].url === replayUrl &&
    row.hashes.length === 2 && row.hashes[0].label === row.sources[0].label &&
    row.hashes[1].label === row.sources[1].label && row.hashes[0].label !== row.hashes[1].label &&
    row.hashes[0].sha256 === "421dc04b089addfae01c1d0a79327b102e2b189b764499bf10199130d8333ac5" &&
    row.hashes[1].sha256 === "7f9ddfa6b4a33d90422d1cdfb2d7155a52a2b95da08959fbfd9a595042d6d463";
}
