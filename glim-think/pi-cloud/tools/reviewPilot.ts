// Compiled once for each role. The only export is a private, non-recurring
// Workflow. No HTTP handler, agent-supplied command, external fetch or model.
import { WorkflowEntrypoint, type WorkflowEvent, type WorkflowStep } from "cloudflare:workers";
import { agentRequest } from "../src/agentClient";
import type { Command } from "../src/agentNotebook";
import { publicActivitySha256 as hash } from "../../src/workspace/researchActivityContracts";
import { reviewInbox } from "./reviewInbox";
import { reviewCorrection } from "./reviewCorrection";
import { phases, pins } from "./pilotSpec";

declare const PILOT_ROLE: "scout" | "critic";
type Environment = { REVIEWS: Fetcher; REVIEW_GRANT: string };
function requireCheck(ok: unknown): asserts ok {
  if (!ok) throw Error("Pilot check failed");
}

// Public snapshot IDs. Stable mutation IDs fence a duplicate invocation
// even if delivery of a Workflow step is interrupted after the write.
const [original, corrected] = pins.versions;
const first = "1bc738bee8f46284825570b267d27e35d85aa5912d20205f76476d4840617d6d";
const head = "96987199790769bd36fa3c7d6943a9acda33350c67409acdd414e1a2f664693c";
const id = (n: number) => "879064cd-b80d-42a5-9475-05c7fe6f70b" + n;
const proposal: Command = {
  action: "revisit", requestId: id(4), work: head, revisits: { work: first, version: 3 },
  plan: { kind: "activity", hypothesis: "Both panel averages passed while some individual cases did not.",
    falsifier: "Reject if either mean misses or every configuration passes.", cites: [0] },
};

async function runPhase(env: Environment, phase: typeof phases[number]) {
  const [role, instance, limit] = phase;
  let calls = 0;
  const binding = {
    fetch: ((url, options) => {
      requireCheck(++calls <= limit);
      return env.REVIEWS.fetch(url, options);
    }) as Fetcher["fetch"],
  };
  async function send(command: Command, expected = 200) {
    const response = await agentRequest(binding, env.REVIEW_GRANT, command);
    requireCheck(response.status === expected);
    return response.json<any>();
  }
  async function snapshot(source: any, work: string) {
    const pin = work === first ? original : corrected;
    requireCheck(source?.activity?.id === pin.id && source.activity.activityId === pins.activityId &&
      source.archiveSha256 === pin.sha256 && await hash(JSON.stringify(source.activity)) === pin.sha256 &&
      await hash(JSON.stringify(source)) === work);
  }
  async function read(work: string, version: number) {
    const row = await send({ action: "read", work });
    requireCheck(row.work === work && row.version === version && row.next === null && row.events.length === version);
    await snapshot(row.source, work);
    return row;
  }
  async function write(command: Command, version: number, duplicate = false) {
    const receipt = await send(command);
    requireCheck("work" in command && receipt.work === command.work && receipt.version === version &&
      receipt.duplicate === duplicate);
  }
  switch (instance) {
    case "panel-v1-closed": {
      const denied = await agentRequest(binding, env.REVIEW_GRANT, { action: "list" });
      requireCheck(denied.status === 403);
      break;
    }
    case "panel-v1-handoff": {
      const denied = await agentRequest(binding, "0".repeat(64), { action: "list" });
      requireCheck(denied.status === 403);
      const empty = await send({ action: "list" });
      requireCheck(empty.items.length === 0 && empty.next === null);
      for (const [pin, work] of [[original, first], [corrected, head]] as const) {
        const page = await send({ action: "discover", query: { kind: "activity", id: pin.id } });
        requireCheck(page.items.length === 1 && page.items[0].work === work && page.items[0].review === null);
        await snapshot(page.items[0].source, work);
      }
      await write({ action: "propose", work: first, requestId: id(1), query: { kind: "activity", id: original.id },
        plan: { kind: "activity", hypothesis: "The archived wording could imply every individual case passed.",
          falsifier: "A configuration at or below half rules out that interpretation.", cites: [0] } }, 1);
      await write({ action: "claim", work: first, requestId: id(2), version: 1 }, 2);
      await write({ action: "handoff", work: first, requestId: id(3), claimId: id(2), version: 2,
        text: "Synthetic handoff. Check the denominator against the corrected public version.", cites: [0] }, 3);
      break;
    }
    case "panel-v1-compare": {
      const prior = await read(first, 3);
      requireCheck(prior.state === "available" && prior.events[2].action === "handoff" &&
        prior.events[2].actor === "agent:scout");
      const page = await reviewInbox(binding, env.REVIEW_GRANT);
      const [notice] = page.notices;
      requireCheck(!page.next && page.notices.length === 1 && notice.reason === "superseded" &&
        notice.affected === first && notice.affectedVersion === 3);
      const result = await reviewCorrection(binding, env.REVIEW_GRANT, notice);
      requireCheck(result.status === "compared" && result.next === "propose" && result.to.work === head &&
        result.to.archiveSha256 === corrected.sha256 && result.supersedes === original.id &&
        result.changes.some(change => change.field === "summary") && result.sources.length === 1);
      await write(proposal, 1);
      await write(proposal, 1, true);
      break;
    }
    case "panel-v1-claim": {
      const graph = await send({ action: "related", match: { work: first } });
      requireCheck(!graph.next && graph.items.length === 1 && graph.items[0].work === head);
      const row = await read(head, 1);
      requireCheck(row.claimable && row.proposedBy === "agent:critic" && row.revisits.work === first &&
        row.revisits.version === 3);
      await write({ action: "claim", work: head, requestId: id(5), version: 1 }, 2);
      break;
    }
    case "panel-v1-fence": {
      const row = await read(head, 2);
      requireCheck(!row.mine && row.lease.owner === "agent:scout" && !row.expired);
      const result = await send({ action: "finish", work: head, requestId: id(6), version: 2,
        claimId: row.lease.claimId, review: { finding: "Synthetic ownership check.", cites: [0] } }, 409);
      requireCheck(result.error === "claim_required");
      break;
    }
    case "panel-v1-resume": {
      const mine = await send({ action: "related", match: { mine: true } });
      requireCheck(!mine.next && mine.items.length === 1 && mine.items[0].work === head);
      const row = await read(head, 2);
      requireCheck(row.mine && row.lease.claimId === id(5) && row.lease.owner === "agent:scout" &&
        (await send({ action: "updates", work: head })).status === "current");
      const text: string = row.source.activity.findings[2];
      const counts = [...text.matchAll(/(\d+) of (\d+) (MatPES|OMat24)/g)];
      requireCheck(counts.length === 2 && counts[0][3] === "MatPES" && counts[1][3] === "OMat24" &&
        counts.every(match => match[2] === "400"));
      const [a, b] = counts.map(([, n, total]) => Number(total) - Number(n));
      requireCheck(a === 94 && b === 71);
      await write({ action: "finish", work: head, requestId: id(7), version: 2, claimId: row.lease.claimId,
        review: { finding: "Synthetic review of archived arithmetic. Both panel means passed. " +
          "At or below half were " + a + " MatPES and " + b + " OMat24 cases. Cause unresolved.", cites: [0] } }, 3);
      break;
    }
    case "panel-v1-audit": {
      const prior = await read(first, 3), row = await read(head, 3);
      const actions = [...prior.events, ...row.events].map(e => e.actor + "/" + e.action);
      requireCheck(actions.join(",") === "agent:scout/propose,agent:scout/claim,agent:scout/handoff," +
        "agent:critic/revisit,agent:scout/claim,agent:scout/finish" && !prior.outcome &&
        row.outcome.kind === "agent_review" && row.outcome.cites[0] === 0 &&
        row.outcome.finding.includes("94 MatPES and 71 OMat24") && row.revisits.work === first &&
        row.revisits.version === prior.version);
      const before = await send({ action: "updates", work: first });
      requireCheck(before.status === "superseded" && before.head.work === head &&
        before.review.state === "reviewed" && (await send({ action: "updates", work: head })).status === "current");
      break;
    }
  }
  requireCheck(calls === limit);
  return { role, instance, calls, passed: true };
}

export class PanelReview extends WorkflowEntrypoint<Environment, Record<string, never>> {
  async run(event: WorkflowEvent<Record<string, never>>, step: WorkflowStep) {
    const phase = phases.find(([role, instance]) => role === PILOT_ROLE && instance === event.instanceId);
    requireCheck(phase && !event.schedule && event.workflowName === "rhizo-review-" + PILOT_ROLE + "-once" &&
      event.payload && typeof event.payload === "object" && !Array.isArray(event.payload) &&
      Object.keys(event.payload).length === 0);
    return step.do("verified review", { retries: { limit: 0, delay: "1 second" }, timeout: "60 seconds" },
      async () => {
        try { return await runPhase(this.env, phase); }
        catch { throw Error("Pilot phase stopped"); }
      });
  }
}
