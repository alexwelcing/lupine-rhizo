/**
 * Eval regression gate + Evolver auto-revert backstop.
 *
 * The Evolver (evals/evolver.ts) opens pull requests for prompt/criteria
 * variants that win its A/B test; a human reviews and merges them. This is
 * the safety net after merge: it compares the two most recent
 * ModelScorecard claims and fails CI if any model's mean pass-rate dropped
 * more than the threshold. With AUTO_REVERT=1, a detected regression also
 * reverts the most recent `evolver:auto` commit — but only if that commit
 * is confined to the Evolver's allowlist (glim-think/src/registry/), never
 * touching logic/infra. Fails closed.
 *
 * Usage:
 *   npx tsx evals/regression-gate.ts [--threshold 0.10] [--dry-run]
 *                                    [--seed-regression]
 *
 * Exit codes: 0 pass, 1 regression, 2 inconclusive (includes read failures).
 * Jobs set EVAL_RUN_ID to prevent reusing old cards when no new spans arrive.
 */
import { appendFileSync } from "node:fs";
import { execSync } from "node:child_process";
import { compareScorecards, readEvalClaims, type EvalClaim } from "./scorecards.js";

const WORKER_URL =
  process.env.WORKER_URL ?? "https://glim-think-v1.aw-ab5.workers.dev";
const THRESHOLD = (() => {
  const i = process.argv.indexOf("--threshold");
  if (i >= 0) return Number(process.argv[i + 1]);
  return Number(process.env.EVAL_REGRESSION_THRESHOLD?.trim() || "0.10");
})();
const DRY_RUN = process.argv.includes("--dry-run");
const SEED_REGRESSION = process.argv.includes("--seed-regression");
const AUTO_REVERT = process.env.AUTO_REVERT === "1";
const ALLOWLIST_PREFIX = "glim-think/src/registry/";

function summary(lines: string[]): void {
  const text = lines.join("\n") + "\n";
  process.stdout.write(text);
  const f = process.env.GITHUB_STEP_SUMMARY;
  if (f) {
    try {
      // Append, don't clobber other steps' summaries.
      appendFileSync(f, text);
    } catch {
      /* non-fatal */
    }
  }
}

function dryRunClaims(): EvalClaim[] {
  const now = Date.now();
  return [SEED_REGRESSION ? 0.60 : 0.85, 0.82].map((pass_rate, i) => ({
    claim_id: `dry_${i}`,
    claim_type: "ModelScorecard",
    agent_id: "agent_eval_harness",
    created_at: new Date(now - i * 3_600_000).toISOString(),
    claim_data: JSON.stringify({
      window: "per_run",
      scorecard: { "gpt-6.1-sol": { completeness: { n: 20, pass_rate } } },
    }),
  }));
}

function revertLastEvolverCommit(): void {
  const sha = execSync(`git log --grep "evolver:auto" -n1 --format=%H`)
    .toString()
    .trim();
  if (!sha) {
    summary(["⚠️ regression detected but no `evolver:auto` commit to revert."]);
    return;
  }
  const stat = execSync(`git show --stat --format= --name-only ${sha}`)
    .toString()
    .trim()
    .split("\n")
    .filter(Boolean);
  const outside = stat.filter((p) => !p.startsWith(ALLOWLIST_PREFIX));
  if (outside.length > 0) {
    summary([
      `🛑 Refusing to auto-revert ${sha.slice(0, 9)} — it touches paths`,
      `outside ${ALLOWLIST_PREFIX}: ${outside.join(", ")}.`,
      "Manual intervention required (fails closed).",
    ]);
    process.exit(1);
  }
  if (DRY_RUN) {
    summary([`(dry-run) would revert ${sha.slice(0, 9)} (registry-only ✓).`]);
    return;
  }
  execSync(`git revert --no-edit ${sha}`);
  execSync(`git push`);
  summary([`↩️ Auto-reverted \`evolver:auto\` commit ${sha.slice(0, 9)}.`]);
}

function inconclusive(reason: string): void {
  summary(["## Eval regression gate — INCONCLUSIVE", "", reason]);
  process.exitCode = 2;
}

async function main(): Promise<void> {
  const claims = DRY_RUN ? dryRunClaims() : await readEvalClaims(WORKER_URL, "ModelScorecard");
  const runId = process.env.EVAL_RUN_ID;
  const result = compareScorecards(claims, {
    threshold: THRESHOLD,
    expectedId: !DRY_RUN && runId ? `model_scorecard_${runId}` : undefined,
  });
  if (result.status === "inconclusive") return inconclusive(result.reason);

  summary([
    `## Eval regression gate — ${result.status === "pass" ? "PASS" : "FAIL (REGRESSION)"}`,
    "",
    `${result.previousAt} → ${result.currentAt} (threshold ${THRESHOLD})`,
    "",
    "| model | prev | cur | Δ | result |",
    "|---|---|---|---|---|",
    ...result.comparisons.map(({ model, previous, current, delta, regressed }) =>
      `| ${model} | ${previous.toFixed(3)} | ${current.toFixed(3)} | ${delta.toFixed(3)} | ${regressed ? "regressed" : "pass"} |`,
    ),
  ]);
  if (result.status === "regression") {
    process.exitCode = 1;
    if (AUTO_REVERT) revertLastEvolverCommit();
  }
}

main().catch((e) => {
  if (process.exitCode === 1) summary([`Auto-revert failed: ${String(e)}`]);
  else inconclusive(`Could not evaluate: ${String(e)}`);
});
