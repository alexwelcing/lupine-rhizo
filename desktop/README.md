# Lupine

**Lupine is a native desktop lab for investigating precision loss in materials calculations.** It opens on the Observatory. Select **Precision & PTX** for the 1,238 pairs of lithium halide energies. The study, its source information and a recorded molecular dynamics experiment work offline. No account, GPU or simulation package is required to explore them.

**[Download the latest release](https://github.com/alexwelcing/lupine-rhizo/releases/latest)** · [Try the offline precision demo (HTML)](https://github.com/alexwelcing/lupine-rhizo/releases/download/desktop-v1.1.0/Lupine-1.1.0-replay.html) · [Watch the app (MP4)](https://github.com/alexwelcing/lupine-rhizo/releases/download/desktop-v0.2.0/Lupine-0.2.0-walkthrough.mp4) · [Reproduce the checks](verification/README.md)

Use **Elastic Matrix** to compare model residuals against the selected reference. **Ledger & Proofs** collects the falsification study, durable runs and sources. The [1.2.0 release notes](packaging/RELEASE.md) walk through the AgCu example in **Periodic Modes**.

## Inspect a hidden periodic instability

Select **Periodic Modes** or use Ctrl+8 (Command+8 on macOS). Increase the grid from **2³** to **4³** to expose the negative AgCu mode, then select **8³**. Each map point shows the lowest signed frequency along the third reciprocal axis. Choose a point or use the column buttons to inspect its wavevector, phase and smallest compatible repeat. **Weakest wave** returns to the minimum. The left and right arrow keys change structures. Choose the numbered counter to browse all 102 examples.

**Save mode study** records the structure, grid, selected point, evidence fingerprints and calculated results. **Open study** checks the document by replaying the selections against the bundled frequencies. The same offline check works from the command line.

```sh
lupine --save-modes agcu.lupine.json
lupine --verify agcu.lupine.json
```

The [study notes](research/periodic/README.md) describe the inputs and numerical thresholds. These controls replay a finite sample. A negative mode is a reason to investigate a structure on this model. The sign alone cannot predict a real material's phase.

## Find the gap the tolerance missed

1. Select **Inspect 1 erased gap**. Frame 24 and reference 277 differ by 1.179750 meV per cell. Rounding their total energies to 32 bits first makes them equal. The amber label **Erased · within limit** marks a real loss of information inside the 1.5 meV tolerance.
2. Choose **Subtract first**. Keep the totals in double precision until they have been subtracted, then store the gap in single precision. Frame 24 keeps its gap. Across the full set, **174 → 0** shows how many errors exceed the tolerance. **Magnify errors** reveals the small errors that remain.
3. Choose **Verify all pairs**. A second implementation checks the reference and both rounded gaps using integer arithmetic. At the default settings all 3,714 values should agree. The banner reports the number of nonzero gaps lost separately from the number outside tolerance.
4. Select **Try five pairs** and **Largest error**. Row 5 is a constructed counterexample. Both orders miss by 3.906250 meV because even the difference is too large to store to this precision. Choose **Halide study** to return.

[![Frame 24 marked Erased within limit, alongside the gaps for both rounding orders](verification/erased.png)](https://github.com/alexwelcing/lupine-rhizo/releases/download/desktop-v0.2.0/Lupine-0.2.0-walkthrough.mp4)

## Check your own energies

Choose **Open CSV or study**. Use a UTF-8 CSV with either header shown below. The [five examples](research/try.csv) also work as a template.

```csv
base_ev,frame_ev
-100000,-99999.998
```

```csv
label,base_ev,frame_ev
Reversed pair,-99999.998,-100000
Equal totals,-37.875,-37.875
```

* Each row is an independent pair of total energies in eV per cell. The sign convention is `frame_ev − base_ev`. Use compatible cells, units and energy references. Lupine cannot infer those from the numbers.
* Use up to 2,048 pairs, 256 KiB and 28 characters per optional label. Provide finite values in the single-precision range. The chart uses row numbers so negative gaps and true zeros are visible. A true zero does not count as erased.
* **Save study** embeds the full CSV. It stays local. Check the contents before sharing a study. Opening a study recalculates it first. The simulation environments do not receive your pairs.
* The exact [halide CSV](research/halides.csv) reopens the reference study. Its extra provenance columns are specific to this dataset.

## Explore the reference study

1. In **Precision study**, start on frame 1402 and reference 120. The 64-bit energy gap is 717.366638 meV per cell. Rounding both totals to 32 bits first yields 710.937500 meV.
2. Select **Subtract first**. The stored gap is now 717.366636 meV. Use **Magnify errors** to see the remaining deviations. At the reference settings, rounding first puts **174 of 1,238** pairs outside the 1.5 meV tolerance. Subtracting first puts **zero** outside.
3. Click a point or use the arrow keys to inspect other frames. Diamonds mark absolute errors strictly above tolerance. Change **Offset** to add the same energy to both totals. The gap stays constant in exact arithmetic while the rounding errors change. **Reset** restores the example.
4. Choose **Save study**. The JSON file contains the settings, selected frame, attribution, input fingerprint, both calculations and all the energy pairs. **Open CSV or study** recalculates everything from the embedded source before restoring the view. A changed value, a different source or even reformatting the file prevents a match. This is a reproducibility check. It cannot establish who created a document.

The numerical comparison is against the difference of the two stored 64-bit energies. A difference between widely separated inputs may itself round in 64 bits. The exactness flag checks the subtraction of the two rounded operands separately. It gives no estimate of the accuracy of the original calculations or the material's ion migration barrier. See [study design, data and attribution](research/README.md).

The [independent replay](verification/README.md) generates a Lean check of both rounding orders on the encoded reference pairs. Its scope is the finite arithmetic on the supplied integer inputs. Input conversion, the app, hardware and arbitrary CSVs are outside this proof.

## Install

Download a package and its [SHA256SUMS](https://github.com/alexwelcing/lupine-rhizo/releases/latest/download/SHA256SUMS) from the [latest release](https://github.com/alexwelcing/lupine-rhizo/releases/latest). Check that both files are from the same version. Studies saved in 0.1.x, 0.2.x, 0.3.x, 0.8.x, 0.9.x, 1.0.x and 1.1.x remain readable.

| Platform | Local & cloud packages and requirements |
| --- | --- |
| Cloudflare WebAssembly | Build with `python3 cloudflare/build_web.py`. For the production update use the [published archive workflow](../.github/workflows/deploy-desktop.yml) with the archive SHA-256 from the release. |
| Linux | Use the matching Debian package or extract the tarball and run `./lupine`. For a per-user launcher, run `python3 install.py` from the extracted folder. Requires GTK 4.14+ and compatible system libraries. Static `x86_64-unknown-linux-musl` durable worker & operator binaries ship alongside in `Lupine-1.2.0-durable-tools-linux-x86_64-musl.tar.gz`. |
| Windows x64 | Use the per-user installer or extract the portable ZIP and open `Lupine.exe`. Requires Windows 10 version 1809 or newer. |
| macOS 14+ | Open the Universal (`arm64` + `x86_64`) `Lupine-1.2.0-macos-universal.dmg` disk image (or build locally via `packaging/Build Lupine.command`) and drag Lupine to Applications. |

The [published packages and both live CPU engines](verification/README.md#platform-status-for-020) passed on Ubuntu x64, Windows Server x64, Apple silicon and Intel Mac. Windows is unsigned. The experimental universal Mac ZIP is ad hoc signed and lacks notarization. Keep system protections enabled. See the [packaging guide](packaging/README.md) for checksums, platform tools, installation, updates and removal.

If you received an experimental macOS archive built on Linux, read the [Mac testing notes](packaging/macos/Read%20me%20first.txt). Launch and interface behavior remain unverified on a Mac. For everyday use, build the disk image on macOS as described above.

## Run the dynamics lab

The dark viewer initially shows an archived, two-particle LAMMPS trajectory. Press **Play**, select a sample on the trace or use the arrow keys. Toggle **Energy drift** to inspect the change in total energy. This dimer is an independent test of the local simulator.

Choose an environment, browse for a trusted executable or leave the path blank for discovery, then press **Check environment**. Checking starts the selected program with your permissions. Lupine remembers the environment and paths locally and checks them again on each run.

* **LAMMPS** runs a fixed 400-step Lennard-Jones dimer. The adapter checks 81 samples against an independent velocity-Verlet calculation. The desktop also compares them with the archived trace.
* **PyTorch + TensorLean** uses a Python environment with CPU-capable PyTorch. It runs the dimer and repeats the original precision study at zero offset and 1.5 meV, regardless of the current exploratory settings. Lupine compares the SHA-256 digest of all 3,714 computed gaps against its own calculation and checks hashes of recorded TensorLean evidence. You can optionally compare the research archive's proof folder. No Lean compiler runs in the app and no end-to-end proof is claimed.

**Save run** on **Dynamics lab** exports a separate JSON receipt of a successful local dimer run, including the trajectory, version, input fingerprint and acceptance measurements. On **Error geometry**, Lupine evaluates 165 empirical cubic elastic predictions across 15 metals and 11 foundation MLIPs offline and on GPU (`error-geometry-audit@v1`), plotting Ribbon/Consensus Decoupling, the MatPES 4×2 functional-vs-architecture contrast (`S_functional = +0.317`, `p = 0.0286`), fail-closed cubic Born stability screening, and Taxonomy Type T4 second-difference `FP32` curvature rounding noise. On **Run recovery** (`dev.lupine.durable-run/v1`), Lupine opens exported durable experiment bundles and sealed `lupine-lab` campaign receipts offline—and when hosted on Cloudflare WebAssembly (`desktop/cloudflare`) or connected to a durable control plane, dispatches and live-syncs GPU runs directly against remote datacenter accelerators (such as Colab `A100` / `H100` / `L4` sessions running static `musl` `durable_session_worker daemon --device cuda`). It verifies input identity, per-part leases, mid-flight interruption and hold state, refused late submissions, hardware provenance, and local part replay across `error-geometry-audit@v1` (3-shard 165-cell cubic finite-strain & Born-cone audit), `halide-rounding-audit@v1` (`pipeline_check`, outside the MLIP release gate), `bounded-simulation-batch@v1` (`scientific_batch` Velocity-Verlet radial dynamics replay), `mlip-refusal-audit@v1` (`scientific_batch` `FP64` supercell barrier readout and prewhitened Mahalanobis causal refusal with zero OOD barrier leakage), `trajectory-archive-stage@v1` (`>8 MiB` attempt-scoped R2 multipart streaming SHA-256 verification), and `partner-summary-evaluation@v1` (`partner_on_site_summary`, verifying coordinate commitment digests while rejecting raw coordinates). See [engine setup and validation](engines/README.md).

## Build and verify

Lupine uses [Native Shell 0.9.0](https://nsh.dev/docs/rust/) directly from Rust. The desktop executable includes the study, native Canvas charts and local checks. It uses GTK on Linux, AppKit on macOS and Win32 on Windows. Install Rust 1.97+ with Cargo and your [platform build dependencies](packaging/README.md#build-from-source). The reference compiler is Rust 1.98.1.

```sh
cargo build --release --locked
cargo test --release --workspace --locked
cargo run --release --locked
```

A display is unnecessary for the command-line checks. All commands except the last two work offline without external engines. Use a new path when saving. The last two commands run local programs you supply.

```sh
./target/release/lupine --self-test
./target/release/lupine --save-study reference.lupine.json
./target/release/lupine --verify reference.lupine.json
./target/release/lupine --save-durable-run recovered-run.lupine.json
./target/release/lupine --verify-durable-run recovered-run.lupine.json A.bin B.bin
./target/release/lupine --verify-receipt research/ambiguity_campaign_3domain_receipt.json
./target/release/lupine --save-example pairs.csv
./target/release/lupine --save-geometry-template lab-elastic.csv
./target/release/lupine --save-kelvin-template lab-kelvin-6x6.csv
./target/release/lupine --check-csv pairs.csv
./target/release/lupine --check-csv lab-elastic.csv
./target/release/lupine --check-csv lab-kelvin-6x6.csv
./target/release/lupine --import-csv pairs.csv local.lupine.json
./target/release/lupine --import-csv lab-elastic.csv geometry.lupine.json
./target/release/lupine --import-csv lab-kelvin-6x6.csv kelvin.lupine.json
./target/release/lupine --verify local.lupine.json
./target/release/lupine --verify geometry.lupine.json
./target/release/lupine --verify kelvin.lupine.json
./target/release/lupine --check-lammps /absolute/path/to/lmp
./target/release/lupine --check-pytorch /absolute/path/to/venv/bin/python
```

The v1 reference file at frame 1402 has SHA-256 `d47ea7b627f93fefef32059c5d400afde2c387f11f2b64de99b14ba4b94af135`. The self-test checks this document, the input data and the raw gap results against fixed digests. The separate `output_sha256` field lets you compare results with another implementation. Hash one little-endian binary64 reference gap followed by two binary32 stored gaps per pair, in eV, in measurement order. Python's `struct.pack("<dff", reference, round_first, subtract_first)` gives those 16 bytes for each pair.

For an installed Linux copy, use `lupine-desktop`. On Windows the executable is `Lupine.exe`. To generate native installation packages from a checkout, run `python3 packaging/build.py --preflight` and then `python3 packaging/build.py` on the target platform.

## Data credit

Davide Tisi, Sergey Pozdnyakov and Michele Ceriotti, [Mechanistic study of mixed lithium halides solid state electrolytes](https://doi.org/10.24435/materialscloud:6r-r1). Materials Cloud Archive 2026.157, [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Lupine derived the pairs and performed the precision analysis. No endorsement is implied. [Dependency notices](packaging/THIRD-PARTY.txt) and the [TensorLean license](engines/data/LICENSE-TensorLean) accompany the source.
