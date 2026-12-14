# Replaying shear measurements against the current decision rule

Run `just shear-replay` from the repository root with the [Python dependencies](../python/README.md), pytest and the [pinned Lean toolchain](../lean-spec/lean-toolchain). The full `just verify-heavy` gate collects these tests with the rest of the Python suite. Both commands require Lean. The focused run is offline once the toolchain is installed.

## What the old experiment tells us

The May 2026 fcc Ni sweep recorded these values. The [original scripts](../archive/2026-07-01/python/scripts/neural_symbolic/) and [input fixture](../archive/2026-07-01/python/tests/neural_symbolic/) are retained for historical inspection. The current replay does not import them, train models or rerun the sweep.

| Model | Elastic C₄₄ (GPa) | Relative to 124.7 GPa | Historical comparison |
|---|---:|---:|---|
| [MACE-MP-0](../lean-spec/OpenDistillationFactory/Materials/NeuralSymbolic/Mace_mp_0ShearBound.lean) | 92.4 | −25.9% | Reject |
| [CHGNet](../lean-spec/OpenDistillationFactory/Materials/NeuralSymbolic/ChgnetShearBound.lean) | 101.2 | −18.8% | Review |

The historical rule rejects when the absolute relative error is **strictly above 25%**. The separate strain comparison checks that 0.13 exceeds a recorded boundary of 0.10. It cannot establish that all other strains beyond that boundary are invalid. A model's change in its own secant response with strain and its disagreement with a reference at small strain are different measurements.

The original notes also report a MACE stress derivative of 92.42 GPa and a finite-difference force Hessian with no imaginary frequencies in the sampled cell. Those observations are outside this check. A finite cell alone cannot establish dynamical stability throughout the Brillouin zone.

## What runs now

The [replay tests](../python/tests/neural_symbolic/test_shear_replay.py) do three things.

1. They compile the historical declarations and require Lean to use each named theorem at a type calculated from **both** recorded moduli in tenths of a GPa. As a negative control the tests change 92.4 to 92.5 in a temporary copy. That input would still fail the historical 25% rule. Lean must refuse the old difference because it no longer matches.
2. They call the current [direction gate](../python/lupine_distill_runtime/direction_gate.py). One model's single observation cannot authorize a correction. Separate constructed calibration sets exercise both directions, wrong-side cases and the Round 4 spread limits. The tests resolve the returned references against [the Lean declarations](../lean-spec/LupineEvidence/Shapes/Certificates.lean).
3. They write decisions with the [current event log](../python/lupine_distill_runtime/events.py) and read the JSON Lines records back. The local test checks the model, measurement units, verdict, source digest and named theorem. No live telemetry, remote ledger or database update is involved.

The proof checks arithmetic on named inputs. Whether these references, strain bounds or corrections apply to another material remains an empirical question.
