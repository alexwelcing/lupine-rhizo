import { test } from 'node:test';
import assert from 'node:assert/strict';
import { DatabaseSync } from 'node:sqlite';
import { readFileSync } from 'node:fs';

const migration = readFileSync(
  new URL('../migrations/0025_durable_session_control.sql', import.meta.url),
  'utf8',
);

test('durable session control migration is idempotent across reruns and enforces immutability triggers', () => {
  const db = new DatabaseSync(':memory:');
  try {
    db.exec('PRAGMA foreign_keys=ON;');
    db.exec(migration);
    // Re-applying on repeat deployments must succeed cleanly.
    db.exec(migration);

    db.exec(`
      INSERT INTO durable_experiment_runs (
        run_id, owner_id, task_id, entrypoint, category, spec_json, spec_sha256,
        input_sha256, input_r2_key, expected_runner_revision, max_concurrent_claims,
        total_parts_count, status, rollback_active, created_at, updated_at
      ) VALUES (
        'run-1', 'lab-alpha', 'task-1', 'bounded-simulation-batch@v1', 'scientific_batch',
        '{}', 'spec-sha', 'input-sha', 'r2/input', 'rev-1', 1, 1, 'active', 0,
        '2026-12-15T00:00:00Z', '2026-12-15T00:00:00Z'
      );
      INSERT INTO durable_experiment_parts (
        run_id, part_id, part_index, start_row, end_row, expected_bytes, input_sha256,
        status, accepted_attempt_id, accepted_output_sha256, accepted_r2_key,
        accepted_receipt_id, accepted_at, attempt_count, replacement_authorized_generation,
        updated_at
      ) VALUES (
        'run-1', 'A', 0, 0, 4, 128, 'input-sha', 'completed',
        'att-1', 'out-sha', 'r2/part-a', 'rcpt-1', '2026-12-15T00:01:00Z', 1, 0,
        '2026-12-15T00:01:00Z'
      );
      INSERT INTO durable_experiment_decisions (
        decision_id, run_id, part_id, attempt_id, actor_kind, actor_id,
        decision, reason_code, detail_json, created_at
      ) VALUES (
        'dec-1', 'run-1', 'A', 'att-1', 'session', 'sess-1',
        'part_accepted', 'verified_commit', '{}', '2026-12-15T00:01:00Z'
      );
    `);

    assert.throws(
      () => db.exec("UPDATE durable_experiment_runs SET owner_id = 'lab-beta' WHERE run_id = 'run-1'"),
      /immutable/,
    );
    assert.throws(
      () => db.exec("UPDATE durable_experiment_parts SET accepted_output_sha256 = 'forged' WHERE run_id = 'run-1' AND part_id = 'A'"),
      /immutable/,
    );
    assert.throws(
      () => db.exec("UPDATE durable_experiment_decisions SET reason_code = 'tampered' WHERE decision_id = 'dec-1'"),
      /append-only/,
    );
    assert.throws(
      () => db.exec("DELETE FROM durable_experiment_decisions WHERE decision_id = 'dec-1'"),
      /append-only/,
    );
  } finally {
    db.close();
  }
});

test('deploy workflow applies migration 0025 and runs its regression test before Worker deploy', () => {
  const workflow = readFileSync(
    new URL('../../.github/workflows/deploy-glim-think.yml', import.meta.url),
    'utf8',
  );
  assert.ok(
    workflow.includes(
      'node --test scripts/prepare-public-activity-import.test.mjs scripts/public-activity-archive-migration.test.mjs',
    ),
  );
  assert.ok(workflow.includes('node --test scripts/durable-session-control-migration.test.mjs'));
  const apply = workflow.indexOf(
    'command: d1 execute glim-ledger --remote --file migrations/0025_durable_session_control.sql',
  );
  const deploy = workflow.indexOf('command: deploy');
  assert.ok(apply > 0 && apply < deploy, 'migration 0025 must execute before Worker deploy');
});
