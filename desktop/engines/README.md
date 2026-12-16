# Local simulation environments

Use the archived dimer or the precision study without installing a simulator.
For a live run choose an environment, check its executable, then run the
experiment. Use only programs and Python environments you trust. A check
starts the chosen program with the permissions of the desktop user.

* **LAMMPS.** Select a local LAMMPS executable with the atomic, lj/cut and nve
  styles. Automatic discovery tries lmp, lmp_serial, lmp_mpi and lammps on
  PATH. The [LAMMPS installation guide](https://docs.lammps.org/Install.html)
  lists packages for each platform.
* **PyTorch + TensorLean.** Select the Python 3 interpreter of a virtual
  environment with [PyTorch installed](https://pytorch.org/get-started/locally/).
  CPU support is sufficient. Automatic discovery tries python3 and python,
  preferring python on Windows. Isolated mode ignores PYTHONPATH and user
  site packages. A Python environment installed with pip --user alone may
  need a virtual environment instead. The optional source comparison is
  described below.

Supply absolute paths without flags. Use actual .exe files on Windows. Paths
from desktop launchers can differ from a terminal's PATH. An invalid explicit
path fails the check. No dependency is installed by the adapter. Both inputs
are built into the application. Each child runs in a fresh work directory
with one CPU thread requested, no shell and a 60-second time limit. Combined
output above 512 KiB stops the process. A stopped run returns no samples.

For a headless check use `lupine --check-lammps [EXE]` or
`lupine --check-pytorch [PYTHON] [PROOF_DIR]`. Brackets mark optional
arguments. These checks run the same fixed experiments as the desktop app.

## Dimer experiment

Two particles start at x = −0.6 and +0.6 with zero velocity. The pair
potential is U(r) = 4(r⁻¹² − r⁻⁶), with unit mass, σ and ε. The equilibrium
separation is 2^(1/6) σ. LAMMPS uses a periodic box of side 8 σ and a cutoff
of 2.5 σ. The separation remains below the cutoff, with no periodic image
inside the interaction range. PyTorch uses the same collinear motion and
obtains forces by differentiating the pair potential in double precision.

Both runs take 400 velocity-Verlet steps without a thermostat. One step
lasts 0.005 τ, with τ = σ√(m/ε). Samples every fifth step include both
endpoints. The 81 rows report separation in σ and whole-pair energies in ε.
The app independently advances the relative coordinate with reduced mass
1/2. Each sampled value must agree within 10⁻⁸ in its reduced units, and
maximum sampled |E − E₀| must stay below 0.0001 ε.

The offline trace in data/lammps-10-dec-2025.tsv came from LAMMPS 10 Dec
2025 running inputs/dimer.in. Columns are step, separation, potential,
kinetic and total energy. Peak sampled drift was 0.00007237344 ε. This
two-particle example checks the local simulation environment. It makes no
prediction for the materials in the study.

See [Lennard-Jones units](https://docs.lammps.org/units.html),
[the NVE integrator](https://docs.lammps.org/fix_nve.html),
[pair interactions](https://docs.lammps.org/pair_lj.html) and
[torch.autograd.grad](https://docs.pytorch.org/docs/stable/generated/torch.autograd.grad.html).

## PyTorch readout and TensorLean evidence

PyTorch also repeats the reference study on all 1,238 pairs with zero
energy offset. It counts errors strictly above 1.5 meV per cell. Rounding
each total first gives 174 exceedances. Rounding the difference gives zero.
A separate synthetic case from the TensorLean counterexample gives a
3.90625 meV subtraction error. The Rust check pins the input and a digest
of every output. Each output row encodes the binary64 difference, the
round-first binary32 difference and the subtract-first binary32 result in
that order, little endian. The study documentation includes the source
data attribution, pairing rules and limits of the measurement.

[TensorLean](https://github.com/TensorLean/TensorLean) evidence concerns
specific PTX subtraction kernels. The desktop verifies SHA-256 digests of
the recorded Lean 4.34.1 log, target module, source manifest and study CSV.
It does not rerun Lean or certify PyTorch, the dimer, a GPU or the source
energies. The recorded L4 instruction trees matched the corresponding
sm_90 bodies. The parser rejected the T4 target.

For an additional byte-for-byte comparison, select the extracted research
archive's proof folder or the root of a TensorLean checkout containing the
Lupine-specific sources. The ten required files appear in
data/tensorlean.sha256. A stock upstream clone lacks the project additions.
The portable proof folder omits the specs/ and proofs/ prefixes and also
contains Targets.lean. Leave the field blank for the embedded evidence
alone. A missing or changed file in a selected folder fails the check.

The source distribution includes the archived log in data/lean.txt and
an inspection copy of data/Targets.lean. Rebuilding it needs the companion
research archive with its relative paths and PTX files. The underlying
TensorLean source revision is 556eadc55b2ff97412ace2b1808d55bb6a0f727f
and the proofs revision is 5c667e2cea87b8af7e4ff517b1c3a22af4940897.
The TensorLean license is reproduced in data/LICENSE-TensorLean and in
the packaged notices.
