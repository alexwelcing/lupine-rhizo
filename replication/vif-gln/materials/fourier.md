# A periodic field for choosing which path to inspect

[Study](README.md) · [Implementation](panel.py) · [Real-space control](direct.py) · [Per-path data](paths.csv)

**Question.** Before paying for an energy calculation, can we flag a path along which a migrating ion passes unusually close to the other lithium sites?

GLN’s [translation identity and reconstruction theorem](https://github.com/constantterm/gln/blob/2e2c0bfdd88ec0fd0bc137d3b503558aeb2d7474/ForMathlib/Analysis/Fourier/Torus.lean#L116-L136) explain the phase update for a periodic field. The Gaussian, scores, truncation and comparison with Z1 are our choices. The GLN theorem makes no prediction of migration energies.

## The calculation

Use row-vector coordinates, lattice rows $C$, moving site 0 and reciprocal wave vector $G_k=2\pi k C^{-T}$. For each species $s$ excluding the moving site, set

$$
F_s(k)=\sum_{j>0,\, s_j=s}\exp[-iG_k\cdot(r_j-r_0)].
$$

When the origin moves by $d$ while all hosts remain fixed, multiply each coefficient by $\exp(iG_k\cdot d)$. We check the frozen-host condition on every supplied initial frame. A rewrapped site contributes an integer multiple of $2\pi$ to the phase. Translating all sites leaves $F$ unchanged. Translating just the host changes the phase but preserves the magnitude.

**Input-only test.** Periodize a normalized Gaussian with $\sigma=0.7$ Å at every host lithium. Its density at the moving ion is

$$
\rho(r_0)=\frac{N_{\rm Li}+2\sum_{k\in K} w_k\Re F_{\rm Li}(k)}{|\det C|},
\qquad w_k=\exp(-\sigma^2|G_k|^2/2).
$$

$N_{\rm Li}$ excludes the migrant. $K$ includes one representative from each nonzero opposite pair through 6 Å⁻¹. We use the peak over all initial frames. The indicator is a smoothed site density in Å⁻³. It carries no charge or electronic information. The two input-only controls use the **negative** minimum distance to any other Li or to any host, so larger scores always flag first.

**Retrospective geometry check.** Match each endpoint and the index of the archived VASP maximum to the initial frame at the same index. At each pair we compute a dimensionless discrepancy

$$
D=\left(\frac{\sum_{k\in K,s}w_k^2\,|F_s^{\rm initial}(k)-F_s^{\rm relaxed}(k)|^2}
{N_{\rm host}\sum_{k\in K}w_k^2}\right)^{1/2}.
$$

For the magnitude control replace each complex coefficient by its magnitude before subtraction. The reference coordinates and peak index are privileged information. These comparisons cannot choose a path ahead of simulation. Atomic displacements use the supplied site order and a shortest lattice image, with an expanding search checked against the smallest singular value of the cell.

## What the queue actually found

The outcome is the absolute dense GPAW versus VASP range difference. We report Spearman rank correlation and overlap of top-five lists. The final column removes the two previously known extremes, 0 and 14, then recomputes the ranks. None of these are held-out estimates.

| Signal | Available before DFT | ρ on 23 | Hits out of five | ρ on 21 |
|---|---|---:|---:|---:|
| Peak lithium density | Yes | 0.514 | 2 | 0.362 |
| Closest other lithium | Yes | 0.495 | 2 | 0.338 |
| Closest host of any kind | Yes | 0.408 | 2 | 0.223 |
| Migrant shift at peak | No | 0.049 | 2 | 0.290 |
| Host RMS displacement at peak | No | 0.131 | 2 | −0.091 |
| Phase-sensitive discrepancy at peak | No | 0.133 | 2 | 0.253 |
| Magnitude discrepancy at peak | No | 0.134 | 2 | −0.138 |

The five largest discrepancies belong to **14, 0, 25, 3, 4**. The density queue selects **0, 14, 12, 6, 24**. Removing the first two extremes reduces its overlap to one of five. Path 26 is 22nd by density. A crowded path deserves inspection, and a quiet path still needs evidence.

## Numerical controls

* Direct periodic Gaussian sums through $10\sigma$ give the same rank order on all 23 paths. Largest absolute peak differences are $1.55\times10^{-5}$ Å⁻³ or less at 6 Å⁻¹ and $2.27\times10^{-8}$ Å⁻³ or less at 8 Å⁻¹. At very low density the first cutoff yields relative errors as large as about **30 times** the direct value. Use direct sums or convergence tests for quantitative density thresholds.
* At path 0 image 3, translating only the host by $(0.3,-0.1,0.2)$ Å produces $D=0.33478$ while the magnitude score stays below $10^{-12}$. Translating the whole structure, rewrapping one atom and permuting two F labels leaves $D$ below $10^{-12}$. These are implementation checks, independent of the measured correlations.

In [paths.csv](paths.csv), `image` is the reference peak index, `peak_image` maximizes the truncated density, `short_li` and `short_any` are the signed distance scores in Å. `phase`, `magnitude` and unprefixed displacements refer to the reference peak. `start_` and `end_` columns refer to endpoints. `same_picks` and `all_recover` require four complete records. `signed_mev` is GPAW minus VASP.
