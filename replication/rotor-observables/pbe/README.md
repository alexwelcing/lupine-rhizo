# Does the small electronic gap survive a change of geometry?

The earlier [molecular-rotors study](https://github.com/alexwelcing/lupine-rhizo/tree/9cd4792fb68deb90b9d0788c77209e9152eaff54/replication/molecular-rotors) found two candidate minimum geometries by GFN2-xTB. A calculation at fixed coordinates put the second about 0.015 kcal/mol below the first at PBE. This follow-up tests two different statements. Are those coordinates stationary for PBE? Can a change confined to terminal hydrogens alter that ordering?

[Stationarity design](DESIGN.md) · [Perturbation design](SENSITIVITY.md) · [Source inputs](inputs/) · [Analytic results](gradients.json) · [Frozen prediction](challenge/forecast.json) · [Nonlinear test](sensitivity.json)

## Stationarity

**Both xTB minimum candidates fail the PBE force test by more than three orders of magnitude.** The largest forces in both candidates occur on the bridge carbons. Geometry stationarity uses a maximum atomic force below 0.0001 eV/Å. This working criterion comes from the earlier xTB calculation. Neither a small electronic convergence residual nor a small difference in energy between structures implies stationarity.

| Input geometry | Peak force, grid 1 | Peak force, grid 2 | Rigid twist slope, grid 1 → 2 |
|---|---:|---:|---:|
| Reference minimum | 0.48628 | 0.48758 | +0.2526 → +0.4404 |
| Aligned alternative minimum | 0.48587 | 0.48719 | +0.2510 → +0.4357 |
| Planar rings | 0.45246 | 0.45453 | +1.29 × 10⁻⁶ → +7.31 × 10⁻⁷ |
| Perpendicular rings | 0.57231 | 0.56254 | −0.00506 → −0.00554 |

Forces are in eV/Å. Rigid twist slopes are in kcal mol⁻¹ rad⁻¹. For both candidate minima the signed slopes favor slightly smaller angles locally. Their magnitudes change substantially with the numerical grid. At grid 2, moving 0.001 Å at the most displaced atom along the internal steepest descent direction changes each angle by about −0.0067°. The linear energy estimate is about −0.1615 kcal/mol for each geometry. Both have a large relaxation drive. Subtracting one shared scale would tell us little about the eventual difference between relaxed energies.

The planar geometry gives an instructive counterexample. Its rigid torsional derivative is almost zero on both grids. The largest atomic force at grid 2 is still 0.455 eV/Å, on a ring hydrogen. A one-coordinate slope cannot establish a stationary structure. All eight original PBE total energies reproduced to the precision stored in the source files. The largest change in any force vector between the grids was 0.0195 eV/Å or less.

We used restricted closed-shell PBE with spherical `6-311G**` and the `def2-universal-jfit` Coulomb fit. The calculation repeats the grid 1 then grid 2 self-consistent solutions in PySCF without imposed symmetry. At each grid we evaluate all 78 Cartesian nuclear derivatives with both atom-centered quadrature response and auxiliary-basis response. The net torque can remain nonzero at finite angular quadrature. The archived net force and torque norms and the changes between grids expose these residuals. The records include electronic energy components, SCF residuals, electron trace, geometry hashes and complete gradients in hartree/bohr. The offline audit compares the new energies against the saved values for the same pose and grid. An orbital optimization residual measures SCF convergence, while a nuclear gradient measures the slope of energy with respect to atomic positions. Only the second tests geometry stationarity.

[structures.npz](inputs/structures.npz) holds the original xTB reference, coplanar and perpendicular poses. [alternate.npz](inputs/alternate.npz) contains the alternative xTB release endpoint after the earlier carbon alignment and site relabeling. This is a separate geometry from the symmetry-constrained scan point. No PBE structure was relaxed. The fixed-angle poses keep the old names even if the forces are large.

The internal descent diagnostic uses the Euclidean Cartesian gradient with the six infinitesimal rigid motions projected away. Displace opposite to this gradient and scale the largest atomic motion to 0.001 Å. We report the linear energy change $g^T\Delta X$ and the actual change of the geometric angle under that constructed step. We did not evaluate the nonlinear energy of this all-atom step. The rigid torsional derivative uses a different direction. It turns the first 13 sites by half a radian per unit angle and the last 13 by the opposite amount about the bridge from atom 0 to 13. No internal angles within either half change. The sign refers to the directed inter-ring angle in the input frame.

## A fixed-torsion challenge

The gap convention throughout is alternative minus reference. The terminal-hydrogen gradients give a **linear tie radius of 0.00022024 Å** on grid 2. At twice that radius, **0.00044048 Å per hydrogen**, the first-order model predicts that the sign reverses. We used the same two sets of displaced coordinates at both grids.

**Both electronic evaluations reproduced the predicted reversal.** All quantities below are in kcal/mol. Each endpoint change is its displaced energy minus its initial energy. The gap change is the alternative change minus the reference change.

| Grid | Initial gap | Predicted gap | Observed gap | Reference change | Alternative change |
|---|---:|---:|---:|---:|---:|
| 1 | −0.01428230 | +0.01463588 | +0.01463726 | −0.01408395 | +0.01483560 |
| 2 | −0.01459058 | +0.01459058 | +0.01459076 | −0.01421552 | +0.01496582 |

The tiny 1.81 × 10⁻⁷ kcal/mol discrepancy in the second-grid gap reflects cancellation. Both individual energy changes depart from their linear predictions by about +0.000380 kcal/mol. The displayed digits allow numerical comparison. The test does not establish physical accuracy to that precision, continuity along the entire path or a change in equilibrium ordering.

The displacement primarily changes N–H bond lengths. Each of the four lengths increases by about 0.000424 Å at the reference geometry and decreases by about the same amount at the alternative. The carbon skeletons and their ring angles remain unchanged. The observed change includes bond stretching.

The grid 2 linear sensitivity to independent displacements is 66.25 kcal mol⁻¹ Å⁻¹. A different choice of motion gives a very different result. For matched amine flattening at both ends of both molecules, the two energy slopes are +13.645 and +13.663 kcal mol⁻¹ Å⁻¹. Their difference is only +0.0183 kcal mol⁻¹ Å⁻¹. The extremal perturbation stress-tests a hidden degree of freedom. It does not represent a likely thermal fluctuation or a noise distribution.

For each pose keep 22 atoms fixed and vary four terminal NH₂ hydrogens, rows 11, 12, 24 and 25 with zero-based indexing. The two poses differ in their heavy atoms. The comparison holds each pose's heavy atoms fixed between its original and displaced evaluations. A descriptor omitting just these hydrogens receives the same ordered pair of inputs before and after the test.

Let $A$ denote the alternative and $R$ the reference. Write $\Delta=E_A-E_R$. For independent motions of each selected atom by at most $r$ in either pose, the largest possible linear increase in the gap is

$$
\max_{\|\delta X_{pi}\|_2\le r} D\Delta[\delta X]
=r\sum_{p\in\{A,R\}}\sum_{i\in H_{\rm term}}\|g_{pi}\|_2.
$$

Cauchy–Schwarz bounds each term separately. Equality is attained by moving the alternative hydrogens parallel to their individual gradients and the reference hydrogens antiparallel to theirs. A zero gradient takes zero displacement. The absolute starting gap divided by the sum gives the linear tie radius. We fixed directions and twice that radius from grid 2 gradients, with a cap of 0.003 Å, and [committed the prediction](https://github.com/alexwelcing/lupine-rhizo/commit/7a3b9fd60cc03ebced01ff78f61d92780c1c0283) before computing any displaced energies. Both numerical grids test the same coordinates. This extremal direction models independent coordinate errors. It is deliberately different from a concerted change in both amine orientations.

The matched diagnostic shifts each hydrogen pair by an equal infinitesimal amount toward the plane through its N atom parallel to the best-fit plane of the attached carbon ring. It compares the two first derivatives along that common prescription. This derivative alone cannot predict a relaxed splitting. Neither grid is a second physical system.

### What a reduced representation can guarantee

As a separate corollary, suppose a deterministic predictor of the gap receives only the 22 retained atom positions and species for each of the two molecules. Its prediction $c$ must be identical on both cases. For the recorded gaps $\Delta_0$ and $\Delta_1$, the triangle inequality gives

$$
\max\{|c-\Delta_0|,|c-\Delta_1|\}\ge \tfrac12 |\Delta_1-\Delta_0|.
$$

The midpoint attains this bound for these two cases. The grid 2 lower bound is **0.01459067 kcal/mol**. A forced deterministic binary ranking using only those coordinates must fail on at least one of the two cases. A method can instead request the missing coordinates or abstain. The argument concerns the stated outputs of the electronic code at the recorded coordinates. It gives no lower bound on prediction error for other tasks, model classes using additional inputs or a distribution of equilibrium structures.

## Which perturbations survive the symmetry projection?

After inspecting the first derivatives we asked how the earlier sector construction acts on this observable. Write $S$ for the half-turn about z with exchange of the first and second groups of 13 sites. For a symmetric geometry and invariant differentiable energy, $Sg=g$. Since $S$ is orthogonal and involutive, the derivative along any odd displacement vanishes. Even motions of the very same atoms can still have large effects.

With each terminal hydrogen allowed to move at most $r$ and every other atom fixed, the maximal first-order energy increase in either sector is

$$
r\sum_{i\in H_{\rm term}}\left\|\left(\frac{I\pm S}{2}g\right)_i\right\|_2.
$$

The hydrogen set consists of whole exchanged pairs. Normalize each projected three-vector separately, assigning zero when the projected vector vanishes. The result has the requested parity because a rotation preserves length. This achieves the bound. The audit also computes the maximum by pairing the two end gradients explicitly.

On the symmetric reference at grid 2 the even coefficient is **33.135 kcal mol⁻¹ Å⁻¹**, compared with **1.65 × 10⁻¹⁰** for odd motions. The small odd residue is numerical. This post hoc check concerns a first derivative. An invariant energy can have nonzero second derivatives along odd displacements. Both vibrational sectors therefore matter. We test this fixed labeled action only on the reference, planar and perpendicular inputs. The aligned alternative came from a free optimization with a different site ordering on the second ring. No exact sector statement is assigned to it.

## Offline verification

Use Python 3.12 and NumPy from [requirements.txt](requirements.txt). The audit scripts use only NumPy and the standard library. The records in [inputs](inputs/) are copies from the earlier molecular study. [archived.py](archived.py) contains its input and electronic-energy checks. The stationarity and perturbation notes have separate SHA-256 commitments. Their local hashes can identify changed files but do not provide public preregistration.

```sh
python -B verify.py
python -B sensitivity.py
python -B -m unittest -v test_gradients
```

The tests independently remove angular motion with the inertia tensor, check the twist derivative by exact rigid rotations, check the extremal direction against its analytic bound, and reject modified gradients, altered forecasts and misplaced energies. Re-evaluation with an electronic code is necessary to validate the archived gradients themselves.

## Repeat all electronic calculations

From this directory use a fresh environment and the pinned packages. Use new output directories for every repeat. Record the prediction before evaluating the displaced poses.

```sh
python -m pip install -r requirements.txt
export OPENBLAS_NUM_THREADS=1 OMP_NUM_THREADS=1 MKL_NUM_THREADS=1
export BLIS_NUM_THREADS=1 NUMEXPR_NUM_THREADS=1
for p in minimum alternate planar perpendicular
do
    python -B calculate.py --pose "$p" --output rerun
done
python -B verify.py --records rerun
python -B sensitivity.py --records rerun --challenge newprobe --prepare
for p in minimum alternate
do
    python -B sensitivity.py --records rerun --challenge newprobe --pose "$p"
done
python -B sensitivity.py --records rerun --challenge newprobe
```

References include the [PBE functional](https://doi.org/10.1103/PhysRevLett.77.3865), [PySCF](https://doi.org/10.1063/5.0006074) and [Columbia's supplemental torsional calculation](https://www.columbia.edu/~lv2117/SIs/VenkataramanNature2006SI.pdf#page=6). The original work reported calculated torsional energies and measured junction conductance. Neither the hydrogen stress test nor the molecular forces here were experimental observables from that paper.
