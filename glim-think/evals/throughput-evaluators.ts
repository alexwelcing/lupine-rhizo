/** Evaluate only named, observable stages. Each metric can independently
 * abstain when its source measurement is missing. */
import { measuredLifecycleStage } from "./evidence.js";
import { scientificScore } from "./piJudge.js";

// ─── Shared types (identical shape to combo-evaluators) ───

export interface ComboEvalResult {
  name: string;
  score: number; // 0.0 – 1.0
  label: string;
  explanation: string;
  codeScore: number;
  llmScore: number;
  checks: string[];
}

export interface SpanInput {
  id: string;
  name: string;
  attributes: Record<string, unknown>;
}

// ─── Attribute helpers ───

function attrStr(span: SpanInput, key: string): string {
  const v = span.attributes[key];
  return v == null ? "" : String(v);
}

// Offline checks can omit the model. A configured judge failure aborts the batch.
async function llmJudge(prompt: string) {
  if (!process.env.RHIZO_PI_API_KEY) return null;
  return scientificScore("research process quality", prompt);
}

/** Blend code + (optional) LLM score with combo-evaluators' weighting style. */
function blend(
  codeScore: number,
  llm: { score: number; explanation: string } | null,
  codeWeight: number,
): { score: number; llmScore: number; tail: string } {
  if (!llm) {
    return {
      score: Math.round(codeScore * 100) / 100,
      llmScore: 0,
      tail: "",
    };
  }
  const score =
    Math.round((codeScore * codeWeight + llm.score * (1 - codeWeight)) * 100) /
    100;
  return {
    score,
    llmScore: llm.score,
    tail: ` | llm=${llm.score.toFixed(2)}: ${llm.explanation}`,
  };
}

// ═══════════════════════════════════════════════════════════════════
// 1. FALSIFIABILITY  — on hypothesis.formation spans
//    Does the hypothesis state a concrete refutable prediction AND name
//    a discriminative property? A hypothesis you can't lose is worthless.
// ═══════════════════════════════════════════════════════════════════

const PREDICTION_CUES =
  /\b(predict|expect|will|should|if\b.*\bthen|increase|decrease|higher|lower|correlat|greater than|less than|>=?|<=?|differ|outperform|exceed|fall|rise)\b/i;
const FALSIFIER_CUES =
  /\b(refut|falsif|disconfirm|reject|fail(s|ed)? to|would be wrong|null hypothesis|otherwise|unless|disprove)\b/i;
const GENERIC_PROPERTY =
  /^(value|property|metric|result|output|data|number|score|thing)?$/i;

export async function evalFalsifiability(
  span: SpanInput,
): Promise<ComboEvalResult | null> {
  if (measuredLifecycleStage(span.name, span.attributes) !== "formation") return null;

  const checks: string[] = [];
  let codeScore = 0;

  const text = attrStr(span, "hypothesis.text");
  const prop = attrStr(span, "hypothesis.discriminative_property").trim();

  // Check 1: a concrete, directional prediction is stated.
  if (PREDICTION_CUES.test(text)) {
    codeScore += 0.4;
    checks.push("has_prediction");
  } else {
    checks.push("no_prediction");
  }

  // Check 2: an explicit refutation condition is present.
  if (FALSIFIER_CUES.test(text)) {
    codeScore += 0.25;
    checks.push("has_falsifier");
  } else {
    checks.push("no_falsifier");
  }

  // Check 3: a discriminative property is named and not generic boilerplate.
  if (prop && !GENERIC_PROPERTY.test(prop)) {
    codeScore += 0.35;
    checks.push("discriminative_property_specific");
  } else if (prop) {
    checks.push("discriminative_property_generic");
  } else {
    checks.push("no_discriminative_property");
  }

  codeScore = Math.round(codeScore * 100) / 100;

  const llm = await llmJudge(`
A research swarm proposed this hypothesis (formation stage):

"${text.slice(0, 1200)}"

Discriminative property tagged: "${prop || "(none)"}"

Score genuine falsifiability 0.0–1.0. Consider:
1. Is there a concrete, refutable prediction (not a vague aspiration)?
2. Could a single experiment plausibly DISPROVE it?
3. Is the discriminative property a real, measurable quantity?
Penalize unfalsifiable / tautological / "more research needed" framings.
`);

  const b = blend(codeScore, llm, 0.6);
  const label =
    b.score >= 0.7 ? "valid" : b.score >= 0.4 ? "weak" : "unfalsifiable";

  return {
    name: "falsifiability",
    score: b.score,
    label,
    explanation: `code=${codeScore.toFixed(2)}(${checks.join(",")})${b.tail}`,
    codeScore,
    llmScore: b.llmScore,
    checks,
  };
}

// ═══════════════════════════════════════════════════════════════════
// 2. DISCRIMINATIVE POWER — on hypothesis.experiment_design spans
//    Does the design isolate a specific property that SEPARATES the
//    competing hypotheses (vs. a generic "measure stuff" plan)?
// ═══════════════════════════════════════════════════════════════════

const SEPARATION_CUES =
  /\b(distinguish|differentiate|separat|discriminat|contrast|versus|vs\.?|rule out|compet(e|ing)|alternative hypothes|control(?: group)?|ablat|isolate|hold .* constant|vary only)\b/i;

export async function evalDiscriminativePower(
  span: SpanInput,
): Promise<ComboEvalResult | null> {
  if (measuredLifecycleStage(span.name, span.attributes) !== "experiment_design") return null;

  const checks: string[] = [];
  let codeScore = 0;

  const prop = attrStr(span, "hypothesis.discriminative_property").trim();
  const design = attrStr(span, "hypothesis.design");

  // Check 1: a discriminative property is named at all.
  if (prop) {
    codeScore += 0.25;
    checks.push("property_present");
  } else {
    checks.push("property_missing");
  }

  // Check 2: it is specific, not generic boilerplate.
  if (prop && !GENERIC_PROPERTY.test(prop) && prop.length >= 3) {
    codeScore += 0.35;
    checks.push("property_specific");
  } else {
    checks.push("property_generic");
  }

  // Check 3: the design text actually describes separating hypotheses.
  if (SEPARATION_CUES.test(design)) {
    codeScore += 0.4;
    checks.push("design_separates");
  } else {
    checks.push("design_unseparated");
  }

  codeScore = Math.round(codeScore * 100) / 100;

  const llm = await llmJudge(`
A research swarm designed an experiment to test a hypothesis.

Discriminative property: "${prop || "(none)"}"
Experiment design:
"${design.slice(0, 1200)}"

Score discriminative power 0.0–1.0. Consider:
1. Will the measured property actually SEPARATE the competing hypotheses,
   or could every hypothesis produce the same result?
2. Is the property specific (a named, measurable quantity) vs. generic?
3. Are confounds controlled so the signal is attributable?
`);

  const b = blend(codeScore, llm, 0.6);
  const label =
    b.score >= 0.7 ? "strong" : b.score >= 0.4 ? "partial" : "none";

  return {
    name: "discriminative_power",
    score: b.score,
    label,
    explanation: `code=${codeScore.toFixed(2)}(${checks.join(",")})${b.tail}`,
    codeScore,
    llmScore: b.llmScore,
    checks,
  };
}

// ═══════════════════════════════════════════════════════════════════
// 3. RESOLUTION LATENCY — on hypothesis.verdict spans (code-only)
//    A hypothesis that takes days to resolve (or never resolves)
//    starves throughput. Score inversely on wall-clock latency.
// ═══════════════════════════════════════════════════════════════════

const HOUR_MS = 3_600_000;

export async function evalResolutionLatency(
  span: SpanInput,
): Promise<ComboEvalResult | null> {
  if (measuredLifecycleStage(span.name, span.attributes) !== "verdict") return null;

  const checks: string[] = [];
  const latency = span.attributes["hypothesis.resolution_latency_ms"];
  if (typeof latency !== "number" || !Number.isFinite(latency) || latency <= 0) return null;

  // Graded inverse curve: ≤6h excellent → 1.0; degrades to 0 by ~72h.
  const hours = latency / HOUR_MS;
  let codeScore: number;
  if (hours <= 6) {
    codeScore = 1.0;
    checks.push("under_6h");
  } else if (hours <= 12) {
    codeScore = 0.85;
    checks.push("under_12h");
  } else if (hours <= 24) {
    codeScore = 0.65;
    checks.push("under_24h");
  } else if (hours <= 48) {
    codeScore = 0.4;
    checks.push("under_48h");
  } else if (hours <= 72) {
    codeScore = 0.2;
    checks.push("under_72h");
  } else {
    codeScore = 0.05;
    checks.push("over_72h");
  }

  const label =
    codeScore >= 0.65 ? "fast" : codeScore >= 0.2 ? "slow" : "stalled";

  return {
    name: "resolution_latency",
    score: codeScore,
    label,
    explanation: `code=${codeScore.toFixed(2)}(${checks.join(",")}) | latency=${hours.toFixed(2)}h`,
    codeScore,
    llmScore: 0,
    checks,
  };
}

// ═══════════════════════════════════════════════════════════════════
// 4. REFUTATION HEALTH — on hypothesis.verdict spans (code-only)
//    A healthy science loop REFUTES, it doesn't only confirm. Decisive
//    outcomes (confirmed|refuted) beat "inconclusive" dithering.
// ═══════════════════════════════════════════════════════════════════

export async function evalRefutationHealth(
  span: SpanInput,
): Promise<ComboEvalResult | null> {
  if (measuredLifecycleStage(span.name, span.attributes) !== "verdict") return null;

  const outcome = attrStr(span, "hypothesis.outcome");
  const score = outcome === "refuted" ? 1 : 0.8;
  return {
    name: "refutation_health",
    score,
    label: "decisive",
    explanation: `code=${score.toFixed(2)}(${outcome})`,
    codeScore: score,
    llmScore: 0,
    checks: [outcome],
  };
}

// ═══════════════════════════════════════════════════════════════════
// 5. INFORMATION GAIN — on hypothesis.verdict spans (code-only)
//    Proxy: |confidence_delta|. A resolution that barely moved the
//    swarm's belief gained little information regardless of outcome.
// ═══════════════════════════════════════════════════════════════════

export async function evalInformationGain(
  span: SpanInput,
): Promise<ComboEvalResult | null> {
  if (measuredLifecycleStage(span.name, span.attributes) !== "verdict") return null;

  const checks: string[] = [];
  const delta = span.attributes["hypothesis.confidence_delta"];
  if (typeof delta !== "number" || !Number.isFinite(delta) || Math.abs(delta) > 1) return null;
  // An explicitly recorded zero delta remains a real measurement.
  const mag = Math.abs(delta);
  let codeScore: number;
  let label: string;
  if (mag >= 0.4) {
    codeScore = 1.0;
    label = "high";
    checks.push("large_swing");
  } else if (mag >= 0.2) {
    codeScore = 0.7;
    label = "moderate";
    checks.push("moderate_swing");
  } else if (mag >= 0.05) {
    codeScore = 0.4;
    label = "moderate";
    checks.push("small_swing");
  } else {
    codeScore = 0.1;
    label = "low";
    checks.push("negligible_swing");
  }

  return {
    name: "information_gain",
    score: codeScore,
    label,
    explanation: `code=${codeScore.toFixed(2)}(${checks.join(",")}) | |Δconfidence|=${mag.toFixed(3)}`,
    codeScore,
    llmScore: 0,
    checks,
  };
}

// ═══════════════════════════════════════════════════════════════════
// Registry: all throughput evaluators (mirrors COMBO_EVALUATORS shape).
// ═══════════════════════════════════════════════════════════════════

export const THROUGHPUT_EVALUATORS = [
  evalFalsifiability,
  evalDiscriminativePower,
  evalResolutionLatency,
  evalRefutationHealth,
  evalInformationGain,
];
