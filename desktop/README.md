# Lupine

**Lupine is a native desktop lab for investigating precision loss in materials calculations.** It opens directly on 1,238 pairs of lithium halide energies. The study, its source information and a recorded molecular dynamics experiment work offline. No account, GPU or simulation package is required to explore them.

## Try the finding

1. In **Precision study**, start on frame 1402 and reference 120. The 64-bit energy gap is 717.366638 meV per cell. Rounding both totals to 32 bits first yields 710.937500 meV.
2. Select **Subtract first**. The stored gap is now 717.366636 meV. Use **Magnify errors** to see the remaining deviations. At the reference settings, rounding first puts **174 of 1,238** pairs outside the 1.5 meV tolerance. Subtracting first puts **zero** outside.
3. Click a point or use the arrow keys to inspect other frames. Diamonds mark absolute errors strictly above tolerance. Change **Offset** to add the same energy to both totals. The gap stays constant in exact arithmetic while the rounding errors change. **Reset** restores the example.
4. Choose **Save study**. The JSON file contains the settings, selected frame, attribution, input fingerprint, both calculations and all the energy pairs. **Open study** recalculates everything from the embedded source before restoring the view. A changed value, a different source or even reformatting the file prevents a match. This is a reproducibility check. It cannot establish who created a document.

The numerical comparison is against the difference of the two stored 64-bit energies. It gives no estimate of the accuracy of the original calculations or the material's ion migration barrier. See [study design, data and attribution](research/README.md).

The separate Lupine research archive includes `Lupine.Precision.checked` in `method/generated/Panel.lean`, an axiom-free Lean check of both rounding orders for these 1,238 encoded pairs at the reference settings. Its scope is the finite arithmetic on the supplied integer inputs. The app, input conversion and hardware remain outside that proof.

## Install

The 0.1.1 Windows update splits the precision plot into smaller drawing paths to keep overlapping markers responsive. The study file format and numerical calculations are unchanged.

| Platform | Local packages and requirements |
| --- | --- |
| Linux | Use the matching Debian package or extract the tarball and run `./lupine`. For a per-user launcher, run `python3 install.py` from the extracted folder. Requires GTK 4.14+ and compatible system libraries. |
| Windows x64 | Use the per-user installer or extract the portable ZIP and open `Lupine.exe`. Requires Windows 10 version 1809 or newer. |
| macOS 14+ | On a Mac with Rust and Xcode command line tools, open `packaging/Build Lupine.command`. Open the resulting disk image and drag Lupine to Applications. |

These are local builds. The Windows package is unsigned. The Mac build uses ad hoc signing. See the [packaging guide](packaging/README.md) for checksums, platform tools, installation, updates and removal.

If you received an experimental macOS archive built on Linux, read the [Mac testing notes](packaging/macos/Read%20me%20first.txt). Launch and interface behavior remain unverified on a Mac. For everyday use, build the disk image on macOS as described above.

## Run the dynamics lab

The dark viewer initially shows an archived, two-particle LAMMPS trajectory. Press **Play**, select a sample on the trace or use the arrow keys. Toggle **Energy drift** to inspect the change in total energy. This dimer is an independent test of the local simulator.

Choose an environment, browse for a trusted executable or leave the path blank for discovery, then press **Check environment**. Checking starts the selected program with your permissions. Lupine remembers the environment and paths locally and checks them again on each run.

* **LAMMPS** runs a fixed 400-step Lennard-Jones dimer. The adapter checks 81 samples against an independent velocity-Verlet calculation. The desktop also compares them with the archived trace.
* **PyTorch + TensorLean** uses a Python environment with CPU-capable PyTorch. It runs the dimer and repeats the original precision study at zero offset and 1.5 meV, regardless of the current exploratory settings. Lupine compares the SHA-256 digest of all 3,714 computed gaps against its own calculation and checks hashes of recorded TensorLean evidence. You can optionally compare the research archive's proof folder. No Lean compiler runs in the app and no end-to-end proof is claimed.

**Save run** exports a separate JSON receipt of a successful local run, including the trajectory, version, input fingerprint and acceptance measurements. Run receipts are for inspection in other tools. Only study documents can be opened in Lupine. See [engine setup and validation](engines/README.md).

## Build and verify

Lupine uses [Native Shell 0.9.0](https://nsh.dev/docs/rust/) directly from Rust. The desktop executable includes the study, native Canvas charts and local checks. It uses GTK on Linux, AppKit on macOS and Win32 on Windows. Install Rust 1.97+ with Cargo and your [platform build dependencies](packaging/README.md#build-from-source). The reference compiler is Rust 1.98.1.

```sh
cargo build --release --locked
cargo test --release --workspace --locked
cargo run --release --locked
```

A display is unnecessary for the command-line checks. The first three commands below work offline without external engines. Use a new path when saving. The last two commands run local programs you supply.

```sh
./target/release/lupine --self-test
./target/release/lupine --save-study reference.lupine.json
./target/release/lupine --verify reference.lupine.json
./target/release/lupine --check-lammps /absolute/path/to/lmp
./target/release/lupine --check-pytorch /absolute/path/to/venv/bin/python
```

The v1 reference file at frame 1402 has SHA-256 `d47ea7b627f93fefef32059c5d400afde2c387f11f2b64de99b14ba4b94af135`. The self-test checks this document, the input data and the raw gap results against fixed digests. The separate `output_sha256` field lets you compare results with another implementation. Hash one little-endian binary64 reference gap followed by two binary32 stored gaps per pair, in eV, in measurement order. Python's `struct.pack("<dff", reference, round_first, subtract_first)` gives those 16 bytes for each pair.

For an installed Linux copy, use `lupine-desktop`. On Windows the executable is `Lupine.exe`. To generate native installation packages from a checkout, run `python3 packaging/build.py --preflight` and then `python3 packaging/build.py` on the target platform.

## Data credit

Davide Tisi, Sergey Pozdnyakov and Michele Ceriotti, [Mechanistic study of mixed lithium halides solid state electrolytes](https://doi.org/10.24435/materialscloud:6r-r1). Materials Cloud Archive 2026.157, [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Lupine derived the pairs and performed the precision analysis. No endorsement is implied. [Dependency notices](packaging/THIRD-PARTY.txt) and the [TensorLean license](engines/data/LICENSE-TensorLean) accompany the source.
