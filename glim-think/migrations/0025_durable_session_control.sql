-- Migration 0025: durable experiment session control plane (opt-in pull path)
--
-- Keeps D1 authoritative for immutable run specifications, per-part leases,
-- active attempt ownership, accepted content-addressed R2 pointers, and
-- append-only reason-coded decisions. Preserves existing GCP Cloud Tasks
-- dispatch untouched and defaults the session pull path to disabled.

CREATE TABLE IF NOT EXISTS durable_experiment_runs (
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
);

CREATE TRIGGER IF NOT EXISTS durable_experiment_runs_immutable_spec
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
END;

CREATE TABLE IF NOT EXISTS durable_experiment_parts (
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
);

CREATE INDEX IF NOT EXISTS idx_durable_experiment_parts_run_status
  ON durable_experiment_parts(run_id, status, lease_expires_at);

CREATE TRIGGER IF NOT EXISTS durable_experiment_parts_single_accepted_result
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
END;

CREATE TABLE IF NOT EXISTS durable_session_grants (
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
);

CREATE INDEX IF NOT EXISTS idx_durable_session_grants_run
  ON durable_session_grants(run_id, revoked_at, expires_at);

CREATE TABLE IF NOT EXISTS durable_experiment_attempts (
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
);

CREATE INDEX IF NOT EXISTS idx_durable_experiment_attempts_run_part
  ON durable_experiment_attempts(run_id, part_id, generation);

CREATE TABLE IF NOT EXISTS durable_experiment_decisions (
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
);

CREATE INDEX IF NOT EXISTS idx_durable_experiment_decisions_run_seq
  ON durable_experiment_decisions(run_id, seq);

CREATE TRIGGER IF NOT EXISTS durable_experiment_decisions_no_update
BEFORE UPDATE ON durable_experiment_decisions
BEGIN
  SELECT RAISE(ABORT, 'durable_experiment_decisions is append-only');
END;

CREATE TRIGGER IF NOT EXISTS durable_experiment_decisions_no_delete
BEFORE DELETE ON durable_experiment_decisions
BEGIN
  SELECT RAISE(ABORT, 'durable_experiment_decisions is append-only');
END;
