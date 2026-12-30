# Reproduce the desktop result

[Offline replay (HTML)](https://github.com/alexwelcing/lupine-rhizo/releases/download/desktop-v1.1.0/Lupine-1.1.0-replay.html) · [Captioned recording (MP4)](https://github.com/alexwelcing/lupine-rhizo/releases/download/desktop-v0.2.0/Lupine-0.2.0-walkthrough.mp4) · [Reference study](https://github.com/alexwelcing/lupine-rhizo/releases/download/desktop-v1.1.0/reference.lupine.json) · [Five examples](https://github.com/alexwelcing/lupine-rhizo/releases/download/desktop-v1.1.0/try.csv) · [Source and units](../research/README.md)

Download the HTML file, open it locally with JavaScript enabled and select **Subtract first**. It includes both sample datasets. It runs without a server, network request or installed simulation software. Only the links in the credits lead outside the file. Use the [desktop application](../README.md) to open your own data.

## What to look for

| Action at zero offset, 1.5 meV per cell | Expected observation |
| --- | --- |
| Select frame 24 in the halide data | Rounding both totals gives a gap of zero. The original gap of 1.179750 meV vanished inside the tolerance. |
| Select **Subtract first** | The gap is 1.179750 meV to six places. Across all 1,238 pairs, zero are outside the limit and zero nonzero gaps are erased. |
| Magnify the errors | There is still rounding error. The largest absolute error is about 0.00178 meV. |
| Switch to the constructed data and inspect row 5 | Both orders miss by 3.906250 meV. The single-precision spacing of the final gap matters. |
| Change the limit to 5 meV | Both values in row 5 pass. The numerical errors are unchanged. |

Open **Precision & PTX** to see frame 1402. Choose **Inspect 1 erased gap** to reach frame 24. The browser opens directly there. Its seven limits change only the classification. Selecting a named example restores the 1.5 meV limit and round-first view. The screen recording uses two Linux sessions with the packaged app. The dimer sequence switches from an archived trace to separately checked local installations. The PyTorch run also repeats the default halide calculation and checks stored TensorLean file hashes.

## Check the five views and eight shortcuts

From the repository root, build the web app, then run the layout check with Python Playwright and Chromium installed. Supply `--chromium PATH` for a custom browser or `--dist PATH` for the extracted release directory containing `index.html`.

```sh
python3 desktop/cloudflare/build_web.py
python3 desktop/verification/spatial.py
```

The check serves the files on loopback. It verifies WebGL2, the visible area on startup, navigation with Ctrl+1 through Ctrl+8 and horizontal layout at three window sizes. It also checks the AgCu replay down to 490 px, including the selected grid when the minimum stays the same. Use `--screenshots DIRECTORY` for visual review.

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

On 14 December 2026 the [published downloads](https://github.com/alexwelcing/lupine-rhizo/releases/tag/desktop-v0.2.0) ran both CPU adapters on all four platforms. The tests used the released executables after checking their digests. The [hosted run](https://github.com/alexwelcing/lupine-rhizo/actions/runs/49240558326) covers Windows and both Mac architectures. Linux was checked separately on Ubuntu. These results supersede the platform caveats about missing native tests in the original source archive and Mac readme.

| Host and screenshot | PyTorch | LAMMPS | Additional checks |
| --- | --- | --- | --- |
| [Ubuntu 26.04 x64](erased.png) | 2.15.0 CPU | 10 Dec 2025 | Local GUI, file dialogs, per-user install and removal. Debian payload matched the portable executable after extraction. |
| [Windows Server 2025 x64](platforms/windows-x64.png) | 2.15.0 CPU | 22 Jul 2025 Update 4 | [Installer, Start menu, reinstall, removal and retention of a user file](https://github.com/alexwelcing/lupine-rhizo/actions/runs/49240558326/job/151485782823). Installed and portable binaries matched. |
| [macOS 15.8.3 Apple silicon](platforms/macos-arm64.png) | 2.15.0 | 22 Jul 2025 Update 4 | [Apple signature check, launch and chart](https://github.com/alexwelcing/lupine-rhizo/actions/runs/49240558326/job/151485782654) |
| [macOS 15.8.3 Intel](platforms/macos-x64.png) | 2.2.2 | 22 Jul 2025 Update 4 | [Apple signature check, launch and chart](https://github.com/alexwelcing/lupine-rhizo/actions/runs/49240558326/job/151485782720) |

Both engines returned 81 samples over 400 steps. Peak sampled energy drift was 0.00007237 ε at the displayed precision. The largest reported separation difference from the archived LAMMPS trace was 8.8818 × 10⁻¹⁶ σ. PyTorch repeated the 1,238-pair test and the count above 1.5 meV fell from 174 to zero. The TensorLean step compared recorded file hashes. These checks validate a fixed dimer example and an arithmetic replay. They cannot certify a force field, a GPU kernel or a new material.

The [test program](published.py) opens the native window, checks that both marker classes span the chart and runs the engines through the app's command line. It also checks altered files, rejected nonfinite input and overwrite protection. The Windows window capture alone was white. Sampling the app's visible client rectangle on the composed display showed both marker classes. The earlier Wine experiment could not render the chart reliably. Scroll on short displays to reach **Verify all pairs**.

**Installation limits.** Windows binaries remain unsigned. Apple's `codesign --verify --strict --all-architectures` accepted both ad hoc Mac slices despite the earlier CMS warnings from `rcodesign`. This does not confer Developer ID signing or notarization. The test launched an extracted app on hosted machines. Download quarantine, every OS version and interactive file dialogs on these hosts remain untested. Keep OS protections enabled. See the [local Mac build](../packaging/README.md#build-from-source).

To repeat the hosted checks, manually run **Verify** on the `desktop` branch. Only that invocation expands the tools smoke tests to disposable Windows and Mac runners. It installs the listed test dependencies there, including MPI for the [LAMMPS wheels](https://pypi.org/project/lammps/). The desktop itself installs no solvers. The pinned versions describe test environments, including a legacy Intel Mac wheel. For ordinary use choose a maintained environment that supports your host.
