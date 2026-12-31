# Sources and limits

We reviewed Sinan Gökmen’s [vif-lean at 7ee4c9f](https://github.com/SinanGokmen/vif-lean/tree/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd). The repository’s citation file lists one unpublished Müller manuscript. Its PDF digest is `21f90cdb21d79b5597c299c764f9f2c63834251239b94e228e5060fbbddd5cb9`. The VIF material is a companion set of research notes, proofs and programs. We use GLN at [2e2c0bf](https://github.com/constantterm/gln/tree/2e2c0bfdd88ec0fd0bc137d3b503558aeb2d7474). The Python replay and standalone Lean checks run independently. The matrix proof requires this pinned VIF checkout.

## Published comparisons

[Sources and scope](benchmarks/README.md#why-these-papers) identify the reference calculations. The [vacancy study](benchmarks/vacancy/) uses published embedded-atom potentials, with all tabulations checked against NIST. The [titanate record](benchmarks/titanate/README.md#attribution) credits the Materials Cloud CC BY 4.0 calculations. [The reproduction guide](benchmarks/reproduce.md) separates the original sources, the controlled performance measurements and fresh calculation commands.

## Lithium migration and the finite LiF comparison

[The study record](materials/reproduce.md) identifies the campaign, LiTraj archive, source hashes, original Materials Project structures, calculation methods and reuse terms. [The protocol](materials/PROTOCOL.md) separates initial comparisons from post hoc tests. The [GLN application](materials/fourier.md) uses the phase rule for translations on a torus. The [molecular comparison](materials/molecular/) uses the spatial partner inequality. Both are numerical studies with scope separate from the Lean proof.

## Fit with Rhizo and suggested joint work

### Proof and data boundary

The [VIF manifest](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/lean/lake-manifest.json) and [Rhizo manifest](https://github.com/alexwelcing/lupine-rhizo/blob/b652b9cb104289e997d3ef1cd777390413b2dfbc/lean-spec/lake-manifest.json) pin Lean 4.35.0 and the same mathlib revision 56a005855ea17e0b0958f73ec801ae140b0a1679. The GLN snapshot uses a different toolchain. Start with a small local proof of the Fourier, congruence and exclusion interface. Recheck any imports and their axiom dependencies. Upstream provides an [audit workflow](https://github.com/SinanGokmen/vif-lean/actions/runs/52082009548) and [Python workflow](https://github.com/SinanGokmen/vif-lean/actions/runs/52082010274). We reviewed source and upstream status. We built VifGeneral.TwoRows and its dependencies from that checkout and ran our [matrix proofs](energy/vif/) against those modules. The [audit](energy/vif/audit.json) records source hashes and logical dependencies. The upstream MIT license requires preserving the notice in copied code.

### Transfer the test to frameworks

Use a periodic bond graph carrying lattice-image shifts. Select interface degrees of freedom so that, on the interior, all closed walks have zero net cell shift. A consistent cell relabeling can then remove those interior phases. Verify this on the actual force blocks, including long-range and multiple-image interactions. In the shifted matrix [[A(q), B(q)], [B(q)†, C]], factor the fixed Hermitian interior C once per threshold. Add its inertia to that of A − B C⁻¹ B† using solves. Near a singular or ill-conditioned C use the full matrix. If the separator is large or changes with q, the cost advantage can disappear. Compare with dense and sparse LDL baselines.

The [IRMOF-1 pilot](framework/) checks this algorithm on a spring surrogate. An independent force-constant benchmark is still needed.

### Electronic cases

An odd-cell crossing assumes a common spin graph and filling identity. This does not establish transport in a magnetic or Mott material. For conjugated linkers, the bipartite and half-filling assumptions behind the spin rule must be justified with a one-orbital on-site model. An obstruction along a reaction path does not give an activation barrier. Relativistic band calculations for gold and silver use fitted shifts.

The [gold comparison](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/python/metal.py#L182-L190) omits energies within 0.1 eV of the reference spectrum. The [notes](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/notes/one_law.md#L164) report 339 successful comparisons, implying 21 exclusions from the default 360. Request all excluded cases. The larger 4,000-point check uses a separate dense eigenvalue calculation.

### Energy bounds

[EnergyFloor](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/lean/VifGeneral/EnergyFloor.lean#L205-L211) compares a Hubbard state with its own density. [TrialLevels](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/lean/VifGeneral/TrialLevels.lean#L99-L119) suggests an approach using explicit positive-semidefinite witnesses. A lower bound on the Müller functional transfers to a ground-energy floor only when its ordering against the true energy has been justified for that model. Pair with a variational upper bound in the same sector. An overlapping energy interval should yield an unresolved ranking. For the continuum arguments in the [preprint](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/paper/main.pdf), prioritize outside review of the asymptotic gaps, localization estimates and tail bounds. We did not verify the continuum theorem. A model counterexample does not settle ordinary neutral molecules.

### Prior art and success criteria

Inertia, spectral slicing and force-constant Fourier methods predate these repositories. See [Haynsworth](https://doi.org/10.1016/0024-3795%2868%2990050-5), [Wittrick and Williams](https://academic.oup.com/qjmam/article-abstract/24/3/263/1928204), [Alia on VIF](https://doi.org/10.3390/sym2031559), [Jia and Lin](https://arxiv.org/abs/1708.04323), [SLEPc](https://slepc.upv.es/release/documentation/manual/st.html) and [Phonopy](https://phonopy.github.io/phonopy/formulation.html).

The integration opportunity is a checked path from the model assumptions to an adaptive search and independent test. Preselect unseen composition and topology families. At equal budgets compare minimum-only refinement, uniform sampling and inertia-guided sampling. Track missed regions, false exclusions, unresolved measure, independent energy reduction, distinct relaxed structures, memory and total time. A false exclusion should stop automated pruning. Require independent physical validation before promoting a discovery.
