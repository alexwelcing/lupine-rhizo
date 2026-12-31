# Can one interior calculation serve many wavevectors?

**Yes, on this IRMOF-1 contact model.** One decomposition of the 294 interior coordinates and a 24-coordinate interface calculation at each threshold reproduced all 256 counts from direct 318-coordinate eigensolves. A control that ignored the lattice images gave **20 instead of 22** below the first threshold at q = (¼, ¼, ¼).

The topology comes from a metal–organic framework. The force constants are artificial positive springs. The experiment tests a way to compute spectra on a periodic graph. It cannot establish the vibrational stability of MOF-5, rank structures, or predict adsorption.

**What breaks reuse?** In a [contact-radius stress test](stress.md), 24 new oxygen contacts change 14 of 32 counts. A larger interface restores agreement by reduction. An intermediate partition still needs a full solve at every wavevector, even though it answers three quarters of the queries by reduction.

## Start here

Use Python 3.12 and NumPy (tested with 2.6.0). The default test runs offline, compares the original grid with [results.json](results.json), runs the [extra stress test](stress.py), and writes one JSON object to stdout. A failure exits nonzero. Run the following from this folder.

```sh
export OPENBLAS_NUM_THREADS=1 OMP_NUM_THREADS=1 MKL_NUM_THREADS=1
python -B verify.py
```

[MODEL.md](MODEL.md) fixes the geometry, assumptions and thresholds. [model.py](model.py) constructs the network, the direct Bloch matrix and an independent real-space repeat. [reuse.py](reuse.py) implements the reduction. [verify.py](verify.py) compares all 64 wavevectors and runs failure controls. Use these commands to regenerate the receipt or measure local timings.

```sh
python -B verify.py --record
python -B verify.py --benchmark 6
```

The two optional commands print JSON for the original model only. Only the first skips comparison with the saved receipt, retaining the direct numerical and failure checks. Neither overwrites the saved files.

## Why an image label matters

A contact links site i in cell zero to site j in image R, an integer triple. For the Cartesian vector at each site write the mass-scaled difference

    Δ = uᵢ / √mᵢ − exp(2πi q·R) uⱼ / √mⱼ .

The contribution to the quadratic form is Δ† K Δ. Summing gives the Hermitian D(q). The phase sign follows a Bloch displacement at R. An implementation that Fourier-transforms a response at R due to a displacement at zero may instead use a negative exponent. Here reversing q conjugates the matrix and preserves the spectrum.

The challenge is to isolate a large block whose spectrum is independent of q. Put the eight Zn sites on the interface and the other 98 sites inside. Eighteen interior contacts cross the primitive cell boundary. An interior component can still be confined to a finite set of cells if every closed walk has zero net translation.

1. Traverse each interior component. Set a root label to zero and require **gⱼ = gᵢ + R** along each contact. A conflicting label witnesses a winding cycle, including two distinct images of the same edge. In that case use the full solver.
2. Conjugate D(q) by the diagonal unitary with phase exp(2πi q·gᵢ) repeated on the three coordinates of each site. The new edge label is R + gᵢ − gⱼ. All interior labels are now zero. The implementation shifted 60 site labels. Couplings to the interface retain their transformed phases.
3. In interface-first order the gauged matrix has blocks A(q), B(q), B(q)† and C. Store the eigendecomposition C = V diag(λ) V† once. Project the Fourier coefficients of B onto V once as well. At a new q, sum their phases to obtain Y(q) = B(q)V.

The group law behind step 2 appears in [GLN’s torus formalization](https://github.com/constantterm/gln/blob/2e2c0bfdd88ec0fd0bc137d3b503558aeb2d7474/ForMathlib/Analysis/Fourier/Torus.lean#L116-L136). A winding cycle can still have trivial phase for particular q. Our sufficient test asks for a single reduction valid across the whole grid. An unsuccessful partition can be retried with other boundary sites.

## Which levels have to be counted?

For a threshold τ with no interior pole, construct the Hermitian matrix

    S(q,τ) = A(q) − τI − Y(q) diag(1 / (λ−τ)) Y(q)† .

Block elimination by invertible congruence gives

    count(D(q) < τ) = count(λ < τ) + count(S(q,τ) < 0).

This is [Haynsworth inertia additivity](https://doi.org/10.1016/0024-3795%2868%2990050-5). The [VIF elimination rules](https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/lean/VifGeneral/Algorithm.lean#L6-L27) motivate tracking the eliminated levels. The identity holds for an indefinite invertible interior. Simply counting negative levels of the small interface problem would miss 12 to 270 levels here. As a corollary, at a fixed admissible τ the counts at different q can differ by at most the interface dimension, 24 in this case.

| Dimensionless threshold | Interior contribution | Full count and number of q points |
|---|---:|---|
| 0.005 | 12 | 20 at 1 point, 21 at 9, 22 at 54 |
| 0.020 | 54 | 78 at all 64 |
| 0.100 | 156 | 180 at all 64 |
| 0.500 | 270 | 294 at all 64 |

These positive thresholds probe level counts, including stable modes. The minimum direct spectral gap to the tested thresholds was 3.38 × 10⁻⁵. The minimum estimated margin used by the guard was 2.93 × 10⁻⁷. No fallback was needed on this grid. All q points are included, even symmetry copies. Counts alone give neither eigenvectors nor degeneracy resolution within an interval.

## Checks that should fail safely

The inverse of the triangular elimination factor has norm at most 1 + ‖Y diag(1/(λ−τ))‖<sub>F</sub>. A lower bound in exact arithmetic on the distance of D(q) to τ is the smaller of the interior and Schur gaps divided by this upper bound squared. Use the full solver if the estimated margin is at most 10⁻⁹, an interior level is that close, the interior eigenspace has excessive residual, or the Schur calculation loses Hermiticity. Report **unresolved** if the full solve also lies within the guard. This floating-point guard is a diagnostic, without interval rounding or a model-error bound.

| Test | Expected observation |
|---|---|
| Freeze the raw interior at Γ without adjusting the interface phases | The quarter-vector count is wrong even though the matrix remains Hermitian. |
| Move the interface to just the hydrogens, or add a parallel edge through a different cell | Winding prevents the reuse argument. The hydrogen partition falls back to the full count. |
| Shift to the first interior eigenvalue | Full solve at q = (⅛, ¼, ⅜), matching the direct reference. |
| Ask for τ = 0 or one quarter of the guard at Γ | Three rigid translations. The full answer is unresolved. |
| Use carbon as the interface at q = (⅛, ¼, ⅜) | All four counts agree, exercising image-dependent terms in A. |
| Change every site's cell representative | Count unchanged. The code also checks reciprocity and reciprocal-period shifts. |
| Build a 2 × 1 × 1 cell directly in real space | All 636 eigenvalues agree within 10⁻¹⁰ with the combined Γ and (½, 0, 0) spectra. |

## Timing and the next test

[Recorded CPU timings](timings.json) are for one numerical thread, one warm-up per method, and six paired scans with alternating order. The dense reference solves once per q and reuses that spectrum at all four thresholds. The reduction includes partition checks, assembly of the gauged blocks, the interior eigensolve, and all Schur evaluations. Shared contact construction and separate verification checks are excluded. Median times were **1.331 s** for direct calculation and **0.113 s** for reuse. Their ratio was **11.8** for this scan. An [eight-pair repeat](timings-repeat.json) gave medians of **1.232 s** and **0.131 s**, a ratio of **9.4**. These ratios compare two implementations on a highly structured surrogate. Neither side uses crystal symmetry. Timing can vary with BLAS, load and hardware.

A useful next benchmark starts from full translation-resolved force blocks for a relaxed framework. Include angular, electrostatic, dispersion and multiple-image couplings in the actual support graph. A short geometric cutoff can suppress precisely the winding paths that invalidate reuse. Recompute the partition after every change to geometry or interactions. Compare against a symmetry-reduced dense reference and a sparse pivoted factorization. Record time for force evaluation and assembly, memory, fallback rate and near-cutoff disagreements. Keep the full solve whenever a reusable interior cannot be justified. No GLN or VIF Lean theorem checks the numerical implementation in this folder.

## Source and independent geometry check

The seven fractional sites and lattice constant in model.py come from the [RASPA2 IRMOF-1 CIF](https://github.com/iRASPA/RASPA2/blob/c44f06e8a52392c62565566975a2fc6e837990f5/structures/mofs/cif/IRMOF-1.cif), revision `c44f06e8a52392c62565566975a2fc6e837990f5`. The source SHA-256 is `e5d0b3d72445c15cd2ed02a36fa2fdf3d5d13f6c21441984475449d48d3f0ad2`. See [the upstream MIT notice](LICENSE-RASPA2) for the geometry and [Eddaoudi et al., Science (2002)](https://doi.org/10.1126/science.1067208) for the isoreticular series. The project’s MIT license covers this implementation. The geometry is a simulation input.

The independent check used ASE 3.30.0 to read the pinned CIF and enumerate contacts in the conventional cubic cell. All 424 sites and 512 contacts, including their periodic offsets, mapped to four copies of the 106-site, 128-contact primitive network. ASE may issue a cubic-setting warning. The numerical comparison checks the actual cell and image-labeled contacts. To repeat this optional check with your own copy of the pinned file, run `python -B source_check.py IRMOF-1.cif`. Routine replay needs neither ASE nor an external file.
