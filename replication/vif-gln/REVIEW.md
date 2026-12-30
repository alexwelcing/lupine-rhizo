# Independent review assignments

Read [the overview](README.md), then assign each track to a different reviewer. A fourth reviewer can compare their assumptions. Keep the evidence checkout intact, record the Git revision and put any new results in a separate directory. The output of `python -B verify.py` is one JSON object. Progress is on stderr. Only use a receipt if the process exited successfully. Record a failed run verbatim after removing private machine details.

## A · Can the predicted regions be falsified?

1. Run the archive replay and inspect [the per-structure rows](periodic/archive/counts.csv). Reconstruct one CuPt edge with a change from two modes to one. Repeat the first AgNi random endpoint at (2,2,6)/8, (3,2,6)/8 and (4,2,6)/8. The predicted sequence is 0 → 2 → 0 below −0.0025 THz².
2. Use only the 16³ AgNi force blocks to derive a path. Write down the candidate fractions, uncertainty allowance, stop depth and unresolved regions before reading the [direct results](periodic/results/target.json). The choices in this package are retrospective. For a blind replication, freeze the algorithm and withhold a different structure and all of its target calculations.
3. Check a phase-origin shift, q ↔ −q and the independent 68 × 4 × 4 calculation. Verify the count under threshold perturbations using [rational reduction](periodic/rational.py). If a basis change affects the answer, inspect the displaced image before symmetrizing.
4. Run [fresh forces](periodic/README.md#optional-fresh-forces-and-energies) if available. Evaluate both displacement signs and a positive control. For any proposed new phase, relax at matched cost from guided and unguided starts, deduplicate structures and use a second physical model. Report unresolved, failed and null outcomes.

**Reject automated pruning** if a new direct point contradicts an accepted region. Distinguish an inadequate Fourier representation, a failed uncertainty budget and an incorrect count. A narrow region can contain two weak imaginary modes even though only one passes the cutoff.

## B · Does a framework really have a reusable interior?

1. Run [the framework example](framework/). Verify graph construction, contact shifts, the 636-coordinate real-space check and the image relabeling. At the first threshold the deliberately incorrect interior produces 20 instead of 22 at the quarter vector.
2. Try a different interface and an interior pole. Winding must trigger a full calculation. Uncertain levels must remain unresolved. Reproduce both timings with `python -B verify.py --benchmark 6` from the framework directory with the numerical threads pinned as described there.
3. Replace springs with a validated force-constant calculation for an unseen framework. Retain all coupling blocks including long-range terms. Reconstruct the gauge on those couplings. Compare counts against full solves at the exact same q, units and thresholds. Report at least one difficult near-degenerate case.

**Reject reuse for that case** if a closed interior path winds, the factorization is ill-conditioned or counts differ. The default implementation falls back for unsafe cases. Count the cost of every fallback, setup, assembly and mode extraction. A faster count does not automatically make force generation faster.

## C · Where does the Müller ordering change?

1. Independently derive the functional minimum and admissibility of the square-root witness in [the analytical note](energy/transition.md). Check the trace domain before imposing any extra row or spin constraints.
2. Enumerate the 56 determinants in a different orbital order and retain fermion signs. Verify the reduction to a three-class cube. Review the derivative, determinant signs, units and trial-state inequality. Test the [example decisions](energy/examples.json) at two precisions and with an interval spanning the proposed transition.
3. Review what [Endpoints.lean](energy/Endpoints.lean) checks. A useful joint proof would relate the occupation basis to the upstream operator and establish the density witness and spectral reduction with their domain assumptions. Keep the continuum preprint and numerical matrix estimates separate.

**Withhold an ordering** for overlapping enclosures. Any unsupported Hamiltonian or failed positive-definiteness test should block the shortcut. This research pilot cannot justify a bound on a DFT calculation or classical energy.

## Suggested return record

For each challenge send the team a short report containing the revision, command, dependency versions, input digest, model and units, prediction fixed before measurement, independent measurement, cost, uncertainty and decision. Include the smallest counterexample and explain what it invalidates. Retain the complete denominator including abstentions. A successful replay establishes reproducibility on the same evidence. A transfer claim requires new evidence.
