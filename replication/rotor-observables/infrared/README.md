# An electronic response to the predicted ordering

**The two selected vibrations exchange their polarization order in the molecular frame.** With the first deuterium pair, the lower-frequency dipole derivative is transverse to the twofold axis. With the second pair, the lower-frequency derivative lies along it. Both are allowed by symmetry. A vanishing derivative would also satisfy the selection rule, so we tested the size of each response.

[Local plan](PLAN.md) · [Signed dipole derivatives](result.json) · [All 144 harmonic sticks](sticks.csv) · [Main study](../)

| D sites, zero-based | Wavenumber (cm⁻¹) | Sector | Direction | Squared derivative (e²/u) | Relative to strongest in that endpoint |
|---|---:|---|---|---:|---:|
| 6 and 19 | 667.794 | Odd | Transverse | 0.017965 | 3.226% |
| 6 and 19 | 675.756 | Even | Axial | 0.013019 | 2.338% |
| 7 and 20 | 663.854 | Even | Axial | 0.005511 | 0.958% |
| 7 and 20 | 686.819 | Odd | Transverse | 0.002122 | 0.369% |

Each selected derivative is numerically distinguishable from zero under the stated checks. These are weak lines within the model. The first endpoint also has a stronger mode at 661.82 cm⁻¹. The second has two stronger neighbors near 698 cm⁻¹. The [stick table](sticks.csv) includes all 72 internal modes per endpoint with no broadening or frequency scaling. The selected modes occupy internal ranks 23 and 24 at each endpoint.

## Where the direction comes from

Let $R$ be the combined rotation and site exchange on displacements and $D=\mathrm{diag}(-1,-1,1)$ the rotation on a dipole. At a symmetric geometry the dipole Jacobian $J$ obeys $J R=D J$. An even displacement $v$ therefore gives $D Jv=Jv$, so only the z component can survive. For an odd displacement $D Jv=-Jv$, leaving x and y. Polarization is defined relative to the molecule. Randomly oriented molecules would lose this directional distinction in the laboratory frame.

We used the same fixed primary GFN2-xTB geometry, electronic settings and raw displacement order as the parent study. [tblite](https://tblite.readthedocs.io/en/latest/_modules/tblite/interface.html) supplies the total molecular dipole in e·bohr. Convert to e·Å and take Cartesian central differences in Å. We kept all entries of $J$ without parity averaging. For each eigenvector with $v^T Mv=1$ using masses in u, the reported vector is $Jv$ and its squared norm is a reduced harmonic strength. The sign depends on the eigenvector convention. We take the largest absolute Cartesian component on the first half positive. These units do not give a calibrated intensity in km/mol.

## Numerical checks

- The 312 Cartesian gradient evaluations across the two stencil sizes matched the archived gradients exactly. The largest norm of the forbidden vector components was below 1.46 × 10⁻¹¹ e/√u. A separate neutral-translation diagnostic on the Jacobian had a maximum entry of 1.74 × 10⁻⁵ e at 0.001 Å and 4.72 × 10⁻⁶ e at 0.0005 Å. Symmetry leakage alone understates finite-difference error.
- Halving the step changed the four squared strengths by at most 0.01494%. Eight additional electronic evaluations directly displaced the molecule along the four modes in both directions. The largest discrepancy from the Cartesian contraction was below 1.33 × 10⁻⁷ e/√u.
- A full 78-dimensional generalized eigenproblem retained the small residual symmetry defect of the parent rigid-projected Hessian. The maximum internal wavenumber difference was below 3.4 × 10⁻¹¹ cm⁻¹. The summed squared strength differed by less than 10⁻¹⁴ e²/u.

These are checks within one harmonic electronic model. The symmetry label follows from the same rotation used in the original prediction. The dipole calculation supplies a distinct observable within that model. Experiments would also involve sample orientation, line widths, phase, anharmonicity and isotope assignments. Only the two physical endpoint mass assignments were used for this follow-up. No experimental validation or observability threshold is implied.

## Replay

From this directory, using the parent numerical environment, run

```sh
python -B check_ir.py
python -B faults.py
```

The first command checks the plan digest, ties the dipole probes to the parent gradient arrays, verifies the stick table and emits the numerical decision. The second tests five deliberately altered records in a temporary directory. To repeat the electronic work with the parent tblite dependencies and one computational thread, run

```sh
export OMP_NUM_THREADS=1 OPENBLAS_NUM_THREADS=1 MKL_NUM_THREADS=1
export BLIS_NUM_THREADS=1 NUMEXPR_NUM_THREADS=1
python -B recompute.py fresh
python -B check_ir.py --records fresh --write-sticks fresh/sticks.csv
```

The 320 electronic calls are outside all timing comparisons. No empirical intensity or frequency correction was fitted.
