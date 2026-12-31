# Energy bounds for a two-row electronic model

**Review question.** When can an inexpensive Müller density-matrix estimate safely serve as a floor on the true electronic energy?

In this particular three-electron lattice model, the ordering changes at **0.808240087239 < u★ < 0.808240087240**. The estimate is lower below the transition, equal at it and higher above it, for 0 ≤ u ≤ 1. The [derivation](transition.md) extends the interval of violation proved in [Gökmen’s finite-model theorem](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/lean/VifGeneral/TwoRows.lean#L99-L110). Independent review of the extension is welcome. The checks here do not establish priority.

**For the author.** Start with [the equality case](identity.md). Two density matrices have identical occupations and diagonal entries, yet only one attains the floor for all repulsions. The [matrix proof](vif/) checks the trace, positivity, equality conditions and full ordering. The [review questions](../REVIEW.md) give independent tests.

**Shortest independent check.** The determinant of the full shifted Hamiltonian is positive at both bracket endpoints. Counting levels below the attained minimum gives 0 on the left and 4 on the right. [See how exact counts at four inputs locate the loss of the bound](crosscheck.md) without the three-class reduction.

## Replay

Run in this directory with Python 3.12 and NumPy. The exact calculator needs only the Python standard library. The numerical cross-check uses NumPy. All commands are offline and leave the checkout unchanged.

```sh
python -B crosscheck.py
python -B verify.py
python -B bounds.py 0.81
python -B bounds.py 0.808240087239 0.808240087240
python -B bounds.py 809/1000 --iterations 4
python -B verify_two_rows.py
```

Optionally run `lean Endpoints.lean` and `lean PartnerFloor.lean` with Lean 4.35.0. See [the proof boundary](transition.md#7-scope-of-the-formal-check) for which claims it checks.

### Reading a decision

The keys `ground`, `mueller_min` and `mueller_minus_ground` are pairs of rational strings, lower endpoint first. Energies are in units of the hopping magnitude. The ordering always compares **Müller minimum minus true ground energy** for a common Hamiltonian. Use the rational strings as supplied for verification. Convert to decimals for display only.

| Input u | Bisections | Ordering | Reason |
|---|---:|---|---|
| 0 | 60 | below | On-site repulsion only |
| 0.800 | 60 | below | Both energy intervals are disjoint |
| [0.808240087239, 0.808240087240] | 60 | unresolved | The parameter range spans the transition |
| 0.809 | 4 | unresolved | The numerical bracket is too coarse |
| 0.809 | 60 | above | Narrower brackets now separate |
| [0.98, 1] | 60 | above | A conservative interval suffices |

A negative gap is `below`. A positive gap is `above`. Overlap or touching always gives `unresolved`. Invalid inputs and failed full-space checks raise errors. Downstream code should keep such cases out of automated pruning.

## What the replay checks

* [bounds.py](bounds.py) first proposes an energy interval using the reduced matrix. It then validates both endpoints on the full 56-state Hamiltonian by exact rational elimination. The radical in the Müller minimum is enclosed using consecutive integers at scale 10³⁶. That minimum depends on the analytical argument in [section 2](transition.md#2-exact-müller-value).
* [verify.py](verify.py) compares all 1,001 rational points u = i/1000 for 0 ≤ i ≤ 1000. Expect 809 below and 192 above. The independent [dense calculation](transition.py) uses a different orbital order, checks the trial density, and compares against both the reduced operator and the rational bounds. The absolute discrepancy tolerance is 2 × 10⁻¹³ hopping units. The reported floating errors vary by platform.
* The replay also rejects displaced brackets on both sides, a reversed interval, out-of-domain inputs, binary floating inputs to the Python API and invalid iteration counts. It checks the known result E₀(1) = 1 − √7, the endpoint determinant signs and exact agreement with [examples.json](examples.json). Inspect the exact cases alone with `python -B verify.py --examples`.
* [verify_two_rows.py](verify_two_rows.py) gives an independent variational witness on [0.81,1]. It avoids the claim that our minimizing density is attained. [Endpoints.lean](Endpoints.lean) checks the integer numerator and norm in this witness, the scaled threshold signs and associated arithmetic.

## What transfers to materials research

The [on-site Hubbard result](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/lean/VifGeneral/EnergyFloor.lean#L205-L211) compares a many-electron state’s energy with the functional at the state’s own one-body density matrices. It assumes one orbital per site and nonnegative on-site repulsion. At u > 0 the two-row model adds intersite repulsion. Extending the on-site ordering to that setting without checking it can discard a viable candidate.

For a future materials solver, accept a lower certificate only in the domain covered by the proof. A single trial evaluation of a minimized functional gives an upper bound on its infimum. It cannot by itself certify a lower bound. Pair a valid lower certificate with a variational upper bound at the same geometry, particle number, model and units. Rank candidates only by disjoint total-energy intervals on a common reference energy. If they overlap, retain both and request a more accurate calculation.

The transferable idea linking this example to the periodic and framework pilots is the count of eigenvalues below a threshold. In an electronic problem a periodic translation decomposition applies only when the relevant operator commutes with translations. This test does not give a bound for an empirical force field, metal–organic framework adsorption, density functional theory or the continuum Coulomb problem. It does not treat wavevectors as independent many-electron states.

## Suggested review assignments

1. **Theory.** Inspect the density domain, equality cases and cube symmetry in [the derivation](transition.md). A different spin or row population constraint requires checking admissibility again.
2. **Verification.** Rerun the [matrix audit](vif/), inspect the orbital convention and compare signs in the two independent implementations. The finite theorem and the continuum preprint have different proof boundaries.
3. **Numerics.** Change the precision and the uncertainty interval around u★. Verify that overlap produces `unresolved` and a failing exact check blocks an ordering. For the first extension, preselect asymmetric hoppings, recalculate the full Hamiltonian and withhold the analytical shortcut until a new argument establishes it.
