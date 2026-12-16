# Lupine desktop packages

Use one installation method per computer. The precision study and the recorded dimer work offline. For a live experiment, open **Dynamics lab**, choose **LAMMPS** or **PyTorch + TensorLean** and select a trusted local executable. The [engine notes](../engines/README.md) explain CPU support, Python virtual environments and the optional proof folder.

## Install and remove

| System | Install | Remove |
| --- | --- | --- |
| Linux, current user | Extract the tarball, open `Lupine` and run `python3 install.py` without sudo. Start Lupine in Applications or use `~/.local/bin/lupine-desktop`. | Run `python3 ~/.local/opt/dev.lupine.Lupine/install.py --uninstall`. |
| Debian or Ubuntu, system wide | Open the matching `.deb` with the system package installer. The command is `lupine-desktop`. | Remove `lupine-desktop` with the package manager. |
| Windows x64 | Run the setup executable for your account. It adds Lupine to the Start menu. | Choose Lupine in **Settings → Apps → Installed apps**. |
| macOS | Open the locally built disk image and drag Lupine to Applications. | Quit Lupine and move the app to the Trash. |

Portable use on Linux and Windows needs only extraction. Launch `./lupine` or `Lupine.exe` in the extracted folder. The app still uses the operating system's data directory for preferences. Keep study exports and local proof files outside the application folder.

To update, close Lupine and repeat the same install method with a newer package. On Linux the per-user installer checks the payload hashes and runs the offline test before replacing the managed files. It leaves an unrelated executable, shortcut or changed application folder alone. It uses `$XDG_DATA_HOME` or `~/.local/share` for the Applications entry and icon. Use the same setting when removing or updating. The Windows installer uses `%LOCALAPPDATA%\Programs\Lupine` and a per-user registry entry.

Three desktop backends share one Rust program. The [Native Shell requirements](https://nsh.dev/) are GTK 4.14 or later on Linux, Windows 10 version 1809 or later and macOS 14 or later. Linux binaries also need compatible glibc and graphics libraries. The Debian package declares minimum versions derived from its binary. A desktop file chooser portal is useful on Linux for Open, Save and Browse.

These are local builds. Windows executables have no Authenticode signature and macOS uses ad hoc signing. Windows may flag an unknown publisher. macOS may reject a downloaded app without Developer ID signing and notarization. Use trusted sources and keep the platform's protections enabled. The SHA-256 manifest identifies the local outputs. Verify its provenance separately.

### Check the download

Keep the packages next to the matching `.sha256` file. On Linux, run `sha256sum -c Lupine-0.3.0-linux-x86_64.sha256`. On macOS, use `shasum -a 256 -c` with the corresponding manifest. In Windows PowerShell, compare the following output to each line of the Windows manifest.

```powershell
Get-FileHash -Algorithm SHA256 .\Lupine-0.3.0-windows-x86_64-setup.exe
Get-FileHash -Algorithm SHA256 .\Lupine-0.3.0-windows-x86_64.zip
```

## Build from source

Use Rust 1.97 or later with Cargo, Python 3.9 or later, and the platform tools below. Rust 1.98.1 is the reference toolchain. The first build needs access to crates.io or a populated Cargo cache. From the `desktop` directory, run

```sh
python3 packaging/build.py --preflight
python3 packaging/build.py
```

The preflight checks release metadata, the dependency notice fingerprint, the sample hash and basic host tools. The build uses Cargo's locked Rust entry point to keep the desktop UI and headless verification commands together. It uses one compiler job by default. A native Linux or Windows build checks the program version, offline experiment and study round trip. A native Mac build runs these checks on the signed bundle.

The destination is `dist/`. Pass `--out PATH` to choose another directory. Existing packages are never overwritten. `--portable-only` creates just a Linux tarball or Windows ZIP and its checksum manifest.

### Linux

Install a C linker, pkg-config and GTK 4 development headers. Debian packaging additionally uses dpkg, dpkg-dev, binutils and desktop-file-utils. The installer in the tarball uses Python 3.8 or later. Build on the oldest supported distribution for the selected architecture. A binary linked against newer glibc symbols can fail before the app starts. Separate builds support x86-64 and ARM64.

To package an existing trusted release built on the same Linux architecture, use

```sh
python3 packaging/build.py --binary target/release/lupine --out dist/local
```

### Windows

Use a Visual Studio x64 Developer shell with C++ build tools, Windows SDK, Rust's x64 MSVC toolchain and [NSIS 3.10 or later](https://nsis.sourceforge.io/Download). Put `makensis.exe` on PATH. The build embeds the application icon and version, then creates both a portable ZIP and a per-user installer.

```powershell
py -3 packaging\build.py --preflight
py -3 packaging\build.py
```

For the [GNU cross target](https://doc.rust-lang.org/rustc/platform-support/windows-gnu.html) on Linux, provide the target's Rust standard library, x86-64 MinGW-w64 GCC and binutils, and NSIS with amd64 Unicode stubs. Use

```sh
python3 packaging/build.py --target x86_64-pc-windows-gnu --out dist/windows
```

A cross-build checks executable architecture, Windows GUI headers and ZIP integrity. Run the Windows tests separately.

### macOS

On a Mac with Xcode command line tools and Rust, open **Build Lupine.command** in this folder or use the command above for your processor. For a universal bundle, provide both Rust standard library targets and run

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
python3 packaging/build.py --target universal-apple-darwin --out dist/universal
```

The script uses a 14.0 deployment target. It checks both universal slices, validates Info.plist, signs the .app ad hoc, verifies the signature and builds a read-only disk image with an Applications link. [Apple's distribution guide](https://developer.apple.com/documentation/xcode/packaging-mac-software-for-distribution) describes signing and notarization for distribution.

### Experimental Mac archive built on Linux

The separate `macos-universal-experimental.zip` is for testing. It contains `Lupine.app` and [Read me first.txt](macos/Read%20me%20first.txt). This route uses open-source link declarations and has no access to the Apple SDK. The [subsequent native tests](../verification/README.md#platform-status-for-020) checked Apple signature validation, both CPU slices, the chart, file replay and both engines on macOS 15.8.3. The readme inside the original ZIP records the earlier packaging status. Gatekeeper handling of downloaded apps remains untested. Use the Mac build above for normal installation.

To reproduce the experiment on Linux, use Python 3.11+, Rust 1.98.1 with both Apple target libraries, Clang 21, llvm-ar and llvm-lipo 21, [rcodesign 0.29.0](https://gregoryszorc.com/docs/apple-codesign/stable/apple_codesign_rcodesign_signing.html) and the unmodified `libSystem.tbd` from [Zig 0.16.0](https://ziglang.org/download/0.16.0/release-notes.html). With these tools available, run

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
cargo fetch --locked
python3 -B packaging/experimental_macos.py --libsystem /path/to/zig/lib/libc/darwin/libSystem.tbd
python3 -B packaging/verify.py dist/experimental/Lupine-*-macos-universal-experimental.sha256
```

The build checks the Zig input hash and scans the locked objc2 and Native Shell crate archives for framework declarations. A small header uses Clang's unified logging built-ins for NSH's single C log call. The linker treats warnings as errors. Each CPU slice links to system libraries by name, and the archive includes no system frameworks. Signing is ad hoc and offline. The verifier checks the archive layout, executable permissions, bundle ID, deployment target, both Mach-O slices, page hashes, the Info.plist and the sealed resources using the [Apple hash format](https://developer.apple.com/documentation/technotes/tn3126-inside-code-signing-hashes). Run Apple's own `codesign` and the application's offline checks on a Mac before testing the interface.

## Verify a trusted build

On Linux the following command checks the extracted archive, installs it twice under a private home directory, validates the launcher, tests conflict and tamper rejection, round-trips a study, removes the install, checks retained files and tests the extracted Debian payload. No system package is installed. Use a standard user account.

```sh
python3 -B packaging/verify.py dist/Lupine-*-linux-*.sha256
```

Use the matching single manifest for another platform. Windows verification runs the portable executable's offline checks on Windows. On other hosts it checks only the files, ZIP and PE headers. On macOS the verifier runs `hdiutil verify`. For a desktop release also test application launch, switching both environments, saved study replay, update and removal on a clean target system. Check that user data survives.

The application prints its own offline checks with `--self-test`. To test a local engine explicitly, pass `--check-lammps` and a trusted LAMMPS path, or `--check-pytorch` and a trusted Python path followed by an optional proof directory. These commands execute the chosen program. They never install dependencies.

## Release inputs

* Keep the version in `Cargo.toml` and `nsh.json` in sync. Increase the numeric build field when cutting a release. Keep `dev.lupine.Lupine` stable for installed copies.
* After changes to `Cargo.lock`, run `cargo fetch --locked` followed by `python3 packaging/notices.py`. It collects the locked packages' notice files and uses the supplemental [license texts](licenses/) for source archives that omit them. Research credits and TensorLean notices are included with the binaries. The app's own license remains with the owner.
* After changing `assets/lupine.svg`, regenerate the platform icons with `python3 packaging/icons/render.py` using librsvg's rsvg-convert and Pillow.
* Keep the [research notes](../research/README.md) and dataset together. Review the scientific and packaging tests before replacing a released binary.
