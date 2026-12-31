# Reproduce the lab comparisons

[Overview](README.md) · [Vacancy methods](vacancy/) · [Lithium source rebuild](titanate/README.md#rebuild-from-source)

## 1 · Review the evidence offline

Download the [complete review ZIP](https://raw.githubusercontent.com/alexwelcing/lupine-rhizo/refs/heads/research/vif-gln-correspondence/replication/Lupine-VIF-GLN.zip), extract it and open a terminal in `Lupine-VIF-GLN`. Use Python 3.12. The first two packages are NumPy and SciPy. No materials code, cluster account, VASP license or model download is needed for this review.

```sh
python -m venv ../review
. ../review/bin/activate
python -m pip install -r requirements.txt
python -B verify.py --only benchmarks > ../review.json
```

The outer command verifies the file manifest. Expect `passed` to be true. In the receipt inspect `benchmarks.vacancy.force_test.Cu`, `benchmarks.vacancy.witness`, `benchmarks.vacancy.stress` and `benchmarks.titanate.reference`. The default checks the paired force data component by component, reconstructs the small-cell spectra and validates the larger run records. It does not rerun the original simulations or time trials.

For the larger Hessians run the following from the same directory. Allow several GB of RAM. In this mode the JSON is the benchmark object itself.

```sh
python -B benchmarks/verify.py --deep > ../deep.json
```

The deeper replay reconstructs the full Cartesian matrices, translation correction, character blocks, spectra by sector, determinant check and frequency products from saved probes. The dense all-mode solver is rerun on the 255-atom cells. Full timings on larger cells require the separate command below.

## 2 · Repeat the main performance experiment

From `Lupine-VIF-GLN/benchmarks/vacancy` use a new 64-bit Linux environment. The commands below use the Python wheels, one MPI rank, and one numerical thread. CPU scheduling affects elapsed time. The output directory must be fresh. The pinned [model table](vacancy/models.json) lists the expected filenames and digests.

```sh
python -m venv ../../../lab-env
. ../../../lab-env/bin/activate
python -m pip install -r requirements.txt
export LD_LIBRARY_PATH="$VIRTUAL_ENV/lib:${LD_LIBRARY_PATH:-}"
export OPENBLAS_NUM_THREADS=1 OMP_NUM_THREADS=1 MKL_NUM_THREADS=1
work=$(mktemp -d)
python -B fetch.py "$work/potentials"
python -B pack.py "$work/potentials" states . Cu8 phonopy "$work/trials.json"
```

[fetch.py](vacancy/fetch.py) downloads three digest-checked EAM tables from a [pinned Rhizo revision](https://github.com/alexwelcing/lupine-rhizo/tree/253a461e39fb82b5a3191298799ef0fd2ddc25b2/distill/lammps_runs). If a checkout is already available, use its `distill/lammps_runs` directory instead. These tabulations by C. A. Becker for NIST retain the original authors’ terms. [Cu source](https://www.ctcms.nist.gov/potentials/Download/2001--Mishin-Y-Mehl-M-J-Papaconstantopoulos-D-A-et-al--Cu-1/2/Cu01.eam.alloy) · [Al source](https://www.ctcms.nist.gov/potentials/Download/1999--Mishin-Y-Farkas-D-Mehl-M-J-Papaconstantopoulos-D-A--Al/2/Al99.eam.alloy) · [Ni source](https://www.ctcms.nist.gov/potentials/Download/1999--Mishin-Y-Farkas-D-Mehl-M-J-Papaconstantopoulos-D-A--Ni/2/Ni99.eam.alloy). We checked the file hashes against NIST.

Expect 314 → 158 calls at the minimum and 1,656 → 829 at the saddle. [pack.py](vacancy/pack.py) aborts above $10^{-8}$ eV/Å absolute component error. To make one quick comparison, append `--repeat 1`. Keep that timing separate from the three-trial record.

The [Phonopy directions](vacancy/seeds.json) and [counts](vacancy/phonopy_counts.json) can be regenerated. The [separate witness run](vacancy/witness.py) saves independently measured force changes for each individual probe and combined batch. Its reference is shared and its timing is excluded. The original counts include separate reference calls on each side for fairness.

```sh
python -B phonopy_counts.py states --seeds "$work/seeds.json" > "$work/counts.json"
python -B witness.py "$work/potentials" states "$work/witness"
python -B transfer.py "$work/potentials" "$work/transfer" "$work/Al8.json" Al
python -B transfer.py "$work/potentials" "$work/transfer" "$work/Ni8.json" Ni
```

## 3 · Rebuild the stationary states and spectra

These longer checks are independent of the force timing. Generating all the data includes thousands of separate calculations. Keep the fresh outputs. A failed relaxation or lost symmetry warrants investigation. Last digits can depend on the platform and optimizer.

```sh
root="$work/potentials"
python -B prepare.py "$root" "$work/states"
python -B downhill.py "$root" "$work/states" > "$work/downhill.json"
python -B band.py "$root" "$work/states" "$work/band.json"
python -B sensitivity.py "$root" "$work/states" "$work/sweep.json"
PYTHONPATH=. python -B response/response.py "$root" "$work/states/Cu8.npz" "$work/response.json"
python -B response/verify.py "$work/response.json"

python -B measure.py "$root" "$work/states" "$work/matrices" Cu4 Al4 Ni4 Cu5 Cu6 Cu8
python -B measure.py "$root" "$work/states" "$work/matrices" Cu4 --step .0005
python -B measure.py "$root" "$work/states" "$work/matrices" Cu4 --step .002
python -B timings.py "$work/matrices" "$work/timings"
```

To retime just the largest case on the distributed inputs run `python -B timings.py responses "$work/one" Cu8-1000`. Report the BLAS, CPU configuration, run order, number of threads, solver versions, elapsed times and numerical differences. The original [trial records](vacancy/timings/) include all repetitions. The [protocol history](vacancy/PROTOCOL.md) records when we added comparisons and which initial checks motivated them.

## 4 · Verify the independent lithium data

The [titanate folder](titanate/) includes CC BY 4.0 extracts, primary and supplementary references, and reproduction commands. [The extraction](titanate/extract.py) and [the separate output reader](titanate/receipts.py) recheck the 40 MB archive before reading any results. The two scripts use standard Python only. We omit proprietary program inputs and raw simulation logs.
