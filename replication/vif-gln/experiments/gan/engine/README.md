# Independent GaN curvature check

[LAMMPS sampler](lammps_check.py) · [Nord parameter file](https://github.com/lammps/lammps/blob/stable_22Jul2025_update4/potentials/GaN.tersoff) · [LAMMPS Tersoff implementation](https://github.com/lammps/lammps/blob/stable_22Jul2025_update4/src/MANYBODY/pair_tersoff.cpp#L222-L265)

**The analytical model passed all three numerical checks on 20 structures.** For each of four boxes we checked the ideal structure and the 0.03 Å end of each displacement path. We extended the [frozen minimum coverage](../PROTOCOL.md) to every Cartesian column for each of these 20 structures before calculating the new forces. The 15,480 columns contain 18,227,520 entries. This required 30,980 single-configuration LAMMPS evaluations on one CPU. The other 96 frames were outside this engine comparison.

| Absolute discrepancy | Required below | Maximum measured | Frame |
|---|---:|---:|---|
| Total energy in eV | 10⁻⁷ | 1.67347 × 10⁻¹⁰ | Z512, nitrogen |
| Force component in eV/Å | 10⁻⁸ | 2.16493 × 10⁻¹³ | Z512, mirrored |
| Curvature component in eV/Å² | 10⁻⁵ | 1.86627 × 10⁻⁸ | W360, mirrored |

[Per-frame discrepancies](primary.json) · [All raw matrices](data/) · [Offline verifier](verify.py) · [Source checks](../SOURCES.md)

## Measurement

For each input structure, evaluate the total potential energy and Cartesian forces in a fixed orthorhombic periodic cell. Index the atoms by their original order. For each specified coordinate $j$, run two separate LAMMPS force evaluations. The returned column is

$$
H_{:,j}^{(h)}=\frac{F(x-h e_j)-F(x+h e_j)}{2h}.
$$

A column includes **every** output coordinate. The sampler handles periodic wrapping and restores the input order by atom ID after each evaluation. It checks both site identity and species. Type 1 is Ga, type 2 is N. Static evaluations in metal units give energy in eV, forces in eV/Å and curvature in eV/Å². The stored results have no imposed symmetry, acoustic projection, mass weighting or lossy rounding. No optimizer, symmetry mapping or shared displacement enters the reference. The first energy and force record costs one extra evaluation per invocation.

An agreement test at a finite step checks the derivative implementation, discretization and floating-point behavior together. A mismatch can also signal a change to the local interaction graph across a displacement. Both implementations share a force model. This comparison cannot validate an experimental phonon spectrum or an electronic-structure prediction.

## What changes when we substitute the finite-difference Hessian?

After inspecting component errors, we separately passed each full matrix through the [same dense oracle](../oracle.py) used in the main study. The oracle takes the symmetric part, fixes atom 0 and applies the load at atom 1. The maximum raw transpose mismatch before this operation was 1.507 × 10⁻⁸ eV/Å². The largest absolute translation residual of the symmetric part was 9.146 × 10⁻⁹ eV/Å².

Both calculations obtained positive definite grounded matrices on all 20 inputs. The largest absolute change in the total natural log determinant was **2.14233 × 10⁻⁷**, on the Z512 mirrored perturbation. The largest relative change in compliance was **1.33183 × 10⁻⁸**, on ideal Z512. This uses a Frobenius norm and the analytical compliance as denominator. Both were below the 10⁻⁶ scales used for the solver. This post hoc comparison holds the solver fixed to isolate the change of derivative. It is separate from the primary acceptance criterion. Solver and derivative errors can accumulate.

[Stencil comparison](compare_stencil.py) · [Per-frame observations](stencil.json)

## Replay offline

From this directory use the parent package's Python 3.12 environment with NumPy and SciPy. The first command checks the full matrix archives by digest and recomputes each analytical derivative. Inspect `criteria_met` for the threshold decision and `passed` for the integrity of the replay. The second command regenerates the sensitivity results. The third changes a single diagonal entry by 2 × 10⁻⁵ eV/Å² in a temporary copy. First the checksum must reject it. Recomputing the checksum must still leave the scientific decision negative.

```sh
export OPENBLAS_NUM_THREADS=1 OMP_NUM_THREADS=1 MKL_NUM_THREADS=1
python -B verify.py
python -B compare_stencil.py
python -B controls.py
```

## Generate the force records

Use a fresh Python 3.12 environment on 64-bit Linux. The LAMMPS wheel provides the tabulation. The sampler verifies the pinned LAMMPS version and checks the SHA-256 of the table before creating its one-rank calculator.

```sh
python -m pip install numpy==2.6.0 scipy==1.18.1 lammps==2025.7.22.4.0 mpich==5.0.3
export LD_LIBRARY_PATH="$VIRTUAL_ENV/lib:${LD_LIBRARY_PATH:-}"
export OMP_NUM_THREADS=1 OPENBLAS_NUM_THREADS=1 MKL_NUM_THREADS=1
work=$(mktemp -d)
python -B generate.py "$work/run"
python -B verify.py "$work/run"
python -B compare_stencil.py "$work/run"
```

The [generator](generate.py) evaluates both ±10⁻⁵ Å displacements separately. Records retain all original static force vectors and every centered difference in floating point. Regenerate to repeat the individual displaced force evaluations. Different library builds can affect the last digits.

For an individual frame use `python -B lammps_check.py frame.npz result.npz`. Supply an NPZ with floating Cartesian coordinates `x` of shape (N,3) in Å, `side` of shape (3,) in Å, atomic `types` of shape (N,), positive scalar `step` in Å and a list of distinct integer `columns`. Column $3i+d$ uses zero-based site $i$ and Cartesian axis $d$. Output contains these inputs with `energy`, `force`, `hessian`, `lammps` and `table_sha256`. The Hessian has 3N rows with columns in the supplied order. The destination must be a new file.
