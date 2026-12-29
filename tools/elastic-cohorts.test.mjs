import assert from "node:assert/strict";
import test from "node:test";
import { anchors, audit, classical, replay, sensitivity, verified } from "./elastic-cohorts.mjs";

const result = await audit();
const panel = anchors().filter(r => ["Ag", "Nb", "Pd"].includes(r.element) && r.potential_id !== "orb-v3");

test("the public anchors reproduce the signed cosines, without resolving a ledger claim", () => {
  assert.equal(result.archive.cells, 18);
  const { Ag_cosine, Nb_cosine, Pd_cosine } = result.archive.metrics;
  assert.deepEqual([Ag_cosine, Nb_cosine, Pd_cosine].map(x => x.toFixed(6)), ["0.998584", "-0.397801", "0.782522"]);
  assert.equal(result.ledgerEligibility, "insufficient_data");
  assert.equal(result.desktopMatchesAt12Places, 135);
  assert.deepEqual(result.desktopStrainLabels, ["0.003000"]);
  assert.equal(result.chgnet.differentCells, 45);
  assert.equal(result.chgnet.agC11AnchorGPa, 88.67870329115233);
  assert.equal(result.chgnet.agC11OtherRaw, 219.25427877557811);
  assert.equal(result.fitFlags.length, 9);
  assert.throws(() => verified("chgnet", Buffer.from("{}")), /source mismatch/);
});

test("a repeated or reordered receipt adds no evidence and every unresolved conflict abstains", () => {
  assert.deepEqual(replay([panel[0], ...panel].reverse()), result.archive);
  assert.deepEqual(replay(panel.slice(1)).reasons, ["missing_cell"]);
  for (const diff of [{ method: null }, { package: null }, { source: null }, { potential_label: "alias" },
    { structure: "bcc" }, { potential_id: "chgnet_matpes_pbe" }, { unit: "Pa" }, { predicted: NaN },
    { fitFlag: true }, { record_id: "alias" }, { predicted: 219.25 }, { reference: 200 }]) {
    assert.equal(replay([{ ...panel[0], ...diff }, ...panel]).status, "insufficient_data");
  }
  const mixed = [...panel, { ...panel[0], source: "other", reference: 200, predicted: 200 }];
  assert.deepEqual(replay(mixed).reasons, ["measurement_mismatch", "reference_mismatch", "source_mismatch"]);
  assert.deepEqual(replay(mixed), replay(mixed.reverse()));
});

test("reference differences are enumerated per axis and never applied to the other cohort", () => {
  const axes = Object.keys(result.referenceDifferences);
  assert.equal(axes.length, 29);
  assert.deepEqual([...new Set(axes.map(s => s.split("/")[0]))].sort(),
    ["Al", "Au", "Cu", "Mo", "Nb", "Ni", "Pd", "Ta", "V", "W"]);
  assert.deepEqual(result.referenceDifferences["Mo/C11"], { classical: 440, anchors: 463.7 });
});

test("drop a full KIM identity, preserve the 12-row floor and disclose both directions", () => {
  const { Pb, Mo, V, Au } = result.omissions;
  assert.deepEqual([Pb, Mo, V, Au].map(s =>
    [s.baseline.n, s.baseline.ribbon, s.omissions.length, s.unavailable, s.flips]), [
    [12, true, 12, 12, 0], [25, true, 25, 0, 0], [17, true, 17, 0, 0], [26, false, 26, 0, 2],
  ]);
  assert.equal(Pb.status, "insufficient_data");
  assert(Pb.omissions.every(o => o.n === 11 && o.error === "insufficient_complete_observations"));
  assert.deepEqual(Au.omissions.filter(o => o.ribbon).map(o => o.omitted), [
    "Morse_EIP_GuthikondaElliott_2011_AuCd__MO_703849496106_002",
    "Sim_LAMMPS_ADP_StarikovLopanitsynaSmirnova_2018_SiAu__SM_985135773293_000",
  ]);
  const rows = classical().filter(r => r.element === "Au");
  assert.deepEqual(sensitivity([...rows, ...rows].reverse()), Au);
  assert.deepEqual(Object.values(result.registeredStyles).map(s => [s.baseline.n, s.status]), [
    [7, "insufficient_data"], [11, "insufficient_data"], [13, "unchanged"], [12, "insufficient_data"],
  ]);
});
