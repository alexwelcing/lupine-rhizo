# When a distant ion changes the force

[Experiment index](../) · [Initial test](PROTOCOL.md) · [Diagnosis](KERNEL.md) · [Second geometry](TRANSFER.md) · [Implementation](split.py) · [Tail estimate](tail.py)

**A near-zero mixed response can hide a large missing force.** In a synthetic NaCl-type point-charge cell, moving two separated sites together gave a mixed residual of just $4.67\times10^{-11}$ eV/Å. Moving the first site alone changed a force outside the proposed local support by $1.02\times10^{-4}$ eV/Å. A scheduler relying on additivity alone would miss a physically important part of this operator.

We tried to separate a known nonlocal interaction analytically. The first comparison **failed**. A second comparison isolated a difference between two ways of evaluating the real-space force. With a matched formula the revised calculation transferred to a different cell with a different charge pattern and three missing ions.

These are deliberately incomplete point-charge models. Neither includes the repulsion needed for a physical crystal. No material stability, rate, electronic response or timing claim follows.

## First comparison and diagnosis

The first cell has 216 sites, alternating charges ±1 and independent positional offsets. Its side is 16.92 Å. The real cutoff is 7.8 Å and the Ewald split is 0.42 Å⁻¹. We set the splitting parameter and reciprocal limits explicitly in [LAMMPS](https://docs.lammps.org/kspace_modify.html). The nominal solver precision does not provide an error guarantee with those overrides. All comparisons use direct ±0.001 Å centered force differences. No symmetrization, sum rule or fitted energy enters the reference.

| Test on the same 419,904 entries | Largest component error in eV/Å² |
|---|---:|
| No reciprocal contribution | 0.731345 |
| Reciprocal force with its sign reversed | 1.462693 |
| SciPy erfc, reciprocal integer radius 4 | 0.048140 |
| Same, radius 8 | 1.315 × 10⁻⁵ |
| Same, radius 12 | 2.263 × 10⁻⁶ |
| **Same, radius 15 · initial test** | **2.263 × 10⁻⁶** |
| Same, radius 16 | 2.263 × 10⁻⁶ |
| Matched real kernel, radius 15 · follow-up | 2.570 × 10⁻¹² |

The error stopped decreasing above radius 12. The planned tolerance was $10^{-6}$ eV/Å². Three independent evaluations from complete complex structure factors agreed with the reciprocal formula within $2.62\times10^{-13}$ eV/Å². This suggested looking at the real term.

The pinned [LAMMPS pair calculation](https://github.com/lammps/lammps/blob/stable_22Jul2025_update4/src/KSPACE/pair_coul_long.cpp#L115-L124) uses a [polynomial approximation and rounded derivative factor](https://github.com/lammps/lammps/blob/stable_22Jul2025_update4/src/ewald_const.h#L19-L25). SciPy evaluates the complementary error function directly. Using a more accurate special function can reduce agreement with a reference implementation.

After recording the [diagnostic plan](KERNEL.md), we generated every column again with `kspace_modify compute no`. The real-space discrepancy alone was $2.263\times10^{-6}$ with SciPy and $2.665\times10^{-12}$ with the LAMMPS formula. Subtracting the short-range reference from the full reference left a reciprocal discrepancy of $9.40\times10^{-13}$ or less. This isolates the mismatch without adjusting the target. Agreement with LAMMPS is a test of implementation equivalence.

## What the phase update computes

The [GLN translation identity](https://github.com/constantterm/gln/blob/2e2c0bfdd88ec0fd0bc137d3b503558aeb2d7474/ForMathlib/Analysis/Fourier/Torus.lean#L116-L136) motivated separating the effect of moving one term in a periodic sum. The electrostatics below uses ordinary [Ewald summation](https://doi.org/10.1002/andp.19213690304). Our derivation applies to a three-dimensional periodic cube of length $L$ with neutral fixed charges, no surface correction and no exclusions.

Let $G=2\pi n/L$, $V=L^3$, $k_e=14.399645$ in the engine's metal units and $\alpha$ the fixed splitting parameter. For an ion $j$ displaced along coordinate $d$, only its term in the complex structure factor changes. The centered difference of its phase gives $\sin(hG_d)/h$. For output component $a$ on ion $i\ne j$, the negative centered force derivative is

$$
H^{\mathrm{rec},h}_{ia,jd}
=\frac{4\pi k_e q_i q_j}{V}
\sum_{G\ne0}
e^{-|G|^2/(4\alpha^2)}
\frac{G_a\sin(hG_d)}{h|G|^2}
\cos\!\big(G\cdot(x_i-x_j)\big).
$$

The same-site component is the negative sum over $j\ne i$. Each pair depends on a coordinate difference, so exchanging which endpoint moves exactly reverses its centered change. The code evaluates one vector from each opposite pair with twice the weight and uses cosine differences to assemble dense blocks. The independent check evaluates both signs of every reciprocal vector and recomputes the full force twice.

For the real part only, the screened pair contribution vanishes outside the specified cutoff. Two moves are eligible together if they cannot share a pair. The one-hop force masks can overlap for distinct colors. This is a weaker input conflict than for [many-body site energies](../coded/). On the first cell the real operator took 444 local force evaluations for the columns. The full reference used 1,296 evaluations for the columns plus four diagnostic probes. The reciprocal matrix is extra work and still dense. These counts do not compare runtime.

## Choosing a cutoff before seeing the next result

For a reciprocal sphere of integer radius $R$, $|\sin z|\le |z|$ bounds the magnitude of the directional factor by one. Put $b=(\pi/(\alpha L))^2$. A bound covering the diagonal as well as every off-site entry is

$$
B_R=\frac{4\pi k_e}{V}\max_i\left(|q_i|\sum_{j\ne i}|q_j|\right)
\sum_{\|n\|_2>R} e^{-b\|n\|_2^2}.
$$

We upper-bound the final sum by enumerating the part inside the cube $[-M,M]^3$, $M=22$, then adding

$$
3\sqrt{\pi/b}\,\mathrm{erfc}(M\sqrt b)\left(1+\sqrt{\pi/b}\right)^2 .
$$

Outside the cube at least one coordinate exceeds $M$ in magnitude. Bound its two decreasing tails by integrals, bound the two other full one-dimensional sums by one plus their Gaussian integrals, and add the three possibilities. This intentionally overcounts corners.

This inequality controls only **reciprocal truncation** with exact arithmetic, fixed charges and the given split. Floating-point evaluation of the bound uses ordinary doubles. It provides no interval guarantee for numerical roundoff, the real cutoff, the approximate kernel, a self-consistent density or a change of model.

### Second geometry

We froze the [transfer rule](TRANSFER.md) after the kernel diagnosis. From a fluorite-type 96-site cell we removed a charge +2 and two charges −1. We changed the side to 10.92 Å, split to 0.61 Å⁻¹, real cutoff to 5.25 Å, degree of disorder and random seed. The algorithm chooses the smallest integer radius at most 16 with the computed bound below $10^{-8}$ eV/Å². If none qualifies, it declines. A $10^{-100}$ request checks this behavior.

| Check on the 93 remaining sites | eV/Å² |
|---|---:|
| Tail bound at radius 11 | 2.147 × 10⁻⁸ |
| **Tail bound at radius 12, selected** | **1.651 × 10⁻¹⁰** |
| Computed reciprocal change from radius 12 to 16 | 9.721 × 10⁻¹³ |
| Real part against LAMMPS | 1.716 × 10⁻¹² |
| Reciprocal part against full minus real reference | 2.556 × 10⁻¹¹ |
| **Total, maximum over 77,841 entries** | **2.556 × 10⁻¹¹** |
| Same with SciPy erfc | 2.640 × 10⁻⁶ |
| Same with matched real part and radius 4 | 0.91485 |

The radius is a bound on the Euclidean norm of the integer vector. A sphere of radius 12 contains many distinct wave-vector lengths. The transfer passes its separate test. It cannot retroactively change the first decision.

## Reproduce

Run `python -B verify.py` with NumPy and SciPy to rebuild both split operators from geometry and compare them with every saved reference column. This checks both controls and the analytical tail selection. To repeat the independent simulations use the [same Linux environment](../coded/README.md#reproduce) with the pinned LAMMPS wheel, starting here.

```sh
work=$(mktemp -d)
python -B reference.py "$work/reference.npz"
python -B reference.py --local "$work/local.npz"
python -B reference.py --transfer "$work/transfer.npz"
python -B reference.py --transfer --local "$work/transfer-local.npz"
python -B verify.py "$work/reference.npz" "$work/local.npz"
```

Each archive contains its full centered matrix, the separated pair and the four diagnostic forces. Both transfer archives are read from the same directory as the first reference. The archive and solver share cell generation. The LAMMPS full-force code does no character projection.
