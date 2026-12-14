# Reproduce the desktop result

[Offline replay (HTML)](https://github.com/alexwelcing/lupine-rhizo/releases/download/desktop-v0.2.0/Lupine-0.2.0-replay.html) · [Captioned recording (MP4)](https://github.com/alexwelcing/lupine-rhizo/releases/download/desktop-v0.2.0/Lupine-0.2.0-walkthrough.mp4) · [Reference study](https://github.com/alexwelcing/lupine-rhizo/releases/download/desktop-v0.2.0/reference.lupine.json) · [Five examples](https://github.com/alexwelcing/lupine-rhizo/releases/download/desktop-v0.2.0/try.csv) · [Source and units](../research/README.md)

Download the HTML file, open it locally with JavaScript enabled and select **Subtract first**. It includes both sample datasets. It runs without a server, network request or installed simulation software. Only the links in the credits lead outside the file. Use the [desktop application](../README.md) to open your own data.

## What to look for

| Action at zero offset, 1.5 meV per cell | Expected observation |
| --- | --- |
| Select frame 24 in the halide data | Rounding both totals gives a gap of zero. The original gap of 1.179750 meV vanished inside the tolerance. |
| Select **Subtract first** | The gap is 1.179750 meV to six places. Across all 1,238 pairs, zero are outside the limit and zero nonzero gaps are erased. |
| Magnify the errors | There is still rounding error. The largest absolute error is about 0.00178 meV. |
| Switch to the constructed data and inspect row 5 | Both orders miss by 3.906250 meV. The single-precision spacing of the final gap matters. |
| Change the limit to 5 meV | Both values in row 5 pass. The numerical errors are unchanged. |

The desktop opens at frame 1402. Choose **Inspect 1 erased gap** to reach frame 24. The browser opens directly there. Its seven limits change only the classification. Selecting a named example restores the 1.5 meV limit and round-first view. The screen recording uses two Linux sessions with the packaged app. The dimer sequence switches from an archived trace to separately checked local installations. The PyTorch run also repeats the default halide calculation and checks stored TensorLean file hashes.

## Check a download without running the desktop

From the `desktop` source directory with Python 3.11 or later, place the downloaded **reference** JSON in the desktop directory. No Python packages are needed.

```sh
python3 -I -B verification/replay.py reference.lupine.json
python3 -I -B verification/replay.py reference.lupine.json --lean
```

The second command also needs `lean` on PATH with the toolchain in [lean-toolchain](lean-toolchain). The [Python replay](replay.py) checks the CSV, pairing fields and file digests. At the reference settings these input magnitudes can be represented as integers in units of 2⁻⁴⁰ eV. The script independently rounds those integers to the nearest single-precision value, choosing the even significand at a tie. It checks all reported gaps, errors and strict tolerance decisions.

With `--lean`, the script constructs a temporary Lean input from the fixed CSV and [Precision.lean](Precision.lean). Lean checks the supplied normal ranges, rounding steps, differences and aggregate results. The run requires `OpenDistillationFactory.Precision.checked` to have no axiom dependencies. This covers the encoded halide table at the reference settings. Decimal parsing, CSV extraction, arbitrary user data, compiler, hardware, energy model and physics remain outside the proof. This check is separate from the [TensorLean evidence](../engines/README.md) used by the optional PyTorch adapter.

## Test a trusted build

At the repository root, `just desktop-verify` runs the Rust suite, builds the native executable and calls the [acceptance script](desktop.py) with Lean enabled. The equivalent commands from the desktop directory are below. See [build prerequisites](../packaging/README.md#build-from-source).

```sh
cargo test --release --workspace --locked
cargo build --release --locked --bin lupine
python3 -I -B verification/desktop.py --lean
```

Pass `--binary` with an explicit path to test a trusted packaged executable. The script uses temporary files, changes a frame ID, edits a result without changing its classification, attempts an overwrite and imports a nonfinite energy. These operations must be rejected. A second control compares the exported exactness flags to integer differences where a binary64 subtraction can lose a unit. The regular suite does not launch user-supplied engines. For the two optional integration checks, set `LUPINE_TEST_LAMMPS` and `LUPINE_TEST_PYTHON` to trusted absolute executable paths. Run `cargo test --release --locked --workspace -- --ignored`.

For the offline browser replay, start with empty output paths. The [exporter](browser.py) accepts only the two exact public sample studies. The page recomputes the two orders with `Math.fround` and compares all reference and stored gaps to the exported desktop numbers before enabling the controls.

```sh
./target/release/lupine --save-study reference.lupine.json
./target/release/lupine --import-csv research/try.csv five.lupine.json
python3 -I -B verification/browser.py reference.lupine.json five.lupine.json replay.html
```

## Platform status for 0.2.0

| Build | Evidence | Limits |
| --- | --- | --- |
| Linux x86-64 | Native GTK application, file dialogs, canonical JSON replay, both local engines, per-user installation, reinstall, collision handling and uninstall. Extracted Debian and portable executables matched. | Tested on Ubuntu. The Debian payload was extracted without a system-wide install. |
| Windows x64 | Wine 12.0-rc2 ran the installer, the portable app, Windows test binaries and the command line. Reinstall preserved user files. Both saved studies matched Linux byte for byte. | Unsigned. Wine left the charts and some icons blank and missed some text glyphs. Direct2D command-list operations were logged as unimplemented. Native Windows rendering and live engines are untested. |
| Experimental macOS 14+ | The cross-build contains Intel and Apple silicon slices. Offline checks covered code pages, library references and bundle hashes. | Ad hoc signing only. `rcodesign verify` reported CMS errors for both slices. Apple signature validation, launch and native behavior remain untested. For local use, [build on a Mac](../packaging/README.md). |

The Linux run passed all 36 tests with the two external engines enabled. The walkthrough shows PyTorch 2.7.1 on CPU. A separate PyTorch 2.15.0 check hit the 60-second process limit once during heavy disk activity. That installation passed on its own and again in the full suite with one test thread. If startup times out, check that the selected interpreter can import PyTorch in isolated mode, let other heavy reads finish and retry. A timeout yields no usable trajectory.

Keep OS protections enabled. If a package cannot be opened, use the offline replay or recording. A reproducible numerical comparison cannot tell whether the original potential energy is physically accurate.
