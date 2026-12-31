# Changing the electronic model on the same molecular geometries

**Question.** How close are three PBE single points on fixed GFN2-xTB structures of 4,4′-diaminobiphenyl to the free-molecule energy differences in the Columbia supplement? All atomic positions come from [the geometry archive](../structures.npz). The label `minimum` identifies the xTB reference throughout.

## Fixed-geometry energy differences

All entries are in kcal/mol above the supplied reference or are signed changes in those differences. The digits shown support numerical replay. The published values are given to one decimal place.

| Pose | Grid 1 | Grid 2 | Grid 2 − grid 1 | Published | Grid 2 − published |
| --- | ---: | ---: | ---: | ---: | ---: |
| Planar | 1.309 | 1.286 | −0.023 | 1.6 | −0.314 |
| Perpendicular | 2.672 | 2.690 | +0.018 | 2.6 | +0.090 |

Both differences changed by less than 0.05 kcal/mol under this one refinement. The planar discrepancy is larger than the grid change. Its cause remains open. Neither electronic convergence nor agreement with a rounded value establishes a stationary geometry or a barrier on the PBE surface.

## Relation to the paper

[Venkataraman et al., Nature 442, 904–907 (2006)](https://doi.org/10.1038/nature05037) study molecular junctions. [Page 6 of the supplement](https://www.columbia.edu/~lv2117/SIs/VenkataramanNature2006SI.pdf#page=6) reports a separate electronic-structure calculation for the isolated molecule. We use its `PBE/6-311G**` method label and rounded free-molecule values. These are calculated barriers. They were known before this run and were never used to adjust the inputs. The junction conductance and its angular dependence play no role in the test.

## Protocol

The [pre-calculation note](PLAN.md) sets the grid sensitivity test. Its [checksum](PLAN.sha256) identifies the file contents and carries no external timestamp.

Each single point uses restricted Kohn–Sham PBE for a neutral singlet in vacuum, with 49 doubly occupied orbitals, 324 spherical basis functions and 818 def2-universal-JFIT functions for fitting the Coulomb term. No point group is imposed. Grid level 1 starts from PySCF's MINAO guess. Level 2 starts from the converged level 1 density on each pose and is itself iterated to convergence. The default angular grid pruning is retained, with density-based point removal disabled. SCF convergence requires an energy change below 10⁻⁹ hartree and an orbital gradient norm below 10⁻⁵ in a regular iteration. The records retain both quantities and the energy components after PySCF's final diagonalization.

The difference for pose *j* on grid *g* is `627.509474 × [E(j, g) − E(minimum, g)]` in kcal/mol, with total energies in hartree. All differences use the reference energy on the **same grid**. Refinement changes the quadrature and the converged density. It cannot diagnose geometry, basis, spin-state or Coulomb-fit errors.

## Replay

Run these commands in this directory. Only NumPy is needed to replay the saved records.

```sh
python verify.py
```

The verifier binds each record to its coordinates, recomputes nuclear repulsion, adds the energy components, checks the electron count from the recorded density trace, and checks the reported convergence and grid order. The input fingerprint is SHA-256 of 26 little-endian 64-bit integer atomic numbers followed by 26 × 3 little-endian float64 coordinates in row-major order, in Å. The verifier returns `passed` for these internal checks. It reports `grid_met` separately. Neither field measures agreement with a published value. Run `python check_faults.py` for seven tests that deliberately corrupt temporary copies, including one shift that preserves the component sum but disagrees with the original calculation.

## Repeat the electronic calculations

Use an isolated Python 3.12 environment. The complete command runs sequentially with a 3,400 MB PySCF memory setting per job and writes into `rerun/`, preserving the supplied records.

```sh
python -m pip install -r requirements.txt
export OMP_NUM_THREADS=1 OPENBLAS_NUM_THREADS=1 MKL_NUM_THREADS=1
export BLIS_NUM_THREADS=1 NUMEXPR_NUM_THREADS=1
python run.py
python verify.py --records rerun --compare records
```

Each pose can also be run with `--pose minimum`, `--pose planar` or `--pose perpendicular`. Rerunning the SCF is needed to check the model evaluations independently. The optional comparison allows 10⁻⁷ hartree in any one of the six total energies for floating-point variation. This tolerance concerns reruns of the same protocol only.

## Exploratory check on the other minimum

After inspecting both downhill directions, we took the lower xTB endpoint of the perpendicular release, reversed the second ring’s indexing and used an orthogonal fit of its carbon framework to the reference. Carbon RMS displacement after alignment was 0.00195 Å. The transformation retains all internal distances. This separate check uses the same PBE settings and both grids. It leaves the original reference unchanged.

The alternative minus reference difference was −0.01428 kcal/mol on grid 1 and −0.01459 kcal/mol on grid 2. The shared sign with xTB at fixed coordinates is interesting. Other approximations and omitted thermal contributions can exceed this scale. [Inspect the record](records/alternate.json) or run `python -B alternate.py`. For a fresh calculation after generating all three original records under `rerun/`, use `python -B alternate.py --run --records rerun`. The alternate coordinates come from the lower endpoint in the original [downhill archive](../releases.npz).
