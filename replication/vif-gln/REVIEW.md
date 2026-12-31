# Questions for independent review

**Start with the [copper methods paper](experiments/pipeline/return/Copper.pdf).** Check the [schedule lower bound](experiments/pipeline/return/certificate/) independently of the timings. The [replay](experiments/pipeline/return/REPLAY.md) gives a second route from all direct columns through complete spectra. Only the 772-call Cu7 schedule has a measured speedup. The 716-call schedule has independent numerical validation.

**For a more difficult precision test, see the [GaN challenge](experiments/gan/).** Run `python -B experiments/verify.py --only gan --deep`. Try to invalidate the [omission bounds](experiments/gan/BOUND.md) separately from the [roundoff screen](experiments/gan/NUMERICS.md). A zero load residual can hide trouble in a determinant. Check how much the mirror changes the [response to an odd load](experiments/gan/equilibrium/) and compare the [matched timing arms](experiments/gan/ablation/).

**Then check the [joint copper calculation](experiments/pipeline/).** Run `python -B verify.py --only experiments`. In `experiments.decisions.pipeline` confirm the cost requirement passed and the overall test failed. Compare the unrounded product and the old storage grid in [the precision record](experiments/pipeline/data/storage.json). Try to invalidate the gap assumption before using the proposed bound. The [experiment guide](experiments/METHOD.md) gives the remaining questions, follow-up tests and replay conventions.

**Published comparisons.** Run `python -B verify.py --only benchmarks`. For [the copper force calculation](benchmarks/vacancy/), inspect `benchmarks.vacancy.witness` and try to invalidate the separation condition. Check the projection and packing bounds before comparing wall time. For [the lithium study](benchmarks/titanate/), follow one shared boundary from the individual calculations into the whole path and distinguish the initial energy from the peak. [Rebuild instructions](benchmarks/reproduce.md) separate the offline evidence, fresh force evaluations and full simulation.

**First question for Gökmen.** In [the LiF comparison](materials/molecular/), can we control the variation of the error between two geometries? Check the spin trace and spatial pair normalization against the molecular partner argument. Compare the saved lower and upper witnesses with [the independent tangent calculation](materials/independent/independent.md). A candidate bound on the change must accommodate 1.1695 eV or more in the primary finite-basis example.

**For materials researchers.** Run `python -B verify.py --only materials` and inspect `materials.extensions.gaps_ev`. Distinguish missing samples from changing coordinates. What additional calculation would let us choose between 16 and 26 under a physically justified migration target? [Sampling and geometry](materials/sampling.md) and [source history](materials/reproduce.md) give the inputs and limits.

**For the finite model.** In the [equality conditions](energy/identity.md), the coefficient of the symmetric same-column amplitude is 1 − w. Does this account for the whole change in the minimizing family at u = 1, including the admissibility constraints? Check [the spin and row mixtures](energy/identity.md#a-test-with-identical-occupations) before reading the implementation. The exact check is `python -B energy/identity.py`.

**For the Lean review.** Follow [the pinned replay](energy/vif/). Check `Physical`, `minimum` and `minimizer_iff` against [the upstream matrix energy](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/lean/VifGeneral/Partner.lean#L20-L30). Verify that the fixed trial is independent of u. The full comparison uses increasing orbital triples with adjacent hopping partners. Check this convention against your exterior-product convention and the signed integer implementation.

**For numerical reviewers.** Choose the materials study or one of the three mathematical tracks. Each can run alone from this folder after [setup](README.md#run-the-evidence). If you need a blind test, reserve an unseen structure or parameter family and freeze the rule before opening the relevant outcomes here.

| Track | Reproduce from this folder | Inspect in the JSON | First question to answer |
|---|---|---|---|
| Z1 · Lithium | `python -B verify.py --only materials` | `materials.shortlist`, `materials.molecular.pairs` | Which decision changes when the missing images return? |
| A · Sampling | `python -B verify.py --only periodic` | `periodic.symmetry.model_witnesses` | Could we safely discard the reflected point? |
| B · Reuse | `python -B verify.py --only framework` | `framework.stress.methods` | How many full solves remain after fallbacks? |
| C · Bounds | `python -B verify.py --only energy` | `energy.full_inertia.counts` | Could the determinant stay positive while the bound fails? |

For a machine-readable starting point, `python -B tour.py --json` returns the manifest digest, source paths, isolated replay commands and next tests. Each reviewer should return **one decision, the observation that supports it and the smallest change that reverses it**. A replay, an independent implementation and a test on unseen data answer different questions.

Keep the evidence checkout intact, record the Git revision and put any new results in a separate directory. The output of `python -B verify.py` is one JSON object. Progress is on stderr. Only use a receipt if the process exited successfully. Record a failed run verbatim after removing private machine details.

## A · Can the predicted regions be falsified?

**First challenge.** Read [the reflection test](periodic/symmetry.md). Check the stored cell metric independently. Distinguish the directly simulated points from the two interpolated pairs. Repeat after tightening the structural relaxation or imposing the proposed symmetry. Report which of those interventions changes the conclusion.

1. Run the archive replay (`python -B verify.py --only archive`) and inspect [the per-structure rows](periodic/archive/counts.csv). Reconstruct one CuPt edge with a change from two modes to one. Repeat the first AgNi random endpoint at (2,2,6)/8, (3,2,6)/8 and (4,2,6)/8. The predicted sequence is 0 → 2 → 0 below −0.0025 THz².
2. Use only the 16³ AgNi force blocks to derive a path. Write down the candidate fractions, uncertainty allowance, stop depth and unresolved regions before reading the [direct results](periodic/results/target.json). The choices in this package are retrospective. For a blind replication, freeze the algorithm and withhold a different structure and all of its target calculations.
3. Check a phase-origin shift, q ↔ −q and the independent 68 × 4 × 4 calculation. Verify the count under threshold perturbations using [rational reduction](periodic/rational.py). If a basis change affects the answer, inspect the displaced image before symmetrizing.
4. Run [fresh forces](periodic/README.md#optional-fresh-forces-and-energies) if available. Evaluate both displacement signs and a positive control. For any proposed new phase, relax at matched cost from guided and unguided starts, deduplicate structures and use a second physical model. Report unresolved, failed and null outcomes.

**Reject automated pruning** if a new direct point contradicts an accepted region. Distinguish an inadequate Fourier representation, a failed uncertainty budget and an incorrect count. A narrow region can contain two weak imaginary modes even though only one passes the cutoff.

## B · Does a framework really have a reusable interior?

**First challenge.** Repeat [the weak-contact test](framework/stress.md). Find a closed path that ends one cell away. Change the interface and report the number of wavevectors that still need a full solve, even if most threshold counts use the reduced matrix.

1. Run [the framework example](framework/). Verify graph construction, contact shifts, the 636-coordinate real-space check and the image relabeling. At the first threshold the deliberately incorrect interior produces 20 instead of 22 at the quarter vector.
2. Try a different interface and an interior pole. Winding must trigger a full calculation. Uncertain levels must remain unresolved. Reproduce both timings with `python -B verify.py --benchmark 6` from the framework directory with the numerical threads pinned as described there.
3. Replace springs with a validated force-constant calculation for an unseen framework. Retain all coupling blocks including long-range terms. Reconstruct the gauge on those couplings. Compare counts against full solves at the exact same q, units and thresholds. Report at least one difficult near-degenerate case.

**Reject reuse for that case** if a closed interior path winds, the factorization is ill-conditioned or counts differ. The default implementation falls back for unsafe cases. Count the cost of every fallback, setup, assembly and mode extraction. A faster count does not automatically make force generation faster.

## C · Where does the Müller ordering change?

**First challenge.** Use [the independent integer calculation](energy/crosscheck.md) to challenge the energy ordering without using the reduced matrix. Account for fermionic signs when changing orbital order. Identify which assumption both calculations share and whether the affine argument requires a positive starting matrix.

1. Independently derive the functional minimum and admissibility of the square-root witness in [the analytical note](energy/transition.md). Check the trace domain before imposing any extra row or spin constraints.
2. Enumerate the 56 determinants in a different orbital order and retain fermion signs. Verify the reduction to a three-class cube. Review the derivative, determinant signs, units and trial-state inequality. Test the [example decisions](energy/examples.json) at two precisions and with an interval spanning the proposed transition.
3. Review what [Endpoints.lean](energy/Endpoints.lean) checks. Compare with [the matrix and occupation proofs](energy/vif/). An independent formal derivation of the signed basis permutation and the exact fourfold crossing would further test the model. Keep the continuum preprint and numerical matrix estimates separate.

**Withhold an ordering** for overlapping enclosures. Any unsupported Hamiltonian or failed positive-definiteness test should block the shortcut. This research pilot cannot justify a bound on a DFT calculation or classical energy.

## Return one record per challenge

Copy this example structure outside the checkout. Replace the empty fields and report units with every measured quantity. Set `method` to `replay`, `independent` or `unseen`. Use `decision` equal to `supported`, `contradicted` or `unresolved` for the specific claim tested. A failed process is an unresolved test unless there is a separate verified counterexample.

```json
{
  "track": "",
  "revision": "",
  "manifest_sha256": "",
  "method": "",
  "claim_and_domain": "",
  "command_and_versions": "",
  "inputs_and_digests": [],
  "prediction_before_measurement": "",
  "observation_and_units": "",
  "tolerance_and_uncertainty": "",
  "cases": {"total": null, "resolved": null, "unresolved": null, "failed": null},
  "cost_including_fallbacks": "",
  "decision": "",
  "smallest_counterexample_or_limitation": "",
  "next_discriminating_test": ""
}
```

Count each case once. The three outcome counts must sum to the total. For paired tests specify whether the case is a structure, a wavevector or a threshold at a wavevector. Preserve symmetry groups and shared ancestry when estimating the number of independent examples. Record all abstentions. Redact private machine details before sharing logs.

**Coordinator check.** Before accepting a result, ask which inputs or assumptions both methods share. A second cell with the same force field still tests the same physics. Two matrix constructions can still assume the same density formula. Evidence for transfer requires a change in the shared assumption or an independent validation of it.
