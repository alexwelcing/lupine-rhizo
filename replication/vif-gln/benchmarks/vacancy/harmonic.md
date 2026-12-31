# Counting the unstable directions before computing a rate

**Follow-up.** [Stronger analysis comparator](../../experiments/spectral/). The [joint test](../../experiments/pipeline/) measured both stages together and identified a sensitivity to archived force precision. The original measurements below remain unchanged.

[Vacancy study](README.md) · [Curvature code](spectrum.py) · [Force records](responses/) · [Benchmark](timings.py) · [Timings](timings/)

A transition state needs precisely one downhill direction for this harmonic calculation. We use the [Vineyard prefactor](https://doi.org/10.1016/0022-3697%2857%2990059-8) as a test of a more demanding quantity than a sign count. Errors in many stiff modes can accumulate in a product even when the negative mode is identified correctly.

## Independent inputs for the analysis

Here we use the [Cartesian stencil](measure.py), separate from the diagonal Phonopy force-call benchmark. Direct centered differences at every site and axis give $H_{ij}=-[F_i(x+h e_j)-F_i(x-h e_j)]/(2h)$. We compare every entry to the reconstruction from signed Cartesian probe orbits. For Cu8 the largest difference is under $1.6\times10^{-11}$ eV/Å² before storage. We retain the independent Cartesian seed responses at $10^{-11}$ eV/Å resolution and the unrounded comparison diagnostics. The diagonal list and Cartesian list have different truncation errors.

Symmetrize the reconstructed Hessian. Let $P$ remove uniform translations. Use $PHP+(I-P)$ so the three rigid-body eigenvalues are replaced with ones that cancel in the determinant ratio. We check the raw acoustic sum residual and transpose mismatch before this correction. We use the same projected matrices for all timed methods.

For a monoatomic cell with mass $m$, write $\ell_x,\ell_y$ for the sums of log **positive** eigenvalues in eV/Å² for the minimum and saddle. The conventional frequency factor is

$$
\nu_*=\frac{1}{2\pi}\sqrt{\frac{1\,{\rm eV}}{m\,{\rm \AA}^2}}\,
       \exp[(\ell_x-\ell_y)/2].
$$

The code converts mass in unified atomic mass units to kg and the result to THz. The unstable saddle eigenvalue is excluded. We do not infer a bulk diffusivity from a single local hop.

## Two reductions

**Signs.** For the minimum, Cholesky requires a positive matrix after the translation replacement. At the saddle take $q$ along the migrant’s [110] coordinate and $A=H+64\,qq^\top$ in the same curvature units. If Cholesky succeeds, $H$ has at most one negative eigenvalue. A negative determinant ratio

$$
\det(H)/\det(A)=1-64\,q^\top A^{-1}q
$$

then establishes exactly one in exact arithmetic. The code checks margins and computes that eigenvalue to remove its magnitude from the determinant. Failure to meet the preconditions stops the reduction. This is an inertia check, separate from the VIF molecular inequality.

**Characters.** Three commuting reflections reverse [110], [1 −1 0] and [001] about the defect center. Each induces a signed permutation $U_g$ on the force coordinates. For $b\in\{0,1\}^3$ use the real character projector

$$
P_b=\frac18\sum_g(-1)^{b\cdot g}U_g.
$$

Build an orthonormal basis from nonzero projected orbit representatives. The full Gram matrix must pass the identity check. The [110] mode lies in the sector odd under the first reflection and even under the others. All seven other blocks must admit a positive Cholesky factorization. This is standard finite Fourier analysis on an eight-element reflection group. The connection to [GLN’s character rule for translations](https://github.com/constantterm/gln/blob/2e2c0bfdd88ec0fd0bc137d3b503558aeb2d7474/ForMathlib/Analysis/Fourier/Torus.lean#L116-L136) is the action on a coefficient. No GLN software is called in the benchmark.

We bound the discarded off-block Frobenius norm by half the square root of the sum of squared Frobenius norms of the three generator commutators. In the character basis any term between unequal characters appears with multiplier ±2 in at least one commutator. The audit requires this bound to lie below the smallest absolute block eigenvalue with a numerical margin. This protects the sign count against that projection error alone. It does not bound physical model error or finite-displacement error.

## Timed comparison

One numerical thread. Three repetitions, with cyclic order. Entries are median seconds per minimum and saddle pair, from the projected Hessians to a frequency. The sector timing includes identifying symmetry operations, building and checking the basis, evaluating commutators and factoring the blocks. Independent diagnostics and all force acquisition, relaxation and disk I/O are outside the timed region. Shared CPU load varied. The dense methods use SciPy’s symmetric eigenvalue routines and Cholesky. No optimized sparse or GPU comparison is claimed.

| Cell | Atoms | Full spectrum | Dense determinant | Eight sectors | Prefactor, THz |
|---|---:|---:|---:|---:|---:|
| Cu 4³ | 255 | 0.095 | 0.070 | 0.060 | 4.3470 |
| Cu 5³ | 499 | 0.442 | 0.310 | 0.207 | 4.3220 |
| Cu 6³ | 863 | 3.978 | 3.157 | 0.842 | 4.3072 |
| Cu 8³ | 2,047 | 51.711 | 30.729 | 4.535 | 4.3315 |
| Al 4³ | 255 | 0.075 | 0.048 | 0.060 | 6.6104 |
| Ni 4³ | 255 | 0.075 | 0.047 | 0.060 | Withheld |

At 2,047 atoms the median ratio against our dense determinant implementation is **6.78×**. Dense factorization was quicker on the 255-atom Al and Ni cases. At 0.001 Å the largest relative disagreement of a timed result with the independently summed sector spectra was below $4\times10^{-12}$. This comparison tests a numerical reduction on identical matrices.

## Why withhold nickel?

A [follow-up sweep](sensitivity.json) used six displacements from 0.00025 through 0.01 Å in the 255-atom cells. Between the smallest and largest settings Cu gave 4.34685 to 4.34958 THz. Al stayed between 6.55 and 6.62 THz. Nickel gave $9.25\times10^{-8}$ to $1.14\times10^{-5}$ THz. At 0.001 Å its raw numerical result is about $1.01\times10^{-7}$ THz. The largest step also exceeds the primary antisymmetry tolerance. Even among the smaller displacements the value changes materially.

That is reason to investigate the potential table, local curvature, volume dependence and convergence before interpreting the prefactor. The migration energy, derivative agreement between solvers and stability of the frequency product are three independent checks. [Sweep code](sensitivity.py) retains diagnostic results even where the primary tolerance would stop the calculation.
