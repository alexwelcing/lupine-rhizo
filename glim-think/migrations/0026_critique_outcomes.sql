-- Preserve the original three-state CHECK and existing operator responses.
-- A scheduled attempt can fail independently of a later manual resolution.
CREATE TABLE IF NOT EXISTS critique_attempts (
  critique_id TEXT PRIMARY KEY,
  run_id TEXT NOT NULL,
  started_at TEXT NOT NULL,
  provider TEXT,
  model TEXT,
  error TEXT
);
CREATE VIEW IF NOT EXISTS critique_results AS
SELECT c.id, c.source, c.question, c.target_hypothesis_id,
       CASE WHEN c.status = 'in_progress' AND a.error IS NOT NULL THEN 'failed'
            WHEN c.status = 'in_progress' AND datetime(a.started_at) < datetime('now', '-30 minutes') THEN 'failed'
            ELSE c.status END AS status,
       c.response_md, c.response_artifact_key, c.created_at, c.completed_at,
       a.provider, a.model,
       CASE WHEN c.status = 'in_progress' THEN COALESCE(a.error,
            CASE WHEN datetime(a.started_at) < datetime('now', '-30 minutes') THEN 'generation interrupted' END)
            END AS error
FROM critiques c LEFT JOIN critique_attempts a ON a.critique_id = c.id
 AND (c.status <> 'completed' OR c.response_artifact_key = 'critiques/' || c.id || '/' || a.run_id || '.md');
