// Offline only. The evaluator and manifold code are bundled from this checkout.
// Archives are read as data. No model, Worker, ledger or user input is needed.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { fileURLToPath, pathToFileURL } from "node:url";
import { createRequire } from "node:module";
import { DatabaseSync } from "node:sqlite";

const { build } = createRequire(new URL("../glim-think/package.json", import.meta.url))("esbuild");

export const sourceRevision = "067609a577c7006252486d2a8ac24d178a835b8e";
const kit = "replication/error-geometry/data/anchors/";
export const sources = {
  chgnet: [kit + "chgnet_results.json", "32b1affd1c4c46c2a4ad9a3b3bae15432e29beb7d430697a9851007c9f30ca62"],
  mace: [kit + "mace_results.json", "1fdfd28f801700f5ef48f4080b52d967cc77bcf189aa45886f8f8b308d43f5f2"],
  orb_v3: [kit + "orb_v3_results.json", "ece1f5cb4d8ed80bf3fb65b9bf3c0929d95cb33ee084f956f53ff939f9af4150"],
  nist: ["distill/benchmarks/nist_populated_all.csv", "527f72ef488aef3f830cc023182506a04a56573d55197382f28e0365828c1156"],
  desktop: ["desktop/research/error_geometry_165.csv", "011618c445a1c3a1e8d1a790e1c1cbaeb395c1150d0ea9fff9cef6a029f5040c"],
  alignment: ["archive/2026-07-01/mlip_immi/cross_mlip_alignment_ingest.json", "8b587008da8d66696fb55dd3a317debe9f02e1b6448ca1cdf64190ddd10656f0"],
  v7: ["data/mlip_benchmarks/kimi_2026_06_07/cross_mlip_cloud_v7_results.json", "e0662d04c559b462252d92e1ed2054739eecf20d0ba24f6cdc7d00adbdc83961"],
};
export function verified(name, bytes) {
  const [path, sha] = sources[name];
  assert.equal(createHash("sha256").update(bytes).digest("hex"), sha, "source mismatch: " + path);
  return bytes.toString("utf8");
}
function read(name) {
  return verified(name, readFileSync(new URL("../" + sources[name][0], import.meta.url)));
}
const json = name => JSON.parse(read(name));
function csv(name) {
  const raw = read(name);
  assert(!raw.includes('"')); // only the two pinned unquoted CSVs
  const [header, ...lines] = raw.trimEnd().split(/\r?\n/);
  const keys = header.split(",");
  return lines.map(line => {
    const fields = line.split(",");
    assert.equal(fields.length, keys.length);
    return Object.fromEntries(keys.map((key, i) => [key, fields[i]]));
  });
}

const compiled = await build({
  stdin: { resolveDir: fileURLToPath(new URL("../glim-think/src/research/", import.meta.url)),
    contents: ["elasticManifold", "observedManifoldMatrix", "recordValidation", "hypothesisTests"]
      .map(name => 'export * from "./' + name + '.ts"').join(";") },
  bundle: true, write: false, platform: "node", format: "esm",
});
const engine = await import("data:text/javascript;base64," + Buffer.from(compiled.outputFiles[0].contents).toString("base64"));
const { analyzeElasticMatrix, isContaminatedRecord, MANIFOLD_PROPERTIES: axes } = engine;
const id = "h_orthogonal_mlip_errors_mace_chgnet";
const test = engine.hypothesisTest({ id, title: JSON.parse(engine.registeredHypotheses)[id] });

export function classical() {
  return csv("nist").map((r, i) => ({
    element: r.material, potential_id: r.kim_model, potential_label: r.potential, pair_style: r.pair_style,
    predicted: Number(r.predicted), reference: Number(r.reference), property: r.property, unit: r.unit, line: i + 2,
  }));
}

// Preserve the complete-case and range gates on every deletion. Repeats
// of an identity leave together. No imputation below the sample floor.
export function sensitivity(input) {
  const rows = input.filter(r => !isContaminatedRecord(r));
  assert(rows.every(r => r.potential_id && r.unit === "GPa"));
  assert.equal(new Set(rows.map(r => r.element)).size, 1);
  const project = result => result.ok ? {
    n: result.selection.complete_row_count, pr: result.pr, p: result.noiseBaseline.p_value,
    ribbon: result.hyperRibbon,
  } : { n: result.selection?.complete_row_count, error: result.error };
  const base = analyzeElasticMatrix(rows);
  if (!base.ok) return { baseline: project(base), status: "insufficient_data", omissions: [] };
  const ids = [...new Set(base.included_indices.map(i => rows[i].potential_id))].sort();
  const omissions = ids.map(omitted => ({
    omitted, ...project(analyzeElasticMatrix(rows.filter(r => r.potential_id !== omitted))),
  }));
  const flips = omissions.filter(r => !r.error && base.hyperRibbon !== r.ribbon).length;
  const unavailable = omissions.filter(r => r.error).length;
  return { baseline: project(base), flips, unavailable, omissions,
    status: unavailable ? "insufficient_data" : flips ? "sensitive" : "unchanged" };
}

const modelKeys = { mace: "mace-mp-0", chgnet: "chgnet", orb_v3: "orb-v3" };
export function anchors() {
  return Object.keys(modelKeys).flatMap(name => {
    const { model, method, runtime, published_reference, results } = json(name);
    return results.flatMap(row => axes.map(property => ({
      record_id: [name, row.element, property].join("/"), element: row.element, property,
      predicted: row[property], reference: published_reference[row.element][property],
      potential_id: modelKeys[name], potential_label: model, unit: "GPa",
      structure: row.structure, method, package: runtime.packages[name === "mace" ? "mace-torch" : name === "chgnet" ? "chgnet" : "orb-models"],
      source: sources[name][1], fitFlag: row.failures.length > 0,
    })));
  });
}

// The only allowlisted calculation here is a replay of the frozen anchor
// panel. The receipt fixes the model, reference, calculation and observed
// values together. Even a successful replay supplies no ledger linkage.
export function replay(rows) {
  const select = r => test.elements.includes(r.element) && test.models.includes(r.potential_id);
  const panel = anchors().filter(select);
  assert.equal(panel.length, 18);
  const problems = new Set();
  const key = r => [r.element, r.property, r.potential_id].join("/");
  const expected = new Map(panel.map(r => [key(r), r]));
  const keys = new Set();
  for (const r of panel) {
    if (r.fitFlag) problems.add("fit_flag");
    if (r.property !== "C11") continue;
    const c12 = expected.get(r.element + "/C12/" + r.potential_id);
    const c44 = expected.get(r.element + "/C44/" + r.potential_id);
    if (!(r.predicted > Math.abs(c12.predicted) && c44.predicted > 0 && r.predicted + 2 * c12.predicted > 0)) {
      problems.add("unstable_tensor");
    }
  }
  for (const r of rows) {
    const ref = expected.get(key(r));
    if (!ref) { problems.add("outside_panel"); continue; }
    keys.add(key(r));
    if (r.source !== ref.source || r.potential_label !== ref.potential_label || r.package !== ref.package ||
        r.structure !== ref.structure || r.method !== ref.method || r.record_id !== ref.record_id) problems.add("source_mismatch");
    if (r.reference !== ref.reference) problems.add("reference_mismatch");
    if (r.predicted !== ref.predicted) problems.add("measurement_mismatch");
    if (r.unit !== "GPa" || r.fitFlag !== false || isContaminatedRecord(r)) problems.add("invalid_observation");
  }
  if (keys.size !== test.elements.length * test.models.length * axes.length) problems.add("missing_cell");
  if (problems.size) return { status: "insufficient_data", reasons: [...problems].sort() };
  const result = engine.measureHypothesis(test, rows);
  if (result.verdict !== "measured") return { status: "insufficient_data", reasons: [result.reason] };
  return { status: "archive_replay_only", metrics: result.metrics, cells: result.evidence.length };
}

// Use the registered selector itself to distinguish the narrower classical
// cohort from the all-style fleet screen. The local table has no real IDs.
async function registeredRows(rows, element) {
  const db = new DatabaseSync(":memory:");
  try {
    db.exec("CREATE TABLE records(record_id, element, potential_id, potential_label, pair_style, property, reference, predicted, unit)");
    const insert = db.prepare("INSERT INTO records VALUES (?,?,?,?,?,?,?,?,?)");
    for (const r of rows) insert.run(String(r.line), r.element, r.potential_id, r.potential_label,
      r.pair_style, r.property, r.reference, r.predicted, r.unit);
    const local = { prepare: sql => ({ bind: (...args) => ({ all: () => ({ results: db.prepare(sql).all(...args) }) }) }) };
    const key = "h_property_split_" + element;
    const spec = engine.hypothesisTest({ id: key, title: JSON.parse(engine.registeredHypotheses)[key] });
    return (await engine.hypothesisInputs(local, spec)).rows;
  } finally {
    db.close();
  }
}

export async function audit() {
  const models = anchors(), rows = classical();
  const refs = {};
  for (const { element, property, reference } of rows) {
    const key = element + "/" + property;
    if (key in refs) assert.equal(refs[key].classical, reference);
    const values = new Set(models.filter(m => m.element === element && m.property === property).map(m => m.reference));
    assert.equal(values.size, 1);
    refs[key] = { classical: reference, anchors: [...values][0] };
  }
  const referenceDifferences = Object.fromEntries(Object.entries(refs).filter(([, r]) => r.anchors !== r.classical));
  const archive = replay(models.filter(r => test.elements.includes(r.element) && test.models.includes(r.potential_id)));
  assert.equal(archive.status, "archive_replay_only");
  const recorded = json("alignment").claims[0].claim_data.per_element;
  for (const el of test.elements) {
    const cosine = recorded.find(r => r.element === el).pairwise_cosines["mace-chgnet"];
    assert(Math.abs(archive.metrics[el + "_cosine"] - cosine) < 1e-12);
  }
  const desktop = csv("desktop").filter(r => r.cohort === "anchor");
  const repeated = models.filter(r => {
    const flat = desktop.find(x => x.element === r.element && modelKeys[x.model_id] === r.potential_id);
    return Number(flat["pred_" + r.property.toLowerCase() + "_gpa"]) === Number(r.predicted.toFixed(12));
  });
  const other = json("v7").elastic_constants.filter(r => r.model === "chgnet");
  const chgnet = models.filter(r => r.potential_id === "chgnet");
  const different = chgnet.filter(r => other.find(x => x.element === r.element)[r.property] !== r.predicted);
  const omissions = {}, registeredStyles = {};
  for (const el of ["Pb", "Mo", "V", "Au"]) {
    const subset = rows.filter(r => r.element === el);
    omissions[el] = sensitivity(subset);
    registeredStyles[el] = sensitivity(await registeredRows(subset, el));
  }
  return { sourceRevision, sources, id, archive, referenceDifferences,
    fitFlags: [...new Set(models.filter(x => x.fitFlag).map(x => x.element + "/" + x.potential_id))],
    desktopMatchesAt12Places: repeated.length, desktopStrainLabels: [...new Set(desktop.map(row => row.strain_delta))],
    chgnet: { differentCells: different.length, agC11AnchorGPa: chgnet.find(x => x.element === "Ag" && x.property === "C11").predicted,
      agC11OtherRaw: other.find(x => x.element === "Ag").C11 },
    ledgerEligibility: "insufficient_data", reasons: ["no_source_join_to_ledger", "unverified_checkpoint_and_conditions"],
    omissions, registeredStyles };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  console.log(JSON.stringify(await audit(), null, 2));
}
