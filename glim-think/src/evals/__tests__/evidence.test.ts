import { afterEach, describe, expect, it, vi } from "vitest";
import { completedHour, evidencePeriod, throughputScores } from "../../../evals/evidence";
import { compareScorecards, type EvalClaim } from "../../../evals/scorecards";
import { getModelQualityTrend, getScienceThroughputTrend } from "../store";
import { buildStubEnv, stubLedger } from "../../testing/envStub";

const hour = 3_600_000;
const now = Date.parse("2026-04-16T12:32:12Z");
const opts = { threshold: 0.1, now };
const cell = { n: 8, pass_rate: 1 };
function card(time: number, extra = {}): EvalClaim {
  const stamp = new Date(time).toISOString();
  return {
    claim_id: "run_" + time, claim_type: "ModelScorecard", agent_id: "agent_eval_harness", created_at: stamp,
    claim_data: JSON.stringify({
      generated_at: stamp, window: "per_run", ...completedHour(time), judge_model: "gpt-6-luna",
      scorecard: { "gpt-6.1-sol": { completeness: cell } }, ...extra,
    }),
  };
}

describe("hourly eval evidence", () => {
  afterEach(() => { vi.useRealTimers(); });

  it("compares adjacent hours and rejects duplicate or overlapping samples and judge changes", () => {
    const current = card(now);
    const previous = card(now - hour);
    expect(compareScorecards([current, previous], opts).status).toBe("pass");
    for (const other of [
      card(now - 60_000),
      card(now - hour, { sample_end: "2026-04-16T11:15:00Z", sample_start: "2026-04-16T10:15:00Z" }),
      card(now - hour, { judge_model: "gpt-5.5" }),
      card(now - hour, { sample_end: null }),
      card(now - hour, completedHour(now - 26 * hour)),
      { ...previous, created_at: "2000-01-01T00:00:00Z" },
    ]) expect(compareScorecards([current, other], opts).status).toBe("inconclusive");
  });

  it("preserves valid legacy dates but rejects invalid or future ledger records", () => {
    const stamp = new Date(now).toISOString();
    expect(evidencePeriod({}, stamp, now)).toMatchObject({ start: now - hour, end: now });
    for (const created of ["", "bad", new Date(now + 1).toISOString()]) {
      expect(evidencePeriod({ generated_at: stamp }, created, now)).toBeNull();
    }
  });

  it("does not let retired routes supply a pass or steer the Worker", async () => {
    vi.useFakeTimers().setSystemTime(now);
    const data = { scorecard: { "MiniMax-M2.7": { completeness: cell } } };
    const cards = [card(now, data), card(now - hour, data)];
    expect(compareScorecards(cards, opts).status).toBe("inconclusive");
    const env = buildStubEnv({ LEDGER: stubLedger({ queries: [{
      match: "ModelScorecard", all: cards.map(c => ({ ...c })),
    }] }) });
    expect(await getModelQualityTrend(env)).toEqual({});
  });

  it("excludes expired, zero-sample and missing scores from throughput", async () => {
    vi.useFakeTimers().setSystemTime(now);
    const scorecard = { good: cell, missing: { n: 5 }, empty: { n: 0, mean_score: 1 } };
    const stale = card(now - 25 * hour, { scorecard });
    expect(throughputScores(stale)).toEqual({});
    const env = buildStubEnv({ LEDGER: stubLedger({ queries: [{
      match: "ScienceThroughput", first: { ...card(now, { scorecard }), claim_type: "ScienceThroughput" },
    }] }) });
    expect(await getScienceThroughputTrend(env)).toEqual({ good: { n: 8, score: 1 } });
  });

});
