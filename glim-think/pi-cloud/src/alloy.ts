// One reviewed historical record. No external read, job payload, human
// observation or model output contributes to the packet or the Roam prompt.
const revision = "7bb1684d64dd654eb5e7996e0189f956217203ab";
const root = "https://github.com/alexwelcing/lupine-rhizo/blob/" + revision + "/replication/alloy-lattice/";
const sources = [
  ["Paired changes and sensitivity bounds", "steps.csv", "8b793d4a63ccecfb0dfc481cd3bf7a0af0de71dae29c2524e456748bbb13ae8a"],
  ["Absolute lattice gaps", "points.csv", "323f35686f700af4e064d1457dfa0944cb31366edda3f82e9ac5b894c7ebea0c"],
  ["Frozen method and attribution", "PROTOCOL.md", "de9291ad28c700d8f260c68ae835ddc8b6fb27cad032d1391a3be248770f8fca"],
  ["Offline replay", "replay.py", "875c656753dc4be150841362cf3eef33203fbc6f4a4a96776c18a0949b14e4ea"],
  ["Reference-specific results", "summary.json", "6b9aef5668513330b17b01e5535f711dd40a308b75caa85a823ea31e015617ff"],
  ["Twelve input hashes", "inputs.sha256", "f02622623adf3c9a205d15dab158ca5f80932d65a5c534732dd0bd8759b36b1e"],
];

// Preserve the exact decimals for both adjacent steps, including changes
// whose sensitivity ranges include zero. Do not substitute endpoint changes.
function pair(line: number, addCr: string, addFe: string) {
  return { line, addCr, addFe };
}
const models = [
  { model: "chgnet", VASP: pair(2, "-4.612181255", "9.831090929"), OpenMX: pair(22, "10.387818745", "9.831090929") },
  { model: "mace-mp-small", VASP: pair(6, "0.995949175", "-1.167069131"), OpenMX: pair(26, "6.489246024", "1.167069131") },
  { model: "mace-mp-medium", VASP: pair(10, "-1.752113660", "-0.470603283"), OpenMX: pair(30, "7.842810678", "0.470603283") },
  { model: "mace-mpa-0-medium", VASP: pair(14, "1.527485689", "7.114743679"), OpenMX: pair(34, "13.472514311", "-7.114743679") },
];
const increasing = (key: "VASP" | "OpenMX") => models.filter(row =>
  Number(row[key].addCr) > 0 && Number(row[key].addFe) > 0).map(row => row.model);
const VASP = increasing("VASP"), OpenMX = increasing("OpenMX");
const both = VASP.filter(model => OpenMX.includes(model));
const material = "FCC-ALLOY-01";
const method = "CoNi → CrCoNi → CrFeCoNi. Each step is the change in absolute lattice-parameter gap in mÅ. Positive means farther from that reference.";
const result = VASP.length + " of 4 models have two positive steps against VASP, " + OpenMX.length +
  " of 4 against OpenMX and " + both.length + " of 4 against both.";
const scope = "The reference, cells and composition matter. This series cannot isolate species count or establish force accuracy, stability or simulation cost.";
const activity = {
  schema: "lupine.public_research_activity.v1",
  id: "fcc-alloy-01-lattice-v1", activityId: "fcc-alloy-01",
  evidenceKind: "archived_analysis", state: "completed", verification: "arithmetic_checked",
  title: "FCC-ALLOY-01 · Does the lattice trend survive a change of DFT reference?",
  summary: "Retrospective replay of four model labels against two published DFT series. " + method,
  observedAt: "2026-12-29T15:11:39.000Z", reviewedAt: "2026-12-29T15:13:24.000Z",
  datasets: [],
  findings: [result, "For MACE-MPA-0 medium the second change is +7.115 mÅ against VASP and −7.115 mÅ against OpenMX."],
  limitations: [scope, "These are tabulated means. Only CHGNet against OpenMX retains two positive changes under the reference sensitivity check. XRD is a separate comparison."],
  nextStep: "Reproduce both adjacent steps per model from the point gaps. Check the sensitivity bounds separately.",
  sources: sources.map(([label, path]) => ({ label, url: root + path })),
  hashes: sources.map(([, label, sha256]) => ({ label, sha256 })),
  repositoryLinks: [{ label: "Study and limitations", url: root + "README.md" }],
  releaseLinks: [], supersedes: null, correctionReason: null,
};

// A reproducibility question about known outputs. Keep the result distinct
// from the proposed independent check and from any private reviewer finding.
const plan = {
  kind: "activity" as const,
  hypothesis: "At least one model shows two increases in absolute lattice gap against both DFT series.",
  falsifier: "For every model, at least one adjacent change is zero or negative in at least one series.",
  cites: [0, 1, 2],
};
const record = {
  format: "rhizo.alloy-lattice.v1", study: material, revision, activity, plan,
  // These identify public bytes. Neither value proves that a team has
  // imported, proposed, verified or acted on this activity.
  archiveSha256: "06222235ba26281840a5f4dac24401205c49f0a9304bb733f3389793833c8578",
  work: "aa8ea356d5152103e02fc3ef58616def8bb6cead68df1ed92f05bf479c4556b8",
  replay: { unit: "mÅ", models, increasing: { VASP, OpenMX, both }, result: both.length ? "supported_on_panel" : "refuted_on_panel" },
};
const signed = (x: string) => (Number(x) > 0 ? "+" : "") + Number(x).toFixed(3);
const steps = (p: ReturnType<typeof pair>) => [signed(p.addCr), signed(p.addFe)].join(", ");
const evidence = [
  activity.title, "Retrospective replay. " + method, result,
  ...models.map(row => row.model + " · VASP " + steps(row.VASP) + " · OpenMX " + steps(row.OpenMX)),
  ...activity.limitations, ...activity.sources.slice(0, 4).map(s => s.url),
  "Audit question · " + plan.hypothesis, "Falsifier · " + plan.falsifier,
  "Check the signs against the two reference series separately. Distinguish point changes from sensitivity bounds.",
].join("\n");
export const alloy = { material, name: "FCC lattice replay", evidence, record };
