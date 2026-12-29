// Validate the exact published study before emitting any bytes. No network,
// ledger import, job or inference. A shallow checkout needs identical files.
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { alloy } from "../src/alloy.ts";

const revision = "7bb1684d64dd654eb5e7996e0189f956217203ab";
const folder = "replication/alloy-lattice/";
const sha = bytes => createHash("sha256").update(bytes).digest("hex");
const hash = value => sha(JSON.stringify(value));
const git = (...args) => spawnSync("git", ["--no-lazy-fetch", ...args], { cwd: import.meta.dirname });

function read(file) {
  const blob = git("cat-file", "blob", revision + ":" + folder + file);
  if (blob.status === 0) return blob.stdout;
  if (git("rev-parse", "--is-shallow-repository").stdout?.toString().trim() === "false")
    throw Error("Missing pinned study in full checkout");
  return readFileSync(new URL("../../../" + folder + file, import.meta.url));
}

export function verify(record = alloy.record, load = read) {
  const { activity, archiveSha256, replay, work } = record;
  if (record.revision !== revision || hash(activity) !== archiveSha256 ||
      hash({ kind: "activity", activity, archiveSha256 }) !== work) throw Error("Invalid archive identity");
  const data = new Map();
  for (const [index, { label, sha256 }] of activity.hashes.entries()) {
    const url = "https://github.com/alexwelcing/lupine-rhizo/blob/" + revision + "/" + folder + label;
    if (!/^[a-zA-Z0-9_.]+$/.test(label) || activity.sources[index].url !== url) throw Error("Unexpected study path");
    const bytes = load(label);
    if (sha(bytes) !== sha256) throw Error("Unexpected study bytes in " + label);
    data.set(label, bytes.toString("utf8"));
  }
  const steps = data.get("steps.csv").split(/\r?\n/);
  const summary = JSON.parse(data.get("summary.json"));
  const models = Object.keys(summary.calculator_versions);
  if (replay.unit !== "mÅ" || replay.result !== "refuted_on_panel" ||
      JSON.stringify(replay.models.map(row => row.model)) !== JSON.stringify(models) ||
      JSON.stringify(summary.increase_against_both_DFT) !== JSON.stringify(replay.increasing.both) ||
      replay.increasing.both.length) throw Error("Unexpected panel");
  for (const code of ["VASP", "OpenMX"]) {
    if (JSON.stringify(summary[code].both_steps_increase) !== JSON.stringify(replay.increasing[code]))
      throw Error("Inconsistent reference series");
    for (const row of replay.models) {
      const { line, addCr, addFe } = row[code];
      for (const [n, a, b, change] of [[line, "CoNi", "CrCoNi", addCr], [line+1, "CrCoNi", "CrFeCoNi", addFe]]) {
        if (steps[n-1]?.split(",").slice(0,5).join(",") !== [code,row.model,a,b,change].join(","))
          throw Error("Unexpected step at line " + n);
      }
    }
  }
  return record;
}

if (import.meta.main) {
  if (process.argv.length !== 2) throw Error("No inputs accepted");
  process.stdout.write(JSON.stringify(verify()));
}
