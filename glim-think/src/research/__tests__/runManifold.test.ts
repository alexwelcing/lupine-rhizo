import { afterEach, beforeEach, describe, expect, it } from "vitest";
// @ts-expect-error Test-only Node 22 SQLite; Worker tsconfig intentionally excludes Node types.
import { DatabaseSync } from "node:sqlite";
import { analyzeRunManifold } from "../runManifold";

type Row = { element: string; potential_id: string; potential_label: string; property: string; reference: number; predicted: number; unit: string; pair_style: string };
const common: Row[] = Array.from({ length: 12 }, (_, i) => (i - 6) / 100).flatMap((error, i) =>
  ["C11", "C12", "C44"].map(property => ({
    element: "Cu", potential_id: "p" + i, potential_label: "p" + i,
    property, reference: 100, predicted: 100 * (1 + error), unit: "GPa", pair_style: "fixture",
  })));
let sqlite: DatabaseSync;
let ledger: D1Database;
beforeEach(() => {
  sqlite = new DatabaseSync(":memory:");
  sqlite.exec("CREATE TABLE records (element TEXT,potential_id TEXT,potential_label TEXT,property TEXT,reference REAL,predicted REAL,unit TEXT,pair_style TEXT)");
  ledger = { prepare(sql: string) { return { bind(...bindings: string[]) { return {
    async all() { return { results: sqlite.prepare(sql).all(...bindings) }; },
  }; } }; } } as unknown as D1Database;
});
afterEach(() => sqlite.close());
function insert(rows: Row[]) {
  const statement = sqlite.prepare("INSERT INTO records VALUES (?,?,?,?,?,?,?,?)");
  for (const r of rows) statement.run(r.element, r.potential_id, r.potential_label, r.property, r.reference, r.predicted, r.unit, r.pair_style);
}
describe("POST /run manifold calculation with actual SQLite queries", () => {
  it("a temperature cannot complete a stiffness tensor, even alongside a valid duplicate", async () => {
    insert([...common, { ...common[1], unit: "K" }]);
    const result = await analyzeRunManifold(ledger);
    expect(result).toMatchObject({
      error: "insufficient_complete_observations", vectorCount: 11,
      matrix: { invalid_cell_count: 1, invalid_unit_cell_count: 1, duplicate_record_count: 1 },
    });
    expect(result).not.toHaveProperty("participationRatio");
  });
  it("counts discordant element-axis references once and only among included potentials", async () => {
    insert([...common, { ...common[0], potential_id: "partial", reference: 99 }]);
    const other = common.map(r => ({ ...r, element: "Al", reference: 130 }));
    insert(other);
    expect(await analyzeRunManifold(ledger)).toMatchObject({
      vectorCount: 24, matrix: { conflicting_reference_count: 0, excluded_row_count: 1 },
    });
    sqlite.exec("UPDATE records SET reference=reference+1 WHERE property='C11' AND potential_id IN ('p0','p1')");
    const mixed = await analyzeRunManifold(ledger);
    expect(mixed).toMatchObject({
      error: "inconsistent_references", vectorCount: 24, matrix: { conflicting_reference_count: 2 },
    });
    expect(mixed).not.toHaveProperty("covarianceMatrix");
  });
  it("reports one mode for perfectly correlated observations", async () => {
    insert(common);
    expect(await analyzeRunManifold(ledger)).toMatchObject({
      vectorCount: 12, participationRatio: 1, descriptiveOnly: true, hyperRibbon: true,
      noiseBaseline: { method: "independent-column-permutation", permutations: 5000, below_noise: true },
      matrix: { complete_row_count: 12, properties: ["C11", "C12", "C44"] },
    });
  });
  it("does not label low PR from unequal marginal variances as a signal", async () => {
    insert(common.map(r => r.property === "C11" ? r : { ...r, predicted: 100 }));
    expect(await analyzeRunManifold(ledger)).toMatchObject({
      vectorCount: 12, participationRatio: 1, hyperRibbon: false,
      noiseBaseline: { pr_p05: 1, p_value: 1, below_noise: false },
    });
  });
  it("filters additional properties before calculating the baseline", async () => {
    insert(common);
    const baseline = await analyzeRunManifold(ledger);
    insert(["a0", "E_coh", "C66", "B0"].map(property => ({ ...common[0], property })));
    expect(await analyzeRunManifold(ledger)).toEqual(baseline);
  });
  it("does not assemble one tensor from different elements sharing an ID", async () => {
    insert(common.map(r => ({ ...r, element: r.property === "C11" ? "Cu" : r.property === "C12" ? "Al" : "Fe" })));
    expect(await analyzeRunManifold(ledger)).toMatchObject({
      error: "insufficient_complete_observations", vectorCount: 0,
      matrix: { input_row_count: 36, complete_row_count: 0 },
    });
  });
  it("keeps the full declared elastic basis when C44 is absent", async () => {
    insert(common.filter(r => r.property !== "C44"));
    expect(await analyzeRunManifold(ledger)).toMatchObject({
      error: "insufficient_complete_observations",
      matrix: { complete_row_count: 0, missing_cell_count: 12, properties: ["C11", "C12", "C44"] },
    });
  });
  it("does not add a sample for an identical repeated cell", async () => {
    insert([...common, common[0]]);
    expect(await analyzeRunManifold(ledger)).toMatchObject({
      vectorCount: 12, participationRatio: 1,
      matrix: { duplicate_record_count: 1, complete_row_count: 12 },
    });
  });
  it("excludes a conflicting cell and retains the route's twelve-row minimum", async () => {
    insert([...common, { ...common[0], predicted: 105 }]);
    expect(await analyzeRunManifold(ledger)).toMatchObject({
      error: "insufficient_complete_observations", vectorCount: 11,
      matrix: { conflicting_cell_count: 1, excluded_row_count: 1 },
    });
  });
  it("abstains on zero observed variance", async () => {
    insert(common.map(r => ({ ...r, predicted: 100 })));
    expect(await analyzeRunManifold(ledger)).toMatchObject({ error: "no_observed_variation" });
  });
  it("binds a literal element filter instead of interpreting it as SQL", async () => {
    insert(common);
    expect(await analyzeRunManifold(ledger, { element: "Cu' OR 1=1 --" })).toMatchObject({
      error: "insufficient_complete_observations", matrix: { input_record_count: 0 },
    });
  });
  it("recovers the leading direction even when it is orthogonal to the all-ones vector", async () => {
    insert(common.map(r => ({
      ...r,
      predicted: r.property === "C12" ? 200 - r.predicted : r.property === "C44" ? 100 : r.predicted,
    })));
    const result = await analyzeRunManifold(ledger);
    expect(result.participationRatio).toBeCloseTo(1, 12);
    expect(result.topEigenvalue).toBeGreaterThan(0);
    const [x, y, z] = result.principalDirection!;
    expect(Math.abs(x)).toBeCloseTo(Math.SQRT1_2, 12);
    expect(y).toBeCloseTo(-x, 12);
    expect(z).toBeCloseTo(0, 12);
  });
  it("reports the leading eigenvalue without inventing a unique axis when two modes tie", async () => {
    insert(common.map(r => {
      const i = Number(r.potential_id.slice(1));
      const sign = r.property === "C11" ? i % 2 : Math.floor(i / 2) % 2;
      return { ...r, predicted: r.property === "C44" ? 100 : sign ? 101 : 99 };
    }));
    const result = await analyzeRunManifold(ledger);
    expect(result.participationRatio).toBeCloseTo(2, 12);
    expect(result.topEigenvalue).toBeCloseTo(result.traceCovariance! / 2, 12);
    expect(result.principalDirection).toBeNull();
  });
  it("applies the ledger contamination filter to sign-fixed elastic constants", async () => {
    insert(common.map(r => r.property === "C44" ? { ...r, reference: -r.reference, predicted: -r.predicted } : r));
    expect(await analyzeRunManifold(ledger)).toMatchObject({
      error: "insufficient_complete_observations", matrix: { complete_row_count: 0, excluded_row_count: 12 },
    });
  });
});
