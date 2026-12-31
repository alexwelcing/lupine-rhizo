# Reproduce the hBN study

## Offline analysis from numerical records

Use a clean copy of this directory or extract `Rhizo-hBN.zip`. From its root, with CPython 3.12 on Linux, run

```sh
python3.12 -m venv ../hbn-env
. ../hbn-env/bin/activate
python -m pip install -r requirements.txt
python -B verify.py > ../hbn-verification.json
```

Only dependency installation needs network access. The [verifier](verify.py) checks [file hashes](SHA256SUMS), reruns both experimental analyses and their tests, reconstructs all stiffness matrices, enumerates isotope classes two ways, verifies the dictionary on every mask and recomputes moments, rank bounds, sector paths, broken-symmetry intervals, dipole contrasts and strain checks. A successful replay reports `"offline_replay": "passed"`. A failed scientific prediction remains a failure in this report.

The reference uses one BLAS thread. Integer claims and discrete decisions must match. The verifier allows floating deviations of 10⁻⁶ absolute or 10⁻⁸ relative in most comparisons, relaxed to 10⁻⁴ or 10⁻⁵ for Yuan’s inverse fit. These are software tolerances. If optimization results vary, inspect the named field before changing a tolerance. File hashes check the archived inputs and outputs. Independent scientific assessment requires the additional stages below.

* [Cai](cai/README.md) and [Yuan](yuan/README.md) document the source figures, checksums, fresh digitization tools, method choices and missing data. The optional Bristol archive audit requires separately authorized data. No articles or restricted CSV files are bundled.
* [Lean replay](theory/README.md) builds the formal results separately. The Python run checks the archived source and reports by hash.
* [paper.py](paper.py) renders the brief. With NumPy, ReportLab 4.4.9 and DejaVu Sans, Serif and Sans Mono installed, run `python -B paper.py ../review.pdf`. Set `DEJAVU_DIR` to a font directory if required.

## Fresh electronic calculations

We used Quantum ESPRESSO 6.7MaX with PBE and PSLibrary 1.0.0 ultrasoft pseudopotentials. The [finite-displacement script](qe/probes.py) contains their SHA-256 digests. Install `pw.x` and `ph.x` on PATH, activate the Python environment and start in this study directory. Write all new data outside it.

```sh
set -eu
root=$PWD
out=$(mktemp -d)
cd "$out"
export OMP_NUM_THREADS=1 OPENBLAS_NUM_THREADS=1
for atom in B N; do
  curl -fLsS "https://pseudopotentials.quantum-espresso.org/upf_files/$atom.pbe-n-rrkjus_psl.1.0.0.UPF" \
    -o "$atom.n-rrkjus_psl.1.0.0.UPF"
done
for sample in bulk sheet; do
  mkdir "$sample"
  (cd "$sample" && python -B "$root/qe/probes.py" "$sample" pw.x)
done
for sample in coarse pbe fine strain; do
  mkdir "$sample"
  (cd "$sample" && pw.x -in "$root/qe/$sample/scf.in" > scf.out &&
    ph.x -in "$root/qe/phon.in" > phon.out)
  grep 'JOB DONE' "$sample/scf.out" "$sample/phon.out"
done
printf 'Fresh records in %s\n' "$out"
```

Each later run uses a 4 × 4 × 1 phonon grid. [The phonon input](qe/phon.in) runs all four irreducible points. To parallelize the higher-cutoff and dilated runs we copied the completed SCF `run` directory into three independent working directories and added `start_q,last_q` pairs (1,2), (3,3), (4,4). The matrix files were collected by q index and stripped of trailing whitespace. The `status.json` files retain SCF and response convergence summaries. Check energies, forces and matrices, including Fourier conventions, before comparing derived values. Equivalent wavevector representatives or output rounding may prevent byte-for-byte comparisons across builds.

To inspect a new run, use a **separate working copy**. Replace the corresponding `point*.json` and `sheet.dyn*` records there. Run `python -B raman.py` for the absolute comparisons and `python -B sensitivity.py` for the two sum-rule conventions. For the integer analyses run `python -B round_models.py ../integer.npz` and use this file in place of `data/integer.npz` in your working copy. It uses the translation, symmetry and mirror averages in `moments.before_rounding` followed by `np.rint(t * SCALE).astype(np.int64)`. The archive stores the rounded choices to avoid machine-dependent half ties. Replay reconstructs the pre-rounding average, checks agreement within 0.501 integer units, and verifies exact mirror, symmetry and translation identities. Keep the original archive unchanged as the comparison.

## Fresh empirical potentials

In a separate environment with NumPy, LAMMPS `2025.7.22.4.0` and its compatible MPI runtime, run from the study root

```sh
python -B stencils.py ../fresh-lammps tersoff
python -B stencils.py ../fresh-lammps extep
```

[stencils.py](stencils.py) reads the bundled LAMMPS potential files and stores their hashes with the force arrays. Compare the arrays inside the NPZ files in [data](data/). The 4 × 4 cases use all centered displacement columns, including a second step size. For the larger sheets a displaced origin on each species and each axis supplies all columns by translation. No potential file is redistributed.

## Sources and scope of use

* [Quantum ESPRESSO](https://doi.org/10.1088/0953-8984/21/39/395502) and [its extensions](https://doi.org/10.1088/1361-648X/aa8f79), [PSLibrary](https://doi.org/10.1016/j.commatsci.2014.07.043).
* [LAMMPS](https://doi.org/10.1016/j.cpc.2021.108171), [Kinaci et al.](https://doi.org/10.1103/PhysRevB.86.115410) and [Los et al.](https://doi.org/10.1103/PhysRevB.96.184108).
* First-party [code](LICENSE), [text and figures](LICENSE-CONTENT.md) and [data](LICENSE-DATA.md) follow the repository terms. Third-party work retains its own terms. See [VIF licence](theory/LICENSE-VIF), [Cai](cai/) and [Yuan](yuan/) for attribution.
