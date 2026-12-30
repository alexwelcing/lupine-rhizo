import { afterEach, describe, expect, it, vi } from "vitest";

vi.mock("cloudflare:workers", () => ({
  DurableObject: class DurableObjectMock {},
  WorkflowEntrypoint: class WorkflowEntrypointMock<EnvType = unknown> {
    protected env!: EnvType;
  },
}));

import { checkAccess, isGatedRoute } from "../../middleware/access";
import {
  exportDurableExperimentBundle,
  handleDurableSessionRoute,
  registerDurableExperimentRun,
  rebuildDurableExperimentView,
  reconcileAllExpiredDurableRuns,
  resolveDurableOperatorAuthFromRequest,
  sha256HexBytes,
  sha256HexText,
  type ClockFn,
  type DurableExperimentSpecInput,
  type DurableRouteAuth,
  type DurableRunReconcilerWorkflowParams,
} from "../durableSessionControl";
import { DurableRunReconcilerWorkflow } from "../durableRunReconcilerWorkflow";
import { handleResearchWorkflowRoute } from "../workflows";
import { buildStubEnv, stubConfig, stubQueue } from "../../testing/envStub";
import { createMemoryR2, createSqliteD1 } from "../../testing/sqliteD1";
import type { Env } from "../../types";

interface NodeFsLike {
  readFileSync(path: string): Uint8Array;
}

interface NodeUrlLike {
  fileURLToPath(url: string | URL): string;
}

interface NodePathLike {
  dirname(p: string): string;
  join(...parts: string[]): string;
}

function loadHalidesFixtureBytes(): Uint8Array {
  const proc = (globalThis as { process?: { getBuiltinModule?: (id: string) => unknown } }).process;
  const fs = proc?.getBuiltinModule?.("node:fs") as NodeFsLike | undefined;
  const urlMod = proc?.getBuiltinModule?.("node:url") as NodeUrlLike | undefined;
  const pathMod = proc?.getBuiltinModule?.("node:path") as NodePathLike | undefined;
  if (!fs || !urlMod || !pathMod) {
    throw new Error("Node builtin fs/url/path modules required in test environment");
  }
  const metaUrl = (import.meta as unknown as { url: string }).url;
  const dir = pathMod.dirname(urlMod.fileURLToPath(metaUrl));
  const raw = fs.readFileSync(pathMod.join(dir, "fixtures", "halides.315c17b4526d.csv"));
  return new Uint8Array(raw.buffer, raw.byteOffset, raw.byteLength);
}

function bytesToBase64(bytes: Uint8Array): string {
  let bin = "";
  for (let i = 0; i < bytes.byteLength; i += 1) bin += String.fromCharCode(bytes[i]);
  return btoa(bin);
}

function base64ToBytes(b64: string): Uint8Array {
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i += 1) out[i] = bin.charCodeAt(i);
  return out;
}

interface ParsedHalideRow {
  frame_id: number;
  base_ev: number;
  frame_ev: number;
}

function parseHalidesCsv(bytes: Uint8Array): ParsedHalideRow[] {
  const text = new TextDecoder("utf-8").decode(bytes);
  const lines = text.trimEnd().split(/\r?\n/);
  const header = lines[0].split(",");
  const frameIdx = header.indexOf("frame_id");
  const baseIdx = header.indexOf("base_ev");
  const frameEvIdx = header.indexOf("frame_ev");
  if (frameIdx < 0 || baseIdx < 0 || frameEvIdx < 0) {
    throw new Error("Missing expected halides.csv columns");
  }
  const rows: ParsedHalideRow[] = [];
  for (let i = 1; i < lines.length; i += 1) {
    if (!lines[i]) continue;
    const cols = lines[i].split(",");
    rows.push({
      frame_id: Number.parseInt(cols[frameIdx], 10),
      base_ev: Number(cols[baseIdx]),
      frame_ev: Number(cols[frameEvIdx]),
    });
  }
  return rows;
}

/**
 * Simulated worker calculation for the public halide rounding audit:
 * For each row in [startRow, endRow), pack little-endian `<dff`:
 *  1. binary64 frame_ev - base_ev
 *  2. float32(float32(frame_ev) - float32(base_ev))
 *  3. float32(frame_ev - base_ev)
 */
function computeHalideShardBytes(csvBytes: Uint8Array, startRow: number, endRow: number): Uint8Array {
  const rows = parseHalidesCsv(csvBytes).slice(startRow, endRow);
  const buffer = new ArrayBuffer(rows.length * 16);
  const view = new DataView(buffer);
  for (let index = 0; index < rows.length; index += 1) {
    const row = rows[index];
    const ref64 = row.frame_ev - row.base_ev;
    const roundFirst = Math.fround(Math.fround(row.frame_ev) - Math.fround(row.base_ev));
    const subtractFirst = Math.fround(ref64);
    const offset = index * 16;
    view.setFloat64(offset, ref64, true);
    view.setFloat32(offset + 8, roundFirst, true);
    view.setFloat32(offset + 12, subtractFirst, true);
  }
  return new Uint8Array(buffer);
}

function summarizePackedHalideShard(csvBytes: Uint8Array, startRow: number, endRow: number, packed: Uint8Array) {
  const rows = parseHalidesCsv(csvBytes).slice(startRow, endRow);
  expect(packed.byteLength).toBe(rows.length * 16);
  const view = new DataView(packed.buffer, packed.byteOffset, packed.byteLength);
  let earlyAbove1p5MeV = 0;
  let lateAbove1p5MeV = 0;
  const earlyLostFrames: number[] = [];
  const lateLostFrames: number[] = [];

  for (let i = 0; i < rows.length; i += 1) {
    const offset = i * 16;
    const ref64 = view.getFloat64(offset, true);
    const early = view.getFloat32(offset + 8, true);
    const late = view.getFloat32(offset + 12, true);
    if (Math.abs(early - ref64) * 1000 > 1.5) earlyAbove1p5MeV += 1;
    if (Math.abs(late - ref64) * 1000 > 1.5) lateAbove1p5MeV += 1;
    if (ref64 !== 0 && early === 0) earlyLostFrames.push(rows[i].frame_id);
    if (ref64 !== 0 && late === 0) lateLostFrames.push(rows[i].frame_id);
  }

  return {
    bytes: packed.byteLength,
    counts_above_1_5_mev: [earlyAbove1p5MeV, lateAbove1p5MeV],
    lost_frame_ids: [earlyLostFrames, lateLostFrames],
  };
}

class ControlledClock {
  private currentMs: number;

  constructor(initialIso = "2026-12-15T00:00:00.000Z") {
    this.currentMs = Date.parse(initialIso);
  }

  readonly now: ClockFn = () => new Date(this.currentMs);

  advanceSeconds(seconds: number): void {
    this.currentMs += seconds * 1000;
  }
}

function buildDurableTestHarness(overrides: Partial<Env> = {}) {
  const d1 = createSqliteD1();
  const r2 = createMemoryR2();
  const queue = stubQueue();
  const config = stubConfig();
  const fetchSpy = vi.fn(async () => {
    throw new Error("unexpected external paid provider or network call");
  });
  vi.stubGlobal("fetch", fetchSpy);
  const clock = new ControlledClock();

  const env: Env = buildStubEnv({
    LEDGER: d1.db,
    ARTIFACTS: r2.bucket,
    CONFIG: config,
    RESEARCH_QUEUE: queue,
    SESSION_PULL_ENABLED: "true",
    ...overrides,
  });

  const callRoute = async (
    pathname: string,
    method: string,
    body?: unknown,
    auth: DurableRouteAuth = {},
  ) => {
    const res = await handleResearchWorkflowRoute(
      env,
      new URL(`https://worker.test${pathname}`),
      method,
      body === undefined ? "" : JSON.stringify(body),
      auth,
      clock.now,
    );
    if (!res) throw new Error(`Route not handled: ${method} ${pathname}`);
    const json = await res.json() as Record<string, unknown>;
    return { status: res.status, json };
  };

  return { d1, r2, queue, env, fetchSpy, clock, callRoute };
}

const PINNED_HALIDES_COMMIT = "315c17b4526dd5cd29d1c1e70524d8cbfb68152e";
const PINNED_SOURCE_SHA256 = "89f8483b44ee3d34fb1d0eecf53efc71ad9bceff766646ff8fa8ba68dfce953e";
const EXPECTED_SHARD_A_SHA256 = "730b5bee4715394a98ac244e8a50e66abd06ff0dbeee7f4b76fe2087763bf2cf";
const EXPECTED_SHARD_B_SHA256 = "eaad52b1253a65a5fceae73e9e926175f19cc0d37f5d055400ede2a9ec392e47";
const EXPECTED_COMBINED_SHA256 = "61c30f7908af1404997063bf8bb7ef9e9b9c1f64bb76723da335d3f2a91e4fd7";

function buildHalideAuditSpec(overrides: Partial<DurableExperimentSpecInput> = {}): DurableExperimentSpecInput {
  return {
    task_id: "halide-rounding-audit@v1",
    entrypoint: "lupine.pipeline_checks.halide_rounding_audit_v1",
    fixture_id: "desktop-halides-v0.2.0",
    source_commit: PINNED_HALIDES_COMMIT,
    input_sha256: PINNED_SOURCE_SHA256,
    transformation: "frame_ev_minus_base_ev_f64_f32early_f32late",
    packing: "little endian <dff in eV per cell, no header, original CSV order",
    units: "eV_per_cell",
    code_version: "runner-rev-03a3c63",
    dependency_lock_sha256: "0000000000000000000000000000000000000000000000000000000000000001",
    precision: "ieee754-binary64-and-binary32",
    split: "two-halves-619-rows-original-order",
    seed: 0,
    parts: [
      { part_id: "A", part_index: 0, start_row: 0, end_row: 619 },
      { part_id: "B", part_index: 1, start_row: 619, end_row: 1238 },
    ],
    ...overrides,
  };
}

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe("durable experiment session control plane and interrupted-run recovery rehearsal", () => {
  it("batches part reads for the owner's page before filtering claimable runs", async () => {
    const { env, clock, d1, callRoute } = buildDurableTestHarness();
    const input = loadHalidesFixtureBytes();
    async function register(run_id: string, owner_id = "alpha", spec = buildHalideAuditSpec()) {
      clock.advanceSeconds(1);
      await registerDurableExperimentRun(env, {
        run_id, owner_id, max_concurrent_claims: 1, spec, input_bytes: input,
      }, clock.now);
    }
    async function list(query = "", operatorId = "alpha") {
      d1.resetQueryLog();
      const res = await callRoute("/research/durable-runs" + query, "GET", undefined, { operatorId });
      expect(res.status).toBe(200);
      expect(d1.businessWrites()).toEqual([]);
      for (const { sql } of d1.readQueries()) expect(sql).not.toMatch(/SELECT\s+\*/i);
      return res.json.runs as { run_id: string; claimable_part_ids: string[] }[];
    }

    for (let i = 1; i <= 51; i++) await register("run-" + i);
    await register("other", "beta");
    d1.exec(`
      UPDATE durable_experiment_runs SET rollback_active = 1 WHERE run_id = 'run-51';
      UPDATE durable_experiment_parts SET status = 'completed', accepted_output_sha256 = 'verified'
        WHERE run_id = 'run-50' AND part_id = 'A';
      UPDATE durable_experiment_parts SET status = 'on_hold', attempt_count = 1,
        replacement_authorized_generation = part_index + 1 WHERE run_id = 'run-49';
    `);
    expect(await list("", "empty")).toEqual([]);
    expect(d1.readQueries()).toHaveLength(1);
    const page = await list();
    expect(d1.readQueries()).toHaveLength(2);
    expect(page).toHaveLength(20);
    expect(page[0]).toMatchObject({ run_id: "run-51", claimable_part_ids: [] });
    expect(page[1]).toMatchObject({ run_id: "run-50", completed_parts_count: 1, claimable_part_ids: ["B"] });
    expect(page[2]).toMatchObject({ run_id: "run-49", completed_parts_count: 0, claimable_part_ids: ["B"] });
    expect(await list("?limit=1&claimable=1")).toEqual([]);
    const capped = await list("?limit=100");
    expect(d1.readQueries()).toHaveLength(2);
    expect(d1.readQueries()[1].bindings).toEqual(capped.map(r => r.run_id));
    expect(capped.map(r => r.run_id)).toEqual(Array.from({ length: 50 }, (_, i) => "run-" + (51 - i)));

    // A single oversized run stays separate. Numeric part order differs from ID order.
    const parts = Array.from({ length: 1238 }, (_, i) => ({
      part_id: "part-" + i, part_index: i, start_row: i, end_row: i + 1,
    }));
    await register("large", "alpha", buildHalideAuditSpec({ parts }));
    const mixed = await list("?limit=4");
    expect(d1.readQueries().slice(1).map(q => q.bindings)).toEqual([
      ["large"], ["run-51", "run-50", "run-49"],
    ]);
    expect(mixed[0].claimable_part_ids).toEqual(parts.map(p => p.part_id));
    expect(mixed.slice(1)).toEqual(page.slice(0, 3));
  });

  it("gates durable routes and keeps the session pull backend disabled by default", async () => {
    expect(isGatedRoute("/research/durable-runs", "POST")).toBe(true);
    expect(isGatedRoute("/research/durable-runs/r1", "GET")).toBe(true);
    expect(isGatedRoute("/research/durable-runs/r1/input", "GET")).toBe(true);
    expect(isGatedRoute("/research/durable-runs/r1/parts/A/claim", "POST")).toBe(true);

    // Session bearer token can reach session pull routes only when SESSION_PULL_ENABLED=true,
    // and never unlocks operator control routes.
    const claimReq = new Request("https://worker.test/research/durable-runs/r1/parts/A/claim", {
      method: "POST",
      headers: { Authorization: "Bearer lpsess_example" },
    });
    const operatorReq = new Request("https://worker.test/research/durable-runs/r1/parts/A/authorize-replacement", {
      method: "POST",
      headers: { Authorization: "Bearer lpsess_example" },
    });

    const deniedWhenDisabled = await checkAccess(claimReq, buildStubEnv({}), []);
    expect(deniedWhenDisabled?.status).toBe(403);

    const allowedToHandlerWhenEnabled = await checkAccess(
      claimReq,
      buildStubEnv({ SESSION_PULL_ENABLED: "true" }),
      [],
    );
    expect(allowedToHandlerWhenEnabled).toBeNull();

    const deniedOnOperatorRoute = await checkAccess(
      operatorReq,
      buildStubEnv({ SESSION_PULL_ENABLED: "true" }),
      [],
    );
    expect(deniedOnOperatorRoute?.status).toBe(403);

    // Route handler itself also enforces disabled_backend even if invoked directly
    const harness = buildDurableTestHarness({ SESSION_PULL_ENABLED: "false" });
    const csvBytes = loadHalidesFixtureBytes();
    const reg = await harness.callRoute(
      "/research/durable-runs",
      "POST",
      {
        run_id: "disabled-check",
        max_concurrent_claims: 1,
        spec: buildHalideAuditSpec(),
        input_base64: bytesToBase64(csvBytes),
      },
      { operatorId: "operator-alpha" },
    );
    expect(reg.status).toBe(201);

    const grantDenied = await harness.callRoute(
      "/research/durable-runs/disabled-check/grants",
      "POST",
      {
        session_id: "colab-1",
        runner_revision: "runner-rev-03a3c63",
        environment_digest: "sha256:env-1",
        device: { kind: "cpu" },
        ttl_seconds: 600,
      },
      { operatorId: "operator-alpha" },
    );
    expect(grantDenied.status).toBe(403);
    expect(grantDenied.json.reason_code).toBe("disabled_backend");
  });

  it("rehearses the full two-part halide interruption, duplicate rejection, cross-client recovery, and 19,808-byte answer key check", async () => {
    const csvBytes = loadHalidesFixtureBytes();
    expect(await sha256HexBytes(csvBytes)).toBe(PINNED_SOURCE_SHA256);

    const harness = buildDurableTestHarness({ SESSION_PULL_ENABLED: "true" });
    const spec = buildHalideAuditSpec();

    // ─── Step 1: Submit immutable run twice, race two claimants for A, retry dropped ack ───
    const firstCreate = await harness.callRoute(
      "/research/durable-runs",
      "POST",
      {
        run_id: "halide-rehearsal-01",
        max_concurrent_claims: 1,
        spec,
        input_base64: bytesToBase64(csvBytes),
      },
      { operatorId: "operator-primary" },
    );
    expect(firstCreate.status).toBe(201);
    expect(firstCreate.json.idempotent_replay).toBe(false);

    const duplicateCreate = await harness.callRoute(
      "/research/durable-runs",
      "POST",
      {
        run_id: "halide-rehearsal-01",
        max_concurrent_claims: 1,
        spec,
        input_base64: bytesToBase64(csvBytes),
      },
      { operatorId: "operator-primary" },
    );
    expect(duplicateCreate.status).toBe(200);
    expect(duplicateCreate.json.idempotent_replay).toBe(true);

    // Issue short-lived grants for two independent simulated sessions
    const grant1Res = await harness.callRoute(
      "/research/durable-runs/halide-rehearsal-01/grants",
      "POST",
      {
        session_id: "colab-session-1",
        runner_revision: "runner-rev-03a3c63",
        environment_digest: "sha256:py311-colab-cpu-v1",
        device: { runtime: "simulated-colab", accelerator: "cpu" },
        ttl_seconds: 1800,
      },
      { operatorId: "operator-primary" },
    );
    const grant2Res = await harness.callRoute(
      "/research/durable-runs/halide-rehearsal-01/grants",
      "POST",
      {
        session_id: "colab-session-2",
        runner_revision: "runner-rev-03a3c63",
        environment_digest: "sha256:py311-colab-cpu-v1",
        device: { runtime: "simulated-colab", accelerator: "cpu" },
        ttl_seconds: 1800,
      },
      { operatorId: "operator-primary" },
    );
    expect(grant1Res.status).toBe(201);
    expect(grant2Res.status).toBe(201);
    const token1 = String(grant1Res.json.session_token);
    const token2 = String(grant2Res.json.session_token);

    // Both claimants race for Part A with capacity = 1; exactly one claim wins
    const [race1, race2] = await Promise.all([
      harness.callRoute(
        "/research/durable-runs/halide-rehearsal-01/parts/A/claim",
        "POST",
        { lease_seconds: 300 },
        { authorization: `Bearer ${token1}` },
      ),
      harness.callRoute(
        "/research/durable-runs/halide-rehearsal-01/parts/A/claim",
        "POST",
        { lease_seconds: 300 },
        { authorization: `Bearer ${token2}` },
      ),
    ]);

    const raceOutcomes = [
      { res: race1, token: token1 },
      { res: race2, token: token2 },
    ];
    const winners = raceOutcomes.filter((entry) => entry.res.status === 200);
    const losers = raceOutcomes.filter((entry) => entry.res.status === 409);
    expect(winners).toHaveLength(1);
    expect(losers).toHaveLength(1);

    // Also verify capacity = 1 blocks the losing claimant from claiming Part B while A is active!
    const loserCapacityCheck = await harness.callRoute(
      "/research/durable-runs/halide-rehearsal-01/parts/B/claim",
      "POST",
      { lease_seconds: 300 },
      { authorization: `Bearer ${losers[0].token}` },
    );
    expect(loserCapacityCheck.status).toBe(409);
    expect(loserCapacityCheck.json.reason_code).toBe("capacity_exhausted");

    // Winning claimant downloads input from R2 via Worker, verifies input_sha256, computes A.bin, uploads & commits
    const winnerTokenA = winners[0].token;
    const attemptA = (winners[0].res.json.attempt as { attempt_id: string }).attempt_id;
    const partASpec = winners[0].res.json.part as { start_row: number; end_row: number };

    const inputFetchA = await harness.callRoute(
      "/research/durable-runs/halide-rehearsal-01/input",
      "GET",
      undefined,
      { authorization: `Bearer ${winnerTokenA}` },
    );
    expect(inputFetchA.status).toBe(200);
    const fetchedCsvA = base64ToBytes(String(inputFetchA.json.input_base64));
    expect(await sha256HexBytes(fetchedCsvA)).toBe(PINNED_SOURCE_SHA256);

    const shardABytes = computeHalideShardBytes(fetchedCsvA, partASpec.start_row, partASpec.end_row);
    const shardASha = await sha256HexBytes(shardABytes);

    const commitA1 = await harness.callRoute(
      "/research/durable-runs/halide-rehearsal-01/parts/A/submit",
      "POST",
      {
        attempt_id: attemptA,
        output_sha256: shardASha,
        bytes_base64: bytesToBase64(shardABytes),
      },
      { authorization: `Bearer ${winnerTokenA}` },
    );
    expect(commitA1.status).toBe(200);
    expect(commitA1.json.idempotent_replay).toBe(false);
    const firstReceiptA = String(commitA1.json.receipt_id);

    // Drop acknowledgement and retry identical upload/commit: returns original receipt ID, no second row
    harness.clock.advanceSeconds(10);
    const commitARetry = await harness.callRoute(
      "/research/durable-runs/halide-rehearsal-01/parts/A/submit",
      "POST",
      {
        attempt_id: attemptA,
        output_sha256: shardASha,
        bytes_base64: bytesToBase64(shardABytes),
      },
      { authorization: `Bearer ${winnerTokenA}` },
    );
    expect(commitARetry.status).toBe(200);
    expect(commitARetry.json.idempotent_replay).toBe(true);
    expect(commitARetry.json.receipt_id).toBe(firstReceiptA);

    // ─── Step 2: Session 1 claims B, loses connection between R2 stage and D1 commit, lease expires into hold ───
    const claimB1 = await harness.callRoute(
      "/research/durable-runs/halide-rehearsal-01/parts/B/claim",
      "POST",
      { lease_seconds: 300 },
      { authorization: `Bearer ${token1}` },
    );
    expect(claimB1.status).toBe(200);
    const attemptB1 = (claimB1.json.attempt as { attempt_id: string }).attempt_id;
    const partBSpec = claimB1.json.part as { start_row: number; end_row: number };

    const shardBBytes = computeHalideShardBytes(fetchedCsvA, partBSpec.start_row, partBSpec.end_row);
    const shardBSha = await sha256HexBytes(shardBBytes);

    // Session 1 uploads B.bin to R2 staging, then vanishes BEFORE D1 commit!
    const stagedB1 = await harness.callRoute(
      "/research/durable-runs/halide-rehearsal-01/parts/B/stage",
      "POST",
      {
        attempt_id: attemptB1,
        output_sha256: shardBSha,
        bytes_base64: bytesToBase64(shardBBytes),
      },
      { authorization: `Bearer ${token1}` },
    );
    expect(stagedB1.status).toBe(200);

    // Advance controllable clock past lease expiry (301s) and reconcile (twice, verifying duplicate workflow notification safety)
    harness.clock.advanceSeconds(305);
    const reconcile1 = await harness.callRoute(
      "/research/durable-runs/halide-rehearsal-01/reconcile",
      "POST",
    );
    expect(reconcile1.status).toBe(200);
    expect(reconcile1.json).toMatchObject({
      run_status: "on_hold",
      expired_parts: ["B"],
    });

    const reconcileDuplicate = await harness.callRoute(
      "/research/durable-runs/halide-rehearsal-01/reconcile",
      "POST",
    );
    expect(reconcileDuplicate.status).toBe(200);
    expect(reconcileDuplicate.json).toMatchObject({
      run_status: "on_hold",
      expired_parts: [],
    });

    // Operator laptop closes (zero retained client state). Inspect from a second authenticated client via D1+R2 only:
    const unauthenticatedInspect = await harness.callRoute(
      "/research/durable-runs/halide-rehearsal-01",
      "GET",
    );
    expect(unauthenticatedInspect.status).toBe(403);
    expect(unauthenticatedInspect.json.reason_code).toBe("missing_operator_owner");

    const heldInspect = await harness.callRoute(
      "/research/durable-runs/halide-rehearsal-01",
      "GET",
      undefined,
      { operatorId: "operator-primary" },
    );
    expect(heldInspect.status).toBe(200);
    expect(heldInspect.json.is_complete_and_verified).toBe(false);
    expect(heldInspect.json.can_claim_success).toBe(false);
    expect((heldInspect.json.run as { status: string }).status).toBe("on_hold");
    const heldParts = heldInspect.json.parts as Array<{ part_id: string; status: string; verified: boolean }>;
    expect(heldParts.find((p) => p.part_id === "A")).toMatchObject({ status: "completed", verified: true });
    expect(heldParts.find((p) => p.part_id === "B")).toMatchObject({ status: "on_hold", verified: false });

    // Without an operator replacement decision, no session can claim B (zero automatic retry)
    const unauthorizedClaimOnHold = await harness.callRoute(
      "/research/durable-runs/halide-rehearsal-01/parts/B/claim",
      "POST",
      { lease_seconds: 300 },
      { authorization: `Bearer ${token2}` },
    );
    expect(unauthorizedClaimOnHold.status).toBe(409);
    expect(unauthorizedClaimOnHold.json.reason_code).toBe("part_on_hold_awaiting_operator_decision");
    expect(harness.fetchSpy).not.toHaveBeenCalled();
    expect(harness.queue.sent).toEqual([]);

    // ─── Step 3: Fresh client explicitly authorizes 1 replacement for B only; stale Session 1 rejected before AND after B succeeds ───
    const authorizeRes = await harness.callRoute(
      "/research/durable-runs/halide-rehearsal-01/parts/B/authorize-replacement",
      "POST",
      { reason: "Session 1 disappeared after upload before commit; authorize replacement on device 2" },
      { operatorId: "operator-primary" },
    );
    expect(authorizeRes.status).toBe(200);
    expect(authorizeRes.json).toMatchObject({
      run_id: "halide-rehearsal-01",
      part_id: "B",
      authorized_generation: 2,
    });

    // Replacement session claims B (Attempt 3 overall)
    const claimB2 = await harness.callRoute(
      "/research/durable-runs/halide-rehearsal-01/parts/B/claim",
      "POST",
      { lease_seconds: 300 },
      { authorization: `Bearer ${token2}` },
    );
    expect(claimB2.status).toBe(200);
    const attemptB2 = (claimB2.json.attempt as { attempt_id: string; generation: number }).attempt_id;
    expect((claimB2.json.attempt as { generation: number }).generation).toBe(2);

    // Stale Session 1 tries to heartbeat AND tries to commit its late (correct!) answer BEFORE Session 2 finishes -> REJECTED!
    const staleHeartbeat = await harness.callRoute(
      "/research/durable-runs/halide-rehearsal-01/parts/B/heartbeat",
      "POST",
      { attempt_id: attemptB1, lease_seconds: 300 },
      { authorization: `Bearer ${token1}` },
    );
    expect(staleHeartbeat.status).toBe(409);
    expect(staleHeartbeat.json.reason_code).toBe("stale_heartbeat");

    const staleCommitBeforeFinish = await harness.callRoute(
      "/research/durable-runs/halide-rehearsal-01/parts/B/commit",
      "POST",
      {
        attempt_id: attemptB1,
        output_sha256: shardBSha,
        staged_r2_key: String(stagedB1.json.staged_r2_key),
      },
      { authorization: `Bearer ${token1}` },
    );
    expect(staleCommitBeforeFinish.status).toBe(409);
    expect(staleCommitBeforeFinish.json.reason_code).toBe("stale_or_expired_attempt");

    // Replacement Session 2 fetches input independently, computes B.bin, and commits B -> ACCEPTED!
    const inputFetchB = await harness.callRoute(
      "/research/durable-runs/halide-rehearsal-01/input",
      "GET",
      undefined,
      { authorization: `Bearer ${token2}` },
    );
    const fetchedCsvB = base64ToBytes(String(inputFetchB.json.input_base64));
    const replacementShardB = computeHalideShardBytes(fetchedCsvB, 619, 1238);
    const replacementShaB = await sha256HexBytes(replacementShardB);

    const commitB2 = await harness.callRoute(
      "/research/durable-runs/halide-rehearsal-01/parts/B/submit",
      "POST",
      {
        attempt_id: attemptB2,
        output_sha256: replacementShaB,
        bytes_base64: bytesToBase64(replacementShardB),
      },
      { authorization: `Bearer ${token2}` },
    );
    expect(commitB2.status).toBe(200);
    expect(commitB2.json.run_status).toBe("completed");

    // Stale Session 1 submits its late (correct!) answer AFTER B succeeded -> REJECTED AGAIN!
    const staleCommitAfterFinish = await harness.callRoute(
      "/research/durable-runs/halide-rehearsal-01/parts/B/commit",
      "POST",
      {
        attempt_id: attemptB1,
        output_sha256: shardBSha,
        staged_r2_key: String(stagedB1.json.staged_r2_key),
      },
      { authorization: `Bearer ${token1}` },
    );
    expect(staleCommitAfterFinish.status).toBe(409);
    expect(staleCommitAfterFinish.json.reason_code).toBe("part_already_accepted");

    // ─── Step 4: Rebuild view from D1 + referenced R2 objects alone (zero inherited client state) ───
    const rebuilt = await rebuildDurableExperimentView(
      { LEDGER: harness.d1.db, ARTIFACTS: harness.r2.bucket },
      "halide-rehearsal-01",
    );

    expect(rebuilt.can_claim_success).toBe(true);
    expect(rebuilt.is_complete_and_verified).toBe(true);
    expect(rebuilt.run.status).toBe("completed");
    expect(rebuilt.parts).toHaveLength(2);
    expect(rebuilt.parts.every((p) => p.verified && p.accepted_attempt_id !== null)).toBe(true);
    expect(rebuilt.parts[0].accepted_attempt_id).toBe(attemptA);
    expect(rebuilt.parts[1].accepted_attempt_id).toBe(attemptB2);

    // Exactly three attempt records for the main interruption scenario:
    //  1. Part A gen 1 (completed)
    //  2. Part B gen 1 (expired_hold)
    //  3. Part B gen 2 (completed)
    expect(rebuilt.attempts).toHaveLength(3);
    expect(
      rebuilt.attempts.map((a) => ({
        part_id: a.part_id,
        generation: a.generation,
        status: a.status,
      })),
    ).toEqual([
      { part_id: "A", generation: 1, status: "completed" },
      { part_id: "B", generation: 1, status: "expired_hold" },
      { part_id: "B", generation: 2, status: "completed" },
    ]);

    // Exactly one finish decision
    expect(rebuilt.finish_decisions).toHaveLength(1);
    expect(rebuilt.finish_decisions[0].reason_code).toBe("all_parts_verified");

    // Verify D1 triggers enforce append-only decisions and immutable single accepted result per part
    await expect(
      harness.d1.db.prepare(`DELETE FROM durable_experiment_decisions WHERE run_id = ?1`).bind("halide-rehearsal-01").run(),
    ).rejects.toThrow(/append-only/);
    await expect(
      harness.d1.db.prepare(
        `UPDATE durable_experiment_parts SET accepted_output_sha256 = 'tampered' WHERE run_id = ?1 AND part_id = 'A'`,
      ).bind("halide-rehearsal-01").run(),
    ).rejects.toThrow(/immutable/);

    // ─── Step 5: Byte-exact verification of all 19,808 packed bytes against reference.json ───
    const rebuiltA = rebuilt.parts[0].bytes!;
    const rebuiltB = rebuilt.parts[1].bytes!;
    const rebuiltCombined = rebuilt.combined_bytes!;

    expect(rebuiltA.byteLength).toBe(9904);
    expect(rebuiltB.byteLength).toBe(9904);
    expect(rebuiltCombined.byteLength).toBe(19808);

    expect(await sha256HexBytes(rebuiltA)).toBe(EXPECTED_SHARD_A_SHA256);
    expect(await sha256HexBytes(rebuiltB)).toBe(EXPECTED_SHARD_B_SHA256);
    expect(rebuilt.combined_sha256).toBe(EXPECTED_COMBINED_SHA256);

    const summaryA = summarizePackedHalideShard(csvBytes, 0, 619, rebuiltA);
    const summaryB = summarizePackedHalideShard(csvBytes, 619, 1238, rebuiltB);
    const summaryCombined = summarizePackedHalideShard(csvBytes, 0, 1238, rebuiltCombined);

    expect(summaryA).toEqual({
      bytes: 9904,
      counts_above_1_5_mev: [137, 0],
      lost_frame_ids: [[24], []],
    });
    expect(summaryB).toEqual({
      bytes: 9904,
      counts_above_1_5_mev: [37, 0],
      lost_frame_ids: [[], []],
    });
    expect(summaryCombined).toEqual({
      bytes: 19808,
      counts_above_1_5_mev: [174, 0],
      lost_frame_ids: [[24], []],
    });

    expect(harness.fetchSpy).not.toHaveBeenCalled();
    expect(harness.queue.sent).toEqual([]);
  });

  it("rejects corrupted blobs, foreign runs, conflicting digests, wrong code versions, unallowlisted code, and cancellation", async () => {
    const csvBytes = loadHalidesFixtureBytes();
    const harness = buildDurableTestHarness({ SESSION_PULL_ENABLED: "true" });

    // Unallowlisted task and arbitrary entrypoint rejected
    const badTask = await harness.callRoute(
      "/research/durable-runs",
      "POST",
      {
        run_id: "bad-task-run",
        spec: buildHalideAuditSpec({ task_id: "shell-exec@v1" }),
        input_base64: bytesToBase64(csvBytes),
      },
      { operatorId: "operator-1" },
    );
    expect(badTask.status).toBe(403);
    expect(badTask.json.reason_code).toBe("unallowlisted_task");

    const badEntry = await harness.callRoute(
      "/research/durable-runs",
      "POST",
      {
        run_id: "bad-entry-run",
        spec: buildHalideAuditSpec({ entrypoint: "os.system" }),
        input_base64: bytesToBase64(csvBytes),
      },
      { operatorId: "operator-1" },
    );
    expect(badEntry.status).toBe(403);
    expect(badEntry.json.reason_code).toBe("invalid_entrypoint");

    // Register two valid runs (`run-alpha` and `run-beta`)
    await harness.callRoute(
      "/research/durable-runs",
      "POST",
      { run_id: "run-alpha", max_concurrent_claims: 2, spec: buildHalideAuditSpec(), input_base64: bytesToBase64(csvBytes) },
      { operatorId: "operator-1" },
    );
    await harness.callRoute(
      "/research/durable-runs",
      "POST",
      { run_id: "run-beta", max_concurrent_claims: 1, spec: buildHalideAuditSpec({ seed: 7 }), input_base64: bytesToBase64(csvBytes) },
      { operatorId: "operator-1" },
    );

    // Changing specification under existing run_id rejected
    const specConflict = await harness.callRoute(
      "/research/durable-runs",
      "POST",
      { run_id: "run-alpha", spec: buildHalideAuditSpec({ seed: 99 }), input_base64: bytesToBase64(csvBytes) },
      { operatorId: "operator-1" },
    );
    expect(specConflict.status).toBe(409);
    expect(specConflict.json.reason_code).toBe("spec_conflict");

    // Wrong runner code version rejected at grant issuance
    const wrongVersionGrant = await harness.callRoute(
      "/research/durable-runs/run-alpha/grants",
      "POST",
      {
        session_id: "s-bad-ver",
        runner_revision: "runner-rev-tampered",
        environment_digest: "sha256:env",
        device: {},
        ttl_seconds: 600,
      },
      { operatorId: "operator-1" },
    );
    expect(wrongVersionGrant.status).toBe(409);
    expect(wrongVersionGrant.json.reason_code).toBe("wrong_runner_revision");

    // Issue valid grant for run-alpha
    const alphaGrant = await harness.callRoute(
      "/research/durable-runs/run-alpha/grants",
      "POST",
      {
        session_id: "s-alpha",
        runner_revision: "runner-rev-03a3c63",
        environment_digest: "sha256:env",
        device: {},
        ttl_seconds: 600,
      },
      { operatorId: "operator-1" },
    );
    const alphaToken = String(alphaGrant.json.session_token);

    // Foreign run claim rejected
    const foreignClaim = await harness.callRoute(
      "/research/durable-runs/run-beta/parts/A/claim",
      "POST",
      { lease_seconds: 300 },
      { authorization: `Bearer ${alphaToken}` },
    );
    expect(foreignClaim.status).toBe(403);
    expect(foreignClaim.json.reason_code).toBe("foreign_run");

    // Claim A and B on run-alpha
    const claimA = await harness.callRoute(
      "/research/durable-runs/run-alpha/parts/A/claim",
      "POST",
      { lease_seconds: 300 },
      { authorization: `Bearer ${alphaToken}` },
    );
    const attemptA = (claimA.json.attempt as { attempt_id: string }).attempt_id;

    // Wrong code version reported during claim/submit rejected
    const wrongVerClaim = await harness.callRoute(
      "/research/durable-runs/run-alpha/parts/B/claim",
      "POST",
      { lease_seconds: 300, runner_revision: "runner-rev-old" },
      { authorization: `Bearer ${alphaToken}` },
    );
    expect(wrongVerClaim.status).toBe(409);
    expect(wrongVerClaim.json.reason_code).toBe("wrong_runner_revision");

    const claimB = await harness.callRoute(
      "/research/durable-runs/run-alpha/parts/B/claim",
      "POST",
      { lease_seconds: 300 },
      { authorization: `Bearer ${alphaToken}` },
    );
    const attemptB = (claimB.json.attempt as { attempt_id: string }).attempt_id;

    // Corrupted blob (bit-flipped byte vs declared SHA-256) rejected
    const validABytes = computeHalideShardBytes(csvBytes, 0, 619);
    const validASha = await sha256HexBytes(validABytes);
    const corruptedABytes = new Uint8Array(validABytes);
    corruptedABytes[42] ^= 0xff;

    const corruptedSubmit = await harness.callRoute(
      "/research/durable-runs/run-alpha/parts/A/submit",
      "POST",
      {
        attempt_id: attemptA,
        output_sha256: validASha,
        bytes_base64: bytesToBase64(corruptedABytes),
      },
      { authorization: `Bearer ${alphaToken}` },
    );
    expect(corruptedSubmit.status).toBe(422);
    expect(corruptedSubmit.json.reason_code).toBe("corrupted_blob");

    // Accept valid A, then test conflicting digest from the same accepted attempt
    const validSubmitA = await harness.callRoute(
      "/research/durable-runs/run-alpha/parts/A/submit",
      "POST",
      {
        attempt_id: attemptA,
        output_sha256: validASha,
        bytes_base64: bytesToBase64(validABytes),
      },
      { authorization: `Bearer ${alphaToken}` },
    );
    expect(validSubmitA.status).toBe(200);

    const conflictingSha = await sha256HexBytes(corruptedABytes);
    const conflictingResubmit = await harness.callRoute(
      "/research/durable-runs/run-alpha/parts/A/submit",
      "POST",
      {
        attempt_id: attemptA,
        output_sha256: conflictingSha,
        bytes_base64: bytesToBase64(corruptedABytes),
      },
      { authorization: `Bearer ${alphaToken}` },
    );
    expect(conflictingResubmit.status).toBe(409);
    expect(conflictingResubmit.json.reason_code).toBe("conflicting_digest");

    // Cancel run while B is in-flight -> late submission on B rejected
    const cancelRes = await harness.callRoute(
      "/research/durable-runs/run-alpha/cancel",
      "POST",
      { reason: "operator aborted test run" },
      { operatorId: "operator-1" },
    );
    expect(cancelRes.status).toBe(200);

    const validBBytes = computeHalideShardBytes(csvBytes, 619, 1238);
    const validBSha = await sha256HexBytes(validBBytes);
    const submitAfterCancel = await harness.callRoute(
      "/research/durable-runs/run-alpha/parts/B/submit",
      "POST",
      {
        attempt_id: attemptB,
        output_sha256: validBSha,
        bytes_base64: bytesToBase64(validBBytes),
      },
      { authorization: `Bearer ${alphaToken}` },
    );
    expect(submitAfterCancel.status).toBe(409);
    expect(submitAfterCancel.json.reason_code).toBe("run_cancelled");
  });

  it("exercises rollback with an in-flight task: closes active attempts, preserves verified objects, and never forwards to paid providers", async () => {
    const csvBytes = loadHalidesFixtureBytes();
    const harness = buildDurableTestHarness({ SESSION_PULL_ENABLED: "true" });

    await harness.callRoute(
      "/research/durable-runs",
      "POST",
      {
        run_id: "rollback-drill-01",
        max_concurrent_claims: 1,
        spec: buildHalideAuditSpec(),
        input_base64: bytesToBase64(csvBytes),
      },
      { operatorId: "operator-rb" },
    );

    const grantRes = await harness.callRoute(
      "/research/durable-runs/rollback-drill-01/grants",
      "POST",
      {
        session_id: "colab-rb-1",
        runner_revision: "runner-rev-03a3c63",
        environment_digest: "sha256:env",
        device: { runtime: "simulated-colab" },
        ttl_seconds: 1200,
      },
      { operatorId: "operator-rb" },
    );
    const token = String(grantRes.json.session_token);

    // Complete and verify Part A
    const claimA = await harness.callRoute(
      "/research/durable-runs/rollback-drill-01/parts/A/claim",
      "POST",
      { lease_seconds: 300 },
      { authorization: `Bearer ${token}` },
    );
    const attemptA = (claimA.json.attempt as { attempt_id: string }).attempt_id;
    const bytesA = computeHalideShardBytes(csvBytes, 0, 619);
    const shaA = await sha256HexBytes(bytesA);
    const submitA = await harness.callRoute(
      "/research/durable-runs/rollback-drill-01/parts/A/submit",
      "POST",
      { attempt_id: attemptA, output_sha256: shaA, bytes_base64: bytesToBase64(bytesA) },
      { authorization: `Bearer ${token}` },
    );
    expect(submitA.status).toBe(200);

    // Claim Part B (in-flight active task)
    const claimB = await harness.callRoute(
      "/research/durable-runs/rollback-drill-01/parts/B/claim",
      "POST",
      { lease_seconds: 300 },
      { authorization: `Bearer ${token}` },
    );
    const attemptB = (claimB.json.attempt as { attempt_id: string }).attempt_id;

    // Trigger rollback while B is in-flight
    const rbRes = await harness.callRoute(
      "/research/durable-runs/rollback-drill-01/rollback",
      "POST",
      { reason: "emergency rollback drill with in-flight part B" },
      { operatorId: "operator-rb" },
    );
    expect(rbRes.status).toBe(200);
    expect(rbRes.json).toEqual({
      run_id: "rollback-drill-01",
      status: "rolled_back",
      closed_attempts: [attemptB],
      preserved_verified_parts: ["A"],
      unresolved_parts: ["B"],
      forwarded_to_billable_provider: false,
    });

    // New grants, claims, and in-flight uploads are all disabled after rollback
    const newGrantAfterRb = await harness.callRoute(
      "/research/durable-runs/rollback-drill-01/grants",
      "POST",
      {
        session_id: "colab-rb-2",
        runner_revision: "runner-rev-03a3c63",
        environment_digest: "sha256:env",
        device: {},
        ttl_seconds: 600,
      },
      { operatorId: "operator-rb" },
    );
    expect(newGrantAfterRb.status).toBe(409);
    expect(newGrantAfterRb.json.reason_code).toBe("run_rolled_back");

    const bytesB = computeHalideShardBytes(csvBytes, 619, 1238);
    const shaB = await sha256HexBytes(bytesB);
    const uploadAfterRb = await harness.callRoute(
      "/research/durable-runs/rollback-drill-01/parts/B/submit",
      "POST",
      { attempt_id: attemptB, output_sha256: shaB, bytes_base64: bytesToBase64(bytesB) },
      { authorization: `Bearer ${token}` },
    );
    expect(uploadAfterRb.status).toBe(409);
    expect(uploadAfterRb.json.reason_code).toBe("run_rolled_back");

    // Rebuilt view preserves verified Part A bytes intact and refuses success claim
    const rebuilt = await rebuildDurableExperimentView(
      { LEDGER: harness.d1.db, ARTIFACTS: harness.r2.bucket },
      "rollback-drill-01",
    );
    expect(rebuilt.can_claim_success).toBe(false);
    expect(rebuilt.parts[0].verified).toBe(true);
    expect(await sha256HexBytes(rebuilt.parts[0].bytes!)).toBe(EXPECTED_SHARD_A_SHA256);
    expect(rebuilt.parts[1].verified).toBe(false);

    // Operator replay download serves ONLY verified D1-accepted bytes and refuses unverified parts
    const bytesARes = await handleDurableSessionRoute(
      harness.env,
      new URL("https://glim.example.test/research/durable-runs/rollback-drill-01/parts/A/bytes"),
      "GET",
      "",
      { operatorId: "operator-rb" },
      harness.clock.now,
    );
    expect(bytesARes?.status).toBe(200);
    expect(bytesARes?.headers.get("X-Output-Sha256")).toBe(EXPECTED_SHARD_A_SHA256);
    const downloadedA = new Uint8Array(await bytesARes!.arrayBuffer());
    expect(downloadedA.byteLength).toBe(9904);
    expect(await sha256HexBytes(downloadedA)).toBe(EXPECTED_SHARD_A_SHA256);

    const bytesBRes = await harness.callRoute(
      "/research/durable-runs/rollback-drill-01/parts/B/bytes",
      "GET",
      undefined,
      { operatorId: "operator-rb" },
    );
    expect(bytesBRes.status).toBe(409);
    expect(bytesBRes.json.reason_code).toBe("part_not_verified");

    const exportRb = await harness.callRoute(
      "/research/durable-runs/rollback-drill-01/export",
      "GET",
      undefined,
      { operatorId: "operator-rb" },
    );
    expect(exportRb.status).toBe(200);
    expect(exportRb.json.format).toBe("dev.lupine.durable-run/v1");
    expect(exportRb.json.category).toBe("pipeline_check");
    expect(exportRb.json.outside_mlip_release_gate).toBe(true);
    const exportedParts = exportRb.json.parts as Array<Record<string, unknown>>;
    expect(exportedParts[0].verified).toBe(true);
    expect(typeof exportedParts[0].verified_bytes_base64).toBe("string");
    expect(exportedParts[1].verified).toBe(false);
    expect(exportedParts[1].verified_bytes_base64).toBeNull();
    expect(JSON.stringify(exportRb.json)).not.toContain("operator-rb");

    expect(harness.fetchSpy).not.toHaveBeenCalled();
    expect(harness.queue.sent).toEqual([]);
  });

  it("executes and exports bounded-simulation-batch@v1 (<dddd radial Velocity-Verlet) and rejects non-finite trajectories", async () => {
    const simCsv = [
      "config_id,mass_ev_fs2_per_ang2,r0_angstrom,v0_angstrom_per_fs,dt_fs,steps,epsilon_ev,sigma_angstrom",
      "ar-dimer-1,103.64269,3.82,0.0005,0.5,200,0.0103,3.405",
      "ar-dimer-2,103.64269,3.75,-0.0003,0.5,200,0.0103,3.405",
      "kr-dimer-1,217.12,4.05,0.0002,0.5,250,0.0140,3.633",
      "xe-dimer-1,340.10,4.42,-0.0001,0.5,250,0.0198,3.975",
    ].join("\n") + "\n";
    const simInputBytes = new TextEncoder().encode(simCsv);
    const simInputSha = await sha256HexBytes(simInputBytes);

    function runRadialShard(startRow: number, endRow: number): Uint8Array {
      const lines = simCsv.trim().split("\n").slice(1).slice(startRow, endRow);
      const buf = new ArrayBuffer(lines.length * 32);
      const dv = new DataView(buf);
      for (let i = 0; i < lines.length; i += 1) {
        const [, mS, rS, vS, dtS, stS, epsS, sigS] = lines[i].split(",");
        const mass = Number(mS);
        let r = Number(rS);
        let v = Number(vS);
        const dt = Number(dtS);
        const steps = Number(stS);
        const eps = Number(epsS);
        const sig = Number(sigS);

        const ljPotentialAndAccel = (rad: number): [number, number] => {
          const u = sig / rad;
          const u2 = u * u;
          const u6 = u2 * u2 * u2;
          const u12 = u6 * u6;
          const pot = 4.0 * eps * (u12 - u6);
          const force = ((24.0 * eps) / rad) * (2.0 * u12 - u6);
          return [pot, force / mass];
        };

        let [pot0, acc] = ljPotentialAndAccel(r);
        const e0 = pot0 + 0.5 * mass * (v * v);
        for (let step = 0; step < steps; step += 1) {
          const vHalf = v + 0.5 * dt * acc;
          r = r + dt * vHalf;
          const [, nextAcc] = ljPotentialAndAccel(r);
          v = vHalf + 0.5 * dt * nextAcc;
          acc = nextAcc;
        }
        const [potF] = ljPotentialAndAccel(r);
        const eF = potF + 0.5 * mass * (v * v);
        const off = i * 32;
        dv.setFloat64(off, r, true);
        dv.setFloat64(off + 8, v, true);
        dv.setFloat64(off + 16, e0, true);
        dv.setFloat64(off + 24, eF - e0, true);
      }
      return new Uint8Array(buf);
    }

    const harness = buildDurableTestHarness({ SESSION_PULL_ENABLED: "true" });
    const createRes = await harness.callRoute(
      "/research/durable-runs",
      "POST",
      {
        run_id: "sim-batch-01",
        max_concurrent_claims: 2,
        spec: {
          task_id: "bounded-simulation-batch@v1",
          entrypoint: "lupine.batches.radial_pair_dynamics_v1",
          fixture_id: "noble-gas-radial-v1",
          source_commit: PINNED_HALIDES_COMMIT,
          input_sha256: simInputSha,
          transformation: "velocity_verlet_lj12_6_radial_f64",
          packing: "little endian <dddd (final_r_angstrom, final_v_angstrom_per_fs, initial_energy_ev, energy_drift_ev), no header, CSV order",
          units: "angstrom_fs_eV",
          code_version: "runner-rev-sim-v1",
          dependency_lock_sha256: "0000000000000000000000000000000000000000000000000000000000000002",
          precision: "ieee754-binary64-rn",
          split: "two-parts-2x2",
          seed: 0,
          parts: [
            { part_id: "A", part_index: 0, start_row: 0, end_row: 2 },
            { part_id: "B", part_index: 1, start_row: 2, end_row: 4 },
          ],
        },
        input_base64: bytesToBase64(simInputBytes),
      },
      { operatorId: "operator-sim" },
    );
    expect(createRes.status).toBe(201);

    const grantRes = await harness.callRoute(
      "/research/durable-runs/sim-batch-01/grants",
      "POST",
      {
        session_id: "sim-worker-1",
        runner_revision: "runner-rev-sim-v1",
        environment_digest: "sha256:rust-worker",
        device: { runtime: "rust-native-no-python", cuda_used: false },
        ttl_seconds: 900,
      },
      { operatorId: "operator-sim" },
    );
    const token = String(grantRes.json.session_token);

    const claimA = await harness.callRoute(
      "/research/durable-runs/sim-batch-01/parts/A/claim",
      "POST",
      { lease_seconds: 300 },
      { authorization: `Bearer ${token}` },
    );
    expect(claimA.status).toBe(200);
    expect(claimA.json.task_id).toBe("bounded-simulation-batch@v1");
    expect(claimA.json.category).toBe("scientific_batch");
    const attemptA = (claimA.json.attempt as { attempt_id: string }).attempt_id;

    // Non-finite float64 payload is rejected fail-closed
    const badBytes = new Uint8Array(64);
    new DataView(badBytes.buffer).setFloat64(0, Number.NaN, true);
    const badSha = await sha256HexBytes(badBytes);
    const badSubmit = await harness.callRoute(
      "/research/durable-runs/sim-batch-01/parts/A/submit",
      "POST",
      { attempt_id: attemptA, output_sha256: badSha, bytes_base64: bytesToBase64(badBytes) },
      { authorization: `Bearer ${token}` },
    );
    expect(badSubmit.status).toBe(422);
    expect(badSubmit.json.reason_code).toBe("invalid_simulation_payload");

    const partABytes = runRadialShard(0, 2);
    const partASha = await sha256HexBytes(partABytes);
    const okA = await harness.callRoute(
      "/research/durable-runs/sim-batch-01/parts/A/submit",
      "POST",
      { attempt_id: attemptA, output_sha256: partASha, bytes_base64: bytesToBase64(partABytes) },
      { authorization: `Bearer ${token}` },
    );
    expect(okA.status).toBe(200);

    const claimB = await harness.callRoute(
      "/research/durable-runs/sim-batch-01/parts/B/claim",
      "POST",
      { lease_seconds: 300 },
      { authorization: `Bearer ${token}` },
    );
    const attemptB = (claimB.json.attempt as { attempt_id: string }).attempt_id;
    const partBBytes = runRadialShard(2, 4);
    const partBSha = await sha256HexBytes(partBBytes);
    const okB = await harness.callRoute(
      "/research/durable-runs/sim-batch-01/parts/B/submit",
      "POST",
      { attempt_id: attemptB, output_sha256: partBSha, bytes_base64: bytesToBase64(partBBytes) },
      { authorization: `Bearer ${token}` },
    );
    expect(okB.status).toBe(200);
    expect(okB.json.run_status).toBe("completed");

    const exported = await harness.callRoute(
      "/research/durable-runs/sim-batch-01/export",
      "GET",
      undefined,
      { operatorId: "operator-sim" },
    );
    expect(exported.status).toBe(200);
    expect(exported.json.category).toBe("scientific_batch");
    expect(exported.json.outside_mlip_release_gate).toBe(false);
    const expRun = exported.json.run as Record<string, unknown>;
    expect(expRun.can_claim_success).toBe(true);
    expect(expRun.combined_byte_length).toBe(128);
    expect(typeof expRun.verified_input_base64).toBe("string");
    expect(await sha256HexBytes(base64ToBytes(String(expRun.verified_input_base64)))).toBe(simInputSha);
  });

  it("enforces on-site coordinate privacy for partner-summary-evaluation@v1 and rejects leaked coordinates or forged commitments", async () => {
    const harness = buildDurableTestHarness({ SESSION_PULL_ENABLED: "true" });

    const coordHashes = [
      await sha256HexText("Fe 0.0000 0.0000 0.0000\nO 1.9800 0.0000 0.0000\n"),
      await sha256HexText("Fe 0.0000 0.0000 0.0000\nO 2.0400 0.0000 0.0000\n"),
      await sha256HexText("Ni 0.0000 0.0000 0.0000\nO 2.0850 0.0000 0.0000\n"),
      await sha256HexText("Co 0.0000 0.0000 0.0000\nO 2.0100 0.0000 0.0000\n"),
    ];

    // 1. Attempting to register a manifest that accidentally contains raw coordinates is rejected fail-closed!
    const leakedManifestBytes = new TextEncoder().encode(
      JSON.stringify({
        schema: "dev.lupine.partner-eval-manifest/v1",
        study_id: "partner-leak-attempt",
        policy_id: "selective_v1",
        act_threshold: 0.4,
        abstain_threshold: 0.7,
        positions: [[0, 0, 0], [1.98, 0, 0]],
        records: [
          { record_id: "r1", domain: "electronic_state", parent_family_id: "f1", raw_coordinates_sha256: coordHashes[0] },
        ],
      }),
    );
    const leakedManifestSha = await sha256HexBytes(leakedManifestBytes);
    const regLeak = await harness.callRoute(
      "/research/durable-runs",
      "POST",
      {
        run_id: "partner-leak-manifest",
        spec: {
          task_id: "partner-summary-evaluation@v1",
          entrypoint: "lupine.partner.on_site_summary_v1",
          fixture_id: "partner-oxide-v1",
          source_commit: PINNED_HALIDES_COMMIT,
          input_sha256: leakedManifestSha,
          transformation: "on_site_selective_policy_summary_v1",
          packing: "utf8 json dev.lupine.partner-part-summary/v1 (approved aggregate metrics only; raw coordinates prohibited)",
          units: "loss_and_counts",
          code_version: "runner-rev-partner-v1",
          dependency_lock_sha256: "0000000000000000000000000000000000000000000000000000000000000003",
          precision: "ieee754-binary64",
          split: "single-part",
          seed: 0,
          parts: [{ part_id: "A", part_index: 0, start_row: 0, end_row: 1 }],
        },
        input_base64: bytesToBase64(leakedManifestBytes),
      },
      { operatorId: "partner-lab-1" },
    );
    expect(regLeak.status).toBe(422);
    expect(regLeak.json.reason_code).toBe("raw_coordinates_prohibited_in_summary");

    // 2. Register clean hash-only manifest
    const cleanManifest = {
      schema: "dev.lupine.partner-eval-manifest/v1",
      study_id: "partner-oxide-pilot-01",
      policy_id: "calibrated_selective_v1",
      act_threshold: 0.45,
      abstain_threshold: 0.70,
      records: [
        { record_id: "cfg-1", domain: "electronic_state", parent_family_id: "fam-1", raw_coordinates_sha256: coordHashes[0] },
        { record_id: "cfg-2", domain: "electronic_state", parent_family_id: "fam-1", raw_coordinates_sha256: coordHashes[1] },
        { record_id: "cfg-3", domain: "magnetic_order", parent_family_id: "fam-2", raw_coordinates_sha256: coordHashes[2] },
        { record_id: "cfg-4", domain: "magnetic_order", parent_family_id: "fam-3", raw_coordinates_sha256: coordHashes[3] },
      ],
    };
    const manifestBytes = new TextEncoder().encode(JSON.stringify(cleanManifest));
    const manifestSha = await sha256HexBytes(manifestBytes);

    const regClean = await harness.callRoute(
      "/research/durable-runs",
      "POST",
      {
        run_id: "partner-pilot-01",
        max_concurrent_claims: 2,
        spec: {
          task_id: "partner-summary-evaluation@v1",
          entrypoint: "lupine.partner.on_site_summary_v1",
          fixture_id: "partner-oxide-v1",
          source_commit: PINNED_HALIDES_COMMIT,
          input_sha256: manifestSha,
          transformation: "on_site_selective_policy_summary_v1",
          packing: "utf8 json dev.lupine.partner-part-summary/v1 (approved aggregate metrics only; raw coordinates prohibited)",
          units: "loss_and_counts",
          code_version: "runner-rev-partner-v1",
          dependency_lock_sha256: "0000000000000000000000000000000000000000000000000000000000000003",
          precision: "ieee754-binary64",
          split: "two-parts-2x2",
          seed: 0,
          parts: [
            { part_id: "A", part_index: 0, start_row: 0, end_row: 2 },
            { part_id: "B", part_index: 1, start_row: 2, end_row: 4 },
          ],
        },
        input_base64: bytesToBase64(manifestBytes),
      },
      { operatorId: "partner-lab-1" },
    );
    expect(regClean.status).toBe(201);

    const grantRes = await harness.callRoute(
      "/research/durable-runs/partner-pilot-01/grants",
      "POST",
      {
        session_id: "onsite-appliance-1",
        runner_revision: "runner-rev-partner-v1",
        environment_digest: "sha256:partner-onsite",
        device: { runtime: "rust-native-no-python", cuda_used: false },
        ttl_seconds: 900,
      },
      { operatorId: "partner-lab-1" },
    );
    const token = String(grantRes.json.session_token);

    const claimA = await harness.callRoute(
      "/research/durable-runs/partner-pilot-01/parts/A/claim",
      "POST",
      { lease_seconds: 300 },
      { authorization: `Bearer ${token}` },
    );
    const attemptA = (claimA.json.attempt as { attempt_id: string }).attempt_id;
    const commitmentA = await sha256HexText(`${coordHashes[0]}\n${coordHashes[1]}`);

    // 3. Attempting to upload a summary containing raw coordinates (either forbidden key or XYZ string) is rejected!
    const leakedSummaryBytes = new TextEncoder().encode(
      JSON.stringify({
        schema: "dev.lupine.partner-part-summary/v1",
        part_id: "A",
        start_row: 0,
        end_row: 2,
        evaluated_records: 2,
        raw_coordinates_retained_on_site: true,
        verified_coordinates_commitment_sha256: commitmentA,
        note: "Fe 0.0000 0.0000 0.0000",
        counts: { keep_baseline: 1, intervene: 1, abstain: 0, harmful_interventions: 0, ambiguous_resolved_or_abstained: 1 },
        metrics: { baseline_total_loss: 1.0, policy_total_loss: 0.2, mean_baseline_loss: 0.5, mean_policy_loss: 0.1 },
      }),
    );
    const leakedSummarySha = await sha256HexBytes(leakedSummaryBytes);
    const leakSubmit = await harness.callRoute(
      "/research/durable-runs/partner-pilot-01/parts/A/submit",
      "POST",
      { attempt_id: attemptA, output_sha256: leakedSummarySha, bytes_base64: bytesToBase64(leakedSummaryBytes) },
      { authorization: `Bearer ${token}` },
    );
    expect(leakSubmit.status).toBe(422);
    expect(leakSubmit.json.reason_code).toBe("raw_coordinates_prohibited_in_summary");

    // 4. Forged coordinate commitment hash is rejected!
    const forgedCommitmentBytes = new TextEncoder().encode(
      JSON.stringify({
        schema: "dev.lupine.partner-part-summary/v1",
        part_id: "A",
        start_row: 0,
        end_row: 2,
        evaluated_records: 2,
        raw_coordinates_retained_on_site: true,
        verified_coordinates_commitment_sha256: "f".repeat(64),
        counts: { keep_baseline: 1, intervene: 1, abstain: 0, harmful_interventions: 0, ambiguous_resolved_or_abstained: 1 },
        metrics: { baseline_total_loss: 1.0, policy_total_loss: 0.2, mean_baseline_loss: 0.5, mean_policy_loss: 0.1 },
      }),
    );
    const forgedSha = await sha256HexBytes(forgedCommitmentBytes);
    const forgedSubmit = await harness.callRoute(
      "/research/durable-runs/partner-pilot-01/parts/A/submit",
      "POST",
      { attempt_id: attemptA, output_sha256: forgedSha, bytes_base64: bytesToBase64(forgedCommitmentBytes) },
      { authorization: `Bearer ${token}` },
    );
    expect(forgedSubmit.status).toBe(422);
    expect(forgedSubmit.json.reason_code).toBe("coordinate_commitment_mismatch");

    // 5. Approved aggregate summary (raw coordinates retained on-site) succeeds for Part A & Part B
    const validSummaryA = new TextEncoder().encode(
      JSON.stringify({
        schema: "dev.lupine.partner-part-summary/v1",
        part_id: "A",
        start_row: 0,
        end_row: 2,
        evaluated_records: 2,
        raw_coordinates_retained_on_site: true,
        verified_coordinates_commitment_sha256: commitmentA,
        counts: { keep_baseline: 1, intervene: 1, abstain: 0, harmful_interventions: 0, ambiguous_resolved_or_abstained: 1 },
        metrics: { baseline_total_loss: 1.2, policy_total_loss: 0.3, mean_baseline_loss: 0.6, mean_policy_loss: 0.15 },
      }) + "\n",
    );
    const validShaA = await sha256HexBytes(validSummaryA);
    const submitA = await harness.callRoute(
      "/research/durable-runs/partner-pilot-01/parts/A/submit",
      "POST",
      { attempt_id: attemptA, output_sha256: validShaA, bytes_base64: bytesToBase64(validSummaryA) },
      { authorization: `Bearer ${token}` },
    );
    expect(submitA.status).toBe(200);

    const claimB = await harness.callRoute(
      "/research/durable-runs/partner-pilot-01/parts/B/claim",
      "POST",
      { lease_seconds: 300 },
      { authorization: `Bearer ${token}` },
    );
    const attemptB = (claimB.json.attempt as { attempt_id: string }).attempt_id;
    const commitmentB = await sha256HexText(`${coordHashes[2]}\n${coordHashes[3]}`);
    const validSummaryB = new TextEncoder().encode(
      JSON.stringify({
        schema: "dev.lupine.partner-part-summary/v1",
        part_id: "B",
        start_row: 2,
        end_row: 4,
        evaluated_records: 2,
        raw_coordinates_retained_on_site: true,
        verified_coordinates_commitment_sha256: commitmentB,
        counts: { keep_baseline: 0, intervene: 1, abstain: 1, harmful_interventions: 0, ambiguous_resolved_or_abstained: 2 },
        metrics: { baseline_total_loss: 1.8, policy_total_loss: 0.4, mean_baseline_loss: 0.9, mean_policy_loss: 0.2 },
      }) + "\n",
    );
    const validShaB = await sha256HexBytes(validSummaryB);
    const submitB = await harness.callRoute(
      "/research/durable-runs/partner-pilot-01/parts/B/submit",
      "POST",
      { attempt_id: attemptB, output_sha256: validShaB, bytes_base64: bytesToBase64(validSummaryB) },
      { authorization: `Bearer ${token}` },
    );
    expect(submitB.status).toBe(200);
    expect(submitB.json.run_status).toBe("completed");

    const runId = "partner-pilot-01";
    const inspected = await harness.callRoute(
      "/research/durable-runs/partner-pilot-01", "GET", undefined, { operatorId: "partner-lab-1" },
    );
    expect(inspected.status).toBe(200);
    const { input_r2_key: inputKey, spec_json } = inspected.json.run as { input_r2_key: string; spec_json: string };
    for (const part of inspected.json.parts as object[]) {
      expect(part).not.toHaveProperty("attempt_count");
      expect(part).not.toHaveProperty("input_sha256");
      expect(part).not.toHaveProperty("bytes");
    }

    const get = vi.mocked(harness.r2.bucket.get);
    get.mockClear();
    harness.d1.resetQueryLog();
    const bundle = await exportDurableExperimentBundle(harness.env, runId);
    expect(bundle.run.verified_input_base64).toBe(bytesToBase64(manifestBytes));
    expect(bundle.parts.map(p => [p.part_id, p.attempt_count, p.start_row])).toEqual([
      ["A", 1, 0], ["B", 1, 2],
    ]);
    expect(harness.d1.readQueries()).toHaveLength(4);
    expect(get).toHaveBeenCalledTimes(3); // manifest and two accepted summaries
    expect(get.mock.calls.filter(([key]) => key === inputKey)).toHaveLength(1);

    const exported = await harness.callRoute(
      "/research/durable-runs/partner-pilot-01/export",
      "GET",
      undefined,
      { operatorId: "partner-lab-1" },
    );
    expect(exported.status).toBe(200);
    expect(exported.json.category).toBe("partner_on_site_summary");
    expect(exported.json.outside_mlip_release_gate).toBe(false);
    expect((exported.json.run as Record<string, unknown>).can_claim_success).toBe(true);
    expect(JSON.stringify(exported.json)).not.toContain("partner-lab-1");
    expect(exported.json).toEqual(bundle);

    // Corrupt input must be rechecked on each request and never embedded.
    await harness.r2.bucket.put(inputKey, "corrupt");
    const bad = await exportDurableExperimentBundle(harness.env, runId);
    expect(bad.run.verified_input_base64).toBeNull();
    expect(bad.run.can_claim_success).toBe(false);
    expect(bad.parts.every(p => !p.verified && p.verified_bytes_base64 === null)).toBe(true);
    harness.r2.objects.delete(inputKey);
    const missing = await exportDurableExperimentBundle(harness.env, runId);
    expect(missing).toEqual(bad);

    // A verified manifest above the 1 MiB limit stays out of the bundle.
    const large = new TextEncoder().encode(JSON.stringify(cleanManifest).padEnd(1_048_577));
    await registerDurableExperimentRun(harness.env, {
      run_id: "large-manifest", owner_id: "partner-lab-1", max_concurrent_claims: 1, input_bytes: large,
      spec: { ...JSON.parse(spec_json), input_sha256: await sha256HexBytes(large) },
    }, harness.clock.now);
    const largeBundle = await exportDurableExperimentBundle(harness.env, "large-manifest");
    expect(largeBundle.run.verified_input_base64).toBeNull();
  });

  it("enforces strict multi-tenant isolation, scoped lptenant_ tokens, grant revocation, and cryptographic bundle restore", async () => {
    const csvBytes = loadHalidesFixtureBytes();
    const tokenAlpha = "lptenant_alpha_secret_token_0123456789abcdef";
    const tokenBeta = "lptenant_beta_secret_token_fedcba9876543210";
    const tenantMapJson = JSON.stringify({
      [`sha256:${await sha256HexText(tokenAlpha)}`]: "lab-alpha",
      [`sha256:${await sha256HexText(tokenBeta)}`]: "lab-beta",
    });

    const harness = buildDurableTestHarness({
      SESSION_PULL_ENABLED: "true",
      DURABLE_TENANT_TOKENS_JSON: tenantMapJson,
      INTERNAL_TASK_TOKEN: "internal-secret-xyz",
    });

    // 1. Scoped lptenant_ token passes checkAccess ONLY on /research/durable-runs* operator routes, never /admin or /run
    const durableGetReq = new Request("https://worker.test/research/durable-runs/tenant-run-1", {
      method: "GET",
      headers: {
        Authorization: `Bearer ${tokenAlpha}`,
        "X-Lupine-Operator-Id": "spoofed-other-lab",
      },
    });
    expect(await checkAccess(durableGetReq, harness.env, [])).toBeNull();
    const resolvedAlpha = await resolveDurableOperatorAuthFromRequest(durableGetReq, harness.env);
    expect(resolvedAlpha.operatorId).toBe("lab-alpha");
    expect(resolvedAlpha.tenantScoped).toBe(true);

    const adminReq = new Request("https://worker.test/admin/users", {
      method: "GET",
      headers: { Authorization: `Bearer ${tokenAlpha}` },
    });
    expect((await checkAccess(adminReq, harness.env, []))?.status).toBe(403);

    const sessionRouteWithTenantToken = new Request("https://worker.test/research/durable-runs/tenant-run-1/parts/A/claim", {
      method: "POST",
      headers: { Authorization: `Bearer ${tokenAlpha}` },
    });
    expect((await checkAccess(sessionRouteWithTenantToken, harness.env, []))?.status).toBe(403);

    // 2. Tenant Alpha cannot spoof owner_id in POST body
    const spoofCreate = await harness.callRoute(
      "/research/durable-runs",
      "POST",
      {
        run_id: "spoof-attempt",
        owner_id: "lab-beta",
        spec: buildHalideAuditSpec(),
        input_base64: bytesToBase64(csvBytes),
      },
      resolvedAlpha,
    );
    expect(spoofCreate.status).toBe(403);
    expect(spoofCreate.json.reason_code).toBe("wrong_owner");

    // 3. Tenant Alpha registers run, completes Part A, claims Part B
    const regAlpha = await harness.callRoute(
      "/research/durable-runs",
      "POST",
      {
        run_id: "alpha-isolated-run",
        max_concurrent_claims: 1,
        spec: buildHalideAuditSpec(),
        input_base64: bytesToBase64(csvBytes),
      },
      resolvedAlpha,
    );
    expect(regAlpha.status).toBe(201);

    const grantAlpha1 = await harness.callRoute(
      "/research/durable-runs/alpha-isolated-run/grants",
      "POST",
      {
        session_id: "alpha-sess-1",
        runner_revision: "runner-rev-03a3c63",
        environment_digest: "sha256:env-a1",
        device: { runtime: "rust-native-no-python" },
        ttl_seconds: 900,
      },
      resolvedAlpha,
    );
    const sessToken1 = String(grantAlpha1.json.session_token);

    const claimA = await harness.callRoute(
      "/research/durable-runs/alpha-isolated-run/parts/A/claim",
      "POST",
      { lease_seconds: 300 },
      { authorization: `Bearer ${sessToken1}` },
    );
    const attA = (claimA.json.attempt as { attempt_id: string }).attempt_id;
    const bytesA = computeHalideShardBytes(csvBytes, 0, 619);
    const shaA = await sha256HexBytes(bytesA);
    const subA = await harness.callRoute(
      "/research/durable-runs/alpha-isolated-run/parts/A/submit",
      "POST",
      { attempt_id: attA, output_sha256: shaA, bytes_base64: bytesToBase64(bytesA) },
      { authorization: `Bearer ${sessToken1}` },
    );
    expect(subA.status).toBe(200);

    const claimB1 = await harness.callRoute(
      "/research/durable-runs/alpha-isolated-run/parts/B/claim",
      "POST",
      { lease_seconds: 300 },
      { authorization: `Bearer ${sessToken1}` },
    );
    const attB1 = (claimB1.json.attempt as { attempt_id: string }).attempt_id;

    // 4. Tenant Beta attempts every read/export/mutation route against Alpha's run -> ALL rejected with 403 wrong_owner!
    const betaReq = new Request("https://worker.test/research/durable-runs/alpha-isolated-run", {
      method: "GET",
      headers: { Authorization: `Bearer ${tokenBeta}` },
    });
    const resolvedBeta = await resolveDurableOperatorAuthFromRequest(betaReq, harness.env);
    expect(resolvedBeta.operatorId).toBe("lab-beta");

    for (const [path, method, payload] of [
      ["/research/durable-runs/alpha-isolated-run", "GET", undefined],
      ["/research/durable-runs/alpha-isolated-run/export", "GET", undefined],
      ["/research/durable-runs/alpha-isolated-run/parts/A/bytes", "GET", undefined],
      ["/research/durable-runs/alpha-isolated-run/reconcile", "POST", {}],
      [
        "/research/durable-runs/alpha-isolated-run/grants",
        "POST",
        { session_id: "b", runner_revision: "runner-rev-03a3c63", environment_digest: "e", device: {} },
      ],
      ["/research/durable-runs/alpha-isolated-run/revoke-grants", "POST", { reason: "hostile revoke" }],
      ["/research/durable-runs/alpha-isolated-run/parts/B/authorize-replacement", "POST", {}],
      ["/research/durable-runs/alpha-isolated-run/cancel", "POST", {}],
      ["/research/durable-runs/alpha-isolated-run/rollback", "POST", {}],
    ] as const) {
      const res = await harness.callRoute(path, method, payload, resolvedBeta);
      expect(res.status).toBe(403);
      expect(res.json.reason_code).toBe("wrong_owner");
    }

    // 5. Explicit grant revocation by Tenant Alpha closes in-flight Part B into on_hold, preserves Part A, and refuses revoked token with 403 revoked_grant
    const revokeRes = await harness.callRoute(
      "/research/durable-runs/alpha-isolated-run/revoke-grants",
      "POST",
      { session_id: "alpha-sess-1", reason: "workstation compromised; rotate session grant" },
      resolvedAlpha,
    );
    expect(revokeRes.status).toBe(200);
    expect(revokeRes.json).toMatchObject({
      run_id: "alpha-isolated-run",
      closed_attempts: [attB1],
      held_parts: ["B"],
      run_status: "on_hold",
    });

    const hbRevoked = await harness.callRoute(
      "/research/durable-runs/alpha-isolated-run/parts/B/heartbeat",
      "POST",
      { attempt_id: attB1, lease_seconds: 300 },
      { authorization: `Bearer ${sessToken1}` },
    );
    expect(hbRevoked.status).toBe(403);
    expect(hbRevoked.json.reason_code).toBe("revoked_grant");

    const bytesB = computeHalideShardBytes(csvBytes, 619, 1238);
    const shaB = await sha256HexBytes(bytesB);
    const stageRevoked = await harness.callRoute(
      "/research/durable-runs/alpha-isolated-run/parts/B/stage",
      "POST",
      { attempt_id: attB1, output_sha256: shaB, bytes_base64: bytesToBase64(bytesB) },
      { authorization: `Bearer ${sessToken1}` },
    );
    expect(stageRevoked.status).toBe(403);
    expect(stageRevoked.json.reason_code).toBe("revoked_grant");

    // Authorize replacement + issue fresh grant -> complete Part B!
    const authRep = await harness.callRoute(
      "/research/durable-runs/alpha-isolated-run/parts/B/authorize-replacement",
      "POST",
      { reason: "resume on clean session 2 after revocation" },
      resolvedAlpha,
    );
    expect(authRep.status).toBe(200);

    const grantAlpha2 = await harness.callRoute(
      "/research/durable-runs/alpha-isolated-run/grants",
      "POST",
      {
        session_id: "alpha-sess-2",
        runner_revision: "runner-rev-03a3c63",
        environment_digest: "sha256:env-a2",
        device: { runtime: "rust-native-no-python" },
        ttl_seconds: 900,
      },
      resolvedAlpha,
    );
    const sessToken2 = String(grantAlpha2.json.session_token);
    const claimB2 = await harness.callRoute(
      "/research/durable-runs/alpha-isolated-run/parts/B/claim",
      "POST",
      { lease_seconds: 300 },
      { authorization: `Bearer ${sessToken2}` },
    );
    const attB2 = (claimB2.json.attempt as { attempt_id: string }).attempt_id;
    const subB2 = await harness.callRoute(
      "/research/durable-runs/alpha-isolated-run/parts/B/submit",
      "POST",
      { attempt_id: attB2, output_sha256: shaB, bytes_base64: bytesToBase64(bytesB) },
      { authorization: `Bearer ${sessToken2}` },
    );
    expect(subB2.status).toBe(200);
    expect(subB2.json.run_status).toBe("completed");

    // 6. Export bundle and exercise cryptographic bundle restore (collision refusal, tamper refusal, side-by-side DR restore, and fresh empty-DB restore!)
    const expAlpha = await harness.callRoute(
      "/research/durable-runs/alpha-isolated-run/export",
      "GET",
      undefined,
      resolvedAlpha,
    );
    expect(expAlpha.status).toBe(200);

    // Overwriting existing run_id is refused with 409 run_already_exists
    const collisionRestore = await harness.callRoute(
      "/research/durable-runs/restore",
      "POST",
      { bundle: expAlpha.json },
      resolvedAlpha,
    );
    expect(collisionRestore.status).toBe(409);
    expect(collisionRestore.json.reason_code).toBe("run_already_exists");

    // Tampered part digest is refused with 422 corrupted_blob
    const tamperedBundle = JSON.parse(JSON.stringify(expAlpha.json)) as Record<string, unknown>;
    ((tamperedBundle.parts as Array<Record<string, unknown>>)[0]).output_sha256 = "0".repeat(64);
    const tamperedRestore = await harness.callRoute(
      "/research/durable-runs/restore",
      "POST",
      { bundle: tamperedBundle, target_run_id: "alpha-restored-bad" },
      resolvedAlpha,
    );
    expect(tamperedRestore.status).toBe(422);
    expect(tamperedRestore.json.reason_code).toBe("corrupted_blob");

    // Non-destructive side-by-side DR restore in the same ledger succeeds and binds ownership to Alpha (Beta still denied!)
    const drRestore = await harness.callRoute(
      "/research/durable-runs/restore",
      "POST",
      {
        bundle: expAlpha.json,
        target_run_id: "alpha-dr-copy-01",
        reason: "staging DR rehearsal",
      },
      resolvedAlpha,
    );
    expect(drRestore.status).toBe(201);
    expect(drRestore.json).toMatchObject({
      run_id: "alpha-dr-copy-01",
      source_run_id: "alpha-isolated-run",
      owner_id: "lab-alpha",
      status: "completed",
      can_claim_success: true,
      restored_verified_parts: ["A", "B"],
      combined_sha256: EXPECTED_COMBINED_SHA256,
    });

    const betaOnRestored = await harness.callRoute(
      "/research/durable-runs/alpha-dr-copy-01",
      "GET",
      undefined,
      resolvedBeta,
    );
    expect(betaOnRestored.status).toBe(403);

    // Fresh empty-DB disaster recovery restore preserves exact original run_id and bytes!
    const freshHarness = buildDurableTestHarness({
      SESSION_PULL_ENABLED: "true",
      DURABLE_TENANT_TOKENS_JSON: tenantMapJson,
    });
    const freshRestore = await freshHarness.callRoute(
      "/research/durable-runs/restore",
      "POST",
      { bundle: expAlpha.json, reason: "cold empty-ledger recovery" },
      resolvedAlpha,
    );
    expect(freshRestore.status).toBe(201);
    expect(freshRestore.json.run_id).toBe("alpha-isolated-run");
    expect(freshRestore.json.combined_sha256).toBe(EXPECTED_COMBINED_SHA256);
  });

  it("verifies mlip-refusal-audit@v1 bit-for-bit and rejects OOD barrier leakage on refused cells", async () => {
    const harness = buildDurableTestHarness({ SESSION_PULL_ENABLED: "true" });
    const mlipCsv = [
      "structure_id,family,n_atoms,bulk_per_atom_ev,min_local_ev,saddle_local_ev,d0,d1,d2,d3,w00,w01,w02,w03,w11,w12,w13,w22,w23,w33,tau_shifted",
      "argy-100k,argyrodite-sulfide,100000,-5.5,0.0,0.038,0.8,0.0,0.0,2.0e-9,1.0,0.0,0.0,0.0,100.0,0.0,0.0,10000.0,0.0,400000000.0,4.501",
      "ood-shock,ood-cascade-shock,64000,-6.25,0.0,1.850,1.0,0.0,0.0,2.5e-8,1.0,0.0,0.0,0.0,100.0,0.0,0.0,10000.0,0.0,400000000.0,4.501",
    ].join("\n") + "\n";
    const inputBytes = new TextEncoder().encode(mlipCsv);
    const inputSha = await sha256HexBytes(inputBytes);

    const reg = await harness.callRoute("/research/durable-runs", "POST", {
      run_id: "mlip-refusal-run-01",
      owner_id: "lab-alpha",
      max_concurrent_claims: 1,
      input_utf8: mlipCsv,
      spec: {
        task_id: "mlip-refusal-audit@v1",
        entrypoint: "lupine.mlip.refusal_audit_v1",
        fixture_id: "mlip-supercell-refusal-v1",
        source_commit: "f6414e7",
        input_sha256: inputSha,
        transformation: "fp64_supercell_barrier_and_prewhitened_mahalanobis_refusal_v1",
        packing:
          "little endian <dddd (certified_barrier_mev, mahalanobis_distance, fp32_readout_error_mev, refused_flag), no header, CSV order",
        units: "meV_and_whitened_sigma",
        code_version: "rev-mlip-1",
        dependency_lock_sha256: "a".repeat(64),
        precision: "ieee754-binary64-rn",
        split: "1-part",
        seed: 42,
        parts: [{ part_id: "A", part_index: 0, start_row: 0, end_row: 2 }],
      },
    });
    expect(reg.status).toBe(201);

    const grant = await harness.callRoute("/research/durable-runs/mlip-refusal-run-01/grants", "POST", {
      owner_id: "lab-alpha",
      session_id: "sess-mlip-1",
      runner_revision: "rev-mlip-1",
      environment_digest: "b".repeat(64),
      device: { cuda_used: true, gpu_name: "NVIDIA GPU", compute_capability: "6.1", ptx_sha256: "c".repeat(64) },
    });
    expect(grant.status).toBe(201);
    const sessionAuth = { authorization: `Bearer ${String(grant.json.session_token)}` };

    const claim = await harness.callRoute(
      "/research/durable-runs/mlip-refusal-run-01/parts/A/claim",
      "POST",
      { lease_seconds: 300, runner_revision: "rev-mlip-1" },
      sessionAuth,
    );
    expect(claim.status).toBe(200);
    const attemptId = String((claim.json.attempt as Record<string, unknown>).attempt_id);

    // Build exact 64-byte <dddd payload for the 2 rows
    const exactBuf = new ArrayBuffer(64);
    const dv = new DataView(exactBuf);
    // Row 0: eMinTot = -550000, eSaddleTot = -549999.962
    const eMin0 = 100000 * -5.5 + 0.0;
    const eSad0 = 100000 * -5.5 + 0.038;
    const bar64_0 = (eSad0 - eMin0) * 1000.0 + 0.0;
    const bar32_0 = Math.fround(Math.fround(eSad0) - Math.fround(eMin0)) * 1000.0;
    const err32_0 = Math.abs(bar32_0 - bar64_0);
    const d_0 = Math.sqrt(0.8 * 0.8 + (400000000.0 * 2.0e-9) ** 2);
    dv.setFloat64(0, bar64_0, true);
    dv.setFloat64(8, d_0, true);
    dv.setFloat64(16, err32_0, true);
    dv.setFloat64(24, 0.0, true);

    // Row 1: OOD refused -> certified_barrier_mev MUST be +0.0
    const eMin1 = 64000 * -6.25 + 0.0;
    const eSad1 = 64000 * -6.25 + 1.85;
    const bar64_1 = (eSad1 - eMin1) * 1000.0 + 0.0;
    const bar32_1 = Math.fround(Math.fround(eSad1) - Math.fround(eMin1)) * 1000.0;
    const err32_1 = Math.abs(bar32_1 - bar64_1);
    const d_1 = Math.sqrt(1.0 * 1.0 + (400000000.0 * 2.5e-8) ** 2);

    // First try leaking a non-zero barrier (1850 meV) on the refused OOD row -> must fail with 422 refused_barrier_leakage!
    const leakedBytes = new Uint8Array(exactBuf.slice(0));
    const leakedDv = new DataView(leakedBytes.buffer);
    leakedDv.setFloat64(32, 1850.0, true);
    leakedDv.setFloat64(40, d_1, true);
    leakedDv.setFloat64(48, err32_1, true);
    leakedDv.setFloat64(56, 1.0, true);
    const leakedSha = await sha256HexBytes(leakedBytes);
    const badSubmit = await harness.callRoute(
      "/research/durable-runs/mlip-refusal-run-01/parts/A/submit",
      "POST",
      {
        attempt_id: attemptId,
        output_sha256: leakedSha,
        bytes_base64: bytesToBase64(leakedBytes),
        runner_revision: "rev-mlip-1",
      },
      sessionAuth,
    );
    expect(badSubmit.status).toBe(422);
    expect(badSubmit.json.reason_code).toBe("refused_barrier_leakage");

    // Now submit exact zero-leakage bytes -> accepted and run completed!
    dv.setFloat64(32, 0.0, true);
    dv.setFloat64(40, d_1, true);
    dv.setFloat64(48, err32_1, true);
    dv.setFloat64(56, 1.0, true);
    const goodBytes = new Uint8Array(exactBuf);
    const goodSha = await sha256HexBytes(goodBytes);
    const goodSubmit = await harness.callRoute(
      "/research/durable-runs/mlip-refusal-run-01/parts/A/submit",
      "POST",
      {
        attempt_id: attemptId,
        output_sha256: goodSha,
        bytes_base64: bytesToBase64(goodBytes),
        runner_revision: "rev-mlip-1",
      },
      sessionAuth,
    );
    expect(goodSubmit.status).toBe(200);
    expect(goodSubmit.json.run_status).toBe("completed");
  });

  it("auto-schedules DurableRunReconcilerWorkflow on claim, follows heartbeat renewals, and reconciles expired leases to on_hold", async () => {
    const createdWorkflows: Array<{ id?: string; params?: DurableRunReconcilerWorkflowParams }> = [];
    const mockReconcilerBinding = {
      create: vi.fn(async (opts?: { id?: string; params?: DurableRunReconcilerWorkflowParams }) => {
        createdWorkflows.push(opts ?? {});
        return { id: opts?.id ?? "wf-1" };
      }),
    } as unknown as Env["DURABLE_RUN_RECONCILER"];

    const harness = buildDurableTestHarness({
      SESSION_PULL_ENABLED: "true",
      DURABLE_RUN_RECONCILER: mockReconcilerBinding,
    });

    const csv = "frame_id,base_ev,frame_ev\n1,-10.0,-9.5\n";
    const inSha = await sha256HexText(csv);
    const reg = await harness.callRoute("/research/durable-runs", "POST", {
      run_id: "auto-reconcile-run-01",
      owner_id: "lab-alpha",
      max_concurrent_claims: 1,
      input_utf8: csv,
      spec: {
        task_id: "halide-rounding-audit@v1",
        entrypoint: "lupine.pipeline_checks.halide_rounding_audit_v1",
        fixture_id: "tiny-halide",
        source_commit: "d0c3bfe",
        input_sha256: inSha,
        transformation: "frame_ev_minus_base_ev_f64_f32early_f32late",
        packing: "little endian <dff in eV per cell, no header, original CSV order",
        units: "eV_per_cell",
        code_version: "rev-wf-1",
        dependency_lock_sha256: "a".repeat(64),
        precision: "ieee754-binary64-and-binary32",
        split: "1-part",
        seed: 1,
        parts: [{ part_id: "A", part_index: 0, start_row: 0, end_row: 1 }],
      },
    });
    expect(reg.status).toBe(201);

    const grant = await harness.callRoute("/research/durable-runs/auto-reconcile-run-01/grants", "POST", {
      owner_id: "lab-alpha",
      session_id: "sess-wf-1",
      runner_revision: "rev-wf-1",
      environment_digest: "b".repeat(64),
      device: { cuda_used: false },
    });
    const sessionAuth = { authorization: `Bearer ${String(grant.json.session_token)}` };

    const claim = await harness.callRoute(
      "/research/durable-runs/auto-reconcile-run-01/parts/A/claim",
      "POST",
      { lease_seconds: 1, runner_revision: "rev-wf-1" },
      sessionAuth,
    );
    expect(claim.status).toBe(200);
    expect(createdWorkflows.length).toBe(1);
    expect(createdWorkflows[0].id).toMatch(/^reconcile-[0-9a-f]{32}$/);
    const wfParams = createdWorkflows[0].params!;
    expect(wfParams.run_id).toBe("auto-reconcile-run-01");

    // Advance clock past 1s lease and drive DurableRunReconcilerWorkflow.run directly
    harness.clock.advanceSeconds(5);
    const wfInstance = Object.create(DurableRunReconcilerWorkflow.prototype) as DurableRunReconcilerWorkflow & {
      env: Env;
    };
    Object.defineProperty(wfInstance, "env", { value: harness.env });
    const sleptDeadlines: Date[] = [];
    const fakeStep = {
      sleepUntil: async (_name: string, timestamp: Date | number) => {
        sleptDeadlines.push(timestamp instanceof Date ? timestamp : new Date(timestamp));
      },
      do: async <T>(_name: string, _cfg: unknown, fn: () => Promise<T>): Promise<T> => fn(),
    };
    // Update the DB lease_expires_at into the past relative to real Date.now() so Workflow step sees it expired
    await harness.env.LEDGER.prepare(
      `UPDATE durable_experiment_parts SET lease_expires_at = '2020-01-01T00:00:00.000Z' WHERE run_id = 'auto-reconcile-run-01'`,
    ).run();
    await harness.env.LEDGER.prepare(
      `UPDATE durable_experiment_attempts SET lease_expires_at = '2020-01-01T00:00:00.000Z' WHERE run_id = 'auto-reconcile-run-01'`,
    ).run();

    const wfOutcome = (await wfInstance.run(
      { payload: wfParams, timestamp: new Date(), instanceId: createdWorkflows[0].id! },
      fakeStep as unknown as Parameters<DurableRunReconcilerWorkflow["run"]>[1],
    )) as Record<string, unknown>;
    expect(wfOutcome.outcome).toBe("reconciled_to_hold");
    expect(sleptDeadlines.length).toBe(1);

    const statusView = await harness.callRoute(
      "/research/durable-runs/auto-reconcile-run-01",
      "GET",
      undefined,
      { operatorId: "lab-alpha" },
    );
    expect((statusView.json.run as Record<string, unknown>).status).toBe("on_hold");

    // Also verify scheduled cron sweep returns 0 when already reconciled
    const sweep = await reconcileAllExpiredDurableRuns(harness.env, harness.clock.now);
    expect(sweep.reconciled_runs).toBe(0);
  });

  it("streams >25 MiB (30 MiB) multipart R2 trajectory staging, enforces mid-stream grant revocation, and verifies combined SHA-256 without inline Base64 blowup", async () => {
    const harness = buildDurableTestHarness({ SESSION_PULL_ENABLED: "true" });
    // Build a deterministic 30 MiB (31,457,280 bytes) binary trajectory slab (8 + 8 + 8 + 6 MiB chunks)
    const totalLen = 30 * 1024 * 1024;
    const bigSlab = new Uint8Array(totalLen);
    for (let i = 0; i < totalLen; i += 4096) {
      bigSlab[i] = (i >> 12) & 0xff;
      bigSlab[i + 1] = 0xa5;
      bigSlab[i + 2] = ((i >> 12) * 31) & 0xff;
    }
    const bigSha = await sha256HexBytes(bigSlab);

    const manifestJson = JSON.stringify({
      schema: "dev.lupine.trajectory-stage-manifest/v1",
      study_id: "large-md-trajectory-test",
      artifacts: [
        {
          artifact_id: "li6ps5cl-100k-traj-slab-A",
          expected_bytes: totalLen,
          expected_sha256: bigSha,
        },
      ],
    });
    const manifestSha = await sha256HexText(manifestJson);

    const reg = await harness.callRoute("/research/durable-runs", "POST", {
      run_id: "traj-30mib-run-01",
      owner_id: "lab-alpha",
      max_concurrent_claims: 1,
      input_utf8: manifestJson,
      spec: {
        task_id: "trajectory-archive-stage@v1",
        entrypoint: "lupine.trajectories.content_addressed_archive_v1",
        fixture_id: "traj-30mib-v1",
        source_commit: "d0c3bfe",
        input_sha256: manifestSha,
        transformation: "streaming_content_addressed_trajectory_archive_v1",
        packing:
          "raw binary content-addressed trajectory/checkpoint slab verified via streaming SHA-256 against manifest expected_sha256 & expected_bytes",
        units: "bytes",
        code_version: "rev-traj-1",
        dependency_lock_sha256: "a".repeat(64),
        precision: "binary-sha256",
        split: "1-part",
        seed: 7,
        parts: [{ part_id: "A", part_index: 0, start_row: 0, end_row: 1 }],
      },
    });
    expect(reg.status).toBe(201);

    // 1. Test mid-stream grant revocation blocking chunk 2 immediately with 403 revoked_grant!
    const grant1 = await harness.callRoute("/research/durable-runs/traj-30mib-run-01/grants", "POST", {
      owner_id: "lab-alpha",
      session_id: "sess-revoked-midstream",
      runner_revision: "rev-traj-1",
      environment_digest: "b".repeat(64),
      device: { cuda_used: false },
    });
    const auth1 = { authorization: `Bearer ${String(grant1.json.session_token)}` };
    const claim1 = await harness.callRoute(
      "/research/durable-runs/traj-30mib-run-01/parts/A/claim",
      "POST",
      { lease_seconds: 300, runner_revision: "rev-traj-1" },
      auth1,
    );
    expect(claim1.status).toBe(200);
    const att1 = String((claim1.json.attempt as Record<string, unknown>).attempt_id);

    const chunkSize = 8 * 1024 * 1024;
    const start1 = await harness.callRoute(
      "/research/durable-runs/traj-30mib-run-01/parts/A/stage/multipart/start",
      "POST",
      {
        attempt_id: att1,
        output_sha256: bigSha,
        total_bytes: totalLen,
        chunk_size_bytes: chunkSize,
        runner_revision: "rev-traj-1",
      },
      auth1,
    );
    expect(start1.status).toBe(200);
    const upId1 = String(start1.json.upload_id);

    // Upload chunk 1 succeeds
    const c1Url = new URL(
      `https://example.test/research/durable-runs/traj-30mib-run-01/parts/A/stage/multipart/chunk?attempt_id=${encodeURIComponent(att1)}&upload_id=${encodeURIComponent(upId1)}&part_number=1&output_sha256=${bigSha}&runner_revision=rev-traj-1`,
    );
    const c1Res = await handleDurableSessionRoute(
      harness.env,
      c1Url,
      "PUT",
      "",
      auth1,
      harness.clock.now,
      bigSlab.subarray(0, chunkSize),
    );
    expect(c1Res!.status).toBe(200);

    // Operator revokes grant mid-upload!
    const rev = await harness.callRoute(
      "/research/durable-runs/traj-30mib-run-01/revoke-grants",
      "POST",
      { owner_id: "lab-alpha", session_id: "sess-revoked-midstream", reason: "compromised host mid-transfer" },
    );
    expect(rev.status).toBe(200);

    // Chunk 2 immediately fails closed with 403 revoked_grant!
    const c2Url = new URL(
      `https://example.test/research/durable-runs/traj-30mib-run-01/parts/A/stage/multipart/chunk?attempt_id=${encodeURIComponent(att1)}&upload_id=${encodeURIComponent(upId1)}&part_number=2&output_sha256=${bigSha}&runner_revision=rev-traj-1`,
    );
    const c2Res = await handleDurableSessionRoute(
      harness.env,
      c2Url,
      "PUT",
      "",
      auth1,
      harness.clock.now,
      bigSlab.subarray(chunkSize, chunkSize * 2),
    );
    expect(c2Res!.status).toBe(403);
    const c2Json = (await c2Res!.json()) as Record<string, unknown>;
    expect(c2Json.reason_code).toBe("revoked_grant");

    // 2. Authorize replacement and complete full 4-chunk 30 MiB upload + streaming commit + download!
    const authRep = await harness.callRoute(
      "/research/durable-runs/traj-30mib-run-01/parts/A/authorize-replacement",
      "POST",
      { owner_id: "lab-alpha", reason: "clean replacement session" },
    );
    expect(authRep.status).toBe(200);

    const grant2 = await harness.callRoute("/research/durable-runs/traj-30mib-run-01/grants", "POST", {
      owner_id: "lab-alpha",
      session_id: "sess-clean-30mib",
      runner_revision: "rev-traj-1",
      environment_digest: "b".repeat(64),
      device: { cuda_used: false },
    });
    const auth2 = { authorization: `Bearer ${String(grant2.json.session_token)}` };
    const claim2 = await harness.callRoute(
      "/research/durable-runs/traj-30mib-run-01/parts/A/claim",
      "POST",
      { lease_seconds: 300, runner_revision: "rev-traj-1" },
      auth2,
    );
    expect(claim2.status).toBe(200);
    const att2 = String((claim2.json.attempt as Record<string, unknown>).attempt_id);

    const start2 = await harness.callRoute(
      "/research/durable-runs/traj-30mib-run-01/parts/A/stage/multipart/start",
      "POST",
      {
        attempt_id: att2,
        output_sha256: bigSha,
        total_bytes: totalLen,
        chunk_size_bytes: chunkSize,
        runner_revision: "rev-traj-1",
      },
      auth2,
    );
    expect(start2.status).toBe(200);
    const upId2 = String(start2.json.upload_id);
    expect(start2.json.expected_chunks).toBe(4);

    const uploadedParts: Array<{ part_number: number; etag: string }> = [];
    for (let idx = 0; idx < 4; idx += 1) {
      const pNum = idx + 1;
      const startOff = idx * chunkSize;
      const endOff = Math.min(totalLen, startOff + chunkSize);
      const u = new URL(
        `https://example.test/research/durable-runs/traj-30mib-run-01/parts/A/stage/multipart/chunk?attempt_id=${encodeURIComponent(att2)}&upload_id=${encodeURIComponent(upId2)}&part_number=${pNum}&output_sha256=${bigSha}&runner_revision=rev-traj-1`,
      );
      const res = await handleDurableSessionRoute(
        harness.env,
        u,
        "PUT",
        "",
        auth2,
        harness.clock.now,
        bigSlab.subarray(startOff, endOff),
      );
      expect(res!.status).toBe(200);
      const ack = (await res!.json()) as { part_number: number; etag: string };
      uploadedParts.push({ part_number: ack.part_number, etag: ack.etag });
    }

    const comp2 = await harness.callRoute(
      "/research/durable-runs/traj-30mib-run-01/parts/A/stage/multipart/complete",
      "POST",
      {
        attempt_id: att2,
        upload_id: upId2,
        output_sha256: bigSha,
        total_bytes: totalLen,
        parts: uploadedParts,
        runner_revision: "rev-traj-1",
      },
      auth2,
    );
    expect(comp2.status).toBe(200);
    expect(comp2.json.bytes).toBe(totalLen);

    const commit2 = await harness.callRoute(
      "/research/durable-runs/traj-30mib-run-01/parts/A/commit",
      "POST",
      {
        attempt_id: att2,
        output_sha256: bigSha,
        staged_r2_key: comp2.json.staged_r2_key,
        runner_revision: "rev-traj-1",
      },
      auth2,
    );
    expect(commit2.status).toBe(200);
    expect(commit2.json.run_status).toBe("completed");

    // Export bundle stays compact (<50 KiB) while preserving verified 30 MiB metadata & combined_sha256!
    const exp = await harness.callRoute(
      "/research/durable-runs/traj-30mib-run-01/export",
      "GET",
      undefined,
      { operatorId: "lab-alpha" },
    );
    expect(exp.status).toBe(200);
    const expRun = exp.json.run as Record<string, unknown>;
    expect(expRun.can_claim_success).toBe(true);
    expect(expRun.combined_byte_length).toBe(totalLen);
    expect(expRun.combined_sha256).toBe(bigSha);
    const expParts = exp.json.parts as Array<Record<string, unknown>>;
    expect(expParts[0].verified).toBe(true);
    expect(expParts[0].byte_length).toBe(totalLen);
    expect(expParts[0].verified_bytes_base64).toBeNull();

    // Stream download of 30 MiB part matches exact SHA-256!
    const dlRes = await handleDurableSessionRoute(
      harness.env,
      new URL("https://example.test/research/durable-runs/traj-30mib-run-01/parts/A/bytes"),
      "GET",
      "",
      { operatorId: "lab-alpha" },
      harness.clock.now,
    );
    expect(dlRes!.status).toBe(200);
    expect(dlRes!.headers.get("X-Output-Sha256")).toBe(bigSha);
    const dlBuf = new Uint8Array(await dlRes!.arrayBuffer());
    expect(dlBuf.byteLength).toBe(totalLen);
    expect(await sha256HexBytes(dlBuf)).toBe(bigSha);

    // Tenant-isolated run listing & claimable queue discovery for Cloud Desktop + Colab GPU daemon
    const alphaList = await harness.callRoute(
      "/research/durable-runs?limit=10",
      "GET",
      undefined,
      { operatorId: "lab-alpha" },
    );
    expect(alphaList.status).toBe(200);
    const alphaRuns = alphaList.json.runs as Array<Record<string, unknown>>;
    expect(alphaRuns.some((r) => r.run_id === "traj-30mib-run-01")).toBe(true);

    const betaList = await harness.callRoute(
      "/research/durable-runs?limit=10",
      "GET",
      undefined,
      { operatorId: "lab-beta" },
    );
    expect(betaList.status).toBe(200);
    expect((betaList.json.runs as unknown[]).length).toBe(0);
  });

  it("verifies error-geometry-audit@v1 bit-for-bit and rejects Born-unstable residual leakage", async () => {
    const harness = buildDurableTestHarness({ SESSION_PULL_ENABLED: "true" });
    const egCsv =
      [
        "cell_id,element,structure,model_id,architecture,functional,cohort,a0_angstrom,supercell_k,coh_ev_per_atom,strain_delta,ref_c11_gpa,ref_c12_gpa,ref_c44_gpa,pred_c11_gpa,pred_c12_gpa,pred_c44_gpa",
        "0,Au,fcc,tensornet_pbe,TensorNet,PBE,factorial_4x2,4.165213644029,4,-3.2700,0.003000,192.4000,162.9000,39.8000,144.807621755568,111.217003233285,31.412576396848",
        "1,V,bcc,mace,MACE-MP-0,PBE,anchor,3.001200000000,4,-8.9400,0.003000,232.4000,119.4000,43.7000,235.076048818229,139.574852720847,-13.949418694029",
      ].join("\n") + "\n";
    const inputBytes = new TextEncoder().encode(egCsv);
    const inputSha = await sha256HexBytes(inputBytes);

    const reg = await harness.callRoute("/research/durable-runs", "POST", {
      run_id: "err-geom-run-01",
      owner_id: "lab-alpha",
      max_concurrent_claims: 1,
      input_utf8: egCsv,
      spec: {
        task_id: "error-geometry-audit@v1",
        entrypoint: "lupine.mlip.error_geometry_audit_v1",
        fixture_id: "error-geometry-165-v1",
        source_commit: "a4e55e6",
        input_sha256: inputSha,
        transformation: "fp64_voigt_finite_strain_t4_corruption_and_born_cone_gate_v1",
        packing:
          "little endian <dddd (fp64_mae_gpa, fp32_t4_corruption_gpa, born_min_eigen_gpa, gated_eigen_err_norm_gpa), no header, CSV order",
        units: "GPa",
        code_version: "rev-eg-1",
        dependency_lock_sha256: "a".repeat(64),
        precision: "ieee754-binary64-rn",
        split: "1-part",
        seed: 42,
        parts: [{ part_id: "A", part_index: 0, start_row: 0, end_row: 2 }],
      },
    });
    expect(reg.status).toBe(201);

    const grant = await harness.callRoute("/research/durable-runs/err-geom-run-01/grants", "POST", {
      owner_id: "lab-alpha",
      session_id: "sess-eg-1",
      runner_revision: "rev-eg-1",
      environment_digest: "b".repeat(64),
      device: { cuda_used: true, gpu_name: "NVIDIA A100-SXM4-40GB", compute_capability: "sm_80", ptx_sha256: "c".repeat(64) },
    });
    expect(grant.status).toBe(201);
    const sessionAuth = { authorization: `Bearer ${String(grant.json.session_token)}` };

    const claim = await harness.callRoute(
      "/research/durable-runs/err-geom-run-01/parts/A/claim",
      "POST",
      { lease_seconds: 300, runner_revision: "rev-eg-1" },
      sessionAuth,
    );
    expect(claim.status).toBe(200);
    const attemptId = String((claim.json.attempt as Record<string, unknown>).attempt_id);

    const evalRow = (
      apc: number,
      a0: number,
      k: number,
      coh: number,
      delta: number,
      r11: number,
      r12: number,
      r44: number,
      p11: number,
      p12: number,
      p44: number,
    ): [number, number, number, number] => {
      const EV = 160.2176634;
      const k3 = k * k * k;
      const v0 = a0 * a0 * a0 * k3;
      const e0 = apc * k3 * coh;
      const v0d2 = v0 * (delta * delta);
      const kp = (p11 + 2.0 * p12) / 3.0;
      const tdp = p11 - p12;
      const kr = (r11 + 2.0 * r12) / 3.0;
      const cpr = (r11 - r12) * 0.5;
      const eIso = e0 + ((kp * 4.5) / EV) * v0d2;
      const eVc = e0 + ((tdp * 3.0) / EV) * v0d2;
      const eSh = e0 + ((p44 * 2.0) / EV) * v0d2;
      const twoE0 = e0 * 2.0;
      const k64 = (((eIso - twoE0) + eIso) / (v0d2 * 9.0)) * EV;
      const td64 = (((eVc - twoE0) + eVc) / (v0d2 * 6.0)) * EV;
      const c4464 = (((eSh - twoE0) + eSh) / (v0d2 * 4.0)) * EV;
      const c1164 = (k64 * 3.0 + td64 * 2.0) / 3.0;
      const c1264 = (k64 * 3.0 - td64) / 3.0;
      const cp64 = td64 * 0.5;
      const out0 = (Math.abs(c1164 - r11) + Math.abs(c1264 - r12) + Math.abs(c4464 - r44)) / 3.0;
      const e0q = Math.fround(e0);
      const eIsoQ = Math.fround(eIso);
      const eVcQ = Math.fround(eVc);
      const eShQ = Math.fround(eSh);
      const twoE0Q = e0q * 2.0;
      const k32 = (((eIsoQ - twoE0Q) + eIsoQ) / (v0d2 * 9.0)) * EV;
      const td32 = (((eVcQ - twoE0Q) + eVcQ) / (v0d2 * 6.0)) * EV;
      const c4432 = (((eShQ - twoE0Q) + eShQ) / (v0d2 * 4.0)) * EV;
      const c1132 = (k32 * 3.0 + td32 * 2.0) / 3.0;
      const c1232 = (k32 * 3.0 - td32) / 3.0;
      const d11 = Math.abs(c1132 - c1164);
      const d12 = Math.abs(c1232 - c1264);
      const d44 = Math.abs(c4432 - c4464);
      const m1 = d11 >= d12 ? d11 : d12;
      const out1 = m1 >= d44 ? m1 : d44;
      const minKCp = k64 <= cp64 ? k64 : cp64;
      const out2 = minKCp <= c4464 ? minKCp : c4464;
      const sq = (k64 - kr) ** 2 + (cp64 - cpr) ** 2 + (c4464 - r44) ** 2;
      const out3 = out2 > 0.0 ? Math.sqrt(sq) : 0.0;
      return [out0, out1, out2, out3];
    };

    const r0 = evalRow(4.0, 4.165213644029, 4, -3.27, 0.003, 192.4, 162.9, 39.8, 144.807621755568, 111.217003233285, 31.412576396848);
    const r1 = evalRow(2.0, 3.0012, 4, -8.94, 0.003, 232.4, 119.4, 43.7, 235.076048818229, 139.574852720847, -13.949418694029);
    expect(r1[2]).toBeLessThan(0.0);
    expect(Object.is(r1[3], 0.0)).toBe(true);

    // Leaking a non-zero residual norm on Born-unstable V (C44 = -13.95 GPa < 0) must fail with 422 unstable_born_leakage!
    const badBuf = new ArrayBuffer(64);
    const badDv = new DataView(badBuf);
    [r0[0], r0[1], r0[2], r0[3], r1[0], r1[1], r1[2], 42.5].forEach((val, idx) => badDv.setFloat64(idx * 8, val, true));
    const badBytes = new Uint8Array(badBuf);
    const badSubmit = await harness.callRoute(
      "/research/durable-runs/err-geom-run-01/parts/A/submit",
      "POST",
      {
        attempt_id: attemptId,
        output_sha256: await sha256HexBytes(badBytes),
        bytes_base64: bytesToBase64(badBytes),
        runner_revision: "rev-eg-1",
      },
      sessionAuth,
    );
    expect(badSubmit.status).toBe(422);
    expect(badSubmit.json.reason_code).toBe("unstable_born_leakage");

    // Exact zero-leakage payload succeeds!
    const goodBuf = new ArrayBuffer(64);
    const goodDv = new DataView(goodBuf);
    [r0[0], r0[1], r0[2], r0[3], r1[0], r1[1], r1[2], r1[3]].forEach((val, idx) => goodDv.setFloat64(idx * 8, val, true));
    const goodBytes = new Uint8Array(goodBuf);
    const goodSubmit = await harness.callRoute(
      "/research/durable-runs/err-geom-run-01/parts/A/submit",
      "POST",
      {
        attempt_id: attemptId,
        output_sha256: await sha256HexBytes(goodBytes),
        bytes_base64: bytesToBase64(goodBytes),
        runner_revision: "rev-eg-1",
      },
      sessionAuth,
    );
    expect(goodSubmit.status).toBe(200);
    expect(goodSubmit.json.run_status).toBe("completed");
  });

  it("verifies simulator-comparison-audit@v1 side-by-side bundles and rejects raw coordinate or initial-commitment violations", async () => {
    const harness = buildDurableTestHarness({ SESSION_PULL_ENABLED: "true" });
    const initSha = "a".repeat(64);
    const finPassiveSha = "b".repeat(64);
    const finActiveSha = "c".repeat(64);
    const manifestJson = JSON.stringify({
      schema: "dev.lupine.simulator-comparison-manifest/v1",
      records: [
        {
          comparison_id: "cantor-a100-01",
          simulator: "torchsim",
          problem_profile: "relaxation",
          atom_count: 107,
          initial_structure_commitment_sha256: initSha,
        },
      ],
    });
    const inSha = await sha256HexText(manifestJson);

    const reg = await harness.callRoute("/research/durable-runs", "POST", {
      run_id: "sim-comp-run-01",
      owner_id: "lab-alpha",
      max_concurrent_claims: 1,
      input_utf8: manifestJson,
      spec: {
        task_id: "simulator-comparison-audit@v1",
        entrypoint: "lupine.simulator.side_by_side_comparison_v1",
        fixture_id: "cantor-a100-01",
        source_commit: "ebf3c1b",
        input_sha256: inSha,
        transformation: "torchsim:relaxation:passive_vs_active",
        packing: "utf8 json dev.lupine.simulator-comparison/v1 (raw coordinates retained on site)",
        units: "eV/A",
        code_version: "rev-sim-1",
        dependency_lock_sha256: inSha,
        precision: "fp64_subtract_first_vs_baseline",
        split: "side_by_side_plugin",
        seed: 0,
        parts: [{ part_id: "A", part_index: 0, start_row: 0, end_row: 1 }],
      },
    });
    expect(reg.status).toBe(201);

    const grant = await harness.callRoute("/research/durable-runs/sim-comp-run-01/grants", "POST", {
      owner_id: "lab-alpha",
      session_id: "colab-a100-sim",
      runner_revision: "rev-sim-1",
      environment_digest: `sha256:${inSha}`,
      ttl_seconds: 600,
    });
    expect(grant.status).toBe(201);
    const sessionAuth = { authorization: `Bearer ${String(grant.json.session_token)}` };

    const claim = await harness.callRoute(
      "/research/durable-runs/sim-comp-run-01/parts/A/claim",
      "POST",
      { lease_seconds: 300, runner_revision: "rev-sim-1" },
      sessionAuth,
    );
    expect(claim.status).toBe(200);
    const attemptId = String((claim.json.attempt as Record<string, unknown>).attempt_id);

    const validComparison = {
      schema: "dev.lupine.simulator-comparison/v1",
      comparison_id: "cantor-a100-01",
      simulator: "torchsim",
      simulator_version: "torch-sim-atomistic 0.7.0 + orb-models 0.7.0",
      problem_profile: "relaxation",
      problem_title: "CoCrFeMnNi Cantor Alloy Vacancy Relaxation",
      system_formula: "Co22Cr22Fe21Mn22Ni20",
      atom_count: 107,
      model_label: "orb-v3-conservative-inf-omat",
      second_opinion_label: "orb-v3-conservative-inf-mpa",
      hardware_label: "NVIDIA A100-SXM4-40GB (sm_80, CUDA)",
      raw_coordinates_retained_on_site: true,
      initial_structure_commitment_sha256: initSha,
      primary_metric_key: "f_max_ev_per_a",
      primary_metric_label: "Max atomic force f_max",
      primary_metric_unit: "eV/A",
      target_threshold: 0.001,
      lower_is_better: true,
      passive_run: {
        mode: "passive",
        precision_policy: "float32-high (TF32)",
        converged_or_stable: false,
        termination_reason: "stalled_above_force_target_t4_floor",
        steps_executed: 40,
        wall_ms: 820.5,
        final_primary_metric: 0.0038,
        peak_t4_step_erasure_mev: 14.2,
        t4_erased_step_count: 19,
        cumulative_work_defect_mev: 48.6,
        min_pair_distance_a: 2.38,
        born_min_eigen_gpa: 49.2,
        final_structure_commitment_sha256: finPassiveSha,
        frames: [
          {
            step: 0,
            sim_time_fs: 0,
            total_energy_ev: -751.2,
            delta_e_fp64_mev: 0,
            delta_e_fp32_mev: 0,
            t4_erasure_mev: 0,
            f_max_ev_per_a: 1.24,
            f_rms_ev_per_a: 0.31,
            work_defect_mev: 0,
            symplectic_drift_mev_per_atom: 0,
            r_min_a: 2.38,
            born_min_eigen_gpa: 48.0,
            ood_score: 0.42,
            structure_commitment_sha256: initSha,
            flags: [],
            action: "observe_only",
          },
          {
            step: 40,
            sim_time_fs: 40,
            total_energy_ev: -752.4,
            delta_e_fp64_mev: -0.4,
            delta_e_fp32_mev: 0.0,
            t4_erasure_mev: 0.4,
            f_max_ev_per_a: 0.0038,
            f_rms_ev_per_a: 0.0012,
            work_defect_mev: 1.8,
            symplectic_drift_mev_per_atom: -11.2,
            r_min_a: 2.42,
            born_min_eigen_gpa: 49.2,
            ood_score: 0.31,
            structure_commitment_sha256: finPassiveSha,
            flags: ["t4_fp32_step_erasure"],
            action: "observe_only",
          },
        ],
      },
      active_run: {
        mode: "active",
        precision_policy: "float32-highest + fp64-readout",
        converged_or_stable: true,
        termination_reason: "converged_below_target_certified",
        steps_executed: 24,
        wall_ms: 540.2,
        final_primary_metric: 0.00072,
        peak_t4_step_erasure_mev: 0.8,
        t4_erased_step_count: 1,
        cumulative_work_defect_mev: 4.1,
        min_pair_distance_a: 2.39,
        born_min_eigen_gpa: 51.4,
        final_structure_commitment_sha256: finActiveSha,
        frames: [
          {
            step: 0,
            sim_time_fs: 0,
            total_energy_ev: -751.2,
            delta_e_fp64_mev: 0,
            delta_e_fp32_mev: 0,
            t4_erasure_mev: 0,
            f_max_ev_per_a: 1.24,
            f_rms_ev_per_a: 0.31,
            work_defect_mev: 0,
            symplectic_drift_mev_per_atom: 0,
            r_min_a: 2.38,
            born_min_eigen_gpa: 48.0,
            ood_score: 0.42,
            structure_commitment_sha256: initSha,
            flags: [],
            action: "observe_only",
          },
          {
            step: 24,
            sim_time_fs: 24,
            total_energy_ev: -752.412,
            delta_e_fp64_mev: -0.05,
            delta_e_fp32_mev: 0.0,
            t4_erasure_mev: 0.05,
            f_max_ev_per_a: 0.00072,
            f_rms_ev_per_a: 0.00021,
            work_defect_mev: 0.02,
            symplectic_drift_mev_per_atom: -11.3,
            r_min_a: 2.43,
            born_min_eigen_gpa: 51.4,
            ood_score: 0.18,
            structure_commitment_sha256: finActiveSha,
            flags: ["precision_upgraded"],
            action: "upgrade_precision_fp64_readout",
          },
        ],
        interventions: [
          {
            step: 11,
            kind: "upgrade_precision_fp64_readout",
            taxonomy: "T4",
            trigger_summary: "T4 FP32 step erasure exceeded descent step",
            action_taken: "Switched to float32-highest + FP64 subtract-first readout",
            metric_before: 0.0041,
            metric_after: 0.00072,
          },
        ],
      },
      summary: {
        primary_improvement_ratio: 5.2778,
        primary_delta: 0.00308,
        steps_saved: 16,
        interventions_count: 1,
        harmful_interventions: 0,
        t4_erasures_prevented: 18,
        work_defect_reduction_ratio: 11.8537,
        headline: "Lupine active plugin improved f_max by 5.28x and saved 16 steps.",
      },
    };

    // 1. Leaking raw coordinates must fail with 422 raw_coordinates_prohibited_in_summary
    const leaked = { ...validComparison, positions: [[0.0, 0.0, 0.0]] };
    const leakedBytes = new TextEncoder().encode(JSON.stringify(leaked));
    const badCoordRes = await harness.callRoute(
      "/research/durable-runs/sim-comp-run-01/parts/A/submit",
      "POST",
      {
        attempt_id: attemptId,
        output_sha256: await sha256HexBytes(leakedBytes),
        bytes_base64: bytesToBase64(leakedBytes),
        runner_revision: "rev-sim-1",
      },
      sessionAuth,
    );
    expect(badCoordRes.status).toBe(422);
    expect(badCoordRes.json.reason_code).toBe("raw_coordinates_prohibited_in_summary");

    // 2. Mismatched initial frame commitment between Passive and Active must fail with 422 initial_state_commitment_mismatch
    const wrongInit = structuredClone(validComparison);
    wrongInit.active_run.frames[0].structure_commitment_sha256 = "d".repeat(64);
    const wrongInitBytes = new TextEncoder().encode(JSON.stringify(wrongInit));
    const badInitRes = await harness.callRoute(
      "/research/durable-runs/sim-comp-run-01/parts/A/submit",
      "POST",
      {
        attempt_id: attemptId,
        output_sha256: await sha256HexBytes(wrongInitBytes),
        bytes_base64: bytesToBase64(wrongInitBytes),
        runner_revision: "rev-sim-1",
      },
      sessionAuth,
    );
    expect(badInitRes.status).toBe(422);
    expect(badInitRes.json.reason_code).toBe("initial_state_commitment_mismatch");

    // 3. Valid side-by-side payload succeeds and completes the durable run!
    const validBytes = new TextEncoder().encode(JSON.stringify(validComparison));
    const goodRes = await harness.callRoute(
      "/research/durable-runs/sim-comp-run-01/parts/A/submit",
      "POST",
      {
        attempt_id: attemptId,
        output_sha256: await sha256HexBytes(validBytes),
        bytes_base64: bytesToBase64(validBytes),
        runner_revision: "rev-sim-1",
      },
      sessionAuth,
    );
    expect(goodRes.status).toBe(200);
    expect(goodRes.json.run_status).toBe("completed");
  });
});
