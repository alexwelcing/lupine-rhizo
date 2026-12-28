import { afterEach, describe, expect, it, vi } from "vitest";
import { measuredLifecycleStage } from "../../../evals/evidence";
import { buildStubEnv, stubLedger } from "../../testing/envStub";
import { getModelQualityProvenance, getModelQualityTrend } from "../store";
import { compareScorecards, persistEvalClaim, readEvalClaims, type EvalClaim } from "../../../evals/scorecards";

const now = Date.parse("2026-04-16T12:30:00Z");
const opts = { threshold: 0.1, now };
const model = (pass_rate: number) => ({ completeness: { n: 20, pass_rate } });
function claim(hoursAgo: number, scorecard: unknown, window = "per_run"): EvalClaim {
  return {
    claim_id: `card_${hoursAgo}`,
    claim_type: "ModelScorecard",
    agent_id: "agent_eval_harness",
    claim_data: JSON.stringify({ scorecard, window }),
    created_at: new Date(now - hoursAgo * 3_600_000).toISOString(),
  };
}
const current = claim(0, { gpt: model(0.8) });
const previous = claim(1, { gpt: model(0.8) });

describe("stored evaluation claims", () => {
  afterEach(() => vi.unstubAllGlobals());

  it("accepts measured verdicts with or without legacy chain metadata", () => {
    const verdict = {
      "hypothesis.stage": "verdict", "hypothesis.outcome": "refuted",
      "hypothesis.resolved": true, "hypothesis.test_name": "contrast",
    };
    expect(measuredLifecycleStage("hypothesis.verdict", verdict)).toBe("verdict");
    expect(measuredLifecycleStage("hypothesis.verdict", { ...verdict, "openinference.span.kind": "CHAIN" })).toBe("verdict");
    expect(measuredLifecycleStage("hypothesis.verdict", { "openinference.span.kind": "CHAIN" })).toBeNull();
  });

  it("reads filtered ledger claims, not the public feed projection", async () => {
    const fetch = vi.fn().mockResolvedValue(Response.json({
      claims: [current, { ...current, agent_id: "other" }, { ...current, claim_type: "other" }, previous],
    }));
    vi.stubGlobal("fetch", fetch);
    const rows = await readEvalClaims("https://worker.example/", "ModelScorecard");
    expect(rows).toEqual([current, previous]);
    const url = fetch.mock.calls[0][0] as URL;
    expect(url.pathname).toBe("/claims");
    expect(url.searchParams.get("claim_type")).toBe("ModelScorecard");
    expect(url.searchParams.get("agent_id")).toBe("agent_eval_harness");
    expect(Number(url.searchParams.get("limit"))).toBeGreaterThanOrEqual(2);
  });

  it("does not turn access failures into an empty history", async () => {
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response("", { status: 403 })));
    await expect(readEvalClaims("https://worker.example", "ModelScorecard")).rejects.toThrow("HTTP 403");
  });

  it("checks both HTTP status and the D1 write result", async () => {
    const fetch = vi.fn()
      .mockResolvedValueOnce(Response.json({ ingested: 0, errors: [{ error: "rejected" }] }))
      .mockResolvedValueOnce(new Response("", { status: 403 }))
      .mockResolvedValueOnce(Response.json({ ingested: 1, errors: [] }));
    vi.stubGlobal("fetch", fetch);
    const write = () => persistEvalClaim("https://worker.example", "test", current);
    await expect(write()).rejects.toThrow("did not confirm");
    await expect(write()).rejects.toThrow("HTTP 403");
    await expect(write()).resolves.toBeUndefined();
    expect(fetch.mock.calls[0][1]).toMatchObject({
      method: "POST", headers: { "X-Internal-Token": "test" }, redirect: "error",
      body: JSON.stringify({ claims: [current] }),
    });
  });
});

describe("eval regression gate", () => {
  it("compares matching production models across the same evaluator set", () => {
    const result = compareScorecards([
      claim(0, { gpt: { ...model(0.9), reasoning: { n: 20, pass_rate: 0.3 } }, claude: model(1) }),
      claim(1, { gpt: { reasoning: { mean_score: 0.2 } } }, "experiment"),
      claim(2, { gpt: { reasoning: { n: 20, pass_rate: 1 }, ...model(0.8) }, claude: model(1) }),
    ], { ...opts, expectedId: current.claim_id });
    expect(result).toMatchObject({
      status: "regression",
      comparisons: [
        { model: "gpt", previous: 0.9, current: 0.6, regressed: true },
        { model: "claude", regressed: false },
      ],
    });
  });

  it("requires a drop strictly greater than the threshold and accepts a threshold of zero", () => {
    const pair = [claim(0, { gpt: model(0.7) }), previous];
    expect(compareScorecards(pair, opts).status).toBe("pass");
    expect(compareScorecards(pair, { now, threshold: 0 }).status).toBe("regression");
    expect(compareScorecards(pair, { now, threshold: NaN }).status).toBe("inconclusive");
  });

  it("does not substitute an earlier pair for a missing, stale or broken run", () => {
    expect(compareScorecards([current, previous], { ...opts, expectedId: "missing" }).status).toBe("inconclusive");
    for (const rows of [
      [], [current], [current, current], [current, claim(25, { gpt: model(1) })],
      [{ ...current, claim_data: "{" }, current, previous],
      [{ ...current, claim_data: JSON.stringify({ generated_at: "2000-01-01", scorecard: { gpt: model(1) } }) }, previous],
      [claim(0, null), current, previous], [current, claim(1, {}, "experiment")],
    ]) {
      expect(compareScorecards(rows, opts).status).toBe("inconclusive");
    }
  });

  it("needs comparable measured data, never imputes missing scores as zero", () => {
    for (const scores of [
      {}, { claude: model(0.8) }, { gpt: {} }, { gpt: { different: { n: 1, pass_rate: 1 } } },
      { gpt: { completeness: { n: 0, pass_rate: 0 } } }, { gpt: { completeness: { n: 10, mean_score: 1 } } },
      { gpt: model(-1) }, { gpt: model(1.1) }, { gpt: model(NaN) },
    ]) {
      expect(compareScorecards([claim(0, scores), previous], opts).status).toBe("inconclusive");
    }
    const excluded = { unknown: model(1), "workers-ai": model(1), "@cf/fast": model(1), "gpt|Theorist": model(1) };
    expect(compareScorecards([claim(0, excluded), claim(1, excluded)], opts).status).toBe("inconclusive");
  });
});

describe("Worker model routing", () => {
  function envFor(...data: unknown[]) {
    return buildStubEnv({
      LEDGER: stubLedger({ queries: [{
        match: "claim_type = 'ModelScorecard'",
        all: data.map(d => ({ claim_data: JSON.stringify(d), created_at: new Date().toISOString() })),
      }] }),
    });
  }

  const production = { window: "per_run", scorecard: { gpt: model(0.8) } };
  const paired = {
    window: "experiment", ab: { axis: "model", baseline: "gpt", candidate: "claude" },
    scorecard: {
      gpt: { test: { n: 10, mean_score: 0.95 } },
      claude: { test: { n: 10, mean_score: 0.8 } },
    },
  };

  it("reads both A/B means without imputing a zero pass rate", async () => {
    const env = envFor(production, paired);
    expect(await getModelQualityProvenance(env)).toBe("experiment");
    expect(await getModelQualityTrend(env)).toEqual({
      gpt: { n: 10, score: 0.95 }, claude: { n: 10, score: 0.8 },
    });
  });

  it("skips stale, candidate-only and prompt experiments instead of treating them as production", async () => {
    const stale = { ...paired, generated_at: "2000-01-01T00:00:00Z" };
    const incomplete = { ...paired, scorecard: { claude: paired.scorecard.claude } };
    const prompt = { ...paired, ab: { ...paired.ab, axis: "prompt" } };
    const env = envFor(stale, incomplete, prompt, production);
    expect(await getModelQualityProvenance(env)).toBe("per_run");
    expect(await getModelQualityTrend(env)).toEqual({ gpt: { n: 20, score: 0.8 } });
    expect(await getModelQualityProvenance(envFor(stale, incomplete, prompt))).toBe("none");
  });

  it("ignores malformed or expired production scores", async () => {
    const env = envFor(
      { ...production, generated_at: "2000-01-01T00:00:00Z" },
      { scorecard: { gpt: model(20), claude: { test: { n: 20 } } } },
    );
    expect(await getModelQualityTrend(env)).toEqual({});
    expect(await getModelQualityProvenance(env)).toBe("none");
  });
});
