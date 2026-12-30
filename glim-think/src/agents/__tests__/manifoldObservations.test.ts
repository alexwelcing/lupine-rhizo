import { beforeEach, describe, expect, it, vi } from "vitest";
import { createSqliteD1 } from "../../testing/sqliteD1";
import { Manifold } from "../manifold";
import { buildObservedManifoldMatrix, type ManifoldRecord } from "../../research/observedManifoldMatrix";

vi.mock("../base", () => ({ GlimThinkAgent: class {} }));
const { persist } = vi.hoisted(() => ({ persist: vi.fn(async (_db: unknown, _data: unknown) => undefined) }));
vi.mock("../../research/recurringClaims", async importOriginal => ({
  ...await importOriginal<typeof import("../../research/recurringClaims")>(),
  upsertRecurringClaim: persist,
}));

function recordsFor(label: string, e11: number, e12?: number, element = "Cu") {
  const values = [{ property: "C11", reference: 200, predicted: 200 * (1 + e11) }];
  if (e12 !== undefined) values.push(
    { property: "C12", reference: 100, predicted: 100 * (1 + e12) },
    { property: "C44", reference: 100, predicted: 100 },
  );
  return values.map(v => ({
    ...v, element, potential_label: label, unit: "GPa",
    record_id: `${element}:${label}:${v.property}`,
    pair_style: "fixture", timestamp: "2026-11-04T00:00:00Z",
  }));
}
const incomplete = [
  ...recordsFor("a", 0.1),
  ...recordsFor("b", 0.1, 0.1).filter(r => r.property === "C12"),
  ...recordsFor("c", -0.1, -0.1),
];
// Independent equal variance on two axes and a zero residual on the third.
const complete = Array.from({ length: 12 }, (_, i) =>
  recordsFor(String(i).padStart(2, "0"), (i % 2) / 10, (Math.floor(i / 2) % 2) / 10)).flat();

function agentFor(records: ManifoldRecord[], cachedClaim?: Record<string, unknown>) {
  const agent = Object.create(Manifold.prototype) as Manifold;
  const sql = vi.fn((parts: TemplateStringsArray) =>
    parts.join("").includes("SELECT claim_id, pr") && cachedClaim
      ? [{ claim_id: "cached-claim", pr: 1.6 }] : []);
  const first = vi.fn(async () => ({ claim_data: JSON.stringify(cachedClaim) }));
  Object.assign(agent, {
    sql,
    queryLedger: vi.fn(async () => records),
    env: { LEDGER: { prepare: () => ({ bind: () => ({ first }) }) } },
  });
  return agent;
}
async function runTool(agent: Manifold, records: ManifoldRecord[]) {
  const execute = agent.getTools().compute_manifold.execute!;
  return execute({ records }, { toolCallId: "matrix-test", messages: [] });
}

beforeEach(() => persist.mockClear());

describe("observed manifold matrix in the actual consumer", () => {
  it.each(["K", "MPa", "", undefined])("excludes a C12 cell with unit %s before measuring", async unit => {
    const rows = complete.map((r, i) => i === 1 ? { ...r, unit } : r);
    const agent = agentFor(rows);
    for (const result of [await runTool(agent, rows), await agent.runAnalysis({ element: "Cu" })]) {
      expect(result).toMatchObject({
        error: "insufficient_complete_observations",
        matrix: { complete_row_count: 11, invalid_cell_count: 1, invalid_unit_cell_count: 1 },
      });
    }
    expect(persist).not.toHaveBeenCalled();
  });

  it("withholds a pooled estimate for even one discordant complete reference, regardless of order", async () => {
    const records = complete.map((r, i) => i === 0 ? { ...r, reference: 200.001 } : r);
    const agent = agentFor(records);
    for (const result of [await runTool(agent, [...records].reverse()), await agent.runAnalysis({ element: "Cu" })]) {
      expect(result).toMatchObject({
        error: "inconsistent_references", matrix: { complete_row_count: 12, conflicting_reference_count: 1 },
      });
    }
    expect(persist).not.toHaveBeenCalled();
  });
  it("abstains in both entry points when only one row is fully observed", async () => {
    const agent = agentFor(incomplete);
    await expect(runTool(agent, incomplete)).resolves.toMatchObject({
      error: "insufficient_complete_observations",
      matrix: { input_row_count: 3, complete_row_count: 1, missing_cell_count: 4 },
    });
    await expect(agent.runAnalysis({ element: "Cu", force: true })).resolves.toMatchObject({
      ok: false, error: "insufficient_complete_observations",
      matrix: { excluded_row_count: 2 },
    });
    expect(persist).not.toHaveBeenCalled();
  });

  it("retains true zero residuals, excludes missing rows and attaches only used evidence", async () => {
    const unrelated = ["a0", "E_coh", "B0", "C66"].map(property => ({
      ...complete[0], record_id: "other:" + property, property,
    }));
    const records = [...unrelated, ...complete, ...recordsFor("missing", 0.8)];
    const agent = agentFor(records);
    const toolResult = await runTool(agent, records);
    expect(toolResult).toMatchObject({
      participationRatio: 2, potentialCount: 12, propertyCount: 3, hyperRibbon: false,
      descriptiveOnly: true,
      matrix: { complete_row_count: 12, excluded_row_count: 1, centered_rank_ceiling: 3 },
    });
    const result = await agent.runAnalysis({ element: "Cu", force: true });
    expect(result).toMatchObject({
      ok: true, pr: 2, potential_count: 12, descriptive_only: true,
      matrix: { input_record_count: 37, complete_row_count: 12, missing_cell_count: 2 },
    });
    expect(persist).toHaveBeenCalledOnce();
    const saved = persist.mock.calls[0][1] as unknown as {
      claimData: Record<string, unknown>; evidenceIds: string[];
    };
    expect(saved.claimData).toMatchObject({ evidence_record_count: 36, descriptive_only: true });
    expect(saved.evidenceIds).toHaveLength(36);
    expect(saved.evidenceIds.some(id => /missing|other/.test(id))).toBe(false);
    expect(saved.claimData.noise_baseline).toEqual(result.noise_baseline);
    expect(toolResult).toMatchObject({ noiseBaseline: result.noise_baseline });
    expect(result.noise_baseline).toMatchObject({ p_value: 1, below_noise: false });
    expect(result.eigenvalues?.[2]).toBe(0);
    expect(result.eigenvalues?.[0]).toBeCloseTo(result.eigenvalues![1], 12);
    const reversed = await runTool(agent, [...records].reverse());
    expect(reversed).toEqual(toolResult);
  });

  it("uses an element index without reordering duplicate evidence or admitting outliers", async () => {
    const ledger = createSqliteD1();
    try {
      ledger.exec(`CREATE TABLE records (
        record_id TEXT PRIMARY KEY, element TEXT, potential_id TEXT, potential_label TEXT,
        property TEXT, reference REAL, predicted REAL, unit TEXT, pair_style TEXT, timestamp TEXT
      )`);
      const insert = ledger.raw.prepare("INSERT INTO records VALUES (?, ?, NULL, ?, ?, ?, ?, ?, ?, ?)");
      const rows = [
        ...complete,
        { ...complete[0], record_id: "repeat", pair_style: "alternate" },
        { ...complete[0], record_id: "outlier", predicted: 9999 },
        { ...complete[0], record_id: "other", property: "a0" },
        ...recordsFor("e", 0.1, 0.2, "Fe"),
      ];
      for (const r of rows) {
        insert.run(r.record_id, r.element, r.potential_label, r.property, r.reference,
          r.predicted, r.unit, r.pair_style, r.timestamp);
      }
      const agent = agentFor([]);
      const queryLedger = vi.fn(async (sql: string, ...args: string[]) => ledger.raw.prepare(sql).all(...args));
      Object.assign(agent, { queryLedger });
      const evidence = complete.map(r => `record:${r.record_id}`);
      evidence.splice(1, 0, "record:repeat");
      for (const index of [
        "",
        "CREATE INDEX idx_records_el_ps ON records(element, pair_style)",
        "CREATE INDEX idx_records_element ON records(element)",
      ]) {
        if (index) ledger.exec(index);
        const result = await agent.runAnalysis({ element: "Cu", force: true });
        expect(result).toMatchObject({
          ok: true, pr: 2, matrix: { input_record_count: 37, complete_row_count: 12, duplicate_record_count: 1 },
        });
        expect(persist.mock.calls.at(-1)?.[1]).toMatchObject({ evidenceIds: evidence });
        const [sql, ...args] = queryLedger.mock.calls.at(-1)!;
        const plan = ledger.raw.prepare(`EXPLAIN QUERY PLAN ${sql}`).all(...args);
        if (index) expect(plan.some(row => String(row.detail).includes("SEARCH records"))).toBe(true);
      }
      await expect(agent.runAnalysis({ element: "all", force: true })).resolves.toMatchObject({
        matrix: { input_record_count: 40 },
      });
      await expect(agent.runAnalysis({ element: "Cu", family: "fixture", force: true })).resolves.toMatchObject({
        matrix: { input_record_count: 36 },
      });
      await expect(agent.runAnalysis({ element: "all", family: "fixture", force: true })).resolves.toMatchObject({
        matrix: { input_record_count: 39 },
      });
    } finally {
      ledger.close();
    }
  });

  it("replays the checked-in Distill elastic benchmark through the fleet query", async () => {
    const fs = (globalThis as unknown as {
      process: { getBuiltinModule(name: string): { readFileSync(path: string, encoding: string): string } };
    }).process.getBuiltinModule("node:fs");
    const csv = fs.readFileSync("../distill/benchmarks/nist_populated_all.csv", "utf8");
    const [header, ...lines] = csv.trim().split(/\r?\n/);
    expect(header).toBe("material,potential,property,reference,predicted,unit,nist_id,pair_style,doi,kim_model");
    // This fixture is unquoted. Reject a changed format instead of silently
    // shifting identity columns or collapsing different models by short label.
    expect(csv).not.toContain('"');
    const ledger = createSqliteD1();
    try {
      ledger.exec(`CREATE TABLE records (
        record_id TEXT PRIMARY KEY, element TEXT, potential_id TEXT, potential_label TEXT,
        property TEXT, reference REAL, predicted REAL, unit TEXT, pair_style TEXT, timestamp TEXT
      )`);
      const insert = ledger.raw.prepare("INSERT INTO records VALUES (?,?,?,?,?,?,?,?,?,NULL)");
      for (const [i, line] of lines.entries()) {
        const fields = line.split(",");
        const [element, label, property, reference, predicted, unit, , style, , model] = fields;
        if (fields.length !== 10 || !model) throw new Error(`Invalid benchmark row ${i + 2}`);
        insert.run(String(i), element, model, label, property, Number(reference), Number(predicted), unit, style);
      }
      const agent = agentFor([]);
      Object.assign(agent, { queryLedger: async (sql: string, ...args: string[]) =>
        ledger.raw.prepare(sql).all(...args) });
      // Regression expectations for this file only. Live coverage depends on
      // the records in D1 and must be measured separately.
      const expected = {
        Al: 88, Cu: 70, Ni: 81, Ag: 25, Au: 26, Pt: 20, Pd: 23, Pb: 12,
        Fe: 69, Cr: 21, Mo: 25, W: 35, V: 17, Nb: 13, Ta: 22,
      };
      for (const [element, count] of Object.entries(expected)) {
        const result = await agent.runAnalysis({ element, force: true });
        expect(result, element).toMatchObject({
          ok: true, potential_count: count, descriptive_only: true,
          matrix: { label_identity_row_count: 0, complete_row_count: count },
          noise_baseline: { permutations: 5000 },
          hyper_ribbon: !["Al", "Fe", "Au", "Nb"].includes(element),
        });
      }
      expect(persist).toHaveBeenCalledTimes(15);
    } finally {
      ledger.close();
    }
  });

  it("preserves identical repetitions without creating samples and excludes conflicting cells", () => {
    const same = { ...complete[0], unit: "gpa" };
    const duplicate = buildObservedManifoldMatrix([...complete, same]);
    expect(duplicate).toMatchObject({
      ok: true, selection: { complete_row_count: 12, duplicate_record_count: 1 },
    });
    if (duplicate.ok) expect(duplicate.included_indices).toHaveLength(37);
    const conflict = buildObservedManifoldMatrix([...complete, { ...same, predicted: 210 }]);
    expect(conflict).toMatchObject({
      ok: false, error: "insufficient_complete_observations",
      selection: { complete_row_count: 11, excluded_row_count: 1, conflicting_cell_count: 1 },
    });
  });

  it("excludes zero-reference and nonfinite cells instead of inventing zero errors", () => {
    const extra = [
      ...recordsFor("zero-ref", 0, 0).map(r => r.property === "C11" ? { ...r, reference: 0 } : r),
      ...recordsFor("nonfinite", 0, 0).map(r => r.property === "C12" ? { ...r, predicted: NaN } : r),
    ];
    expect(buildObservedManifoldMatrix([...complete, ...extra])).toMatchObject({
      ok: true, selection: { complete_row_count: 12, excluded_row_count: 2, invalid_cell_count: 2 },
    });
  });

  it("keeps elements and supplied potential identities distinct", () => {
    const byElement = buildObservedManifoldMatrix([
      ...recordsFor("shared-label", 0, 0, "Cu"), ...recordsFor("shared-label", 0.1, 0.1, "Al"),
    ]);
    expect(byElement).toMatchObject({ ok: false, error: "insufficient_complete_observations", selection: { complete_row_count: 2 } });
    const byId = buildObservedManifoldMatrix([
      ...recordsFor("shared-label", 0, 0).map(r => ({ ...r, potential_id: "id-a" })),
      ...recordsFor("shared-label", 0.1, 0.1).map(r => ({ ...r, potential_id: "id-b" })),
    ]);
    expect(byId).toMatchObject({
      ok: false, error: "insufficient_complete_observations", selection: { complete_row_count: 2, label_identity_row_count: 0 },
    });
  });

  it("abstains without observed variation or when only unrelated properties are available", async () => {
    const same = complete.map(r => ({ ...r, predicted: r.reference }));
    const agent = agentFor(same);
    await expect(runTool(agent, same)).resolves.toMatchObject({ error: "no_observed_variation" });
    await expect(agent.runAnalysis({ element: "Cu", force: true })).resolves.toMatchObject({
      ok: false, error: "no_observed_variation",
    });
    const wide = Array.from({ length: 6 }, (_, i) => ({
      element: "Cu", potential_label: "a", property: `p${i}`, reference: 1, predicted: 2,
    }));
    expect(buildObservedManifoldMatrix(wide)).toMatchObject({
      ok: false, error: "insufficient_complete_observations", selection: { complete_row_count: 0 },
    });
    expect(persist).not.toHaveBeenCalled();
  });

  it("fails closed at eleven complete rows even if there are duplicate records", async () => {
    const eleven = [...complete.slice(3), ...complete.slice(3)];
    const agent = agentFor(eleven);
    for (const result of [await runTool(agent, eleven), await agent.runAnalysis({ element: "Cu" })]) {
      expect(result).toMatchObject({
        error: "insufficient_complete_observations",
        matrix: { complete_row_count: 11, minimum_complete_rows: 12, duplicate_record_count: 33 },
      });
      expect(result).not.toHaveProperty("pr");
    }
    expect(persist).not.toHaveBeenCalled();
  });

  it("does not cache success if the ledger write fails", async () => {
    const agent = agentFor(complete);
    persist.mockRejectedValueOnce(new Error("ledger offline"));
    await expect(agent.runAnalysis({ element: "Cu" })).rejects.toThrow("ledger offline");
    expect(vi.mocked(agent.sql).mock.calls.some(([sql]) => sql.join("").includes("INSERT INTO manifold_runs"))).toBe(false);
  });

  it("does not relabel a legacy scalar cache as an observed-matrix result", async () => {
    const agent = agentFor(incomplete, { pr: 1.6, hyper_ribbon: true });
    const result = await agent.runAnalysis({ element: "Cu" });
    expect(result).toMatchObject({
      ok: false, cached: true, error: "legacy_matrix_contract: explicit force required",
    });
    expect(result).not.toHaveProperty("pr");
    expect(persist).not.toHaveBeenCalled();
  });
  it("rehydrates coverage for a current-contract cached result without recomputing", async () => {
    const firstAgent = agentFor(complete);
    await firstAgent.runAnalysis({ element: "Cu", force: true });
    const saved = persist.mock.calls[0][1] as { claimData: Record<string, unknown> };
    const previous = agentFor([], { ...saved.claimData, matrix: {
      ...saved.claimData.matrix as object, contract: "elastic-complete-cases-v2",
    } });
    await expect(previous.runAnalysis({ element: "Cu" })).resolves.toMatchObject({
      ok: false, cached: true, error: "legacy_matrix_contract: explicit force required",
    });
    const cachedAgent = agentFor([], saved.claimData);
    persist.mockClear();
    await expect(cachedAgent.runAnalysis({ element: "Cu" })).resolves.toMatchObject({
      ok: true, cached: true, pr: 2, descriptive_only: true,
      matrix: { complete_row_count: 12, centered_rank_ceiling: 3 },
      noise_baseline: saved.claimData.noise_baseline,
    });
    expect(persist).not.toHaveBeenCalled();
  });

});
