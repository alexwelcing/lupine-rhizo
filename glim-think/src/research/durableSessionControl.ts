/**
 * Durable experiment session control plane (opt-in pull path).
 *
 * Keeps Cloudflare D1 authoritative for immutable run specifications, per-part
 * leases, active attempt ownership, accepted content-addressed R2 pointers,
 * and append-only reason-coded decisions. Preserves existing GCP Cloud Tasks
 * routes unchanged and defaults the pull backend to disabled.
 */

import type { Env } from "../types";
import { workflowError, workflowJson } from "./workflowTypes";

export type DurableTaskCategory =
  | "pipeline_check"
  | "scientific_batch"
  | "partner_on_site_summary";

export interface AllowlistedDurableTask {
  task_id: string;
  entrypoint: string;
  category: DurableTaskCategory;
  outside_mlip_release_gate: boolean;
  bytes_per_row: number | null;
  max_variable_part_bytes?: number;
  content_type: string;
  packing: string;
  units: string;
}

export const ALLOWLISTED_DURABLE_TASKS: Readonly<Record<string, AllowlistedDurableTask>> = {
  "halide-rounding-audit@v1": {
    task_id: "halide-rounding-audit@v1",
    entrypoint: "lupine.pipeline_checks.halide_rounding_audit_v1",
    category: "pipeline_check",
    outside_mlip_release_gate: true,
    bytes_per_row: 16,
    content_type: "text/csv; charset=utf-8",
    packing: "little endian <dff in eV per cell, no header, original CSV order",
    units: "eV_per_cell",
  },
  "bounded-simulation-batch@v1": {
    task_id: "bounded-simulation-batch@v1",
    entrypoint: "lupine.batches.radial_pair_dynamics_v1",
    category: "scientific_batch",
    outside_mlip_release_gate: false,
    bytes_per_row: 32,
    content_type: "text/csv; charset=utf-8",
    packing:
      "little endian <dddd (final_r_angstrom, final_v_angstrom_per_fs, initial_energy_ev, energy_drift_ev), no header, CSV order",
    units: "angstrom_fs_eV",
  },
  "mlip-refusal-audit@v1": {
    task_id: "mlip-refusal-audit@v1",
    entrypoint: "lupine.mlip.refusal_audit_v1",
    category: "scientific_batch",
    outside_mlip_release_gate: false,
    bytes_per_row: 32,
    content_type: "text/csv; charset=utf-8",
    packing:
      "little endian <dddd (certified_barrier_mev, mahalanobis_distance, fp32_readout_error_mev, refused_flag), no header, CSV order",
    units: "meV_and_whitened_sigma",
  },
  "error-geometry-audit@v1": {
    task_id: "error-geometry-audit@v1",
    entrypoint: "lupine.mlip.error_geometry_audit_v1",
    category: "scientific_batch",
    outside_mlip_release_gate: false,
    bytes_per_row: 32,
    content_type: "text/csv; charset=utf-8",
    packing:
      "little endian <dddd (fp64_mae_gpa, fp32_t4_corruption_gpa, born_min_eigen_gpa, gated_eigen_err_norm_gpa), no header, CSV order",
    units: "GPa",
  },
  "partner-summary-evaluation@v1": {
    task_id: "partner-summary-evaluation@v1",
    entrypoint: "lupine.partner.on_site_summary_v1",
    category: "partner_on_site_summary",
    outside_mlip_release_gate: false,
    bytes_per_row: null,
    max_variable_part_bytes: 262_144,
    content_type: "application/json; charset=utf-8",
    packing:
      "utf8 json dev.lupine.partner-part-summary/v1 (approved aggregate metrics only; raw coordinates prohibited)",
    units: "loss_and_counts",
  },
  "trajectory-archive-stage@v1": {
    task_id: "trajectory-archive-stage@v1",
    entrypoint: "lupine.trajectories.content_addressed_archive_v1",
    category: "scientific_batch",
    outside_mlip_release_gate: false,
    bytes_per_row: null,
    max_variable_part_bytes: 536_870_912,
    content_type: "application/json; charset=utf-8",
    packing:
      "raw binary content-addressed trajectory/checkpoint slab verified via streaming SHA-256 against manifest expected_sha256 & expected_bytes",
    units: "bytes",
  },
  "simulator-comparison-audit@v1": {
    task_id: "simulator-comparison-audit@v1",
    entrypoint: "lupine.simulator.side_by_side_comparison_v1",
    category: "scientific_batch",
    outside_mlip_release_gate: false,
    bytes_per_row: null,
    max_variable_part_bytes: 1_048_576,
    content_type: "application/json; charset=utf-8",
    packing: "utf8 json dev.lupine.simulator-comparison/v1 (raw coordinates retained on site)",
    units: "problem_adaptive_metric",
  },
};

export const INLINE_BUFFER_MAX_BYTES = 8 * 1024 * 1024;
export const R2_MULTIPART_MIN_CHUNK_BYTES = 5 * 1024 * 1024;
export const R2_MULTIPART_MAX_CHUNK_BYTES = 64 * 1024 * 1024;

export interface DurableRunReconcilerWorkflowParams {
  run_id: string;
  attempt_id: string;
  initial_lease_expires_at: string;
}

export type DurableRunStatus =
  | "pending"
  | "active"
  | "on_hold"
  | "completed"
  | "cancelled"
  | "rolled_back";

export type DurablePartStatus =
  | "pending"
  | "claimed"
  | "on_hold"
  | "completed"
  | "cancelled";

export type DurableAttemptStatus =
  | "active"
  | "expired_hold"
  | "superseded"
  | "completed"
  | "rejected"
  | "closed_rollback"
  | "cancelled";

export interface DurablePartDefinitionInput {
  part_id: string;
  part_index: number;
  start_row: number;
  end_row: number;
}

export interface DurableExperimentSpecInput {
  task_id: string;
  entrypoint: string;
  fixture_id: string;
  source_commit: string;
  input_sha256: string;
  transformation: string;
  packing: string;
  units: string;
  code_version: string;
  dependency_lock_sha256: string;
  precision: string;
  split: string;
  seed: number;
  parts: DurablePartDefinitionInput[];
}

export interface RegisterDurableRunInput {
  run_id: string;
  owner_id: string;
  max_concurrent_claims: number;
  spec: DurableExperimentSpecInput;
  input_bytes: Uint8Array;
}

export interface DurableRunRecord {
  run_id: string;
  owner_id: string;
  task_id: string;
  entrypoint: string;
  category: string;
  spec_json: string;
  spec_sha256: string;
  input_sha256: string;
  input_r2_key: string;
  expected_runner_revision: string;
  max_concurrent_claims: number;
  total_parts_count: number;
  status: DurableRunStatus;
  rollback_active: number;
  created_at: string;
  updated_at: string;
  finished_at: string | null;
}

export interface DurablePartRecord {
  run_id: string;
  part_id: string;
  part_index: number;
  start_row: number;
  end_row: number;
  expected_bytes: number;
  input_sha256: string;
  status: DurablePartStatus;
  active_attempt_id: string | null;
  lease_expires_at: string | null;
  accepted_attempt_id: string | null;
  accepted_output_sha256: string | null;
  accepted_r2_key: string | null;
  accepted_receipt_id: string | null;
  accepted_at: string | null;
  attempt_count: number;
  replacement_authorized_generation: number;
  updated_at: string;
}

export interface DurableGrantRecord {
  grant_id: string;
  token_sha256: string;
  run_id: string;
  owner_id: string;
  session_id: string;
  runner_revision: string;
  environment_digest: string;
  device_json: string;
  issued_at: string;
  expires_at: string;
  revoked_at: string | null;
  revoke_reason: string | null;
}

export interface DurableAttemptRecord {
  attempt_id: string;
  run_id: string;
  part_id: string;
  generation: number;
  session_id: string;
  grant_id: string;
  owner_id: string;
  runner_revision: string;
  environment_digest: string;
  device_json: string;
  status: DurableAttemptStatus;
  claimed_at: string;
  heartbeat_at: string;
  lease_expires_at: string;
  staged_r2_key: string | null;
  output_sha256: string | null;
  receipt_id: string | null;
  close_reason: string | null;
  updated_at: string;
}

export interface DurableDecisionRecord {
  seq: number;
  decision_id: string;
  run_id: string;
  part_id: string | null;
  attempt_id: string | null;
  actor_kind: "operator" | "worker" | "session" | "workflow";
  actor_id: string;
  decision: string;
  reason_code: string;
  detail_json: string;
  created_at: string;
}

export class DurableControlError extends Error {
  readonly statusCode: number;
  readonly reasonCode: string;

  constructor(message: string, reasonCode: string, statusCode = 409) {
    super(message);
    this.name = "DurableControlError";
    this.reasonCode = reasonCode;
    this.statusCode = statusCode;
  }
}

export type ClockFn = () => Date;

const DEFAULT_CLOCK: ClockFn = () => new Date();

const DURABLE_SCHEMA_STATEMENTS = [
  `CREATE TABLE IF NOT EXISTS durable_experiment_runs (
    run_id TEXT PRIMARY KEY,
    owner_id TEXT NOT NULL,
    task_id TEXT NOT NULL,
    entrypoint TEXT NOT NULL,
    category TEXT NOT NULL DEFAULT 'pipeline_check',
    spec_json TEXT NOT NULL,
    spec_sha256 TEXT NOT NULL,
    input_sha256 TEXT NOT NULL,
    input_r2_key TEXT NOT NULL,
    expected_runner_revision TEXT NOT NULL,
    max_concurrent_claims INTEGER NOT NULL CHECK (max_concurrent_claims >= 1),
    total_parts_count INTEGER NOT NULL CHECK (total_parts_count >= 1),
    status TEXT NOT NULL
      CHECK (status IN ('pending', 'active', 'on_hold', 'completed', 'cancelled', 'rolled_back')),
    rollback_active INTEGER NOT NULL DEFAULT 0 CHECK (rollback_active IN (0, 1)),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    finished_at TEXT
  )`,
  `CREATE TRIGGER IF NOT EXISTS durable_experiment_runs_immutable_spec
   BEFORE UPDATE ON durable_experiment_runs
   WHEN NEW.owner_id <> OLD.owner_id
     OR NEW.task_id <> OLD.task_id
     OR NEW.entrypoint <> OLD.entrypoint
     OR NEW.category <> OLD.category
     OR NEW.spec_json <> OLD.spec_json
     OR NEW.spec_sha256 <> OLD.spec_sha256
     OR NEW.input_sha256 <> OLD.input_sha256
     OR NEW.input_r2_key <> OLD.input_r2_key
     OR NEW.expected_runner_revision <> OLD.expected_runner_revision
     OR NEW.max_concurrent_claims <> OLD.max_concurrent_claims
     OR NEW.total_parts_count <> OLD.total_parts_count
   BEGIN
     SELECT RAISE(ABORT, 'durable_experiment_runs specification is immutable');
   END`,
  `CREATE TABLE IF NOT EXISTS durable_experiment_parts (
    run_id TEXT NOT NULL REFERENCES durable_experiment_runs(run_id),
    part_id TEXT NOT NULL,
    part_index INTEGER NOT NULL,
    start_row INTEGER NOT NULL,
    end_row INTEGER NOT NULL,
    expected_bytes INTEGER NOT NULL CHECK (expected_bytes >= 0),
    input_sha256 TEXT NOT NULL,
    status TEXT NOT NULL
      CHECK (status IN ('pending', 'claimed', 'on_hold', 'completed', 'cancelled')),
    active_attempt_id TEXT,
    lease_expires_at TEXT,
    accepted_attempt_id TEXT,
    accepted_output_sha256 TEXT,
    accepted_r2_key TEXT,
    accepted_receipt_id TEXT,
    accepted_at TEXT,
    attempt_count INTEGER NOT NULL DEFAULT 0,
    replacement_authorized_generation INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (run_id, part_id),
    UNIQUE (run_id, part_index)
  )`,
  `CREATE INDEX IF NOT EXISTS idx_durable_experiment_parts_run_status
   ON durable_experiment_parts(run_id, status, lease_expires_at)`,
  `CREATE TRIGGER IF NOT EXISTS durable_experiment_parts_single_accepted_result
   BEFORE UPDATE ON durable_experiment_parts
   WHEN OLD.accepted_attempt_id IS NOT NULL
     AND (
       NEW.accepted_attempt_id IS NOT OLD.accepted_attempt_id
       OR NEW.accepted_output_sha256 IS NOT OLD.accepted_output_sha256
       OR NEW.accepted_r2_key IS NOT OLD.accepted_r2_key
       OR NEW.accepted_receipt_id IS NOT OLD.accepted_receipt_id
       OR NEW.status <> 'completed'
     )
   BEGIN
     SELECT RAISE(ABORT, 'durable_experiment_parts accepted result is immutable');
   END`,
  `CREATE TABLE IF NOT EXISTS durable_session_grants (
    grant_id TEXT PRIMARY KEY,
    token_sha256 TEXT NOT NULL UNIQUE,
    run_id TEXT NOT NULL REFERENCES durable_experiment_runs(run_id),
    owner_id TEXT NOT NULL,
    session_id TEXT NOT NULL,
    runner_revision TEXT NOT NULL,
    environment_digest TEXT NOT NULL,
    device_json TEXT NOT NULL,
    issued_at TEXT NOT NULL,
    expires_at TEXT NOT NULL,
    revoked_at TEXT,
    revoke_reason TEXT
  )`,
  `CREATE INDEX IF NOT EXISTS idx_durable_session_grants_run
   ON durable_session_grants(run_id, revoked_at, expires_at)`,
  `CREATE TABLE IF NOT EXISTS durable_experiment_attempts (
    attempt_id TEXT PRIMARY KEY,
    run_id TEXT NOT NULL,
    part_id TEXT NOT NULL,
    generation INTEGER NOT NULL,
    session_id TEXT NOT NULL,
    grant_id TEXT NOT NULL REFERENCES durable_session_grants(grant_id),
    owner_id TEXT NOT NULL,
    runner_revision TEXT NOT NULL,
    environment_digest TEXT NOT NULL,
    device_json TEXT NOT NULL,
    status TEXT NOT NULL
      CHECK (status IN ('active', 'expired_hold', 'superseded', 'completed', 'rejected', 'closed_rollback', 'cancelled')),
    claimed_at TEXT NOT NULL,
    heartbeat_at TEXT NOT NULL,
    lease_expires_at TEXT NOT NULL,
    staged_r2_key TEXT,
    output_sha256 TEXT,
    receipt_id TEXT,
    close_reason TEXT,
    updated_at TEXT NOT NULL,
    FOREIGN KEY (run_id, part_id) REFERENCES durable_experiment_parts(run_id, part_id),
    UNIQUE (run_id, part_id, generation)
  )`,
  `CREATE INDEX IF NOT EXISTS idx_durable_experiment_attempts_run_part
   ON durable_experiment_attempts(run_id, part_id, generation)`,
  `CREATE TABLE IF NOT EXISTS durable_experiment_decisions (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    decision_id TEXT NOT NULL UNIQUE,
    run_id TEXT NOT NULL,
    part_id TEXT,
    attempt_id TEXT,
    actor_kind TEXT NOT NULL CHECK (actor_kind IN ('operator', 'worker', 'session', 'workflow')),
    actor_id TEXT NOT NULL,
    decision TEXT NOT NULL,
    reason_code TEXT NOT NULL,
    detail_json TEXT NOT NULL DEFAULT '{}',
    created_at TEXT NOT NULL
  )`,
  `CREATE INDEX IF NOT EXISTS idx_durable_experiment_decisions_run_seq
   ON durable_experiment_decisions(run_id, seq)`,
  `CREATE TRIGGER IF NOT EXISTS durable_experiment_decisions_no_update
   BEFORE UPDATE ON durable_experiment_decisions
   BEGIN
     SELECT RAISE(ABORT, 'durable_experiment_decisions is append-only');
   END`,
  `CREATE TRIGGER IF NOT EXISTS durable_experiment_decisions_no_delete
   BEFORE DELETE ON durable_experiment_decisions
   BEGIN
     SELECT RAISE(ABORT, 'durable_experiment_decisions is append-only');
   END`,
] as const;

export function isDurableSessionPullEnabled(env: Pick<Env, "SESSION_PULL_ENABLED">): boolean {
  const flag = env.SESSION_PULL_ENABLED?.trim().toLowerCase();
  return flag === "true" || flag === "1";
}

function requirePullBackendEnabled(env: Pick<Env, "SESSION_PULL_ENABLED">): void {
  if (!isDurableSessionPullEnabled(env)) {
    throw new DurableControlError(
      "Durable session pull backend is disabled by default",
      "disabled_backend",
      403,
    );
  }
}

export async function ensureDurableSessionSchema(env: Pick<Env, "LEDGER">): Promise<void> {
  for (const sql of DURABLE_SCHEMA_STATEMENTS) {
    await env.LEDGER.prepare(sql).run();
  }
}

export async function sha256HexBytes(bytes: Uint8Array): Promise<string> {
  const buf = new ArrayBuffer(bytes.byteLength);
  new Uint8Array(buf).set(bytes);
  const digest = await crypto.subtle.digest("SHA-256", buf);
  return Array.from(new Uint8Array(digest))
    .map((b) => b.toString(16).padStart(2, "0"))
    .join("");
}

export async function sha256HexR2Object(obj: R2ObjectBody): Promise<string> {
  const DigestStreamCtor = (
    crypto as unknown as {
      DigestStream?: new (algorithm: string) => WritableStream<Uint8Array> & {
        digest: Promise<ArrayBuffer>;
      };
    }
  ).DigestStream;
  if (DigestStreamCtor && obj.body) {
    const ds = new DigestStreamCtor("SHA-256");
    await obj.body.pipeTo(ds);
    return Array.from(new Uint8Array(await ds.digest))
      .map((b) => b.toString(16).padStart(2, "0"))
      .join("");
  }
  const proc = (globalThis as { process?: { getBuiltinModule?: (id: string) => unknown } }).process;
  const nodeCrypto = proc?.getBuiltinModule?.("node:crypto") as
    | { createHash: (alg: string) => { update: (chunk: Uint8Array) => void; digest: (enc: "hex") => string } }
    | undefined;
  if (nodeCrypto && obj.body) {
    const hasher = nodeCrypto.createHash("sha256");
    const reader = obj.body.getReader();
    while (true) {
      const { done, value } = await reader.read();
      if (done) break;
      if (value) hasher.update(value);
    }
    return hasher.digest("hex");
  }
  return sha256HexBytes(new Uint8Array(await obj.arrayBuffer()));
}

async function computeCombinedSha256Streaming(
  bucket: R2Bucket,
  r2Keys: readonly string[],
): Promise<{ sha256: string; totalBytes: number }> {
  const DigestStreamCtor = (
    crypto as unknown as {
      DigestStream?: new (algorithm: string) => WritableStream<Uint8Array> & {
        digest: Promise<ArrayBuffer>;
      };
    }
  ).DigestStream;
  if (DigestStreamCtor) {
    const ds = new DigestStreamCtor("SHA-256");
    let totalBytes = 0;
    for (let i = 0; i < r2Keys.length; i += 1) {
      const obj = await bucket.get(r2Keys[i]);
      if (!obj || !obj.body) {
        throw new DurableControlError(`Missing verified R2 object '${r2Keys[i]}' during combined stream hash`, "missing_verified_object", 502);
      }
      totalBytes += obj.size;
      const isLast = i + 1 === r2Keys.length;
      await obj.body.pipeTo(ds, { preventClose: !isLast });
    }
    if (r2Keys.length === 0) {
      const writer = ds.getWriter();
      await writer.close();
    }
    const hex = Array.from(new Uint8Array(await ds.digest))
      .map((b) => b.toString(16).padStart(2, "0"))
      .join("");
    return { sha256: hex, totalBytes };
  }
  const proc = (globalThis as { process?: { getBuiltinModule?: (id: string) => unknown } }).process;
  const nodeCrypto = proc?.getBuiltinModule?.("node:crypto") as
    | { createHash: (alg: string) => { update: (chunk: Uint8Array) => void; digest: (enc: "hex") => string } }
    | undefined;
  if (nodeCrypto) {
    const hasher = nodeCrypto.createHash("sha256");
    let totalBytes = 0;
    for (const key of r2Keys) {
      const obj = await bucket.get(key);
      if (!obj) {
        throw new DurableControlError(`Missing verified R2 object '${key}' during combined stream hash`, "missing_verified_object", 502);
      }
      totalBytes += obj.size;
      if (obj.body) {
        const reader = obj.body.getReader();
        while (true) {
          const { done, value } = await reader.read();
          if (done) break;
          if (value) hasher.update(value);
        }
      } else {
        hasher.update(new Uint8Array(await obj.arrayBuffer()));
      }
    }
    return { sha256: hasher.digest("hex"), totalBytes };
  }
  const buffers: Uint8Array[] = [];
  let totalBytes = 0;
  for (const key of r2Keys) {
    const obj = await bucket.get(key);
    if (!obj) throw new DurableControlError(`Missing verified R2 object '${key}'`, "missing_verified_object", 502);
    const b = new Uint8Array(await obj.arrayBuffer());
    buffers.push(b);
    totalBytes += b.byteLength;
  }
  const merged = new Uint8Array(totalBytes);
  let off = 0;
  for (const b of buffers) {
    merged.set(b, off);
    off += b.byteLength;
  }
  return { sha256: await sha256HexBytes(merged), totalBytes };
}

export async function sha256HexText(value: string): Promise<string> {
  return sha256HexBytes(new TextEncoder().encode(value));
}

function canonicalizeJson(value: unknown): string {
  if (value === null || typeof value !== "object") {
    return JSON.stringify(value);
  }
  if (Array.isArray(value)) {
    return `[${value.map((item) => canonicalizeJson(item)).join(",")}]`;
  }
  const entries = Object.entries(value as Record<string, unknown>)
    .filter(([, v]) => v !== undefined)
    .sort(([a], [b]) => a.localeCompare(b));
  return `{${entries.map(([k, v]) => `${JSON.stringify(k)}:${canonicalizeJson(v)}`).join(",")}}`;
}

export async function computeCanonicalSpecSha256(
  spec: DurableExperimentSpecInput,
  category: string,
): Promise<{ canonicalJson: string; specSha256: string }> {
  const normalizedParts = [...spec.parts]
    .sort((a, b) => a.part_index - b.part_index)
    .map((part) => ({
      part_id: part.part_id.trim(),
      part_index: Math.trunc(part.part_index),
      start_row: Math.trunc(part.start_row),
      end_row: Math.trunc(part.end_row),
    }));
  const canonicalPayload = {
    category,
    code_version: spec.code_version.trim(),
    dependency_lock_sha256: spec.dependency_lock_sha256.trim().toLowerCase(),
    entrypoint: spec.entrypoint.trim(),
    fixture_id: spec.fixture_id.trim(),
    input_sha256: spec.input_sha256.trim().toLowerCase(),
    packing: spec.packing.trim(),
    parts: normalizedParts,
    precision: spec.precision.trim(),
    seed: Math.trunc(spec.seed),
    source_commit: spec.source_commit.trim().toLowerCase(),
    split: spec.split.trim(),
    task_id: spec.task_id.trim(),
    transformation: spec.transformation.trim(),
    units: spec.units.trim(),
  };
  const canonicalJson = canonicalizeJson(canonicalPayload);
  const specSha256 = await sha256HexText(canonicalJson);
  return { canonicalJson, specSha256 };
}

async function appendDecision(
  env: Pick<Env, "LEDGER">,
  entry: {
    run_id: string;
    part_id?: string | null;
    attempt_id?: string | null;
    actor_kind: "operator" | "worker" | "session" | "workflow";
    actor_id: string;
    decision: string;
    reason_code: string;
    detail?: Record<string, unknown>;
    created_at: string;
  },
): Promise<void> {
  const decisionId = `dec:${entry.run_id}:${crypto.randomUUID()}`;
  await env.LEDGER.prepare(
    `INSERT INTO durable_experiment_decisions
      (decision_id, run_id, part_id, attempt_id, actor_kind, actor_id, decision, reason_code, detail_json, created_at)
     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)`,
  ).bind(
    decisionId,
    entry.run_id,
    entry.part_id ?? null,
    entry.attempt_id ?? null,
    entry.actor_kind,
    entry.actor_id,
    entry.decision,
    entry.reason_code,
    JSON.stringify(entry.detail ?? {}),
    entry.created_at,
  ).run();
}

async function putCreateOnlyContentAddressedR2(
  bucket: R2Bucket,
  key: string,
  bytes: Uint8Array,
  expectedSha256: string,
  contentType = "application/octet-stream",
): Promise<void> {
  const actualSha = await sha256HexBytes(bytes);
  if (actualSha !== expectedSha256) {
    throw new DurableControlError(
      `Content SHA-256 mismatch: expected ${expectedSha256}, got ${actualSha}`,
      "corrupted_blob",
      422,
    );
  }
  const existing = await bucket.get(key);
  if (existing) {
    const existingBuf = new Uint8Array(await existing.arrayBuffer());
    const existingSha = await sha256HexBytes(existingBuf);
    if (existingSha !== expectedSha256 || existingBuf.byteLength !== bytes.byteLength) {
      throw new DurableControlError(
        `Immutable R2 object '${key}' disagrees with expected digest`,
        "r2_integrity_conflict",
        409,
      );
    }
    return;
  }
  const created = await bucket.put(key, bytes, {
    onlyIf: { etagDoesNotMatch: "*" },
    httpMetadata: { contentType },
    customMetadata: { sha256: expectedSha256 },
  });
  if (!created) {
    // Concurrent create-only writer beat us to the identical content-addressed key; verify bytes.
    const checkObj = await bucket.get(key);
    if (!checkObj) {
      throw new DurableControlError(`Failed create-only R2 write for '${key}'`, "r2_write_failed", 502);
    }
    const checkBytes = new Uint8Array(await checkObj.arrayBuffer());
    if ((await sha256HexBytes(checkBytes)) !== expectedSha256) {
      throw new DurableControlError(`Concurrent R2 object '${key}' failed digest verification`, "r2_integrity_conflict", 409);
    }
  }
}

async function promoteStagedR2ObjectStreaming(
  bucket: R2Bucket,
  stagedKey: string,
  verifiedKey: string,
  expectedSha256: string,
  expectedSize: number,
  contentType = "application/octet-stream",
): Promise<void> {
  const existing = await bucket.get(verifiedKey);
  if (existing) {
    const existingSha = await sha256HexR2Object(existing);
    if (existingSha !== expectedSha256 || existing.size !== expectedSize) {
      throw new DurableControlError(
        `Immutable R2 object '${verifiedKey}' disagrees with expected digest`,
        "r2_integrity_conflict",
        409,
      );
    }
    return;
  }
  const srcObj = await bucket.get(stagedKey);
  if (!srcObj) {
    throw new DurableControlError(`Staged R2 object '${stagedKey}' missing during promotion`, "missing_staged_blob", 404);
  }
  const payload: ReadableStream | Uint8Array = srcObj.body ?? new Uint8Array(await srcObj.arrayBuffer());
  const created = await bucket.put(verifiedKey, payload, {
    onlyIf: { etagDoesNotMatch: "*" },
    httpMetadata: { contentType },
    customMetadata: { sha256: expectedSha256 },
  });
  if (!created) {
    const checkObj = await bucket.get(verifiedKey);
    if (!checkObj) {
      throw new DurableControlError(`Failed create-only R2 promotion for '${verifiedKey}'`, "r2_write_failed", 502);
    }
    if (checkObj.size !== expectedSize || (await sha256HexR2Object(checkObj)) !== expectedSha256) {
      throw new DurableControlError(`Concurrent R2 object '${verifiedKey}' failed digest verification`, "r2_integrity_conflict", 409);
    }
  }
}

const FORBIDDEN_RAW_COORDINATE_KEYS = new Set([
  "positions",
  "coords",
  "coordinates",
  "coordinates_xyz",
  "xyz",
  "atomic_positions",
  "cartesian",
  "frac_coords",
  "fractional_coordinates",
  "lattice",
  "cell",
  "cell_vectors",
  "species",
  "atomic_numbers",
  "trajectory",
  "poscar",
  "cif",
]);

const XYZ_LINE_PATTERN =
  /^\s*[A-Z][a-z]?\s+[-+]?\d+(?:\.\d+)?(?:[eE][-+]?\d+)?\s+[-+]?\d+(?:\.\d+)?(?:[eE][-+]?\d+)?\s+[-+]?\d+(?:\.\d+)?(?:[eE][-+]?\d+)?\s*$/m;

function isLowerHex64(value: unknown): value is string {
  return typeof value === "string" && /^[0-9a-f]{64}$/.test(value);
}

export function assertNoRawCoordinatesInValue(value: unknown, path = "$"): void {
  if (value === null || value === undefined) return;
  if (typeof value === "string") {
    if (XYZ_LINE_PATTERN.test(value)) {
      throw new DurableControlError(
        `Raw atomic coordinates detected in string field at '${path}'`,
        "raw_coordinates_prohibited_in_summary",
        422,
      );
    }
    return;
  }
  if (Array.isArray(value)) {
    if (
      value.length >= 1 &&
      value.every(
        (item) =>
          Array.isArray(item) &&
          item.length === 3 &&
          item.every((coord) => typeof coord === "number" && Number.isFinite(coord)),
      )
    ) {
      throw new DurableControlError(
        `Raw 3D coordinate array prohibited at '${path}'`,
        "raw_coordinates_prohibited_in_summary",
        422,
      );
    }
    for (let i = 0; i < value.length; i += 1) {
      assertNoRawCoordinatesInValue(value[i], `${path}[${i}]`);
    }
    return;
  }
  if (typeof value === "object") {
    for (const [key, child] of Object.entries(value as Record<string, unknown>)) {
      const normalized = key.trim().toLowerCase().replace(/-/g, "_");
      if (FORBIDDEN_RAW_COORDINATE_KEYS.has(normalized)) {
        throw new DurableControlError(
          `Raw coordinate field '${key}' is prohibited in off-site partner manifests and summaries`,
          "raw_coordinates_prohibited_in_summary",
          422,
        );
      }
      assertNoRawCoordinatesInValue(child, `${path}.${key}`);
    }
  }
}

export interface PartnerEvalManifestRecord {
  record_id: string;
  domain: string;
  parent_family_id: string;
  raw_coordinates_sha256: string;
}

export interface PartnerEvalManifest {
  schema: "dev.lupine.partner-eval-manifest/v1";
  study_id: string;
  policy_id: string;
  act_threshold: number;
  abstain_threshold: number;
  records: PartnerEvalManifestRecord[];
}

function parseAndValidatePartnerManifest(bytes: Uint8Array): PartnerEvalManifest {
  let decoded: string;
  try {
    decoded = new TextDecoder("utf-8", { fatal: true, ignoreBOM: false }).decode(bytes);
  } catch {
    throw new DurableControlError("Partner manifest is not valid UTF-8", "invalid_partner_manifest", 422);
  }
  let parsed: unknown;
  try {
    parsed = JSON.parse(decoded);
  } catch {
    throw new DurableControlError("Partner manifest is not valid JSON", "invalid_partner_manifest", 422);
  }
  assertNoRawCoordinatesInValue(parsed);
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
    throw new DurableControlError("Partner manifest must be a JSON object", "invalid_partner_manifest", 422);
  }
  const obj = parsed as Record<string, unknown>;
  if (obj.schema !== "dev.lupine.partner-eval-manifest/v1") {
    throw new DurableControlError(
      "Partner manifest must declare schema 'dev.lupine.partner-eval-manifest/v1'",
      "invalid_partner_manifest",
      422,
    );
  }
  if (typeof obj.study_id !== "string" || !obj.study_id.trim() || typeof obj.policy_id !== "string" || !obj.policy_id.trim()) {
    throw new DurableControlError("Partner manifest requires non-empty study_id and policy_id", "invalid_partner_manifest", 422);
  }
  const act = obj.act_threshold;
  const abstain = obj.abstain_threshold;
  if (
    typeof act !== "number" ||
    typeof abstain !== "number" ||
    !Number.isFinite(act) ||
    !Number.isFinite(abstain) ||
    act < 0 ||
    abstain > 1 ||
    act > abstain
  ) {
    throw new DurableControlError(
      "Partner manifest requires finite thresholds 0 <= act_threshold <= abstain_threshold <= 1",
      "invalid_partner_manifest",
      422,
    );
  }
  if (!Array.isArray(obj.records) || obj.records.length === 0) {
    throw new DurableControlError("Partner manifest requires at least one record commitment", "invalid_partner_manifest", 422);
  }
  const seenIds = new Set<string>();
  const records: PartnerEvalManifestRecord[] = [];
  for (let i = 0; i < obj.records.length; i += 1) {
    const rec = obj.records[i] as Record<string, unknown> | null;
    if (!rec || typeof rec !== "object" || Array.isArray(rec)) {
      throw new DurableControlError(`Invalid partner record at index ${i}`, "invalid_partner_manifest", 422);
    }
    const recordId = typeof rec.record_id === "string" ? rec.record_id.trim() : "";
    const domain = typeof rec.domain === "string" ? rec.domain.trim() : "";
    const family = typeof rec.parent_family_id === "string" ? rec.parent_family_id.trim() : "";
    const rawSha = rec.raw_coordinates_sha256;
    if (!recordId || !domain || !family || !isLowerHex64(rawSha)) {
      throw new DurableControlError(
        `Partner record at index ${i} requires record_id, domain, parent_family_id, and 64-hex raw_coordinates_sha256`,
        "invalid_partner_manifest",
        422,
      );
    }
    if (seenIds.has(recordId)) {
      throw new DurableControlError(`Duplicate partner record_id '${recordId}'`, "invalid_partner_manifest", 422);
    }
    seenIds.add(recordId);
    records.push({
      record_id: recordId,
      domain,
      parent_family_id: family,
      raw_coordinates_sha256: rawSha,
    });
  }
  return {
    schema: "dev.lupine.partner-eval-manifest/v1",
    study_id: obj.study_id.trim(),
    policy_id: obj.policy_id.trim(),
    act_threshold: act,
    abstain_threshold: abstain,
    records,
  };
}

function validateRadialSimulationInputCsv(bytes: Uint8Array, parts: DurablePartDefinitionInput[]): void {
  let text: string;
  try {
    text = new TextDecoder("utf-8", { fatal: true, ignoreBOM: false }).decode(bytes);
  } catch {
    throw new DurableControlError("Simulation input CSV is not valid UTF-8", "invalid_simulation_input", 422);
  }
  const lines = text.split(/\r?\n/).filter((l) => l.trim().length > 0);
  if (lines.length < 2) {
    throw new DurableControlError("Simulation input CSV requires header and at least one configuration row", "invalid_simulation_input", 422);
  }
  const headers = lines[0].split(",").map((h) => h.trim());
  const required = [
    "config_id",
    "mass_ev_fs2_per_ang2",
    "r0_angstrom",
    "v0_angstrom_per_fs",
    "dt_fs",
    "steps",
    "epsilon_ev",
    "sigma_angstrom",
  ];
  for (const col of required) {
    if (!headers.includes(col)) {
      throw new DurableControlError(`Simulation input CSV missing column '${col}'`, "invalid_simulation_input", 422);
    }
  }
  const idx = Object.fromEntries(required.map((c) => [c, headers.indexOf(c)])) as Record<string, number>;
  const rowCount = lines.length - 1;
  for (let i = 1; i < lines.length; i += 1) {
    const cols = lines[i].split(",").map((c) => c.trim());
    if (cols.length < headers.length || !cols[idx.config_id]) {
      throw new DurableControlError(`Malformed simulation CSV row ${i}`, "invalid_simulation_input", 422);
    }
    const mass = Number(cols[idx.mass_ev_fs2_per_ang2]);
    const r0 = Number(cols[idx.r0_angstrom]);
    const v0 = Number(cols[idx.v0_angstrom_per_fs]);
    const dt = Number(cols[idx.dt_fs]);
    const steps = Number(cols[idx.steps]);
    const eps = Number(cols[idx.epsilon_ev]);
    const sigma = Number(cols[idx.sigma_angstrom]);
    if (
      !Number.isFinite(mass) || mass <= 0 ||
      !Number.isFinite(r0) || r0 <= 0 ||
      !Number.isFinite(v0) ||
      !Number.isFinite(dt) || dt <= 0 ||
      !Number.isInteger(steps) || steps < 1 || steps > 100_000 ||
      !Number.isFinite(eps) || eps <= 0 ||
      !Number.isFinite(sigma) || sigma <= 0
    ) {
      throw new DurableControlError(`Invalid physical parameters at simulation CSV row ${i}`, "invalid_simulation_input", 422);
    }
  }
  for (const part of parts) {
    if (part.end_row > rowCount) {
      throw new DurableControlError(
        `Part '${part.part_id}' end_row ${part.end_row} exceeds ${rowCount} simulation configurations`,
        "invalid_spec",
        400,
      );
    }
  }
}

interface MlipRefusalInputRow {
  structure_id: string;
  family: string;
  n_atoms: number;
  bulk_per_atom_ev: number;
  min_local_ev: number;
  saddle_local_ev: number;
  d0: number;
  d1: number;
  d2: number;
  d3: number;
  w00: number;
  w01: number;
  w02: number;
  w03: number;
  w11: number;
  w12: number;
  w13: number;
  w22: number;
  w23: number;
  w33: number;
  tau_shifted: number;
}

function parseAndValidateMlipRefusalInputCsv(
  bytes: Uint8Array,
  parts?: DurablePartDefinitionInput[],
): MlipRefusalInputRow[] {
  let text: string;
  try {
    text = new TextDecoder("utf-8", { fatal: true, ignoreBOM: false }).decode(bytes);
  } catch {
    throw new DurableControlError("MLIP refusal input CSV is not valid UTF-8", "invalid_mlip_refusal_input", 422);
  }
  const lines = text.split(/\r?\n/).filter((l) => l.trim().length > 0);
  if (lines.length < 2) {
    throw new DurableControlError(
      "MLIP refusal input CSV requires header and at least one structure row",
      "invalid_mlip_refusal_input",
      422,
    );
  }
  const headers = lines[0].split(",").map((h) => h.trim());
  const required = [
    "structure_id",
    "family",
    "n_atoms",
    "bulk_per_atom_ev",
    "min_local_ev",
    "saddle_local_ev",
    "d0",
    "d1",
    "d2",
    "d3",
    "w00",
    "w01",
    "w02",
    "w03",
    "w11",
    "w12",
    "w13",
    "w22",
    "w23",
    "w33",
    "tau_shifted",
  ];
  for (const col of required) {
    if (!headers.includes(col)) {
      throw new DurableControlError(
        `MLIP refusal input CSV missing column '${col}'`,
        "invalid_mlip_refusal_input",
        422,
      );
    }
  }
  const idx = Object.fromEntries(required.map((c) => [c, headers.indexOf(c)])) as Record<string, number>;
  const rows: MlipRefusalInputRow[] = [];
  for (let i = 1; i < lines.length; i += 1) {
    const cols = lines[i].split(",").map((c) => c.trim());
    if (cols.length < headers.length || !cols[idx.structure_id] || !cols[idx.family]) {
      throw new DurableControlError(`Malformed MLIP refusal CSV row ${i}`, "invalid_mlip_refusal_input", 422);
    }
    const nAtoms = Number(cols[idx.n_atoms]);
    const bulk = Number(cols[idx.bulk_per_atom_ev]);
    const minLoc = Number(cols[idx.min_local_ev]);
    const sadLoc = Number(cols[idx.saddle_local_ev]);
    const d0 = Number(cols[idx.d0]);
    const d1 = Number(cols[idx.d1]);
    const d2 = Number(cols[idx.d2]);
    const d3 = Number(cols[idx.d3]);
    const w00 = Number(cols[idx.w00]);
    const w01 = Number(cols[idx.w01]);
    const w02 = Number(cols[idx.w02]);
    const w03 = Number(cols[idx.w03]);
    const w11 = Number(cols[idx.w11]);
    const w12 = Number(cols[idx.w12]);
    const w13 = Number(cols[idx.w13]);
    const w22 = Number(cols[idx.w22]);
    const w23 = Number(cols[idx.w23]);
    const w33 = Number(cols[idx.w33]);
    const tau = Number(cols[idx.tau_shifted]);
    const floats = [bulk, minLoc, sadLoc, d0, d1, d2, d3, w00, w01, w02, w03, w11, w12, w13, w22, w23, w33, tau];
    if (
      !Number.isInteger(nAtoms) ||
      nAtoms < 1 ||
      nAtoms > 1_000_000 ||
      floats.some((v) => !Number.isFinite(v)) ||
      w00 <= 0 ||
      w11 <= 0 ||
      w22 <= 0 ||
      w33 <= 0 ||
      tau <= 0
    ) {
      throw new DurableControlError(
        `Invalid physical or whitening parameters at MLIP refusal CSV row ${i}`,
        "invalid_mlip_refusal_input",
        422,
      );
    }
    rows.push({
      structure_id: cols[idx.structure_id],
      family: cols[idx.family],
      n_atoms: nAtoms,
      bulk_per_atom_ev: bulk,
      min_local_ev: minLoc,
      saddle_local_ev: sadLoc,
      d0,
      d1,
      d2,
      d3,
      w00,
      w01,
      w02,
      w03,
      w11,
      w12,
      w13,
      w22,
      w23,
      w33,
      tau_shifted: tau,
    });
  }
  if (parts) {
    for (const part of parts) {
      if (part.end_row > rows.length) {
        throw new DurableControlError(
          `Part '${part.part_id}' end_row ${part.end_row} exceeds ${rows.length} MLIP refusal rows`,
          "invalid_spec",
          400,
        );
      }
    }
  }
  return rows;
}

function evaluateMlipRefusalRowExact(row: MlipRefusalInputRow): [number, number, number, number] {
  const eBulk = row.n_atoms * row.bulk_per_atom_ev;
  const eMinTot = eBulk + row.min_local_ev;
  const eSaddleTot = eBulk + row.saddle_local_ev;
  const barrierFp64Ev = eSaddleTot - eMinTot;
  const barrierFp64MevRaw = barrierFp64Ev * 1000.0;
  const barrierFp64Mev = barrierFp64MevRaw + 0.0;

  const eMinF32 = Math.fround(eMinTot);
  const eSaddleF32 = Math.fround(eSaddleTot);
  const barrierFp32Ev = Math.fround(eSaddleF32 - eMinF32);
  const barrierFp32Mev = barrierFp32Ev * 1000.0;
  const fp32ReadoutErrorMev = Math.abs(barrierFp32Mev - barrierFp64Mev);

  const z0 = ((row.w00 * row.d0 + row.w01 * row.d1) + row.w02 * row.d2) + row.w03 * row.d3;
  const z1 = (row.w11 * row.d1 + row.w12 * row.d2) + row.w13 * row.d3;
  const z2 = row.w22 * row.d2 + row.w23 * row.d3;
  const z3 = row.w33 * row.d3;
  const normSq = ((z0 * z0 + z1 * z1) + z2 * z2) + z3 * z3;
  const mahalanobisD = Math.sqrt(normSq);

  const isRefused = mahalanobisD > row.tau_shifted;
  const certifiedBarrierMev = isRefused ? 0.0 : barrierFp64Mev;
  const refusedFlag = isRefused ? 1.0 : 0.0;
  return [certifiedBarrierMev, mahalanobisD, fp32ReadoutErrorMev, refusedFlag];
}

interface ErrorGeometryInputRow {
  cell_id: string;
  element: string;
  atoms_per_conv: number;
  a0_angstrom: number;
  supercell_k: number;
  coh_ev_per_atom: number;
  strain_delta: number;
  ref_c11_gpa: number;
  ref_c12_gpa: number;
  ref_c44_gpa: number;
  pred_c11_gpa: number;
  pred_c12_gpa: number;
  pred_c44_gpa: number;
}

const EV_PER_A3_TO_GPA = 160.2176634;

function parseAndValidateErrorGeometryInputCsv(
  bytes: Uint8Array,
  parts?: DurablePartDefinitionInput[],
): ErrorGeometryInputRow[] {
  let text: string;
  try {
    text = new TextDecoder("utf-8", { fatal: true, ignoreBOM: false }).decode(bytes);
  } catch {
    throw new DurableControlError("Error geometry CSV is not valid UTF-8", "invalid_error_geometry_input", 422);
  }
  const lines = text
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter((l) => l.length > 0);
  if (lines.length < 2) {
    throw new DurableControlError(
      "Error geometry CSV requires header and at least one cell row",
      "invalid_error_geometry_input",
      422,
    );
  }
  const headers = lines[0].split(",").map((h) => h.trim());
  const idx = (name: string): number => {
    const i = headers.indexOf(name);
    if (i < 0) {
      throw new DurableControlError(
        `Missing '${name}' column in Error geometry CSV`,
        "invalid_error_geometry_input",
        422,
      );
    }
    return i;
  };
  const iId = idx("cell_id");
  const iEl = idx("element");
  const iStruct = idx("structure");
  const iMod = idx("model_id");
  const iA0 = idx("a0_angstrom");
  const iK = idx("supercell_k");
  const iCoh = idx("coh_ev_per_atom");
  const iDelta = idx("strain_delta");
  const iR11 = idx("ref_c11_gpa");
  const iR12 = idx("ref_c12_gpa");
  const iR44 = idx("ref_c44_gpa");
  const iP11 = idx("pred_c11_gpa");
  const iP12 = idx("pred_c12_gpa");
  const iP44 = idx("pred_c44_gpa");
  const maxCol = Math.max(iId, iEl, iStruct, iMod, iA0, iK, iCoh, iDelta, iR11, iR12, iR44, iP11, iP12, iP44);

  const rows: ErrorGeometryInputRow[] = [];
  for (let r = 1; r < lines.length; r += 1) {
    const cols = lines[r].split(",").map((c) => c.trim());
    if (cols.length <= maxCol) {
      throw new DurableControlError(
        `Malformed Error geometry CSV row at data line ${r}`,
        "invalid_error_geometry_input",
        422,
      );
    }
    const cellId = cols[iId];
    const element = cols[iEl];
    const structStr = cols[iStruct].toLowerCase();
    const modelId = cols[iMod];
    if (!cellId || !element || !modelId || (structStr !== "fcc" && structStr !== "bcc")) {
      throw new DurableControlError(
        `Invalid structure or identifier at Error geometry CSV data line ${r}`,
        "invalid_error_geometry_input",
        422,
      );
    }
    const atomsPerConv = structStr === "fcc" ? 4.0 : 2.0;
    const a0 = Number(cols[iA0]);
    const kInt = Number(cols[iK]);
    const coh = Number(cols[iCoh]);
    const delta = Number(cols[iDelta]);
    const r11 = Number(cols[iR11]);
    const r12 = Number(cols[iR12]);
    const r44 = Number(cols[iR44]);
    const p11 = Number(cols[iP11]);
    const p12 = Number(cols[iP12]);
    const p44 = Number(cols[iP44]);
    if (
      ![a0, coh, delta, r11, r12, r44, p11, p12, p44].every(Number.isFinite) ||
      !Number.isInteger(kInt) ||
      kInt < 1 ||
      kInt > 64 ||
      a0 <= 0 ||
      delta <= 0 ||
      delta > 0.1 ||
      r11 <= 0 ||
      r44 <= 0
    ) {
      throw new DurableControlError(
        `Out-of-range physical parameters at Error geometry CSV data line ${r}`,
        "invalid_error_geometry_input",
        422,
      );
    }
    rows.push({
      cell_id: cellId,
      element,
      atoms_per_conv: atomsPerConv,
      a0_angstrom: a0,
      supercell_k: kInt,
      coh_ev_per_atom: coh,
      strain_delta: delta,
      ref_c11_gpa: r11,
      ref_c12_gpa: r12,
      ref_c44_gpa: r44,
      pred_c11_gpa: p11,
      pred_c12_gpa: p12,
      pred_c44_gpa: p44,
    });
  }
  if (parts) {
    for (const part of parts) {
      if (part.end_row > rows.length) {
        throw new DurableControlError(
          `Part '${part.part_id}' end_row ${part.end_row} exceeds ${rows.length} Error geometry rows`,
          "invalid_spec",
          400,
        );
      }
    }
  }
  return rows;
}

function evaluateErrorGeometryRowExact(row: ErrorGeometryInputRow): [number, number, number, number] {
  const k = row.supercell_k;
  const k2 = k * k;
  const k3 = k2 * k;
  const nAtoms = row.atoms_per_conv * k3;
  const a2 = row.a0_angstrom * row.a0_angstrom;
  const a3 = a2 * row.a0_angstrom;
  const v0 = a3 * k3;
  const e0 = nAtoms * row.coh_ev_per_atom;
  const d2 = row.strain_delta * row.strain_delta;
  const v0D2 = v0 * d2;

  const kPred = (row.pred_c11_gpa + 2.0 * row.pred_c12_gpa) / 3.0;
  const tdPred = row.pred_c11_gpa - row.pred_c12_gpa;
  const kRef = (row.ref_c11_gpa + 2.0 * row.ref_c12_gpa) / 3.0;
  const cpRef = (row.ref_c11_gpa - row.ref_c12_gpa) * 0.5;

  const deIso = ((kPred * 4.5) / EV_PER_A3_TO_GPA) * v0D2;
  const deVc = ((tdPred * 3.0) / EV_PER_A3_TO_GPA) * v0D2;
  const deSh = ((row.pred_c44_gpa * 2.0) / EV_PER_A3_TO_GPA) * v0D2;

  const eIso = e0 + deIso;
  const eVc = e0 + deVc;
  const eSh = e0 + deSh;

  const den9 = v0D2 * 9.0;
  const den6 = v0D2 * 6.0;
  const den4 = v0D2 * 4.0;

  const twoE0 = e0 * 2.0;
  const numIso64 = (eIso - twoE0) + eIso;
  const numVc64 = (eVc - twoE0) + eVc;
  const numSh64 = (eSh - twoE0) + eSh;

  const k64 = (numIso64 / den9) * EV_PER_A3_TO_GPA;
  const td64 = (numVc64 / den6) * EV_PER_A3_TO_GPA;
  const c4464 = (numSh64 / den4) * EV_PER_A3_TO_GPA;
  const threeK64 = k64 * 3.0;
  const twoTd64 = td64 * 2.0;
  const c1164 = (threeK64 + twoTd64) / 3.0;
  const c1264 = (threeK64 - td64) / 3.0;
  const cp64 = td64 * 0.5;

  const out0 = ((Math.abs(c1164 - row.ref_c11_gpa) + Math.abs(c1264 - row.ref_c12_gpa)) + Math.abs(c4464 - row.ref_c44_gpa)) / 3.0;

  const e0Q = Math.fround(e0);
  const eIsoQ = Math.fround(eIso);
  const eVcQ = Math.fround(eVc);
  const eShQ = Math.fround(eSh);
  const twoE0Q = e0Q * 2.0;
  const numIso32 = (eIsoQ - twoE0Q) + eIsoQ;
  const numVc32 = (eVcQ - twoE0Q) + eVcQ;
  const numSh32 = (eShQ - twoE0Q) + eShQ;
  const k32 = (numIso32 / den9) * EV_PER_A3_TO_GPA;
  const td32 = (numVc32 / den6) * EV_PER_A3_TO_GPA;
  const c4432 = (numSh32 / den4) * EV_PER_A3_TO_GPA;
  const threeK32 = k32 * 3.0;
  const twoTd32 = td32 * 2.0;
  const c1132 = (threeK32 + twoTd32) / 3.0;
  const c1232 = (threeK32 - td32) / 3.0;

  const d11 = Math.abs(c1132 - c1164);
  const d12 = Math.abs(c1232 - c1264);
  const d44 = Math.abs(c4432 - c4464);
  const m1 = d11 >= d12 ? d11 : d12;
  const out1 = m1 >= d44 ? m1 : d44;

  const minKCp = k64 <= cp64 ? k64 : cp64;
  const out2 = minKCp <= c4464 ? minKCp : c4464;

  const dk = k64 - kRef;
  const dcp = cp64 - cpRef;
  const dc44 = c4464 - row.ref_c44_gpa;
  const sqSum = ((dk * dk) + (dcp * dcp)) + (dc44 * dc44);
  const rawNorm = Math.sqrt(sqSum);
  const out3 = out2 > 0.0 ? rawNorm : 0.0;

  return [out0, out1, out2, out3];
}

interface TrajectoryArchiveArtifactSpec {
  artifact_id: string;
  expected_bytes: number;
  expected_sha256: string;
}

interface TrajectoryArchiveManifest {
  schema: "dev.lupine.trajectory-stage-manifest/v1";
  study_id: string;
  artifacts: TrajectoryArchiveArtifactSpec[];
}

function parseAndValidateTrajectoryArchiveManifest(
  bytes: Uint8Array,
  parts?: DurablePartDefinitionInput[],
): TrajectoryArchiveManifest {
  let decoded: string;
  try {
    decoded = new TextDecoder("utf-8", { fatal: true, ignoreBOM: false }).decode(bytes);
  } catch {
    throw new DurableControlError("Trajectory manifest is not valid UTF-8", "invalid_trajectory_manifest", 422);
  }
  let parsed: unknown;
  try {
    parsed = JSON.parse(decoded);
  } catch {
    throw new DurableControlError("Trajectory manifest is not valid JSON", "invalid_trajectory_manifest", 422);
  }
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
    throw new DurableControlError("Trajectory manifest must be a JSON object", "invalid_trajectory_manifest", 422);
  }
  const obj = parsed as Record<string, unknown>;
  if (obj.schema !== "dev.lupine.trajectory-stage-manifest/v1") {
    throw new DurableControlError(
      "Trajectory manifest must declare schema 'dev.lupine.trajectory-stage-manifest/v1'",
      "invalid_trajectory_manifest",
      422,
    );
  }
  const studyId = typeof obj.study_id === "string" ? obj.study_id.trim() : "";
  if (!studyId || !Array.isArray(obj.artifacts) || obj.artifacts.length === 0) {
    throw new DurableControlError(
      "Trajectory manifest requires non-empty study_id and artifacts array",
      "invalid_trajectory_manifest",
      422,
    );
  }
  const seen = new Set<string>();
  const artifacts: TrajectoryArchiveArtifactSpec[] = [];
  for (let i = 0; i < obj.artifacts.length; i += 1) {
    const item = obj.artifacts[i] as Record<string, unknown> | null;
    if (!item || typeof item !== "object" || Array.isArray(item)) {
      throw new DurableControlError(`Invalid trajectory artifact at index ${i}`, "invalid_trajectory_manifest", 422);
    }
    const artifactId = typeof item.artifact_id === "string" ? item.artifact_id.trim() : "";
    const expBytes = item.expected_bytes;
    const expSha = item.expected_sha256;
    if (
      !artifactId ||
      typeof expBytes !== "number" ||
      !Number.isInteger(expBytes) ||
      expBytes < 1 ||
      expBytes > 536_870_912 ||
      !isLowerHex64(expSha)
    ) {
      throw new DurableControlError(
        `Trajectory artifact at index ${i} requires artifact_id, expected_bytes (1..=536870912), and 64-hex expected_sha256`,
        "invalid_trajectory_manifest",
        422,
      );
    }
    if (seen.has(artifactId)) {
      throw new DurableControlError(`Duplicate trajectory artifact_id '${artifactId}'`, "invalid_trajectory_manifest", 422);
    }
    seen.add(artifactId);
    artifacts.push({
      artifact_id: artifactId,
      expected_bytes: expBytes,
      expected_sha256: expSha,
    });
  }
  if (parts) {
    for (const part of parts) {
      if (part.end_row - part.start_row !== 1 || part.end_row > artifacts.length) {
        throw new DurableControlError(
          `Trajectory archive part '${part.part_id}' must map to exactly 1 artifact row within 0..${artifacts.length}`,
          "invalid_spec",
          400,
        );
      }
    }
  }
  return {
    schema: "dev.lupine.trajectory-stage-manifest/v1",
    study_id: studyId,
    artifacts,
  };
}

function validateTrajectoryPartMetadata(
  part: Pick<DurablePartRecord, "part_id" | "start_row" | "end_row">,
  actualByteLength: number,
  actualSha256: string,
  pinnedInputBytes: Uint8Array | null | undefined,
): void {
  if (!pinnedInputBytes) {
    throw new DurableControlError("Trajectory archive verification requires pinned manifest", "missing_input_object", 502);
  }
  const manifest = parseAndValidateTrajectoryArchiveManifest(pinnedInputBytes);
  if (part.end_row - part.start_row !== 1 || part.start_row >= manifest.artifacts.length) {
    throw new DurableControlError(`Invalid trajectory row slice for part '${part.part_id}'`, "invalid_spec", 422);
  }
  const expected = manifest.artifacts[part.start_row];
  if (actualByteLength !== expected.expected_bytes) {
    throw new DurableControlError(
      `Trajectory artifact '${expected.artifact_id}' expected ${expected.expected_bytes} bytes, got ${actualByteLength}`,
      "unexpected_byte_length",
      422,
    );
  }
  if (actualSha256 !== expected.expected_sha256) {
    throw new DurableControlError(
      `Trajectory artifact '${expected.artifact_id}' SHA-256 mismatch: expected ${expected.expected_sha256}, got ${actualSha256}`,
      "trajectory_digest_mismatch",
      422,
    );
  }
}

interface SimulatorComparisonManifestRecord {
  comparison_id: string;
  simulator: string;
  problem_profile: string;
  atom_count: number;
  initial_structure_commitment_sha256: string;
}

interface SimulatorComparisonManifest {
  schema: "dev.lupine.simulator-comparison-manifest/v1";
  records: SimulatorComparisonManifestRecord[];
}

function parseAndValidateSimulatorComparisonManifest(
  bytes: Uint8Array,
  parts?: DurablePartDefinitionInput[],
): SimulatorComparisonManifest {
  let decoded: string;
  try {
    decoded = new TextDecoder("utf-8", { fatal: true, ignoreBOM: false }).decode(bytes);
  } catch {
    throw new DurableControlError("Simulator comparison manifest is not valid UTF-8", "invalid_simulator_manifest", 422);
  }
  let parsed: unknown;
  try {
    parsed = JSON.parse(decoded);
  } catch {
    throw new DurableControlError("Simulator comparison manifest is not valid JSON", "invalid_simulator_manifest", 422);
  }
  assertNoRawCoordinatesInValue(parsed);
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
    throw new DurableControlError("Simulator comparison manifest must be a JSON object", "invalid_simulator_manifest", 422);
  }
  const obj = parsed as Record<string, unknown>;
  if (obj.schema !== "dev.lupine.simulator-comparison-manifest/v1" || !Array.isArray(obj.records) || obj.records.length === 0) {
    throw new DurableControlError(
      "Simulator comparison manifest must declare schema 'dev.lupine.simulator-comparison-manifest/v1' and non-empty records",
      "invalid_simulator_manifest",
      422,
    );
  }
  const records: SimulatorComparisonManifestRecord[] = [];
  for (let i = 0; i < obj.records.length; i += 1) {
    const rec = obj.records[i] as Record<string, unknown> | null;
    if (!rec || typeof rec !== "object" || Array.isArray(rec)) {
      throw new DurableControlError(`Invalid simulator comparison record at index ${i}`, "invalid_simulator_manifest", 422);
    }
    const cid = typeof rec.comparison_id === "string" ? rec.comparison_id.trim() : "";
    const sim = typeof rec.simulator === "string" ? rec.simulator.trim() : "";
    const prof = typeof rec.problem_profile === "string" ? rec.problem_profile.trim() : "";
    const atoms = rec.atom_count;
    const initSha = rec.initial_structure_commitment_sha256;
    if (
      !cid ||
      !sim ||
      !prof ||
      typeof atoms !== "number" ||
      !Number.isInteger(atoms) ||
      atoms < 1 ||
      !isLowerHex64(initSha)
    ) {
      throw new DurableControlError(
        `Simulator comparison manifest record ${i} failed schema validation`,
        "invalid_simulator_manifest",
        422,
      );
    }
    records.push({
      comparison_id: cid,
      simulator: sim,
      problem_profile: prof,
      atom_count: atoms,
      initial_structure_commitment_sha256: initSha,
    });
  }
  if (parts) {
    for (const part of parts) {
      if (part.end_row - part.start_row !== 1 || part.end_row > records.length) {
        throw new DurableControlError(
          `Simulator comparison part '${part.part_id}' must map to 1 comparison record within 0..${records.length}`,
          "invalid_spec",
          400,
        );
      }
    }
  }
  return {
    schema: "dev.lupine.simulator-comparison-manifest/v1",
    records,
  };
}

function validateSimulatorComparisonArm(
  armRaw: unknown,
  expectedMode: "passive" | "active",
  expectedInitSha: string,
): { framesCount: number; interventionsCount: number } {
  if (!armRaw || typeof armRaw !== "object" || Array.isArray(armRaw)) {
    throw new DurableControlError(`Missing '${expectedMode}_run' object`, "invalid_simulator_comparison", 422);
  }
  const arm = armRaw as Record<string, unknown>;
  if (
    arm.mode !== expectedMode ||
    typeof arm.converged_or_stable !== "boolean" ||
    typeof arm.steps_executed !== "number" ||
    !Number.isInteger(arm.steps_executed) ||
    arm.steps_executed < 0 ||
    typeof arm.final_primary_metric !== "number" ||
    !Number.isFinite(arm.final_primary_metric) ||
    typeof arm.peak_t4_step_erasure_mev !== "number" ||
    !Number.isFinite(arm.peak_t4_step_erasure_mev) ||
    arm.peak_t4_step_erasure_mev < 0 ||
    typeof arm.t4_erased_step_count !== "number" ||
    !Number.isInteger(arm.t4_erased_step_count) ||
    arm.t4_erased_step_count < 0 ||
    typeof arm.cumulative_work_defect_mev !== "number" ||
    !Number.isFinite(arm.cumulative_work_defect_mev) ||
    arm.cumulative_work_defect_mev < 0 ||
    typeof arm.min_pair_distance_a !== "number" ||
    !Number.isFinite(arm.min_pair_distance_a) ||
    arm.min_pair_distance_a <= 0 ||
    !isLowerHex64(arm.final_structure_commitment_sha256) ||
    !Array.isArray(arm.frames) ||
    arm.frames.length < 2
  ) {
    throw new DurableControlError(
      `Simulator '${expectedMode}_run' failed header or trajectory frame count validation`,
      "invalid_simulator_comparison",
      422,
    );
  }
  for (let i = 0; i < arm.frames.length; i += 1) {
    const f = arm.frames[i] as Record<string, unknown> | null;
    if (
      !f ||
      typeof f !== "object" ||
      typeof f.step !== "number" ||
      !Number.isInteger(f.step) ||
      f.step < 0 ||
      typeof f.total_energy_ev !== "number" ||
      !Number.isFinite(f.total_energy_ev) ||
      typeof f.t4_erasure_mev !== "number" ||
      !Number.isFinite(f.t4_erasure_mev) ||
      f.t4_erasure_mev < 0 ||
      typeof f.f_max_ev_per_a !== "number" ||
      !Number.isFinite(f.f_max_ev_per_a) ||
      f.f_max_ev_per_a < 0 ||
      typeof f.r_min_a !== "number" ||
      !Number.isFinite(f.r_min_a) ||
      f.r_min_a <= 0 ||
      !isLowerHex64(f.structure_commitment_sha256)
    ) {
      throw new DurableControlError(
        `Invalid frame ${i} in '${expectedMode}_run'`,
        "invalid_simulator_comparison",
        422,
      );
    }
    if (i === 0 && f.structure_commitment_sha256 !== expectedInitSha) {
      throw new DurableControlError(
        `Initial frame commitment in '${expectedMode}_run' does not match initial_structure_commitment_sha256`,
        "initial_state_commitment_mismatch",
        422,
      );
    }
  }
  let interventionsCount = 0;
  if (expectedMode === "active") {
    if (!Array.isArray(arm.interventions)) {
      throw new DurableControlError("active_run must contain an interventions array", "invalid_simulator_comparison", 422);
    }
    for (let i = 0; i < arm.interventions.length; i += 1) {
      const iv = arm.interventions[i] as Record<string, unknown> | null;
      if (
        !iv ||
        typeof iv !== "object" ||
        typeof iv.step !== "number" ||
        !Number.isInteger(iv.step) ||
        iv.step < 0 ||
        typeof iv.kind !== "string" ||
        !iv.kind.trim() ||
        typeof iv.taxonomy !== "string" ||
        !iv.taxonomy.trim()
      ) {
        throw new DurableControlError(`Invalid intervention ${i} in active_run`, "invalid_simulator_comparison", 422);
      }
    }
    interventionsCount = arm.interventions.length;
  }
  return { framesCount: arm.frames.length, interventionsCount };
}

function validateTaskInputPayload(
  allowlisted: AllowlistedDurableTask,
  spec: DurableExperimentSpecInput,
  inputBytes: Uint8Array,
): void {
  if (allowlisted.task_id === "bounded-simulation-batch@v1") {
    validateRadialSimulationInputCsv(inputBytes, spec.parts);
  } else if (allowlisted.task_id === "mlip-refusal-audit@v1") {
    parseAndValidateMlipRefusalInputCsv(inputBytes, spec.parts);
  } else if (allowlisted.task_id === "error-geometry-audit@v1") {
    parseAndValidateErrorGeometryInputCsv(inputBytes, spec.parts);
  } else if (allowlisted.task_id === "trajectory-archive-stage@v1") {
    parseAndValidateTrajectoryArchiveManifest(inputBytes, spec.parts);
  } else if (allowlisted.task_id === "simulator-comparison-audit@v1") {
    parseAndValidateSimulatorComparisonManifest(inputBytes, spec.parts);
  } else if (allowlisted.task_id === "partner-summary-evaluation@v1") {
    const manifest = parseAndValidatePartnerManifest(inputBytes);
    for (const part of spec.parts) {
      if (part.end_row > manifest.records.length) {
        throw new DurableControlError(
          `Part '${part.part_id}' end_row ${part.end_row} exceeds ${manifest.records.length} partner records`,
          "invalid_spec",
          400,
        );
      }
    }
  }
}

async function validateDurablePartPayloadBytes(
  allowlisted: AllowlistedDurableTask | undefined,
  part: Pick<DurablePartRecord, "part_id" | "start_row" | "end_row" | "expected_bytes">,
  bytes: Uint8Array,
  pinnedInputBytes?: Uint8Array | null,
): Promise<void> {
  if (!allowlisted || allowlisted.bytes_per_row !== null) {
    if (bytes.byteLength !== part.expected_bytes) {
      throw new DurableControlError(
        `Expected ${part.expected_bytes} packed bytes for part '${part.part_id}', got ${bytes.byteLength}`,
        "unexpected_byte_length",
        422,
      );
    }
    if (allowlisted?.task_id === "bounded-simulation-batch@v1") {
      const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
      for (let offset = 0; offset < bytes.byteLength; offset += 32) {
        const finalR = view.getFloat64(offset, true);
        const finalV = view.getFloat64(offset + 8, true);
        const e0 = view.getFloat64(offset + 16, true);
        const drift = view.getFloat64(offset + 24, true);
        if (
          !Number.isFinite(finalR) ||
          finalR <= 0 ||
          !Number.isFinite(finalV) ||
          !Number.isFinite(e0) ||
          !Number.isFinite(drift)
        ) {
          throw new DurableControlError(
            `Non-finite or non-positive radial trajectory value in part '${part.part_id}'`,
            "invalid_simulation_payload",
            422,
          );
        }
      }
    } else if (allowlisted?.task_id === "mlip-refusal-audit@v1") {
      const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
      const expectedRows = pinnedInputBytes ? parseAndValidateMlipRefusalInputCsv(pinnedInputBytes) : null;
      const expectedView = new DataView(new ArrayBuffer(32));
      for (let localIdx = 0; localIdx * 32 < bytes.byteLength; localIdx += 1) {
        const offset = localIdx * 32;
        const certBar = view.getFloat64(offset, true);
        const mahaD = view.getFloat64(offset + 8, true);
        const fp32Err = view.getFloat64(offset + 16, true);
        const refFlag = view.getFloat64(offset + 24, true);
        if (
          !Number.isFinite(certBar) ||
          !Number.isFinite(mahaD) ||
          mahaD < 0 ||
          !Number.isFinite(fp32Err) ||
          fp32Err < 0 ||
          (refFlag !== 0.0 && refFlag !== 1.0)
        ) {
          throw new DurableControlError(
            `Malformed MLIP refusal <dddd values in part '${part.part_id}'`,
            "invalid_mlip_refusal_payload",
            422,
          );
        }
        if (refFlag === 1.0 && !Object.is(certBar, 0.0)) {
          throw new DurableControlError(
            `Causal refusal zero-leakage violation in part '${part.part_id}': refused structure emitted non-zero barrier`,
            "refused_barrier_leakage",
            422,
          );
        }
        if (expectedRows) {
          const globalIdx = part.start_row + localIdx;
          if (globalIdx >= expectedRows.length) {
            throw new DurableControlError(
              `Part '${part.part_id}' row ${globalIdx} exceeds input row count`,
              "invalid_mlip_refusal_payload",
              422,
            );
          }
          const [expBar, expD, expErr, expRef] = evaluateMlipRefusalRowExact(expectedRows[globalIdx]);
          expectedView.setFloat64(0, expBar, true);
          expectedView.setFloat64(8, expD, true);
          expectedView.setFloat64(16, expErr, true);
          expectedView.setFloat64(24, expRef, true);
          for (let b = 0; b < 32; b += 1) {
            if (bytes[offset + b] !== expectedView.getUint8(b)) {
              throw new DurableControlError(
                `Bit-for-bit IEEE-754 replay mismatch in part '${part.part_id}' at row ${globalIdx} ('${expectedRows[globalIdx].structure_id}')`,
                "replay_mismatch",
                422,
              );
            }
          }
        }
      }
    } else if (allowlisted?.task_id === "error-geometry-audit@v1") {
      const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
      const expectedRows = pinnedInputBytes ? parseAndValidateErrorGeometryInputCsv(pinnedInputBytes) : null;
      const expectedView = new DataView(new ArrayBuffer(32));
      for (let localIdx = 0; localIdx * 32 < bytes.byteLength; localIdx += 1) {
        const offset = localIdx * 32;
        const fp64Mae = view.getFloat64(offset, true);
        const fp32T4 = view.getFloat64(offset + 8, true);
        const bornMin = view.getFloat64(offset + 16, true);
        const gatedNorm = view.getFloat64(offset + 24, true);
        if (
          !Number.isFinite(fp64Mae) ||
          fp64Mae < 0 ||
          !Number.isFinite(fp32T4) ||
          fp32T4 < 0 ||
          !Number.isFinite(bornMin) ||
          !Number.isFinite(gatedNorm) ||
          gatedNorm < 0
        ) {
          throw new DurableControlError(
            `Malformed Error geometry <dddd values in part '${part.part_id}'`,
            "invalid_error_geometry_payload",
            422,
          );
        }
        if (bornMin <= 0.0 && !Object.is(gatedNorm, 0.0)) {
          throw new DurableControlError(
            `Born-cone zero-leakage violation in part '${part.part_id}': mechanically unstable cell emitted non-zero gated residual`,
            "unstable_born_leakage",
            422,
          );
        }
        if (expectedRows) {
          const globalIdx = part.start_row + localIdx;
          if (globalIdx >= expectedRows.length) {
            throw new DurableControlError(
              `Part '${part.part_id}' row ${globalIdx} exceeds input row count`,
              "invalid_error_geometry_payload",
              422,
            );
          }
          const [expMae, expT4, expBorn, expGated] = evaluateErrorGeometryRowExact(expectedRows[globalIdx]);
          expectedView.setFloat64(0, expMae, true);
          expectedView.setFloat64(8, expT4, true);
          expectedView.setFloat64(16, expBorn, true);
          expectedView.setFloat64(24, expGated, true);
          for (let b = 0; b < 32; b += 1) {
            if (bytes[offset + b] !== expectedView.getUint8(b)) {
              throw new DurableControlError(
                `Bit-for-bit IEEE-754 replay mismatch in part '${part.part_id}' at row ${globalIdx} ('${expectedRows[globalIdx].cell_id}')`,
                "replay_mismatch",
                422,
              );
            }
          }
        }
      }
    }
    return;
  }

  const maxBytes = allowlisted.max_variable_part_bytes ?? 262_144;
  if (bytes.byteLength === 0 || bytes.byteLength > maxBytes) {
    throw new DurableControlError(
      `Variable summary payload for part '${part.part_id}' must be 1..=${maxBytes} bytes (got ${bytes.byteLength})`,
      "unexpected_byte_length",
      422,
    );
  }

  if (allowlisted.task_id === "trajectory-archive-stage@v1") {
    const actualSha = await sha256HexBytes(bytes);
    validateTrajectoryPartMetadata(part, bytes.byteLength, actualSha, pinnedInputBytes);
    return;
  }

  if (allowlisted.task_id === "simulator-comparison-audit@v1") {
    let text: string;
    try {
      text = new TextDecoder("utf-8", { fatal: true, ignoreBOM: false }).decode(bytes);
    } catch {
      throw new DurableControlError("Simulator comparison payload is not valid UTF-8", "invalid_simulator_comparison", 422);
    }
    let parsed: unknown;
    try {
      parsed = JSON.parse(text);
    } catch {
      throw new DurableControlError("Simulator comparison payload is not valid JSON", "invalid_simulator_comparison", 422);
    }
    assertNoRawCoordinatesInValue(parsed);
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
      throw new DurableControlError("Simulator comparison payload must be a JSON object", "invalid_simulator_comparison", 422);
    }
    const obj = parsed as Record<string, unknown>;
    const initSha = obj.initial_structure_commitment_sha256;
    if (
      obj.schema !== "dev.lupine.simulator-comparison/v1" ||
      obj.raw_coordinates_retained_on_site !== true ||
      typeof obj.comparison_id !== "string" ||
      !obj.comparison_id.trim() ||
      typeof obj.simulator !== "string" ||
      !obj.simulator.trim() ||
      typeof obj.problem_profile !== "string" ||
      !obj.problem_profile.trim() ||
      typeof obj.atom_count !== "number" ||
      !Number.isInteger(obj.atom_count) ||
      obj.atom_count < 1 ||
      !isLowerHex64(initSha)
    ) {
      throw new DurableControlError(
        `Simulator comparison header invalid or raw_coordinates_retained_on_site !== true for part '${part.part_id}'`,
        "invalid_simulator_comparison",
        422,
      );
    }
    validateSimulatorComparisonArm(obj.passive_run, "passive", initSha);
    const activeStats = validateSimulatorComparisonArm(obj.active_run, "active", initSha);
    const summary = obj.summary as Record<string, unknown> | null;
    if (
      !summary ||
      typeof summary !== "object" ||
      typeof summary.primary_improvement_ratio !== "number" ||
      !Number.isFinite(summary.primary_improvement_ratio) ||
      summary.primary_improvement_ratio <= 0 ||
      summary.interventions_count !== activeStats.interventionsCount ||
      typeof summary.harmful_interventions !== "number" ||
      !Number.isInteger(summary.harmful_interventions) ||
      summary.harmful_interventions < 0
    ) {
      throw new DurableControlError(
        "Simulator comparison summary failed consistency checks",
        "invalid_simulator_comparison",
        422,
      );
    }
    if (pinnedInputBytes) {
      const manifest = parseAndValidateSimulatorComparisonManifest(pinnedInputBytes);
      if (part.end_row - part.start_row !== 1 || part.start_row >= manifest.records.length) {
        throw new DurableControlError("Invalid part row slice for simulator comparison", "invalid_simulator_comparison", 422);
      }
      const expected = manifest.records[part.start_row];
      if (
        obj.comparison_id !== expected.comparison_id ||
        obj.simulator !== expected.simulator ||
        obj.atom_count !== expected.atom_count ||
        initSha !== expected.initial_structure_commitment_sha256
      ) {
        throw new DurableControlError(
          `Simulator comparison metadata mismatch against pinned manifest record '${expected.comparison_id}'`,
          "simulator_manifest_mismatch",
          422,
        );
      }
    }
    return;
  }

  if (allowlisted.task_id === "partner-summary-evaluation@v1") {
    let text: string;
    try {
      text = new TextDecoder("utf-8", { fatal: true, ignoreBOM: false }).decode(bytes);
    } catch {
      throw new DurableControlError("Partner summary payload is not valid UTF-8", "invalid_partner_summary", 422);
    }
    let parsed: unknown;
    try {
      parsed = JSON.parse(text);
    } catch {
      throw new DurableControlError("Partner summary payload is not valid JSON", "invalid_partner_summary", 422);
    }
    assertNoRawCoordinatesInValue(parsed);
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
      throw new DurableControlError("Partner summary payload must be a JSON object", "invalid_partner_summary", 422);
    }
    const obj = parsed as Record<string, unknown>;
    const sliceLen = part.end_row - part.start_row;
    if (
      obj.schema !== "dev.lupine.partner-part-summary/v1" ||
      obj.raw_coordinates_retained_on_site !== true ||
      obj.part_id !== part.part_id ||
      obj.start_row !== part.start_row ||
      obj.end_row !== part.end_row ||
      obj.evaluated_records !== sliceLen ||
      !isLowerHex64(obj.verified_coordinates_commitment_sha256)
    ) {
      throw new DurableControlError(
        `Partner summary header mismatch or raw_coordinates_retained_on_site !== true for part '${part.part_id}'`,
        "invalid_partner_summary",
        422,
      );
    }
    const counts = obj.counts as Record<string, unknown> | undefined;
    const metrics = obj.metrics as Record<string, unknown> | undefined;
    if (!counts || typeof counts !== "object" || !metrics || typeof metrics !== "object") {
      throw new DurableControlError("Partner summary requires counts and metrics objects", "invalid_partner_summary", 422);
    }
    const keep = counts.keep_baseline;
    const intervene = counts.intervene;
    const abstain = counts.abstain;
    const harmful = counts.harmful_interventions;
    const resolved = counts.ambiguous_resolved_or_abstained;
    if (
      typeof keep !== "number" || !Number.isInteger(keep) || keep < 0 ||
      typeof intervene !== "number" || !Number.isInteger(intervene) || intervene < 0 ||
      typeof abstain !== "number" || !Number.isInteger(abstain) || abstain < 0 ||
      typeof harmful !== "number" || !Number.isInteger(harmful) || harmful < 0 || harmful > intervene ||
      typeof resolved !== "number" || !Number.isInteger(resolved) || resolved < 0 || resolved > sliceLen ||
      keep + intervene + abstain !== sliceLen
    ) {
      throw new DurableControlError("Partner summary counts failed conservation checks", "invalid_partner_summary", 422);
    }
    const baseTot = metrics.baseline_total_loss;
    const polTot = metrics.policy_total_loss;
    const baseMean = metrics.mean_baseline_loss;
    const polMean = metrics.mean_policy_loss;
    if (
      typeof baseTot !== "number" || !Number.isFinite(baseTot) || baseTot < 0 ||
      typeof polTot !== "number" || !Number.isFinite(polTot) || polTot < 0 ||
      typeof baseMean !== "number" || !Number.isFinite(baseMean) || baseMean < 0 ||
      typeof polMean !== "number" || !Number.isFinite(polMean) || polMean < 0 ||
      Math.abs(baseMean - baseTot / sliceLen) > 1e-9 ||
      Math.abs(polMean - polTot / sliceLen) > 1e-9
    ) {
      throw new DurableControlError("Partner summary loss metrics failed consistency checks", "invalid_partner_summary", 422);
    }
    if (pinnedInputBytes) {
      const manifest = parseAndValidatePartnerManifest(pinnedInputBytes);
      const expectedCommitment = await sha256HexText(
        manifest.records
          .slice(part.start_row, part.end_row)
          .map((r) => r.raw_coordinates_sha256)
          .join("\n"),
      );
      if (obj.verified_coordinates_commitment_sha256 !== expectedCommitment) {
        throw new DurableControlError(
          `On-site coordinate SHA-256 commitment mismatch for part '${part.part_id}'`,
          "coordinate_commitment_mismatch",
          422,
        );
      }
    }
  }
}

function validateAllowlistedTask(spec: DurableExperimentSpecInput): AllowlistedDurableTask {
  const allowlisted = ALLOWLISTED_DURABLE_TASKS[spec.task_id];
  if (!allowlisted) {
    throw new DurableControlError(
      `Task '${spec.task_id}' is not allowlisted`,
      "unallowlisted_task",
      403,
    );
  }
  if (spec.entrypoint !== allowlisted.entrypoint) {
    throw new DurableControlError(
      `Entrypoint '${spec.entrypoint}' does not match fixed allowlisted entrypoint '${allowlisted.entrypoint}'`,
      "invalid_entrypoint",
      403,
    );
  }
  if (!Array.isArray(spec.parts) || spec.parts.length === 0) {
    throw new DurableControlError("Run specification requires at least one part", "invalid_spec", 400);
  }
  for (const part of spec.parts) {
    if (!part.part_id.trim()) {
      throw new DurableControlError("Part ID must be non-empty", "invalid_spec", 400);
    }
    if (!Number.isInteger(part.start_row) || !Number.isInteger(part.end_row) || part.end_row <= part.start_row || part.start_row < 0) {
      throw new DurableControlError(`Invalid row bounds for part '${part.part_id}'`, "invalid_spec", 400);
    }
  }
  return allowlisted;
}

export async function registerDurableExperimentRun(
  env: Pick<Env, "LEDGER" | "ARTIFACTS">,
  input: RegisterDurableRunInput,
  clock: ClockFn = DEFAULT_CLOCK,
): Promise<{
  run: DurableRunRecord;
  parts: DurablePartRecord[];
  idempotent_replay: boolean;
}> {
  await ensureDurableSessionSchema(env);
  const nowIso = clock().toISOString();
  const runId = input.run_id.trim();
  const ownerId = input.owner_id.trim();
  if (!runId || !ownerId) {
    throw new DurableControlError("run_id and owner_id are required", "invalid_spec", 400);
  }
  const allowlisted = validateAllowlistedTask(input.spec);
  const expectedInputSha = input.spec.input_sha256.trim().toLowerCase();
  const actualInputSha = await sha256HexBytes(input.input_bytes);
  if (actualInputSha !== expectedInputSha) {
    throw new DurableControlError(
      `Input bytes SHA-256 '${actualInputSha}' does not match pinned input_sha256 '${expectedInputSha}'`,
      "input_sha256_mismatch",
      422,
    );
  }
  validateTaskInputPayload(allowlisted, input.spec, input.input_bytes);

  const { canonicalJson, specSha256 } = await computeCanonicalSpecSha256(
    input.spec,
    allowlisted.category,
  );

  const existingRun = await env.LEDGER.prepare(
    `SELECT * FROM durable_experiment_runs WHERE run_id = ?1`,
  ).bind(runId).first<DurableRunRecord>();

  if (existingRun) {
    if (existingRun.owner_id !== ownerId) {
      await appendDecision(env, {
        run_id: runId,
        actor_kind: "operator",
        actor_id: ownerId,
        decision: "run_registration_rejected",
        reason_code: "wrong_owner",
        created_at: nowIso,
      });
      throw new DurableControlError("Run belongs to a different owner", "wrong_owner", 403);
    }
    if (existingRun.spec_sha256 !== specSha256) {
      await appendDecision(env, {
        run_id: runId,
        actor_kind: "operator",
        actor_id: ownerId,
        decision: "run_registration_rejected",
        reason_code: "spec_conflict",
        detail: { existing_spec_sha256: existingRun.spec_sha256, attempted_spec_sha256: specSha256 },
        created_at: nowIso,
      });
      throw new DurableControlError(
        "Changing a scientific specification requires a new run_id",
        "spec_conflict",
        409,
      );
    }
    await appendDecision(env, {
      run_id: runId,
      actor_kind: "operator",
      actor_id: ownerId,
      decision: "duplicate_run_submission_noop",
      reason_code: "idempotent_run_replay",
      detail: { spec_sha256: specSha256 },
      created_at: nowIso,
    });
    const partsRows = await env.LEDGER.prepare(
      `SELECT * FROM durable_experiment_parts WHERE run_id = ?1 ORDER BY part_index ASC`,
    ).bind(runId).all<DurablePartRecord>();
    return {
      run: existingRun,
      parts: partsRows.results ?? [],
      idempotent_replay: true,
    };
  }

  const inputR2Key = `durable-runs/inputs/sha256/${expectedInputSha}`;
  await putCreateOnlyContentAddressedR2(
    env.ARTIFACTS,
    inputR2Key,
    input.input_bytes,
    expectedInputSha,
    allowlisted.content_type,
  );

  const sortedParts = [...input.spec.parts].sort((a, b) => a.part_index - b.part_index);
  const maxConcurrent = Math.max(1, Math.trunc(input.max_concurrent_claims));

  const statements: D1PreparedStatement[] = [
    env.LEDGER.prepare(
      `INSERT INTO durable_experiment_runs
        (run_id, owner_id, task_id, entrypoint, category, spec_json, spec_sha256,
         input_sha256, input_r2_key, expected_runner_revision, max_concurrent_claims,
         total_parts_count, status, rollback_active, created_at, updated_at, finished_at)
       VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 'pending', 0, ?13, ?13, NULL)`,
    ).bind(
      runId,
      ownerId,
      allowlisted.task_id,
      allowlisted.entrypoint,
      allowlisted.category,
      canonicalJson,
      specSha256,
      expectedInputSha,
      inputR2Key,
      input.spec.code_version.trim(),
      maxConcurrent,
      sortedParts.length,
      nowIso,
    ),
  ];

  for (const part of sortedParts) {
    const expectedBytes =
      allowlisted.bytes_per_row === null
        ? 0
        : (part.end_row - part.start_row) * allowlisted.bytes_per_row;
    statements.push(
      env.LEDGER.prepare(
        `INSERT INTO durable_experiment_parts
          (run_id, part_id, part_index, start_row, end_row, expected_bytes, input_sha256,
           status, active_attempt_id, lease_expires_at, accepted_attempt_id, accepted_output_sha256,
           accepted_r2_key, accepted_receipt_id, accepted_at, attempt_count,
           replacement_authorized_generation, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'pending', NULL, NULL, NULL, NULL, NULL, NULL, NULL, 0, 0, ?8)`,
      ).bind(
        runId,
        part.part_id.trim(),
        Math.trunc(part.part_index),
        Math.trunc(part.start_row),
        Math.trunc(part.end_row),
        expectedBytes,
        expectedInputSha,
        nowIso,
      ),
    );
  }

  statements.push(
    env.LEDGER.prepare(
      `INSERT INTO durable_experiment_decisions
        (decision_id, run_id, part_id, attempt_id, actor_kind, actor_id, decision, reason_code, detail_json, created_at)
       VALUES (?1, ?2, NULL, NULL, 'operator', ?3, 'run_registered', 'immutable_spec_created', ?4, ?5)`,
    ).bind(
      `dec:${runId}:${crypto.randomUUID()}`,
      runId,
      ownerId,
      JSON.stringify({ spec_sha256: specSha256, total_parts: sortedParts.length, max_concurrent_claims: maxConcurrent }),
      nowIso,
    ),
  );

  await env.LEDGER.batch(statements);

  const createdRun = await env.LEDGER.prepare(
    `SELECT * FROM durable_experiment_runs WHERE run_id = ?1`,
  ).bind(runId).first<DurableRunRecord>();
  const createdParts = await env.LEDGER.prepare(
    `SELECT * FROM durable_experiment_parts WHERE run_id = ?1 ORDER BY part_index ASC`,
  ).bind(runId).all<DurablePartRecord>();

  return {
    run: createdRun!,
    parts: createdParts.results ?? [],
    idempotent_replay: false,
  };
}

export interface IssueSessionGrantInput {
  run_id: string;
  owner_id: string;
  session_id: string;
  runner_revision: string;
  environment_digest: string;
  device: Record<string, unknown>;
  ttl_seconds: number;
}

export async function issueDurableSessionGrant(
  env: Pick<Env, "LEDGER" | "SESSION_PULL_ENABLED">,
  input: IssueSessionGrantInput,
  clock: ClockFn = DEFAULT_CLOCK,
): Promise<{
  grant_id: string;
  session_token: string;
  expires_at: string;
  run_id: string;
  session_id: string;
}> {
  requirePullBackendEnabled(env);
  await ensureDurableSessionSchema(env);
  const now = clock();
  const nowIso = now.toISOString();
  const run = await env.LEDGER.prepare(
    `SELECT * FROM durable_experiment_runs WHERE run_id = ?1`,
  ).bind(input.run_id).first<DurableRunRecord>();
  if (!run) {
    throw new DurableControlError(`Durable run '${input.run_id}' not found`, "run_not_found", 404);
  }
  if (run.owner_id !== input.owner_id) {
    await appendDecision(env, {
      run_id: run.run_id,
      actor_kind: "operator",
      actor_id: input.owner_id,
      decision: "grant_rejected",
      reason_code: "wrong_owner",
      created_at: nowIso,
    });
    throw new DurableControlError("Operator does not own this run", "wrong_owner", 403);
  }
  if (run.rollback_active === 1 || run.status === "rolled_back") {
    await appendDecision(env, {
      run_id: run.run_id,
      actor_kind: "operator",
      actor_id: input.owner_id,
      decision: "grant_rejected",
      reason_code: "run_rolled_back",
      created_at: nowIso,
    });
    throw new DurableControlError("Run is rolled back; new session grants are disabled", "run_rolled_back", 409);
  }
  if (run.status === "cancelled") {
    throw new DurableControlError("Run is cancelled", "run_cancelled", 409);
  }
  if (input.runner_revision.trim() !== run.expected_runner_revision) {
    await appendDecision(env, {
      run_id: run.run_id,
      actor_kind: "operator",
      actor_id: input.owner_id,
      decision: "grant_rejected",
      reason_code: "wrong_runner_revision",
      detail: { expected: run.expected_runner_revision, actual: input.runner_revision },
      created_at: nowIso,
    });
    throw new DurableControlError(
      `Runner revision '${input.runner_revision}' disagrees with pinned '${run.expected_runner_revision}'`,
      "wrong_runner_revision",
      409,
    );
  }

  const ttlMs = Math.max(1, Math.min(3600, Math.trunc(input.ttl_seconds))) * 1000;
  const expiresAt = new Date(now.getTime() + ttlMs).toISOString();
  const grantId = `grant:${run.run_id}:${crypto.randomUUID()}`;
  const rawRandom = `${crypto.randomUUID().replace(/-/g, "")}${crypto.randomUUID().replace(/-/g, "")}`;
  const sessionToken = `lpsess_${rawRandom}`;
  const tokenSha256 = await sha256HexText(sessionToken);

  await env.LEDGER.prepare(
    `INSERT INTO durable_session_grants
      (grant_id, token_sha256, run_id, owner_id, session_id, runner_revision,
       environment_digest, device_json, issued_at, expires_at, revoked_at, revoke_reason)
     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, NULL, NULL)`,
  ).bind(
    grantId,
    tokenSha256,
    run.run_id,
    run.owner_id,
    input.session_id.trim(),
    input.runner_revision.trim(),
    input.environment_digest.trim(),
    JSON.stringify(input.device ?? {}),
    nowIso,
    expiresAt,
  ).run();

  await appendDecision(env, {
    run_id: run.run_id,
    actor_kind: "operator",
    actor_id: input.owner_id,
    decision: "session_grant_issued",
    reason_code: "short_lived_grant_created",
    detail: { grant_id: grantId, session_id: input.session_id, expires_at: expiresAt },
    created_at: nowIso,
  });

  return {
    grant_id: grantId,
    session_token: sessionToken,
    expires_at: expiresAt,
    run_id: run.run_id,
    session_id: input.session_id.trim(),
  };
}

async function lookupGrantByToken(
  env: Pick<Env, "LEDGER">,
  sessionToken: string,
): Promise<DurableGrantRecord> {
  const trimmed = sessionToken.trim();
  if (!trimmed.startsWith("lpsess_")) {
    throw new DurableControlError("Malformed or missing session token", "invalid_session_token", 403);
  }
  const tokenSha = await sha256HexText(trimmed);
  const grant = await env.LEDGER.prepare(
    `SELECT * FROM durable_session_grants WHERE token_sha256 = ?1`,
  ).bind(tokenSha).first<DurableGrantRecord>();
  if (!grant) {
    throw new DurableControlError("Unknown session token", "invalid_session_token", 403);
  }
  return grant;
}

export async function readDurableRunInputForSession(
  env: Pick<Env, "LEDGER" | "ARTIFACTS" | "SESSION_PULL_ENABLED">,
  params: { run_id: string; session_token: string },
  clock: ClockFn = DEFAULT_CLOCK,
): Promise<{ bytes: Uint8Array; input_sha256: string; spec_sha256: string }> {
  requirePullBackendEnabled(env);
  const now = clock();
  const grant = await lookupGrantByToken(env, params.session_token);
  if (grant.run_id !== params.run_id) {
    throw new DurableControlError("Session token is scoped to a different run", "foreign_run", 403);
  }
  if (grant.revoked_at) {
    throw new DurableControlError("Session grant has been revoked", "revoked_grant", 403);
  }
  if (Date.parse(grant.expires_at) <= now.getTime()) {
    throw new DurableControlError("Session grant has expired", "expired_grant", 403);
  }
  const run = await env.LEDGER.prepare(
    `SELECT * FROM durable_experiment_runs WHERE run_id = ?1`,
  ).bind(params.run_id).first<DurableRunRecord>();
  if (!run) {
    throw new DurableControlError(`Durable run '${params.run_id}' not found`, "run_not_found", 404);
  }
  if (run.rollback_active === 1 || run.status === "rolled_back") {
    throw new DurableControlError("Run is rolled back", "run_rolled_back", 409);
  }
  const obj = await env.ARTIFACTS.get(run.input_r2_key);
  if (!obj) {
    throw new DurableControlError("Pinned input manifest missing from R2", "missing_input_object", 502);
  }
  const bytes = new Uint8Array(await obj.arrayBuffer());
  const actualSha = await sha256HexBytes(bytes);
  if (actualSha !== run.input_sha256) {
    throw new DurableControlError("R2 input bytes failed SHA-256 verification", "corrupted_input_blob", 502);
  }
  return { bytes, input_sha256: run.input_sha256, spec_sha256: run.spec_sha256 };
}

export async function claimDurableExperimentPart(
  env: Pick<Env, "LEDGER" | "SESSION_PULL_ENABLED"> & Partial<Pick<Env, "DURABLE_RUN_RECONCILER">>,
  params: {
    run_id: string;
    part_id: string;
    session_token: string;
    lease_seconds: number;
    runner_revision?: string;
  },
  clock: ClockFn = DEFAULT_CLOCK,
): Promise<{
  attempt: DurableAttemptRecord;
  part: DurablePartRecord;
  spec_sha256: string;
  task_id: string;
  entrypoint: string;
  category: string;
}> {
  requirePullBackendEnabled(env);
  await ensureDurableSessionSchema(env);
  const now = clock();
  const nowIso = now.toISOString();

  const grant = await lookupGrantByToken(env, params.session_token);
  const targetRun = await env.LEDGER.prepare(
    `SELECT * FROM durable_experiment_runs WHERE run_id = ?1`,
  ).bind(params.run_id).first<DurableRunRecord>();
  if (!targetRun) {
    throw new DurableControlError(`Durable run '${params.run_id}' not found`, "run_not_found", 404);
  }

  if (grant.run_id !== params.run_id) {
    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      actor_kind: "session",
      actor_id: grant.session_id,
      decision: "claim_rejected",
      reason_code: "foreign_run",
      detail: { grant_run_id: grant.run_id },
      created_at: nowIso,
    });
    throw new DurableControlError("Session grant belongs to a different run", "foreign_run", 403);
  }
  if (grant.owner_id !== targetRun.owner_id) {
    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      actor_kind: "session",
      actor_id: grant.session_id,
      decision: "claim_rejected",
      reason_code: "wrong_owner",
      created_at: nowIso,
    });
    throw new DurableControlError("Grant owner mismatch", "wrong_owner", 403);
  }
  if (grant.revoked_at) {
    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      actor_kind: "session",
      actor_id: grant.session_id,
      decision: "claim_rejected",
      reason_code: "revoked_grant",
      created_at: nowIso,
    });
    throw new DurableControlError("Session grant is revoked", "revoked_grant", 403);
  }
  if (Date.parse(grant.expires_at) <= now.getTime()) {
    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      actor_kind: "session",
      actor_id: grant.session_id,
      decision: "claim_rejected",
      reason_code: "expired_grant",
      created_at: nowIso,
    });
    throw new DurableControlError("Session grant is expired", "expired_grant", 403);
  }
  const reportedRevision = (params.runner_revision ?? grant.runner_revision).trim();
  if (reportedRevision !== targetRun.expected_runner_revision || grant.runner_revision !== targetRun.expected_runner_revision) {
    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      actor_kind: "session",
      actor_id: grant.session_id,
      decision: "claim_rejected",
      reason_code: "wrong_runner_revision",
      detail: { expected: targetRun.expected_runner_revision, actual: reportedRevision },
      created_at: nowIso,
    });
    throw new DurableControlError("Runner code revision mismatch", "wrong_runner_revision", 409);
  }
  if (targetRun.rollback_active === 1 || targetRun.status === "rolled_back") {
    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      actor_kind: "session",
      actor_id: grant.session_id,
      decision: "claim_rejected",
      reason_code: "run_rolled_back",
      created_at: nowIso,
    });
    throw new DurableControlError("Run is rolled back; claims are disabled", "run_rolled_back", 409);
  }
  if (targetRun.status === "cancelled") {
    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      actor_kind: "session",
      actor_id: grant.session_id,
      decision: "claim_rejected",
      reason_code: "run_cancelled",
      created_at: nowIso,
    });
    throw new DurableControlError("Run is cancelled", "run_cancelled", 409);
  }

  const leaseMs = Math.max(1, Math.min(3600, Math.trunc(params.lease_seconds))) * 1000;
  const leaseExpiresAt = new Date(now.getTime() + leaseMs).toISOString();
  const attemptId = `att:${params.run_id}:${params.part_id}:${crypto.randomUUID()}`;

  // Atomic conditional batch enforcing ownership, part eligibility, and run-wide concurrency capacity together.
  const batchResults = await env.LEDGER.batch([
    env.LEDGER.prepare(
      `UPDATE durable_experiment_parts
          SET status = 'claimed',
              active_attempt_id = ?3,
              lease_expires_at = ?4,
              attempt_count = attempt_count + 1,
              updated_at = ?5
        WHERE run_id = ?1
          AND part_id = ?2
          AND accepted_attempt_id IS NULL
          AND (
            status = 'pending'
            OR (status = 'on_hold' AND replacement_authorized_generation = attempt_count + 1)
          )
          AND EXISTS (
            SELECT 1 FROM durable_experiment_runs r
             WHERE r.run_id = ?1
               AND r.owner_id = ?6
               AND r.rollback_active = 0
               AND r.status IN ('pending', 'active')
               AND (
                 SELECT COUNT(*) FROM durable_experiment_parts p2
                  WHERE p2.run_id = ?1
                    AND p2.status = 'claimed'
                    AND p2.lease_expires_at > ?5
               ) < r.max_concurrent_claims
          )`,
    ).bind(params.run_id, params.part_id, attemptId, leaseExpiresAt, nowIso, grant.owner_id),
    env.LEDGER.prepare(
      `INSERT INTO durable_experiment_attempts
        (attempt_id, run_id, part_id, generation, session_id, grant_id, owner_id,
         runner_revision, environment_digest, device_json, status, claimed_at,
         heartbeat_at, lease_expires_at, staged_r2_key, output_sha256, receipt_id,
         close_reason, updated_at)
       SELECT ?3, p.run_id, p.part_id, p.attempt_count, ?4, ?5, ?6,
              ?7, ?8, ?9, 'active', ?10, ?10, ?11, NULL, NULL, NULL, NULL, ?10
         FROM durable_experiment_parts p
        WHERE p.run_id = ?1 AND p.part_id = ?2 AND p.active_attempt_id = ?3`,
    ).bind(
      params.run_id,
      params.part_id,
      attemptId,
      grant.session_id,
      grant.grant_id,
      grant.owner_id,
      grant.runner_revision,
      grant.environment_digest,
      grant.device_json,
      nowIso,
      leaseExpiresAt,
    ),
    env.LEDGER.prepare(
      `UPDATE durable_experiment_runs
          SET status = 'active', updated_at = ?2
        WHERE run_id = ?1
          AND status = 'pending'
          AND EXISTS (
            SELECT 1 FROM durable_experiment_parts p
             WHERE p.run_id = ?1 AND p.active_attempt_id = ?3
          )`,
    ).bind(params.run_id, nowIso, attemptId),
  ]);

  const partClaimChanges = Number(batchResults[0]?.meta?.changes ?? 0);
  if (partClaimChanges !== 1) {
    const currentPart = await env.LEDGER.prepare(
      `SELECT * FROM durable_experiment_parts WHERE run_id = ?1 AND part_id = ?2`,
    ).bind(params.run_id, params.part_id).first<DurablePartRecord>();
    if (!currentPart) {
      throw new DurableControlError(`Part '${params.part_id}' not found`, "part_not_found", 404);
    }
    const activeCountRow = await env.LEDGER.prepare(
      `SELECT COUNT(*) AS active_claims FROM durable_experiment_parts
        WHERE run_id = ?1 AND status = 'claimed' AND lease_expires_at > ?2`,
    ).bind(params.run_id, nowIso).first<{ active_claims: number }>();
    const activeClaims = Number(activeCountRow?.active_claims ?? 0);
    const reasonCode =
      currentPart.accepted_attempt_id !== null
        ? "part_already_completed"
        : currentPart.status === "claimed"
          ? "part_already_claimed"
          : currentPart.status === "on_hold" &&
              currentPart.replacement_authorized_generation !== currentPart.attempt_count + 1
            ? "part_on_hold_awaiting_operator_decision"
            : activeClaims >= targetRun.max_concurrent_claims
              ? "capacity_exhausted"
              : "part_not_claimable";

    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      actor_kind: "session",
      actor_id: grant.session_id,
      decision: "claim_rejected",
      reason_code: reasonCode,
      detail: { active_claims: activeClaims, max_concurrent_claims: targetRun.max_concurrent_claims },
      created_at: nowIso,
    });
    throw new DurableControlError(`Part '${params.part_id}' could not be claimed (${reasonCode})`, reasonCode, 409);
  }

  await appendDecision(env, {
    run_id: params.run_id,
    part_id: params.part_id,
    attempt_id: attemptId,
    actor_kind: "session",
    actor_id: grant.session_id,
    decision: "part_claimed",
    reason_code: "lease_granted",
    detail: { lease_expires_at: leaseExpiresAt },
    created_at: nowIso,
  });

  const claimedPart = await env.LEDGER.prepare(
    `SELECT * FROM durable_experiment_parts WHERE run_id = ?1 AND part_id = ?2`,
  ).bind(params.run_id, params.part_id).first<DurablePartRecord>();
  const attempt = await env.LEDGER.prepare(
    `SELECT * FROM durable_experiment_attempts WHERE attempt_id = ?1`,
  ).bind(attemptId).first<DurableAttemptRecord>();

  if (env.DURABLE_RUN_RECONCILER) {
    const wfId = `reconcile-${(await sha256HexText(attemptId)).slice(0, 32)}`;
    try {
      await env.DURABLE_RUN_RECONCILER.create({
        id: wfId,
        params: {
          run_id: params.run_id,
          attempt_id: attemptId,
          initial_lease_expires_at: leaseExpiresAt,
        },
      });
    } catch (err) {
      console.warn(`[durable-reconciler] non-fatal workflow schedule error for ${attemptId}:`, err);
    }
  }

  return {
    attempt: attempt!,
    part: claimedPart!,
    spec_sha256: targetRun.spec_sha256,
    task_id: targetRun.task_id,
    entrypoint: targetRun.entrypoint,
    category: targetRun.category,
  };
}

export async function heartbeatDurableAttempt(
  env: Pick<Env, "LEDGER" | "SESSION_PULL_ENABLED">,
  params: {
    run_id: string;
    part_id: string;
    attempt_id: string;
    session_token: string;
    lease_seconds: number;
  },
  clock: ClockFn = DEFAULT_CLOCK,
): Promise<{ lease_expires_at: string }> {
  requirePullBackendEnabled(env);
  const now = clock();
  const nowIso = now.toISOString();
  const grant = await lookupGrantByToken(env, params.session_token);
  if (grant.run_id !== params.run_id) {
    throw new DurableControlError("Session grant belongs to a different run", "foreign_run", 403);
  }
  if (grant.revoked_at) {
    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      attempt_id: params.attempt_id,
      actor_kind: "session",
      actor_id: grant.session_id,
      decision: "heartbeat_rejected",
      reason_code: "revoked_grant",
      created_at: nowIso,
    });
    throw new DurableControlError("Session grant has been revoked", "revoked_grant", 403);
  }
  if (Date.parse(grant.expires_at) <= now.getTime()) {
    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      attempt_id: params.attempt_id,
      actor_kind: "session",
      actor_id: grant.session_id,
      decision: "heartbeat_rejected",
      reason_code: "expired_grant",
      created_at: nowIso,
    });
    throw new DurableControlError("Session grant is no longer active", "stale_heartbeat", 409);
  }

  const leaseMs = Math.max(1, Math.min(3600, Math.trunc(params.lease_seconds))) * 1000;
  const nextExpiry = new Date(now.getTime() + leaseMs).toISOString();

  const batchResults = await env.LEDGER.batch([
    env.LEDGER.prepare(
      `UPDATE durable_experiment_parts
          SET lease_expires_at = ?5, updated_at = ?4
        WHERE run_id = ?1
          AND part_id = ?2
          AND status = 'claimed'
          AND active_attempt_id = ?3
          AND accepted_attempt_id IS NULL
          AND lease_expires_at > ?4
          AND EXISTS (
            SELECT 1 FROM durable_experiment_runs r
             WHERE r.run_id = ?1 AND r.rollback_active = 0 AND r.status = 'active'
          )`,
    ).bind(params.run_id, params.part_id, params.attempt_id, nowIso, nextExpiry),
    env.LEDGER.prepare(
      `UPDATE durable_experiment_attempts
          SET heartbeat_at = ?4, lease_expires_at = ?5, updated_at = ?4
        WHERE attempt_id = ?1
          AND run_id = ?2
          AND part_id = ?3
          AND grant_id = ?6
          AND status = 'active'
          AND lease_expires_at > ?4`,
    ).bind(params.attempt_id, params.run_id, params.part_id, nowIso, nextExpiry, grant.grant_id),
  ]);

  if (Number(batchResults[0]?.meta?.changes ?? 0) !== 1 || Number(batchResults[1]?.meta?.changes ?? 0) !== 1) {
    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      attempt_id: params.attempt_id,
      actor_kind: "session",
      actor_id: grant.session_id,
      decision: "heartbeat_rejected",
      reason_code: "stale_heartbeat",
      created_at: nowIso,
    });
    throw new DurableControlError("Rejected stale or superseded heartbeat", "stale_heartbeat", 409);
  }

  await appendDecision(env, {
    run_id: params.run_id,
    part_id: params.part_id,
    attempt_id: params.attempt_id,
    actor_kind: "session",
    actor_id: grant.session_id,
    decision: "heartbeat_accepted",
    reason_code: "lease_extended",
    detail: { lease_expires_at: nextExpiry },
    created_at: nowIso,
  });

  return { lease_expires_at: nextExpiry };
}

export async function stageDurablePartArtifact(
  env: Pick<Env, "LEDGER" | "ARTIFACTS" | "SESSION_PULL_ENABLED">,
  params: {
    run_id: string;
    part_id: string;
    attempt_id: string;
    session_token: string;
    output_sha256: string;
    bytes: Uint8Array;
    runner_revision?: string;
  },
  clock: ClockFn = DEFAULT_CLOCK,
): Promise<{ staged_r2_key: string; output_sha256: string; bytes: number }> {
  requirePullBackendEnabled(env);
  const now = clock();
  const nowIso = now.toISOString();
  const grant = await lookupGrantByToken(env, params.session_token);
  const run = await env.LEDGER.prepare(
    `SELECT * FROM durable_experiment_runs WHERE run_id = ?1`,
  ).bind(params.run_id).first<DurableRunRecord>();
  if (!run) {
    throw new DurableControlError(`Durable run '${params.run_id}' not found`, "run_not_found", 404);
  }
  if (grant.run_id !== params.run_id) {
    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      attempt_id: params.attempt_id,
      actor_kind: "session",
      actor_id: grant.session_id,
      decision: "upload_rejected",
      reason_code: "foreign_run",
      created_at: nowIso,
    });
    throw new DurableControlError("Session grant belongs to a different run", "foreign_run", 403);
  }
  if (grant.owner_id !== run.owner_id) {
    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      attempt_id: params.attempt_id,
      actor_kind: "session",
      actor_id: grant.session_id,
      decision: "upload_rejected",
      reason_code: "wrong_owner",
      created_at: nowIso,
    });
    throw new DurableControlError("Wrong owner", "wrong_owner", 403);
  }
  if (run.status === "cancelled") {
    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      attempt_id: params.attempt_id,
      actor_kind: "session",
      actor_id: grant.session_id,
      decision: "upload_rejected",
      reason_code: "run_cancelled",
      created_at: nowIso,
    });
    throw new DurableControlError("Run is cancelled", "run_cancelled", 409);
  }
  if (run.rollback_active === 1 || run.status === "rolled_back") {
    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      attempt_id: params.attempt_id,
      actor_kind: "session",
      actor_id: grant.session_id,
      decision: "upload_rejected",
      reason_code: "run_rolled_back",
      created_at: nowIso,
    });
    throw new DurableControlError("Run is rolled back; upload grants are disabled", "run_rolled_back", 409);
  }
  const reportedRevision = (params.runner_revision ?? grant.runner_revision).trim();
  if (reportedRevision !== run.expected_runner_revision || grant.runner_revision !== run.expected_runner_revision) {
    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      attempt_id: params.attempt_id,
      actor_kind: "session",
      actor_id: grant.session_id,
      decision: "upload_rejected",
      reason_code: "wrong_runner_revision",
      created_at: nowIso,
    });
    throw new DurableControlError("Runner revision mismatch", "wrong_runner_revision", 409);
  }

  const part = await env.LEDGER.prepare(
    `SELECT * FROM durable_experiment_parts WHERE run_id = ?1 AND part_id = ?2`,
  ).bind(params.run_id, params.part_id).first<DurablePartRecord>();
  const attempt = await env.LEDGER.prepare(
    `SELECT * FROM durable_experiment_attempts WHERE attempt_id = ?1 AND run_id = ?2 AND part_id = ?3`,
  ).bind(params.attempt_id, params.run_id, params.part_id).first<DurableAttemptRecord>();
  if (!part || !attempt || attempt.grant_id !== grant.grant_id) {
    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      attempt_id: params.attempt_id,
      actor_kind: "session",
      actor_id: grant.session_id,
      decision: "upload_rejected",
      reason_code: "unowned_attempt",
      created_at: nowIso,
    });
    throw new DurableControlError("Attempt does not belong to this session grant", "unowned_attempt", 403);
  }

  const declaredSha = params.output_sha256.trim().toLowerCase();
  const actualSha = await sha256HexBytes(params.bytes);
  if (actualSha !== declaredSha) {
    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      attempt_id: params.attempt_id,
      actor_kind: "session",
      actor_id: grant.session_id,
      decision: "upload_rejected",
      reason_code: "corrupted_blob",
      detail: { declared_sha256: declaredSha, actual_sha256: actualSha },
      created_at: nowIso,
    });
    throw new DurableControlError("Uploaded bytes disagree with declared output_sha256", "corrupted_blob", 422);
  }

  // If this exact attempt was already accepted (dropped acknowledgement retry), do not require an unexpired lease to replay the identical hash.
  if (part.accepted_attempt_id === attempt.attempt_id) {
    if (part.accepted_output_sha256 !== declaredSha) {
      await appendDecision(env, {
        run_id: params.run_id,
        part_id: params.part_id,
        attempt_id: params.attempt_id,
        actor_kind: "session",
        actor_id: grant.session_id,
        decision: "result_rejected",
        reason_code: "conflicting_digest",
        detail: { accepted_sha256: part.accepted_output_sha256, attempted_sha256: declaredSha },
        created_at: nowIso,
      });
      throw new DurableControlError("Accepted attempt resubmitted a conflicting output digest", "conflicting_digest", 409);
    }
    return {
      staged_r2_key: attempt.staged_r2_key ?? part.accepted_r2_key!,
      output_sha256: declaredSha,
      bytes: params.bytes.byteLength,
    };
  }

  if (part.accepted_attempt_id !== null) {
    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      attempt_id: params.attempt_id,
      actor_kind: "session",
      actor_id: grant.session_id,
      decision: "result_rejected",
      reason_code: "part_already_accepted",
      created_at: nowIso,
    });
    throw new DurableControlError("Part already has an accepted result from another attempt", "part_already_accepted", 409);
  }

  if (grant.revoked_at !== null) {
    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      attempt_id: params.attempt_id,
      actor_kind: "session",
      actor_id: grant.session_id,
      decision: "upload_rejected",
      reason_code: "revoked_grant",
      created_at: nowIso,
    });
    throw new DurableControlError("Session grant has been revoked", "revoked_grant", 403);
  }

  if (
    Date.parse(grant.expires_at) <= now.getTime() ||
    part.status !== "claimed" ||
    part.active_attempt_id !== attempt.attempt_id ||
    attempt.status !== "active" ||
    !part.lease_expires_at ||
    Date.parse(part.lease_expires_at) <= now.getTime() ||
    Date.parse(attempt.lease_expires_at) <= now.getTime()
  ) {
    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      attempt_id: params.attempt_id,
      actor_kind: "session",
      actor_id: grant.session_id,
      decision: "result_rejected",
      reason_code: "stale_or_expired_attempt",
      created_at: nowIso,
    });
    throw new DurableControlError("Attempt is expired, superseded, or revoked", "stale_or_expired_attempt", 409);
  }

  const allowlisted = ALLOWLISTED_DURABLE_TASKS[run.task_id];
  let partnerInputBytes: Uint8Array | null = null;
  if (
    allowlisted?.task_id === "partner-summary-evaluation@v1" ||
    allowlisted?.task_id === "simulator-comparison-audit@v1"
  ) {
    const inputObj = await env.ARTIFACTS.get(run.input_r2_key);
    if (!inputObj) {
      throw new DurableControlError("Pinned manifest missing from R2", "missing_input_object", 502);
    }
    partnerInputBytes = new Uint8Array(await inputObj.arrayBuffer());
  }
  try {
    await validateDurablePartPayloadBytes(allowlisted, part, params.bytes, partnerInputBytes);
  } catch (err) {
    const reasonCode = err instanceof DurableControlError ? err.reasonCode : "invalid_part_payload";
    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      attempt_id: params.attempt_id,
      actor_kind: "session",
      actor_id: grant.session_id,
      decision: "upload_rejected",
      reason_code: reasonCode,
      detail: { expected_bytes: part.expected_bytes, actual_bytes: params.bytes.byteLength },
      created_at: nowIso,
    });
    throw err;
  }

  const stagedKey = `durable-runs/${params.run_id}/staged/${params.attempt_id}/sha256/${actualSha}.bin`;
  await putCreateOnlyContentAddressedR2(env.ARTIFACTS, stagedKey, params.bytes, actualSha);

  return {
    staged_r2_key: stagedKey,
    output_sha256: actualSha,
    bytes: params.bytes.byteLength,
  };
}

async function validateActiveAttemptForStage(
  env: Pick<Env, "LEDGER" | "SESSION_PULL_ENABLED">,
  params: {
    run_id: string;
    part_id: string;
    attempt_id: string;
    session_token: string;
    output_sha256: string;
    runner_revision?: string;
  },
  clock: ClockFn,
): Promise<{
  nowIso: string;
  grant: DurableGrantRecord;
  run: DurableRunRecord;
  part: DurablePartRecord;
  attempt: DurableAttemptRecord;
  allowlisted: AllowlistedDurableTask | undefined;
  declaredSha: string;
  stagedKey: string;
}> {
  requirePullBackendEnabled(env);
  await ensureDurableSessionSchema(env);
  const now = clock();
  const nowIso = now.toISOString();
  const declaredSha = params.output_sha256.trim().toLowerCase();
  if (!isLowerHex64(declaredSha)) {
    throw new DurableControlError("output_sha256 must be a 64-character lowercase hex digest", "invalid_sha256", 400);
  }
  const grant = await lookupGrantByToken(env, params.session_token);
  const run = await env.LEDGER.prepare(
    `SELECT * FROM durable_experiment_runs WHERE run_id = ?1`,
  ).bind(params.run_id).first<DurableRunRecord>();
  if (!run) {
    throw new DurableControlError(`Durable run '${params.run_id}' not found`, "run_not_found", 404);
  }
  if (grant.run_id !== params.run_id) {
    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      attempt_id: params.attempt_id,
      actor_kind: "session",
      actor_id: grant.session_id,
      decision: "upload_rejected",
      reason_code: "foreign_run",
      created_at: nowIso,
    });
    throw new DurableControlError("Session grant belongs to a different run", "foreign_run", 403);
  }
  if (grant.owner_id !== run.owner_id) {
    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      attempt_id: params.attempt_id,
      actor_kind: "session",
      actor_id: grant.session_id,
      decision: "upload_rejected",
      reason_code: "wrong_owner",
      created_at: nowIso,
    });
    throw new DurableControlError("Wrong owner", "wrong_owner", 403);
  }
  if (grant.revoked_at !== null) {
    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      attempt_id: params.attempt_id,
      actor_kind: "session",
      actor_id: grant.session_id,
      decision: "upload_rejected",
      reason_code: "revoked_grant",
      created_at: nowIso,
    });
    throw new DurableControlError("Session grant has been revoked", "revoked_grant", 403);
  }
  if (run.rollback_active === 1 || run.status === "rolled_back" || run.status === "cancelled") {
    throw new DurableControlError(`Run is ${run.status}`, `run_${run.status}`, 409);
  }
  const reportedRevision = (params.runner_revision ?? grant.runner_revision).trim();
  if (reportedRevision !== run.expected_runner_revision || grant.runner_revision !== run.expected_runner_revision) {
    throw new DurableControlError("Runner revision mismatch", "wrong_runner_revision", 409);
  }
  const part = await env.LEDGER.prepare(
    `SELECT * FROM durable_experiment_parts WHERE run_id = ?1 AND part_id = ?2`,
  ).bind(params.run_id, params.part_id).first<DurablePartRecord>();
  const attempt = await env.LEDGER.prepare(
    `SELECT * FROM durable_experiment_attempts WHERE attempt_id = ?1 AND run_id = ?2 AND part_id = ?3`,
  ).bind(params.attempt_id, params.run_id, params.part_id).first<DurableAttemptRecord>();
  if (!part || !attempt || attempt.grant_id !== grant.grant_id) {
    throw new DurableControlError("Unowned or unknown attempt", "unowned_attempt", 403);
  }
  if (part.accepted_attempt_id !== null && part.accepted_attempt_id !== attempt.attempt_id) {
    throw new DurableControlError("Part already has an accepted result from another attempt", "part_already_accepted", 409);
  }
  if (
    Date.parse(grant.expires_at) <= now.getTime() ||
    part.status !== "claimed" ||
    part.active_attempt_id !== attempt.attempt_id ||
    attempt.status !== "active" ||
    !part.lease_expires_at ||
    Date.parse(part.lease_expires_at) <= now.getTime() ||
    Date.parse(attempt.lease_expires_at) <= now.getTime()
  ) {
    throw new DurableControlError("Attempt is expired, superseded, or revoked", "stale_or_expired_attempt", 409);
  }
  const allowlisted = ALLOWLISTED_DURABLE_TASKS[run.task_id];
  const stagedKey = `durable-runs/${params.run_id}/staged/${params.attempt_id}/sha256/${declaredSha}.bin`;
  return { nowIso, grant, run, part, attempt, allowlisted, declaredSha, stagedKey };
}

export async function startDurableMultipartStage(
  env: Pick<Env, "LEDGER" | "ARTIFACTS" | "SESSION_PULL_ENABLED">,
  params: {
    run_id: string;
    part_id: string;
    attempt_id: string;
    session_token: string;
    output_sha256: string;
    total_bytes: number;
    chunk_size_bytes?: number;
    runner_revision?: string;
  },
  clock: ClockFn = DEFAULT_CLOCK,
): Promise<{
  upload_id: string;
  staged_r2_key: string;
  chunk_size_bytes: number;
  expected_chunks: number;
  total_bytes: number;
}> {
  const ctx = await validateActiveAttemptForStage(env, params, clock);
  const totalBytes = Math.trunc(params.total_bytes);
  if (!Number.isFinite(totalBytes) || totalBytes <= 0) {
    throw new DurableControlError("total_bytes must be a positive integer", "invalid_total_bytes", 400);
  }
  if (!ctx.allowlisted || ctx.allowlisted.bytes_per_row !== null) {
    if (totalBytes !== ctx.part.expected_bytes) {
      throw new DurableControlError(
        `Expected ${ctx.part.expected_bytes} packed bytes for part '${ctx.part.part_id}', got ${totalBytes}`,
        "unexpected_byte_length",
        422,
      );
    }
  } else {
    const maxBytes = ctx.allowlisted.max_variable_part_bytes ?? 262_144;
    if (totalBytes > maxBytes) {
      throw new DurableControlError(
        `Multipart payload ${totalBytes} exceeds max_variable_part_bytes ${maxBytes}`,
        "unexpected_byte_length",
        422,
      );
    }
  }

  const chunkSize = Math.trunc(params.chunk_size_bytes ?? INLINE_BUFFER_MAX_BYTES);
  if (
    !Number.isFinite(chunkSize) ||
    chunkSize < R2_MULTIPART_MIN_CHUNK_BYTES ||
    chunkSize > R2_MULTIPART_MAX_CHUNK_BYTES
  ) {
    throw new DurableControlError(
      `chunk_size_bytes must be between ${R2_MULTIPART_MIN_CHUNK_BYTES} (5 MiB) and ${R2_MULTIPART_MAX_CHUNK_BYTES} (64 MiB)`,
      "invalid_chunk_size",
      400,
    );
  }

  const mp = await env.ARTIFACTS.createMultipartUpload(ctx.stagedKey, {
    httpMetadata: { contentType: "application/octet-stream" },
    customMetadata: {
      sha256: ctx.declaredSha,
      run_id: params.run_id,
      part_id: params.part_id,
      attempt_id: params.attempt_id,
      total_bytes: String(totalBytes),
      chunk_size_bytes: String(chunkSize),
    },
  });

  return {
    upload_id: mp.uploadId,
    staged_r2_key: ctx.stagedKey,
    chunk_size_bytes: chunkSize,
    expected_chunks: Math.ceil(totalBytes / chunkSize),
    total_bytes: totalBytes,
  };
}

export async function uploadDurableMultipartChunk(
  env: Pick<Env, "LEDGER" | "ARTIFACTS" | "SESSION_PULL_ENABLED">,
  params: {
    run_id: string;
    part_id: string;
    attempt_id: string;
    upload_id: string;
    part_number: number;
    output_sha256: string;
    session_token: string;
    chunk_bytes: Uint8Array;
    runner_revision?: string;
  },
  clock: ClockFn = DEFAULT_CLOCK,
): Promise<{ part_number: number; etag: string; bytes: number }> {
  const ctx = await validateActiveAttemptForStage(env, params, clock);
  const uploadId = params.upload_id.trim();
  const partNumber = Math.trunc(params.part_number);
  if (!uploadId || !Number.isInteger(partNumber) || partNumber < 1 || partNumber > 10_000) {
    throw new DurableControlError("Invalid upload_id or part_number (1..=10000)", "invalid_multipart_chunk", 400);
  }
  if (
    params.chunk_bytes.byteLength === 0 ||
    params.chunk_bytes.byteLength > R2_MULTIPART_MAX_CHUNK_BYTES
  ) {
    throw new DurableControlError(
      `Multipart chunk must be 1..=${R2_MULTIPART_MAX_CHUNK_BYTES} bytes`,
      "invalid_multipart_chunk",
      422,
    );
  }
  const mp = env.ARTIFACTS.resumeMultipartUpload(ctx.stagedKey, uploadId);
  const uploaded = await mp.uploadPart(partNumber, params.chunk_bytes);
  return {
    part_number: uploaded.partNumber,
    etag: uploaded.etag,
    bytes: params.chunk_bytes.byteLength,
  };
}

export async function completeDurableMultipartStage(
  env: Pick<Env, "LEDGER" | "ARTIFACTS" | "SESSION_PULL_ENABLED">,
  params: {
    run_id: string;
    part_id: string;
    attempt_id: string;
    upload_id: string;
    output_sha256: string;
    total_bytes: number;
    parts: Array<{ part_number: number; etag: string }>;
    runner_revision?: string;
    session_token: string;
  },
  clock: ClockFn = DEFAULT_CLOCK,
): Promise<{ staged_r2_key: string; output_sha256: string; bytes: number }> {
  const ctx = await validateActiveAttemptForStage(env, params, clock);
  const uploadId = params.upload_id.trim();
  const totalBytes = Math.trunc(params.total_bytes);
  if (!uploadId || !Array.isArray(params.parts) || params.parts.length === 0) {
    throw new DurableControlError("Multipart completion requires upload_id and non-empty parts list", "invalid_multipart_complete", 400);
  }
  const r2Parts: R2UploadedPart[] = params.parts.map((p) => ({
    partNumber: Math.trunc(p.part_number),
    etag: String(p.etag ?? ""),
  }));
  const mp = env.ARTIFACTS.resumeMultipartUpload(ctx.stagedKey, uploadId);
  await mp.complete(r2Parts);

  const stagedObj = await env.ARTIFACTS.get(ctx.stagedKey);
  if (!stagedObj) {
    throw new DurableControlError("Completed multipart R2 object not found", "missing_staged_blob", 502);
  }
  if (stagedObj.size !== totalBytes) {
    await env.ARTIFACTS.delete(ctx.stagedKey);
    throw new DurableControlError(
      `Completed multipart size ${stagedObj.size} disagrees with declared total_bytes ${totalBytes}`,
      "unexpected_byte_length",
      422,
    );
  }
  const actualSha = await sha256HexR2Object(stagedObj);
  if (actualSha !== ctx.declaredSha) {
    await env.ARTIFACTS.delete(ctx.stagedKey);
    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      attempt_id: params.attempt_id,
      actor_kind: "session",
      actor_id: ctx.grant.session_id,
      decision: "upload_rejected",
      reason_code: "corrupted_blob",
      detail: { expected_sha256: ctx.declaredSha, actual_sha256: actualSha },
      created_at: ctx.nowIso,
    });
    throw new DurableControlError("Multipart R2 object failed streaming SHA-256 verification", "corrupted_blob", 422);
  }

  if (ctx.allowlisted?.task_id === "trajectory-archive-stage@v1") {
    const inputObj = await env.ARTIFACTS.get(ctx.run.input_r2_key);
    const inputBytes = inputObj ? new Uint8Array(await inputObj.arrayBuffer()) : null;
    validateTrajectoryPartMetadata(ctx.part, stagedObj.size, actualSha, inputBytes);
  } else if (stagedObj.size <= INLINE_BUFFER_MAX_BYTES) {
    const smallObj = await env.ARTIFACTS.get(ctx.stagedKey);
    if (smallObj) {
      let pinnedInputBytes: Uint8Array | null = null;
      if (
        ctx.allowlisted?.task_id === "partner-summary-evaluation@v1" ||
        ctx.allowlisted?.task_id === "simulator-comparison-audit@v1" ||
        ctx.allowlisted?.task_id === "mlip-refusal-audit@v1" ||
        ctx.allowlisted?.task_id === "error-geometry-audit@v1"
      ) {
        const inputObj = await env.ARTIFACTS.get(ctx.run.input_r2_key);
        pinnedInputBytes = inputObj ? new Uint8Array(await inputObj.arrayBuffer()) : null;
      }
      await validateDurablePartPayloadBytes(
        ctx.allowlisted,
        ctx.part,
        new Uint8Array(await smallObj.arrayBuffer()),
        pinnedInputBytes,
      );
    }
  }

  return {
    staged_r2_key: ctx.stagedKey,
    output_sha256: actualSha,
    bytes: stagedObj.size,
  };
}

export interface CommitPartResultResponse {
  receipt_id: string;
  run_id: string;
  part_id: string;
  attempt_id: string;
  output_sha256: string;
  verified_r2_key: string;
  idempotent_replay: boolean;
  run_status: DurableRunStatus;
}

export async function commitDurablePartResult(
  env: Pick<Env, "LEDGER" | "ARTIFACTS" | "SESSION_PULL_ENABLED">,
  params: {
    run_id: string;
    part_id: string;
    attempt_id: string;
    session_token: string;
    output_sha256: string;
    staged_r2_key?: string;
    runner_revision?: string;
  },
  clock: ClockFn = DEFAULT_CLOCK,
): Promise<CommitPartResultResponse> {
  requirePullBackendEnabled(env);
  const now = clock();
  const nowIso = now.toISOString();
  const grant = await lookupGrantByToken(env, params.session_token);
  const run = await env.LEDGER.prepare(
    `SELECT * FROM durable_experiment_runs WHERE run_id = ?1`,
  ).bind(params.run_id).first<DurableRunRecord>();
  if (!run) {
    throw new DurableControlError(`Durable run '${params.run_id}' not found`, "run_not_found", 404);
  }
  if (grant.run_id !== params.run_id) {
    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      attempt_id: params.attempt_id,
      actor_kind: "session",
      actor_id: grant.session_id,
      decision: "result_rejected",
      reason_code: "foreign_run",
      created_at: nowIso,
    });
    throw new DurableControlError("Session grant belongs to a different run", "foreign_run", 403);
  }
  if (grant.owner_id !== run.owner_id) {
    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      attempt_id: params.attempt_id,
      actor_kind: "session",
      actor_id: grant.session_id,
      decision: "result_rejected",
      reason_code: "wrong_owner",
      created_at: nowIso,
    });
    throw new DurableControlError("Wrong owner", "wrong_owner", 403);
  }
  if (run.status === "cancelled") {
    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      attempt_id: params.attempt_id,
      actor_kind: "session",
      actor_id: grant.session_id,
      decision: "result_rejected",
      reason_code: "run_cancelled",
      created_at: nowIso,
    });
    throw new DurableControlError("Run is cancelled", "run_cancelled", 409);
  }
  if (run.rollback_active === 1 || run.status === "rolled_back") {
    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      attempt_id: params.attempt_id,
      actor_kind: "session",
      actor_id: grant.session_id,
      decision: "result_rejected",
      reason_code: "run_rolled_back",
      created_at: nowIso,
    });
    throw new DurableControlError("Run is rolled back", "run_rolled_back", 409);
  }
  const reportedRevision = (params.runner_revision ?? grant.runner_revision).trim();
  if (reportedRevision !== run.expected_runner_revision || grant.runner_revision !== run.expected_runner_revision) {
    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      attempt_id: params.attempt_id,
      actor_kind: "session",
      actor_id: grant.session_id,
      decision: "result_rejected",
      reason_code: "wrong_runner_revision",
      detail: { expected: run.expected_runner_revision, actual: reportedRevision },
      created_at: nowIso,
    });
    throw new DurableControlError("Runner revision mismatch", "wrong_runner_revision", 409);
  }

  const part = await env.LEDGER.prepare(
    `SELECT * FROM durable_experiment_parts WHERE run_id = ?1 AND part_id = ?2`,
  ).bind(params.run_id, params.part_id).first<DurablePartRecord>();
  const attempt = await env.LEDGER.prepare(
    `SELECT * FROM durable_experiment_attempts WHERE attempt_id = ?1 AND run_id = ?2 AND part_id = ?3`,
  ).bind(params.attempt_id, params.run_id, params.part_id).first<DurableAttemptRecord>();
  if (!part || !attempt || attempt.grant_id !== grant.grant_id) {
    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      attempt_id: params.attempt_id,
      actor_kind: "session",
      actor_id: grant.session_id,
      decision: "result_rejected",
      reason_code: "unowned_attempt",
      created_at: nowIso,
    });
    throw new DurableControlError("Unowned or unknown attempt", "unowned_attempt", 403);
  }

  const declaredSha = params.output_sha256.trim().toLowerCase();

  // Case A: Same accepted attempt retrying after a lost acknowledgement.
  if (part.accepted_attempt_id === attempt.attempt_id) {
    if (part.accepted_output_sha256 !== declaredSha) {
      await appendDecision(env, {
        run_id: params.run_id,
        part_id: params.part_id,
        attempt_id: params.attempt_id,
        actor_kind: "session",
        actor_id: grant.session_id,
        decision: "result_rejected",
        reason_code: "conflicting_digest",
        detail: { accepted_sha256: part.accepted_output_sha256, attempted_sha256: declaredSha },
        created_at: nowIso,
      });
      throw new DurableControlError("Conflicting output digest for accepted attempt", "conflicting_digest", 409);
    }
    const verifiedObj = part.accepted_r2_key ? await env.ARTIFACTS.get(part.accepted_r2_key) : null;
    if (!verifiedObj) {
      throw new DurableControlError("Accepted R2 object missing during receipt replay", "missing_verified_object", 502);
    }
    if ((await sha256HexR2Object(verifiedObj)) !== declaredSha) {
      throw new DurableControlError("Accepted R2 object failed integrity check", "r2_integrity_conflict", 502);
    }
    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      attempt_id: params.attempt_id,
      actor_kind: "session",
      actor_id: grant.session_id,
      decision: "result_idempotent_replay",
      reason_code: "duplicate_ack_recovery",
      detail: { receipt_id: part.accepted_receipt_id },
      created_at: nowIso,
    });
    return {
      receipt_id: part.accepted_receipt_id!,
      run_id: params.run_id,
      part_id: params.part_id,
      attempt_id: params.attempt_id,
      output_sha256: declaredSha,
      verified_r2_key: part.accepted_r2_key!,
      idempotent_replay: true,
      run_status: run.status,
    };
  }

  // Case B: Already accepted by a different attempt (e.g. late answer after replacement succeeded).
  if (part.accepted_attempt_id !== null) {
    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      attempt_id: params.attempt_id,
      actor_kind: "session",
      actor_id: grant.session_id,
      decision: "result_rejected",
      reason_code: "part_already_accepted",
      detail: { accepted_attempt_id: part.accepted_attempt_id },
      created_at: nowIso,
    });
    throw new DurableControlError(
      "Part was already completed by another authorized attempt",
      "part_already_accepted",
      409,
    );
  }

  // Case C: Explicitly revoked grant vs stale/expired/superseded attempt.
  if (grant.revoked_at !== null) {
    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      attempt_id: params.attempt_id,
      actor_kind: "session",
      actor_id: grant.session_id,
      decision: "result_rejected",
      reason_code: "revoked_grant",
      created_at: nowIso,
    });
    throw new DurableControlError("Session grant has been revoked", "revoked_grant", 403);
  }
  if (
    Date.parse(grant.expires_at) <= now.getTime() ||
    part.status !== "claimed" ||
    part.active_attempt_id !== attempt.attempt_id ||
    attempt.status !== "active" ||
    !part.lease_expires_at ||
    Date.parse(part.lease_expires_at) <= now.getTime() ||
    Date.parse(attempt.lease_expires_at) <= now.getTime()
  ) {
    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      attempt_id: params.attempt_id,
      actor_kind: "session",
      actor_id: grant.session_id,
      decision: "result_rejected",
      reason_code: "stale_or_expired_attempt",
      detail: {
        part_status: part.status,
        active_attempt_id: part.active_attempt_id,
        attempt_status: attempt.status,
      },
      created_at: nowIso,
    });
    throw new DurableControlError(
      "Cannot commit result from expired, revoked, or superseded attempt",
      "stale_or_expired_attempt",
      409,
    );
  }

  // Verify staged bytes independently in R2 and promote to a protected verified key outside writer scope.
  const stagedKey =
    params.staged_r2_key ??
    `durable-runs/${params.run_id}/staged/${params.attempt_id}/sha256/${declaredSha}.bin`;
  const stagedObj = await env.ARTIFACTS.get(stagedKey);
  if (!stagedObj) {
    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      attempt_id: params.attempt_id,
      actor_kind: "session",
      actor_id: grant.session_id,
      decision: "result_rejected",
      reason_code: "missing_staged_blob",
      created_at: nowIso,
    });
    throw new DurableControlError("Staged R2 artifact not found", "missing_staged_blob", 404);
  }
  const stagedSize = stagedObj.size;
  const isLargeStream = stagedSize > INLINE_BUFFER_MAX_BYTES;
  const stagedBytes = isLargeStream ? null : new Uint8Array(await stagedObj.arrayBuffer());
  const actualSha = stagedBytes
    ? await sha256HexBytes(stagedBytes)
    : await sha256HexR2Object(stagedObj);
  if (actualSha !== declaredSha) {
    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      attempt_id: params.attempt_id,
      actor_kind: "session",
      actor_id: grant.session_id,
      decision: "result_rejected",
      reason_code: "corrupted_blob",
      created_at: nowIso,
    });
    throw new DurableControlError("Staged R2 bytes failed SHA-256 verification", "corrupted_blob", 422);
  }
  const allowlisted = ALLOWLISTED_DURABLE_TASKS[run.task_id];
  let pinnedInputBytes: Uint8Array | null = null;
  if (
    allowlisted?.task_id === "partner-summary-evaluation@v1" ||
    allowlisted?.task_id === "simulator-comparison-audit@v1" ||
    allowlisted?.task_id === "mlip-refusal-audit@v1" ||
    allowlisted?.task_id === "error-geometry-audit@v1" ||
    allowlisted?.task_id === "trajectory-archive-stage@v1"
  ) {
    const inputObj = await env.ARTIFACTS.get(run.input_r2_key);
    if (!inputObj) {
      throw new DurableControlError("Pinned input manifest missing from R2", "missing_input_object", 502);
    }
    pinnedInputBytes = new Uint8Array(await inputObj.arrayBuffer());
  }
  try {
    if (stagedBytes) {
      await validateDurablePartPayloadBytes(allowlisted, part, stagedBytes, pinnedInputBytes);
    } else if (allowlisted?.task_id === "trajectory-archive-stage@v1") {
      validateTrajectoryPartMetadata(part, stagedSize, actualSha, pinnedInputBytes);
    } else if (!allowlisted || allowlisted.bytes_per_row !== null) {
      if (stagedSize !== part.expected_bytes) {
        throw new DurableControlError(
          `Expected ${part.expected_bytes} packed bytes for part '${part.part_id}', got ${stagedSize}`,
          "unexpected_byte_length",
          422,
        );
      }
    }
  } catch (err) {
    const reasonCode = err instanceof DurableControlError ? err.reasonCode : "invalid_part_payload";
    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      attempt_id: params.attempt_id,
      actor_kind: "session",
      actor_id: grant.session_id,
      decision: "result_rejected",
      reason_code: reasonCode,
      created_at: nowIso,
    });
    throw err;
  }

  const verifiedKey = `durable-runs/${params.run_id}/verified/${params.part_id}/sha256/${actualSha}.bin`;
  if (stagedBytes) {
    await putCreateOnlyContentAddressedR2(env.ARTIFACTS, verifiedKey, stagedBytes, actualSha);
  } else {
    await promoteStagedR2ObjectStreaming(env.ARTIFACTS, stagedKey, verifiedKey, actualSha, stagedSize);
  }

  const receiptId = `rcpt:${params.run_id}:${params.part_id}:gen-${attempt.generation}:${actualSha.slice(0, 16)}`;

  // Conditional D1 commit matching active run, part, attempt, expiry, and state.
  const commitResults = await env.LEDGER.batch([
    env.LEDGER.prepare(
      `UPDATE durable_experiment_parts
          SET status = 'completed',
              active_attempt_id = NULL,
              lease_expires_at = NULL,
              accepted_attempt_id = ?3,
              accepted_output_sha256 = ?5,
              accepted_r2_key = ?6,
              accepted_receipt_id = ?7,
              accepted_at = ?4,
              updated_at = ?4
        WHERE run_id = ?1
          AND part_id = ?2
          AND status = 'claimed'
          AND active_attempt_id = ?3
          AND accepted_attempt_id IS NULL
          AND lease_expires_at > ?4
          AND EXISTS (
            SELECT 1 FROM durable_experiment_runs r
             WHERE r.run_id = ?1
               AND r.owner_id = ?8
               AND r.rollback_active = 0
               AND r.status = 'active'
          )`,
    ).bind(
      params.run_id,
      params.part_id,
      attempt.attempt_id,
      nowIso,
      actualSha,
      verifiedKey,
      receiptId,
      run.owner_id,
    ),
    env.LEDGER.prepare(
      `UPDATE durable_experiment_attempts
          SET status = 'completed',
              staged_r2_key = ?3,
              output_sha256 = ?4,
              receipt_id = ?5,
              close_reason = 'verified_commit',
              updated_at = ?2
        WHERE attempt_id = ?1
          AND status = 'active'
          AND lease_expires_at > ?2
          AND EXISTS (
            SELECT 1 FROM durable_experiment_parts p
             WHERE p.run_id = ?6 AND p.part_id = ?7 AND p.accepted_attempt_id = ?1
          )`,
    ).bind(
      attempt.attempt_id,
      nowIso,
      stagedKey,
      actualSha,
      receiptId,
      params.run_id,
      params.part_id,
    ),
  ]);

  if (Number(commitResults[0]?.meta?.changes ?? 0) !== 1 || Number(commitResults[1]?.meta?.changes ?? 0) !== 1) {
    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      attempt_id: attempt.attempt_id,
      actor_kind: "session",
      actor_id: grant.session_id,
      decision: "result_rejected",
      reason_code: "conditional_commit_lost_race",
      created_at: nowIso,
    });
    throw new DurableControlError("Conditional D1 commit rejected concurrent or expired state", "conditional_commit_lost_race", 409);
  }

  await appendDecision(env, {
    run_id: params.run_id,
    part_id: params.part_id,
    attempt_id: attempt.attempt_id,
    actor_kind: "session",
    actor_id: grant.session_id,
    decision: "result_accepted",
    reason_code: "verified_commit",
    detail: { receipt_id: receiptId, output_sha256: actualSha, verified_r2_key: verifiedKey },
    created_at: nowIso,
  });

  // Conditionally finalize run once all parts have accepted results — guarantees at most one finish decision.
  const finalizeWrite = await env.LEDGER.prepare(
    `UPDATE durable_experiment_runs
        SET status = 'completed',
            finished_at = ?2,
            updated_at = ?2
      WHERE run_id = ?1
        AND status = 'active'
        AND rollback_active = 0
        AND NOT EXISTS (
          SELECT 1 FROM durable_experiment_parts p
           WHERE p.run_id = ?1
             AND (p.status <> 'completed' OR p.accepted_attempt_id IS NULL)
        )`,
  ).bind(params.run_id, nowIso).run();

  let runStatus: DurableRunStatus = run.status;
  if (Number(finalizeWrite.meta?.changes ?? 0) === 1) {
    runStatus = "completed";
    await appendDecision(env, {
      run_id: params.run_id,
      actor_kind: "worker",
      actor_id: "glim-think",
      decision: "run_completed",
      reason_code: "all_parts_verified",
      detail: { finished_at: nowIso },
      created_at: nowIso,
    });
  } else {
    const latestRun = await env.LEDGER.prepare(
      `SELECT status FROM durable_experiment_runs WHERE run_id = ?1`,
    ).bind(params.run_id).first<{ status: DurableRunStatus }>();
    if (latestRun) runStatus = latestRun.status;
  }

  return {
    receipt_id: receiptId,
    run_id: params.run_id,
    part_id: params.part_id,
    attempt_id: attempt.attempt_id,
    output_sha256: actualSha,
    verified_r2_key: verifiedKey,
    idempotent_replay: false,
    run_status: runStatus,
  };
}

export async function submitDurablePartResult(
  env: Pick<Env, "LEDGER" | "ARTIFACTS" | "SESSION_PULL_ENABLED">,
  params: {
    run_id: string;
    part_id: string;
    attempt_id: string;
    session_token: string;
    output_sha256: string;
    bytes: Uint8Array;
    runner_revision?: string;
    faultAfterR2Stage?: () => void | Promise<void>;
  },
  clock: ClockFn = DEFAULT_CLOCK,
): Promise<CommitPartResultResponse> {
  const staged = await stageDurablePartArtifact(env, params, clock);
  if (params.faultAfterR2Stage) {
    await params.faultAfterR2Stage();
  }
  return commitDurablePartResult(
    env,
    {
      run_id: params.run_id,
      part_id: params.part_id,
      attempt_id: params.attempt_id,
      session_token: params.session_token,
      output_sha256: params.output_sha256,
      staged_r2_key: staged.staged_r2_key,
      runner_revision: params.runner_revision,
    },
    clock,
  );
}

/**
 * Reconcile expired leases into explicit holds.
 * Safe to invoke repeatedly on duplicate Workflow notifications: starts zero
 * paid compute and never automatically retries an interrupted part.
 */
export async function reconcileDurableExperimentRun(
  env: Pick<Env, "LEDGER">,
  runId: string,
  clock: ClockFn = DEFAULT_CLOCK,
): Promise<{
  run_id: string;
  run_status: DurableRunStatus;
  expired_parts: string[];
}> {
  await ensureDurableSessionSchema(env);
  const nowIso = clock().toISOString();
  const run = await env.LEDGER.prepare(
    `SELECT * FROM durable_experiment_runs WHERE run_id = ?1`,
  ).bind(runId).first<DurableRunRecord>();
  if (!run) {
    throw new DurableControlError(`Durable run '${runId}' not found`, "run_not_found", 404);
  }

  const expiredRows = await env.LEDGER.prepare(
    `SELECT part_id, active_attempt_id, lease_expires_at
       FROM durable_experiment_parts
      WHERE run_id = ?1
        AND status = 'claimed'
        AND accepted_attempt_id IS NULL
        AND lease_expires_at IS NOT NULL
        AND lease_expires_at <= ?2
      ORDER BY part_index ASC`,
  ).bind(runId, nowIso).all<{ part_id: string; active_attempt_id: string | null; lease_expires_at: string }>();

  const expiredParts: string[] = [];
  for (const row of expiredRows.results ?? []) {
    if (!row.active_attempt_id) continue;
    const batchRes = await env.LEDGER.batch([
      env.LEDGER.prepare(
        `UPDATE durable_experiment_parts
            SET status = 'on_hold',
                active_attempt_id = NULL,
                lease_expires_at = NULL,
                updated_at = ?4
          WHERE run_id = ?1
            AND part_id = ?2
            AND status = 'claimed'
            AND active_attempt_id = ?3
            AND accepted_attempt_id IS NULL
            AND lease_expires_at <= ?4`,
      ).bind(runId, row.part_id, row.active_attempt_id, nowIso),
      env.LEDGER.prepare(
        `UPDATE durable_experiment_attempts
            SET status = 'expired_hold',
                close_reason = 'lease_expired_uncommitted',
                updated_at = ?3
          WHERE attempt_id = ?1
            AND run_id = ?2
            AND status = 'active'
            AND lease_expires_at <= ?3`,
      ).bind(row.active_attempt_id, runId, nowIso),
    ]);

    if (Number(batchRes[0]?.meta?.changes ?? 0) === 1) {
      expiredParts.push(row.part_id);
      await appendDecision(env, {
        run_id: runId,
        part_id: row.part_id,
        attempt_id: row.active_attempt_id,
        actor_kind: "workflow",
        actor_id: "durable-reconciler",
        decision: "attempt_expired_hold",
        reason_code: "lease_expired",
        detail: { expired_lease_at: row.lease_expires_at },
        created_at: nowIso,
      });
    }
  }

  // If any part is on_hold and no part is actively claimed, mark run on_hold.
  await env.LEDGER.prepare(
    `UPDATE durable_experiment_runs
        SET status = 'on_hold', updated_at = ?2
      WHERE run_id = ?1
        AND status IN ('pending', 'active')
        AND rollback_active = 0
        AND EXISTS (
          SELECT 1 FROM durable_experiment_parts p WHERE p.run_id = ?1 AND p.status = 'on_hold'
        )
        AND NOT EXISTS (
          SELECT 1 FROM durable_experiment_parts p
           WHERE p.run_id = ?1 AND p.status = 'claimed' AND p.lease_expires_at > ?2
        )`,
  ).bind(runId, nowIso).run();

  const updatedRun = await env.LEDGER.prepare(
    `SELECT status FROM durable_experiment_runs WHERE run_id = ?1`,
  ).bind(runId).first<{ status: DurableRunStatus }>();

  return {
    run_id: runId,
    run_status: updatedRun?.status ?? run.status,
    expired_parts: expiredParts,
  };
}

export async function reconcileAllExpiredDurableRuns(
  env: Pick<Env, "LEDGER">,
  clock: ClockFn = DEFAULT_CLOCK,
): Promise<{ checked_runs: number; reconciled_runs: number; expired_parts_total: number }> {
  const nowIso = clock().toISOString();
  let candidateRuns: Array<{ run_id: string }> = [];
  try {
    const res = await env.LEDGER.prepare(
      `SELECT DISTINCT r.run_id
         FROM durable_experiment_runs r
         JOIN durable_experiment_parts p ON p.run_id = r.run_id
        WHERE r.status IN ('pending', 'active')
          AND r.rollback_active = 0
          AND p.status = 'claimed'
          AND p.accepted_attempt_id IS NULL
          AND p.lease_expires_at IS NOT NULL
          AND p.lease_expires_at <= ?1
        LIMIT 25`,
    )
      .bind(nowIso)
      .all<{ run_id: string }>();
    candidateRuns = res.results ?? [];
  } catch {
    return { checked_runs: 0, reconciled_runs: 0, expired_parts_total: 0 };
  }

  let reconciledRuns = 0;
  let expiredPartsTotal = 0;
  for (const row of candidateRuns) {
    const outcome = await reconcileDurableExperimentRun(env, row.run_id, clock);
    if (outcome.expired_parts.length > 0) {
      reconciledRuns += 1;
      expiredPartsTotal += outcome.expired_parts.length;
    }
  }
  return {
    checked_runs: candidateRuns.length,
    reconciled_runs: reconciledRuns,
    expired_parts_total: expiredPartsTotal,
  };
}

export async function authorizeDurablePartReplacement(
  env: Pick<Env, "LEDGER">,
  params: {
    run_id: string;
    part_id: string;
    owner_id: string;
    reason?: string;
  },
  clock: ClockFn = DEFAULT_CLOCK,
): Promise<{ run_id: string; part_id: string; authorized_generation: number }> {
  await ensureDurableSessionSchema(env);
  const nowIso = clock().toISOString();
  const run = await env.LEDGER.prepare(
    `SELECT * FROM durable_experiment_runs WHERE run_id = ?1`,
  ).bind(params.run_id).first<DurableRunRecord>();
  if (!run) {
    throw new DurableControlError(`Durable run '${params.run_id}' not found`, "run_not_found", 404);
  }
  if (run.owner_id !== params.owner_id) {
    await appendDecision(env, {
      run_id: params.run_id,
      part_id: params.part_id,
      actor_kind: "operator",
      actor_id: params.owner_id,
      decision: "replacement_rejected",
      reason_code: "wrong_owner",
      created_at: nowIso,
    });
    throw new DurableControlError("Operator does not own this run", "wrong_owner", 403);
  }
  if (run.rollback_active === 1 || run.status === "rolled_back" || run.status === "cancelled" || run.status === "completed") {
    throw new DurableControlError(`Cannot authorize replacement while run is '${run.status}'`, "run_not_recoverable", 409);
  }

  const batchRes = await env.LEDGER.batch([
    env.LEDGER.prepare(
      `UPDATE durable_experiment_parts
          SET replacement_authorized_generation = attempt_count + 1,
              updated_at = ?3
        WHERE run_id = ?1
          AND part_id = ?2
          AND status = 'on_hold'
          AND accepted_attempt_id IS NULL
          AND replacement_authorized_generation <= attempt_count`,
    ).bind(params.run_id, params.part_id, nowIso),
    env.LEDGER.prepare(
      `UPDATE durable_experiment_attempts
          SET status = CASE WHEN status = 'active' THEN 'superseded' ELSE status END,
              close_reason = COALESCE(close_reason, 'superseded_by_operator_replacement'),
              updated_at = ?3
        WHERE run_id = ?1 AND part_id = ?2 AND status = 'active'`,
    ).bind(params.run_id, params.part_id, nowIso),
    env.LEDGER.prepare(
      `UPDATE durable_experiment_runs
          SET status = 'active', updated_at = ?2
        WHERE run_id = ?1 AND status = 'on_hold' AND rollback_active = 0`,
    ).bind(params.run_id, nowIso),
  ]);

  if (Number(batchRes[0]?.meta?.changes ?? 0) !== 1) {
    throw new DurableControlError(
      `Part '${params.part_id}' is not in an unreplaced hold state`,
      "part_not_on_hold",
      409,
    );
  }

  const updatedPart = await env.LEDGER.prepare(
    `SELECT replacement_authorized_generation FROM durable_experiment_parts WHERE run_id = ?1 AND part_id = ?2`,
  ).bind(params.run_id, params.part_id).first<{ replacement_authorized_generation: number }>();
  const authorizedGen = Number(updatedPart?.replacement_authorized_generation ?? 1);

  await appendDecision(env, {
    run_id: params.run_id,
    part_id: params.part_id,
    actor_kind: "operator",
    actor_id: params.owner_id,
    decision: "replacement_authorized",
    reason_code: "operator_explicit_retry",
    detail: { authorized_generation: authorizedGen, note: params.reason ?? null },
    created_at: nowIso,
  });

  return {
    run_id: params.run_id,
    part_id: params.part_id,
    authorized_generation: authorizedGen,
  };
}

export async function cancelDurableExperimentRun(
  env: Pick<Env, "LEDGER">,
  params: { run_id: string; owner_id: string; reason?: string },
  clock: ClockFn = DEFAULT_CLOCK,
): Promise<{ run_id: string; status: DurableRunStatus }> {
  await ensureDurableSessionSchema(env);
  const nowIso = clock().toISOString();
  const run = await env.LEDGER.prepare(
    `SELECT * FROM durable_experiment_runs WHERE run_id = ?1`,
  ).bind(params.run_id).first<DurableRunRecord>();
  if (!run) throw new DurableControlError(`Durable run '${params.run_id}' not found`, "run_not_found", 404);
  if (!params.owner_id.trim()) {
    throw new DurableControlError("Operator owner identity is required", "missing_operator_owner", 403);
  }
  if (run.owner_id !== params.owner_id) {
    await appendDecision(env, {
      run_id: params.run_id,
      actor_kind: "operator",
      actor_id: params.owner_id,
      decision: "cancel_rejected",
      reason_code: "wrong_owner",
      created_at: nowIso,
    });
    throw new DurableControlError("Operator does not own this run", "wrong_owner", 403);
  }
  if (run.status === "completed") {
    throw new DurableControlError("Completed run cannot be cancelled", "run_already_completed", 409);
  }

  await env.LEDGER.batch([
    env.LEDGER.prepare(
      `UPDATE durable_session_grants
          SET revoked_at = COALESCE(revoked_at, ?2),
              revoke_reason = COALESCE(revoke_reason, 'run_cancelled')
        WHERE run_id = ?1`,
    ).bind(params.run_id, nowIso),
    env.LEDGER.prepare(
      `UPDATE durable_experiment_attempts
          SET status = 'cancelled',
              close_reason = 'run_cancelled',
              updated_at = ?2
        WHERE run_id = ?1 AND status = 'active'`,
    ).bind(params.run_id, nowIso),
    env.LEDGER.prepare(
      `UPDATE durable_experiment_parts
          SET status = 'cancelled',
              active_attempt_id = NULL,
              lease_expires_at = NULL,
              updated_at = ?2
        WHERE run_id = ?1 AND accepted_attempt_id IS NULL`,
    ).bind(params.run_id, nowIso),
    env.LEDGER.prepare(
      `UPDATE durable_experiment_runs
          SET status = 'cancelled',
              finished_at = COALESCE(finished_at, ?2),
              updated_at = ?2
        WHERE run_id = ?1`,
    ).bind(params.run_id, nowIso),
  ]);

  await appendDecision(env, {
    run_id: params.run_id,
    actor_kind: "operator",
    actor_id: params.owner_id,
    decision: "run_cancelled",
    reason_code: "operator_cancelled",
    detail: { reason: params.reason ?? null },
    created_at: nowIso,
  });

  return { run_id: params.run_id, status: "cancelled" };
}

/**
 * Rollback disables new claims and upload grants, closes active attempts,
 * preserves already-verified objects, reports unresolved parts, and never
 * forwards held jobs to any billable provider.
 */
export async function rollbackDurableExperimentRun(
  env: Pick<Env, "LEDGER" | "ARTIFACTS">,
  params: { run_id: string; owner_id: string; reason?: string },
  clock: ClockFn = DEFAULT_CLOCK,
): Promise<{
  run_id: string;
  status: "rolled_back";
  closed_attempts: string[];
  preserved_verified_parts: string[];
  unresolved_parts: string[];
  forwarded_to_billable_provider: false;
}> {
  await ensureDurableSessionSchema(env);
  const nowIso = clock().toISOString();
  const run = await env.LEDGER.prepare(
    `SELECT * FROM durable_experiment_runs WHERE run_id = ?1`,
  ).bind(params.run_id).first<DurableRunRecord>();
  if (!run) throw new DurableControlError(`Durable run '${params.run_id}' not found`, "run_not_found", 404);
  if (!params.owner_id.trim()) {
    throw new DurableControlError("Operator owner identity is required", "missing_operator_owner", 403);
  }
  if (run.owner_id !== params.owner_id) {
    await appendDecision(env, {
      run_id: params.run_id,
      actor_kind: "operator",
      actor_id: params.owner_id,
      decision: "rollback_rejected",
      reason_code: "wrong_owner",
      created_at: nowIso,
    });
    throw new DurableControlError("Operator does not own this run", "wrong_owner", 403);
  }

  const activeAttempts = await env.LEDGER.prepare(
    `SELECT attempt_id FROM durable_experiment_attempts WHERE run_id = ?1 AND status = 'active'`,
  ).bind(params.run_id).all<{ attempt_id: string }>();
  const closedIds = (activeAttempts.results ?? []).map((a) => a.attempt_id);

  await env.LEDGER.batch([
    env.LEDGER.prepare(
      `UPDATE durable_session_grants
          SET revoked_at = COALESCE(revoked_at, ?2),
              revoke_reason = COALESCE(revoke_reason, 'run_rollback')
        WHERE run_id = ?1`,
    ).bind(params.run_id, nowIso),
    env.LEDGER.prepare(
      `UPDATE durable_experiment_attempts
          SET status = 'closed_rollback',
              close_reason = 'run_rollback',
              updated_at = ?2
        WHERE run_id = ?1 AND status = 'active'`,
    ).bind(params.run_id, nowIso),
    env.LEDGER.prepare(
      `UPDATE durable_experiment_parts
          SET status = 'on_hold',
              active_attempt_id = NULL,
              lease_expires_at = NULL,
              replacement_authorized_generation = attempt_count,
              updated_at = ?2
        WHERE run_id = ?1 AND accepted_attempt_id IS NULL`,
    ).bind(params.run_id, nowIso),
    env.LEDGER.prepare(
      `UPDATE durable_experiment_runs
          SET status = 'rolled_back',
              rollback_active = 1,
              finished_at = COALESCE(finished_at, ?2),
              updated_at = ?2
        WHERE run_id = ?1`,
    ).bind(params.run_id, nowIso),
  ]);

  const partsRows = await env.LEDGER.prepare(
    `SELECT * FROM durable_experiment_parts WHERE run_id = ?1 ORDER BY part_index ASC`,
  ).bind(params.run_id).all<DurablePartRecord>();
  const parts = partsRows.results ?? [];

  const preservedVerifiedParts: string[] = [];
  const unresolvedParts: string[] = [];
  for (const p of parts) {
    if (p.accepted_attempt_id && p.accepted_r2_key && p.accepted_output_sha256) {
      const obj = await env.ARTIFACTS.get(p.accepted_r2_key);
      if (obj) {
        if ((await sha256HexR2Object(obj)) === p.accepted_output_sha256) {
          preservedVerifiedParts.push(p.part_id);
          continue;
        }
      }
    }
    unresolvedParts.push(p.part_id);
  }

  await appendDecision(env, {
    run_id: params.run_id,
    actor_kind: "operator",
    actor_id: params.owner_id,
    decision: "run_rolled_back",
    reason_code: "operator_rollback",
    detail: {
      reason: params.reason ?? null,
      closed_attempts: closedIds,
      preserved_verified_parts: preservedVerifiedParts,
      unresolved_parts: unresolvedParts,
    },
    created_at: nowIso,
  });

  return {
    run_id: params.run_id,
    status: "rolled_back",
    closed_attempts: closedIds,
    preserved_verified_parts: preservedVerifiedParts,
    unresolved_parts: unresolvedParts,
    forwarded_to_billable_provider: false,
  };
}

export async function revokeDurableSessionGrants(
  env: Pick<Env, "LEDGER">,
  params: {
    run_id: string;
    owner_id: string;
    grant_id?: string;
    session_id?: string;
    reason?: string;
  },
  clock: ClockFn = DEFAULT_CLOCK,
): Promise<{
  run_id: string;
  revoked_grant_ids: string[];
  closed_attempts: string[];
  held_parts: string[];
  run_status: DurableRunStatus;
}> {
  await ensureDurableSessionSchema(env);
  const nowIso = clock().toISOString();
  const ownerId = params.owner_id.trim();
  if (!ownerId) {
    throw new DurableControlError("Operator owner identity is required", "missing_operator_owner", 403);
  }
  const run = await env.LEDGER.prepare(
    `SELECT * FROM durable_experiment_runs WHERE run_id = ?1`,
  ).bind(params.run_id).first<DurableRunRecord>();
  if (!run) {
    throw new DurableControlError(`Durable run '${params.run_id}' not found`, "run_not_found", 404);
  }
  if (run.owner_id !== ownerId) {
    await appendDecision(env, {
      run_id: params.run_id,
      actor_kind: "operator",
      actor_id: ownerId,
      decision: "revoke_grants_rejected",
      reason_code: "wrong_owner",
      created_at: nowIso,
    });
    throw new DurableControlError("Operator does not own this run", "wrong_owner", 403);
  }

  const grantFilter = params.grant_id?.trim() || null;
  const sessionFilter = params.session_id?.trim() || null;
  const grantsRows = await env.LEDGER.prepare(
    `SELECT * FROM durable_session_grants
      WHERE run_id = ?1
        AND revoked_at IS NULL
        AND (?2 IS NULL OR grant_id = ?2)
        AND (?3 IS NULL OR session_id = ?3)`,
  ).bind(params.run_id, grantFilter, sessionFilter).all<DurableGrantRecord>();
  const targetGrants = grantsRows.results ?? [];
  const revokedGrantIds = targetGrants.map((g) => g.grant_id);
  const revokeReason = params.reason?.trim() || "operator_revoked";

  const closedAttempts: string[] = [];
  const heldParts: string[] = [];

  for (const g of targetGrants) {
    await env.LEDGER.prepare(
      `UPDATE durable_session_grants
          SET revoked_at = ?2, revoke_reason = ?3
        WHERE grant_id = ?1 AND revoked_at IS NULL`,
    ).bind(g.grant_id, nowIso, revokeReason).run();

    const activeAtts = await env.LEDGER.prepare(
      `SELECT attempt_id, part_id
         FROM durable_experiment_attempts
        WHERE run_id = ?1 AND grant_id = ?2 AND status = 'active'`,
    ).bind(params.run_id, g.grant_id).all<{ attempt_id: string; part_id: string }>();

    for (const att of activeAtts.results ?? []) {
      const batchRes = await env.LEDGER.batch([
        env.LEDGER.prepare(
          `UPDATE durable_experiment_parts
              SET status = 'on_hold',
                  active_attempt_id = NULL,
                  lease_expires_at = NULL,
                  updated_at = ?4
            WHERE run_id = ?1
              AND part_id = ?2
              AND active_attempt_id = ?3
              AND accepted_attempt_id IS NULL`,
        ).bind(params.run_id, att.part_id, att.attempt_id, nowIso),
        env.LEDGER.prepare(
          `UPDATE durable_experiment_attempts
              SET status = 'expired_hold',
                  close_reason = 'grant_revoked',
                  updated_at = ?3
            WHERE attempt_id = ?1 AND run_id = ?2 AND status = 'active'`,
        ).bind(att.attempt_id, params.run_id, nowIso),
      ]);
      if (Number(batchRes[1]?.meta?.changes ?? 0) === 1) {
        closedAttempts.push(att.attempt_id);
      }
      if (Number(batchRes[0]?.meta?.changes ?? 0) === 1) {
        heldParts.push(att.part_id);
      }
    }
  }

  await env.LEDGER.prepare(
    `UPDATE durable_experiment_runs
        SET status = 'on_hold', updated_at = ?2
      WHERE run_id = ?1
        AND status IN ('pending', 'active')
        AND rollback_active = 0
        AND EXISTS (
          SELECT 1 FROM durable_experiment_parts p WHERE p.run_id = ?1 AND p.status = 'on_hold'
        )
        AND NOT EXISTS (
          SELECT 1 FROM durable_experiment_parts p
           WHERE p.run_id = ?1 AND p.status = 'claimed' AND p.lease_expires_at > ?2
        )`,
  ).bind(params.run_id, nowIso).run();

  const updatedRun = await env.LEDGER.prepare(
    `SELECT status FROM durable_experiment_runs WHERE run_id = ?1`,
  ).bind(params.run_id).first<{ status: DurableRunStatus }>();

  await appendDecision(env, {
    run_id: params.run_id,
    actor_kind: "operator",
    actor_id: ownerId,
    decision: "session_grants_revoked",
    reason_code: "operator_revoked_grant",
    detail: {
      revoked_grant_ids: revokedGrantIds,
      closed_attempts: closedAttempts,
      held_parts: heldParts,
      reason: revokeReason,
    },
    created_at: nowIso,
  });

  return {
    run_id: params.run_id,
    revoked_grant_ids: revokedGrantIds,
    closed_attempts: closedAttempts,
    held_parts: heldParts,
    run_status: updatedRun?.status ?? run.status,
  };
}

export interface RebuiltVerifiedPart {
  part_id: string;
  part_index: number;
  status: DurablePartStatus;
  accepted_attempt_id: string | null;
  accepted_receipt_id: string | null;
  accepted_r2_key: string | null;
  output_sha256: string | null;
  verified: boolean;
  byte_length: number | null;
  bytes: Uint8Array | null;
}

export interface RebuiltDurableExperimentView {
  run: DurableRunRecord;
  is_complete_and_verified: boolean;
  can_claim_success: boolean;
  parts: RebuiltVerifiedPart[];
  attempts: DurableAttemptRecord[];
  decisions: DurableDecisionRecord[];
  finish_decisions: DurableDecisionRecord[];
  combined_bytes: Uint8Array | null;
  combined_byte_length: number | null;
  combined_sha256: string | null;
}

/**
 * Rebuild the complete experiment state from D1 plus referenced verified R2
 * objects alone, with zero inherited client state and zero laptop dependence.
 */
export async function rebuildDurableExperimentView(
  env: Pick<Env, "LEDGER" | "ARTIFACTS">,
  runId: string,
): Promise<RebuiltDurableExperimentView> {
  return (await rebuildDurableSnapshot(env, runId)).view;
}

// Export needs the same rows and verified input used to rebuild the view.
// Keep them private so the inspection response never gains raw part fields.
async function rebuildDurableSnapshot(
  env: Pick<Env, "LEDGER" | "ARTIFACTS">,
  runId: string,
) {
  await ensureDurableSessionSchema(env);
  const run = await env.LEDGER.prepare(
    `SELECT * FROM durable_experiment_runs WHERE run_id = ?1`,
  ).bind(runId).first<DurableRunRecord>();
  if (!run) {
    throw new DurableControlError(`Durable run '${runId}' not found`, "run_not_found", 404);
  }

  const partsRows = await env.LEDGER.prepare(
    `SELECT * FROM durable_experiment_parts WHERE run_id = ?1 ORDER BY part_index ASC`,
  ).bind(runId).all<DurablePartRecord>();
  const attemptsRows = await env.LEDGER.prepare(
    `SELECT * FROM durable_experiment_attempts WHERE run_id = ?1 ORDER BY claimed_at ASC, generation ASC`,
  ).bind(runId).all<DurableAttemptRecord>();
  const decisionsRows = await env.LEDGER.prepare(
    `SELECT * FROM durable_experiment_decisions WHERE run_id = ?1 ORDER BY seq ASC`,
  ).bind(runId).all<DurableDecisionRecord>();

  const parts = partsRows.results ?? [];
  const attempts = attemptsRows.results ?? [];
  const decisions = decisionsRows.results ?? [];
  const finishDecisions = decisions.filter((d) => d.decision === "run_completed");

  const rebuiltParts: RebuiltVerifiedPart[] = [];
  let allVerified = parts.length === run.total_parts_count && parts.length > 0;
  let totalBytes = 0;

  const allowlisted = ALLOWLISTED_DURABLE_TASKS[run.task_id];
  let pinnedInputBytes: Uint8Array | null = null;
  if (
    allowlisted?.task_id === "partner-summary-evaluation@v1" ||
    allowlisted?.task_id === "simulator-comparison-audit@v1" ||
    allowlisted?.task_id === "mlip-refusal-audit@v1" ||
    allowlisted?.task_id === "error-geometry-audit@v1" ||
    allowlisted?.task_id === "trajectory-archive-stage@v1"
  ) {
    const inputObj = await env.ARTIFACTS.get(run.input_r2_key);
    if (inputObj) {
      const candidate = new Uint8Array(await inputObj.arrayBuffer());
      if ((await sha256HexBytes(candidate)) === run.input_sha256) {
        pinnedInputBytes = candidate;
      }
    }
  }

  let hasLargeStreamPart = false;

  for (const part of parts) {
    // Follow ONLY committed accepted_r2_key pointers from D1; uncommitted staged R2 objects are ignored.
    if (
      part.status !== "completed" ||
      !part.accepted_attempt_id ||
      !part.accepted_r2_key ||
      !part.accepted_output_sha256
    ) {
      allVerified = false;
      rebuiltParts.push({
        part_id: part.part_id,
        part_index: part.part_index,
        status: part.status,
        accepted_attempt_id: part.accepted_attempt_id,
        accepted_receipt_id: part.accepted_receipt_id,
        accepted_r2_key: part.accepted_r2_key,
        output_sha256: part.accepted_output_sha256,
        verified: false,
        byte_length: null,
        bytes: null,
      });
      continue;
    }

    const r2Obj = await env.ARTIFACTS.get(part.accepted_r2_key);
    if (!r2Obj) {
      allVerified = false;
      rebuiltParts.push({
        part_id: part.part_id,
        part_index: part.part_index,
        status: part.status,
        accepted_attempt_id: part.accepted_attempt_id,
        accepted_receipt_id: part.accepted_receipt_id,
        accepted_r2_key: part.accepted_r2_key,
        output_sha256: part.accepted_output_sha256,
        verified: false,
        byte_length: null,
        bytes: null,
      });
      continue;
    }

    const objSize = r2Obj.size;
    const isLarge = objSize > INLINE_BUFFER_MAX_BYTES;
    const rawBytes = isLarge ? null : new Uint8Array(await r2Obj.arrayBuffer());
    const actualSha = rawBytes
      ? await sha256HexBytes(rawBytes)
      : await sha256HexR2Object(r2Obj);
    let payloadValid = false;
    if (actualSha === part.accepted_output_sha256) {
      if (
        (allowlisted?.task_id === "partner-summary-evaluation@v1" ||
          allowlisted?.task_id === "simulator-comparison-audit@v1" ||
          allowlisted?.task_id === "mlip-refusal-audit@v1" ||
          allowlisted?.task_id === "error-geometry-audit@v1" ||
          allowlisted?.task_id === "trajectory-archive-stage@v1") &&
        !pinnedInputBytes
      ) {
        payloadValid = false;
      } else {
        try {
          if (rawBytes) {
            await validateDurablePartPayloadBytes(allowlisted, part, rawBytes, pinnedInputBytes);
          } else if (allowlisted?.task_id === "trajectory-archive-stage@v1") {
            validateTrajectoryPartMetadata(part, objSize, actualSha, pinnedInputBytes);
          } else if (!allowlisted || allowlisted.bytes_per_row !== null) {
            if (objSize !== part.expected_bytes) {
              throw new DurableControlError("Size mismatch", "unexpected_byte_length", 422);
            }
          }
          payloadValid = true;
        } catch {
          payloadValid = false;
        }
      }
    }
    const verified = payloadValid;
    if (!verified) {
      allVerified = false;
    } else {
      totalBytes += objSize;
      if (isLarge) hasLargeStreamPart = true;
    }

    rebuiltParts.push({
      part_id: part.part_id,
      part_index: part.part_index,
      status: part.status,
      accepted_attempt_id: part.accepted_attempt_id,
      accepted_receipt_id: part.accepted_receipt_id,
      accepted_r2_key: part.accepted_r2_key,
      output_sha256: part.accepted_output_sha256,
      verified,
      byte_length: verified ? objSize : null,
      bytes: verified ? rawBytes : null,
    });
  }

  let combinedBytes: Uint8Array | null = null;
  let combinedByteLength: number | null = null;
  let combinedSha256: string | null = null;
  const canClaimSuccess =
    allVerified &&
    run.status === "completed" &&
    run.rollback_active === 0 &&
    finishDecisions.length === 1;

  if (canClaimSuccess) {
    if (!hasLargeStreamPart && totalBytes <= INLINE_BUFFER_MAX_BYTES * 2) {
      combinedBytes = new Uint8Array(totalBytes);
      let offset = 0;
      for (const part of rebuiltParts) {
        combinedBytes.set(part.bytes!, offset);
        offset += part.bytes!.byteLength;
      }
      combinedByteLength = totalBytes;
      combinedSha256 = await sha256HexBytes(combinedBytes);
    } else {
      const streamRes = await computeCombinedSha256Streaming(
        env.ARTIFACTS,
        rebuiltParts.map((p) => p.accepted_r2_key!),
      );
      combinedByteLength = streamRes.totalBytes;
      combinedSha256 = streamRes.sha256;
    }
  }

  const view: RebuiltDurableExperimentView = {
    run,
    is_complete_and_verified: allVerified,
    can_claim_success: canClaimSuccess,
    parts: rebuiltParts,
    attempts,
    decisions,
    finish_decisions: finishDecisions,
    combined_bytes: combinedBytes,
    combined_byte_length: combinedByteLength,
    combined_sha256: combinedSha256,
  };
  return { view, parts, pinnedInputBytes };
}

export interface ExportedDurableDeviceProvenance {
  runtime: string | null;
  device_kind: string | null;
  cuda_used: boolean;
  gpu_name: string | null;
  compute_capability: string | null;
  cuda_driver_version: number | null;
  vram_mib: number | null;
  ptx_sha256: string | null;
  kernel_elapsed_us: number | null;
  dtype_assertions: string[];
}

export interface OfflineDurableRunExportBundle {
  format: "dev.lupine.durable-run/v1";
  category: DurableTaskCategory;
  outside_mlip_release_gate: boolean;
  run: {
    run_id: string;
    task_id: string;
    entrypoint: string;
    fixture_id: string;
    source_commit: string;
    spec_sha256: string;
    input_sha256: string;
    verified_input_base64?: string | null;
    expected_runner_revision: string;
    transformation?: string;
    dependency_lock_sha256?: string;
    seed?: number;
    precision: string;
    packing: string;
    units: string;
    split: string;
    max_concurrent_claims: number;
    total_parts_count: number;
    status: DurableRunStatus;
    rollback_active: boolean;
    can_claim_success: boolean;
    is_complete_and_verified: boolean;
    combined_sha256: string | null;
    combined_byte_length: number | null;
    created_at: string;
    updated_at: string;
    finished_at: string | null;
  };
  parts: Array<{
    part_id: string;
    part_index: number;
    start_row: number;
    end_row: number;
    expected_bytes: number;
    input_sha256: string;
    status: DurablePartStatus;
    verified: boolean;
    attempt_count: number;
    replacement_authorized_generation: number;
    accepted_attempt_id: string | null;
    accepted_receipt_id: string | null;
    output_sha256: string | null;
    byte_length: number | null;
    verified_bytes_base64: string | null;
  }>;
  attempts: Array<{
    attempt_id: string;
    part_id: string;
    generation: number;
    session_id: string;
    runner_revision: string;
    environment_digest: string;
    status: DurableAttemptStatus;
    claimed_at: string;
    heartbeat_at: string;
    lease_expires_at: string;
    receipt_id: string | null;
    close_reason: string | null;
    device: ExportedDurableDeviceProvenance;
  }>;
  decisions: Array<{
    seq: number;
    decision_id: string;
    part_id: string | null;
    attempt_id: string | null;
    actor_kind: "operator" | "worker" | "session" | "workflow";
    decision: string;
    reason_code: string;
    created_at: string;
  }>;
}

function sanitizeExportDeviceProvenance(deviceJson: string): ExportedDurableDeviceProvenance {
  let raw: Record<string, unknown> = {};
  try {
    const parsed = JSON.parse(deviceJson) as unknown;
    if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) {
      raw = parsed as Record<string, unknown>;
    }
  } catch {
    // keep empty record
  }
  const strOrNull = (v: unknown): string | null =>
    typeof v === "string" && v.trim().length > 0 ? v.trim() : null;
  const intOrNull = (v: unknown): number | null =>
    typeof v === "number" && Number.isFinite(v) ? Math.trunc(v) : null;
  const dtypes = Array.isArray(raw.dtype_assertions)
    ? raw.dtype_assertions.filter((x): x is string => typeof x === "string")
    : [];
  return {
    runtime: strOrNull(raw.runtime),
    device_kind: strOrNull(raw.device_kind) ?? strOrNull(raw.kind),
    cuda_used: raw.cuda_used === true,
    gpu_name: strOrNull(raw.gpu_name),
    compute_capability: strOrNull(raw.compute_capability),
    cuda_driver_version: intOrNull(raw.cuda_driver_version),
    vram_mib: intOrNull(raw.vram_mib),
    ptx_sha256: strOrNull(raw.ptx_sha256),
    kernel_elapsed_us: intOrNull(raw.kernel_elapsed_us),
    dtype_assertions: dtypes,
  };
}

/**
 * Export an offline-verifiable `dev.lupine.durable-run/v1` bundle for Lupine
 * Desktop distribution. Embeds ONLY D1-accepted, SHA-256-verified R2 part
 * bytes and strips operator emails, account identifiers, and host paths.
 */
export async function exportDurableExperimentBundle(
  env: Pick<Env, "LEDGER" | "ARTIFACTS">,
  runId: string,
): Promise<OfflineDurableRunExportBundle> {
  const { view, parts, pinnedInputBytes } = await rebuildDurableSnapshot(env, runId);
  const rawPartMap = new Map<string, DurablePartRecord>();
  for (const row of parts) {
    rawPartMap.set(row.part_id, row);
  }
  const parsedSpec = JSON.parse(view.run.spec_json) as Partial<DurableExperimentSpecInput>;
  const allowlisted = ALLOWLISTED_DURABLE_TASKS[view.run.task_id];
  const category: DurableTaskCategory =
    allowlisted?.category ??
    (view.run.category === "scientific_batch" || view.run.category === "partner_on_site_summary"
      ? view.run.category
      : "pipeline_check");
  const outsideMlipReleaseGate =
    allowlisted?.outside_mlip_release_gate ?? (category === "pipeline_check");

  // Other tasks do not need the input during rebuild. Also retry if it was
  // missing or failed verification, without changing the part verdicts.
  const inputObj = pinnedInputBytes ? null : await env.ARTIFACTS.get(view.run.input_r2_key);
  const inputBytes = pinnedInputBytes ?? (inputObj && new Uint8Array(await inputObj.arrayBuffer()));
  let verifiedInputBase64: string | null = null;
  if (
    inputBytes &&
    inputBytes.byteLength <= 1_048_576 &&
    (pinnedInputBytes !== null || (await sha256HexBytes(inputBytes)) === view.run.input_sha256)
  ) {
    verifiedInputBase64 = bytesToBase64(inputBytes);
  }

  return {
    format: "dev.lupine.durable-run/v1",
    category,
    outside_mlip_release_gate: outsideMlipReleaseGate,
    run: {
      run_id: view.run.run_id,
      task_id: view.run.task_id,
      entrypoint: view.run.entrypoint,
      fixture_id: String(parsedSpec.fixture_id ?? ""),
      source_commit: String(parsedSpec.source_commit ?? ""),
      spec_sha256: view.run.spec_sha256,
      input_sha256: view.run.input_sha256,
      verified_input_base64: verifiedInputBase64,
      expected_runner_revision: view.run.expected_runner_revision,
      transformation: String(parsedSpec.transformation ?? ""),
      dependency_lock_sha256: String(parsedSpec.dependency_lock_sha256 ?? ""),
      seed: typeof parsedSpec.seed === "number" && Number.isFinite(parsedSpec.seed) ? Math.trunc(parsedSpec.seed) : 0,
      precision: String(parsedSpec.precision ?? ""),
      packing: String(parsedSpec.packing ?? ""),
      units: String(parsedSpec.units ?? ""),
      split: String(parsedSpec.split ?? ""),
      max_concurrent_claims: view.run.max_concurrent_claims,
      total_parts_count: view.run.total_parts_count,
      status: view.run.status,
      rollback_active: view.run.rollback_active === 1,
      can_claim_success: view.can_claim_success,
      is_complete_and_verified: view.is_complete_and_verified,
      combined_sha256: view.combined_sha256,
      combined_byte_length: view.combined_byte_length,
      created_at: view.run.created_at,
      updated_at: view.run.updated_at,
      finished_at: view.run.finished_at,
    },
    parts: view.parts.map((rebuilt) => {
      const dbPart = rawPartMap.get(rebuilt.part_id);
      const verifiedBytes =
        rebuilt.verified && rebuilt.bytes ? bytesToBase64(rebuilt.bytes) : null;
      return {
        part_id: rebuilt.part_id,
        part_index: rebuilt.part_index,
        start_row: dbPart?.start_row ?? 0,
        end_row: dbPart?.end_row ?? 0,
        expected_bytes: dbPart?.expected_bytes ?? 0,
        input_sha256: dbPart?.input_sha256 ?? view.run.input_sha256,
        status: rebuilt.status,
        verified: rebuilt.verified,
        attempt_count: dbPart?.attempt_count ?? 0,
        replacement_authorized_generation: dbPart?.replacement_authorized_generation ?? 0,
        accepted_attempt_id: rebuilt.accepted_attempt_id,
        accepted_receipt_id: rebuilt.accepted_receipt_id,
        output_sha256: rebuilt.output_sha256,
        byte_length: rebuilt.verified ? rebuilt.byte_length : null,
        verified_bytes_base64: verifiedBytes,
      };
    }),
    attempts: view.attempts.map((att) => ({
      attempt_id: att.attempt_id,
      part_id: att.part_id,
      generation: att.generation,
      session_id: att.session_id,
      runner_revision: att.runner_revision,
      environment_digest: att.environment_digest,
      status: att.status,
      claimed_at: att.claimed_at,
      heartbeat_at: att.heartbeat_at,
      lease_expires_at: att.lease_expires_at,
      receipt_id: att.receipt_id,
      close_reason: att.close_reason,
      device: sanitizeExportDeviceProvenance(att.device_json),
    })),
    decisions: view.decisions.map((dec) => ({
      seq: dec.seq,
      decision_id: dec.decision_id,
      part_id: dec.part_id,
      attempt_id: dec.attempt_id,
      actor_kind: dec.actor_kind,
      decision: dec.decision,
      reason_code: dec.reason_code,
      created_at: dec.created_at,
    })),
  };
}

function base64ToBytes(b64: string): Uint8Array {
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i += 1) out[i] = bin.charCodeAt(i);
  return out;
}

function bytesToBase64(bytes: Uint8Array): string {
  let bin = "";
  for (let i = 0; i < bytes.byteLength; i += 1) bin += String.fromCharCode(bytes[i]);
  return btoa(bin);
}

function timingSafeEqualFixed(a: string, b: string): boolean {
  if (a.length !== b.length) return false;
  let diff = 0;
  for (let i = 0; i < a.length; i += 1) {
    diff |= a.charCodeAt(i) ^ b.charCodeAt(i);
  }
  return diff === 0;
}

export async function resolveDurableTenantOperatorId(
  authorization: string | undefined,
  env: Pick<Env, "DURABLE_TENANT_TOKENS_JSON">,
): Promise<string | null> {
  const rawJson = env.DURABLE_TENANT_TOKENS_JSON?.trim();
  if (!rawJson) return null;
  const bearer = extractBearerToken(authorization);
  if (!bearer.startsWith("lptenant_") || bearer.length < 24) return null;

  let parsed: unknown;
  try {
    parsed = JSON.parse(rawJson);
  } catch {
    return null;
  }
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) return null;

  const presentedSha = await sha256HexText(bearer);
  let matchedTenant: string | null = null;
  for (const [rawKey, rawTenant] of Object.entries(parsed as Record<string, unknown>)) {
    if (typeof rawTenant !== "string" || !rawTenant.trim()) continue;
    const expectedSha = rawKey.startsWith("sha256:")
      ? rawKey.slice(7).trim().toLowerCase()
      : /^[0-9a-f]{64}$/i.test(rawKey.trim())
        ? rawKey.trim().toLowerCase()
        : await sha256HexText(rawKey.trim());
    if (timingSafeEqualFixed(expectedSha, presentedSha)) {
      matchedTenant = rawTenant.trim();
    }
  }
  return matchedTenant;
}

export interface DurableRouteAuth {
  authorization?: string;
  operatorId?: string;
  internalTrusted?: boolean;
  tenantScoped?: boolean;
}

export async function resolveDurableOperatorAuthFromRequest(
  request: Request,
  env: Pick<Env, "DURABLE_TENANT_TOKENS_JSON" | "INTERNAL_TASK_TOKEN" | "DEV_MODE">,
): Promise<DurableRouteAuth> {
  const authorization = request.headers.get("Authorization") ?? undefined;
  const tenantOperatorId = await resolveDurableTenantOperatorId(authorization, env);
  if (tenantOperatorId) {
    return {
      authorization,
      operatorId: tenantOperatorId,
      tenantScoped: true,
      internalTrusted: false,
    };
  }
  const internalToken = env.INTERNAL_TASK_TOKEN?.trim();
  const presentedInternal = request.headers.get("X-Internal-Token") ?? "";
  const internalTrusted = Boolean(
    internalToken && presentedInternal && timingSafeEqualFixed(presentedInternal, internalToken),
  );
  if (internalTrusted || env.DEV_MODE === "true") {
    return {
      authorization,
      operatorId:
        request.headers.get("X-Lupine-Operator-Id")?.trim() ||
        request.headers.get("Cf-Access-Authenticated-User-Email")?.trim() ||
        undefined,
      internalTrusted,
      tenantScoped: false,
    };
  }
  return {
    authorization,
    operatorId: request.headers.get("Cf-Access-Authenticated-User-Email")?.trim() || undefined,
    internalTrusted: false,
    tenantScoped: false,
  };
}

function resolveAuthenticatedOwnerId(
  auth: DurableRouteAuth,
  bodyOwnerId?: unknown,
): string {
  const bodyStr = typeof bodyOwnerId === "string" ? bodyOwnerId.trim() : "";
  if (auth.operatorId && auth.operatorId.trim().length > 0) {
    const op = auth.operatorId.trim();
    if (bodyStr && bodyStr !== op) {
      throw new DurableControlError(
        "Authenticated operator cannot spoof a different owner_id",
        "wrong_owner",
        403,
      );
    }
    return op;
  }
  if (auth.tenantScoped) {
    throw new DurableControlError("Missing scoped tenant identity", "missing_operator_owner", 403);
  }
  return bodyStr;
}

async function assertOperatorOwnsRun(
  env: Pick<Env, "LEDGER">,
  runId: string,
  ownerId: string,
  rejectionDecision: string,
  clock: ClockFn,
): Promise<DurableRunRecord> {
  await ensureDurableSessionSchema(env);
  const trimmedOwner = ownerId.trim();
  if (!trimmedOwner) {
    throw new DurableControlError(
      "Authenticated operator owner identity is required",
      "missing_operator_owner",
      403,
    );
  }
  const run = await env.LEDGER.prepare(
    `SELECT * FROM durable_experiment_runs WHERE run_id = ?1`,
  ).bind(runId).first<DurableRunRecord>();
  if (!run) {
    throw new DurableControlError(`Durable run '${runId}' not found`, "run_not_found", 404);
  }
  if (run.owner_id !== trimmedOwner) {
    await appendDecision(env, {
      run_id: runId,
      actor_kind: "operator",
      actor_id: trimmedOwner,
      decision: rejectionDecision,
      reason_code: "wrong_owner",
      created_at: clock().toISOString(),
    });
    throw new DurableControlError("Operator does not own this run", "wrong_owner", 403);
  }
  return run;
}

/**
 * Cryptographically verify an exported `dev.lupine.durable-run/v1` bundle and
 * restore it into D1 + create-only content-addressed R2 under the authenticated
 * tenant (`owner_id`), refusing existing run collisions, tampered digests, or
 * leaked partner coordinates.
 */
export async function restoreDurableExperimentBundle(
  env: Pick<Env, "LEDGER" | "ARTIFACTS">,
  params: {
    owner_id: string;
    bundle: OfflineDurableRunExportBundle;
    target_run_id?: string;
    input_base64?: string;
    reason?: string;
  },
  clock: ClockFn = DEFAULT_CLOCK,
): Promise<{
  run_id: string;
  source_run_id: string;
  owner_id: string;
  status: DurableRunStatus;
  can_claim_success: boolean;
  restored_verified_parts: string[];
  combined_sha256: string | null;
}> {
  await ensureDurableSessionSchema(env);
  const nowIso = clock().toISOString();
  const ownerId = params.owner_id.trim();
  if (!ownerId) {
    throw new DurableControlError("Operator owner identity is required", "missing_operator_owner", 403);
  }

  const bundle = params.bundle;
  if (!bundle || typeof bundle !== "object" || bundle.format !== "dev.lupine.durable-run/v1" || !bundle.run) {
    throw new DurableControlError("Restore requires a valid dev.lupine.durable-run/v1 bundle", "invalid_restore_bundle", 422);
  }
  const allowlisted = ALLOWLISTED_DURABLE_TASKS[bundle.run.task_id];
  if (!allowlisted) {
    throw new DurableControlError(`Task '${bundle.run.task_id}' is not allowlisted`, "unallowlisted_task", 403);
  }
  if (
    bundle.run.entrypoint !== allowlisted.entrypoint ||
    bundle.category !== allowlisted.category ||
    bundle.outside_mlip_release_gate !== allowlisted.outside_mlip_release_gate
  ) {
    throw new DurableControlError(
      "Restore bundle task category or release-gate boundary disagrees with allowlist",
      "invalid_restore_bundle",
      422,
    );
  }

  const sourceRunId = String(bundle.run.run_id ?? "").trim();
  const targetRunId = (params.target_run_id?.trim() || sourceRunId).trim();
  if (!sourceRunId || !targetRunId) {
    throw new DurableControlError("Bundle run_id must be non-empty", "invalid_restore_bundle", 422);
  }
  if (!isLowerHex64(bundle.run.spec_sha256) || !isLowerHex64(bundle.run.input_sha256)) {
    throw new DurableControlError("Bundle spec_sha256 or input_sha256 is malformed", "invalid_restore_bundle", 422);
  }

  const existing = await env.LEDGER.prepare(
    `SELECT run_id FROM durable_experiment_runs WHERE run_id = ?1`,
  ).bind(targetRunId).first<{ run_id: string }>();
  if (existing) {
    throw new DurableControlError(
      `Durable run '${targetRunId}' already exists; pass a fresh target_run_id for non-destructive restore`,
      "run_already_exists",
      409,
    );
  }

  const inputB64 = params.input_base64 ?? bundle.run.verified_input_base64 ?? null;
  if (!inputB64 || typeof inputB64 !== "string") {
    throw new DurableControlError(
      "Restore requires verified_input_base64 in bundle or explicit input_base64",
      "missing_input_payload",
      422,
    );
  }
  const inputBytes = base64ToBytes(inputB64);
  const actualInputSha = await sha256HexBytes(inputBytes);
  if (actualInputSha !== bundle.run.input_sha256) {
    throw new DurableControlError(
      `Input SHA-256 mismatch during restore: expected ${bundle.run.input_sha256}, got ${actualInputSha}`,
      "input_sha256_mismatch",
      422,
    );
  }

  if (!Array.isArray(bundle.parts) || bundle.parts.length === 0 || bundle.parts.length !== bundle.run.total_parts_count) {
    throw new DurableControlError("Restore bundle parts count disagrees with total_parts_count", "invalid_restore_bundle", 422);
  }
  const sortedParts = [...bundle.parts].sort((a, b) => a.part_index - b.part_index);
  for (let i = 0; i < sortedParts.length; i += 1) {
    const p = sortedParts[i];
    if (p.part_index !== i || !p.part_id.trim() || p.input_sha256 !== bundle.run.input_sha256) {
      throw new DurableControlError(`Invalid part metadata at index ${i}`, "invalid_restore_bundle", 422);
    }
    const expectedPartBytes =
      allowlisted.bytes_per_row === null ? 0 : (p.end_row - p.start_row) * allowlisted.bytes_per_row;
    if (p.expected_bytes !== expectedPartBytes) {
      throw new DurableControlError(`Part '${p.part_id}' expected_bytes mismatch`, "invalid_restore_bundle", 422);
    }
  }

  const reconstructedSpec: DurableExperimentSpecInput = {
    task_id: bundle.run.task_id,
    entrypoint: bundle.run.entrypoint,
    fixture_id: bundle.run.fixture_id,
    source_commit: bundle.run.source_commit,
    input_sha256: bundle.run.input_sha256,
    transformation: bundle.run.transformation ?? "",
    packing: bundle.run.packing,
    units: bundle.run.units,
    code_version: bundle.run.expected_runner_revision,
    dependency_lock_sha256:
      bundle.run.dependency_lock_sha256 && bundle.run.dependency_lock_sha256.length > 0
        ? bundle.run.dependency_lock_sha256
        : "0".repeat(64),
    precision: bundle.run.precision,
    split: bundle.run.split,
    seed: typeof bundle.run.seed === "number" ? bundle.run.seed : 0,
    parts: sortedParts.map((p) => ({
      part_id: p.part_id,
      part_index: p.part_index,
      start_row: p.start_row,
      end_row: p.end_row,
    })),
  };
  validateAllowlistedTask(reconstructedSpec);
  validateTaskInputPayload(allowlisted, reconstructedSpec, inputBytes);

  const computedSpec = await computeCanonicalSpecSha256(reconstructedSpec, allowlisted.category);
  if (
    bundle.run.transformation !== undefined &&
    bundle.run.dependency_lock_sha256 !== undefined &&
    bundle.run.transformation !== "" &&
    computedSpec.specSha256 !== bundle.run.spec_sha256
  ) {
    throw new DurableControlError(
      `Canonical spec_sha256 mismatch during restore: expected ${bundle.run.spec_sha256}, got ${computedSpec.specSha256}`,
      "spec_sha256_mismatch",
      422,
    );
  }

  let prevSeq = 0;
  let finishDecisions = 0;
  for (const dec of bundle.decisions ?? []) {
    if (typeof dec.seq !== "number" || dec.seq <= prevSeq) {
      throw new DurableControlError("Bundle decisions must have strictly increasing seq", "invalid_restore_bundle", 422);
    }
    prevSeq = dec.seq;
    if (dec.decision === "run_completed") finishDecisions += 1;
  }

  const rekey = targetRunId !== sourceRunId;
  const mapAttemptId = (id: string) => (rekey ? `restored:${targetRunId}:${id}` : id);
  const mapDecisionId = (id: string) => (rekey ? `restored:${targetRunId}:${id}` : id);

  const attemptByOrigId = new Map<string, OfflineDurableRunExportBundle["attempts"][number]>();
  for (const att of bundle.attempts ?? []) {
    if (attemptByOrigId.has(att.attempt_id)) {
      throw new DurableControlError(`Duplicate attempt_id '${att.attempt_id}' in restore bundle`, "invalid_restore_bundle", 422);
    }
    attemptByOrigId.set(att.attempt_id, att);
  }

  const decodedPartBytes = new Map<string, Uint8Array>();
  const restoredVerifiedParts: string[] = [];
  let allVerified = sortedParts.length === bundle.run.total_parts_count;
  let totalCombinedLen = 0;

  for (const part of sortedParts) {
    if (part.verified) {
      if (
        part.status !== "completed" ||
        !part.accepted_attempt_id ||
        !part.accepted_receipt_id ||
        !isLowerHex64(part.output_sha256) ||
        typeof part.verified_bytes_base64 !== "string"
      ) {
        throw new DurableControlError(`Verified part '${part.part_id}' missing required fields`, "invalid_restore_bundle", 422);
      }
      const att = attemptByOrigId.get(part.accepted_attempt_id);
      if (!att || att.part_id !== part.part_id || att.status !== "completed") {
        throw new DurableControlError(`Verified part '${part.part_id}' references invalid attempt`, "invalid_restore_bundle", 422);
      }
      const raw = base64ToBytes(part.verified_bytes_base64);
      const actualSha = await sha256HexBytes(raw);
      if (actualSha !== part.output_sha256 || part.byte_length !== raw.byteLength) {
        throw new DurableControlError(`Verified part '${part.part_id}' failed SHA-256 verification`, "corrupted_blob", 422);
      }
      await validateDurablePartPayloadBytes(
        allowlisted,
        part,
        raw,
        allowlisted.task_id === "partner-summary-evaluation@v1" ||
          allowlisted.task_id === "simulator-comparison-audit@v1" ||
          allowlisted.task_id === "mlip-refusal-audit@v1" ||
          allowlisted.task_id === "error-geometry-audit@v1"
          ? inputBytes
          : null,
      );
      decodedPartBytes.set(part.part_id, raw);
      restoredVerifiedParts.push(part.part_id);
      totalCombinedLen += raw.byteLength;
    } else {
      allVerified = false;
      if (part.status === "completed" || part.verified_bytes_base64 !== null) {
        throw new DurableControlError(`Unverified part '${part.part_id}' has inconsistent state`, "invalid_restore_bundle", 422);
      }
    }
  }

  const expectedSuccess =
    allVerified &&
    bundle.run.status === "completed" &&
    !bundle.run.rollback_active &&
    finishDecisions === 1;
  if (bundle.run.is_complete_and_verified !== allVerified || bundle.run.can_claim_success !== expectedSuccess) {
    throw new DurableControlError("Bundle completion flags violate durable ledger invariants", "invalid_restore_bundle", 422);
  }
  if (expectedSuccess) {
    const combined = new Uint8Array(totalCombinedLen);
    let offset = 0;
    for (const p of sortedParts) {
      const b = decodedPartBytes.get(p.part_id)!;
      combined.set(b, offset);
      offset += b.byteLength;
    }
    const actualCombinedSha = await sha256HexBytes(combined);
    if (bundle.run.combined_sha256 !== actualCombinedSha || bundle.run.combined_byte_length !== totalCombinedLen) {
      throw new DurableControlError("Bundle combined_sha256 disagrees with verified part bytes", "corrupted_blob", 422);
    }
  }

  const inputR2Key = `durable-runs/inputs/sha256/${bundle.run.input_sha256}`;
  await putCreateOnlyContentAddressedR2(
    env.ARTIFACTS,
    inputR2Key,
    inputBytes,
    bundle.run.input_sha256,
    allowlisted.content_type,
  );

  const partR2Keys = new Map<string, string>();
  for (const part of sortedParts) {
    if (part.verified && part.output_sha256) {
      const key = `durable-runs/${targetRunId}/verified/${part.part_id}/sha256/${part.output_sha256}.bin`;
      await putCreateOnlyContentAddressedR2(
        env.ARTIFACTS,
        key,
        decodedPartBytes.get(part.part_id)!,
        part.output_sha256,
      );
      partR2Keys.set(part.part_id, key);
    }
  }

  const stmts: D1PreparedStatement[] = [
    env.LEDGER.prepare(
      `INSERT INTO durable_experiment_runs
        (run_id, owner_id, task_id, entrypoint, category, spec_json, spec_sha256,
         input_sha256, input_r2_key, expected_runner_revision, max_concurrent_claims,
         total_parts_count, status, rollback_active, created_at, updated_at, finished_at)
       VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)`,
    ).bind(
      targetRunId,
      ownerId,
      allowlisted.task_id,
      allowlisted.entrypoint,
      allowlisted.category,
      computedSpec.canonicalJson,
      bundle.run.spec_sha256,
      bundle.run.input_sha256,
      inputR2Key,
      bundle.run.expected_runner_revision,
      Math.max(1, Math.trunc(bundle.run.max_concurrent_claims)),
      bundle.run.total_parts_count,
      bundle.run.status,
      bundle.run.rollback_active ? 1 : 0,
      bundle.run.created_at,
      nowIso,
      bundle.run.finished_at,
    ),
  ];

  for (const part of sortedParts) {
    const restoredPartStatus: DurablePartStatus =
      part.status === "claimed" ? "on_hold" : part.status;
    stmts.push(
      env.LEDGER.prepare(
        `INSERT INTO durable_experiment_parts
          (run_id, part_id, part_index, start_row, end_row, expected_bytes, input_sha256,
           status, active_attempt_id, lease_expires_at, accepted_attempt_id, accepted_output_sha256,
           accepted_r2_key, accepted_receipt_id, accepted_at, attempt_count,
           replacement_authorized_generation, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL, NULL, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)`,
      ).bind(
        targetRunId,
        part.part_id,
        part.part_index,
        part.start_row,
        part.end_row,
        part.expected_bytes,
        part.input_sha256,
        restoredPartStatus,
        part.verified && part.accepted_attempt_id ? mapAttemptId(part.accepted_attempt_id) : null,
        part.verified ? part.output_sha256 : null,
        part.verified ? (partR2Keys.get(part.part_id) ?? null) : null,
        part.verified ? part.accepted_receipt_id : null,
        part.verified ? (bundle.run.finished_at ?? nowIso) : null,
        part.attempt_count,
        part.replacement_authorized_generation,
        nowIso,
      ),
    );
  }

  for (const att of bundle.attempts ?? []) {
    const mappedAttemptId = mapAttemptId(att.attempt_id);
    const syntheticGrantId = `grant:restored:${targetRunId}:${crypto.randomUUID()}`;
    const syntheticTokenSha = await sha256HexText(`restored-grant:${syntheticGrantId}`);
    stmts.push(
      env.LEDGER.prepare(
        `INSERT INTO durable_session_grants
          (grant_id, token_sha256, run_id, owner_id, session_id, runner_revision,
           environment_digest, device_json, issued_at, expires_at, revoked_at, revoke_reason)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 'restored_historical_grant')`,
      ).bind(
        syntheticGrantId,
        syntheticTokenSha,
        targetRunId,
        ownerId,
        att.session_id,
        att.runner_revision,
        att.environment_digest,
        JSON.stringify(att.device ?? {}),
        att.claimed_at,
        att.lease_expires_at,
        nowIso,
      ),
    );
    const restoredAttStatus: DurableAttemptStatus =
      att.status === "active" ? "expired_hold" : att.status;
    stmts.push(
      env.LEDGER.prepare(
        `INSERT INTO durable_experiment_attempts
          (attempt_id, run_id, part_id, generation, session_id, grant_id, owner_id,
           runner_revision, environment_digest, device_json, status, claimed_at,
           heartbeat_at, lease_expires_at, staged_r2_key, output_sha256, receipt_id,
           close_reason, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, NULL, ?15, ?16, ?17, ?18)`,
      ).bind(
        mappedAttemptId,
        targetRunId,
        att.part_id,
        att.generation,
        att.session_id,
        syntheticGrantId,
        ownerId,
        att.runner_revision,
        att.environment_digest,
        JSON.stringify(att.device ?? {}),
        restoredAttStatus,
        att.claimed_at,
        att.heartbeat_at,
        att.lease_expires_at,
        att.status === "completed"
          ? (sortedParts.find((p) => p.part_id === att.part_id)?.output_sha256 ?? null)
          : null,
        att.receipt_id,
        att.status === "active" ? "restored_without_live_lease" : att.close_reason,
        nowIso,
      ),
    );
  }

  for (const dec of bundle.decisions ?? []) {
    stmts.push(
      env.LEDGER.prepare(
        `INSERT INTO durable_experiment_decisions
          (decision_id, run_id, part_id, attempt_id, actor_kind, actor_id, decision, reason_code, detail_json, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, '{}', ?9)`,
      ).bind(
        mapDecisionId(dec.decision_id),
        targetRunId,
        dec.part_id,
        dec.attempt_id ? mapAttemptId(dec.attempt_id) : null,
        dec.actor_kind,
        dec.actor_kind === "operator" ? ownerId : "restored-bundle",
        dec.decision,
        dec.reason_code,
        dec.created_at,
      ),
    );
  }

  stmts.push(
    env.LEDGER.prepare(
      `INSERT INTO durable_experiment_decisions
        (decision_id, run_id, part_id, attempt_id, actor_kind, actor_id, decision, reason_code, detail_json, created_at)
       VALUES (?1, ?2, NULL, NULL, 'operator', ?3, 'run_restored_from_bundle', 'verified_bundle_restore', ?4, ?5)`,
    ).bind(
      `dec:${targetRunId}:${crypto.randomUUID()}`,
      targetRunId,
      ownerId,
      JSON.stringify({
        source_run_id: sourceRunId,
        restored_verified_parts: restoredVerifiedParts,
        reason: params.reason ?? null,
      }),
      nowIso,
    ),
  );

  await env.LEDGER.batch(stmts);

  const rebuilt = await rebuildDurableExperimentView(env, targetRunId);
  if (
    rebuilt.can_claim_success !== bundle.run.can_claim_success ||
    rebuilt.combined_sha256 !== bundle.run.combined_sha256
  ) {
    throw new DurableControlError(
      "Post-restore verification view disagreed with bundle state",
      "restore_verification_failed",
      500,
    );
  }

  return {
    run_id: targetRunId,
    source_run_id: sourceRunId,
    owner_id: ownerId,
    status: rebuilt.run.status,
    can_claim_success: rebuilt.can_claim_success,
    restored_verified_parts: restoredVerifiedParts,
    combined_sha256: rebuilt.combined_sha256,
  };
}

function extractBearerToken(authorization: string | undefined): string {
  if (!authorization || !authorization.startsWith("Bearer ")) return "";
  return authorization.slice(7).trim();
}

function handleDurableError(error: unknown): Response {
  if (error instanceof DurableControlError) {
    return workflowJson(
      { error: error.message, reason_code: error.reasonCode },
      { status: error.statusCode },
    );
  }
  return workflowError(error instanceof Error ? error.message : String(error), 400);
}

export function isDurableSessionTokenRoute(pathname: string, method: string): boolean {
  if (/^\/research\/durable-runs\/[^/]+\/input$/.test(pathname) && method === "GET") {
    return true;
  }
  if (
    method === "PUT" &&
    /^\/research\/durable-runs\/[^/]+\/parts\/[^/]+\/stage\/multipart\/chunk$/.test(pathname)
  ) {
    return true;
  }
  return (
    method === "POST" &&
    (/^\/research\/durable-runs\/[^/]+\/parts\/[^/]+\/(claim|heartbeat|stage|commit|submit)$/.test(pathname) ||
      /^\/research\/durable-runs\/[^/]+\/parts\/[^/]+\/stage\/multipart\/(start|complete)$/.test(pathname))
  );
}

type RunListRow = Pick<DurableRunRecord,
  | "run_id" | "task_id" | "entrypoint" | "category" | "status" | "expected_runner_revision"
  | "total_parts_count" | "rollback_active" | "created_at" | "updated_at" | "finished_at"
>;
type RunListPart = Pick<DurablePartRecord,
  | "run_id" | "part_id" | "status" | "accepted_output_sha256"
  | "replacement_authorized_generation" | "attempt_count"
>;

async function* readRunListParts(ledger: D1Database, runs: RunListRow[]) {
  // The owner's page caps bindings at 50. Bound part rows separately so a
  // large run is still read alone, without retaining other runs' part rows.
  const targetParts = 1000;
  for (let start = 0; start < runs.length;) {
    let end = start + 1;
    let count = runs[start].total_parts_count;
    while (end < runs.length && count + runs[end].total_parts_count <= targetParts) {
      count += runs[end].total_parts_count;
      end++;
    }
    const batch = runs.slice(start, end);
    const rows = await ledger.prepare(
      `SELECT run_id, part_id, status, accepted_output_sha256,
              replacement_authorized_generation, attempt_count
         FROM durable_experiment_parts
        WHERE run_id IN (${batch.map(() => "?").join(",")})
        ORDER BY run_id, part_index`,
    ).bind(...batch.map(r => r.run_id)).all<RunListPart>();
    const byRun = Map.groupBy(rows.results ?? [], part => part.run_id);
    for (const run of batch) {
      yield { run, parts: byRun.get(run.run_id) ?? [] };
    }
    start = end;
  }
}

export async function handleDurableSessionRoute(
  env: Env,
  url: URL,
  method: string,
  bodyText: string,
  auth: DurableRouteAuth = {},
  clock: ClockFn = DEFAULT_CLOCK,
  rawBodyBytes?: Uint8Array | null,
): Promise<Response | null> {
  if (!url.pathname.startsWith("/research/durable-runs")) return null;

  if (method === "OPTIONS") {
    return new Response(null, {
      status: 204,
      headers: {
        "Access-Control-Allow-Origin": "*",
        "Access-Control-Allow-Methods": "GET, POST, PUT, OPTIONS",
        "Access-Control-Allow-Headers":
          "Authorization, Content-Type, X-Internal-Token, X-Lupine-Operator-Id",
        "Access-Control-Max-Age": "86400",
      },
    });
  }

  try {
    if (url.pathname === "/research/durable-runs" && method === "GET") {
      const ownerId = resolveAuthenticatedOwnerId(auth);
      if (!ownerId) {
        throw new DurableControlError(
          "Authenticated operator owner identity is required",
          "missing_operator_owner",
          403,
        );
      }
      const rawLimit = Number(url.searchParams.get("limit") ?? "20");
      const limit = Number.isFinite(rawLimit)
        ? Math.min(Math.max(Math.trunc(rawLimit), 1), 50)
        : 20;
      const claimableOnly =
        url.searchParams.get("claimable") === "1" ||
        url.searchParams.get("claimable") === "true";

      await ensureDurableSessionSchema(env);
      const runsRes = await env.LEDGER.prepare(
        `SELECT run_id, task_id, entrypoint, category, status, expected_runner_revision,
                total_parts_count, rollback_active, created_at, updated_at, finished_at
           FROM durable_experiment_runs WHERE owner_id = ?1 ORDER BY created_at DESC LIMIT ?2`,
      )
        .bind(ownerId, limit)
        .all<RunListRow>();
      const runs = runsRes.results ?? [];

      const items: Array<{
        run_id: string;
        task_id: string;
        entrypoint: string;
        category: string;
        status: DurableRunStatus;
        expected_runner_revision: string;
        total_parts_count: number;
        completed_parts_count: number;
        claimable_part_ids: string[];
        created_at: string;
        updated_at: string;
        finished_at: string | null;
      }> = [];

      for await (const { run: r, parts } of readRunListParts(env.LEDGER, runs)) {
        const completedCount = parts.filter(
          (p) => p.status === "completed" && Boolean(p.accepted_output_sha256),
        ).length;
        const runEligible =
          r.rollback_active === 0 &&
          (r.status === "pending" || r.status === "active" || r.status === "on_hold");
        const claimablePartIds = runEligible
          ? parts
              .filter(
                (p) =>
                  p.status === "pending" ||
                  (p.status === "on_hold" &&
                    p.replacement_authorized_generation > p.attempt_count),
              )
              .map((p) => p.part_id)
          : [];
        if (claimableOnly && claimablePartIds.length === 0) {
          continue;
        }
        items.push({
          run_id: r.run_id,
          task_id: r.task_id,
          entrypoint: r.entrypoint,
          category: r.category,
          status: r.status,
          expected_runner_revision: r.expected_runner_revision,
          total_parts_count: r.total_parts_count,
          completed_parts_count: completedCount,
          claimable_part_ids: claimablePartIds,
          created_at: r.created_at,
          updated_at: r.updated_at,
          finished_at: r.finished_at,
        });
      }

      return workflowJson({
        owner_id: ownerId,
        runs: items,
      });
    }

    if (url.pathname === "/research/durable-runs" && method === "POST") {
      const body = JSON.parse(bodyText || "{}") as {
        run_id: string;
        owner_id?: string;
        max_concurrent_claims?: number;
        spec: DurableExperimentSpecInput;
        input_base64?: string;
        input_utf8?: string;
      };
      const ownerId = resolveAuthenticatedOwnerId(auth, body.owner_id);
      const inputBytes =
        typeof body.input_base64 === "string"
          ? base64ToBytes(body.input_base64)
          : new TextEncoder().encode(body.input_utf8 ?? "");
      const registered = await registerDurableExperimentRun(
        env,
        {
          run_id: body.run_id,
          owner_id: ownerId,
          max_concurrent_claims: body.max_concurrent_claims ?? 1,
          spec: body.spec,
          input_bytes: inputBytes,
        },
        clock,
      );
      return workflowJson(registered, { status: registered.idempotent_replay ? 200 : 201 });
    }

    if (url.pathname === "/research/durable-runs/restore" && method === "POST") {
      const body = JSON.parse(bodyText || "{}") as {
        owner_id?: string;
        bundle: OfflineDurableRunExportBundle;
        target_run_id?: string;
        input_base64?: string;
        reason?: string;
      };
      const ownerId = resolveAuthenticatedOwnerId(auth, body.owner_id);
      const restored = await restoreDurableExperimentBundle(
        env,
        {
          owner_id: ownerId,
          bundle: body.bundle,
          target_run_id: body.target_run_id,
          input_base64: body.input_base64,
          reason: body.reason,
        },
        clock,
      );
      return workflowJson(restored, { status: 201 });
    }

    const runOnlyMatch = url.pathname.match(/^\/research\/durable-runs\/([^/]+)$/);
    if (runOnlyMatch && method === "GET") {
      const runId = decodeURIComponent(runOnlyMatch[1]);
      const ownerId = resolveAuthenticatedOwnerId(auth);
      await assertOperatorOwnsRun(env, runId, ownerId, "inspect_rejected", clock);
      const view = await rebuildDurableExperimentView(env, runId);
      return workflowJson({
        run: view.run,
        is_complete_and_verified: view.is_complete_and_verified,
        can_claim_success: view.can_claim_success,
        combined_sha256: view.combined_sha256,
        combined_byte_length: view.combined_byte_length,
        parts: view.parts.map(({ bytes: _bytes, ...rest }) => rest),
        attempts: view.attempts,
        decisions: view.decisions,
        finish_decisions_count: view.finish_decisions.length,
      });
    }

    const runActionMatch = url.pathname.match(/^\/research\/durable-runs\/([^/]+)\/([^/]+)$/);
    if (runActionMatch) {
      const runId = decodeURIComponent(runActionMatch[1]);
      const action = decodeURIComponent(runActionMatch[2]);

      if (action === "export" && method === "GET") {
        const ownerId = resolveAuthenticatedOwnerId(auth);
        await assertOperatorOwnsRun(env, runId, ownerId, "export_rejected", clock);
        const bundle = await exportDurableExperimentBundle(env, runId);
        return workflowJson(bundle, {
          headers: {
            "Cache-Control": "no-store",
            "Content-Disposition": `attachment; filename="${runId}.lupine.json"`,
          },
        });
      }

      if (action === "input" && method === "GET") {
        const token = extractBearerToken(auth.authorization);
        const input = await readDurableRunInputForSession(env, { run_id: runId, session_token: token }, clock);
        return workflowJson({
          run_id: runId,
          input_sha256: input.input_sha256,
          spec_sha256: input.spec_sha256,
          input_base64: bytesToBase64(input.bytes),
        });
      }

      if (action === "grants" && method === "POST") {
        const body = JSON.parse(bodyText || "{}") as Omit<IssueSessionGrantInput, "run_id"> & { owner_id?: string };
        const ownerId = resolveAuthenticatedOwnerId(auth, body.owner_id);
        const grant = await issueDurableSessionGrant(
          env,
          {
            run_id: runId,
            owner_id: ownerId,
            session_id: body.session_id,
            runner_revision: body.runner_revision,
            environment_digest: body.environment_digest,
            device: body.device ?? {},
            ttl_seconds: body.ttl_seconds ?? 900,
          },
          clock,
        );
        return workflowJson(grant, { status: 201 });
      }

      if (action === "revoke-grants" && method === "POST") {
        const body = JSON.parse(bodyText || "{}") as {
          owner_id?: string;
          grant_id?: string;
          session_id?: string;
          reason?: string;
        };
        const ownerId = resolveAuthenticatedOwnerId(auth, body.owner_id);
        const revoked = await revokeDurableSessionGrants(
          env,
          {
            run_id: runId,
            owner_id: ownerId,
            grant_id: body.grant_id,
            session_id: body.session_id,
            reason: body.reason,
          },
          clock,
        );
        return workflowJson(revoked);
      }

      if (action === "reconcile" && method === "POST") {
        const body = JSON.parse(bodyText || "{}") as { owner_id?: string };
        const ownerId = resolveAuthenticatedOwnerId(auth, body.owner_id);
        if (
          !auth.internalTrusted &&
          (auth.tenantScoped || Boolean(ownerId) || Boolean(env.DURABLE_TENANT_TOKENS_JSON?.trim()))
        ) {
          await assertOperatorOwnsRun(env, runId, ownerId, "reconcile_rejected", clock);
        }
        const reconciled = await reconcileDurableExperimentRun(env, runId, clock);
        return workflowJson(reconciled);
      }

      if (action === "cancel" && method === "POST") {
        const body = JSON.parse(bodyText || "{}") as { owner_id?: string; reason?: string };
        const ownerId = resolveAuthenticatedOwnerId(auth, body.owner_id);
        const cancelled = await cancelDurableExperimentRun(
          env,
          {
            run_id: runId,
            owner_id: ownerId,
            reason: body.reason,
          },
          clock,
        );
        return workflowJson(cancelled);
      }

      if (action === "rollback" && method === "POST") {
        const body = JSON.parse(bodyText || "{}") as { owner_id?: string; reason?: string };
        const ownerId = resolveAuthenticatedOwnerId(auth, body.owner_id);
        const rolledBack = await rollbackDurableExperimentRun(
          env,
          {
            run_id: runId,
            owner_id: ownerId,
            reason: body.reason,
          },
          clock,
        );
        return workflowJson(rolledBack);
      }
    }

    const partActionMatch = url.pathname.match(
      /^\/research\/durable-runs\/([^/]+)\/parts\/([^/]+)\/([^/]+)$/,
    );
    if (partActionMatch && method === "GET" && decodeURIComponent(partActionMatch[3]) === "bytes") {
      const runId = decodeURIComponent(partActionMatch[1]);
      const partId = decodeURIComponent(partActionMatch[2]);
      const ownerId = resolveAuthenticatedOwnerId(auth);
      await assertOperatorOwnsRun(env, runId, ownerId, "part_download_rejected", clock);
      const view = await rebuildDurableExperimentView(env, runId);
      const part = view.parts.find((item) => item.part_id === partId);
      if (!part) {
        throw new DurableControlError(`Unknown part ${partId} for run ${runId}`, "part_not_found", 404);
      }
      if (!part.verified || !part.output_sha256 || !part.accepted_r2_key) {
        throw new DurableControlError(
          `Part ${partId} does not have a verified accepted result`,
          "part_not_verified",
          409,
        );
      }
      if (part.bytes) {
        const outBuffer = new ArrayBuffer(part.bytes.byteLength);
        new Uint8Array(outBuffer).set(part.bytes);
        return new Response(outBuffer, {
          status: 200,
          headers: {
            "Content-Type": "application/octet-stream",
            "Content-Length": String(part.bytes.byteLength),
            "Cache-Control": "no-store",
            "X-Output-Sha256": part.output_sha256,
            "X-Receipt-Id": part.accepted_receipt_id ?? "",
          },
        });
      }
      const streamObj = await env.ARTIFACTS.get(part.accepted_r2_key);
      if (!streamObj) {
        throw new DurableControlError(`Verified R2 object missing for part ${partId}`, "missing_verified_object", 502);
      }
      const responseBody = streamObj.body ?? (await streamObj.arrayBuffer());
      return new Response(responseBody, {
        status: 200,
        headers: {
          "Content-Type": "application/octet-stream",
          "Content-Length": String(streamObj.size),
          "Cache-Control": "no-store",
          "X-Output-Sha256": part.output_sha256,
          "X-Receipt-Id": part.accepted_receipt_id ?? "",
        },
      });
    }

    const multipartMatch = url.pathname.match(
      /^\/research\/durable-runs\/([^/]+)\/parts\/([^/]+)\/stage\/multipart\/(start|chunk|complete)$/,
    );
    if (multipartMatch) {
      const runId = decodeURIComponent(multipartMatch[1]);
      const partId = decodeURIComponent(multipartMatch[2]);
      const mpAction = multipartMatch[3];
      const token = extractBearerToken(auth.authorization);

      if (mpAction === "start" && method === "POST") {
        const body = JSON.parse(bodyText || "{}") as Record<string, unknown>;
        const started = await startDurableMultipartStage(
          env,
          {
            run_id: runId,
            part_id: partId,
            attempt_id: String(body.attempt_id ?? ""),
            session_token: token,
            output_sha256: String(body.output_sha256 ?? ""),
            total_bytes: Number(body.total_bytes ?? 0),
            chunk_size_bytes:
              typeof body.chunk_size_bytes === "number" ? body.chunk_size_bytes : undefined,
            runner_revision:
              typeof body.runner_revision === "string" ? body.runner_revision : undefined,
          },
          clock,
        );
        return workflowJson(started);
      }

      if (mpAction === "chunk" && method === "PUT") {
        const chunkBytes =
          rawBodyBytes ??
          (bodyText ? base64ToBytes(bodyText) : new Uint8Array(0));
        const uploaded = await uploadDurableMultipartChunk(
          env,
          {
            run_id: runId,
            part_id: partId,
            attempt_id: String(url.searchParams.get("attempt_id") ?? ""),
            upload_id: String(url.searchParams.get("upload_id") ?? ""),
            part_number: Number(url.searchParams.get("part_number") ?? "0"),
            output_sha256: String(url.searchParams.get("output_sha256") ?? ""),
            session_token: token,
            chunk_bytes: chunkBytes,
            runner_revision: url.searchParams.get("runner_revision") ?? undefined,
          },
          clock,
        );
        return workflowJson(uploaded);
      }

      if (mpAction === "complete" && method === "POST") {
        const body = JSON.parse(bodyText || "{}") as Record<string, unknown>;
        const rawParts = Array.isArray(body.parts) ? body.parts : [];
        const completed = await completeDurableMultipartStage(
          env,
          {
            run_id: runId,
            part_id: partId,
            attempt_id: String(body.attempt_id ?? ""),
            upload_id: String(body.upload_id ?? ""),
            output_sha256: String(body.output_sha256 ?? ""),
            total_bytes: Number(body.total_bytes ?? 0),
            parts: rawParts.map((item) => {
              const obj = (item ?? {}) as Record<string, unknown>;
              return {
                part_number: Number(obj.part_number ?? 0),
                etag: String(obj.etag ?? ""),
              };
            }),
            runner_revision:
              typeof body.runner_revision === "string" ? body.runner_revision : undefined,
            session_token: token,
          },
          clock,
        );
        return workflowJson(completed);
      }
    }

    if (partActionMatch && method === "POST") {
      const runId = decodeURIComponent(partActionMatch[1]);
      const partId = decodeURIComponent(partActionMatch[2]);
      const action = decodeURIComponent(partActionMatch[3]);
      const token = extractBearerToken(auth.authorization);
      const body = JSON.parse(bodyText || "{}") as Record<string, unknown>;

      if (action === "authorize-replacement") {
        const ownerId = resolveAuthenticatedOwnerId(auth, body.owner_id);
        const authorized = await authorizeDurablePartReplacement(
          env,
          {
            run_id: runId,
            part_id: partId,
            owner_id: ownerId,
            reason: typeof body.reason === "string" ? body.reason : undefined,
          },
          clock,
        );
        return workflowJson(authorized);
      }

      if (action === "claim") {
        const claimed = await claimDurableExperimentPart(
          env,
          {
            run_id: runId,
            part_id: partId,
            session_token: token,
            lease_seconds: typeof body.lease_seconds === "number" ? body.lease_seconds : 300,
            runner_revision: typeof body.runner_revision === "string" ? body.runner_revision : undefined,
          },
          clock,
        );
        return workflowJson(claimed);
      }

      if (action === "heartbeat") {
        const hb = await heartbeatDurableAttempt(
          env,
          {
            run_id: runId,
            part_id: partId,
            attempt_id: String(body.attempt_id ?? ""),
            session_token: token,
            lease_seconds: typeof body.lease_seconds === "number" ? body.lease_seconds : 300,
          },
          clock,
        );
        return workflowJson(hb);
      }

      if (action === "stage") {
        const staged = await stageDurablePartArtifact(
          env,
          {
            run_id: runId,
            part_id: partId,
            attempt_id: String(body.attempt_id ?? ""),
            session_token: token,
            output_sha256: String(body.output_sha256 ?? ""),
            bytes: base64ToBytes(String(body.bytes_base64 ?? "")),
            runner_revision: typeof body.runner_revision === "string" ? body.runner_revision : undefined,
          },
          clock,
        );
        return workflowJson(staged);
      }

      if (action === "commit") {
        const committed = await commitDurablePartResult(
          env,
          {
            run_id: runId,
            part_id: partId,
            attempt_id: String(body.attempt_id ?? ""),
            session_token: token,
            output_sha256: String(body.output_sha256 ?? ""),
            staged_r2_key: typeof body.staged_r2_key === "string" ? body.staged_r2_key : undefined,
            runner_revision: typeof body.runner_revision === "string" ? body.runner_revision : undefined,
          },
          clock,
        );
        return workflowJson(committed);
      }

      if (action === "submit") {
        const submitted = await submitDurablePartResult(
          env,
          {
            run_id: runId,
            part_id: partId,
            attempt_id: String(body.attempt_id ?? ""),
            session_token: token,
            output_sha256: String(body.output_sha256 ?? ""),
            bytes: base64ToBytes(String(body.bytes_base64 ?? "")),
            runner_revision: typeof body.runner_revision === "string" ? body.runner_revision : undefined,
          },
          clock,
        );
        return workflowJson(submitted);
      }
    }

    return workflowError("Unsupported durable experiment route", 405);
  } catch (error) {
    return handleDurableError(error);
  }
}
