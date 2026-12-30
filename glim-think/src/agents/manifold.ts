/**
 * ManifoldAgent: PCA eigenvalue extraction & hyper-ribbon geometry.
 *
 * Upgraded to Think — the model can now reason about manifold structure
 * using tools, persist findings in context memory, and be called as a
 * sub-agent from the Orchestrator via chat() RPC.
 */

import { GlimThinkAgent } from "./base";
import { tool } from "ai";
import { z } from "zod";
import type { ToolSet } from "ai";
import { trace, SpanStatusCode } from "@opentelemetry/api";
import {
  ELASTIC_PROPERTY_FILTER, MANIFOLD_MATRIX_CONTRACT, MANIFOLD_PROPERTIES, MIN_COMPLETE_ROWS,
  type ManifoldRecord, type ManifoldSelection,
} from "../research/observedManifoldMatrix";
import { analyzeElasticMatrix, type NoiseBaseline } from "../research/elasticManifold";
import { compactEvidenceIds, recordEvidenceId } from "../research/evidenceIds";
import { cleanRecordSqlPredicate } from "../research/recordValidation";
import {
  canonicalRecurringClaimId,
  latestEvidenceRecordTimestamp,
  recurringPayload,
  retireManifoldClaim,
  type RecurringClaimInput,
  upsertRecurringClaim,
} from "../research/recurringClaims";

export interface ManifoldResult {
  ok: boolean;
  cached?: boolean;
  claim_id?: string;
  pr?: number;
  log_spacing_r2?: number;
  eigenvalues?: number[];
  hyper_ribbon?: boolean;
  noise_baseline?: NoiseBaseline;
  potential_count?: number;
  property_count?: number;
  matrix?: ManifoldSelection;
  descriptive_only?: boolean;
  error?: string;
}

type AnalysisOptions = { element: string; family?: string; force?: boolean; reuseUnchanged?: boolean };
type Observation = ManifoldRecord & { record_id: string; pair_style: string; timestamp: string | null };
type StoredClaim = ReturnType<typeof recurringPayload>;

// The proof is private to this element's Durable Object. No row data or
// fingerprint is added to published claims. Use explicit order for D1 objects.
async function reuseProof(revision: string, records: Observation[], row: StoredClaim) {
  const bytes = new TextEncoder().encode(JSON.stringify([
    revision, MANIFOLD_MATRIX_CONTRACT,
    records.map(r => [r.record_id, r.element, r.potential_id, r.potential_label, r.property,
      r.reference, r.predicted, r.unit, r.pair_style, r.timestamp]),
    row.claim_id, row.agent_id, row.claim_type, row.claim_data, row.evidence_ids,
    row.confidence, row.description, row.timestamp,
  ]));
  const hash = await crypto.subtle.digest("SHA-256", bytes);
  return Array.from(new Uint8Array(hash), b => b.toString(16).padStart(2, "0")).join("");
}

export class Manifold extends GlimThinkAgent {
  getSystemPrompt(): string {
    return `You are the Manifold Agent (α) in the GLIM autoresearch swarm.

Your specialty: Principal Component Analysis of interatomic potential prediction error manifolds.

Core mission:
1. Query the D1 ledger for benchmark records by element and potential family
2. Require at least ${MIN_COMPLETE_ROWS} complete C11/C12/C44 rows in GPa with matching references per element and axis
3. Report PR against the matched independent-column permutation baseline. Hyper-ribbon flags
   require PR < 2 and a lower-tail result below the noise threshold. This screen does
   not account for physical coupling or establish universality.
4. Keep missingness, sample size, model/reference identity and scale limits explicit
5. Emit descriptive claims; legacy confidence scores are not calibrated probabilities

When analyzing, always report:
- The participation ratio (PR), relative-error scaling and complete-case selection
- Log-spacing R² and centered sample-rank ceiling
- Unresolved compatibility and identity limits; no physical or correction claim from PR alone

Be quantitative. Cite specific numbers.`;
  }

  getTools(): ToolSet {
    return {
      get_families: tool({
        description: "Get distinct potential families (pair_style) for an element from the D1 ledger",
        inputSchema: z.object({
          element: z.string().describe("Element symbol (e.g. 'Cu') or 'all'"),
        }),
        execute: async ({ element }) => {
          const rows = await this.queryLedger<{ family: string }>(
            `SELECT DISTINCT pair_style as family FROM records WHERE element = ?1 OR ?1 = 'all'`,
            element
          );
          return rows.map((r) => r.family);
        },
      }),

      load_records: tool({
        description: "Load benchmark records for a specific element and potential family",
        inputSchema: z.object({
          element: z.string().describe("Element symbol or 'all'"),
          family: z.string().describe("Potential family/pair_style (e.g. 'eam/alloy')"),
        }),
        execute: async ({ element, family }) => {
          return this.queryLedger(
            `SELECT element, potential_id, potential_label, property, reference, predicted, unit FROM records WHERE (element = ?1 OR ?1 = 'all') AND pair_style = ?2 AND ${ELASTIC_PROPERTY_FILTER} AND ${cleanRecordSqlPredicate()}`,
            element, family
          );
        },
      }),

      compute_manifold: tool({
        description: "Compute PCA eigenvalue spectrum and participation ratio for a set of error vectors. Returns eigenvalues, PR, and log-spacing R².",
        inputSchema: z.object({
          records: z.array(z.object({
            element: z.string().min(1),
            potential_id: z.string().nullable().optional(),
            potential_label: z.string().min(1),
            property: z.string().min(1),
            unit: z.string().optional().describe("Original unit. Only explicit GPa observations qualify."),
            reference: z.number(),
            predicted: z.number(),
          })).describe("Benchmark records to analyze"),
        }),
        execute: async ({ records }) => {
          const observed = analyzeElasticMatrix(records);
          if (!observed.ok) return { error: observed.error, matrix: observed.selection };
          return {
            eigenvalues: observed.eigenvalues,
            participationRatio: observed.pr,
            logSpacingR2: this.logSpacingR2(observed.eigenvalues),
            potentialCount: observed.selection.complete_row_count,
            matrix: observed.selection,
            descriptiveOnly: true,
            propertyCount: observed.selection.properties.length,
            noiseBaseline: observed.noiseBaseline,
            hyperRibbon: observed.hyperRibbon,
          };
        },
      }),

      check_cached_run: tool({
        description: "Check if a manifold analysis has already been run for a given family/element",
        inputSchema: z.object({
          family: z.string(),
          element: z.string(),
        }),
        execute: async ({ family, element }) => {
          return await this.readCachedAnalysis(family, element) ?? { cached: false };
        },
      }),

      save_claim: tool({
        description: "Recompute the selected ledger analysis and save a claim only if the data qualify.",
        inputSchema: z.object({
          family: z.string(),
          element: z.string(),
        }),
        execute: async ({ family, element }) => this.runAnalysis({ family, element, force: true }),
      }),
    };
  }

  /**
   * Initialization: ensure local state table exists.
   */
  async onStart() {
    this.sql`
      CREATE TABLE IF NOT EXISTS manifold_runs (
        family TEXT,
        element TEXT,
        claim_id TEXT,
        pr REAL,
        timestamp TEXT DEFAULT (datetime('now')),
        PRIMARY KEY (family, element)
      )
    `;
  }

  /**
   * RPC entry point — run a full manifold analysis without an LLM loop.
   * Pure math: load records → compute eigenvalues + PR → persist DO-local
   * + emit a claim to env.LEDGER. Zero token cost.
   *
   * Called by the queue consumer for `manifold_analysis` task kind.
   */
  async runAnalysis(opts: AnalysisOptions): Promise<ManifoldResult> {
    const tracer = trace.getTracer("glim-think.agent");
    return tracer.startActiveSpan("Manifold.runAnalysis", async (span) => {
      span.setAttribute("agent.class", "Manifold");
      span.setAttribute("manifold.element", opts.element);
      span.setAttribute("manifold.family", opts.family ?? "all");
      try {
        const result = await this._runAnalysisInner(opts);
        span.setAttribute("output.value", JSON.stringify(result));
        if (!result.ok) {
          span.setAttribute("eval.code.data_sufficient", false);
          span.setStatus({ code: SpanStatusCode.ERROR, message: result.error });
          return result;
        }
        span.setAttribute("manifold.pr", result.pr ?? 0);
        span.setAttribute("manifold.hyper_ribbon", result.hyper_ribbon ?? false);
        span.setAttribute("manifold.potential_count", result.potential_count ?? 0);
        span.setAttribute("manifold.property_count", result.property_count ?? 0);
        if (result.noise_baseline) {
          span.setAttribute("manifold.noise_p_value", result.noise_baseline.p_value);
          span.setAttribute("manifold.below_noise", result.noise_baseline.below_noise);
        }

        // Code-eval: manifold geometry checks
        const eigenvalues = result.eigenvalues ?? [];
        const pr = result.pr ?? 0;
        const logR2 = result.log_spacing_r2 ?? 0;
        const dim = result.property_count ?? 0;
        const psd = eigenvalues.length === dim && dim > 0 && eigenvalues[0] > 0 && eigenvalues.every(v => v >= 0);
        const sorted = eigenvalues.length === dim && dim > 0 && eigenvalues.every((v, i) => i === 0 || v <= eigenvalues[i - 1]);
        span.setAttribute("eval.code.spectrum_psd", psd);
        span.setAttribute("eval.code.eigenvalues_sorted", sorted);
        span.setAttribute("eval.code.pr_in_range", dim > 0 && pr >= 1 && pr <= dim);
        span.setAttribute("eval.code.data_sufficient", (result.potential_count ?? 0) >= MIN_COMPLETE_ROWS && dim === MANIFOLD_PROPERTIES.length);
        span.setAttribute("eval.code.log_r2_valid", Math.abs(logR2) <= 1);

        span.setStatus({ code: SpanStatusCode.OK });
        return result;
      } catch (err) {
        span.recordException(err as Error);
        span.setStatus({ code: SpanStatusCode.ERROR, message: String(err) });
        throw err;
      } finally {
        span.end();
      }
    });
  }

  private async readCachedAnalysis(family: string, element: string): Promise<ManifoldResult | null> {
    const cached = await this.sql`
      SELECT claim_id, pr FROM manifold_runs WHERE family = ${family} AND element = ${element}
    `;
    if (!cached.length) return null;
    const claimId = String(cached[0].claim_id ?? "");
    const row = await this.env.LEDGER.prepare("SELECT claim_data FROM claims WHERE claim_id = ?1")
      .bind(claimId).first<{ claim_data: string }>();
    return this.cachedResult(family, element, claimId, row);
  }

  private cachedResult(family: string, element: string, claimId: string, row: { claim_data: string } | null) {
    const invalid = { ok: false, cached: true, claim_id: claimId, error: "unverifiable_cached_analysis: explicit force required" };
    if (!row?.claim_data) return invalid;
    let data: ManifoldResult & { element: string; family: string };
    try {
      data = JSON.parse(row.claim_data);
    } catch {
      return invalid;
    }
    const matrix = data?.matrix;
    if (matrix?.contract !== MANIFOLD_MATRIX_CONTRACT) {
      return { ...invalid, error: "legacy_matrix_contract: explicit force required" };
    }
    if (data.element !== element || data.family !== family ||
        matrix.conflicting_reference_count !== 0 ||
        !Array.isArray(matrix.properties) || matrix.properties.join() !== MANIFOLD_PROPERTIES.join() ||
        !Number.isSafeInteger(matrix.complete_row_count) || matrix.complete_row_count < MIN_COMPLETE_ROWS ||
        data.potential_count !== matrix.complete_row_count || data.property_count !== MANIFOLD_PROPERTIES.length ||
        !Number.isFinite(data.pr) || !Array.isArray(data.eigenvalues) || data.eigenvalues.length !== data.property_count ||
        !data.eigenvalues.every(Number.isFinite) || typeof data.hyper_ribbon !== "boolean" ||
        !data.noise_baseline || !Number.isFinite(data.noise_baseline.p_value) || !Number.isFinite(data.noise_baseline.pr_p05)) {
      return invalid;
    }
    return {
      ok: true, cached: true, claim_id: claimId, matrix, descriptive_only: true,
      pr: data.pr, log_spacing_r2: data.log_spacing_r2, eigenvalues: data.eigenvalues,
      hyper_ribbon: data.hyper_ribbon, noise_baseline: data.noise_baseline,
      potential_count: data.potential_count, property_count: data.property_count,
    };
  }

  private async _runAnalysisInner(opts: AnalysisOptions): Promise<ManifoldResult> {
    await this.onStart(); // ensure schema
    const family = opts.family ?? "all";

    const revision = opts.force && opts.reuseUnchanged && family === "all" && opts.element !== "all" &&
      /^[a-f0-9]{40}$/.test(this.env.COMMIT_SHA ?? "") ? this.env.COMMIT_SHA : undefined;
    if (opts.force && !revision) {
      await this.sql`DELETE FROM manifold_runs WHERE family = ${family} AND element = ${opts.element}`;
    } else if (!opts.force) {
      const cached = await this.readCachedAnalysis(family, opts.element);
      if (cached) return cached;
    }

    // Apply the ledger's property-aware contamination gate before selection.
    const CLEAN = cleanRecordSqlPredicate();
    // The wildcard OR forces a scan even for a single element. Preserve the
    // scan's duplicate evidence order if SQLite uses the element/style index.
    const bindings: string[] = [];
    const filters = [ELASTIC_PROPERTY_FILTER, CLEAN];
    if (opts.element !== "all") filters.push("element = ?" + bindings.push(opts.element));
    if (family !== "all") filters.push("pair_style = ?" + bindings.push(family));
    const sql = `SELECT record_id, element, potential_id, potential_label, property, reference,
                        predicted, unit, pair_style, timestamp
                   FROM records
                  WHERE ${filters.join(" AND ")} ORDER BY rowid`;
    const dimensions = { element: opts.element, family };
    const claimId = canonicalRecurringClaimId("ManifoldAnalysis", dimensions);
    let records: Observation[];
    let previous: StoredClaim | undefined;
    let proof: unknown;
    if (revision) {
      // At most one proof per element DO. Reads of the observations and the
      // proposed claim share one D1 batch. Missing or changed bytes miss.
      this.sql`CREATE TABLE IF NOT EXISTS manifold_reuse (slot INTEGER PRIMARY KEY, digest TEXT NOT NULL)`;
      const [marker] = this.sql`SELECT digest FROM manifold_reuse WHERE slot=1 AND EXISTS (
        SELECT 1 FROM manifold_runs WHERE family=${family} AND element=${opts.element} AND claim_id=${claimId})`;
      proof = marker?.digest;
      const db = this.env.LEDGER;
      const [inputs, current] = await db.batch([
        db.prepare(sql).bind(...bindings),
        db.prepare(`SELECT claim_id, agent_id, claim_type, claim_data, evidence_ids,
                           confidence, description, timestamp FROM claims
                    WHERE claim_id=? AND status='proposed'`).bind(claimId),
      ]);
      if (!inputs.success || !current.success) throw new Error("Manifold snapshot unavailable");
      records = inputs.results as Observation[];
      previous = current.results[0] as StoredClaim | undefined;
    } else {
      records = await this.queryLedger<Observation>(sql, ...bindings);
    }
    const reusable = records.length <= 2048 && records.every(r =>
      Number.isFinite(r.reference) && Number.isFinite(r.predicted));
    if (revision && reusable && previous && proof && proof === await reuseProof(revision, records, previous)) {
      const cached = this.cachedResult(family, opts.element, claimId, previous);
      if (cached.ok) return cached;
    }
    if (revision) {
      await this.sql`DELETE FROM manifold_runs WHERE family = ${family} AND element = ${opts.element}`;
    }
    const observed = analyzeElasticMatrix(records);
    if (!observed.ok) {
      await retireManifoldClaim(this.env.LEDGER, dimensions, observed.error, observed.selection);
      return { ok: false, error: observed.error, matrix: observed.selection };
    }
    const { pr, eigenvalues, hyperRibbon, noiseBaseline, selection } = observed;
    const includedRecords = observed.included_indices.map(index => records[index]);

    // Persist DO-local + emit claim to env.LEDGER.
    const analysis = {
      pr,
      log_spacing_r2: this.logSpacingR2(eigenvalues),
      eigenvalues,
      potential_count: selection.complete_row_count,
      property_count: selection.properties.length,
      matrix: selection,
      descriptive_only: true,
      hyper_ribbon: hyperRibbon,
      noise_baseline: noiseBaseline,
    };
    const claimData = {
      ...dimensions,
      ...analysis,
      evidence_record_count: includedRecords.length,
      confidence_basis: "legacy heuristic, not a calibrated probability",
    };
    const evidenceIds = compactEvidenceIds(
      includedRecords.map((record) => recordEvidenceId(record.record_id)),
      240,
      `manifold:${opts.element}:${family}`,
    );
    const description = `Sample relative-error covariance ${opts.element}/${family}: PR=${analysis.pr.toFixed(4)}, ` +
      `shuffled PR 5th percentile=${noiseBaseline.pr_p05.toFixed(3)}, p=${noiseBaseline.p_value.toPrecision(3)}, ` +
      `n=${analysis.potential_count} complete C11/C12/C44 rows. Descriptive only. Physical coupling is uncontrolled.`;
    // A local cache marker must never outlive a failed ledger write.
    const input: RecurringClaimInput = {
      recomputedAt: new Date().toISOString(),
      agentId: "agent_alpha_manifold",
      claimType: "ManifoldAnalysis",
      dimensions,
      claimData,
      evidenceIds,
      confidence: hyperRibbon ? 0.85 : 0.6,
      description,
      evidenceRecordTimestamp: latestEvidenceRecordTimestamp(includedRecords.map((record) => record.timestamp)),
    };
    await upsertRecurringClaim(this.env.LEDGER, input);

    await this.sql`
      INSERT INTO manifold_runs (family, element, claim_id, pr)
      VALUES (${family}, ${opts.element}, ${claimId}, ${pr})
      ON CONFLICT DO NOTHING
    `;

    if (revision && reusable) {
      // Bind the exact bytes we wrote. A concurrent overwrite cannot certify
      // a different calculation even if it wins between D1 and local storage.
      const digest = await reuseProof(revision, records, recurringPayload(input));
      this.sql`INSERT OR REPLACE INTO manifold_reuse (slot,digest) VALUES (1,${digest})`;
    }
    return { ok: true, cached: false, claim_id: claimId, ...analysis };
  }

  /**
   * Storage stats RPC for /graph/agents.json. Returns DO-local row counts.
   */
  async getStorageStats(): Promise<Record<string, number>> {
    await this.onStart();
    const rows = await this.sql`SELECT COUNT(*) AS n FROM manifold_runs`;
    return { manifold_runs: Number(rows[0]?.n ?? 0) };
  }

  private logSpacingR2(eigenvalues: number[]): number {
    const values = eigenvalues.filter(v => v > 0).map(v => Math.log(v));
    if (values.length < 3) return 0;
    const n = values.length;
    const xs = values.map((_, i) => i);
    const meanX = xs.reduce((s, x) => s + x, 0) / n;
    const meanY = values.reduce((s, y) => s + y, 0) / n;

    let ssXY = 0, ssXX = 0, ssYY = 0;
    for (let i = 0; i < n; i++) {
      ssXY += (xs[i] - meanX) * (values[i] - meanY);
      ssXX += (xs[i] - meanX) ** 2;
      ssYY += (values[i] - meanY) ** 2;
    }

    if (ssXX === 0 || ssYY === 0) return 0;
    return +((ssXY * ssXY) / (ssXX * ssYY)).toFixed(3);
  }
}
