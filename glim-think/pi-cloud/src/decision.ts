import { matchEvidence as elastic } from "./benchmark";
import { alloy } from "./alloy";

export function matchEvidence(value: string) {
  return value === alloy.evidence ? alloy : elastic(value);
}

export type Observation = { result: string, source: string };
export type Proposal = {
  id: string, evidence: string, hypothesis: string, criterion: string, observation?: Observation,
};
export type FollowUp = { id: string, kind: "proposed" | "observed", text: string, source?: string };
type Human = { author: "human", savedAt: number };
export type Decision = Proposal & Human & { material?: string, updates: (FollowUp & Human)[] };
export type Critique = { author: "pi", startedAt: number, answer?: string };

export const uuid = /^[a-f0-9]{8}-[a-f0-9]{4}-4[a-f0-9]{3}-[89ab][a-f0-9]{3}-[a-f0-9]{12}$/;
function field(value: unknown, limit = 1000): value is string {
  return typeof value === "string" && !!value.trim() && value.length <= limit;
}

// Whitelist client fields. The object's signed subject owns this record.
// Only the server can assign authorship, timestamps and the evidence snapshot.
export function proposal(input: Proposal): (Proposal & { material: string }) | undefined {
  const selected = matchEvidence(input.evidence);
  if (!field(input.id) || !uuid.test(input.id) || !selected ||
      !field(input.hypothesis) || !field(input.criterion)) return;
  const { id, hypothesis, criterion, observation } = input;
  const { material, evidence } = selected;
  const base = { id, material, evidence, hypothesis, criterion };
  if (observation === undefined) return base;
  if (!field(observation?.result) || !field(observation?.source, 300)) return;
  return { ...base, observation: { result: observation.result, source: observation.source } };
}

export function followUp(input: FollowUp): FollowUp | undefined {
  if (!field(input.id) || !uuid.test(input.id) || !field(input.text)) return;
  const { id, kind, text, source } = input;
  if (kind === "proposed" && source === undefined) return { id, kind, text };
  if (kind === "observed" && field(source, 300)) return { id, kind, text, source };
}

export function prompt({ evidence, hypothesis, criterion }: Proposal) {
  return [
    evidence,
    "Critique the following proposed hypothesis and falsification criterion. " +
    "Check whether the test could refute the hypothesis. No outcome is supplied. Do not invent a result.",
    JSON.stringify({ hypothesis, criterion }),
  ].join("\n\n");
}
