/** Reviewed, append-only OpenKIM import. No raw D1 rows in the deployment log. */
import { createHash } from "node:crypto";
import { readFileSync, writeFileSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { spawnSync } from "node:child_process";
import { archiveQueryArguments } from "./query-public-activity-archive.mjs";
import { isContaminatedRecord } from "../src/research/recordValidation.ts";
import { buildObservedManifoldMatrix, MANIFOLD_PROPERTIES, MIN_COMPLETE_ROWS } from "../src/research/observedManifoldMatrix.ts";

export const elements = "Ag Au Pt Pd Pb Cr Mo W V Nb Ta".split(" ");
const source = "distill/benchmarks/nist_populated_tier2.csv";
const measurements = "distill/benchmarks/kim_elastic_results_tier2.csv";
const sha256 = "07a7db14c3ee9bbba521c4f52072838667d013808d12d2cbec082cfc54553ba0";
const measurementHash = "09795b4973d2555cea3e60bc25964418984335cb1d6b91c8e3064579d7f4ca84";
const hash = value => createHash("sha256").update(value).digest("hex");
const quote = value => "'" + value.replaceAll("'", "''") + "'";

function rows(path, digest) {
  const data = readFileSync(new URL("../../" + path, import.meta.url), "utf8").replaceAll("\r\n", "\n");
  if (hash(data) !== digest || data.includes('"')) throw new Error("Review the changed benchmark before importing");
  const [head, ...lines] = data.trimEnd().split("\n");
  const keys = head.split(",");
  return lines.map(line => {
    const values = line.split(",");
    if (values.length !== keys.length) throw new Error("Invalid column count");
    return Object.fromEntries(keys.map((key, j) => [key, values[j]]));
  });
}

export function benchmark() {
  const cells = rows(source, sha256);
  const models = rows(measurements, measurementHash);
  if (cells.length !== 3 * models.length) throw new Error("Incomplete source");
  return models.map((model, i) => {
    const { species: element, model_id: id, short_label: label, crystal } = model;
    const triple = cells.slice(3 * i, 3 * i + 3);
    if (!elements.includes(element) || !id || !label || !["bcc", "fcc"].includes(crystal))
      throw new Error("Unexpected benchmark identity");
    return triple.map((r, j) => {
      const property = MANIFOLD_PROPERTIES[j];
      if (r.property !== property || r.material !== element || r.kim_model !== id ||
        r.potential !== label || r.unit !== "GPa" || r.pair_style !== triple[0].pair_style ||
        r.nist_id !== (model.nist_id || id) || r.predicted !== model[property.toLowerCase()])
        throw new Error("Measurement mismatch at line " + (3 * i + j + 2));
      return {
        record_id: "distill-kim:" + hash(JSON.stringify([element, id, property])),
        element, potential_id: id, potential_label: id, pair_style: r.pair_style,
        property, reference: Number(r.reference), predicted: Number(r.predicted), unit: r.unit,
        provenance: JSON.stringify({
          type: "OpenKIM", source, sha256, line: 3 * i + j + 2,
          measurements, measurement_sha256: measurementHash, measurement_line: i + 2,
          kim_model: id, short_label: label, crystal, nist_id: model.nist_id || null,
        }),
      };
    });
  });
}

const aliases = r => {
  let provenance;
  try { provenance = JSON.parse(r.provenance); } catch { /* plain legacy source */ }
  return [r.potential_id, r.potential_label, provenance?.kim_model, provenance?.short_label, provenance?.nist_id]
    .filter(Boolean).map(v => String(v).trim().toLowerCase());
};

function completeRows(rows) {
  const clean = rows.filter(r => !isContaminatedRecord(r));
  return buildObservedManifoldMatrix(clean).selection?.complete_row_count ?? 0;
}

export function plan(existing, candidates = benchmark()) {
  const insert = [];
  const summary = [];
  for (const element of elements) {
    const prior = existing.filter(r => r.element === element);
    const known = new Set(prior.flatMap(aliases));
    const groups = candidates.filter(t => t[0].element === element);
    let rejected = 0, overlap = 0, repeated = 0;
    const added = [];
    for (const triple of groups) {
      if (triple.some(isContaminatedRecord)) { rejected++; continue; }
      if (aliases(triple[0]).some(key => known.has(key))) { overlap++; continue; }
      // Conservative across aliases. Do not add a repeated GPa tensor, even
      // under a second full model ID. Never splice partial runs together.
      const matches = new Map();
      for (const r of [...prior, ...added]) {
        if (r.unit?.toLowerCase() !== "gpa" ||
            !triple.some(c => c.property === r.property && c.predicted === r.predicted)) continue;
        const key = r.potential_id || r.potential_label;
        if (!matches.has(key)) matches.set(key, new Set());
        matches.get(key).add(r.property);
      }
      if ([...matches.values()].some(set => set.size === 3)) { repeated++; continue; }
      added.push(...triple);
      insert.push(triple);
    }
    summary.push({ element, before: completeRows(prior), after: completeRows([...prior, ...added]),
      input: groups.length, rejected, overlap, repeated, add: added.length / 3 });
  }
  return { insert, summary };
}

// Each statement appends a complete tensor or fails. A concurrent identity
// collision must not replace an existing observation or complete a partial one.
export function insertSql(triples) {
  return triples.map(triple => {
    const { element, potential_id } = triple[0];
    const fields = Object.keys(triple[0]);
    return "INSERT INTO records (" + fields.join(",") + ",agent_id,timestamp) SELECT " +
      fields.map(field => "json_extract(value,'$." + field + "')").join(",") +
      ",'agent_distill_openkim',strftime('%Y-%m-%dT%H:%M:%fZ','now') FROM json_each(" + quote(JSON.stringify(triple)) +
      ") WHERE NOT EXISTS (SELECT 1 FROM records WHERE element=" + quote(element) +
      " AND potential_id=" + quote(potential_id) + " AND property IN ('C11','C12','C44'));";
  }).join("\n");
}

function run(args) {
  const result = spawnSync(process.execPath, args, { encoding: "utf8", timeout: 120_000, maxBuffer: 8 << 20 });
  if (result.status !== 0 || result.error) throw new Error("D1 command failed");
  return result.stdout;
}

function readLedger() {
  const sql = "SELECT record_id, element, potential_id, potential_label, property, reference, predicted, unit, " +
    "CASE WHEN json_valid(provenance) THEN json_object('nist_id',json_extract(provenance,'$.nist_id')," +
    "'kim_model',json_extract(provenance,'$.kim_model')) END AS provenance " +
    "FROM records WHERE element IN (" + elements.map(quote).join(",") + ") AND property IN ('C11','C12','C44')";
  const response = JSON.parse(run(archiveQueryArguments(sql)));
  if (response.length !== 1 || !response[0].success || !Array.isArray(response[0].results))
    throw new Error("D1 snapshot unavailable");
  return response[0].results;
}

function main() {
  console.log("Reading live elastic identities and measurements");
  const prior = readLedger();
  const { insert, summary } = plan(prior);
  console.log(JSON.stringify({ planned: summary, new_records: insert.length * 3 }));
  if (process.argv[2] !== "--apply") return;
  if (summary.some(s => s.after < MIN_COMPLETE_ROWS || s.after < s.before)) throw new Error("Coverage preflight failed");
  if (!insert.length) return;
  console.log("Appending missing tensors");
  const dir = mkdtempSync(join(tmpdir(), "distill-"));
  try {
    const file = join(dir, "append.sql");
    writeFileSync(file, insertSql(insert), { mode: 0o600 });
    run(["node_modules/wrangler/bin/wrangler.js", "d1", "execute", "glim-ledger", "--remote", "--yes", "--file", file]);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
  console.log("Checking stored cells and idempotency");
  const after = readLedger();
  const byId = new Map(after.map(r => [r.record_id, r]));
  const verified = insert.flat().every(r => {
    const stored = byId.get(r.record_id);
    return stored && ["element", "potential_id", "property", "reference", "predicted", "unit"].every(k => stored[k] === r[k]);
  });
  if (!verified || plan(after).insert.length) throw new Error("Ledger verification failed");
  console.log(JSON.stringify({ verified_records: insert.length * 3 }));
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try { main(); } catch { console.error("Coverage operation stopped. Check the source pins, D1 access and counts."); process.exitCode = 1; }
}
