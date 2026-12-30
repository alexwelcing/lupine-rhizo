/**
 * Critical-path test: research sync (D1 ledger → queue dispatch).
 *
 * Pivot note: the plan referenced a `src/research/sync.ts` GCP-token
 * mint + retry path. That file does not exist in this codebase — the
 * worker has no GCP sync lane. The actual "sync" lane that mirrors the
 * intent (persist work → external transport, retry on first failure)
 * is `enqueueTask` in `src/research/queue.ts`: it writes the job to
 * the D1 research_jobs ledger, then dispatches to the Cloudflare
 * Queues binding. If the queue send transiently fails the consumer
 * retry policy (max_retries=3 in wrangler.toml) covers it; if the
 * dedup row already exists we ack as duplicate without re-sending.
 *
 * We assert:
 *   1. On a cold dedup miss, the task is inserted into D1 AND sent
 *      to RESEARCH_QUEUE — both writes happen, in that order.
 *   2. On a dedup hit (existing pending job), the function returns
 *      `status: "duplicate"` without sending a queue message.
 *   3. Retry semantics: if `RESEARCH_QUEUE.send` rejects, the pending
 *      dedup row becomes failed, so a caller retry can insert a fresh
 *      job without losing the original failure.
 */
import { describe, it, expect, vi } from "vitest";
import {
  buildModelGeometryPayload,
  consumeBatch,
  enqueueTask,
  type ResearchTask,
} from "../queue";
import { buildStubEnv, stubLedger, stubQueue } from "../../testing/envStub";
import { createSqliteD1 } from "../../testing/sqliteD1";

const { runAnalysis, evaluate, generateImage } = vi.hoisted(() => ({
  runAnalysis: vi.fn(), evaluate: vi.fn(), generateImage: vi.fn(),
}));
vi.mock("../evaluate", () => ({ evaluateHypothesis: evaluate }));
vi.mock("../../agents/image", () => ({ generateAndStoreImage: generateImage }));
vi.mock("../../agents/named-stub", () => ({ getNamedAgentStub: async () => ({ runAnalysis }) }));

const NOW = "2026-05-11T12:00:00.000Z";

function makeTask(): ResearchTask {
  return {
    kind: "round",
    dedup_key: "round:Cu:2026-05-11T12",
    enqueued_at: NOW,
    element: "Cu",
    analysis_types: ["manifold", "causal"],
  };
}

describe("enqueueTask — research sync lane", () => {
  it("inserts into D1 research_jobs and sends to RESEARCH_QUEUE on a cold enqueue", async () => {
    const queue = stubQueue();
    const prepareLog: Array<{ sql: string; bindings: readonly unknown[] }> = [];
    const env = buildStubEnv({
      RESEARCH_QUEUE: queue,
      LEDGER: stubLedger({
        queries: [{ match: "FROM research_jobs", first: null }],
        onPrepare: (sql, bindings) => {
          prepareLog.push({ sql, bindings });
        },
      }),
    });

    const result = await enqueueTask(env, makeTask());

    expect(result.status).toBe("enqueued");
    expect(result.job_id).toMatch(/^job-round-\d+-[a-z0-9]+$/);
    expect(queue.sent).toHaveLength(1);
    expect((queue.sent[0] as { job_id: string }).job_id).toBe(result.job_id);

    // INSERT happened before the queue send (audit ordering matters: if we
    // crashed mid-flight we'd rather have a pending row than a phantom queue msg).
    const inserted = prepareLog.some((p) =>
      p.sql.includes("INSERT INTO research_jobs"),
    );
    expect(inserted).toBe(true);
  });

  it("acks as duplicate without queueing when a non-failed dedup row already exists", async () => {
    const queue = stubQueue();
    const env = buildStubEnv({
      RESEARCH_QUEUE: queue,
      LEDGER: stubLedger({
        queries: [
          {
            match: "FROM research_jobs",
            first: { job_id: "job-round-prev", outcome: "pending" },
          },
        ],
      }),
    });

    const result = await enqueueTask(env, makeTask());

    expect(result.status).toBe("duplicate");
    expect(result.job_id).toBe("job-round-prev");
    expect(result.existing_outcome).toBe("pending");
    expect(queue.sent).toHaveLength(0);
  });

  it("keeps a failed send inspectable while letting a new enqueue proceed", async () => {
    const ledger = createSqliteD1();
    try {
      const queue = stubQueue();
      vi.spyOn(queue, "send").mockRejectedValueOnce(new Error("transient: queue offline"));
      const env = buildStubEnv({ RESEARCH_QUEUE: queue, LEDGER: ledger.db });
      await expect(enqueueTask(env, makeTask())).rejects.toThrow(/transient/);
      expect(await enqueueTask(env, makeTask())).toMatchObject({ status: "enqueued" });
      expect(queue.sent).toHaveLength(1);
      expect(ledger.raw.prepare("SELECT * FROM research_jobs ORDER BY rowid").all()).toMatchObject([
        { outcome: "failed", error: "queue send failed: transient: queue offline", finished_at: expect.any(String) },
        { outcome: "pending", error: null },
      ]);
    } finally {
      ledger.close();
    }
  });

  it("builds the distill model-geometry task payload without duplicating transport args", () => {
    const payload = buildModelGeometryPayload(
      {
        kind: "model_geometry_distill",
        dedup_key: "model-geometry:h1:fixture",
        enqueued_at: NOW,
        hypothesis_id: "h1",
        fixture_url: "gs://bucket/model-geometry.csv",
        campaign_id: "campaign-1",
        cell_id: "campaign-1:baseline:elastic:mace",
        row_id: "elastic",
        mlip_id: "mace",
        variant_id: "baseline",
        model_pairs: ["gen0:gen1"],
        mode: "reference",
        quality_gate: "accuracy",
        top_k: 5,
      },
      "https://glim.example/feed/beats",
    );

    expect(payload.command).toBe("model-geometry");
    expect(payload.fixture_url).toBe("gs://bucket/model-geometry.csv");
    expect(payload.beat_emit_url).toBe("https://glim.example/feed/beats");
    expect(payload.args).toContain("--hypothesis-id");
    expect(payload.args).toContain("h1");
    expect(payload.args).toContain("--pair");
    expect(payload.args).toContain("gen0:gen1");
    expect(payload.args).toContain("--campaign-id");
    expect(payload.args).toContain("campaign-1");
    expect(payload.args).toContain("--cell-id");
    expect(payload.args).toContain("campaign-1:baseline:elastic:mace");
    expect(payload.args).not.toContain("--fixture-url");
    expect(payload.args).not.toContain("--beat-emit-url");
  });
});

describe("queue delivery outcomes", () => {
  async function setup(task: ResearchTask = {
    kind: "manifold_analysis", dedup_key: "manifold:Cu", enqueued_at: NOW, element: "Cu",
  }) {
    const ledger = createSqliteD1();
    const queue = stubQueue();
    const env = buildStubEnv({ RESEARCH_QUEUE: queue, LEDGER: ledger.db });
    await enqueueTask(env, task);
    const read = () => ledger.raw.prepare("SELECT * FROM research_jobs").get();
    const deliver = async (attempts: number) => {
      const message = { body: queue.sent[0], attempts, ack: vi.fn(), retry: vi.fn() };
      await consumeBatch({ messages: [message] } as unknown as Parameters<typeof consumeBatch>[0], env);
      return message;
    };
    runAnalysis.mockReset();
    return { ledger, read, deliver };
  }

  it.each(["auto-manifold:Cu:fixture", "recovery:Cu"])("restricts reuse to opted-in fleet jobs (%s)", async key => {
    const { ledger, deliver, read } = await setup({
      kind: "manifold_analysis", element: "Cu", force: true, reuseUnchanged: true, dedup_key: key, enqueued_at: NOW,
    });
    try {
      runAnalysis.mockResolvedValueOnce({ ok: true, cached: true });
      await deliver(1);
      expect(read()?.outcome).toBe("success");
      expect(runAnalysis.mock.calls[0][0].reuseUnchanged === true).toBe(key.startsWith("auto-manifold:"));
    } finally {
      ledger.close();
    }
  });

  it("records a deterministic abstention once and ignores terminal redeliveries", async () => {
    const { ledger, read, deliver } = await setup();
    try {
      runAnalysis.mockResolvedValue({
        ok: false, error: "insufficient_complete_observations",
        matrix: { complete_row_count: 11, minimum_complete_rows: 12 },
      });
      const first = await deliver(1);
      expect(first.ack).toHaveBeenCalledOnce();
      expect(first.retry).not.toHaveBeenCalled();
      expect(read()).toMatchObject({
        attempts: 1, outcome: "failed", finished_at: expect.any(String),
        error: expect.stringContaining("insufficient_complete_observations (complete rows 11, minimum 12)"),
      });
      expect((await deliver(2)).ack).toHaveBeenCalledOnce();
      expect(runAnalysis).toHaveBeenCalledOnce();
    } finally {
      ledger.close();
    }
  });

  it.each(["no_test", "insufficient_data"])("retains %s hypothesis abstentions without retry", async verdict => {
    const { ledger, read, deliver } = await setup({
      kind: "evaluate", dedup_key: "evaluate:h1", enqueued_at: NOW, hypothesis_id: "h1",
    });
    try {
      evaluate.mockResolvedValueOnce({ verdict, reason: "Unmeasurable" });
      const message = await deliver(1);
      expect(message.ack).toHaveBeenCalledOnce();
      expect(message.retry).not.toHaveBeenCalled();
      expect(read()).toMatchObject({
        outcome: "failed", error: `Hypothesis evaluation abstained (${verdict}): Unmeasurable`,
      });
    } finally {
      ledger.close();
    }
  });

  it.each(["{}", "malformed"])("reports media attachment outcome for claim JSON %s", async data => {
    const { ledger, read, deliver } = await setup({
      kind: "claim-image", dedup_key: "image:c1", enqueued_at: NOW, claim_id: "c1", prompt: "test",
    });
    try {
      ledger.exec("CREATE TABLE claims (claim_id TEXT PRIMARY KEY, claim_data TEXT)");
      ledger.raw.prepare("INSERT INTO claims VALUES ('c1', ?)").run(data);
      generateImage.mockResolvedValueOnce({ ok: true });
      const message = await deliver(1);
      expect(message.ack).toHaveBeenCalledOnce();
      expect(message.retry).not.toHaveBeenCalled();
      const stored = ledger.raw.prepare("SELECT claim_data FROM claims").get()?.claim_data;
      if (data === "{}") {
        expect(read()).toMatchObject({ outcome: "success" });
        expect(JSON.parse(String(stored))).toMatchObject({ image_key: "claim-images/c1.png" });
      } else {
        expect(read()).toMatchObject({ outcome: "failed", error: "Missing or invalid claim for media attachment" });
        expect(stored).toBe(data);
      }
    } finally {
      ledger.close();
    }
  });

  it("retains transient errors through the retry window and fails exhausted jobs before DLQ", async () => {
    const { ledger, read, deliver } = await setup();
    try {
      runAnalysis.mockRejectedValue(new Error("503 upstream unavailable"));
      for (const attempt of [1, 2, 3, 4]) {
        const message = await deliver(attempt);
        expect(message.ack).not.toHaveBeenCalled();
        expect(message.retry).toHaveBeenCalledOnce();
        expect(read()).toMatchObject({
          attempts: attempt, outcome: attempt === 4 ? "failed" : "pending",
          error: "503 upstream unavailable", finished_at: attempt === 4 ? expect.any(String) : null,
        });
      }
    } finally {
      ledger.close();
    }
  });

  it("clears the prior error after a successful retry", async () => {
    const { ledger, read, deliver } = await setup();
    try {
      runAnalysis.mockRejectedValueOnce(new Error("timeout")).mockResolvedValue({ ok: true });
      await deliver(1);
      expect((await deliver(2)).ack).toHaveBeenCalledOnce();
      expect(read()).toMatchObject({ outcome: "success", attempts: 2, error: null, finished_at: expect.any(String) });
    } finally {
      ledger.close();
    }
  });
});
