# One vacancy, two force probes per calculation

The [joint copper test](../../experiments/pipeline/) timed fresh forces and the harmonic prefactor together. It also revealed that rounding the archived force responses changed the comparison. The original measurements below remain unchanged.

[Overview](../README.md) · [Reproduce](../reproduce.md) · [Protocol and amendments](PROTOCOL.md) · [Displacement lower bound](baseline-note.md) · [Harmonic analysis](harmonic.md) · [Connectivity](downhill.md) · [Activation volume](response/)

**What we tested.** Can we obtain every force response requested by an already symmetry-reduced Phonopy displacement list with fewer serial LAMMPS evaluations? We compare identical sites, directions, amplitudes, interatomic model, engine and periodic cell. Each side evaluates the reference once at the minimum and once at the saddle.

## Recreate a published point defect

We used the [Cu EAM1 potential](https://doi.org/10.1103/PhysRevB.63.224106) and the [MIT paper’s section 2.2 and Table 1](https://www.osti.gov/servlets/purl/1540432#page=7). Build $8^3$ conventional fcc cells, 2,048 sites, $a=3.615$ Å. Remove the origin. A migrating Cu at $(a/2,a/2,0)$ can occupy the vacancy. In the symmetric midpoint geometry the atom is at $(a/4,a/4,0)$.

[prepare.py](prepare.py) projects the gradient onto the site symmetry, optimizes the remaining positions and tests the **unprojected** forces. In setup tests some unconstrained midpoint minimizations fell downhill in the larger cells. We retained the symmetry constraint for the saddle search and removed it in independent tests. With $e_b$ the perfect crystal energy per atom, $N$ the remaining atom count, and $E_x,E_y$ the relaxed minimum and midpoint energies, we use $E_f=E_x-Ne_b$ and $E_m=E_y-E_x$.

| Observable | Reference | Reproduction | Source |
|---|---:|---:|---|
| Cu vacancy formation, 8³ | 1.272 eV | 1.272406 eV | MIT Table 1 |
| Cu migration, 8³ | 0.689 eV | 0.688596 eV | MIT Table 1 |
| Cu activation volume | 0.107 Ω₀ | 0.107187 Ω₀ | [Pressure derivative](response/) |
| Cu vacancy formation, 12³ | 1.272 eV | 1.272296 eV | [NIST Cu](https://www.ctcms.nist.gov/potentials/entry/2001--Mishin-Y-Mehl-M-J-Papaconstantopoulos-D-A-et-al--Cu-1/2001--Mishin-Y--Cu-1--LAMMPS--ipr1/pointdefect.Cu.csv) |
| Al vacancy formation, 12³ | 0.675 eV | 0.675236 eV | [NIST Al](https://www.ctcms.nist.gov/potentials/entry/1999--Mishin-Y-Farkas-D-Mehl-M-J-Papaconstantopoulos-D-A--Al/1999--Mishin-Y--Al--LAMMPS--ipr1/pointdefect.Al.csv) |
| Ni vacancy formation, 12³ | 1.600 eV | 1.599732 eV | [NIST Ni](https://www.ctcms.nist.gov/potentials/entry/1999--Mishin-Y-Farkas-D-Mehl-M-J-Papaconstantopoulos-D-A--Ni/1999--Mishin-Y--Ni--LAMMPS--ipr1/pointdefect.Ni.csv) |

The formation comparisons use the nominal lattice constants in the tables, which differ slightly from NIST’s fitted values. The [Al and Ni paper](https://doi.org/10.1103/PhysRevB.59.3393) reports migration energies of 0.64 and 1.29 eV. Our 8³ midpoint differences are 0.63207 and 1.28974 eV. The Al difference exceeds the published rounding. The [authors’ tables](https://vtechworks.lib.vt.edu/bitstreams/51ac286d-4ed8-452a-ad0b-bb0123534497/download#page=4) mark vacancy quantities as high-weight fit targets. This checks the implementation and finite-size behavior. It cannot demonstrate out-of-sample agreement with experiment.

### Challenge the midpoint

* [A separate climbing-image NEB](band.py) starts from two symmetry-related minima, with seven images placed at fractions $(i/6)^{1.1}$. The optimizer never receives the candidate saddle. ASE FIRE with improved tangents and a 0.1 eV/Å² spring converges at a maximum band force of 0.0005 eV/Å. [All four checks](band.json) agree with the projected midpoint to within 0.000001 eV. The Cu8 run took 632 evaluations including endpoints. The permitted optimizer residuals differ between methods, so we do not infer an optimization speedup.
* [Twelve downhill releases](downhill.md) test both signs in six cells. The initial tight Al calculation recorded an abnormal line-search stop. The second pass and both sets of residuals are archived.
* [The Hessian](harmonic.md) has one negative mode at each of six tested saddles and none at their minima. The 12³ cells are formation and size checks only. The 8³ Al and Ni transfers below test force recovery only.

## Why combining two probes works

For this tabulated embedded-atom model an energy term centered on atom $j$ depends on neighbors within cutoff $r_c$. Displacing one site by at most $h$ can change a term only if that center lies within $r_c+h$ of the original site. Differentiating the affected terms can change forces on sites at most another $r_c+h$ away. Thus a conservative radius for the **force difference** is $R=2(r_c+h)$ plus a small numerical margin. A pairwise-potential cutoff alone would be unsafe for embedding forces.

For centers with minimum-image distance greater than $2R$, no affected energy term sees both perturbations and their force supports are disjoint. Subtract the common reference and read the two force changes from their own masks. In particular, for the first support mask $M_u$,

$$
M_u[F(x+u+v)-F(x)]=F(x+u)-F(x).
$$

This is an exact locality statement for the specified finite-range model. We also measure any response falling outside the masks. It uses no assumption that a force is linear in displacement. Reusing the origin shift or a rotation without transforming the measured force vectors would be incorrect.

[The scheduler](pack.py) searches near the periodic antipode of each unused site, tries symmetry-equivalent positions for the second probe, and tests the actual minimum-image separation. If eligible, it rotates both the displacement and the measured response back to the requested direction. Otherwise it runs the probe alone. For Cu the threshold is 22.031144 Å. The closest chosen pair is 24.014 Å apart. In our Cu 4³, 5³ and 6³ cells even the largest possible torus distance fails the separation test.

## Compare against the strong baseline

[Phonopy 4.16.0](phonopy_counts.py) generated its symmetry-reduced diagonal displacements with automatic sign selection at 0.001 Å. At these cells that number attains a [lower bound for symmetry-only, centered single-site probes](baseline-note.md). Our operation changes how many sites move per force evaluation. It preserves the responses requested by the original stencil.

| Cu8 state | Independent sites | Displaced structures | Paired batches | Both counts with reference |
|---|---:|---:|---:|---:|
| Vacancy minimum | 84 | 313 | 157 | 314 → 158 |
| Midpoint | 324 | 1,655 | 828 | 1,656 → 829 |
| Total | | 1,968 | 985 | **1,970 → 987** |

The reported total includes a reference evaluation at each state on both sides. Even a conventional workflow that omits both references takes 1,968 calls. The [geometric bound](baseline-note.md) rules out three probes under this particular support test. It does not establish optimality among all algorithms. Grouping separable derivative evaluations has a long history, including [sparse Jacobian estimation](https://doi.org/10.1093/imamat/13.1.117).

| 8³ cell | Evaluations | Largest absolute force error (eV/Å) | Evidence |
|---|---:|---:|---|
| Cu | 1,970 → 987 | 1.961 × 10⁻¹⁴ | [Three repetitions](diagonal.json) and [separate force records](witness/) |
| Al | 1,970 → 987 | 1.170 × 10⁻¹⁴ | [Post hoc transfer](Al8.json) |
| Ni | 1,970 → 987 | 2.188 × 10⁻¹⁴ | [Post hoc transfer](Ni8.json) |

Errors refer to individual Cartesian force components after reference subtraction and rotation. On Al and Ni we reused the Cu directions after checking the site order, point group, directional span, signs and material-specific cutoff. The three cases share topology, cell size and model family.

**Timing.** Copper trial totals for the two states were 15.63, 20.55 and 19.20 seconds for separate evaluations, versus 9.88, 11.90 and 14.19 seconds paired. The ratio of medians is **1.61×**. The order alternates across trials. We used one CPU thread per method on a shared machine with overlapping work. The timer includes the reference call, scheduling, force calls, mask operations and response assembly. It excludes building Phonopy inputs, finding shared symmetry operations, relaxing the structures and constructing an engine. The transfer cases have a single repetition each. These times describe this harness. Call count is the more portable result.

## How to falsify it

Change the geometry to break a site symmetry or shrink the box below the support threshold. The verifier rejects the broken symmetry and checks the small-cell exclusion. Every paired response in [the separate evidence run](witness.py) can be compared to independently evaluated probes at a storage resolution of $10^{-10}$ eV/Å. The finer errors in the table come from unrounded run records. A long-range potential, charge equilibration, global restraints or a learned model with a wider receptive field invalidate the cutoff argument. Do not apply this schedule until a valid support bound has been established.
