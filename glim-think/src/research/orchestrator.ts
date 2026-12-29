/**
 * Phase E — auto research orchestrator.
 *
 * Runs once per hour (after the broadcast cron) to keep the research
 * loop moving without human input. Each tick:
 *
 *   1. Picks the next element from a rotating window stored in KV.
 *   2. Enqueues a research round (manifold + causal analysis on that
 *      element's records).
 *   3. Enqueues a literature investigation for the leading hypothesis
 *      title (rotates through active hypotheses).
 *   4. Rotates separately through registered tests. Enqueues a new attempt
 *      only if the last one cannot be reproduced against current inputs.
 *
 * State stored in KV under `research:rotation`:
 *   {
 *     element_idx: number,           // index into ROTATION_ELEMENTS
 *     hypothesis_idx: number,        // index into active list
 *     test_idx: number,              // index into active registered tests
 *     last_tick: ISO timestamp
 *   }
 *
 * Idempotency comes from the queue's dedup_key — running this twice in
 * the same hour just coalesces.
 */
import type { Env } from "../types";
import { hypothesisTest, latestHypothesisTest, registeredHypotheses } from "./hypothesisTests";
import { enqueueTask } from "./queue";

const ROTATION_ELEMENTS = [
  "Al", "Cu", "Ni", "Ag", "Au", "Pt", "Pd", "Pb",
  "Fe", "Cr", "Mo", "W", "V", "Nb", "Ta",
];

const ROTATION_KEY = "research:rotation";

const QUERY_STOPWORDS = new Set([
  "a", "an", "the", "and", "andnot", "or", "not", "of", "to", "in", "on", "for", "from",
  "with", "by", "as", "at", "is", "are", "be", "that", "which", "this", "these", "than",
  "does", "will", "can", "have", "has", "across", "under", "show", "shows", "agree",
  "share", "all", "hypothesis", "whether", "we", "if", "then",
]);

// Automatic titles are prose, not search syntax. Keep whole terms (including
// short element symbols and formulas) so a cut cannot leave a dangling operator.
function literatureKeywords(title: string): string {
  const terms = new Map<string, string>();
  for (const [word] of title.normalize("NFKC").matchAll(/[\p{L}\p{N}]+/gu)) {
    const key = word.toLowerCase();
    if (terms.has(key) || !/\p{L}/u.test(word) || word.length > 40) continue;
    if (QUERY_STOPWORDS.has(key) && !/^(?:In|As|Be)$/.test(word)) continue;
    if (word.length === 1 && /[a-z]/.test(word)) continue;
    if ([...terms.values(), word].join(" ").length > 120) break;
    terms.set(key, word);
    if (terms.size === 8) break;
  }
  return [...terms.values()].join(" ");
}

interface RotationState {
  element_idx: number;
  hypothesis_idx: number;
  test_idx?: number;
  last_tick: string | null;
}

async function loadRotation(env: Env): Promise<RotationState> {
  try {
    const raw = await env.CONFIG.get(ROTATION_KEY);
    if (!raw) return { element_idx: 0, hypothesis_idx: 0, last_tick: null };
    return JSON.parse(raw) as RotationState;
  } catch {
    return { element_idx: 0, hypothesis_idx: 0, last_tick: null };
  }
}

async function saveRotation(env: Env, state: RotationState): Promise<void> {
  await env.CONFIG.put(ROTATION_KEY, JSON.stringify(state));
}

// Stable ordering keeps unregistered hypotheses in the literature rotation
// without letting them stall the evaluation queue. Include testing rows so
// fresh evidence can replace a stale screen from the old evaluator.
async function activeAt(env: Env, index: number, registered = false) {
  const lookup = env.LEDGER.prepare(
    `SELECT id, title FROM hypotheses
      WHERE status IN ('proposed','testing')
      ${registered ? "AND (id, title) IN (SELECT key, value FROM json_each(?))" : ""}
      ORDER BY created_at, id LIMIT 1 OFFSET ?`,
  );
  const at = (i: number) => (registered ? lookup.bind(registeredHypotheses, i) : lookup.bind(i))
    .first<{ id: string; title: string }>();
  const target = await at(index);
  if (target || index === 0) return { target, next: target ? index + 1 : 0 };
  const first = await at(0);
  return { target: first, next: first ? 1 : 0 };
}

export interface OrchestratorTickResult {
  enqueued: Array<{ kind: string; dedup_key: string; status: string }>;
  rotation: RotationState;
  notes: string[];
}

export async function runOrchestratorTick(
  env: Env,
  recordEvaluation?: (receipt: string) => void,
): Promise<OrchestratorTickResult> {
  const state = await loadRotation(env);
  const enqueued: OrchestratorTickResult["enqueued"] = [];
  const notes: string[] = [];

  const element =
    ROTATION_ELEMENTS[state.element_idx % ROTATION_ELEMENTS.length];

  // 1. Research round on the current element
  const roundDedup = `auto-round:${element}:${new Date().toISOString().slice(0, 13)}`;
  const round = await enqueueTask(env, {
    kind: "round",
    dedup_key: roundDedup,
    enqueued_at: new Date().toISOString(),
    element,
    analysis_types: ["manifold", "causal"],
  });
  enqueued.push({ kind: "round", dedup_key: roundDedup, status: round.status });

  // 2. An unchanged abstention needs new observations, not another model call.
  const literature = await activeAt(env, state.hypothesis_idx);
  const evaluation = await activeAt(env, state.test_idx ?? 0, true);
  const candidate = evaluation.target;
  // Only this registered item's evidence read can be deferred. An unreadable
  // attempt is never permission to queue another one. Keep producer failures,
  // selection and rotation writes outside this catch.
  let lookupFailure: Error | undefined;
  let needsTest = false;
  if (candidate) {
    try {
      needsTest = !await latestHypothesisTest(env.LEDGER, candidate);
    } catch {
      // The heartbeat is public. Only the exact registered ID is safe here.
      if (!hypothesisTest(candidate)) throw new Error("Unregistered test lookup failed");
      lookupFailure = new Error("Registered test lookup failed for " + candidate.id);
    }
  }
  if (candidate && needsTest) {
    const stamp = new Date().toISOString();
    const evalDedup = `auto-eval:${candidate.id}:${stamp.slice(0, 13)}`;
    const evalResult = await enqueueTask(env, {
      kind: "evaluate", dedup_key: evalDedup, enqueued_at: stamp, hypothesis_id: candidate.id,
    });
    recordEvaluation?.(evalResult.job_id);
    enqueued.push({ kind: "evaluate", dedup_key: evalDedup, status: evalResult.status });
  } else if (!lookupFailure) {
    recordEvaluation?.(candidate ? "reproduced" : "no registered test");
    notes.push(candidate ? `${candidate.id}: current test reproduced, skipped evaluation` : "no registered test");
  }

  const target = literature.target;
  const litQuery = target && literatureKeywords(target.title);
  if (target && litQuery) {
    const litDedup = `auto-lit:${target.id}:${new Date().toISOString().slice(0, 10)}`;
    const lit = await enqueueTask(env, {
      kind: "literature",
      dedup_key: litDedup,
      enqueued_at: new Date().toISOString(),
      query: litQuery,
      max: 5,
    });
    enqueued.push({ kind: "literature", dedup_key: litDedup, status: lit.status });
  } else if (target) {
    notes.push("no searchable terms in hypothesis title — skipped literature");
  } else {
    notes.push("no active hypotheses — skipped evaluate + literature");
  }

  const next: RotationState = {
    element_idx: (state.element_idx + 1) % ROTATION_ELEMENTS.length,
    hypothesis_idx: literature.next,
    test_idx: evaluation.next,
    last_tick: new Date().toISOString(),
  };
  await saveRotation(env, next);
  // Surface the failed check to recordCronRun after independent work and
  // cursor persistence. Revisit on normal wrap without replaying a delivery.
  if (lookupFailure) throw lookupFailure;
  notes.push(`next element=${ROTATION_ELEMENTS[next.element_idx]}`);

  return { enqueued, rotation: next, notes };
}
