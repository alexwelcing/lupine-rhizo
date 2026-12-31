# Adaptive spectral exploration

**Review question** · Can a count of unstable modes tell us where to spend the next force calculation? Start with [two worked examples](archive/README.md#two-examples-to-inspect-first). Then read the [derivation, numerical allowance and controls](methods.md). The planning record is in [PLAN.md](PLAN.md) and [FOLLOWUP.md](FOLLOWUP.md). The selection was retrospective. The holdout calculations on the fine path are new numerical checks using the same embedded-atom model.

## Trace one result

1. **Choose a challenge.** The four-atom first AgNi random endpoint is already unstable elsewhere. On the segment q = (t, ¼, ¾), t in [¼, ½], both ends have a count of zero. The 8³ midpoint has two modes below the working threshold of −0.0025 THz². This was the only structure in the 102-case panel with such a hidden midpoint. The [panel replay](archive/) gives the denominator and symmetry caveats.
2. **Predict before testing.** From the 16³ response at each displacement, construct the finite Fourier path. The algorithm visits 93 intervals per step, retaining four small unresolved intervals. The remaining counts follow 0 → 1 → 2 → 1 → 0. This is a floating-point test with an assumed 10⁻⁵ THz² allowance. Each single-mode region suggests a rational probe. Enumerate common denominators of the transverse coordinates, then select the smallest denominator admitting an interior numerator.
3. **Challenge the model.** A separate 64 × 4 × 4 calculation has 17 samples on the segment and misses both one-mode intervals. At q = (19,17,51)/68 and (32,17,51)/68, the independent 68-cell and 1,088-cell geometries agree on the count. In both examples there are **two** imaginary frequencies and only **one** beyond the working cutoff. See [the full signed values](results/target.json). A [symmetry check](symmetry.md) shows why both calculations matter. The probes nearly mirror one another, yet the model counts differ near the edges. Treat them as a correlated pair.
4. **Check the sign physically within the model.** At the earlier midpoint (3,2,6)/8, the three lowest signed frequencies are −0.850, −0.846 and +3.143 THz. Both signs of displacement lower the energy for each of the first two eigenvectors and raise it for the third. The [energy pairs](records/curvature.csv) use a 32-atom cell, sine and cosine displacements, and two amplitudes. This result is local to the chosen force field.

## Replay or change the calculation

Run from this directory with the parent [dependencies](../requirements.txt). The default replay is offline and read-only.

```sh
python -B archive/verify.py
python -B verify.py
```

The second command Fourier-transforms all 20,480 stored responses, compares Hermitian pivot counts and real doubled counts with full spectra, and uses the underlying force data to reproduce the adaptive regions and both proposed fractions. It recomputes curvature from the saved energy differences. It deliberately rejects a bad origin, incompatible or repeated images and singular pivots. It tests a scalar path that touches the threshold and returns unresolved at the depth limit. The [rational reference](rational.py) also exercises the zero-diagonal edge case. To work with other Fourier families start in [spectral.py](spectral.py).

### Optional fresh forces and energies

Use Python 3.12 with an MPI runtime compatible with the LAMMPS wheel. This run needs a CPU and the four Foiles potential tables included in that wheel. Run a single MPI rank. Choose a new path on every run. The command refuses to overwrite existing output.

```sh
python -m pip install -r requirements-forces.txt
export OMP_NUM_THREADS=1 OPENBLAS_NUM_THREADS=1 MKL_NUM_THREADS=1
python -B regenerate.py ../../../../fresh-run
python -B verify.py --records ../../../../fresh-run
```

The generator uses [exact saved model coordinates](structures.json), checks the potential hashes and computes central force differences and total energies. It reuses the integer cell choices, then verifies the resulting matrices against the retained evidence. To repeat the selection independently, run the default verifier first. Create new run output outside the handoff when distributing it. This calculation does not repeat the entire discovery and relaxation campaign.

## File and unit conventions

* [structures.json](structures.json) gives symbols, Cartesian positions and cell rows in Å, original input digests, and SHA-256 of the LAMMPS Ag, Cu, Ni and Pt u3 tables. These four structures were generated in the Rhizo virtual alloy study. The source digests are also recorded in [archive/sources.csv](archive/sources.csv). LAMMPS uses `pair_style eam` with elemental mixing. Displacement suffixes 0 and 1 mean 0.00025 and 0.000125 Å.
* [records/](records/) contains numerical arrays readable with `numpy.load(..., allow_pickle=False)`. Every NPZ holds `phi`, `step` in Å and `peak` in eV/Å. The last axes of `phi` index responding and displaced Cartesian degrees of freedom. Entries include mass normalization and the conversion to THz². Leading axes are image indices for rectangular grids. Target files instead store one image axis, integer cell rows `B`, and integer offsets `tr`. Always subtract the source offset. The matrices use the response to displacing the first image.
* [results/path.json](results/path.json) records the dyadic intervals, unresolved gaps and separate holdout points. [results/uncentered.json](results/uncentered.json) preserves the **failed** first comparison. Reusing absolute offsets caused an anti-Hermitian residual near 49.84 THz². Do not include this artifact in physical results. The corrected convention and rejection test are in [verify.py](verify.py).
* [results/inertia.json](results/inertia.json) and [the repeat](results/inertia-repeat.json) preserve historical timings. The newer replay uses a direct Hermitian solve for each 2 × 2 pivot plus a singularity guard. Use the timing files as observations of the initial implementation. Time a new implementation separately before comparing speed. [results/rational.json](results/rational.json) records checks at three thresholds on each of four compact matrices. Exact arithmetic covers the rationalized inputs.
* Source data and transformations by Lupine Science under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). See the [Foiles potential](https://doi.org/10.1103/PhysRevB.33.7983), [ASE](https://ase-lib.org/) and [LAMMPS EAM](https://docs.lammps.org/pair_eam.html). No potential files are redistributed.
