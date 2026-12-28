// Offline only. Emit the same bytes as the authenticated download and
// private brief, after checking the actual source of each cited point.
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { comparisons } from "../src/benchmark.ts";

const revision = "0add92a7833e70d7b08d7fbbbdfc97d6758a1453";
const digest = "30906468be3712008e62aa3cba8b746deb7b033d9ac9882b214ec198d837bd30";
const git = (...args) => spawnSync("git", ["--no-lazy-fetch", ...args], { cwd: import.meta.dirname });

export function pinnedRows() {
  const blob = git("cat-file", "blob", revision + ":nist_benchmark.csv");
  // Only shallow checkouts and standalone archives may lack the source commit.
  if (blob.status !== 0 && git("rev-parse", "--is-shallow-repository").stdout?.toString().trim() === "false")
    throw Error("Missing benchmark revision in full checkout");
  const bytes = blob.status === 0 ? blob.stdout : readFileSync(new URL("../../../nist_benchmark.csv", import.meta.url));
  if (createHash("sha256").update(bytes).digest("hex") !== digest) throw Error("Benchmark CSV digest mismatch");
  return bytes.toString("utf8").split(/\r?\n/);
}

if (import.meta.main) {
  const selected = comparisons.find(item => item.material === process.argv[2]);
  if (!selected || process.argv.length !== 3) throw Error("Choose Ni or Cu");
  const { record } = selected;
  const rows = pinnedRows();
  if (!record.source.endsWith("/" + revision + "/nist_benchmark.csv") || record.sourceSha256 !== digest)
    throw Error("Benchmark citation mismatch");
  for (const { potential, implementation, doi, pairStyle, points } of record.series) {
    for (const { line, property, reference, predicted } of points) {
      if (rows[line - 1] !== [record.material, potential, property, reference, predicted,
          record.unit, implementation, doi, pairStyle].join(",")) throw Error("Mismatch at line " + line);
    }
  }
  process.stdout.write(JSON.stringify(record));
}
