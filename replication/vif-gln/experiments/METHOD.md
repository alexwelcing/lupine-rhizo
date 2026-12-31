# How to add or challenge an experiment

[Questions and decisions](README.md) · [Machine-readable ledger](ledger.json) · [Verifier](verify.py) · [Adversarial tests](test_decisions.py)

## Before evaluating new outcomes

1. State the decision in physical units. Specify the inputs the algorithm can actually know at decision time, the comparator, the allowed fallback and the cost of a wrong decision. Choose one primary contrast. Name earlier results already known to the investigators.
2. Choose the sampling unit. A run is a timing repeat. An atom, force entry or trajectory image does not provide an independent material replicate. Group related calculations before dividing train, validation and test data. Record overlaps and all exclusions.
3. Specify which rules must all pass, including strict versus inclusive inequalities. Keep a diagnostic separate if no physical decision can follow. Define what an interrupted calculation or missing case will mean.
4. Save the text in `PROTOCOL.md`. From the new directory run `sha256sum PROTOCOL.md > PROTOCOL.sha256`. Record the path and digest in the ledger and preserve the design before inspecting outcomes. A local digest shows whether bytes changed relative to a recorded value. It cannot prove who saw an outcome or when. For an independent challenge have an external reviewer retain the design, data split and predictions before release of the answers.
5. For prediction studies build an input-only ledger and seal the actual predictions before opening test outcomes. The [lithium example](lithium/REPLAY.md) shows exactly what the source index exposed.

## During measurement

* Keep model file hashes, units, code revision, reference provenance, step sizes, coordinate conventions, thread settings and randomization seeds. Use a fresh output location. Preserve failed controls and a reason for any restart. The [copper restart](pipeline/RESTART.md) is an example.
* Price the work a proposed implementation would perform. Include precondition checks, recovery and fallback when they affect the stated timing scope. Pair competing methods on the same input and report all rounds. Preserve the original comparator when introducing a stronger one.
* Compare the actual object needed for the decision. A small force residual can grow in a determinant, log product or ordering. Keep raw differences before projection, state the storage precision and quantify its effect. A corrected implementation receives a separate result.
* Build at least one counterexample that would fool a weaker check. For example, a distant harmonic spring passes the mixed-difference test yet produces a missing output. Make sure the verifier detects it.

## Replay contract

Each experiment supplies a local `verify.py` with a single JSON object on stdout. Exit unsuccessfully on corrupt data, invalid coverage or a discrepancy in the recorded arithmetic. Send progress to stderr. A legitimate loss must be replayable. The parent runs the local verifiers in separate Python processes with one numerical thread, validates pinned designs and recomputes the decisions from measurements. The package-level verifier also checks the file manifest.

| Field | Interpretation |
|---|---|
| `passed` | The requested integrity and replay checks completed successfully. |
| `locks` | Digests of the applicable plans, seals and specified controls. |
| `evidence` | Source-specific metrics and numerical controls, including secondary analyses. |
| `decisions.*.primary_met` | True, false or null. Null means the study was diagnostic. No overall scientific pass is computed. |

To add a study, extend `ledger.json`, `SECTIONS` and `evaluate` in [verify.py](verify.py). Describe the independent computation and the parts that still rely on archived data. Add a passing boundary case and a case that reverses the decision to [test_decisions.py](test_decisions.py). Add required paths to the [outer verifier](../verify.py) and rebuild the release manifest. Run the tests from this directory with `python -B -m unittest discover -v`. Use `python -B verify.py --deep` for the extended numerical replay.

## Which evidence should another lab try to overturn?

* **Force scheduling.** Try a material with a documented interaction radius but less symmetry. Compare an independently optimized graph baseline with both overlapping decoders. Count the actual evaluator calls. Reject any plan that silently drops a long-range contribution.
* **Numerical products.** The [GaN test](gan/) compares sparse solves with dense calculations and [stationary spectra](gan/equilibrium/). Challenge the [roundoff screen](gan/NUMERICS.md) with a near-zero mode invisible to the chosen loads. Check a first-order saddle independently and include a wrong-index control. Price every fallback. A full binary64 calculation can also fail.
* **Physical rates.** Require model, cell, strain, and displacement stability. Check the endpoints reached by downhill relaxation. Compare to an independent physical reference before connecting a computed prefactor to a rate.
* **Ionic response.** Verify both terms independently in a different code. A fixed-charge phase update leaves response of the charges themselves unresolved. Treat that as additional work whenever charges vary.
* **Lithium selection.** Use an independent chemistry cohort and a decision that can be taken from unrelaxed inputs. The post hoc three-image calculation used converged images. It cannot establish savings before relaxation.

For review, return the dataset identifier, input digests, numerical environment, command, receipt, decision and the smallest specific change that reverses it. Keep private machine details out of shared evidence.
