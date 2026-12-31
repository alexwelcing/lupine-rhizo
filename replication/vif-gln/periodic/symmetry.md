# Can one AgNi probe stand in for the other?

**Keep both calculations. Count them as one correlated test of the method.** The proposed reflection takes the first probe exactly to the second in reciprocal coordinates. The atomic structure only approximately respects that reflection. Both probes have one mode below the cutoff, yet copying the count across the reflection fails near both edges of the narrow window.

From this directory run `python -B symmetry.py` with the [replay dependencies](../requirements.txt). The [full verifier](../verify.py) includes these checks under `periodic.symmetry`.

## Where the shortcut breaks

Hold the transverse coordinates fixed at (¼, ¾). For each position *t* on the left half of the path, compare its count with the count at ¾ − *t* on the right. A count includes only eigenvalues below −0.0025 THz². Both force displacement sizes gave this table.

| Evidence | Left *t* | Reflected *t* | Left count | Right count |
|---|---:|---:|---:|---:|
| Direct force responses, both cell designs | 19/68 | 32/68 | 1 | 1 |
| Fourier model near the outer edge | 0.27934920 | 0.47065080 | 0 | 1 |
| Fourier model near the inner edge | 0.27957444 | 0.47042556 | 1 | 2 |

**How to reproduce the challenge.** The last two rows use the 16³ Fourier model inside the four bands originally left [unresolved](results/path.json). For each edge, bisect the threshold crossing on each side, reflect the right estimate back to the left, then inspect a point between the two estimates. For example, the outer crossings at the larger displacement give left coordinates near 0.27935041 and 0.27934804 after reflection. We picked the points retrospectively. The check uses the listed centers directly and requires the [interval test](methods.md#the-selected-agni-segment) to return the stated count over a half-width of 0.00000020 around each center. The smallest center margin is about 1.70 × 10⁻⁵ THz².

These are conditional results for the interpolant with its assumed 10⁻⁵ THz² allowance. The witnesses have no independent force calculation. Tiny differences in relaxation, force constants or integration precision could move the edges. The result rules out exact reflection-based pruning for this numerical path. Whether a tightly relaxed, symmetry-constrained structure preserves this splitting remains open.

## Why the probes almost agree

Write the lattice vectors as rows of *B*. For a fractional row coordinate *x*, the proposed operation sends *x* to *xM* plus a common shift. The integer matrix is its own inverse.

```text
    [ -1  0  1 ]
M = [  0  1  0 ]     M (t, ¼, ¾)ᵀ = (¾ − t, ¼, ¾)ᵀ
    [  0  0  1 ]
```

The Cartesian fit uses the orthogonal polar factor *R* of B⁻¹MB. Align the first Ag site, leave both Ag labels in place and exchange the two Ni labels. The largest discrepancy across cell vectors and site positions is about 9.02 × 10⁻⁶ Å. With the [stored ordering](structures.json), the transformed sites fall near images (0,0,0), (1,0,−1), (0,0,0), (1,0,0) of their respective partners.

**The phase matters.** For Bloch displacements exp(2πi *nq*) in cell *n*, site *a* moves to cell *nM + hₐ*, where *hₐ* is its image shift. Its displacement column therefore transforms by exp(−2πi *hₐq′*) Rᵀ at *q′ = M⁻¹q*. Putting these blocks into the site permutation gives a unitary *U*. The common translation contributes only a global phase, which cancels in U D U†.

For both displacements and both cell designs the discrepancy ‖D(right) − U D(left) U†‖₂ stays below 0.00052 THz². Even with two numerical allowances added, it is smaller than the left probe's threshold margin of over 0.00091 THz². The Hermitian eigenvalue perturbation bound explains why the counts match **at the probes**. Omitting the image phases raises the discrepancy above 38 THz². This control tests the matrix comparison because a unitary basis change alone preserves the eigenvalues.

## Could a different exact symmetry work?

[The audit](symmetry.py) treats the decimal coordinates as exact fractions for this question only. Any additional translation would swap the two Ag sites. Doubling their separation would then give an integer lattice vector. The recorded positions fail that necessary condition.

A lattice isometry must send the first cell vector to another of the same length. For its integer coefficient row *r*, Cauchy–Schwarz bounds each |rᵢ| by the length of the first cell vector times the length of column *i* of B⁻¹. Each bound is strictly below two. Exact enumeration of all 27 rows with entries in {−1, 0, 1} leaves only ±(1,0,0). Neither ±32 is congruent to 19 modulo 68, so no exact lattice isometry of this saved cell connects the probes, even allowing time reversal. Coordinate rounding alone can destroy exact equality. This last argument concerns the file and gives no estimate of physical symmetry breaking.
