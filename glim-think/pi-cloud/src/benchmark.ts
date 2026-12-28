// Deliberately small public allowlist. Keep the rendered snapshot in the
// original turn so old reviews never resolve against newer benchmark data.
const source = "https://github.com/alexwelcing/lupine-rhizo/blob/0add92a7833e70d7b08d7fbbbdfc97d6758a1453/nist_benchmark.csv";
export const rows = [
  "Ni,Foiles-1986,C11,246.5,233.273125828758,GPa,1986--Foiles-S-M--Ni--LAMMPS--ipr1,10.1103/physrevb.33.7983,eam",
  "Ni,Foiles-1986,C12,147.3,154.287321147205,GPa,1986--Foiles-S-M--Ni--LAMMPS--ipr1,10.1103/physrevb.33.7983,eam",
  "Ni,Foiles-1986,C44,124.7,127.636559617416,GPa,1986--Foiles-S-M--Ni--LAMMPS--ipr1,10.1103/physrevb.33.7983,eam",
  "Ni,Mishin-1999,C11,246.5,247.862330566274,GPa,1999--Mishin-Y--Ni--LAMMPS--ipr1,10.1103/physrevb.59.3393,eam/alloy",
  "Ni,Mishin-1999,C12,147.3,147.828379620979,GPa,1999--Mishin-Y--Ni--LAMMPS--ipr1,10.1103/physrevb.59.3393,eam/alloy",
  "Ni,Mishin-1999,C44,124.7,124.838117594854,GPa,1999--Mishin-Y--Ni--LAMMPS--ipr1,10.1103/physrevb.59.3393,eam/alloy",
];

function summary(start: number, line: number) {
  const group = rows.slice(start, start + 3).map(row => row.split(","));
  const [, potential,,,,, implementation, doi] = group[0];
  const errors = group.map(([, , , ref, predicted]) => Math.abs(Number(predicted) - Number(ref)));
  return [
    potential + " · " + implementation + " · DOI " + doi,
    ...group.map(([, , property, ref, predicted], i) =>
      property + "   " + ref + " → " + predicted + "   |Δ| " + errors[i].toFixed(3)),
    "Mean absolute error: " + (errors.reduce((a, b) => a + b) / group.length).toFixed(3) + " GPa",
    source + "#L" + line + "-L" + (line + 2),
  ].join("\n");
}

export const benchmark = [
  "Ni elasticity · reference → prediction (GPa). Equal weight per constant.",
  summary(0, 157), summary(3, 177),
  "Which potential has lower mean absolute error on these three rows per potential? Check the arithmetic. " +
  "Do not infer transferability. Propose one independent test and a result that would reverse the choice.",
].join("\n\n");
