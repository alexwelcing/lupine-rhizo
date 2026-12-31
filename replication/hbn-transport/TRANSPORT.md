# Heat flow at exactly half enrichment

[Design checkpoint](DESIGN.md) · [Sampling checkpoint](SAMPLING.md) · [Later controls](CONTACTS.md) · [Results by run](runs.csv) · [All contrasts](transport.json) · [Independent audit](INDEPENDENT.md)

## What changes across a comparison?

We change boron masses alone. Nitrogen has fixed mass 14.0067 u. Every run has equal numbers of 10.012937 and 11.009305 u boron. The isotope variance is therefore identical. Perfect periodic order changes the unit cell. Random masses can redirect and reflect elastic waves even with harmonic forces. Nonlinear forces add interactions between modes. A difference between these two models tests the net effect of including anharmonicity, including changes in frequencies, energy redistribution and contacts. It cannot isolate an individual scattering rate.

Each seed block defines the random numbers for initial conditions and bath impulses by atom, independent of isotope assignment. The same standard normal variates produce different velocities through mass scaling. Another stream sets a common origin within the 4 × 4 tile and the random permutations. See [protocol.py](protocol.py). At each length we compare the following.

* **Ordered** averages the four full-sheet heat estimates for masks 507, 2034, 5100 and 37230 within each seed. Bit $4i+j$ sets the isotope in the oblique crystal frame before translation. The two pairs match all translated one-, two- and three-site counts within pair. Their four-site counts differ.
* **Random** uniformly permutes the exact heavy count across the whole finite sheet. Even this configuration repeats at the periodic simulation boundaries.
* **Damaged** starts from one parent, cycling through the four in order, three times each. Flip equal numbers of heavy and light sites chosen uniformly without replacement. The 32 × 8 and 64 × 8 sheets exchange 8 and 16 pairs respectively, misplacing 6.25% of B sites. Compare against that precise parent and against the random arm. This error model includes the reservoirs.
* **Matched** keeps each isotope inside the two baths fixed to the cycling parent. It permutes all remaining boron masses together. **Tile** draws a fresh eight-heavy pattern uniformly from all 12,870 labelled cells and repeats it at the same lattice period. These two controls were added after seeing the first length. They reuse the same random baselines.

## Dynamics and geometry

[The engine](sheet.cpp) evaluates the analytic gradient of [Kinaci et al.](https://doi.org/10.1103/PhysRevB.86.115410) Tersoff bond-order energy in the fixed three-neighbor regime. The [derivative and scattering study](SCATTERING.md) specifies the local energy. The harmonic twin symmetrizes the local Hessian from central gradient differences with displacement $10^{-5}$ Å. The reference lattice has zero net atomic forces by symmetry. Lattice stress at this fixed spacing need not vanish.

In-plane periods are $n_x a$ and $W=n_y \sqrt{3}a/2$ for $a=2.504$ Å. A boron atom sits at $(i-j/2,\sqrt{3}j/2)a$ and its nitrogen partner is $a/\sqrt{3}$ above it in the y direction. Vertical wrapping shifts the lattice index by half the row count. There are $2n_xn_y$ atoms, 512 or 1,024 here. All atoms may move out of plane. There is no substrate, edge scattering, barostat, chemical defect or isotope-dependent force constant. Two strips of four columns are separated by $L=n_xa/2$. Each strip is 1.0016 nm wide. The quoted lengths are center separations. At 4.0064 nm the unthermostatted gap is only 3.0048 nm. Width is 1.735 nm or 3.470 nm in the wide control.

Initial velocities follow a Maxwell draw, with center-of-mass motion removed and energy scaled to 300 K for $3N-3$ degrees of freedom. We use BAOAB splitting with an exact Ornstein–Uhlenbeck step in the two strips, damping time 60 fs. Each bath step changes the kinetic energy by a directly accumulated signed heat. The time step is 0.75 fs except in the 0.5 fs control. After 6 ps at 300 K, set the baths to 350 and 250 K, or 325 and 275 K in the weaker drive. Discard a further 12 ps. Observe 60 ps per run in twenty 3 ps blocks. The temperature profile samples $m v^2/(3k_B)$ every tenth step, with no local drift subtraction. Run halves are stability checks. They are correlated within a trajectory.

## Finite observable

For signed cumulative heats $Q_h>0$ and $Q_c<0$ in joules over production time $\tau$, define

$$
P=\frac{Q_h-Q_c}{4\tau},\qquad
G_W=\frac{P}{W(T_h-T_c)},\qquad
\kappa_{\mathrm{app}}=\frac{G_W L}{t},\qquad t=3.335\ \text{Å}.
$$

A factor of two averages the two reservoir estimates. A second factor of two divides the flux between two parallel periodic paths. $G_W$ in W m⁻¹ K⁻¹ is a one-path conductance per unit width. $\kappa_{\mathrm{app}}$ has the same units and depends on the conventional sheet thickness and the center spacing. Relative changes cancel both factors within a geometry. $T_h-T_c$ is the thermostat setpoint difference. Contact resistance, the thermalization length and any finite temperature bias all enter this estimate. Reporting an interior Fourier slope would require a demonstrably diffusive region. The [independent analysis](INDEPENDENT.md) tests a second denominator and contrasts the two resistances without any thickness assumption.

The [analysis](transport.py) keeps all runs. Each primary confidence interval on the absolute mean difference is a two-sided paired Student interval across twelve seeds. For percentages, take the log of each within-seed ratio, compute the interval there and apply $100(\exp(x)-1)$ to each endpoint and the mean. The result need not equal the percent difference between marginal means. The individual A and B comparisons each use 97.5% intervals at a given length to protect a two-test family. Other intervals are nominal 95% and secondary contrasts are exploratory. Reuse of a comparator makes contrasts dependent. No inference treats time samples, atoms or the four selected masks as independent replicates.

The primary decision requires positive lower limits on **absolute** differences at both lengths, positive mean differences in the half-drive and doubled-width controls, and the specified balance and strip-temperature checks by arm. It does not require every sensitivity interval to exclude zero. The eight-seed sensitivity arms cycle parents twice. The matched harmonic runs instead include all four parents for each of the first eight primary seeds. These are short empirical-model trajectories. None of the intervals cover uncertainty about force constants, boundary conditions, quantum occupation, experimental disorder or growth feasibility.
