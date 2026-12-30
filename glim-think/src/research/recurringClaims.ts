import type { ClaimRecord } from "../types";
import { MANIFOLD_MATRIX_CONTRACT, type ManifoldSelection } from "./observedManifoldMatrix";

export type RecurringClaimType =
  | "ManifoldAnalysis"
  | "DataPurge"
  | "CorpusAudit"
  | "MultiPropertySeed"
  | "StructurePropertyScreen"
  | "ScaleFreeStructureScreen"
  | "DataIntegrityScreen";

export interface RecurringClaimInput {
  agentId: string;
  claimType: RecurringClaimType;
  dimensions?: Readonly<Record<string, string>>;
  claimData: Readonly<Record<string, unknown>>;
  evidenceIds: readonly string[];
  confidence: number | null;
  description: string;
  evidenceRecordTimestamp: string | null;
  recomputedAt?: string;
}

export interface CurrentClaimRecord extends ClaimRecord {
  recurring_key: string;
  evidence_record_timestamp: string | null;
  recomputed_at: string;
}

export interface CurrentClaimFilters {
  status?: string | null;
  claimType?: string | null;
  agentId?: string | null;
  limit?: number;
}

function sortedDimensions(dimensions: Readonly<Record<string, string>> = {}): Array<[string, string]> {
  return Object.entries(dimensions).sort(([left], [right]) => left.localeCompare(right));
}

function recurringKey(dimensions: Readonly<Record<string, string>> = {}): string {
  const entries = sortedDimensions(dimensions);
  return entries.length > 0
    ? entries.map(([name, value]) => `${name}=${value}`).join("|")
    : "global";
}

export function canonicalRecurringClaimId(
  claimType: RecurringClaimType,
  dimensions: Readonly<Record<string, string>> = {},
): string {
  const entries = sortedDimensions(dimensions);
  const key = entries.length > 0
    ? entries.map(([name, value]) => `${encodeURIComponent(name)}=${encodeURIComponent(value)}`).join(":")
    : "global";
  return `current:${encodeURIComponent(claimType)}:${key}`;
}

export function latestEvidenceRecordTimestamp(
  timestamps: Iterable<string | null | undefined>,
): string | null {
  // The ledger mixes SQLite UTC strings and ISO timestamps with offsets.
  // Lexical ordering can promote an earlier observation (or malformed text).
  let latest = -Infinity;
  for (const raw of timestamps) {
    if (!raw) continue;
    const timestamp = raw.trim().replace(" ", "T");
    if (!/^\d{4}-\d{2}-\d{2}(?:T\d{2}:\d{2}(?::\d{2}(?:\.\d+)?)?)?(?:Z|[+-]\d{2}:?\d{2})?$/i.test(timestamp)) continue;
    const zoned = /(?:Z|[+-]\d{2}:?\d{2})$/i.test(timestamp);
    const time = Date.parse(!zoned && timestamp.includes("T") ? timestamp + "Z" : timestamp);
    if (time > latest) latest = time;
  }
  return Number.isFinite(latest) ? new Date(latest).toISOString() : null;
}

/**
 * A fresh, deterministic abstention supersedes a previous computation. Keep
 * its prior measurement for audit, but remove its current PR, matrix and links.
 * An initial abstention never creates a claim. An infrastructure error does
 * not establish that an existing measurement is invalid.
 */
export async function retireManifoldClaim(
  ledger: Pick<D1Database, "prepare">,
  dimensions: { element: string; family: string },
  error: string,
  selection?: ManifoldSelection,
): Promise<void> {
  const id = canonicalRecurringClaimId("ManifoldAnalysis", dimensions);
  const now = new Date().toISOString();
  const unavailable = {
    ...dimensions, error, selection,
    current_state: { canonical: false, dimensions, recomputed_at: now },
  };
  await ledger.prepare(
    `UPDATE claims SET
       claim_data = json_set(?2, '$.previous_success', json_object(
         'claim_data', json(claim_data), 'evidence_ids', json(evidence_ids),
         'confidence', confidence, 'description', description, 'timestamp', timestamp)),
       evidence_ids = '[]', confidence = NULL, description = ?3, timestamp = ?4
     WHERE claim_id = ?1 AND claim_type = 'ManifoldAnalysis'
       AND CASE WHEN json_valid(claim_data) THEN json_extract(claim_data, '$.current_state.canonical') END = 1
     RETURNING claim_id`,
  ).bind(id, JSON.stringify(unavailable),
    `No current manifold estimate for ${dimensions.element}/${dimensions.family} (${error})`, now).first();
}

// Produce the exact payload used by the upsert. Scheduled reuse checks
// these bytes against the current claim, never a later read after writing.
export function recurringPayload(input: RecurringClaimInput) {
  const recomputedAt = input.recomputedAt ?? new Date().toISOString();
  const dimensions = Object.fromEntries(sortedDimensions(input.dimensions));
  const claimId = canonicalRecurringClaimId(input.claimType, dimensions);
  const claimData = {
    ...input.claimData,
    current_state: {
      canonical: true,
      recurring_key: recurringKey(dimensions),
      dimensions,
      evidence_record_timestamp: input.evidenceRecordTimestamp,
      recomputed_at: recomputedAt,
      supersession: {
        mode: "canonical_upsert",
        scope: "same_claim_type_and_recurring_key",
        supersedes_legacy_append_only_rows: true,
        legacy_rows_preserved: true,
      },
    },
  };

  return {
    claim_id: claimId, agent_id: input.agentId, claim_type: input.claimType,
    claim_data: JSON.stringify(claimData), evidence_ids: JSON.stringify(input.evidenceIds),
    confidence: input.confidence, description: input.description, timestamp: recomputedAt,
  };
}

export async function upsertRecurringClaim(
  ledger: Pick<D1Database, "prepare">,
  input: RecurringClaimInput,
): Promise<string> {
  const row = recurringPayload(input);
  await ledger.prepare(
    `INSERT INTO claims
       (claim_id, agent_id, claim_type, claim_data, evidence_ids, confidence, status, description, created_at, timestamp)
     VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'proposed', ?7, ?8, ?8)
     ON CONFLICT(claim_id) DO UPDATE SET
       agent_id = excluded.agent_id,
       claim_type = excluded.claim_type,
       claim_data = excluded.claim_data,
       evidence_ids = excluded.evidence_ids,
       confidence = excluded.confidence,
       description = excluded.description,
       timestamp = excluded.timestamp`,
  ).bind(
    row.claim_id, row.agent_id, row.claim_type, row.claim_data,
    row.evidence_ids, row.confidence, row.description, row.timestamp,
  ).run();

  return row.claim_id;
}

export async function listRecurringCurrentClaims(
  ledger: Pick<D1Database, "prepare">,
  filters: CurrentClaimFilters = {},
): Promise<CurrentClaimRecord[]> {
  const where = [
    `claim_id LIKE 'current:%'`,
    `CASE WHEN json_valid(claim_data) THEN json_extract(claim_data, '$.current_state.canonical') END = 1`,
    `(claim_type <> 'ManifoldAnalysis' OR
       CASE WHEN json_valid(claim_data) THEN json_extract(claim_data, '$.matrix.contract') END = ?1)`,
  ];
  const bindings: unknown[] = [MANIFOLD_MATRIX_CONTRACT];
  if (filters.status) {
    bindings.push(filters.status);
    where.push(`status = ?${bindings.length}`);
  }
  if (filters.claimType) {
    bindings.push(filters.claimType);
    where.push(`claim_type = ?${bindings.length}`);
  }
  if (filters.agentId) {
    bindings.push(filters.agentId);
    where.push(`agent_id = ?${bindings.length}`);
  }
  const limit = Math.min(Math.max(filters.limit ?? 50, 1), 500);
  bindings.push(limit);

  const rows = await ledger.prepare(
    `SELECT claim_id, agent_id, claim_type, claim_data, evidence_ids, confidence, status,
            description, created_at,
            json_extract(claim_data, '$.current_state.recurring_key') AS recurring_key,
            json_extract(claim_data, '$.current_state.evidence_record_timestamp') AS evidence_record_timestamp,
            timestamp AS recomputed_at
       FROM claims
      WHERE ${where.join(" AND ")}
      ORDER BY timestamp DESC
      LIMIT ?${bindings.length}`,
  ).bind(...bindings).all<CurrentClaimRecord>();

  return rows.results;
}
