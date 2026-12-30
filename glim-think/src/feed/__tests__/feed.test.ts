/**
 * Critical-path test: feed serve.
 *
 * Exercises `handleFeedRoute` end-to-end against stubbed D1 + R2.
 * The dashboard hits these endpoints every few seconds — a regression
 * here breaks the whole front page. We assert:
 *
 *   1. Each per-section endpoint returns the shape declared in
 *      `openapi.ts` (swarm has agent objects with status/task/last_seen,
 *      experiments has the 3 categorised arrays, etc.).
 *   2. The back-compat `/feed` union endpoint contains all sections.
 *   3. Unknown `/feed/*` paths return null (router falls through).
 *
 * Stubs operate at the binding boundary — we do not call the real
 * D1 or R2 service. The cache global is replaced with a noop cache
 * so the section's cache-API write doesn't blow up under node.
 */
import { describe, it, expect, beforeAll, vi } from "vitest";
import { createSqliteD1 } from "../../testing/sqliteD1";
import { handleFeedRoute } from "../split";
import { buildStubEnv, stubLedger, stubArtifacts } from "../../testing/envStub";

// `caches.default` is a workerd-only global. The split.ts handler uses
// it for SWR caching. In node we replace it with a no-op cache that
// always misses so the build path runs unconditionally.
beforeAll(() => {
  const noopCache = {
    match: async () => undefined,
    put: async () => undefined,
    delete: async () => false,
  };
  // The `caches` global in workerd is a CacheStorage with a `.default`.
  (globalThis as unknown as { caches: { default: typeof noopCache } }).caches = {
    default: noopCache,
  };
});

const FIXED_NOW = "2026-05-11T12:00:00.000Z";

function makeEnv() {
  return buildStubEnv({
    LEDGER: stubLedger({
      queries: [
        {
          match: "FROM cron_runs",
          all: [{ started_at: FIXED_NOW, outcome: "ok" }],
        },
        {
          match: "FROM claims\n        WHERE agent_id",
          all: [{ created_at: FIXED_NOW }],
        },
        {
          match: "FROM records ORDER BY timestamp DESC LIMIT 1",
          all: [{ timestamp: FIXED_NOW, element: "Cu" }],
        },
        {
          match: "FROM pending_experiments WHERE status = 'pending'",
          all: [{ n: 3 }],
        },
        {
          match: "FROM pending_experiments",
          all: [
            {
              experiment_id: "exp-1",
              element: "Cu",
              potential_label: "EAM",
              status: "pending",
              discriminative_property: "lattice_constant",
              hypothesis_id: "h-1",
              created_at: FIXED_NOW,
            },
            {
              experiment_id: "exp-2",
              element: "Au",
              potential_label: "MEAM",
              status: "completed",
              discriminative_property: "bulk_modulus",
              hypothesis_id: "h-2",
              created_at: FIXED_NOW,
            },
          ],
        },
        {
          match: "FROM records ORDER BY timestamp DESC LIMIT 10",
          all: [{ agent_id: "manifold-a", element: "Cu", property: "a0", timestamp: FIXED_NOW }],
        },
      ],
    }),
    ARTIFACTS: stubArtifacts({
      objects: {
        "diary/latest.json": { entries: [{ note: "ok" }] },
        "metrics/latest.json": { fps: 60 },
        "broadcasts/latest.json": { title: "hourly tick" },
      },
    }),
  });
}

describe("handleFeedRoute", () => {
  it("returns swarm status with all 5 agents shaped per the dashboard contract", async () => {
    const env = makeEnv();
    const res = await handleFeedRoute(
      new Request("https://worker.dev/feed/swarm"),
      env,
    );
    expect(res).not.toBeNull();
    const body = (await res!.json()) as Record<string, { status: string; task: string; last_seen: string }>;
    expect(body.experiment.task).toBe("3 experiments queued");
    expect(body.theorist.last_seen).toBe(FIXED_NOW);
    for (const key of ["orchestrator", "manifold", "causal", "theorist", "experiment"]) {
      expect(body[key]).toBeDefined();
      expect(body[key].status).toMatch(/^(active|idle)$/);
      expect(typeof body[key].task).toBe("string");
      expect(typeof body[key].last_seen).toBe("string");
    }
  });

  it("batches swarm reads and keeps other agents available when a table is missing", async () => {
    const ledger = createSqliteD1();
    const batch = vi.spyOn(ledger.db, "batch");
    const env = buildStubEnv({ LEDGER: ledger.db });
    const swarm = async () => {
      const response = await handleFeedRoute(new Request("https://worker.dev/feed/swarm"), env);
      return await response!.json();
    };
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(new Date(FIXED_NOW));
    try {
      ledger.exec(`
        CREATE TABLE cron_runs (cron_name TEXT, started_at TEXT, outcome TEXT);
        CREATE TABLE claims (agent_id TEXT, created_at TEXT);
        CREATE TABLE records (timestamp TEXT, element TEXT);
        CREATE TABLE pending_experiments (status TEXT);
        INSERT INTO cron_runs VALUES ('research-orchestrator', '${FIXED_NOW}', 'success');
        INSERT INTO claims VALUES ('theorist+old-model', '2026-05-11T10:30:00.000Z');
        INSERT INTO records VALUES ('${FIXED_NOW}', 'Cu');
        INSERT INTO pending_experiments VALUES ('pending'), ('completed'), ('pending');
      `);
      const expected = {
        orchestrator: { task: "Hourly tick · last success" },
        theorist: { status: "idle", last_seen: "2026-05-11T10:30:00.000Z" },
        experiment: { task: "2 experiments queued" },
      };
      expect(await swarm()).toMatchObject({ ...expected, manifold: { task: "PCA on Cu" } });
      expect(batch).toHaveBeenCalledTimes(1);
      expect(batch.mock.calls[0][0]).toHaveLength(4);
      expect(ledger.readQueries()).toHaveLength(4);

      ledger.exec(`INSERT INTO claims VALUES ('theorist+claude-test+literature-grounded', '${FIXED_NOW}')`);
      expect(await swarm()).toMatchObject({ theorist: { status: "active", model: "claude-test" } });
      ledger.exec("DELETE FROM claims WHERE agent_id LIKE 'theorist+claude-%'");
      ledger.exec("DROP TABLE records");
      expect(await swarm()).toMatchObject({ ...expected, manifold: { status: "idle" } });
    } finally {
      vi.useRealTimers();
      ledger.close();
    }
  });

  it("withholds legacy hypothesis confidence without masking unrelated claims", async () => {
    const ledger = createSqliteD1();
    const env = buildStubEnv({ LEDGER: ledger.db });
    try {
      ledger.exec(`
        CREATE TABLE hypotheses (id, title, status, confidence, evidence_ids, agent_id, created_at, updated_at);
        INSERT INTO hypotheses VALUES ('h_lam_consistency_Cu','MACE+CHGNet+Orb agree on Cu elastic constants','testing',0.85,NULL,NULL,NULL,NULL);
        CREATE TABLE claims (claim_id, agent_id, claim_type, claim_data, description, confidence, created_at);
        INSERT INTO claims VALUES ('old','theorist+legacy','AutoHypothesisEvaluation','{}','legacy',0.85,'2026-06-02'),
          ('other','simulator','Other','{}','other',0.6,'2026-06-01');
      `);
      const hypotheses = await handleFeedRoute(new Request("https://worker.dev/feed/hypotheses"), env);
      expect(await hypotheses!.json()).toMatchObject([{ test_name: "elastic_spread", confidence: null }]);
      const claims = await handleFeedRoute(new Request("https://worker.dev/feed/recent-claims"), env);
      expect(await claims!.json()).toMatchObject([{ confidence: null, model: "legacy" }, { confidence: 0.6 }]);
    } finally {
      ledger.close();
    }
  });

  it("returns experiments split into hypotheticals / provens / disproven", async () => {
    const env = makeEnv();
    const res = await handleFeedRoute(
      new Request("https://worker.dev/feed/experiments"),
      env,
    );
    const body = (await res!.json()) as {
      hypotheticals: unknown[];
      provens: unknown[];
      disproven: unknown[];
    };
    expect(Array.isArray(body.hypotheticals)).toBe(true);
    expect(Array.isArray(body.provens)).toBe(true);
    expect(Array.isArray(body.disproven)).toBe(true);
    expect(body.hypotheticals).toHaveLength(1);
    expect(body.provens).toHaveLength(1);
  });

  it("serves the back-compat /feed union endpoint with all sections present", async () => {
    const env = makeEnv();
    const res = await handleFeedRoute(new Request("https://worker.dev/feed"), env);
    expect(res).not.toBeNull();
    const body = (await res!.json()) as Record<string, unknown>;
    for (const key of [
      "status",
      "swarm_status",
      "hypotheticals",
      "provens",
      "disproven",
      "diary",
      "metrics",
      "broadcast",
      "recent_activity",
    ]) {
      expect(body[key]).toBeDefined();
    }
    expect(body.status).toBe("live");
  });

  it("returns null for non-/feed paths so the caller can fall through", async () => {
    const env = makeEnv();
    const res = await handleFeedRoute(new Request("https://worker.dev/health"), env);
    expect(res).toBeNull();
  });
});
