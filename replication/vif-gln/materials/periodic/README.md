# How much does the lithium migration contrast depend on geometry?

**On one 111-site Ag–F–Li path, exchanging coordinates lowers a periodic GFN1-xTB energy contrast by 7.14 eV.** At the central input image the largest forces occur on the two nearby Li and two F atoms examined in the [molecular study](../molecular/). The migrating Li itself experiences a much smaller force.

We take path 0, `mp-761269_2_1_1_-1_0`, from [the locked Z1 panel](https://github.com/alexwelcing/lupine-rhizo/blob/b652b9cb104289e997d3ef1cd777390413b2dfbc/data/candidates/z1_nebdft2k_barriers.lock.json). At indices 0, 3 and 6 we compare the supplied input path with archived relaxed structures. Each single point keeps all sites fixed. The two coordinate sets share a cell, periodicity, atom order and electronic settings.

## Two endpoint checks

Image 3 is the maximum of the archived VASP profile. Its endpoints differ by only 0.082 meV, with image 6 slightly lower. We keep both. For each coordinate set $g$ and endpoint $j$ the fixed-index contrast is

$$
C_j(g) = E_g(3)-E_g(j),\qquad j\in\{0,6\}.
$$

A positive difference $C_j(\mathrm{input})-C_j(\mathrm{relaxed})$ means that exchanging coordinates lowers the central energy relative to the endpoint. This comparison cancels a constant energy offset within either set. We keep the central index fixed here. The full seven-image range is evaluated separately below.

| GFN1-xTB accuracy setting | Endpoint | Input (eV) | Relaxed (eV) | Input − relaxed (eV) |
| --- | ---: | ---: | ---: | ---: |
| 1.0 | 0 | 7.451555 | 0.312527 | 7.139028 |
| 1.0 | 6 | 7.451555 | 0.311936 | 7.139619 |
| 0.1 | 0 | 7.451554 | 0.312527 | 7.139027 |
| 0.1 | 6 | 7.451555 | 0.311936 | 7.139619 |

The twelve GFN1-xTB single points converged in 33–43 self-consistency cycles. Tightening the numerical setting from 1.0 to 0.1 changed every contrast and difference above by at most 0.00000071 eV. The largest force-vector change over all sites and images was 0.0006024 eV/Å. The table retains extra digits to expose numerical sensitivity. Model error remains unmeasured.

**GFN2-xTB gave no matched contrast.** At accuracy 1.0, all six calculations reached the 250-cycle limit without converging, including both central images. We restricted the tighter setting to GFN1-xTB. Two exploratory GFN2 checks outside this panel also failed to converge at input image 0. Both used 100 cycles and damping 0.1. One also used electronic annealing from 0.02 Hartree with a ten-cycle hold and fifteen-cycle ramp. The outcome is specific to these settings. The second model supplies no independent check on the energy difference.

## Which atoms respond?

At image 3, consider the four partners of Li0 in the [contact protocol](../PROTOCOL.md). They occupy the top four positions by input force magnitude at both settings. The table uses the tighter setting. Each cosine compares a site's input force with its displacement from the input to the archived relaxed structure. The displacement is shorter than half the minimum possible nonzero lattice translation. Indices start at zero.

| Site | Input force norm (eV/Å) | Displacement (Å) | Force–displacement cosine |
| --- | ---: | ---: | ---: |
| Li0, migrating | 0.410 | 0.0063 | 0.523 |
| Li1 | 12.494 | 0.8158 | 0.989 |
| Li26 | 12.102 | 0.8151 | 0.987 |
| F35 | 1.896 | 0.4848 | 0.825 |
| F79 | 1.827 | 0.4849 | 0.838 |

For a group of atoms $S$, divide $\sum_{i\in S}\|F_i\|^2$ by the corresponding sum over the cell. At input image 3 the four partners account for **96.89%** of the total. Li0 contributes **0.053%**. The same four partners account for 4.42% at each input endpoint and 2.61% at relaxed image 3. The largest site force falls from 12.49 to 0.64 eV/Å between the image-3 coordinate sets. Residual forces are expected because the archived structures came from a different electronic model. An image at a constrained path maximum need not be stationary under a new model.

This descriptive check connects an isolated contact choice to the periodic force field. A fraction of squared forces does not assign a fraction of the energy or determine a migration rate. Exchanging all coordinates cannot isolate a site's energetic contribution or identify the cause of a historical GPAW–VASP difference. The [coordinate transfer test](swap.py) examines the effects of moving individual groups at the central image under the same GFN1 model. A matched DFT test would evaluate both geometry sources under each electronic protocol at these same indices and retain the residual forces.

## What changes if only four sites move?

We made eight artificial configurations of image 3 from three disjoint groups. Each digit selects initial (0) or archived relaxed (1) coordinates for **Li0**, **Li1, Li26, F35 and F79 together**, and **the other 106 atoms**, in that order. All GFN1 calculations use accuracy 0.1. We reuse the two original corner points. Two additional controls transfer just the neighboring Li sites or just the neighboring F sites.

| Transferred coordinates | Code | Energy relative to initial image 3 (eV) |
|---|---|---:|
| None | 000 | 0.000000 |
| Migrant only | 100 | −0.000509 |
| Four neighbors only | 010 | −5.523055 |
| Remaining sites only | 001 | −0.016802 |
| Migrant and neighbors | 110 | −5.523092 |
| Migrant and remaining sites | 101 | −0.017327 |
| All hosts | 011 | −7.498619 |
| All sites | 111 | −7.498676 |
| Li1 and Li26 alone | Li | −5.273995 |
| F35 and F79 alone | F | +0.156407 |

At fixed migrant coordinates the mixed difference $E_{011}-E_{010}-E_{001}+E_{000}$ is **−1.958762 eV**. Transferring the four neighbors lowers the energy by 5.523 eV on the initial background and 7.482 eV on the relaxed host background. The analogous Li–F mixed difference within the four is −0.405468 eV. The geometry effects are nonadditive. An isolated dimer cannot be assigned a share of this periodic change.

For the [complete seven-image profiles](extensions.py) we recovered the missing relaxed coordinates from LiTraj. The initial GFN1 range is 7.451555 eV. The relaxed GFN1 minimum is at image 5, **47.101 meV below the lower endpoint**. Its range is 0.359628 eV. This is why the three-index contrast of 0.312527 eV in the table above should stay labeled as a contrast.

[Transfer generator](swap.py) · [Transfer energies](transfers.json) · [Additional images](extra0.json) · [Shortlist comparison](../sampling.md)

## Calculation record

[calculate.py](calculate.py) uses [tblite](https://tblite.readthedocs.io/) with periodic boundaries in all three dimensions. The fitted tight-binding models are [GFN1-xTB](https://doi.org/10.1021/acs.jctc.7b00118) and [GFN2-xTB](https://doi.org/10.1021/acs.jctc.8b01176). Every single point starts from a fresh superposition of atomic densities. We assume a neutral cell and use `uhf=1` for one unpaired electron in the occupation count because the electron count is odd. No separate spin-polarization correction is added. Electronic filling uses 0.00095 Hartree, Broyden damping 0.4 and at most 250 cycles. The electronic filling parameter does not specify a sample temperature.

[results.json](results.json) records each geometry digest, status and iteration count. Converged records include the final printed energy and density errors, total energy in eV and every Cartesian force vector in eV/Å. The force is minus the Cartesian gradient, converted with the ASE Hartree and Bohr constants and stored to ten decimal places. RMS force divides the sum of squared vector norms by 111 before taking the square root. Unconverged records retain the failure reason and omit numerical results.

## Reproduce from this directory

The offline replay needs only NumPy. It checks geometry hashes, cell and site correspondence, force norms, net force, coverage and self-consistency status. It recomputes each available contrast, the site diagnostics and the numerical sensitivity. A successful replay checks the internal consistency of the record, including the recorded failures. It does not rerun the electronic calculations.

```sh
python -B verify.py
```

For fresh single points, use Python 3.12 in a clean environment. Choose a new output file to preserve the archived evidence.

```sh
python -m pip install numpy==2.6.0 ase==3.30.0 tblite==0.8.0
python -B calculate.py --out fresh.json
python -B verify.py --compare fresh.json
```

The script sets one thread for OpenMP, OpenBLAS and MKL. The archived run used OpenBLAS from the PySCF 2.15.1 Linux wheel in place of the BLAS linked by tblite. The commands above use the installed BLAS. Allow roughly ten minutes on a comparable system with optimized BLAS. A reference BLAS may take longer. The fresh comparison requires the same convergence outcomes and allows differences below 0.0001 eV per energy and 0.001 eV/Å per force vector. Investigate changes in convergence or larger numerical discrepancies before using the results.

The inputs derive from LiTraj [nebDFT2k](https://doi.org/10.1038/s41524-025-01571-z), with the original Materials Project structures under CC BY 4.0. See the [study notes](../README.md) for licensing and preprocessing.
