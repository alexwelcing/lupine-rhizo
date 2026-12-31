# Rebuild the copper prefactor by an independent numerical route

[Implementation](audit.py) · [Closed-form tests](test_audit.py) · [Original comparison](../README.md) · [Stored precision study](../data/storage.json)

**The original Cu6 accuracy miss survives a different reconstruction and eigensolver.** Using the same signed force records, the two unrounded prefactors agree within $2.05\times10^{-11}$ relative. Both differ from the original archived reference by slightly more than the $10^{-7}$ limit. Keeping the physical model, displacement and stored inputs fixed isolates the effect of the numerical route.

| Cu6 inputs | Prefactor, THz | Relative difference from the archived value |
|---|---:|---:|
| Stored integer force changes | 4.307150638384 | 1.37 × 10⁻¹³ |
| Sequential binary64 changes | 4.307150167427 | 1.09343 × 10⁻⁷ |
| Packed binary64 changes | 4.307150167515 | 1.09322 × 10⁻⁷ |

The largest absolute difference between the packed and sequential Cartesian Hessians before symmetrization was below $1.14\times10^{-11}$ eV/Å². The archived grid contributed discrepancies up to $5.00\times10^{-9}$ eV/Å² against the sequential Hessian. These are numerical comparisons within the same empirical potential.

## What changes in the audit

1. **Recover the signed orbits independently.** Enumerate the 48 signed permutations of the cubic axes. At the saddle retain the eight that preserve the line of the [110] hop. Use the point at fractional coordinates $(1/4,1/4,0)$ of one conventional cell as the saddle origin. Integer site keys only suggest matches. Check the true periodic distances and the bijection. Assign each signed displacement to the orbit with the smallest Cartesian index, ordering plus before minus.
2. **Average over all transports.** Use every symmetry mapping a stored probe to its target. Divide by the number of such operations, rotating both the output atom and force component. Compute $H_{ij}=[F_i(-h e_j)-F_i(+h e_j)]/(2h)$ at $h=0.001$ Å. The earlier calculation selected one operation for each target. The average gives a second check on sign conventions and the handling of probes fixed by several isometries.
3. **Remove translations before diagonalization.** After recording the maximum antisymmetry and symmetrizing, form the $3N-3$ dimensional matrix $QAQ^T$. The rows of $Q$ are Helmert contrasts applied independently to the three Cartesian axes. Contrast $k$ has coefficients $1$ at sites 1 through $k$, coefficient $-k$ at site $k+1$, and zero elsewhere, all divided by $\sqrt{k(k+1)}$. This orthonormal basis spans the complement of the three translations for equal masses. No physical mode is identified by discarding the smallest eigenvalues.
4. **Use every positive frequency.** Dense LAPACK EVR supplies all eigenvalues. Require 0 negatives at the minimum and 1 at the saddle, with no absolute eigenvalue at or below $10^{-8}$ eV/Å². The unrounded sequential gaps were 0.281668 and 0.277250 eV/Å². Convert each positive stiffness to cycles per picosecond using the Cu mass of 63.546 u. Sum the logarithms separately and exponentiate their difference. The 2,586 minimum frequencies divided by the 2,585 stable saddle frequencies leave a single factor with units of THz.

## Scope and replay

The computation imports no Rhizo force planner or spectral routine. It still uses the same stationary coordinates, Cu mass, force records and orbit ordering convention. The original branch's numerical reference is 4.307150638383484 THz. The two unrounded records still rely on symmetry for force collection. An independently evaluated full Cartesian stencil can test that assumption.

From this directory with the pinned NumPy and SciPy versions, run

```sh
export OPENBLAS_NUM_THREADS=1 OMP_NUM_THREADS=1 MKL_NUM_THREADS=1 BLIS_NUM_THREADS=1
python -B -m unittest -v test_audit
python -B audit.py
```

An optional `--direct FILE` argument accepts an NPZ containing binary64 matrices `x` and `y` of shape (2589, 2589), before symmetrization or translation removal. Supply the same Cu6 coordinates, ordering and step. The file alone cannot establish that provenance. Its matrices bypass orbit reconstruction entirely. The reported `vs_source` denominator is the sequential reconstruction by default and the direct stencil when provided. The `vs_archived` denominator always remains the original archived prefactor. The `passed` flag checks consistency with previously recorded calculations to $10^{-9}$ absolute in the positive log sums and $10^{-9}$ relative in the prefactor. It makes no decision about agreement with a new direct stencil or the original acceptance test.
