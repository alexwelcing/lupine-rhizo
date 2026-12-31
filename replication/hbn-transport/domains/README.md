# Can disorder erase the isotope pattern before the calculation notices?

[Design record](DESIGN.md) · [Exact count moments](structure.json) · [Domain scaling](scaling.json) · [Spectral samples](samples.json) · [Forced-repetition errors](shortcut.json)

**A single isotope exchange can leave the structural label unambiguous while already making exact 4 × 4 mode reduction invalid.** At 5.56% misplaced boron sites, the simulated spectra still separate both parent pairs in this sample. At 12.5%, assignments begin to overlap. Independent shifts of adjacent motifs can defeat identification even when the recipe in every tile is perfect.

The parent masks A (507, 2034) and B (5100, 37230) come from the [4 × 4 census](../../hbn/SCIENCE.md). Each 12 × 12 periodic sheet contains 72 heavy boron sites, 72 light boron sites and 144 nitrogen sites. Uniform exchanges move exactly as many heavy sites as light sites. The mosaic instead independently shifts each 4 × 4 motif by one of its 16 possible origins, without moving an atom. These are model challenges. Neither their frequencies of occurrence nor the sharp boundaries between tiles have been established for a growth process.

## Structural contrast is calculable without a force model

Count placements of four heavy sites at offsets (0,0), (0,1), (0,2) and (1,0) over 144 translations and the six species-preserving point operations. Every placement counts with its multiplicity. Below, Δ is parent 1 minus parent 2 and SD is the standard deviation of the difference of **two independently drawn sheets**. The [calculation](counting.py) evaluates exact rational ensemble moments before rounding.

| Disorder | A, mean Δ ± SD | B, mean Δ ± SD | Mean contrast retained, A / B |
|---|---:|---:|---:|
| Perfect repetition | −27.00 ± 0 | +9.00 ± 0 | 100% / 100% |
| 1 exchange | −24.06 ± 2.54 | +8.02 ± 2.16 | 89.1% / 89.1% |
| 4 exchanges | −16.66 ± 5.11 | +5.55 ± 4.49 | 61.7% / 61.7% |
| 9 exchanges | −8.26 ± 7.69 | +2.75 ± 7.09 | 30.6% / 30.6% |
| Phase mosaic | −8.44 ± 15.20 | +1.69 ± 8.69 | 31.3% / 18.8% |

A uniformly random half-heavy sheet has count 51.74 ± 9.27. The exact [one-exchange histograms](scaling.json) cover all 5,184 choices per parent using the ninefold translation symmetry of the starting mask. **The supports are disjoint within each pair.** A gives 34–41 versus 58–66, B gives 24–32 versus 16–23. This guarantee assumes known composition, one exchange and a choice between the two specified parents. A count in these ranges could also come from an unrelated sheet.

### Exchange law for any matched lower-order statistics

On a half-heavy sheet with $H$ heavy and $H$ light sites, sample $r$ sites uniformly without replacement from each group and switch them. A support of $k$ distinct sites, $j$ initially heavy, ends up all-heavy with probability

$$
p_{k,j}(r)=\frac{\binom{H-r}{j}}{\binom H j}
\frac{\binom r{k-j}}{\binom H{k-j}}.
$$

Sum this over supports for the mean. For the second moment use the union of **each ordered pair** of supports, including overlaps. In the mosaic replace each support probability by the product across tiles of the fraction of shifts making its local subset heavy. The calculation uses a 16-bit set of admissible shifts per tile. Intersect these sets before multiplying probabilities for the second moment. This accounts for all $16^9$ phase mosaics without enumerating them.

The unique multilinear polynomial in the initial binary occupancies for $p_{k,j}$ has highest coefficient

$$
\alpha_k=\sum_{j=0}^{k} (-1)^{k-j}\binom{k}{j} p_{k,j}(r).
$$

This follows by finite differences on the Boolean cube. When translation sums of all lower-order products agree between parents, their contributions cancel. Their **expected contrast** in the chosen $k$-site sum after exchange is exactly the starting contrast times $\alpha_k$. Here $k=4$, and the original parents match through order three. The matching is preserved in expectation. Individual disordered realizations need not match. For $H$ large at fixed misplaced-site fraction $e=r/H$, $\alpha_4$ tends to $(1-2e)^4$.

### How large must registered domains be?

A post hoc extension allows a mosaic of parallelograms spanning $L$ primitive steps along both lattice vectors, with $L$ a multiple of four. There must be at least two domains along each direction, independent uniform phase choices and no orientational disorder. Sites of a four-point support split across tiles form groups of size at most three. Their averaged product factors into matched lower-order correlations. Thus only supports entirely within one tile contribute to the contrast.

For orientation $i$, integer spans $w_i,h_i$ keep a fraction $(1-w_i/L)(1-h_i/L)$ of its origins inside. Weight these fractions by the original **signed** per-orientation differences and divide by their sum. The [result](scaling.py) is

$$
\beta_A(L)=1-\frac{10}{3L}+\frac{7}{3L^2},\qquad
\beta_B(L)=1-\frac{4}{L}+\frac{3}{L^2}.
$$

Uniform global exchanges after the mosaic multiply these factors by $\alpha_4$. A separate direct calculation convolves per-tile occupancy histograms for all supports and verifies the combined result at $L=4$, $r=4$ on the 12 × 12 lattice.

| Fraction misplaced after phase changes | Least L for 50% retention in A | Least L in B |
|---|---:|---:|
| 0 | 8 | 8 |
| 1.39% | 8 | 12 |
| 5.56% | 20 | 20 |
| 12.5% | No finite L | No finite L |

This table uses the large-sheet limit. At $e=1/18$ and $L=16$ A retains 0.499924, just below half. At $L=20$ A and B retain 0.524 and 0.504, respectively. Twenty primitive steps at 2.504 Å correspond to **5.008 nm along each lattice vector**. This is a design scale for the specified *mean structural count*. It is sensitive to the chosen threshold and the disorder model. It implies no optical resolution, phonon mean free path, conductivity or manufacturing tolerance.

## Test the full modes before reducing them

The [spectral calculation](domain.py) uses the previously computed [12 × 12 Tersoff and ExTeP force records](../../hbn/data/). Both substantially overpredict absolute optical frequencies in the [reference comparison](../../hbn/EXPERIMENT.md). The exercise tests a mathematical reduction on two independent force laws. It includes in-plane coordinates only, without anharmonic scattering or flexural modes. No 12 × 12 first-principles force matrix was available in this experiment.

Let $P$ lift a small-cell coordinate into nine copies with amplitude $1/3$ each, so $P^TP=I_{64}$. This is the trivial-character subspace of translations by multiples of four, using [finite character orthogonality in GLN](https://github.com/constantterm/gln/blob/9924a353b78b2920c20fdf585ae0e302d6206451/ForMathlib/GroupTheory/FiniteAbelian/Characters.lean#L7-L25). Test the mass and stiffness symmetries before using that block. This is the same need for a preserved decomposition as in [Gökmen’s VIF application](../../hbn/theory/), though no VIF crossing theorem is invoked for these masks.

For the full mass-weighted $D=M^{-1/2}KM^{-1/2}$, measure leakage as

$$
\ell=\|(I-PP^T)DP\|_F/\|DP\|_F.
$$

Indeed $P^T D^2P-(P^TDP)^2$ is the Gram matrix of the leaked vectors. The squared leakage is exactly the fraction of the second projected trace lost by restricting $D$ first. In the repeated limit the internal frequencies agree with the smaller calculation and $\ell<10^{-10}$. All 320 disordered parent draws broke the mass symmetry in both potentials. Mean leakage rose from about 0.77% at one exchange to 3.2–3.3% for phase mosaics. A small relative matrix error cannot by itself justify a label or ordering decision.

An analytic check on the mass mask is useful. Each residue modulo four has nine copies. Exact repetition requires flipping all nine or none. At $r=1,4$ the probability is zero. At $r=9$ it is $64/\binom{72}{9}^2$, and in the mosaic $16^{-8}$. The expected fraction of the centered mask’s Fourier power outside the repetition subspace is $32r(72-r)/(9\cdot72\cdot71)$ for exchanges. To see this, among distinct copies of a site the probability of discordance is $2r(72-r)/(72\cdot71)$, and the average squared residual of the ±1 sign equals twice that probability times $8/9$. This gives 4.94%, 18.92% and 39.44%. Independent tile phases give 88.89%, and drawing any balanced sheet gives 89.51%. Mask power and dynamical leakage measure different objects.

### Can the spectral shape still distinguish the parents?

For each full normalized eigenvector $u_i$ assign weight $\|P^Tu_i\|^2/64$ at its frequency. These weights sum to one and are invariant under a basis change within each degenerate eigenspace after summing that eigenspace. We include the two translations. This avoids assigning the same rank to a different folded mode when the cell grows. Convolve the complete distribution with a unit-area Lorentzian of FWHM $w$. For template spectra $A,B$ of the two perfect parents, define

$$
s(F)=\frac{\langle F-(A+B)/2,A-B\rangle}{\|A-B\|_2^2}.
$$

Two equal-width lines centered a distance $d$ apart have inner product $w/[\pi(d^2+w^2)]$ over the real line. The code therefore evaluates the full integrals directly. Ideal parent scores are $+0.5$ and $-0.5$. The table gives the first minus second mean score with its Monte Carlo standard error at 8 cm⁻¹, using 20 independent masks per parent per condition. Parent labels are assigned by the sign of the score with no recalibration. The same masks are reused across potentials and line widths.

| Model and pair | 1 exchange | 4 exchanges | 9 exchanges | Phase mosaic |
|---|---:|---:|---:|---:|
| Tersoff A | 0.884 ± 0.007 | 0.609 ± 0.013 | 0.285 ± 0.018 | 0.126 ± 0.021 |
| Tersoff B | 0.842 ± 0.008 | 0.528 ± 0.018 | 0.249 ± 0.024 | 0.052 ± 0.024 |
| ExTeP A | 0.863 ± 0.016 | 0.569 ± 0.024 | 0.262 ± 0.027 | 0.081 ± 0.040 |
| ExTeP B | 0.896 ± 0.014 | 0.517 ± 0.030 | 0.207 ± 0.046 | −0.006 ± 0.044 |

In every model–pair combination the sign rule classified all 40 test sheets correctly at one and four exchanges at this width. This small sample does not establish error-free prediction. At nine exchanges the success range was 65–90%, and in mosaics 50–67.5%. The ExTeP B mosaic score is consistent with zero separation. Even the unlabelled random baseline can favor a template. Tersoff A gives mean random score +0.199. Relative score differences can increase on broadening because the ideal template norm also shrinks. At four exchanges the corresponding normalized separations span 0.409–0.525 at 4 cm⁻¹ and 0.575–0.662 at 16 cm⁻¹. These values describe static projected traces. They are neither IR nor Raman intensities and include no measurement noise.

### What goes wrong if we force a repeat?

A [post hoc counterexample](shortcut.py) restricts Cartesian displacements to $P$ first, then uses the projected stiffness and averaged masses in a 64-dimensional eigenproblem. This preserves the translations. At 8 cm⁻¹ the forced spectrum and the full unfolded spectrum gave **opposite score signs for 117 of 640** disordered sheet–potential evaluations, including 71 of the 160 mosaic cases. These count disagreements with the full calculation, regardless of which prediction matched the parent label. The implication for Rhizo is to retain the unfolded projection as a diagnostic after a coupled solve when exact folding fails. A weaker approximation would need its own accuracy budget.

## Replay

Run with the [parent study dependencies](../../hbn/requirements.txt), including NumPy 2, from this directory. By default the script finds the original records in `../../hbn`. If the original study is extracted separately, set `HBN_ROOT` to the directory containing `lattice.py` and `data/`.

```sh
python -B -m unittest -q test_domains
python -B verify_domains.py
python -B verify_domains.py --full
```

The fast audit regenerates the exact moments, asymptotic calculations, all random masks, summary statistics and forced reductions, plus selected full solves. The last command repeats all 688 full eigensolves, including 20 shared unlabelled masks per potential. The numerical comparisons tolerate absolute differences of $2\times10^{-8}$ or relative differences of $10^{-8}$ for floating fields. Integer results, rational strings, labels and file digests must match. In [samples.json](samples.json) hexadecimal masks use bit $12i+j$ for boron at lattice site $(i,j)$, and score arrays follow FWHM order 4, 8, 16 cm⁻¹. Replays need no network access. The larger-domain formulas and the intentionally forced reduction were derived after the [initial design](DESIGN.md).
