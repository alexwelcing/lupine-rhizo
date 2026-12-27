import { afterEach, describe, expect, it, vi } from "vitest";

vi.mock("cloudflare:workers", () => ({
  WorkflowEntrypoint: class WorkflowEntrypointMock<EnvType = unknown> {
    protected env!: EnvType;
  },
}));

import { ensureAgendaSchema } from "../../agenda";
import { checkAccess, isGatedRoute } from "../../middleware/access";
import { ensureResourceFabricSchema } from "../../resource-fabric";
import { handleResearchWorkflowRoute } from "../workflows";
import { MlipBaselineGridWorkflow } from "../mlipBaselineCloudflareWorkflow";
import {
  buildMlipBaselineGrid,
  dispatchQueuedMlipBaselineCells,
  ensureMlipBaselineSchema,
  estimateMlipBaselineCost,
  finalizeMlipBaselineRun,
  getMlipBaselineRun,
  getMlipBaselinePollState,
  getMlipBaselineSummary,
  MLIP_BASELINE_WORKFLOW_ID,
  preflightMlipBaselineRun,
  recordMlipBaselineBeat,
  writeMlipBaselineReportArtifacts,
  type MlipBaselineCellRecord,
  type MlipBaselineRunRecord,
} from "../mlipBaselineGrid";
import { buildStubEnv, stubConfig, stubLedger, stubQueue } from "../../testing/envStub";
import { createMemoryR2, createSqliteD1 } from "../../testing/sqliteD1";
import type { Env } from "../../types";

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function run(overrides: Partial<MlipBaselineRunRecord> = {}): MlipBaselineRunRecord {
  return {
    run_id: "baseline-run",
    workflow_instance_id: "wf-1",
    hypothesis_id: "h",
    title: "MLIP baseline",
    status: "awaiting_results",
    profile: "lab-gcp-gpu",
    fixture_id: "canonical-structures-v2",
    manifest_url: "gs://inputs/canonical-structures-v2/manifest.json",
    artifact_prefix: "gs://outputs/baseline-run",
    max_dollars_per_hour: 20,
    requested_max_active_gpu_cells: 10,
    max_active_gpu_cells: 10,
    max_poll_waves: 72,
    rows_json: "[]",
    mlips_json: "[]",
    cost_estimate_json: JSON.stringify(estimateMlipBaselineCost("lab-gcp-gpu", 10, 20)),
    report_r2_key: null,
    error: null,
    created_at: "2026-05-22T00:00:00.000Z",
    updated_at: "2026-05-22T00:00:00.000Z",
    started_at: "2026-05-22T00:00:00.000Z",
    finished_at: null,
    ...overrides,
  };
}

function cell(overrides: Partial<MlipBaselineCellRecord> = {}): MlipBaselineCellRecord {
  return {
    cell_id: "baseline-run:baseline:elastic_constants:mace-mp-0",
    run_id: "baseline-run",
    row_id: "elastic_constants",
    mlip_id: "mace-mp-0",
    status: "queued",
    target_job: "mlip-cell-mace",
    manifest_url: "gs://inputs/canonical-structures-v2/manifest.json",
    task_name: null,
    operation_name: null,
    accuracy_score: null,
    accuracy_unit: null,
    speed_score: null,
    speed_unit: null,
    metrics_json: null,
    artifact_uri: null,
    trace_id: null,
    span_id: null,
    retry_count: 0,
    error: null,
    created_at: "2026-05-22T00:00:00.000Z",
    updated_at: "2026-05-22T00:00:00.000Z",
    enqueued_at: null,
    completed_at: null,
    ...overrides,
  };
}

function envWithBaseline(
  onPrepare?: (sql: string, bindings: readonly unknown[]) => void,
  records: { run?: MlipBaselineRunRecord; cells?: MlipBaselineCellRecord[] } = {},
  overrides: Partial<Env> = {},
) {
  const runRow = (records.run ?? run()) as unknown as Record<string, unknown>;
  return buildStubEnv({
    TASKS_CONSUMER_URL: "https://tasks.example.run.app",
    MLIP_BASELINE_GRID: {
      create: vi.fn(async ({ id }: { id?: string }) => ({ id: id ?? "wf-1" })),
      get: vi.fn(),
      createBatch: vi.fn(),
    } as never,
    LEDGER: stubLedger({
      onPrepare,
      queries: [
        { match: "FROM mlip_baseline_runs", first: runRow, all: [runRow] },
        { match: "FROM mlip_baseline_cells", all: (records.cells ?? [cell()]) as unknown as Record<string, unknown>[] },
      ],
    }),
    ...overrides,
  });
}

describe("mlip baseline grid workflow", () => {
  it("expands the baseline grid to exactly 25 cells", () => {
    const cells = buildMlipBaselineGrid("r", "gs://inputs/manifest.json", "lab-gcp-gpu");

    expect(cells).toHaveLength(25);
    expect(cells[0]).toMatchObject({
      cell_id: "r:baseline:elastic_constants:mace-mp-0",
      target_job: "mlip-cell-mace",
    });
    expect(new Set(cells.map((c) => `${c.row_id}:${c.mlip_id}`)).size).toBe(25);
  });

  it("caps active GPU cells by the configured hourly budget", () => {
    const estimate = estimateMlipBaselineCost("lab-gcp-gpu", 25, 20);

    expect(estimate.active_cells).toBeLessThanOrEqual(25);
    expect(estimate.estimated_hourly_usd).toBeLessThanOrEqual(20);
    expect(estimate.per_cell_hourly_usd).toBeGreaterThan(0);
  });

  it("starts the Cloudflare Workflow when creating a Lab baseline run", async () => {
    const env = envWithBaseline();
    const response = await handleResearchWorkflowRoute(
      env,
      new URL(`https://worker.test/research/workflows/${MLIP_BASELINE_WORKFLOW_ID}/campaigns`),
      "POST",
      JSON.stringify({ run_id: "baseline-run", profile: "lab-gcp-gpu" }),
    );
    const body = await response?.json() as { workflow_started: boolean; report_url: string };

    expect(response?.status).toBe(202);
    expect(body.workflow_started).toBe(true);
    expect(body.report_url).toContain("/report");
    expect(env.MLIP_BASELINE_GRID?.create).toHaveBeenCalled();
  });

  it("renders a public JSON report from D1 state", async () => {
    const response = await handleResearchWorkflowRoute(
      envWithBaseline(),
      new URL(`https://worker.test/research/workflows/${MLIP_BASELINE_WORKFLOW_ID}/campaigns/baseline-run/report?format=json`),
      "GET",
      "",
    );
    const body = await response?.json() as { schema: string; cells: unknown[] };

    expect(response?.status).toBe(200);
    expect(body.schema).toBe("lupine.mlip_baseline_grid.report.v1");
    expect(body.cells).toHaveLength(1);
  });

  it("marks V2 row-native cells as baseline release-ready", async () => {
    const response = await handleResearchWorkflowRoute(
      envWithBaseline(undefined, {
        run: run({ status: "completed", finished_at: "2026-05-22T00:01:00.000Z" }),
        cells: [
          cell({
            cell_id: "baseline-run:baseline:forces:chgnet",
            row_id: "forces",
            mlip_id: "chgnet",
            status: "completed",
            accuracy_score: 0.91,
            accuracy_unit: "row_native_physical_score",
            speed_score: 4.2,
            speed_unit: "structures_per_second",
            artifact_uri: "gs://outputs/cell_result.json",
            metrics_json: JSON.stringify({
              profile: "lab-gcp-gpu",
              fixture_id: "canonical-structures-v2",
              manifest_url: "gs://inputs/canonical-structures-v2/manifest.json",
              n_structures: 5,
              fixture_contract: {
                schema: "lupine.mlip.fixture_manifest.v2",
                release_ready: true,
                manifest_hash: "sha256:test",
              },
              row_metrics: { primary_metric: "force_rmse_ev_per_angstrom" },
            }),
          }),
        ],
      }),
      new URL(`https://worker.test/research/workflows/${MLIP_BASELINE_WORKFLOW_ID}/campaigns/baseline-run/report?format=json`),
      "GET",
      "",
    );
    const body = await response?.json() as {
      release_gate: { ready: boolean };
      cells: Array<{ readiness: { score: number; label: string } }>;
    };

    expect(response?.status).toBe(200);
    expect(body.release_gate.ready).toBe(true);
    expect(body.cells[0].readiness).toMatchObject({ score: 1, label: "v2_ready" });
  });

  it("renders a Phoenix experiment packet for dataset and evaluator setup", async () => {
    const response = await handleResearchWorkflowRoute(
      envWithBaseline(undefined, {
        cells: [
          cell({
            status: "completed",
            accuracy_score: 0.82,
            accuracy_unit: "reference_relative_error_score",
            speed_score: 12.5,
            speed_unit: "structures_per_second",
            artifact_uri: "gs://outputs/cell_result.json",
            trace_id: "trace-1",
            span_id: "span-1",
            metrics_json: JSON.stringify({
              n_structures: 1,
              speed: { duration_ms: 80 },
              versions: { torch: "2.4.0+cu121", cuda_available: true, cuda_device: "NVIDIA L4" },
            }),
          }),
        ],
      }),
      new URL(`https://worker.test/research/workflows/${MLIP_BASELINE_WORKFLOW_ID}/campaigns/baseline-run/report?format=phoenix`),
      "GET",
      "",
    );
    const body = await response?.json() as {
      schema: string;
      phoenix: { project: { name: string }; dataset: { name: string }; evaluator_specs: Array<{ name: string }> };
      examples: Array<{ example_id: string; metadata: { example_granularity?: string } }>;
      experiments: Array<{ experiment_name: string; runs: Array<{ evaluations: Array<{ evaluator_name: string }> }> }>;
      release_gate: { ready_for_research_release: boolean; blockers: string[] };
    };

    expect(response?.status).toBe(200);
    expect(body.schema).toBe("lupine.mlip.phoenix_experiment_packet.v1");
    expect(body.phoenix.project.name).toBe("glim-think");
    expect(body.phoenix.dataset.name).toBe("mlip-canonical-v2-heldout");
    expect(body.phoenix.evaluator_specs.some((spec) => spec.name === "mlip.gate.accelerate_accuracy_speed_win")).toBe(true);
    expect(body.examples).toHaveLength(25);
    expect(body.examples[0].example_id).toContain("canonical-structures-v2:");
    expect(body.examples[0].metadata.example_granularity).toBe("row_mlip_cell");
    expect(body.experiments[0].experiment_name).toBe("baseline/baseline-run");
    expect(body.experiments[0].runs[0].evaluations.some((evaluation) =>
      evaluation.evaluator_name === "mlip.contract.v2_fixture_readiness"
    )).toBe(true);
    expect(body.release_gate.ready_for_research_release).toBe(false);
    expect(body.release_gate.blockers[0]).toContain("missing V2 fixture");
  });

  it("syncs Phoenix dataset examples, experiment runs, and evaluator rows in the configured project", async () => {
    const requests: Array<{ url: string; method: string; body: unknown }> = [];
    let uploadBody: Record<string, unknown> | null = null;
    vi.stubGlobal("fetch", vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      const method = init?.method ?? "GET";
      const rawBody = typeof init?.body === "string" ? JSON.parse(init.body) as unknown : init?.body;
      requests.push({ url, method, body: rawBody });
      if (url.includes("/v1/datasets/upload")) {
        uploadBody = rawBody as Record<string, unknown>;
        return Response.json({ data: { dataset_id: "dataset-1", version_id: "version-1" } });
      }
      if (url.includes("/v1/datasets/dataset-1/examples")) {
        const exampleIds = (uploadBody?.metadata as Array<{ example_id: string }> | undefined)
          ?.map((metadata) => metadata.example_id) ?? [];
        return Response.json({
          data: exampleIds.map((exampleId) => ({
            id: exampleId,
            input: {},
            output: {},
            metadata: { example_id: exampleId },
          })),
          next_cursor: null,
        });
      }
      if (url.includes("/v1/datasets/dataset-1/experiments") && method === "GET") {
        return Response.json({ data: [] });
      }
      if (url.includes("/v1/datasets/dataset-1/experiments") && method === "POST") {
        return Response.json({
          data: {
            id: "experiment-1",
            dataset_id: "dataset-1",
            dataset_version_id: "version-1",
            name: "baseline/baseline-run",
            project_name: "glim-think",
          },
        });
      }
      if (url.includes("/v1/experiments/experiment-1/runs")) {
        return Response.json({ data: { id: `run-${requests.length}` } });
      }
      if (url.includes("/v1/experiment_evaluations")) {
        return Response.json({ data: { id: `eval-${requests.length}` } });
      }
      return Response.json({ data: [] });
    }));

    const response = await handleResearchWorkflowRoute(
      envWithBaseline(undefined, {
        cells: [
          cell({
            status: "completed",
            accuracy_score: 0.82,
            accuracy_unit: "row_native_physical_score",
            speed_score: 12.5,
            speed_unit: "structures_per_second",
            artifact_uri: "gs://outputs/cell_result.json",
            trace_id: "trace-1",
            span_id: "span-1",
            completed_at: "2026-05-22T00:01:00.000Z",
            metrics_json: JSON.stringify({
              profile: "lab-gcp-gpu",
              fixture_id: "canonical-structures-v2",
              manifest_url: "gs://inputs/canonical-structures-v2/manifest.json",
              n_structures: 5,
              fixture_contract: {
                schema: "lupine.mlip.fixture_manifest.v2",
                release_ready: true,
                manifest_hash: "sha256:test",
              },
            }),
          }),
        ],
      }, {
        PHOENIX_COLLECTOR_ENDPOINT: "https://app.phoenix.arize.com/s/alexwelcing/v1/traces",
        PHOENIX_API_KEY: "test-key",
        PHOENIX_PROJECT_NAME: "glim-think",
      }),
      new URL(`https://worker.test/research/workflows/${MLIP_BASELINE_WORKFLOW_ID}/campaigns/baseline-run/phoenix-sync`),
      "POST",
      JSON.stringify({ reuse_experiments: true }),
    );
    const body = await response?.json() as {
      project: { name: string; verified: boolean };
      dataset: { examples_submitted: number; examples_resolved: number };
      experiments: Array<{ evaluations_written: number }>;
    };

    expect(response?.status).toBe(200);
    expect(body.project).toMatchObject({ name: "glim-think", verified: true });
    expect(body.dataset.examples_submitted).toBe(25);
    expect(body.dataset.examples_resolved).toBe(25);
    expect(body.experiments[0].evaluations_written).toBeGreaterThan(0);
    expect(uploadBody).not.toBeNull();
    const uploaded = uploadBody as unknown as Record<string, unknown>;
    expect((uploaded.metadata as Array<{ example_id?: string }>).map((metadata) => metadata.example_id))
      .toContain("canonical-structures-v2:elastic_constants:mace-mp-0");
    expect((uploaded.outputs as Array<{ metric_contract?: unknown }>)[0].metric_contract).toBeTruthy();
    const createExperimentBody = requests.find((entry) =>
      entry.url.includes("/v1/datasets/dataset-1/experiments") && entry.method === "POST"
    )?.body as { metadata?: Record<string, unknown> } | undefined;
    expect(createExperimentBody?.metadata?.phoenix_project_name).toBe("glim-think");
  });

  it("renders a public HTML baseline summary with verdict and evidence sections", async () => {
    const response = await handleResearchWorkflowRoute(
      envWithBaseline(undefined, {
        cells: [
          cell({
            cell_id: "baseline-run:baseline:elastic_constants:chgnet",
            mlip_id: "chgnet",
            status: "completed",
            target_job: "mlip-cell-chgnet",
            accuracy_score: 0.82,
            accuracy_unit: "reference_relative_error_score",
            speed_score: 12.5,
            speed_unit: "structures_per_second",
            artifact_uri: "gs://outputs/cell_result.json",
            task_name: "projects/shed-489901/locations/us-central1/queues/atlas-distill-jobs/tasks/1",
            trace_id: "trace-1",
            span_id: "span-1",
            metrics_json: JSON.stringify({
              versions: {
                python: "3.10.12",
                torch: "2.4.0+cu121",
                chgnet: "0.4.2",
                cuda_available: true,
                cuda_device: "NVIDIA L4",
              },
              n_structures: 1,
              speed: { duration_ms: 80 },
            }),
            completed_at: "2026-05-22T00:01:00.000Z",
          }),
        ],
      }),
      new URL(`https://worker.test/research/workflows/${MLIP_BASELINE_WORKFLOW_ID}/campaigns/baseline-run/report`),
      "GET",
      "",
    );
    const html = await response?.text();

    expect(response?.status).toBe(200);
    expect(html).toContain("Baseline Readout");
    expect(html).toContain("What This Baseline Proves");
    expect(html).toContain("Evidence Package");
    expect(html).toContain("NVIDIA L4");
    expect(html).toContain("Cloud Task");
  });

  it("dispatches a GCP payload with target job and cell metadata", async () => {
    const logSpy = vi.spyOn(console, "log").mockImplementation(() => undefined);
    const env = envWithBaseline(undefined, {}, { DEV_MODE: "true" });
    const response = await handleResearchWorkflowRoute(
      env,
      new URL(`https://worker.test/research/workflows/${MLIP_BASELINE_WORKFLOW_ID}/campaigns/baseline-run/enqueue`),
      "POST",
      JSON.stringify({ limit: 1 }),
    );
    const body = await response?.json() as { dispatched: Array<{ target_job: string }> };
    const logCall = logSpy.mock.calls.find((call) => call[0] === "[dispatchDistillJob dev-mode]");
    logSpy.mockRestore();

    expect(response?.status).toBe(200);
    expect(body.dispatched[0].target_job).toBe("mlip-cell-mace");
    expect(logCall).toBeTruthy();
    const taskBody = (logCall?.[1] as { taskBody: { task: { httpRequest: { body: string } } } }).taskBody;
    const payload = JSON.parse(atob(taskBody.task.httpRequest.body)) as {
      target_job: string;
      args: string[];
      telemetry: {
        schema: string;
        origin: string;
        correlation_id: string;
        run_id: string;
        cell_id: string;
        row_id: string;
        mlip_id: string;
      };
    };
    expect(payload.target_job).toBe("mlip-cell-mace");
    expect(payload.args).toContain("--cell-id");
    expect(payload.args).toContain("baseline-run:baseline:elastic_constants:mace-mp-0");
    expect(payload.args).toContain("--artifact-prefix");
    expect(payload.telemetry).toEqual({
      schema: "lupine.mlip.cloud_cell_span.v1",
      origin: "cloud",
      correlation_id: "wf-1",
      run_id: "baseline-run",
      cell_id: "baseline-run:baseline:elastic_constants:mace-mp-0",
      row_id: "elastic_constants",
      mlip_id: "mace-mp-0",
    });
  });

  it("gates mutating workflow routes while keeping report reads public", () => {
    expect(isGatedRoute("/research/workflows/mlip-baseline-grid/campaigns", "POST")).toBe(true);
    expect(isGatedRoute("/research/workflows/mlip-baseline-grid/campaigns/r/phoenix-sync", "POST")).toBe(true);
    expect(isGatedRoute("/research/workflows/mlip-baseline-grid/campaigns/r/report", "GET")).toBe(false);
  });

  it("allows the route-scoped Phoenix sync token without opening other workflow writes", async () => {
    const syncRequest = new Request(
      "https://worker.test/research/workflows/mlip-baseline-grid/campaigns/r/phoenix-sync",
      { method: "POST", headers: { "X-Phoenix-Sync-Token": "sync-secret" } },
    );
    const deniedRequest = new Request(
      "https://worker.test/research/workflows/mlip-baseline-grid/campaigns/r/enqueue",
      { method: "POST", headers: { "X-Phoenix-Sync-Token": "sync-secret" } },
    );

    await expect(checkAccess(syncRequest, buildStubEnv({ PHOENIX_SYNC_TOKEN: "sync-secret" }), [])).resolves.toBeNull();
    const denial = await checkAccess(deniedRequest, buildStubEnv({ PHOENIX_SYNC_TOKEN: "sync-secret" }), []);
    expect(denial?.status).toBe(403);
  });

  it("projects MLIP cell result beats into the baseline cell table", async () => {
    const prepared: Array<{ sql: string; bindings: readonly unknown[] }> = [];
    const env = envWithBaseline((sql, bindings) => prepared.push({ sql, bindings }));

    await recordMlipBaselineBeat(env, {
      schema: "lupine.mlip.cell_result.v1",
      status: "completed",
      run_id: "baseline-run",
      cell_id: "baseline-run:baseline:elastic_constants:mace-mp-0",
      row_id: "elastic_constants",
      mlip_id: "mace-mp-0",
      accuracy: { score: 0.82, unit: "reference_relative_error_score" },
      speed: { score: 12.5, unit: "structures_per_second" },
      artifact_uri: "gs://outputs/cell_result.json",
    });

    expect(prepared.some((entry) => entry.sql.includes("UPDATE mlip_baseline_cells"))).toBe(true);
    expect(prepared.some((entry) => entry.sql.includes("INSERT INTO evaluations"))).toBe(true);
    expect(prepared.some((entry) => entry.sql.includes("execution_resources"))).toBe(true);
  });

  it("surfaces failed cells through ops and maintain agenda actions", async () => {
    const failed = cell({ status: "failed", error: "backend import failed" });
    const env = envWithBaseline(undefined, { cells: [failed] });

    const opsResponse = await handleResearchWorkflowRoute(
      env,
      new URL(`https://worker.test/research/workflows/${MLIP_BASELINE_WORKFLOW_ID}/campaigns/baseline-run/ops`),
      "GET",
      "",
    );
    const ops = await opsResponse?.json() as { next_actions: Array<{ action_id: string; kind: string }> };
    expect(ops.next_actions[0]).toMatchObject({ kind: "enqueue_unit" });
    expect(ops.next_actions[0].action_id).toContain("retry:");

    const prepared: string[] = [];
    const maintainEnv = envWithBaseline((sql) => prepared.push(sql), { cells: [cell()] });
    const maintainResponse = await handleResearchWorkflowRoute(
      maintainEnv,
      new URL(`https://worker.test/research/workflows/${MLIP_BASELINE_WORKFLOW_ID}/campaigns/baseline-run/maintain`),
      "POST",
      JSON.stringify({ mode: "agenda", limit: 1 }),
    );
    expect(maintainResponse?.status).toBe(200);
    expect(prepared.some((sql) => sql.includes("INSERT OR IGNORE") && sql.includes("intelligence_tasks"))).toBe(true);
  });

  it("surfaces stale baseline residue as a retire action without dispatching it", async () => {
    const stale = cell({ updated_at: "2026-01-01T00:00:00.000Z" });
    const opsResponse = await handleResearchWorkflowRoute(
      envWithBaseline(undefined, { cells: [stale] }),
      new URL(`https://worker.test/research/workflows/${MLIP_BASELINE_WORKFLOW_ID}/campaigns/baseline-run/ops`),
      "GET",
      "",
    );
    const ops = await opsResponse?.json() as {
      counters: Record<string, number>;
      next_actions: Array<{ action_id: string; kind: string; route?: { body?: Record<string, unknown> } }>;
    };

    expect(opsResponse?.status).toBe(200);
    expect(ops.counters.stale_residue_cells).toBe(1);
    expect(ops.next_actions[0]).toMatchObject({ action_id: "retire-stale-cells", kind: "repair_input" });
    expect(ops.next_actions.some((action) => action.kind === "enqueue_unit")).toBe(false);
    expect(ops.next_actions[0].route?.body?.mode).toBe("retire_stale");

    const prepared: Array<{ sql: string; bindings: readonly unknown[] }> = [];
    const maintainResponse = await handleResearchWorkflowRoute(
      envWithBaseline((sql, bindings) => prepared.push({ sql, bindings }), { cells: [stale] }),
      new URL(`https://worker.test/research/workflows/${MLIP_BASELINE_WORKFLOW_ID}/campaigns/baseline-run/maintain`),
      "POST",
      JSON.stringify({ mode: "retire_stale", dry_run: true, older_than_hours: 336 }),
    );
    const maintain = await maintainResponse?.json() as { retired: number; dry_run: boolean; cell_ids: string[] };

    expect(maintainResponse?.status).toBe(200);
    expect(maintain).toMatchObject({ retired: 1, dry_run: true });
    expect(maintain.cell_ids).toEqual([stale.cell_id]);
    expect(prepared.some((entry) => entry.sql.includes("UPDATE mlip_baseline_cells"))).toBe(false);
  });
});

interface SqliteBaselineFixtureOptions {
  run?: Partial<MlipBaselineRunRecord>;
  cells?: MlipBaselineCellRecord[];
  envOverrides?: Partial<Env>;
}

async function buildInitializedSqliteBaselineFixture(options: SqliteBaselineFixtureOptions = {}) {
  const d1 = createSqliteD1();
  const r2 = createMemoryR2();
  const queue = stubQueue();
  const config = stubConfig();
  const fetchSpy = vi.fn(async () => {
    throw new Error("unexpected network fetch during baseline test");
  });
  vi.stubGlobal("fetch", fetchSpy);
  const devDispatchLogs: unknown[][] = [];
  const originalConsoleLog = console.log;
  vi.spyOn(console, "log").mockImplementation((...args: unknown[]) => {
    if (args[0] === "[dispatchDistillJob dev-mode]") {
      devDispatchLogs.push(args);
      return;
    }
    originalConsoleLog(...args);
  });

  const env: Env = buildStubEnv({
    LEDGER: d1.db,
    ARTIFACTS: r2.bucket,
    CONFIG: config,
    RESEARCH_QUEUE: queue,
    TASKS_CONSUMER_URL: "https://tasks.example.run.app",
    GCP_PROJECT_ID: "test-project-placeholder",
    MLIP_BASELINE_GRID: {
      create: vi.fn(async ({ id }: { id?: string }) => ({ id: id ?? "wf-1" })),
      get: vi.fn(),
      createBatch: vi.fn(),
    } as never,
    ...options.envOverrides,
  });

  await ensureMlipBaselineSchema(env);
  await ensureAgendaSchema(env);
  await ensureResourceFabricSchema(env);

  const seededRun = run({
    status: "queued",
    started_at: null,
    finished_at: null,
    created_at: "2026-05-22T00:00:00.000Z",
    updated_at: "2026-05-22T00:00:00.000Z",
    ...options.run,
  });
  const seededCells = options.cells ?? [cell()];

  await env.LEDGER.prepare(
    `INSERT INTO mlip_baseline_runs
      (run_id, workflow_instance_id, hypothesis_id, title, status, profile, fixture_id,
       manifest_url, artifact_prefix, max_dollars_per_hour, requested_max_active_gpu_cells,
       max_active_gpu_cells, max_poll_waves, rows_json, mlips_json, cost_estimate_json,
       report_r2_key, error, created_at, updated_at, started_at, finished_at)
     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13,
       ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22)`,
  ).bind(
    seededRun.run_id,
    seededRun.workflow_instance_id,
    seededRun.hypothesis_id,
    seededRun.title,
    seededRun.status,
    seededRun.profile,
    seededRun.fixture_id,
    seededRun.manifest_url,
    seededRun.artifact_prefix,
    seededRun.max_dollars_per_hour,
    seededRun.requested_max_active_gpu_cells,
    seededRun.max_active_gpu_cells,
    seededRun.max_poll_waves,
    seededRun.rows_json,
    seededRun.mlips_json,
    seededRun.cost_estimate_json,
    seededRun.report_r2_key,
    seededRun.error,
    seededRun.created_at,
    seededRun.updated_at,
    seededRun.started_at,
    seededRun.finished_at,
  ).run();

  for (const c of seededCells) {
    await env.LEDGER.prepare(
      `INSERT INTO mlip_baseline_cells
        (cell_id, run_id, row_id, mlip_id, status, target_job, manifest_url,
         task_name, operation_name, accuracy_score, accuracy_unit, speed_score, speed_unit,
         metrics_json, artifact_uri, trace_id, span_id, retry_count, error,
         created_at, updated_at, enqueued_at, completed_at)
       VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13,
         ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23)`,
    ).bind(
      c.cell_id,
      c.run_id,
      c.row_id,
      c.mlip_id,
      c.status,
      c.target_job,
      c.manifest_url,
      c.task_name,
      c.operation_name,
      c.accuracy_score,
      c.accuracy_unit,
      c.speed_score,
      c.speed_unit,
      c.metrics_json,
      c.artifact_uri,
      c.trace_id,
      c.span_id,
      c.retry_count,
      c.error,
      c.created_at,
      c.updated_at,
      c.enqueued_at,
      c.completed_at,
    ).run();
  }

  const snapshotLedger = () => ({
    runs: d1.raw.prepare("SELECT * FROM mlip_baseline_runs ORDER BY run_id").all(),
    cells: d1.raw.prepare("SELECT * FROM mlip_baseline_cells ORDER BY cell_id").all(),
    evals: d1.raw.prepare("SELECT * FROM evaluations ORDER BY id").all(),
    agenda: d1.raw.prepare("SELECT * FROM intelligence_tasks ORDER BY task_id").all(),
    resources: d1.raw.prepare("SELECT * FROM execution_resources ORDER BY resource_id").all(),
  });

  d1.resetQueryLog();
  r2.resetCallLog();

  const assertZeroMutationsAndCalls = (beforeSnapshot: ReturnType<typeof snapshotLedger>) => {
    const afterSnapshot = snapshotLedger();
    expect(d1.businessWrites()).toEqual([]);
    expect(d1.ddlQueries()).toEqual([]);
    expect(fetchSpy).not.toHaveBeenCalled();
    expect(devDispatchLogs).toEqual([]);
    expect(r2.puts).toEqual([]);
    expect(r2.deletes).toEqual([]);
    expect(queue.sent).toEqual([]);
    expect(env.MLIP_BASELINE_GRID?.create).not.toHaveBeenCalled();
    expect(afterSnapshot).toEqual(beforeSnapshot);
  };

  return {
    d1,
    r2,
    queue,
    env,
    fetchSpy,
    devDispatchLogs,
    snapshotLedger,
    assertZeroMutationsAndCalls,
  };
}

describe("MLIP baseline report reads", () => {
  it.each(["completed", "partial"])("finalizes a %s grid with one state read", async (status) => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date("2026-06-01T12:00:00.000Z"));
    const runId = "baseline-run";
    const cells = buildMlipBaselineGrid(runId, run().manifest_url, "lab-gcp-gpu")
      .map((entry, i) => cell({ ...entry, status: status === "partial" && i === 0 ? "failed" : "completed" }));
    const { d1, env, r2 } = await buildInitializedSqliteBaselineFixture({ cells });
    const keys = await writeMlipBaselineReportArtifacts(env, runId);
    const artifacts = () => [keys.report_r2_key, keys.json_r2_key].map(key => r2.objects.get(key)?.etag);
    const expected = artifacts();
    expect(d1.readQueries()).toHaveLength(2);

    d1.resetQueryLog();
    r2.resetCallLog();
    const result = await finalizeMlipBaselineRun(env, runId);
    expect(result).toEqual({ status, report_r2_key: keys.report_r2_key });
    expect(r2.puts.map(put => put.key)).toEqual([keys.report_r2_key, keys.json_r2_key]);
    expect(artifacts()).toEqual(expected);
    expect(d1.readQueries()).toHaveLength(2);
  });

  it("rejects missing runs before writing any artifacts", async () => {
    const { env, r2 } = await buildInitializedSqliteBaselineFixture();
    await expect(finalizeMlipBaselineRun(env, "missing")).rejects.toThrow("not found");
    await expect(writeMlipBaselineReportArtifacts(env, "missing")).rejects.toThrow("not found");
    expect(r2.puts).toEqual([]);
  });
});

describe("mlip baseline read-only preview invariants", () => {
  it("case 1: campaign preview with two eligible cells and capacity one matches real selection with zero mutations", async () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date("2026-06-01T12:00:00.000Z"));

    const runningCell = cell({
      cell_id: "baseline-run:baseline:elastic_constants:mace-mp-0",
      row_id: "elastic_constants",
      mlip_id: "mace-mp-0",
      status: "running",
      target_job: "mlip-cell-mace",
      task_name: "projects/test-project-placeholder/locations/us-central1/queues/atlas-distill-jobs/tasks/existing-1",
      trace_id: "trace-existing",
      span_id: "span-existing",
      retry_count: 1,
      enqueued_at: "2026-05-22T00:05:00.000Z",
    });
    const eligibleA = cell({
      cell_id: "baseline-run:baseline:forces:chgnet",
      row_id: "forces",
      mlip_id: "chgnet",
      status: "queued",
      target_job: "mlip-cell-chgnet",
    });
    const eligibleB = cell({
      cell_id: "baseline-run:baseline:phonons:orb-v3",
      row_id: "phonons",
      mlip_id: "orb-v3",
      status: "queued",
      target_job: "mlip-cell-orb",
    });

    const previewFixture = await buildInitializedSqliteBaselineFixture({
      run: { max_active_gpu_cells: 2, status: "awaiting_results", started_at: "2026-05-22T00:05:00.000Z" },
      cells: [runningCell, eligibleA, eligibleB],
      envOverrides: { DEV_MODE: "true" },
    });
    const before = previewFixture.snapshotLedger();

    const previewRes = await handleResearchWorkflowRoute(
      previewFixture.env,
      new URL(`https://worker.test/research/workflows/${MLIP_BASELINE_WORKFLOW_ID}/campaigns/baseline-run/enqueue`),
      "POST",
      JSON.stringify({ dry_run: true, limit: 5 }),
    );
    const previewBody = await previewRes?.json() as {
      dispatched: Array<{ cell_id: string; target_job: string; dry_run?: boolean }>;
      skipped: unknown[];
      active: number;
      capacity: number;
    };

    expect(previewRes?.status).toBe(200);
    previewFixture.assertZeroMutationsAndCalls(before);
    expect(previewBody.active).toBe(1);
    expect(previewBody.capacity).toBe(1);
    expect(previewBody.dispatched).toEqual([
      {
        cell_id: eligibleA.cell_id,
        target_job: "mlip-cell-chgnet",
        dry_run: true,
      },
    ]);

    // Compare against real selection on an identical fresh copy
    const realFixture = await buildInitializedSqliteBaselineFixture({
      run: { max_active_gpu_cells: 2, status: "awaiting_results", started_at: "2026-05-22T00:05:00.000Z" },
      cells: [runningCell, eligibleA, eligibleB],
      envOverrides: { DEV_MODE: "true" },
    });
    const realRes = await handleResearchWorkflowRoute(
      realFixture.env,
      new URL(`https://worker.test/research/workflows/${MLIP_BASELINE_WORKFLOW_ID}/campaigns/baseline-run/enqueue`),
      "POST",
      JSON.stringify({ dry_run: false, limit: 5 }),
    );
    const realBody = await realRes?.json() as {
      dispatched: Array<{ cell_id: string; target_job: string }>;
    };

    expect(realRes?.status).toBe(200);
    expect(realBody.dispatched.map((d) => ({ cell_id: d.cell_id, target_job: d.target_job }))).toEqual(
      previewBody.dispatched.map((d) => ({ cell_id: d.cell_id, target_job: d.target_job })),
    );
  });

  it("case 2: full capacity preview selects nothing and preserves run status and error", async () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date("2026-06-01T12:00:00.000Z"));

    const activeCell = cell({
      cell_id: "baseline-run:baseline:elastic_constants:mace-mp-0",
      status: "running",
      retry_count: 1,
      enqueued_at: "2026-05-22T00:02:00.000Z",
    });
    const waitingCell = cell({
      cell_id: "baseline-run:baseline:forces:chgnet",
      row_id: "forces",
      mlip_id: "chgnet",
      status: "queued",
      target_job: "mlip-cell-chgnet",
    });

    const fixture = await buildInitializedSqliteBaselineFixture({
      run: {
        max_active_gpu_cells: 1,
        status: "awaiting_results",
        error: "prior transient warning",
        started_at: "2026-05-22T00:02:00.000Z",
      },
      cells: [activeCell, waitingCell],
      envOverrides: { DEV_MODE: "true" },
    });
    const before = fixture.snapshotLedger();

    const response = await handleResearchWorkflowRoute(
      fixture.env,
      new URL(`https://worker.test/research/workflows/${MLIP_BASELINE_WORKFLOW_ID}/campaigns/baseline-run/enqueue`),
      "POST",
      JSON.stringify({ dry_run: true }),
    );
    const body = await response?.json() as {
      dispatched: unknown[];
      skipped: Array<{ reason: string; active: number; capacity: number }>;
      active: number;
      capacity: number;
    };

    expect(response?.status).toBe(200);
    expect(body.dispatched).toEqual([]);
    expect(body.active).toBe(1);
    expect(body.capacity).toBe(0);
    expect(body.skipped).toEqual([{ reason: "active_capacity_reached", active: 1, capacity: 1 }]);
    fixture.assertZeroMutationsAndCalls(before);

    const stateAfter = await getMlipBaselineRun(fixture.env, "baseline-run");
    expect(stateAfter?.run.status).toBe("awaiting_results");
    expect(stateAfter?.run.error).toBe("prior transient warning");
  });

  it("case 3: missing target or configuration preview surfaces explicit blocker without persisting failed_preflight", async () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date("2026-06-01T12:00:00.000Z"));

    // 3a: Missing TASKS_CONSUMER_URL configuration
    const missingConfigFixture = await buildInitializedSqliteBaselineFixture({
      run: { status: "created" },
      cells: [cell()],
      envOverrides: { TASKS_CONSUMER_URL: "" },
    });
    const beforeConfig = missingConfigFixture.snapshotLedger();

    const configRes = await handleResearchWorkflowRoute(
      missingConfigFixture.env,
      new URL(`https://worker.test/research/workflows/${MLIP_BASELINE_WORKFLOW_ID}/campaigns/baseline-run/enqueue`),
      "POST",
      JSON.stringify({ dry_run: true }),
    );
    const configBody = await configRes?.json() as { error: string };

    expect(configRes?.status).toBe(400);
    expect(configBody.error).toContain("TASKS_CONSUMER_URL");
    missingConfigFixture.assertZeroMutationsAndCalls(beforeConfig);

    // 3b: Missing cell target_job
    const missingTargetFixture = await buildInitializedSqliteBaselineFixture({
      run: { status: "created" },
      cells: [cell({ target_job: null })],
    });
    const beforeTarget = missingTargetFixture.snapshotLedger();

    const targetRes = await handleResearchWorkflowRoute(
      missingTargetFixture.env,
      new URL(`https://worker.test/research/workflows/${MLIP_BASELINE_WORKFLOW_ID}/campaigns/baseline-run/enqueue`),
      "POST",
      JSON.stringify({ dry_run: true }),
    );
    const targetBody = await targetRes?.json() as { error: string };

    expect(targetRes?.status).toBe(400);
    expect(targetBody.error).toContain("target_job:mace-mp-0");
    missingTargetFixture.assertZeroMutationsAndCalls(beforeTarget);
  });

  it("case 4: smoke preview produces no synthetic completion, result, report or success claim", async () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date("2026-06-01T12:00:00.000Z"));

    const smokeCells = buildMlipBaselineGrid(
      "smoke-run",
      "gs://inputs/canonical-structures-v2/manifest.json",
      "smoke",
    ).map((entry) =>
      cell({
        ...entry,
        run_id: "smoke-run",
        target_job: null,
      }),
    );

    const fixture = await buildInitializedSqliteBaselineFixture({
      run: {
        run_id: "smoke-run",
        profile: "smoke",
        status: "created",
        max_active_gpu_cells: 0,
        cost_estimate_json: JSON.stringify(estimateMlipBaselineCost("smoke", 1, 0)),
      },
      cells: smokeCells,
    });
    const before = fixture.snapshotLedger();

    const response = await handleResearchWorkflowRoute(
      fixture.env,
      new URL(`https://worker.test/research/workflows/${MLIP_BASELINE_WORKFLOW_ID}/campaigns/smoke-run/enqueue`),
      "POST",
      JSON.stringify({ dry_run: true }),
    );
    const body = await response?.json() as {
      dispatched: Array<Record<string, unknown>>;
      skipped: Array<Record<string, unknown>>;
    };

    expect(response?.status).toBe(200);
    expect(body.dispatched).toEqual([]);
    expect(JSON.stringify(body)).not.toContain("smoke_completed");
    expect(JSON.stringify(body)).not.toContain("\"completed\"");
    fixture.assertZeroMutationsAndCalls(before);
  });

  it("case 5: single-unit preview of a failed cell respects both retry_failed flags and consumes no retry", async () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date("2026-06-01T12:00:00.000Z"));

    const failedCell = cell({
      cell_id: "baseline-run:baseline:forces:chgnet",
      row_id: "forces",
      mlip_id: "chgnet",
      status: "failed",
      target_job: "mlip-cell-chgnet",
      retry_count: 2,
      error: "worker OOM in previous run",
      artifact_uri: "gs://outputs/baseline-run/forces/chgnet/attempt2-log.json",
      trace_id: "trace-failed-2",
      span_id: "span-failed-2",
      completed_at: "2026-05-22T00:10:00.000Z",
    });

    const fixture = await buildInitializedSqliteBaselineFixture({
      run: { status: "partial", max_active_gpu_cells: 2 },
      cells: [failedCell],
      envOverrides: { DEV_MODE: "true" },
    });
    const before = fixture.snapshotLedger();

    const noRetryRes = await handleResearchWorkflowRoute(
      fixture.env,
      new URL(
        `https://worker.test/research/workflows/${MLIP_BASELINE_WORKFLOW_ID}/campaigns/baseline-run/units/${encodeURIComponent(failedCell.cell_id)}/enqueue`,
      ),
      "POST",
      JSON.stringify({ dry_run: true, retry_failed: false }),
    );
    const noRetryBody = await noRetryRes?.json() as { dispatched: unknown[] };

    expect(noRetryRes?.status).toBe(200);
    expect(noRetryBody.dispatched).toEqual([]);
    fixture.assertZeroMutationsAndCalls(before);

    fixture.d1.resetQueryLog();
    const allowRetryRes = await handleResearchWorkflowRoute(
      fixture.env,
      new URL(
        `https://worker.test/research/workflows/${MLIP_BASELINE_WORKFLOW_ID}/campaigns/baseline-run/units/${encodeURIComponent(failedCell.cell_id)}/enqueue`,
      ),
      "POST",
      JSON.stringify({ dry_run: true, retry_failed: true }),
    );
    const allowRetryBody = await allowRetryRes?.json() as {
      dispatched: Array<{ cell_id: string; target_job: string; dry_run: boolean }>;
    };

    expect(allowRetryRes?.status).toBe(200);
    expect(allowRetryBody.dispatched).toEqual([
      {
        cell_id: failedCell.cell_id,
        target_job: "mlip-cell-chgnet",
        dry_run: true,
      },
    ]);
    fixture.assertZeroMutationsAndCalls(before);
  });

  it("case 6: repair dispatch preview twice returns the identical plan with zero side effects", async () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date("2026-06-01T12:00:00.000Z"));

    const cellA = cell({
      cell_id: "baseline-run:baseline:elastic_constants:mace-mp-0",
      row_id: "elastic_constants",
      mlip_id: "mace-mp-0",
      status: "queued",
      target_job: "mlip-cell-mace",
    });
    const cellB = cell({
      cell_id: "baseline-run:baseline:forces:chgnet",
      row_id: "forces",
      mlip_id: "chgnet",
      status: "queued",
      target_job: "mlip-cell-chgnet",
    });

    const fixture = await buildInitializedSqliteBaselineFixture({
      run: { max_active_gpu_cells: 2, status: "queued" },
      cells: [cellA, cellB],
      envOverrides: { DEV_MODE: "true" },
    });
    const before = fixture.snapshotLedger();
    const maintainUrl = new URL(
      `https://worker.test/research/workflows/${MLIP_BASELINE_WORKFLOW_ID}/campaigns/baseline-run/maintain`,
    );

    const firstRes = await handleResearchWorkflowRoute(
      fixture.env,
      maintainUrl,
      "POST",
      JSON.stringify({ mode: "dispatch", dry_run: true, limit: 1 }),
    );
    const firstPlan = await firstRes?.json() as Record<string, unknown>;
    expect(firstRes?.status).toBe(200);
    fixture.assertZeroMutationsAndCalls(before);

    vi.setSystemTime(new Date("2026-06-01T12:05:00.000Z"));
    fixture.d1.resetQueryLog();

    const secondRes = await handleResearchWorkflowRoute(
      fixture.env,
      maintainUrl,
      "POST",
      JSON.stringify({ mode: "dispatch", dry_run: true, limit: 1 }),
    );
    const secondPlan = await secondRes?.json() as Record<string, unknown>;
    expect(secondRes?.status).toBe(200);
    expect(secondPlan).toEqual(firstPlan);
    fixture.assertZeroMutationsAndCalls(before);

    // Also verify maintain agenda dry_run writes zero intelligence_tasks
    fixture.d1.resetQueryLog();
    const agendaPreviewRes = await handleResearchWorkflowRoute(
      fixture.env,
      maintainUrl,
      "POST",
      JSON.stringify({ mode: "agenda", dry_run: true, limit: 2 }),
    );
    expect(agendaPreviewRes?.status).toBe(200);
    fixture.assertZeroMutationsAndCalls(before);
  });

  it("case 7: real execution control dispatches once, transitions state normally, and does not silently requeue failures", async () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date("2026-06-01T12:00:00.000Z"));

    const cellA = cell({
      cell_id: "baseline-run:baseline:elastic_constants:mace-mp-0",
      row_id: "elastic_constants",
      mlip_id: "mace-mp-0",
      status: "queued",
      target_job: "mlip-cell-mace",
    });
    const cellB = cell({
      cell_id: "baseline-run:baseline:forces:chgnet",
      row_id: "forces",
      mlip_id: "chgnet",
      status: "queued",
      target_job: "mlip-cell-chgnet",
    });

    const fixture = await buildInitializedSqliteBaselineFixture({
      run: { max_active_gpu_cells: 1, status: "queued", started_at: null },
      cells: [cellA, cellB],
      envOverrides: { DEV_MODE: "true" },
    });

    const execRes = await handleResearchWorkflowRoute(
      fixture.env,
      new URL(`https://worker.test/research/workflows/${MLIP_BASELINE_WORKFLOW_ID}/campaigns/baseline-run/enqueue`),
      "POST",
      JSON.stringify({ limit: 5 }),
    );
    const execBody = await execRes?.json() as {
      dispatched: Array<{ cell_id: string; target_job: string; task_name: string; dev_mode: boolean }>;
    };

    expect(execRes?.status).toBe(200);
    expect(fixture.devDispatchLogs).toHaveLength(1);
    expect(execBody.dispatched).toHaveLength(1);
    expect(execBody.dispatched[0]).toMatchObject({
      cell_id: cellA.cell_id,
      target_job: "mlip-cell-mace",
      dev_mode: true,
    });

    const stateAfter = await getMlipBaselineRun(fixture.env, "baseline-run");
    expect(stateAfter?.run.status).toBe("awaiting_results");
    expect(stateAfter?.run.started_at).toBe("2026-06-01T12:00:00.000Z");
    const updatedCellA = stateAfter?.cells.find((c) => c.cell_id === cellA.cell_id);
    const updatedCellB = stateAfter?.cells.find((c) => c.cell_id === cellB.cell_id);
    expect(updatedCellA?.status).toBe("enqueued");
    expect(updatedCellA?.retry_count).toBe(1);
    expect(updatedCellB?.status).toBe("queued");
    expect(updatedCellB?.retry_count).toBe(0);
    expect(fixture.snapshotLedger().evals).toHaveLength(1);

    // Simulated dispatcher failure must fail explicitly and never silently requeue
    const failFixture = await buildInitializedSqliteBaselineFixture({
      run: { max_active_gpu_cells: 1, status: "queued" },
      cells: [cellA],
      envOverrides: {
        DEV_MODE: "false",
        GCP_PROJECT_ID: "test-project-placeholder",
        // Missing GCP_SA_KEY triggers dispatchDistillJob failure after preflight passes
        GCP_SA_KEY: "",
      },
    });

    let dispatchAttempts = 0;
    const stepConfigs: Array<{ name: string; retriesLimit: number | undefined }> = [];
    const fakeWorkflowStep = {
      do: async (
        name: string,
        configOrCb: unknown,
        maybeCb?: () => Promise<unknown>,
      ) => {
        const cb = typeof configOrCb === "function" ? configOrCb as () => Promise<unknown> : maybeCb!;
        const cfg = typeof configOrCb === "object" && configOrCb !== null
          ? configOrCb as { retries?: { limit?: number } }
          : undefined;
        stepConfigs.push({ name, retriesLimit: cfg?.retries?.limit });
        if (name.startsWith("dispatch-wave-")) {
          dispatchAttempts += 1;
        }
        return cb();
      },
      sleep: async () => undefined,
    };

    const wfInstance = Object.create(MlipBaselineGridWorkflow.prototype) as MlipBaselineGridWorkflow & { env: Env };
    Object.defineProperty(wfInstance, "env", { value: failFixture.env });

    await expect(
      wfInstance.run(
        { payload: { run_id: "baseline-run" }, timestamp: new Date(), instanceId: "wf-1" } as never,
        fakeWorkflowStep as never,
      ),
    ).rejects.toThrow(/GCP_SA_KEY/);

    expect(dispatchAttempts).toBe(1);
    expect(stepConfigs.find((entry) => entry.name.startsWith("dispatch-wave-"))?.retriesLimit).toBe(0);
    const failedDispatchState = await getMlipBaselineRun(failFixture.env, "baseline-run");
    expect(failedDispatchState?.cells[0].status).toBe("queued");
    expect(failedDispatchState?.cells[0].retry_count).toBe(0);
    expect(failFixture.queue.sent).toEqual([]);
  });

  it("negative control: reintroducing even a value-preserving write trips the read-only preview invariant", async () => {
    const fixture = await buildInitializedSqliteBaselineFixture({
      run: { status: "queued" },
      cells: [cell()],
    });
    const before = fixture.snapshotLedger();

    // Execute a no-op write whose persisted column values match the pre-existing snapshot
    await fixture.env.LEDGER.prepare(
      `UPDATE mlip_baseline_runs SET status = status WHERE run_id = ?1`,
    ).bind("baseline-run").run();

    expect(fixture.snapshotLedger()).toEqual(before);
    expect(() => fixture.assertZeroMutationsAndCalls(before)).toThrow();
  });
});

describe("MLIP baseline dispatch reads", () => {
  const runId = "baseline-run";

  it("batches narrow preflight and dispatch reads and rechecks capacity on each wave", async () => {
    const fixture = await buildInitializedSqliteBaselineFixture({
      run: { max_active_gpu_cells: 1 },
      cells: [cell({ cell_id: "b", row_id: "forces" }), cell({ cell_id: "a" })],
    });
    const { d1, env } = fixture;
    const batch = vi.spyOn(d1.db, "batch");
    const before = fixture.snapshotLedger();
    expect(await preflightMlipBaselineRun(env, runId)).toMatchObject({ ok: true });
    const preview = await dispatchQueuedMlipBaselineCells(env, runId, { dryRun: true });
    expect(preview.dispatched).toEqual([{ cell_id: "a", target_job: "mlip-cell-mace", dry_run: true }]);
    expect(batch).toHaveBeenCalledTimes(2);
    expect(d1.readQueries()).toHaveLength(4);
    for (const { sql } of d1.readQueries()) {
      expect(sql).not.toMatch(/SELECT \*|metrics_json|cost_estimate_json/i);
    }
    fixture.assertZeroMutationsAndCalls(before);

    d1.exec("UPDATE mlip_baseline_cells SET status = 'running' WHERE cell_id = 'a'");
    const next = await dispatchQueuedMlipBaselineCells(env, runId, { dryRun: true });
    expect(next).toMatchObject({ active: 1, capacity: 0, dispatched: [] });
    expect(batch).toHaveBeenCalledTimes(3);
  });

  it("keeps missing-table handling and propagates other failures before dispatch", async () => {
    const { d1, env, fetchSpy, devDispatchLogs } = await buildInitializedSqliteBaselineFixture();
    vi.spyOn(d1.db, "batch").mockRejectedValueOnce(new Error("D1 unavailable"));
    await expect(dispatchQueuedMlipBaselineCells(env, runId)).rejects.toThrow("D1 unavailable");
    await expect(dispatchQueuedMlipBaselineCells(env, "absent")).rejects.toThrow("not found");
    d1.exec("DROP TABLE mlip_baseline_cells");
    expect(await dispatchQueuedMlipBaselineCells(env, runId, { dryRun: true })).toMatchObject({ dispatched: [] });
    d1.exec("DROP TABLE mlip_baseline_runs");
    await expect(preflightMlipBaselineRun(env, runId)).rejects.toThrow("not found");
    expect(fetchSpy).not.toHaveBeenCalled();
    expect(devDispatchLogs).toEqual([]);
    expect(d1.businessWrites()).toEqual([]);
  });
});

describe("MLIP baseline workflow polling", () => {
  const runId = "baseline-run";

  it("loads only the wave limit and batches the partial grid summary without changing scores", async () => {
    const statuses = ["completed", "failed", "running", "enqueued", "queued", "retired"] as const;
    const cells = buildMlipBaselineGrid(runId, run().manifest_url, "lab-gcp-gpu")
      .map((entry, i) => cell({
        ...entry,
        status: statuses[i % statuses.length],
        accuracy_score: i === 0 ? null : i / 25,
        speed_score: i === 6 ? null : i + 1,
      }));
    const fixture = await buildInitializedSqliteBaselineFixture({
      run: { max_poll_waves: 3, started_at: run().started_at, finished_at: "2026-05-22T00:01:00.000Z" },
      cells,
    });
    const { d1, env } = fixture;
    const before = fixture.snapshotLedger();
    const full = await getMlipBaselineRun(env, runId);
    const batch = vi.spyOn(d1.db, "batch");
    d1.resetQueryLog();

    const initial = await getMlipBaselinePollState(env, runId);
    expect(initial).toEqual({ run: { max_poll_waves: 3 } });
    expect(d1.readQueries()).toHaveLength(1);
    expect(batch).not.toHaveBeenCalled();
    d1.resetQueryLog();

    const summary = await getMlipBaselineSummary(env, runId);
    expect(summary).toEqual(full?.summary);
    expect(batch).toHaveBeenCalledTimes(1);
    expect(d1.readQueries()).toHaveLength(2);
    expect(d1.readQueries()[0].sql).toContain("SELECT cost_estimate_json, started_at, finished_at FROM");
    expect(d1.readQueries()[1].sql).toContain("SELECT status, accuracy_score, speed_score FROM");
    expect(d1.readQueries()[1].sql).toContain("ORDER BY row_id, mlip_id");
    fixture.assertZeroMutationsAndCalls(before);
  });

  it("preserves empty grids, absent runs and missing-table behavior", async () => {
    const { d1, env } = await buildInitializedSqliteBaselineFixture({ cells: [] });
    const empty = await getMlipBaselineRun(env, runId);
    expect(await getMlipBaselineSummary(env, runId)).toEqual(empty?.summary);
    expect(await getMlipBaselineSummary(env, "absent")).toBeNull();
    expect(await getMlipBaselinePollState(env, "absent")).toBeNull();

    d1.exec("DROP TABLE mlip_baseline_cells");
    expect(await getMlipBaselineSummary(env, runId)).toEqual(empty?.summary);
    d1.exec("DROP TABLE mlip_baseline_runs");
    expect(await getMlipBaselineSummary(env, runId)).toBeNull();
    expect(await getMlipBaselinePollState(env, runId)).toBeNull();
  });

  it("propagates other D1 failures to workflow retry handling", async () => {
    const { d1, env } = await buildInitializedSqliteBaselineFixture();
    vi.spyOn(d1.db, "batch").mockRejectedValueOnce(new Error("D1 unavailable"));
    await expect(getMlipBaselineSummary(env, runId)).rejects.toThrow("D1 unavailable");
    expect(d1.readQueries()).toHaveLength(0);
  });
});
