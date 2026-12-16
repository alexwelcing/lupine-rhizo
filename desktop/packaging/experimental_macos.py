#!/usr/bin/env python3
"""Make an experimental macOS ZIP on Linux without an Apple SDK or credentials."""
import argparse
import json
import os
from pathlib import Path
import shlex
import shutil
import stat
import subprocess
import sys
import tempfile
import zipfile

from build import (HERE, MAC, ROOT, UNIVERSAL, check_compiler, make_app, metadata, output,
                   publish, require, run)
from macos.check import verify_experimental
from macos.declarations import create


def llvm(tool):
    path = shutil.which(tool + "-21") or shutil.which(tool)
    require(path, f"Missing {tool}")
    return path


def compile_slices(work, libsystem):
    sdk = work / "sdk"
    create(sdk, libsystem)
    host = next(line.split()[1] for line in output("rustc", "-vV").splitlines()
                if line.startswith("host:"))
    lld = Path(output("rustc", "--print", "sysroot")) / "lib/rustlib" / host / "bin/rust-lld"
    require(lld.is_file(), "Rust's bundled Mach-O linker is missing")
    env = {**os.environ, "MACOSX_DEPLOYMENT_TARGET": "14.0",
           "SDKROOT": str(sdk), "CC_SHELL_ESCAPED_FLAGS": "1"}
    env.setdefault("CARGO_BUILD_JOBS", "1")
    env.setdefault("CARGO_PROFILE_RELEASE_OPT_LEVEL", "1")
    cargo = json.loads(output("cargo", "metadata", "--frozen", "--format-version", "1",
                              "--no-deps", env=env))
    slices = []
    for target in MAC:
        arch = "arm64" if target.startswith("aarch64") else "x86_64"
        suffix = target.replace("-", "_")
        env["CC_" + suffix] = llvm("clang")
        env["AR_" + suffix] = llvm("llvm-ar")
        env["CFLAGS_" + suffix] = shlex.join([
            "-target", arch + "-apple-macos14", "-ffreestanding", "-I" + str(sdk / "usr/include")
        ])
        run("cargo", "rustc", "--release", "--frozen", "--target", target, "--bin", "lupine",
            "--", "-C", "linker-flavor=ld64.lld", "-C", f"linker={lld}",
            "-C", "link-arg=-fatal_warnings", env=env)
        slices.append(Path(cargo["target_directory"]) / target / "release/lupine")
    binary = work / "universal"
    run(llvm("llvm-lipo"), "-create", *slices, "-output", binary)
    run(llvm("llvm-lipo"), binary, "-verify_arch", "arm64", "x86_64")
    return binary


def archive_app(work, binary, base, version, build):
    folder = work / "bundle"
    app = make_app(folder, binary, UNIVERSAL, version, build)
    note = folder / "Read me first.txt"
    shutil.copyfile(HERE / "macos" / note.name, note)
    run("rcodesign", "-C", "/dev/null", "sign", "--timestamp-url", "none", app,
        env={"HOME": str(work), "PATH": os.environ["PATH"], "TMPDIR": str(work)})
    archive = work / (base + ".zip")
    with zipfile.ZipFile(archive, "w") as bundle:
        for path in sorted(p for p in folder.rglob("*") if p.is_file()):
            item = zipfile.ZipInfo(path.relative_to(folder).as_posix())
            item.create_system = 3
            mode = 0o755 if path == app / "Contents/MacOS/Lupine" else 0o644
            item.external_attr = (stat.S_IFREG | mode) << 16
            bundle.writestr(item, path.read_bytes(), compress_type=zipfile.ZIP_DEFLATED)
    verify_experimental(archive, version, build)
    return archive


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--libsystem", type=Path, required=True, help="Zig 0.16.0 libSystem.tbd")
    parser.add_argument("--out", type=Path, default=ROOT / "dist/experimental")
    args = parser.parse_args()
    require(sys.platform == "linux", "Use packaging/build.py on a Mac")
    require(shutil.which("rcodesign"), "Provide rcodesign 0.29.0 on PATH")
    check_compiler()
    version, build = metadata()
    base = f"Lupine-{version}-macos-universal-experimental"
    with tempfile.TemporaryDirectory(prefix="lupine-mac-") as tmp:
        work = Path(tmp).resolve()
        binary = compile_slices(work, args.libsystem)
        archive = archive_app(work, binary, base, version, build)
        publish([archive], args.out.resolve(), base)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        sys.exit(f"Experimental build stopped. {error}")
