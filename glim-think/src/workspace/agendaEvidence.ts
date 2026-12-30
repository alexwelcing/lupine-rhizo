// The Pi notebook gets a fixed, read-only projection from the agenda and OKF.
// No task payload, raw provenance, discussion, job output or human identity.
import { WorkerEntrypoint } from "cloudflare:workers";
import { agendaTaskId } from "../agenda";
import { readBounded } from "../middleware/boundedBody";
import { WORKSPACE_PRIVATE_HEADERS } from "../middleware/workspaceAccess";
import type { Env } from "../types";
import { listPublicResearchActivity } from "./researchActivity";
import { agendaAccess, scopedActivity } from "./agendaAccess";
import { publicActivitySha256 } from "./researchActivityContracts";
import { latestHypothesisTest } from "../research/hypothesisTests";
import { panelArchive, panelAttempt, panelHypothesis, panelReason } from "./panelReview";
import { evidenceEndpoint, evidenceQuery, hasReviewGrant, record } from "./reviewSources";

const reply = (body: unknown, status = 200) => Response.json(body, { status, headers: WORKSPACE_PRIVATE_HEADERS });

type EvidenceEnv = Pick<Env, "LEDGER"> & {
  RHIZO_AGENDA_EVIDENCE_SHA256?: string;
  RHIZO_AGENDA_EVIDENCE_POLICY?: string;
};

// Only the named service binding can reach this entrypoint. Never route it
// through the public handler, the broad internal token or a model tool.
export class AgendaEvidence extends WorkerEntrypoint<EvidenceEnv, { scope: string }> {
  async fetch(request: Request) {
    if (this.ctx.props?.scope !== "agenda-review-v1" || request.url !== evidenceEndpoint ||
        !await hasReviewGrant(request, this.env.RHIZO_AGENDA_EVIDENCE_SHA256))
      return reply(null, 403);
    try {
      const query = evidenceQuery.safeParse(JSON.parse(await readBounded(request, 512)));
      if (!query.success) return reply(null, 400);
      const scope = agendaAccess(this.env.RHIZO_AGENDA_EVIDENCE_POLICY, query.data);
      if (!scope) return reply(null, 403);
      const { kind } = query.data;
      if (query.data.kind === "head" || query.data.kind === "panel") {
        // Only look up the lineage of this exact reviewed record. A missing
        // source or invalid chain must never be reported as "current".
        const pinned = await scopedActivity(this.env, scope, query.data.id);
        if (!pinned || (query.data.kind === "panel" ? !panelArchive(pinned) :
            await publicActivitySha256(JSON.stringify(pinned)) !== query.data.archiveSha256))
          return reply(null, 503);
        const heads = await this.env.LEDGER.prepare(`
          SELECT a.id FROM public_research_activity a WHERE a.activity_id = ?
            AND NOT EXISTS (SELECT 1 FROM public_research_activity b WHERE b.supersedes_id = a.id)
          LIMIT 2`).bind(pinned.activityId).all<{ id: string }>();
        if (!heads.success || heads.results.length !== 1) return reply(null, 503);
        const head = await scopedActivity(this.env, scope, heads.results[0].id);
        if (!head || head.activityId !== pinned.activityId || head.evidenceKind !== pinned.evidenceKind ||
            (head.id !== pinned.id && head.reviewedAt <= pinned.reviewedAt)) return reply(null, 503);
        if (query.data.kind === "panel" && head.id === pinned.id) {
          // Reproduce the exact active attempt, including the complete input
          // digest. A newer approved archive head takes precedence above.
          const h = await this.env.LEDGER.prepare(
            "SELECT id, title FROM hypotheses WHERE id = ? AND status IN ('proposed','testing')"
          ).bind(panelHypothesis).first<{ id: string; title: string }>();
          const test = h && await latestHypothesisTest(this.env.LEDGER, h, "boundedReview");
          if (test?.verdict !== "insufficient_data" || test.reason !== panelReason || !("inputProof" in test) ||
              await panelAttempt(test.claim_id, test.created_at) !== query.data.attemptSha256)
            return reply({ kind: "activity", items: [] });
          // Bind private work to the reproduced cohort, even if someone
          // reuses a claim key and timestamp. Never return the input digest.
          const panelSnapshot = await publicActivitySha256(JSON.stringify([
            "panel-snapshot-v1", query.data.attemptSha256, test.inputProof,
          ]));
          return reply({ kind: "activity", items: [head], panelSnapshot });
        }
        return reply({ kind: "activity", items: [head] });
      }
      if (query.data.kind === "activity") {
        const id = query.data.id;
        if (!id) return reply({ kind, items: (await listPublicResearchActivity(this.env, 6)).items });
        const item = await scopedActivity(this.env, scope, id);
        if (!item && scope.kind === "pinned") return reply(null, 503);
        return reply({ kind, items: item ? [item] : [] });
      }
      const { element, recordId } = query.data;
      const taskId = agendaTaskId("verification", element, "now");
      // Look up only existing verification tasks and indexed benchmark records.
      // Never bootstrap/sync the agenda or turn a review into a claim on a job.
      const result = await this.env.LEDGER.prepare(`
        SELECT r.record_id AS recordId, r.element, r.potential_id AS potential,
               r.property, r.unit, r.reference, r.predicted
          FROM records r
          JOIN knowledge_documents k ON k.concept_id = 'records/' || r.record_id
            AND k.source_kind = 'benchmark_record' AND k.source_id = r.record_id
            AND k.type = 'Benchmark Record'
          JOIN intelligence_tasks t ON t.task_id = ?1 AND t.domain = 'verification'
            AND t.horizon = 'now' AND t.specialty = 'verification'
          JOIN knowledge_documents a ON a.concept_id = 'agenda/' || t.task_id
            AND a.source_kind = 'agenda_task' AND a.source_id = t.task_id AND a.type = 'Agenda Task'
         WHERE r.element = ?2 AND r.unit = 'GPa' AND r.property IN ('C11','C12','C44')
           AND length(r.record_id) BETWEEN 1 AND 160 AND length(r.potential_id) BETWEEN 1 AND 160
           AND (?3 IS NULL OR r.record_id = ?3)
         ORDER BY r.timestamp DESC, r.record_id LIMIT 12`)
        .bind(taskId, element, recordId ?? null).all();
      if (!result.success) return reply(null, 503);
      const items = result.results.flatMap(raw => {
        const parsed = record.safeParse(raw);
        return parsed.success ? [parsed.data] : [];
      });
      return reply({ kind, items });
    } catch (error) {
      return reply(null, error instanceof SyntaxError || error instanceof RangeError ? 400 : 503);
    }
  }
}
