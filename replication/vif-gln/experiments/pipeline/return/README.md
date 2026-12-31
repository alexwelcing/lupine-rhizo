# Fewer force evaluations for a copper vacancy prefactor

**Lupine Science · Rhizo · Methods draft for independent review**

[Four-page paper](Copper.pdf) · [Reproduce the calculation](REPLAY.md) · [Original accuracy miss](../) · [Call-count proof](certificate/) · [Sixteen timing pairs](data/trials.json) · [Scored results](results.json)

**A disjoint pairing of atomic displacements cut force evaluations by 48.4% and 45.9% in two copper cells.** Both timed calculations reproduced the Vineyard prefactor obtained by displacing every coordinate separately. The larger error was 2.72 × 10⁻¹⁰ relative or less, compared with a limit of 10⁻⁷. The comparison starts at stationary coordinates and ends with the harmonic frequency factor for one vacancy hop.

The earlier [Cu6 experiment](../PROTOCOL.md) missed its accuracy criterion against a rounded archive. Here we kept the original methods and thresholds, specified a [separate full-precision reference](PROTOCOL.md) and included Cu7, a new size. The archive miss remains part of the record. The new calculation tests one independent numerical route within the same model. Replication by another group remains open.

## The two results to keep separate

| Periodic fcc cell | Atoms after vacancy | Sequential calls | Packed calls | Median wall time | Ratio | Paired wins |
|---|---:|---:|---:|---:|---:|---:|
| Cu6, 6³ conventional cells | 863 | 924 | **477** | 4.564 → 2.836 s | **1.61×** | 8/8 |
| Cu7, 7³ conventional cells | 1,371 | 1,428 | **772** | 11.722 → 7.822 s | **1.50×** | 8/8 |

**Measured timing.** Both arms already exploit the full set of allowed signed Cartesian symmetries for collecting forces. The first performs one call per seed and uses unblocked Cholesky with Lanczos. The second packs disjoint probe responses and analyzes eight reflection sectors using representative rows and Lanczos. Both include two reference force evaluations, planning, all displaced calls, recovery, translation treatment, the sign check, the unstable mode and the final ratio. Each starts with new calculators. The clock excludes calculator creation, loading coordinates, relaxation, finding the saddle, generating the direct reference and I/O. The [earlier four-arm test](../) separates the stages on Cu6.

**Geometric optimum.** The tested 477 calls already attain the Cu6 minimum within this specified class. A separate, [untimed Cu7 calculation](MATCHING.md) reached **716 calls** and recovered the direct prefactor within 1.38 × 10⁻¹⁰ relative. It saved 56 more calls than the timed schedule. The 1.50× timing belongs to 772 calls. No clock result is assigned to 716.

## Why a minimum can be proved

The [Mishin embedded-atom potential](https://doi.org/10.1103/PhysRevB.63.224106) has finite support. For each displaced site we bound where a force could change by all sites within two neighbor steps, with room for cutoff crossings. We may rotate a signed probe to any symmetry-equivalent atom. Two probes can share a calculation if these masks are disjoint. Subtract one reference force vector, read each mask separately and undo the symmetry operation. This keeps nonlinear responses intact.

In a graph whose edges join compatible sites, there are **no triangles** on any of the four configurations. Every call can therefore carry at most two probes. If $m$ is the number of signed seeds and $u$ cannot pair at any allowed location, the number of displaced calculations is at least

$$
u+\left\lceil (m-u)/2\right\rceil.
$$

The [independent verifier](certificate/verify.py) derives masks and orbits from the coordinates, checks every allowed image and verifies explicit schedules meeting the lower bounds. Cu6 requires at least 84 and 391 displaced calls. Cu7 requires 126 and 588. Add one reference for each state. Other stencils, overlapping codes, automatic differentiation and analytic Hessians are outside this class. [Curtis, Powell and Reid](https://doi.org/10.1093/imamat/13.1.117) established the broader idea of grouping structurally independent differences.

## Independent Cartesian reference

We used the same Cu01 force model, 3.615 Å lattice parameter and 0.001 Å Cartesian displacement for all methods. The [reference generator](direct.py) evaluates both signs from a fresh copy of each structure and stores every raw centered column. No masks, inferred columns or point group enter this step. After checking the raw differences we symmetrize, remove only translations with a Helmert basis and diagonalize every remaining mode. The four direct matrices contain **47,239,380** scalar entries. See the [raw data](https://github.com/alexwelcing/lupine-rhizo/tree/research/vif-gln-correspondence/replication/copper-direct) and the [second implementation](AUDIT.md).

For positive stiffness eigenvalues $\lambda$ in eV/Å², define $S=\sum_{\lambda>0}\log \lambda$. With a common mass $m$ the [Vineyard factor](https://doi.org/10.1016/0022-3697%2857%2990059-8) is

$$
\nu=\frac{1}{2\pi}\sqrt{\frac{1\,\mathrm{eV}}{m\,\mathrm{Å}^2}}\,
\exp\left(\frac{S_{\rm minimum}-S_{\rm saddle}}{2}\right).
$$

The direct route converts each positive mode to cycles per picosecond before summing its logarithm. The timed methods use the difference of log stiffness products. Zero negative modes at the minimum and one at the saddle are required. Both cells passed. The closest nontranslation eigenvalue to zero in each pair had magnitude 0.27725 and 0.20751 eV/Å², respectively.

| Reference or largest error over both timed methods | Cu6 | Cu7 | Required |
|---|---:|---:|---:|
| Direct calls for the pair | 10,356 | 16,452 | Every sign and axis |
| Direct prefactor (THz) | 4.307150168 | 4.319699448 | Reference |
| Signed change vs sequential (eV/Å) | 1.76 × 10⁻¹⁴ | 1.67 × 10⁻¹⁴ | ≤ 10⁻⁸ |
| Raw Hessian vs direct (eV/Å²) | 1.32 × 10⁻¹¹ | 1.54 × 10⁻¹¹ | ≤ 10⁻⁵ |
| Positive log sum, absolute | 6.02 × 10⁻¹⁰ | 1.84 × 10⁻⁹ | ≤ 10⁻⁶ |
| Prefactor, relative | 5.02 × 10⁻¹¹ | 2.71 × 10⁻¹⁰ | ≤ 10⁻⁷ |

**The old miss is reproducible.** Rounding the Cu6 sequential force changes to the original 10⁻¹¹ eV/Å grid recovers every archived integer. The resulting factor differs from the direct value by 1.093 × 10⁻⁷ relative. The same operation changes Cu7 by 2.885 × 10⁻⁸ relative to direct, in the opposite direction. A file can reproduce an archived calculation exactly while lacking the precision to decide whether a derived quantity meets its tolerance.

## Scope of a paper

[Ball, Alexander and Schuh](https://doi.org/10.1088/1361-651X/aa9587) supply a published copper vacancy comparison. Our [earlier 8³ reproduction](../../../benchmarks/vacancy/) checked formation and migration energies. The present Cu6 and Cu7 comparison asks a numerical question. Their frequencies and timings are measurements from this study. At Cu7 both [unconstrained downhill releases](path/) reach the intended opposite vacancy configurations, and the calculated migration energy is 0.688570 eV. The [Cu6 connectivity evidence](../../../benchmarks/vacancy/downhill.md) predates the new comparison.

The cell-size difference in the factors is much larger than the solver errors. Stencil bias, the embedded-atom potential, anharmonicity and finite-size effects all limit physical interpretation. We do not infer a new migration mechanism, experimental rate, universal speedup or superiority over every differentiation method.

For the GLN/VIF discussion, the concrete issue is which discarded information can affect an observable. Character orthogonality enables the sector calculation. Finite interaction support enables the call-count proof. Rounding can perturb a product even after every individual response looks accurate. The upstream formalizations motivated this line of inquiry. The present evidence comes from the geometric proof and numerical comparisons.

**Independent review request.** Challenge the mask definition and try to invalidate the lower bound under the stated operations. Rebuild the direct spectrum from the unprojected matrices, then regenerate the forces with the pinned model. Report numerical discrepancies separately from timing differences on another computer.
