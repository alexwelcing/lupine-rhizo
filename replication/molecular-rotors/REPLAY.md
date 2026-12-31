# Reproducing the molecular study

[Main findings](README.md) · [Methods note](Rotor.pdf) · [Design ledger](ledger.json) · [Physical references](SOURCES.md) · [PBE details](dft/README.md)

## 1. Replay existing data without electronic software

Start in `replication/molecular-rotors` or the extracted `Rhizo-Diaminobiphenyl` folder. Use a clean Python 3.12 environment. The first command installs the two required numerical libraries. With those installed, the audit runs offline.

```sh
python -m pip install --only-binary=:all: -r requirements.txt
python -B audit_all.py
```

The audit checks SHA-256 for distributed files and the separate study plans. It regenerates five JSON reports, compares fields, runs ten unit tests and seven deliberate corruptions of PBE records, and verifies the XYZ export. For file integrity alone, run `sha256sum -c SHA256SUMS`. These digests detect changes relative to this distribution. They provide neither external registration nor independent authentication.

| Command | Archived report | Question |
|---|---|---|
| `python -B verify.py` | [results.json](results.json) | Did the original numerical and timing conditions all pass? |
| `python -B followup.py` | [followup.json](followup.json) | Where do both signs of each unstable mode lead before and after the free Newton step? |
| `python -B dft/verify.py` | [dft/comparison.json](dft/comparison.json) | Do the three fixed-pose PBE records agree internally on two grids? |
| `python -B dft/alternate.py` | [dft/splitting.json](dft/splitting.json) | How do the two minimum candidates compare at fixed-geometry PBE? |
| `python -B supplement.py` | [supplement.json](supplement.json) | What happens near the geometric cutoff and on a second timing run? |

The combined audit checks stored results to floating-point tolerance after recomputation. The numerical decisions use the strict [protocol](PROTOCOL.md) thresholds before serialization. This audit cannot reconstruct the wall clock or independently establish that an archived gradient comes from the stated Hamiltonian. Regenerate the electronic data to test that assumption.

## 2. Generate a fresh sample

The archived platform was Linux x86-64, Python 3.12.14. See [the environment record](timing.json). Set one thread **before** importing NumPy. The commands use fresh paths. To match the clock conditions, pin each timing command to a single available logical CPU, for example `taskset -c 0 python -B measure.py "$d"` if core 0 is available.

```sh
python -m pip install --only-binary=:all: -r electronic.txt
export OPENBLAS_NUM_THREADS=1 MKL_NUM_THREADS=1 BLIS_NUM_THREADS=1
export OMP_NUM_THREADS=1 NUMEXPR_NUM_THREADS=1
d=$(mktemp -d)
python -B molecule.py "$d"
python -B measure.py "$d"
python -B controls.py "$d"
python -B verify.py "$d"
python -B release.py "$d"
python -B stationary.py "$d"
python -B scan.py "$d"
python -B followup.py "$d"
python -B supplement.py --folder "$d" --collect
mkdir "$d/repeat"
cp "$d/structures.npz" "$d/controls.npz" "$d/states.json" "$d/repeat/"
python -B measure.py "$d/repeat"
python -B supplement.py --folder "$d"
```

To isolate model variation from optimization differences, copy the archived `structures.npz` and `states.json` to the new folder instead of running `molecule.py`. Exact optimizer termination, mode signs very close to zero, and timings can vary by build. The verifier expects the same molecule, coordinate convention, three named states, signed group and probe counts. A failed threshold on a rerun remains a separate outcome.

For a fresh PBE check at the archived coordinates, install [the PBE requirements](dft/requirements.txt) and follow [the calculation instructions](dft/README.md). For new coordinates, still from this directory, use `python -B dft/run.py --input "$d/structures.npz" --output "$d/pbe"`, `python -B dft/verify.py --input "$d/structures.npz" --records "$d/pbe"` and `python -B dft/alternate.py --run --folder "$d" --records "$d/pbe"` after generating the downhill endpoints. Do not compare absolute energies across geometries as a test of the solver.

## 3. Inspect a gradient or geometry

[structures.xyz](structures.xyz) contains the original three poses, the separately relaxed alternate minimum and two refined saddles, in that order. All six frames use Å. Nitrogens are rows 10 and 23 in zero-based atom indexing. Coordinates and species for calculations come from [structures.npz](structures.npz). The [geometry report](states.json) includes termination messages and forces.

- `trials.npz` stores each complete signed-gradient array under `{pair}_{arm}_{pose}`, plus the timed eigenvalues and positive log product. Pairs run from 0 to 5. Each row is an electronic gradient in eV/Å, flattened by site, then x, y, z. Even rows are plus and odd rows minus. The reduced arm evaluates the first 13 sites. The `repeat` directory is a distinct set of clocks and probes, with byte-identical controls and structures.
- `controls.npz` includes equilibrium gradients and energies, the two broken-geometry stencils, and direct half-step and double-step stencils for the reference minimum. `boundary.npz` contains the three additional two-arm tests.
- `releases.npz` and `stationary.npz` contain new complete stencils and the two downhill endpoints for each pose. `profile.npz` retains coordinates, energies, gradients and a direct Hessian stencil for the independently inverted minimum. [profile.json](profile.json) records every scan optimization.

```python
import numpy as np
from modecheck import inspect_state

with np.load("trials.npz") as probes, np.load("structures.npz") as poses:
    g = probes["0_direct_minimum"]
    hessian = (g[::2] - g[1::2]).T / 0.002
    check = inspect_state(poses["minimum"], poses["numbers"], hessian)
    print(check["lowest_cm"], check["negative"])  # about 53.511 and 0
```

The [paper renderer](paper.py) uses ReportLab 4.4.9, NumPy and DejaVu fonts. Set `DEJAVU_DIR` if the font files are outside the usual Linux directory. Run `python -B paper.py review.pdf` to reproduce the note. The figures read the archived coordinates, primary clocks and scan. Text and rounded tables describe this specific run.
