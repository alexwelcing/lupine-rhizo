import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { createSqliteD1, type SqliteD1Harness } from "../../testing/sqliteD1";
import { analyzeRunCausal } from "../runCausal";

describe("POST /run causal correlations", () => {
  let ledger: SqliteD1Harness;
  beforeEach(() => {
    ledger = createSqliteD1();
    ledger.exec(`
      CREATE TABLE records (element TEXT, pair_style TEXT, property TEXT, reference REAL, predicted REAL);
      INSERT INTO records VALUES
        ('Fe','eam','C11',1,3), ('Fe','eam','C12',2,2), ('Fe','eam','C44',3,1),
        ('Cu','meam','C11',11,13), ('Cu','meam','C12',12,12), ('Cu','meam','C44',13,11),
        ('Fe','eam','C44',0,100), ('Fe','eam','C44',NULL,100), ('Cu','eam','B',15,15);
    `);
  });
  afterEach(() => ledger.close());

  it("computes pooled and grouped sign reversals from one filtered read", async () => {
    expect(await analyzeRunCausal(ledger.db)).toEqual({
      pooledCorrelation: 0.9481, pooledN: 6,
      withinElement: [{ element: "Fe", n: 3, r: -1 }, { element: "Cu", n: 3, r: -1 }],
      withinPairStyle: [{ pair_style: "eam", n: 3, r: -1 }, { pair_style: "meam", n: 3, r: -1 }],
      simpsonsParadoxes: [
        { element: "Fe", withinR: -1, pooledR: 0.9481 },
        { element: "Cu", withinR: -1, pooledR: 0.9481 },
      ],
      paradoxDetected: true,
    });
    expect(ledger.readQueries()).toHaveLength(1);
  });

  it("binds the element and both style lists even above 100 styles", async () => {
    ledger.exec("INSERT INTO records VALUES ('Cu','eam','C44',10,10), ('Cu','other','C12',2,4)");
    const onlyStyles = ["eam", "meam", ...Array.from({ length: 110 }, (_, i) => "style-" + i)];
    expect(await analyzeRunCausal(ledger.db, { element: "Cu", onlyStyles, excludeStyles: ["eam"] }))
      .toMatchObject({ pooledN: 3, pooledCorrelation: -1, paradoxDetected: false });
    expect(ledger.readQueries()[0].bindings).toHaveLength(3);
    expect((await analyzeRunCausal(ledger.db, { element: "Cu's" })).pooledN).toBe(0);
  });

  it("retains sparse groups and the existing arithmetic for null predictions", async () => {
    ledger.exec("INSERT INTO records VALUES (NULL,NULL,'C11',4,NULL), ('Fe',NULL,'C12',3,3)");
    const result = await analyzeRunCausal(ledger.db);
    expect(result.pooledCorrelation).toBe(0.9235);
    expect(result.withinElement.at(-1)).toEqual({ element: "null", n: 1, r: NaN });
    expect(result.withinPairStyle.at(-1)).toEqual({ pair_style: "null", n: 2, r: NaN });
    expect(result.simpsonsParadoxes.map(p => p.element)).not.toContain("null");
  });
});
