// Deliberately small public allowlist. Keep the rendered snapshot in the
// original turn so old reviews never resolve against newer benchmark data.
const source = "https://github.com/alexwelcing/lupine-rhizo/blob/0add92a7833e70d7b08d7fbbbdfc97d6758a1453/nist_benchmark.csv";
const sourceSha256 = "30906468be3712008e62aa3cba8b746deb7b033d9ac9882b214ec198d837bd30";
export const rows = [
  "Ni,Foiles-1986,C11,246.5,233.273125828758,GPa,1986--Foiles-S-M--Ni--LAMMPS--ipr1,10.1103/physrevb.33.7983,eam",
  "Ni,Foiles-1986,C12,147.3,154.287321147205,GPa,1986--Foiles-S-M--Ni--LAMMPS--ipr1,10.1103/physrevb.33.7983,eam",
  "Ni,Foiles-1986,C44,124.7,127.636559617416,GPa,1986--Foiles-S-M--Ni--LAMMPS--ipr1,10.1103/physrevb.33.7983,eam",
  "Ni,Mishin-1999,C11,246.5,247.862330566274,GPa,1999--Mishin-Y--Ni--LAMMPS--ipr1,10.1103/physrevb.59.3393,eam/alloy",
  "Ni,Mishin-1999,C12,147.3,147.828379620979,GPa,1999--Mishin-Y--Ni--LAMMPS--ipr1,10.1103/physrevb.59.3393,eam/alloy",
  "Ni,Mishin-1999,C44,124.7,124.838117594854,GPa,1999--Mishin-Y--Ni--LAMMPS--ipr1,10.1103/physrevb.59.3393,eam/alloy",
];

export const copperRows = [
  "Cu,Foiles-1986,C11,168.4,167.264598078078,GPa,1986--Foiles-S-M--Cu--LAMMPS--ipr1,10.1103/physrevb.33.7983,eam",
  "Cu,Foiles-1986,C12,121.4,124.153277823469,GPa,1986--Foiles-S-M--Cu--LAMMPS--ipr1,10.1103/physrevb.33.7983,eam",
  "Cu,Foiles-1986,C44,75.4,76.4468176717373,GPa,1986--Foiles-S-M--Cu--LAMMPS--ipr1,10.1103/physrevb.33.7983,eam",
  "Cu,Mishin-2001,C11,168.4,169.881109635064,GPa,2001--Mishin-Y--Cu-1--LAMMPS--ipr1,10.1103/physrevb.63.224106,eam/alloy",
  "Cu,Mishin-2001,C12,121.4,122.604214854317,GPa,2001--Mishin-Y--Cu-1--LAMMPS--ipr1,10.1103/physrevb.63.224106,eam/alloy",
  "Cu,Mishin-2001,C44,75.4,76.1899581257661,GPa,2001--Mishin-Y--Cu-1--LAMMPS--ipr1,10.1103/physrevb.63.224106,eam/alloy",
];

const properties = ["C11", "C12", "C44"];
function series(material: string, rows: string[], line: number) {
  const [, potential,,,,, implementation, doi, pairStyle] = rows[0].split(",");
  const points = rows.map((row, i) => {
    const [element, label, property, reference, predicted, unit, id, paper, style] = row.split(",");
    if (element !== material || label !== potential || id !== implementation || paper !== doi ||
        style !== pairStyle || property !== properties[i] || unit !== "GPa") throw Error("Inconsistent elastic series");
    // Retain the exact decimal strings for independent reproduction.
    return { line: line + i, property, reference, predicted, absoluteErrorGPa: Math.abs(Number(predicted) - Number(reference)) };
  });
  return { potential, implementation, doi, pairStyle, points };
}

type Series = ReturnType<typeof series>;
function mae({ points }: Series, omit: string | null) {
  const included = points.filter(p => p.property !== omit);
  return included.reduce((sum, p) => sum + p.absoluteErrorGPa, 0) / included.length;
}

function summary(group: Series) {
  const { potential, implementation, doi, points } = group;
  return [
    potential + " · " + implementation + " · DOI " + doi,
    ...points.map(p => p.property + "   " + p.reference + " → " + p.predicted + "   |Δ| " + p.absoluteErrorGPa.toFixed(3)),
    "Mean absolute error: " + mae(group, null).toFixed(3) + " GPa",
    source + "#L" + points[0].line + "-L" + points[2].line,
  ].join("\n");
}

function comparison(material: string, name: string, rows: string[], first: number, second: number) {
  const a = series(material, rows.slice(0, 3), first), b = series(material, rows.slice(3), second);
  if (a.points.some((p, i) => p.reference !== b.points[i].reference)) throw Error("Different reference values");
  const scores = [null, ...properties].map(omit => {
    const left = mae(a, omit), right = mae(b, omit);
    return { omit, maeGPa: { [a.potential]: left, [b.potential]: right },
      lowerMAE: left === right ? null : left < right ? a.potential : b.potential };
  });
  const record = {
    format: "rhizo.elastic.v1", source, sourceSha256, material, unit: "GPa",
    scope: "Historical CSV snapshot. Arithmetic on these tabulated pairs only. No live corpus coverage, transferability or new measurement is implied.",
    method: "Equal-weight mean absolute error over C11, C12 and C44. Omit the same constant from both series for each sensitivity check.",
    series: [a, b], scores,
  };
  const evidence = [
    material + " elasticity · reference → prediction (GPa). Equal weight per constant.",
    summary(a), summary(b),
    "Which potential has lower mean absolute error on these three rows per potential? Check the arithmetic. " +
    "Do not infer transferability. Propose one independent test and a result that would reverse the choice.",
  ].join("\n\n");
  return { material, name, evidence, record };
}

export const comparisons = [
  comparison("Ni", "Nickel", rows, 157, 177),
  comparison("Cu", "Copper", copperRows, 57, 77),
];
export const benchmark = comparisons[0].evidence;

// The complete pinned text identifies the selection, including for old clients.
export function matchEvidence(text: string) {
  return comparisons.find(item => item.evidence === text);
}

// Only match the fields in the frozen, read-only Glim projection. A match
// identifies a tabulated pair, not the origin of the ledger's own numbers.
export function matchRow(row: { element: string; potential: string; property: string; unit: string;
    reference: number; predicted: number }) {
  const item = comparisons.find(c => c.material === row.element);
  if (!item || item.record.unit !== row.unit) return;
  const group = item.record.series.find(s => s.implementation === row.potential);
  const point = group?.points.find(p => p.property === row.property &&
    Number(p.reference) === row.reference && Number(p.predicted) === row.predicted);
  if (point) return { item, line: point.line };
}
