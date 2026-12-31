# When can Rhizo safely reuse a crystal calculation?

**Gallium nitride · Numerical methods for atomistic simulation · Lupine Science**

[Run a single edit](REPLAY.md) · [Every frame](frames.csv) · [Stationary spectra](equilibrium/) · [Where the solver failed](NUMERICS.md) · [Timing](TIMING.md) · [All seven experiments](../)

**A crystal can look symmetric enough for one observable and already be wrong for another.** Move one nitrogen atom in a 96-site wurtzite cell by 10⁻⁵ Å across the nominal mirror. Enforcing that mirror changes the log determinant by only 1.74 × 10⁻⁹. It changes the local compliance by **6.38 × 10⁻⁶** relative, over six times the tolerance. Rhizo instead corrects a 48-coordinate part of the stiffness. Its compliance error falls to 6.40 × 10⁻¹⁵. See `W96, nitrogen-3` in the [decision table](frames.csv).

This research prototype asks two separate questions. Can the proposed calculation preserve the requested observables? If so, is it cheaper on this workload? The [timings](TIMING.md) show why the answers can differ. The [precision stress](NUMERICS.md) shows how even the full solver can give a false sense of security.

## What passed and where the method failed

| Question | Result | Consequence |
|---|---|---|
| What if we always enforce the nominal mirror? | 44 errors on 116 original frames and 38 on 128 transfer frames. | Reject unconditional projection. |
| When did the screened solver save time? | **2.54× and 5.07×** on repeated local edits against full CHOLMOD. First visits in W256 were 52% slower. | [Charge the solver for all safeguards](TIMING.md). Restrict the claim to repeated local work. |
| What did the original adaptive solver return? | **244 of 244** matched both numerical tolerances and the stability decision. The full sparse baseline also matched all 244. | Reduced work preserved the tested numerical accuracy. |
| Does it work at equilibria? | All **40 of 40** frequency-product ratios agreed with full spectra. Blind mirrors missed 12. | Inspect the [load-induced change](equilibrium/), which can be small relative to the product. |
| Can symmetry hide an instability? | Unconditional projection called all four unstable artificial springs stable. The original adaptive solver classified all eight springs correctly. | Check the sign before returning observables. |
| Can an accurate force response hide a wrong determinant? | Yes. Four of 30 rotated soft-mode controls defeated the full fallback. Dense Cholesky missed six. | The [additional screen](NUMERICS.md) resolved all 30 using higher precision. |

The samples share one empirical potential and two crystal structures. These counts describe the listed cases. They do not estimate a failure probability for a new chemistry. The artificially weakened matrices, relaxed states and exploratory panels are separate tests. The primary decision remains the one in [the original design](PROTOCOL.md).

## What is being measured

We selected III–V nitrides because our earlier GLN/VIF experiments had no targeted GaN study. Wurtzite and zincblende have different reflection operations and chemically distinct sublattices. The [source and structure note](SOURCES.md) identifies the precise [Nord et al. potential](https://doi.org/10.1088/0953-8984/15/32/324) and a difference between two available parameter files. This work tests the specified LAMMPS model. It does not reproduce an experimental measurement from the paper.

For each periodic configuration we assemble the analytical Cartesian Hessian. Fixing the first Ga removes rigid translations. The resulting stiffness $K$ has $3N-3$ coordinates. Three columns of $B$ apply unit Cartesian forces to the first N with an opposite reaction on the first Ga. We require a positive-definiteness decision and, where positive, both

$$
\ell=\log\det K,\qquad C=B^TK^{-1}B.
$$

The numerical stiffness entries use eV/Å². Compliance is in Å²/eV. We compare absolute error in the **total** natural log determinant and relative Frobenius error in the 3×3 compliance, each at most 10⁻⁶. For a nonpositive matrix the correct response withholds both numbers. A model-domain rejection or unresolved arithmetic is a different outcome.

**Independent checks.** [LAMMPS](engine/) supplied 30,980 energy and force evaluations on 20 structures. Centered differences covered all 15,480 columns, or 18,227,520 curvature entries. The largest discrepancy from the analytical Hessian was 1.87 × 10⁻⁸ eV/Å². A separate dense Cholesky implementation scored each frame. Direct diagonalization on the translation complement of ten cases matched the grounded log determinant after the $3\log N$ normalization to within 1.14 × 10⁻¹³.

## The routing decision

1. **Check the material and operator.** Require the four-bond domain, consistent site identities, finite symmetric stiffness and translation balance. Four compressed cells were rejected. Reordering, periodic wrapping and invalid species are explicit controls.
2. **Build a reference.** The nominal mirror reverses x in wurtzite and exchanges x and y in zincblende. It acts on both site labels and vector components. Its two character sectors separate the projected stiffness into even and odd blocks. Both sectors contribute to the answer.
3. **Try the smallest supported change.** First test reuse, then an inverse update involving at most 128 affected coordinates. A positive small update and the complete omitted residual must meet the [two-observable bound](BOUND.md). A cache holds four local inverse blocks. The edit label and reference errors never enter this decision.
4. **Test the current mirror or solve in full.** Measure what projection would discard. If the bound fails, return to the actual unprojected stiffness. The [original implementation](router.py) uses symmetric SuperLU factorization with permutation, pivot and load checks, then a dense fallback when inconclusive.
5. **Recheck the numerical margin.** The [new experimental wrapper](screen.py) adds a roundoff screen, full shifted factorization and a limited decimal fallback. It was developed after the primary study. Its cost is [measured separately](TIMING.md).

For any retained stiffness $A$ with estimated floor $g>0$, let $s$ be the sum of absolute entries of $K-A$, including both triangles. For $\rho=s/g<1$, the exact-arithmetic bounds are $-\log(1-\rho)$ on the log error and $\rho$ on the relative compliance error. The first policy spends half the tolerance on these bounds. A floating-point factorization can consume more than the other half even when $s=0$.

The link to the [GLN and VIF correspondence](../#what-the-mathematics-contributes) is the question of which structure a calculation may discard while preserving a decision. Here the exact symmetry is a two-element group. The odd residual cancels in the first variation of the log determinant while a response to particular loads may retain a linear term. The [derivation](SECOND_BOUND.md) treats them separately. The matrix bounds, experiments and timings belong to this study. Neither upstream formalization proves the behavior of the solver.

## How much useful work did the guard decline?

The primary set has four ideal setups and 112 edits in 64-, 96-, 360- and 512-site cells. The [transfer set](TRANSFER.md) contributes 128 edits in two additional cells with new locations and directions. Its two setup rows are checked separately. We displaced one or more atoms with and without mirror symmetry, up to 0.03 Å. Each edit starts from the reference geometry.

| Route | Primary | New sites and directions | Total edits |
|---|---:|---:|---:|
| Ideal reuse | 8 | 0 | 8 |
| Local inverse update | 48 | 64 | 112 |
| Fresh mirror blocks | 28 | 0 | 28 |
| Full sparse solve | 28 | 64 | 92 |
| **Edited frames** | **112** | **128** | **240** |

**148 of 240 edits** used a reduced calculation. All 56 primary single-site edits did. Worst errors over the 244 scored frames were 1.82 × 10⁻¹² absolute in log determinant and 9.59 × 10⁻¹³ relative in compliance. Of the 92 full solves, 42 would have failed under blind projection. The other 50 would have passed in hindsight. A numerically acceptable mirror can still cost more than an unblocked solve.

As a separate diagnostic we asked what a mirror-only guard would have done on all 244 frames. It accepted 40 good projections, declined all 82 bad ones and declined 122 good ones. In 72 of those 122 cases a different reduction was already used. The [second-order rule](SECOND_BOUND.md) would have recovered 31 of the remaining 50. We did not use that retrospective count to change any original route.

On [64 new near-mirror cases](near.csv), the original mirror test accepted none. The additional rule admitted **41 of 53 accurate** projections and rejected **all 11 inaccurate** ones. It still declined 12 usable answers. The largest accepted compliance error was 6.76 × 10⁻⁸. This comparison measures selectivity. Its additional shifted factorization has yet to earn its cost.

## What this means for a materials calculation

In the [stationary experiment](equilibrium/) a transverse force pair on 512-site zincblende changed the log frequency product by about −0.000690. Blind projection predicted −0.000518. This loses a quarter of the response, even though the error in the product itself looks small. The adaptive method took the full sparse route. These are equilibria of a specified loaded potential. Neither these products nor the unrelaxed tangent tests establish a barrier, transition rate or polar phonon spectrum.

**Recommendation.** For continued research, keep local inverse corrections, a full sparse route and explicit uncertainty reporting. Prefer a symmetry shortcut only when its error test passes and there is measured benefit for that workload. Recheck weak modes outside the chosen load space before treating an answer as reliable. A next external test should withhold the spectrum of a connected minimum and first-order saddle until the choices are recorded, and include force collection in its clock.

[Reproduce from scratch](REPLAY.md) · [All numerical decisions](report.json) · [Spring cases](controls.csv) · [Exact routing rules](ROUTING.md) · [Why the dense reference failed](limit/)
