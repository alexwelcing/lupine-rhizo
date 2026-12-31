# How much work does a trustworthy migration calculation require?

**Follow-up.** [New comparisons and decision rules](../experiments/). The [joint test](../experiments/pipeline/) measured both stages together and identified a sensitivity to archived force precision. The original measurements below remain unchanged.

**Lupine Science · Rhizo research correspondence**

[Reproduce the tests](reproduce.md) · [Copper, aluminum and nickel](vacancy/) · [Lithium titanate](titanate/) · [Directional stress check](vacancy/response/) · [Original Z1 question](../materials/)

Sinan, we chose two published problems with different kinds of evidence. A copper vacancy lets us evaluate the same forces twice and check every component. Lithium titanate lets us ask whether a shortcut would preserve a published ranking on real electronic-structure data.

**The clearest gain is in calculating forces.** In a 2,047-atom copper crystal, we reproduced the MIT group’s vacancy barrier and then used 987 force evaluations to recover a symmetry-reduced calculation that ordinarily takes 1,970. We saw the same reduction in aluminum and nickel under the tested potentials. The lithium comparison yielded a warning about comparing energies from different structures.

![Two independently timed stages of a copper vacancy calculation. Pairing Phonopy displacements reduces 1,970 force calls to 987. An eight-sector calculation yields the same prefactor in 4.54 seconds.](result.svg)

## Why these papers

| Source | Reproducible target | What we changed |
|---|---|---|
| [Mishin et al., Physical Review B, 2001](https://doi.org/10.1103/PhysRevB.63.224106) and [Ball, Alexander & Schuh, MIT, 2018](https://doi.org/10.1088/1361-651X/aa9587) | Public copper potential, box dimensions, vacancy formation and migration energies, activation volume | Recomputed the stationary structures, barrier and pressure response. Tested a cheaper way to collect the forces for the harmonic calculation. |
| [Togo & Tanaka, 2015](https://doi.org/10.1016/j.scriptamat.2015.07.021) and [Vineyard, 1957](https://doi.org/10.1016/0022-3697(57)90059-8) | Phonopy provides the displacement list. Vineyard defines the transition-state frequency factor. | Used those displacements for the force test. Separately evaluated the same harmonic observable three ways from Cartesian force constants. |
| [Zhang et al., Science, 2020](https://doi.org/10.1126/science.aax3520), Brookhaven, UC Berkeley and collaborators | Three calculated lithium transport barriers in Fig. 4B with the [authors’ archive](https://doi.org/10.24435/materialscloud:2020.0006/v1) | Rebuilt the paths from individual calculations. Compared reduced grids and traced a 30.915 meV discrepancy to a changed starting record. |

These references have different roles. The widely used copper model and phonon method are the foundations. The MIT study specifies a particularly reproducible numerical target. Crossref records queried for this review listed [2,109 citations to the copper paper](https://api.crossref.org/works/10.1103/PhysRevB.63.224106), [11,883 to Togo and Tanaka](https://api.crossref.org/works/10.1016/j.scriptamat.2015.07.021) and [334 to the lithium study](https://api.crossref.org/works/10.1126/science.aax3520). Counts change over time.

## What the comparison establishes

**The copper result is reproducible.** At the published box size of 28.92 Å, the embedded-atom model gave a formation energy of **1.272406 eV** and a migration energy of **0.688596 eV**. The published values are 1.272 and 0.689 eV. A separate seven-image climbing-image calculation recovered the same migration energy to within 0.000001 eV. The saddle has exactly one negative mode in this cell. Releasing it in opposite directions leads to the two expected vacancy states.

**Two improvements have different scopes.** Pairing distant displacements works because the interactions have a known finite range. The eight-sector calculation is a finite Fourier transform over three commuting reflections, followed by a matrix sign and determinant calculation. For the copper case the latter reduced median time from 30.73 to 4.54 seconds against our dense determinant baseline. The two measurements use different input stencils. They cannot be multiplied into an overall speedup. [Timing boundaries, negative results and implementation](vacancy/).

**The lithium result is about reproducibility.** Joining the archived component calculations gives 343.343, 216.638 and 455.574 meV against approximately 343, 216 and 455 meV in the paper. A three-image screen reverses four of 25 same-composition comparisons among the 11 component hops in the two published multihop routes. On one route, using the known hop boundaries improved average reconstruction error while missing a peak by 30.558 meV. [See the competing grids and the shared-image control](titanate/). We reanalyzed deposited VASP outputs without rerunning DFT.

## The boundary of the claim

* We have a **computational improvement at matched numerical output** on specific periodic, short-range models. These are comparisons with our implementations of standard workflows. The original papers did not report the timings we compare.
* Nickel’s frequency factor varies by over 100-fold across the displacement sweep even though the solvers agree with each other. We would withhold a rate prediction. A separate [shear comparison](vacancy/response/) reproduces the hydrostatic slope but leaves an off-diagonal discrepancy open.
* The [GLN translation work](../materials/fourier.md) motivated tracking how a field changes under a group action. The [VIF comparison](../energy/vif/) motivated checking signs and admissibility before trusting a reduction. The finite-group decomposition, locality test and rank-one inertia check below use established linear algebra and atomistic methods. Neither upstream theorem implies an EAM cutoff or a lithium barrier. We make no priority claim.

## What this changes for Lupine

For short-range models, test the support and symmetry conditions before scheduling a force calculation. For lithium paths, verify shared endpoint identities and retain the raw energy reference before ranking. For rates, require stability across force displacements as well as the right saddle index.

The next experiment for electronic structure is to move two distant sites together and **measure the interaction residual**. For a pair of perturbations $u,v$ compute $F(x+u+v)-F(x+u)-F(x+v)+F(x)$. Measure its size versus separation and electronic state on unseen structures. A small mixed residual alone cannot separate two overlapping linear responses. Test leakage outside the proposed support regions as well. Until both errors can be controlled at the required tolerance, evaluate the probes individually.

Prepared for independent review. Original papers, software and data remain credited to their authors. No endorsement or affiliation is implied.
