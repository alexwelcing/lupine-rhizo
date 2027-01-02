# Evaluation: constantterm/gln and openai/math

**Date:** 2027-01-02
**Question:** Would the mathematics in these two repositories significantly improve Lupine's engine, Rhizo, or our molecular dynamics work?
**Versions read:** [gln](https://github.com/constantterm/gln) at `9924a35`, [openai/math](https://github.com/openai/math) at `a2bbc6f`
**Reviewer:** Internal, AI-assisted. Not an external or independent review.

## Verdict

**One result improves the engine, after some building. The rest does not.**

gln proves Poisson summation for a lattice of any shape. That is the mathematics behind periodic electrostatics, which our engine did not have. We added it, and with it:

- The engine sums the electrostatics of any periodic cell and reports a bound on its own error. A machine-checked proof shows that the formula it evaluates does not depend on how the sum is split.
- `lupinectl serve-ipi` can run molecular dynamics of ionic crystals and melts on its own.
- We could test our own claim that defect energies "collapse" in machine-learned potentials. Most of that gap turned out not to be the models' error. See [the Schottky reference](../../data/defects/schottky_box_size/README.md).

Ewald summation is a century old and does not need gln. What gln added is the proof, for cells of any shape.

Beyond that we found nothing in either repository that would make a model more accurate or a simulation faster. The open problems on our [ledger](../conjectures/ledger.md) are how far to correct an elastic constant without seeing the reference, migration barriers, and conformal coverage. Those are problems of data and statistics.

## The two sources

These look like separate efforts. Nothing in gln points to OpenAI, and its authors have not identified themselves.

| | constantterm/gln | openai/math |
| --- | --- | --- |
| Author | Anonymous | OpenAI, using an unreleased internal model |
| Subject | Langlands reciprocity for GL(n), the grand Riemann hypothesis and related number theory | 821 manuscripts in 386 families, across mathematics |
| Lean source | 18.2 million lines | 65.6 million lines; about 42% of main results formalized, by their count |
| Licence | Apache-2.0 | Apache-2.0 |
| Independent checks | An [MIT log](https://math.mit.edu/~drew/gln/) reported 6 of 8 kernel checks passed, 2 without a verdict and none rejected as of 1 January | We found none covering the whole library. OpenAI [withdrew three papers](https://github.com/openai/math/blob/main/history.md) after a sign error |
| Main open question | Whether the formal statements mean what their names suggest | The same, and whether the unformalized results hold |

We did not rebuild either library. We built and checked the parts we rely on below.

## What we took

### 1. Poisson summation for a general lattice

**The result.** `ForMathlib/Analysis/Fourier/LatticePoissonSummation.lean` in gln covers any lattice basis and its dual. It compiles on our pinned Lean and Mathlib with its statements and proofs unchanged, and now sits in [`lean-spec/ThirdParty`](../../lean-spec/ThirdParty/LatticePoisson.lean) under its Apache-2.0 licence.

**What we built on it**

| Part | Where | How it was checked |
| --- | --- | --- |
| Proof that the electrostatic energy is the same for every split, for any cell and any charges | [`EwaldSplit.lean`](../../lean-spec/OpenDistillationFactory/Materials/Theory/EwaldSplit.lean) | Lean, on its three standard axioms |
| The sum itself: energy, forces, potentials and virial, with a bound on the error of its cutoffs | [`ewald.rs`](../../distill/crates/lupine-atomistic/src/ewald.rs) | Known lattice sums to 12 digits, derivatives, and 24 random cells at four tolerances, where the error always stayed within the bound |
| Rigid-ion force fields for NaCl and LiF | [`rigid_ion.rs`](../../distill/crates/lupine-atomistic/src/rigid_ion.rs) | LAMMPS on four crystals, two of them sheared: forces within 3·10⁻⁶ eV/Å, pressure within 0.1 bar of up to 73,000. Published lattice constants |
| Molecular dynamics through `serve-ipi`, and an ASE calculator | [Models and usage](../../distill/crates/lupine-atomistic/models/README.md) | Energy conservation over the socket. Zero pressure, to within 0.005 GPa, at the published 298 K lattice constant |

The proof matters at run time. Two splits of the same sum must agree, so the driver computes the first frame twice and returns no forces if they differ by more than cutoffs and rounding allow.

**Limits.** The proof is about real numbers, not floating-point ones, and it does not cover the cutoff bounds, which are derived in the source and tested. The direct sum suits cells of up to a few thousand ions. Larger ones need a mesh method.

### 2. A floor on interface area

**The result** (family 354). In a cubic periodic cell of side *L*, a region that fills a fraction *V* of the volume has surface area of at least

> *L*² × min( (36π)^⅓ *v*^⅔, 2√(π*v*), 2 ), where *v* is the smaller of *V* and 1 − *V*.

The best shape is a ball up to 4π/81 (about 0.155), a tube up to 1/π (about 0.318), and then a slab. The simulation literature already uses these thresholds ([Binder et al., 2011](https://arxiv.org/abs/1103.2241)). What is new is the proof that no other shape does better, which is what makes it a floor.

**What we checked**

- We built the proof from source: 162 modules in 40 minutes on four cores. It uses only the three standard axioms, and so does the [lower-bound form](../../replication/external-math/lean/TorusFloor.lean) we use here.
- Our mesher obeys it: of 1,477 random regions, none fell below, and a mesh with a missing layer did.
- Real configurations come close to it. We ran Lennard-Jones liquid and vapour from random starts at three phase fractions, two runs each. In the second half of every run the liquid had the predicted shape (66 of 66 frames) and 5% to 12% more area than the floor.

**What it gives us.** It shows how much of a two-phase cell must be interface, whatever the shape. This is the least share of the cell that lies within 5 Å of the other phase, rounded down:

| Phase fraction | 30 Å cube | 50 Å | 100 Å | 200 Å | 400 Å |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 0.10 | 36% | 21% | 10% | 5% | 2% |
| 0.25 | 53% | 34% | 17% | 8% | 4% |
| 0.50 | 63% | 39% | 20% | 10% | 5% |

The table follows from the area floor by letting each phase's neighbourhood grow. In the last frame of each run, the measured share was 4% to 10% above its floor.

Our [coexistence note](../../glim-think/docs/phase-coexistence-evidence.md) applies the lever rule "neglecting interface inventory". In a 50 Å cube at equal fractions, that inventory is never less than 39% of the cell, so the lever rule cannot treat both phases as bulk.

**Limits.** It holds for cubic cells only, and many coexistence runs use long boxes. It bounds area, not energy; for a crystal, multiply by the lowest interface energy. It is also a weak test for holes in a mesh, where matching edges across the periodic faces is stricter.

### 3. The axiom check

Both projects name the axioms a proof may use, which are Lean's three standard ones, and reject everything else. Our gate built the library and scanned the source for `sorry`, so it accepted bad proofs. We planted two in a scratch copy of `lean-spec`:

| Planted | `lake build` | `sorry` scan | Axiom audit |
| --- | --- | --- | --- |
| A made-up axiom, and a theorem from it that every correction meets every tolerance | passes | passes | **fails** |
| `theorem hidden : 1 = 2 := sorryAx _ false` | passes with a warning | passes | **fails** |

[`AxiomAudit.lean`](../../lean-spec/scripts/AxiomAudit.lean) now runs in CI, and the receipt verifier in `lupine-lab` accepts only the three standard axioms.

openai/math also avoids `native_decide`, which trusts Lean's compiler. We moved 22 of our proofs off it. The remaining 44 compute with `Float`, which Lean's kernel cannot evaluate, so they would have to be restated over the rationals.

## What does not transfer

| Result | Why it looked relevant | Why it changes nothing here |
| --- | --- | --- |
| Langlands, grand Riemann hypothesis (gln; family 389) | The headline claims | Number theory, with no link to atomistic simulation that we could find |
| Faster Fourier transforms (130, 379) | Particle-mesh electrostatics | Family 130 gains a factor (log *n*)^(10⁻¹³), about 3 parts in 10¹³ at any size we could run. Family 379 has a better exponent but unspecified constants |
| Matrix multiplication with exponent 9/4 (107, 379) | Linear algebra cost | Unspecified constants |
| Sampling with very few gradient calls (139) | Force calls dominate ab initio MD | The paper says it is "aimed at oracle complexity rather than practical running time" |
| Sharp entropy bound (101) | Error bars on quasi-harmonic free energies | Explicit but loose: up to about 32 meV per atom at 300 K, against the 1.5 meV limit in our precision study. No Lean proof |
| Bloch's law for ferromagnets (271) | Our Z2 Curie-temperature campaign | It covers three-dimensional isotropic magnets. Ours are two-dimensional and anisotropic |
| A density with no Kohn–Sham representation (278) | Our DFT reference ladder | One molecule with an unspecified nuclear charge. It does not change any PBE or r²SCAN number. No Lean proof |
| Uniqueness in isotropic elasticity (372) | Elastic constants | Shows that boundary data determine the moduli, but gives no way to compute them |
| Pair potentials with a proven phase transition (228) | MD test cases | Built for the existence proof, not for simulation |
| Triangular-lattice optimality (090) | Lattice energies | Two-dimensional only |

One of our own open Lean items, `exact_tubular_universality`, needs reach theory. We searched openai/math for it and found none.

## Found along the way, in our own tree

- **Every `serve-ipi` step rebuilt the report of the whole run**, so long simulations slowed to a halt: 5 ms per step at the start, 49 ms after 1,600 steps. It now takes 2 ms throughout.
- **A false theorem was hidden by a broken file.** `AlloyResidualTransfer.lean` was quarantined in July because it did not compile. Repairing it showed that its last theorem had a sign error: as stated, the correction doubles the residual instead of removing it. It is fixed and back in the build. `config/lean_build_evidence.json`, a historical receipt, still lists the old version as built.
- CI never compiles four other modules, including `Validation/RankGate`, which the [proof ledger](../formal-proof-ledger.md) lists as checked. All four do compile today.

## Open

1. Use the interface floor as a refusal rule if we start to analyse two-phase simulations. We have no code for it to attach to yet.
2. Score defect energies of new models against DFT in the same supercell, as the Schottky reference now allows.

## Coverage and reproduction

We read all 386 family titles in openai/math and screened all 821 abstracts by keyword. We then read the descriptions of about 105 families in full and skimmed 131 more, which leaves out most of the number theory, algebra, topology and logic. In gln we read the headline statements and its general-purpose modules, not the number theory. A relevant lemma inside an unrelated proof could have been missed.

Code and commands: [`replication/external-math/`](../../replication/external-math/).
