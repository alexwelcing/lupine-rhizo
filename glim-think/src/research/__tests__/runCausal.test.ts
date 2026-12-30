import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { createSqliteD1, type SqliteD1Harness } from "../../testing/sqliteD1";
import { analyzeRunCausal } from "../runCausal";

describe("POST /run causal correlations", () => {
  let ledger: SqliteD1Harness;
  beforeEach(() => {
    ledger = createSqliteD1();
    ledger.exec(`
      CREATE TABLE records (element TEXT, pair_style TEXT, property TEXT, reference REAL, predicted REAL,
        potential_id TEXT DEFAULT 'p', unit TEXT DEFAULT 'GPa');
      INSERT INTO records(element,pair_style,property,reference,predicted) VALUES
        ('Fe','eam','C11',1,3), ('Fe','eam','C12',2,2), ('Fe','eam','C44',3,1),
        ('Cu','meam','C11',11,13), ('Cu','meam','C12',12,12), ('Cu','meam','C44',13,11),
        ('Fe','eam','C44',0,100), ('Fe','eam','C44',NULL,100), ('Cu','eam','B',15,15);
    `);
  });
  afterEach(() => ledger.close());

  it("computes pooled and grouped sign reversals from one filtered read", async () => {
    expect(await analyzeRunCausal(ledger.db)).toMatchObject({
      pooledCorrelation: 0.9481, pooledN: 6, descriptiveOnly: true,
      withinElement: [{ element: "Cu", n: 3, r: -1 }, { element: "Fe", n: 3, r: -1 }],
      withinPairStyle: [{ pair_style: "eam", n: 3, r: -1 }, { pair_style: "meam", n: 3, r: -1 }],
      simpsonsParadoxes: [
        { element: "Cu", withinR: -1, pooledR: 0.9481 },
        { element: "Fe", withinR: -1, pooledR: 0.9481 },
      ],
      paradoxDetected: true,
    });
    expect(ledger.readQueries()).toHaveLength(1);
  });

  it("binds the element and both style lists even above 100 styles", async () => {
    ledger.exec("INSERT INTO records VALUES ('Cu','eam','C44',10,10,'a','GPa'), ('Cu','other','C12',2,4,'b','GPa')");
    const onlyStyles = ["eam", "meam", ...Array.from({ length: 110 }, (_, i) => "style-" + i)];
    expect(await analyzeRunCausal(ledger.db, { element: "Cu", onlyStyles, excludeStyles: ["eam"] }))
      .toMatchObject({ pooledN: 3, pooledCorrelation: -1, paradoxDetected: null });
    expect(ledger.readQueries()[0].bindings).toHaveLength(3);
    expect((await analyzeRunCausal(ledger.db, { element: "Cu's" })).pooledN).toBe(0);
  });

  it("prevents a Kelvin record from reversing the result and never fills missing predictions with zero", async () => {
    ledger.exec(`DELETE FROM records;
      INSERT INTO records VALUES ('Cu','eam','C11',180,180,'p','GPa'),
        ('Cu','eam','C12',120,120,'p','GPa'),('Cu','eam','C44',80,80,'p','GPa'),
        ('Cu','eam','C11',350,10,'k','K'),('Cu','eam','C11',180,NULL,'missing','GPa'),
        ('Cu','eam','C44',80,78,'unlabelled',''),('Cu','eam','C12',120,9999,'bad','GPa'),
        ('Cu','eam','C44',80,80,'p','gpa')`);
    expect(await analyzeRunCausal(ledger.db)).toMatchObject({
      pooledN: 3, pooledCorrelation: 1, paradoxDetected: null,
      selection: { inputRecords: 8, invalidRecords: 4, duplicates: 1 },
    });
  });

  it.each([
    ["120,13,'q','GPa'", "inconsistent_references"],
    ["11,14,'p','GPa'", "conflicting_measurements"],
  ])("withholds a pooled estimate when the filtered comparison is ambiguous (%s)", async (values, error) => {
    ledger.exec("INSERT INTO records VALUES ('Cu','meam','C11'," + values + ")");
    expect(await analyzeRunCausal(ledger.db)).toMatchObject({
      error, pooledN: 0, pooledCorrelation: null, paradoxDetected: null,
      withinElement: [], withinPairStyle: [], simpsonsParadoxes: [],
    });
    expect(await analyzeRunCausal(ledger.db, { element: "Fe" })).toMatchObject({ pooledN: 3, pooledCorrelation: -1 });
  });

  it.each(["reference=101.1", "predicted=101.1", "reference=101.1,predicted=101.1"])(
    "never correlates a constant decimal column (%s)", async mutation => {
      ledger.exec("DELETE FROM records WHERE element='Cu' OR reference IS NULL OR reference=0");
      ledger.exec("UPDATE records SET reference=reference+100, predicted=predicted+100");
      ledger.exec("UPDATE records SET " + mutation);
      expect(await analyzeRunCausal(ledger.db)).toMatchObject({
        pooledN: 3, pooledCorrelation: null, error: "undefined_correlation", paradoxDetected: null,
      });
    });

  it("counts repeats within conflicting identities independently of insertion order", async () => {
    for (const predictions of [[110, 111, 111], [111, 111, 110]]) {
      ledger.exec("DELETE FROM records");
      for (const pred of predictions) ledger.exec(`INSERT INTO records VALUES ('Cu','eam','C11',100,${pred},'a','GPa')`);
      expect(await analyzeRunCausal(ledger.db)).toMatchObject({
        error: "conflicting_measurements", selection: { inputRecords: 3, duplicates: 1 },
      });
    }
  });

  it("marks sparse and constant groups unavailable without reporting a negative screen", async () => {
    ledger.exec("DELETE FROM records WHERE element='Cu' AND property<>'C11'");
    const sparse = await analyzeRunCausal(ledger.db);
    expect(sparse.withinElement).toContainEqual({ element: "Cu", n: 1, r: null });
    expect(sparse.paradoxDetected).toBeNull();
    expect(await analyzeRunCausal(ledger.db, { element: "Cu" })).toMatchObject({
      pooledN: 1, pooledCorrelation: null, error: "insufficient_observations", paradoxDetected: null,
    });
    ledger.exec("UPDATE records SET predicted=2");
    expect(await analyzeRunCausal(ledger.db, { element: "Fe" })).toMatchObject({
      pooledN: 3, pooledCorrelation: null, error: "undefined_correlation", paradoxDetected: null,
    });
  });
});
