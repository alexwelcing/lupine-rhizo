# Why the nickel harmonic product collapses

[Original vacancy study](../../benchmarks/vacancy/README.md) · [Original spectral calculation](../../benchmarks/vacancy/harmonic.md) · [Numerical records](data/observations.json) · [Offline audit](verify.py)

**Keep the Ni vacancy prefactor out of a physical rate model.** An independently differentiated embedded-atom model reproduces the tiny number. The effect survives a second interpolant, changes dramatically with box size and strain, and weakens when a narrow contribution to the stiffness of near-neighbor bonds is removed. The same calculation with a second Ni potential behaves very differently.

The practical result is a diagnostic for simulations. A saddle can have the expected energy and number of unstable directions while many small frequency shifts make its harmonic product unreliable. For such cases check volume sensitivity, cell size and another potential before inferring kinetics.

## A prediction that could have failed

The Mishin Ni first-neighbor distance at lattice parameter 3.52 Å is 2.489016 Å. At that distance the **slope of the radial stiffness** differs sharply on the two sides. A population of slightly shortened bonds stiffens more than equally stretched bonds soften. The saddle broadens this population. If that asymmetry matters, moving the average neighbor separation in either direction should reduce the unusually strong suppression.

The table uses the original, unmodified models. At each strain we changed all three box lengths by the stated fraction and relaxed the vacancy and hop midpoint again. Each 4 × 4 × 4 cell has 255 atoms. Both models use 58.71 u. The two zero-strain lattice parameters differ, so we also tested both models at identical box lengths.

| Linear strain | Mishin Ni barrier (eV) | Mishin Ni factor (THz) | Mendelev Ni barrier (eV) | Mendelev Ni factor (THz) |
|---:|---:|---:|---:|---:|
| −1.0% | 1.35607 | 21.926 | 1.02010 | 8.572 |
| −0.5% | 1.32096 | 0.10545 | 1.02399 | 5.714 |
| 0 | 1.29290 | 9.284 × 10⁻⁸ | 1.03637 | 4.828 |
| +0.5% | 1.28016 | 0.021134 | 1.05214 | 5.988 |
| +1.0% | 1.27012 | 0.76293 | 1.04603 | 5.321 |

At a shared lattice parameter of 3.520000 Å, Mishin and Mendelev give 9.284 × 10⁻⁸ and 4.926 THz respectively. At 3.518121 Å they give 1.799 × 10⁻⁷ and 4.828 THz. The lattice mismatch between nominal models is insufficient to explain the difference.

Strain changes all the interactions and the relaxed configurations. This result supports a more specific test of the proposed mechanism. It does not isolate it.

## Which curvatures move the result?

For a single element write the energy in terms of the embedding function $F$, density contribution $f$ and pair interaction $\phi$,

$$
 E=\sum_i F(\rho_i)+\sum_{i<j}\phi(r_{ij}),\qquad
 \rho_i=\sum_{j\ne i}f(r_{ij}).
$$

At a particular configuration fix $s_{ij}=F'(\rho_i)+F'(\rho_j)$. For a bond along unit vector $u$, the radial coefficient is $K(r)=\phi''(r)+s_{ij}f''(r)$, and the tangential coefficient is $T(r)=[\phi'(r)+s_{ij}f'(r)]/r$. Assemble $Kuu^T+T(I-uu^T)$ on the differences of Cartesian displacements. Add the density term $D^T\operatorname{diag}(F'')D$, where $D=\partial\rho/\partial x$. [The implementation](analytic.py) computes all three contributions. Combined $K$ is invariant under the linear EAM gauge change $F\mapsto F+c\rho$, $\phi\mapsto\phi-2cf$ of the interpolated functions.

Use the ideal first-neighbor distance $r_0=a/\sqrt{2}$. In the perfect crystal, measure one-sided secant slopes of $K$ over 0.01 Å. In each relaxed configuration measure the RMS bond offset from $r_0$ for pairs with $\operatorname{round}(2r^2/a^2)=1$.

| Model | Short side (eV/Å³) | Long side (eV/Å³) | RMS at minimum (Å) | RMS at saddle (Å) |
|---|---:|---:|---:|---:|
| Mishin Ni | −42.18 | −6.69 | 0.00262 | 0.01945 |
| Mendelev Ni | −8.13 | −7.05 | 0.00348 | 0.02038 |
| Mishin Cu | −10.85 | −10.39 | 0.00515 | 0.02041 |
| Mishin Al | −3.31 | −3.31 | 0.00982 | 0.02289 |

### A deliberately artificial intervention

For $|r-r_0|<w$ replace $K(r)$ in both Hessians by

$$
 K(r_0)+\tfrac12[K(r)-K(2r_0-r)].
$$

Hold $s_{ij}$ fixed at its actual value on that bond. This keeps the odd part about $r_0$ and removes the change even in $r-r_0$. Leave the tangential and density terms intact. Recheck the number of unstable modes. The control need not be a Hessian of any consistent force field. **These are ratios of diagnostic products to the original product. They have no direct physical interpretation as rates.**

| Half width (Å) | Mishin Ni | Mendelev Ni | Mishin Cu | Mishin Al |
|---:|---:|---:|---:|---:|
| 0.005 | 1.8561 | 1.0129 | 1.0025 | 0.99875 |
| 0.010 | 177.74 | 1.1203 | 1.0497 | 0.99927 |
| 0.020 | 31,988 | 1.2669 | 1.2258 | 1.0038 |
| 0.040 | 6.3135e+06 | 2.2518 | 1.5489 | 1.0021 |
| 0.080 | 1.6998e+08 | 4.0668 | 2.4195 | 1.022 |

A broad window affects several models. The large differential response already at narrow widths makes the Mishin Ni first-shell asymmetry a strong candidate for the suppression. These comparisons do not identify which feature of the original fit produced it.

## How a modest change accumulates

Drop the three uniform translations by an orthonormal complement and solve the real symmetric eigenproblem directly. In eV/Å² units the Ni minimum has 762 positive curvatures. The saddle has 761 positive curvatures and one at −3.308525. For a comparison of equal-length sorted lists, set aside the lowest minimum curvature and pair the rest with the positive saddle curvatures in ascending order. **742 of 761** saddle values are higher. The low, middle and high thirds contribute −2.848, −5.831 and −8.282 to half the log product ratio. Adding +0.056 from the extra minimum mode gives −16.906. The rank pairing is a bookkeeping choice and does not follow eigenvectors between states.

The site diagnostic assigns each positive mode’s half log curvature to sites in proportion to the squared amplitudes of its normalized eigenvector. At 252 of 255 sites the minimum contribution minus the saddle contribution is negative. The migrating atom has a positive contribution of +0.526. These numbers depend on the specified curvature units. They are a decomposition of the spectral sum, without a claim of local entropy.

### The barrier stabilizes much earlier than the product

| Mishin Ni cell | Atoms | Barrier (eV) | Harmonic factor (THz) | Higher saddle ranks |
|---|---:|---:|---:|---:|
| 4³ | 255 | 1.292903 | 9.284 × 10⁻⁸ | 742 / 761 |
| 5³ | 499 | 1.291099 | 1.692 × 10⁻⁹ | 1,465 / 1,493 |
| 6³ | 863 | 1.290311 | 9.506 × 10⁻¹¹ | 2,543 / 2,585 |

A barrier change of only 2.59 meV accompanies a **977-fold decrease** in the product from 4³ to 6³. Three sizes do not establish a limiting value or divergence. A larger-cell study would need to control the residual forces, elastic boundary conditions and long-range accumulation of small curvature shifts.

## What the independent calculation rules out

* A force difference at 0.00025 Å in the [previous study](../../benchmarks/vacancy/sensitivity.json) gave 9.24747 × 10⁻⁸ THz. Analytical differentiation gives 9.28370 × 10⁻⁸ THz, a difference of about 0.4%. The 0.001 Å result was 1.00996 × 10⁻⁷ THz. Finite differencing matters but cannot explain the scale.
* The [LAMMPS interpolant](https://github.com/lammps/lammps/blob/stable_22Jul2025_update4/src/MANYBODY/pair_eam.cpp#L848-L875) uses cubic pieces with shared first derivatives. We evaluate these independently with Hermite splines. A twice continuously differentiable cubic spline on the same table at the same coordinates gives 9.13172 × 10⁻⁸ THz. This is a fixed-coordinate sensitivity check. There was no relaxation under that alternative interpolant.
* Per positive Cartesian eigenvalue $\lambda$, the cyclic frequency in THz is $10^{-12}\sqrt{\lambda\,e\,10^{20}/(m\,u)}/(2\pi)$, with $e$ in J/eV, $m$ the numerical mass in u and $u$ in kg. [Vineyard’s factor](https://doi.org/10.1016/0022-3697%2857%2990059-8) divides the minimum product by the positive saddle product. One conversion factor survives. The audit repeats the conversion per mode with SciPy constants. It uses log sums to avoid overflow.
* No character decomposition, GLN routines, VIF inequalities or symmetry compression enter this derivative and spectral calculation. We reuse symmetry-constrained coordinates and relaxation code. Agreement with the previous force calculation checks this case independently of its spectral reductions. It establishes no GLN or VIF speedup or physical accuracy guarantee.

## Reproduce and challenge the result

Run from this directory with Python, NumPy and SciPy. The first command is standalone. The second also checks the earlier inputs against the adjacent benchmark.

```sh
python verify.py
python verify.py --baseline ../../benchmarks/vacancy
```

The audit verifies file hashes, dimensions, bond offsets, sign counts, site sums, frequency conversion, comparison with the shortest original stencil and the recorded independent force-column residuals. It exercises the analytical kernel on a periodic polynomial EAM with a complex-step derivative and a linear gauge change. It cannot reconstruct a potential from the saved spectra.

To generate fresh evidence use the [pinned environment](../../benchmarks/vacancy/requirements.txt) and one MPI rank. The optional fetch uses four checksum-verified files from the [pinned Rhizo tree](https://github.com/alexwelcing/lupine-rhizo/tree/253a461e39fb82b5a3191298799ef0fd2ddc25b2/distill/lammps_runs). Omit it when using a local table root. Supply a new output directory.

```sh
export OMP_NUM_THREADS=1 OPENBLAS_NUM_THREADS=1 MKL_NUM_THREADS=1
python experiment.py tables rerun --fetch
python verify.py --data rerun --baseline ../../benchmarks/vacancy
```

[The driver](experiment.py) uses the archived 255-atom Cu, Al and Mishin Ni states. Other cases use the same fixed-box relaxation of a vacancy and a midpoint symmetric about the [110] hop. The single-species Mendelev Finnis–Sinclair file reduces to the same density layout as a single-element alloy table. Relaxation uses the existing alloy reader and direct validation explicitly switches to the LAMMPS Finnis–Sinclair reader. We did not verify downhill endpoints or competing pathways for the additional cells.

**Numerical acceptance criteria.** The audit thresholds were set after examining the first results. They are regression checks. They require componentwise force residuals below 5 × 10⁻⁵ eV/Å, agreement with LAMMPS to 10⁻⁸ eV in total energy and 10⁻⁹ eV/Å in forces, and absolute curvature discrepancies below 5 × 10⁻⁵ eV/Å². We used direct centered differences with a displacement of 2 × 10⁻⁶ Å for every Cartesian coordinate of both nominal Mishin Ni4 states. For each of 30 other states we tested nine columns, zero-based indices 0–2, 12–14, the middle column and the last two. The largest discrepancy across 1,800 columns was 1.002 × 10⁻⁵ eV/Å².

The 40 pairs of projected spectra each require zero negative curvatures at the minimum and one at the saddle with every nontranslation magnitude above 10⁻⁶ eV/Å². The shortest original stencils for Cu, Al and Ni must agree within 1% in the factor and 0.01 in each half log product. These checks apply to the recorded inputs and measured residuals. They provide no experimental error bars.

The compressed archive contains coordinates, eigenvalues, site sums and per-column errors. JSON keys ending in a signed number denote linear strain in parts per thousand. Keys ending in `_swap` use the other model’s nominal lattice constant. `raw`, `smooth` and `width…` identify the unmodified model, fixed-coordinate interpolation control and artificial stiffness perturbations.

**Study sequence.** The [initial plan](PROTOCOL.md) follows the earlier withheld result. Inspection of the pair term prompted the [gauge and strain tests](FOLLOWUP.md). We then added [matched boxes and a third cell](VOLUME.md). These local records document exploration. They provide no external timestamp or prospective evidence of transfer to new materials.

**Primary sources.** [Mishin et al. on Ni and Al](https://doi.org/10.1103/PhysRevB.59.3393) · [Mishin et al. on Cu](https://doi.org/10.1103/PhysRevB.63.224106) · [Mendelev et al. on Ni](https://doi.org/10.1080/14786435.2012.712220) · [NIST secondary Ni table](https://www.ctcms.nist.gov/potentials/Download/2012--Mendelev-M-I-Kramer-M-J-Hao-S-G-et-al--Ni/1/Ni1_Mendelev_2012.eam.fs).
