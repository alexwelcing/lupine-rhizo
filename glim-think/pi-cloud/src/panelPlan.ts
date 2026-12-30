// Do not interpolate CLI output, credentials or a live ledger row into the question.
export const panelPlan = {
  kind: "activity" as const,
  hypothesis: "Can source receipts reconcile the conflicting Ag C11 CHGNet observations across the 18 Ag, Nb and Pd components for MACE-MP-0 and CHGNet?",
  falsifier: "Keep the attempt unresolved if identities, units, references, checkpoints, cells or strain protocols differ or lack receipts. A public archive match cannot identify ledger rows or resolve the hypothesis.",
  cites: [0, 1],
};
