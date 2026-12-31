# Does the copper barrier respond correctly to shear?

**The hydrostatic slope agrees with the MIT result. A directional discrepancy remains.** The local tensor in this calculation has an off-diagonal element of −0.06653 atomic volumes. Its derivative with respect to a single applied shear component is −0.13306. The latter is close to the −0.133 printed in the off-diagonal position of the published matrix. The distinction matters when predicting a new loading direction.

[Source study](https://doi.org/10.1088/1361-651X/aa9587) · [MIT accepted manuscript](https://www.osti.gov/servlets/purl/1540432#page=7) · [Calculation](response.py) · [Data](data.json) · [Audit](verify.py)

## Match the physical question

S. L. Ball, K. C. Alexander and C. A. Schuh of MIT studied an fcc Cu vacancy moving from the origin to $(a/2,a/2,0)$ under periodic boundary conditions. Section 2.2 reports 2,047 atoms and a 28.92 Å cube. Adding the vacant site gives $2048=4\times8^3$ lattice sites, hence $a=3.615$ Å. The perfect-crystal volume per site is $\Omega_0=a^3/4$. The authors used LAMMPS nudged elastic bands at 0 K. [Table 1](https://www.osti.gov/servlets/purl/1540432#page=8) gives a barrier of 0.689 eV and an activation volume of $0.107\,\Omega_0$.

Here we take the two stationary structures from the [Cu8 calculation](../prepare.py), evaluate their pressures in that cell and infer the local response. We use the [Mishin et al. EAM1 model](https://doi.org/10.1103/PhysRevB.63.224106) tabulated by C. A. Becker for [NIST](https://www.ctcms.nist.gov/potentials/entry/2001--Mishin-Y-Mehl-M-J-Papaconstantopoulos-D-A-et-al--Cu-1/). The potential file passed the SHA-256 check in [the model adapter](../model.py). The tabulation, strain path and internal relaxation protocol may differ from MIT's. Our test is an exploratory follow-up after seeing their table.

## What the two pressure tensors determine

Use the established [elastic dipole method](https://doi.org/10.1016/j.commatsci.2018.01.053). In LAMMPS's compression-positive convention, a symmetric strain increment $d\epsilon$ changes a stationary state's energy by $-V p:d\epsilon$. First-order internal relaxation terms vanish at stationarity. An externally prescribed compression $dP$ produces $d\epsilon=-S:dP$ under the linear compliance $S$ of **perfect** fcc Cu. For fixed-volume reference states this defines our derivative along a bulk-elastic loading path,

$$
d(E_y-E_x)=\Omega_0 Q:dP,\qquad Q=2048\,S:(p_y-p_x).
$$

We estimate the cubic stiffnesses $C_{11},C_{12},C_{44}$ by centered strains on a perfect four-cell-per-edge crystal, combining longitudinal strain with engineering shear. The two perturbation sizes are $10^{-6}$ and $2\times10^{-6}$. The first gives 169.881, 122.604 and 76.190 GPa. We reject a change above 0.01 GPa between these probes. With $\Delta p=p_y-p_x$, the off-diagonal element is $Q_{xy}=2048\,\Delta p_{xy}/(2C_{44})$. Both $P_{xy}$ and $P_{yx}$ vary under a single shear load, so that slope equals $2Q_{xy}$.

$$
Q\simeq
\begin{pmatrix}
-0.480462 & -0.066532 & 0\\
-0.066532 & -0.480462 & 0\\
0 & 0 & 1.068111
\end{pmatrix},
\qquad \mathrm{tr}(Q)=0.107187.
$$

The structure of this matrix also follows from the symmetry operations of the hop. Exchanging $x,y$ fixes the identical diagonal elements, and reflecting $z$ removes $xz$ and $yz$. The [110], [1 −1 0] and [001] directions are its principal axes. Their uniaxial slopes determine the tensor if the symmetry and linear regime hold.

## A discriminating test

For unit directions $n$, the scalar derivative uses $n^T Q n$, as in the [paper's equations 4–5](https://www.osti.gov/servlets/purl/1540432#page=5). For hydrostatic and pure shear we use the corresponding matrix contraction. Values below are derivatives in units of $\Omega_0$. The last column inserts the printed numbers in [Table 2](https://www.osti.gov/servlets/purl/1540432#page=10) literally into these operations. These are derived projections, not additional measurements by the authors.

| Pressure pattern | Virial | Relaxed ±25 MPa | Relaxed ±50 MPa | Table 2 projection |
|---|---:|---:|---:|---:|
| [110] | −0.546994 | −0.546994 | −0.546993 | −0.614000 |
| [1 −1 0] | −0.413930 | −0.413929 | −0.413929 | −0.348000 |
| [001] | 1.068111 | 1.068110 | 1.068109 | 1.070000 |
| [032] | −0.003978 | −0.003978 | −0.003978 | −0.003769 |
| Hydrostatic | 0.107187 | 0.107185 | 0.107181 | 0.108000 |
| Pure xy shear | −0.133064 | −0.133064 | −0.133064 | −0.266000 |

For each sign and amplitude, deform the box along the bulk-compliance strain. An upper-triangular deformation realizes its symmetric part to first order. Evaluate the initial and midpoint states before and after relaxing displacements constrained only by inversion about the respective centers. The midpoint constraint suppresses escape along the vacancy jump. We check the full force after projection, requiring a maximum atomic force below $10^{-5}$ eV/Å. The centered secants use energy differences directly. No defect pressure is used to compute these slopes. Both checks share the same bulk compliance and force field.

The largest absolute difference between the pressure prediction and the 24 secants, including the unrelaxed ones, was 0.00000593 atomic volumes. The audit allows 0.0001. Every constrained relaxation met the full force check. The [110] directional residual against the literal printed tensor is about 0.067 atomic volumes.

**Interpretation.** The exact factor of two between the two shear definitions merits checking against the original applied stresses and raw profiles. The published tensor comes from a regression across 512 directions and nominal pressures up to ±500 MPa. The authors explicitly discuss nonlinear response near 100 MPa for a direction related by symmetry to our [032] test. Our local strain path uses the perfect-crystal compliance and retains the small residual pressure of the initial defective cell. It does not exactly enforce the prescribed stress in each defective state. These differences preclude assigning the discrepancy to a particular implementation or asserting an error in the paper. The rounded diagonal entries printed in Table 2 sum to 0.108. Table 1 gives 0.107 separately.

## Cost and replay

The pressure route reuses two stationary structures and requires two pressure evaluations plus four perfect-crystal probes including the stiffness check. The finite-difference controls separately use 48 strained-state relaxations. Neither count includes preparing the stationary structures. The pressure route predicts a local tangent only. Finite-loading curves contain information about nonlinear behavior. Comparing their costs as equivalent end-to-end tasks would be misleading.

From the study folder, run `python -B response/verify.py` with NumPy. To regenerate with the study's LAMMPS installation, point `ROOT` at the folder of potential subdirectories and `STATES` at the outputs of `prepare.py`. Use a new output filename. Recorded versions were LAMMPS 22 July 2025 Update 4, NumPy 2.6.0 and SciPy 1.18.1, with one MPI rank and one BLAS thread. We minimize the strained states using L-BFGS-B with a 400-iteration cap and assess the final unprojected residual independently of the optimizer stop flag.

```sh
PYTHONPATH=".:${PYTHONPATH:-}" python -B response/response.py "$ROOT" "$STATES/Cu8.npz" fresh.json
python -B response/verify.py fresh.json
```

The audit recomputes the tensor from the saved pressures by separating volumetric, diagonal deviatoric and shear components. It checks the load matrices, energy secants, residual force records, quoted precision of the scalar benchmark and the directional discrepancy. It does not rerun the relaxation. The comparison tolerances are numerical replay checks chosen after the calculations.
