#!/usr/bin/env python3
"""Build a locked Lupine binary and make a local desktop package."""
import argparse
import gzip
import hashlib
import json
import os
from pathlib import Path
import platform
import plistlib
import re
import shutil
import struct
import subprocess
import sys
import tarfile
import tempfile
import zipfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
ICONS = HERE / "icons"
APP = "dev.lupine.Lupine"
LINUX = ("x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu")
WINDOWS = ("x86_64-pc-windows-msvc", "x86_64-pc-windows-gnu")
MAC = ("aarch64-apple-darwin", "x86_64-apple-darwin")
UNIVERSAL = "universal-apple-darwin"
ALL_TARGETS = (*LINUX, *WINDOWS, *MAC, UNIVERSAL)
DESKTOP = HERE / "linux" / (APP + ".desktop")


def require(condition, message):
    if not condition:
        raise ValueError(message)


def sha(path):
    with path.open("rb") as stream:
        digest = hashlib.sha256()
        for chunk in iter(lambda: stream.read(1 << 20), b""):
            digest.update(chunk)
        return digest.hexdigest()


def run(*args, cwd=ROOT, **kwargs):
    return subprocess.run(args, cwd=cwd, check=True, **kwargs)


def output(*args, **kwargs):
    return run(*args, stdout=subprocess.PIPE, text=True, **kwargs).stdout.strip()


def write(path, value):
    with path.open("w", encoding="utf-8", newline="\n") as stream:
        stream.write(value)


def checksums(paths):
    return "".join(f"{sha(p)}  {p.name}\n" for p in sorted(paths))


def metadata():
    if sys.version_info >= (3, 11):
        import tomllib
        package = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["package"]
    else:
        # Python supplied with older Xcode command line tools has no tomllib.
        cargo = json.loads(output("cargo", "metadata", "--locked", "--format-version", "1",
                                  "--no-deps"))
        package = next(p for p in cargo["packages"] if p["name"] == "lupine")
    meta = json.loads((ROOT / "nsh.json").read_text(encoding="utf-8"))
    require(package["name"] == "lupine" and meta["name"] == "Lupine" and meta["id"] == APP,
            "Mismatch in package or application ID")
    version, build = meta["version"], meta["build"]
    require(version == package["version"] and re.fullmatch(r"\d+\.\d+\.\d+", version),
            "Use matching numeric versions in Cargo.toml and nsh.json")
    require(type(build) is int and 0 < build <= 65535
            and all(int(n) <= 65535 for n in version.split(".")), "Invalid release number")
    require(ROOT / meta["icon"] == ICONS / "lupine.png" and
            sha(ROOT / "assets/lupine.svg") == (ICONS / "source.sha256").read_text().strip(),
            "Run packaging/icons/render.py after updating the app icon")
    for name in ("lupine.png", "lupine-256.png", "lupine.ico", "lupine.icns"):
        require((ICONS / name).is_file(), f"Missing icon {name}")
    require(sha(ROOT / "Cargo.lock") in (HERE / "THIRD-PARTY.txt").read_text(encoding="utf-8")[:150],
            "Refresh packaging/notices.py after a Cargo.lock change")
    require(sha(ROOT / "research/halides.csv") in (ROOT / "research/README.md").read_text(encoding="utf-8"),
            "The halide sample differs from its credited source description")
    for source in (ROOT / "engines/README.md", ROOT / "engines/data/LICENSE-TensorLean",
                   HERE / "GUIDE.txt", DESKTOP, HERE / "windows/setup.nsi", HERE / "windows/lupine.rc"):
        require(source.is_file(), f"Missing release input {source}")
    return version, build


def host_target():
    machine = {"amd64": "x86_64", "arm64": "aarch64"}.get(
        platform.machine().lower(), platform.machine().lower())
    suffix = {"Linux": "unknown-linux-gnu", "Windows": "pc-windows-msvc",
              "Darwin": "apple-darwin"}.get(platform.system())
    return f"{machine}-{suffix}"


def check_compiler():
    def supported():
        version = re.match(r"rustc (\d+)\.(\d+)", output("rustc", "--version"))
        return version and tuple(map(int, version.groups())) >= (1, 97)

    if supported():
        return
    if shutil.which("rustup") and "RUSTUP_TOOLCHAIN" not in os.environ:
        installed = output("rustup", "toolchain", "list")
        if re.search(r"^1\.98\.1(?:-|\s|$)", installed, re.MULTILINE):
            print("Using the installed Rust 1.98.1 toolchain for this build.")
            os.environ["RUSTUP_TOOLCHAIN"] = "1.98.1"
    require(supported(), "The selected Rust compiler is too old. Choose Rust 1.97 or later.")


def preflight(target, args):
    host = host_target()
    require(target in ALL_TARGETS, f"Unsupported platform {target}")
    tools = [] if args.binary else ["cargo", "rustc"]
    require(not args.binary or target in LINUX, "--binary is for an existing native Linux build")
    if args.binary:
        require(args.binary.is_file(), f"Binary missing at {args.binary}")
    if target in LINUX:
        require(host == target, "Build the Linux archive on the target processor and distribution")
        if not args.portable_only:
            tools += ["dpkg-deb", "dpkg-shlibdeps", "dpkg", "desktop-file-validate"]
        if not args.binary:
            tools.append("pkg-config")
    elif target in WINDOWS:
        if target.endswith("-msvc"):
            require(host in WINDOWS, "MSVC packaging needs a Windows x64 Developer shell")
            tools += ["rc", "link"]
        else:
            tools += ["x86_64-w64-mingw32-windres", "x86_64-w64-mingw32-gcc"]
        if not args.portable_only:
            tools.append("makensis")
    else:
        require(host in MAC, "Create the Mac disk image on macOS with Xcode command line tools")
        require(not args.portable_only, "Use a disk image for macOS")
        tools += ["codesign", "plutil", "hdiutil", "lipo", "xcrun"]
    for tool in tools:
        require(shutil.which(tool), f"Required build tool missing from PATH: {tool}")
    if not args.binary:
        check_compiler()
    if target in LINUX and not args.binary:
        run("pkg-config", "--atleast-version=4.14", "gtk4")
    if target in (*MAC, UNIVERSAL):
        run("xcrun", "--sdk", "macosx", "--show-sdk-path")


def win_resources(work, target, version, build):
    shutil.copyfile(ICONS / "lupine.ico", work / "lupine.ico")
    template = (HERE / "windows/lupine.rc").read_text(encoding="utf-8")
    write(work / "lupine.rc", template.replace("@VERSION@", version)
          .replace("@FILEVERSION@", f"{version}.{build}".replace(".", ",")))
    if target.endswith("-gnu"):
        run("x86_64-w64-mingw32-windres", "--target", "pe-x86-64", "--output-format=coff",
            "-i", "lupine.rc", "-o", "lupine.o", cwd=work)
        return work / "lupine.o"
    run("rc", "/nologo", "/folupine.res", "lupine.rc", cwd=work)
    return work / "lupine.res"


def compile_app(work, target, version, build):
    env = os.environ.copy()
    env.setdefault("CARGO_BUILD_JOBS", "1")
    if target in (*MAC, UNIVERSAL):
        env["MACOSX_DEPLOYMENT_TARGET"] = "14.0"
    if target == UNIVERSAL:
        parts = [compile_app(work, arch, version, build) for arch in MAC]
        binary = work / "universal"
        run("lipo", "-create", *parts, "-output", binary)
        run("lipo", binary, "-verify_arch", "arm64", "x86_64")
        return binary
    cargo = json.loads(output("cargo", "metadata", "--locked", "--format-version", "1",
                              "--no-deps", env=env))
    target_dir = Path(cargo["target_directory"])
    cmd = ["cargo", "rustc", "--locked", "--release", "--bin", "lupine"]
    if target not in LINUX:
        cmd += ["--target", target]
        target_dir /= target
    if target in WINDOWS:
        resource = win_resources(work, target, version, build)
        cmd += ["--", "-C", f"link-arg={resource}"]
    run(*cmd, env=env)
    return target_dir / "release" / ("lupine.exe" if target in WINDOWS else "lupine")


def offline_test(binary, version):
    with tempfile.TemporaryDirectory(prefix="lupine-test-") as home:
        env = {**os.environ, "HOME": home, "USERPROFILE": home,
               "XDG_CONFIG_HOME": home, "XDG_CACHE_HOME": home, "XDG_DATA_HOME": home}
        def invoke(*params):
            return output(binary, *params, cwd=home, env=env, timeout=60)
        require(invoke("--version") == f"Lupine {version}", "Unexpected executable version")
        result = invoke("--self-test")
        require(result.startswith("PASS"), "Offline self-test did not report success")
        print(result)
        study = Path(home) / "reference study.json"
        invoke("--save-study", study)
        require(invoke("--verify", study).startswith("PASS"), "Saved study could not be verified")
        pairs = Path(home) / "five pairs.csv"
        local = Path(home) / "local study.json"
        invoke("--save-example", pairs)
        require(sha(pairs) == sha(ROOT / "research/try.csv"), "Unexpected example pairs")
        invoke("--import-csv", pairs, local)
        require(invoke("--verify", local).startswith("PASS"), "CSV study replay failed")
        values = json.loads(local.read_bytes())
        require(values["round_first"]["outside_tolerance"] == 3 and
                values["subtract_first"]["outside_tolerance"] == 1 and
                values["erased_nonzero_gaps"] == {"round_first": 2, "subtract_first": 0},
                "Unexpected result on the five pairs")


def docs(directory, target):
    directory.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(HERE / "GUIDE.txt", directory / "GUIDE.txt")
    studies = [ROOT / "research/README.md", ROOT / "research/periodic/README.md"]
    write(directory / "RESEARCH.md", "\n\n".join(
        path.read_text(encoding="utf-8").rstrip() for path in studies) + "\n")
    shutil.copyfile(ROOT / "research/halides.csv", directory / "halides.csv")
    parts = [ROOT / "engines/README.md", ROOT / "engines/data/LICENSE-TensorLean",
             HERE / "THIRD-PARTY.txt"]
    if target in WINDOWS:
        parts.append(HERE / "licenses/nsis.txt")
        if target.endswith("-gnu"):
            parts.append(HERE / "licenses/mingw.txt")
    write(directory / "NOTICES.txt", "\n\n".join(
        f"{path.name}\n\n{path.read_text(encoding='utf-8')}" for path in parts))


def linux_archive(work, binary, target, base):
    directory = work / "Lupine"
    docs(directory, target)
    shutil.copyfile(binary, directory / "lupine")
    shutil.copyfile(HERE / "linux/install.py", directory / "install.py")
    shutil.copyfile(DESKTOP, directory / "Lupine.desktop.in")
    shutil.copyfile(ICONS / "lupine-256.png", directory / "lupine.png")
    write(directory / "SHA256SUMS", checksums(directory.iterdir()))
    archive = work / (base + ".tar.gz")
    with archive.open("wb") as stream, gzip.GzipFile(filename="", fileobj=stream, mode="wb", mtime=0) as gz:
        with tarfile.open(mode="w", fileobj=gz) as tar:
            for file in sorted(directory.iterdir()):
                info = tarfile.TarInfo(f"Lupine/{file.name}")
                info.mode = 0o755 if file.name in {"install.py", "lupine"} else 0o644
                info.size = file.stat().st_size
                with file.open("rb") as source:
                    tar.addfile(info, source)
    return archive


def debian(work, version, build, target):
    name = "lupine-desktop"
    root = work / "debian" / name
    arch = {"x86_64": "amd64", "aarch64": "arm64"}[target.split("-")[0]]
    require(output("dpkg", "--print-architecture") == arch, "Unexpected Debian architecture")
    exe = root / "usr/bin" / name
    desktop = root / "usr/share/applications" / DESKTOP.name
    icon = root / "usr/share/icons/hicolor/256x256/apps" / (APP + ".png")
    for path, source in [(exe, work / "Lupine/lupine"), (desktop, DESKTOP),
                         (icon, ICONS / "lupine-256.png")]:
        path.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, path)
    exe.chmod(0o755)
    run("desktop-file-validate", desktop)
    doc = root / "usr/share/doc" / name
    docs(doc, target)
    (doc / "NOTICES.txt").rename(doc / "copyright")
    guide = doc / "GUIDE.txt"
    write(guide, guide.read_text(encoding="utf-8").replace("NOTICES.txt includes", "The copyright file includes"))
    control = root / "DEBIAN"
    control.mkdir()
    write(work / "debian/control",
          f"Source: {name}\n\nPackage: {name}\nArchitecture: any\nDescription: Lupine desktop\n")
    deps = output("dpkg-shlibdeps", "-O", "-e" + str(exe.relative_to(work)), cwd=work)
    depends = next(line.split("=", 1)[1] for line in deps.splitlines() if line.startswith("shlibs:Depends="))
    require("libgtk-4-1" in depends, "Cannot find the GTK runtime dependency")
    gtk = re.search(r"libgtk-4-1 \(>= ([^)]*)\)", depends)
    if not gtk or subprocess.call(["dpkg", "--compare-versions", gtk[1], "lt", "4.14"]) == 0:
        depends = re.sub(r"libgtk-4-1(?: \(>= [^)]*\))?", "libgtk-4-1 (>= 4.14)", depends)
    print("Debian dependencies", depends)
    files = [p for p in root.rglob("*") if p.is_file()]
    size = sum((p.stat().st_size + 1023) // 1024 for p in files)
    write(control / "control", f"""Package: {name}
Version: {version}-{build}
Section: science
Priority: optional
Architecture: {arch}
Maintainer: Lupine contributors
Installed-Size: {size}
Depends: {depends}
Description: Materials precision and molecular dynamics workbench
 Explore an offline halide study and run a local dimer experiment with
 a separately installed LAMMPS or PyTorch environment.
""")
    write(control / "md5sums", "".join(
        f"{hashlib.md5(p.read_bytes(), usedforsecurity=False).hexdigest()}  {p.relative_to(root)}\n"
        for p in sorted(files)))
    for path in (root, *root.rglob("*")):
        path.chmod(0o755 if path.is_dir() or path == exe else 0o644)
    package = work / f"{name}_{version}-{build}_{arch}.deb"
    run("dpkg-deb", "--root-owner-group", "-Zxz", "-z6", "--threads-max=1",
        "--build", root, package, env={"SOURCE_DATE_EPOCH": "0", **os.environ})
    run("dpkg-deb", "--extract", package, work / "extracted")
    require(all(sha(p) == sha(work / "extracted" / p.relative_to(root)) for p in files),
            "Debian extraction damaged the payload")
    return package


def check_pe(binary):
    require(binary.stat().st_size > 256, f"Truncated executable {binary}")
    with binary.open("rb") as stream:
        require(stream.read(2) == b"MZ", f"Invalid executable {binary}")
        stream.seek(0x3c)
        stream.seek(struct.unpack("<I", stream.read(4))[0])
        require(stream.read(6) == b"PE\0\0\x64\x86", "Expected an x64 Windows binary")
        stream.seek(24 - 6 + 68, os.SEEK_CUR)
        require(stream.read(2) == b"\x02\0", "Expected a Windows GUI application")


def windows(work, binary, target, base, version, build, portable):
    directory = work / "Lupine"
    docs(directory, target)
    exe = directory / "Lupine.exe"
    shutil.copyfile(binary, exe)
    check_pe(exe)
    write(directory / "SHA256SUMS", checksums(directory.iterdir()))
    archive = work / (base + ".zip")
    with zipfile.ZipFile(archive, "w") as bundle:
        for file in sorted(directory.iterdir()):
            bundle.writestr(zipfile.ZipInfo(f"Lupine/{file.name}"), file.read_bytes(),
                            compress_type=zipfile.ZIP_DEFLATED)
    with zipfile.ZipFile(archive) as bundle:
        require(bundle.testzip() is None, "ZIP checksum error")
    if portable:
        return [archive]
    shutil.copyfile(HERE / "windows/setup.nsi", work / "setup.nsi")
    flag = "/" if os.name == "nt" else "-"
    run("makensis", flag + "V2", flag + "DVERSION=" + version, flag + f"DBUILD={build}",
        "setup.nsi", cwd=work)
    installer = work / (base + "-setup.exe")
    (work / "Lupine-setup.exe").rename(installer)
    check_pe(installer)
    return [archive, installer]


def plist(version, build):
    return {
        "CFBundleDisplayName": "Lupine", "CFBundleName": "Lupine",
        "CFBundleIdentifier": APP, "CFBundlePackageType": "APPL",
        "CFBundleShortVersionString": version, "CFBundleVersion": str(build),
        "CFBundleInfoDictionaryVersion": "6.0", "CFBundleExecutable": "Lupine",
        "CFBundleIconFile": "lupine.icns", "LSMinimumSystemVersion": "14.0",
        "LSApplicationCategoryType": "public.app-category.education",
        "NSHighResolutionCapable": True, "NSPrincipalClass": "NSApplication",
    }


def make_app(volume, binary, target, version, build):
    app = volume / "Lupine.app"
    contents = app / "Contents"
    resources = contents / "Resources"
    exe = contents / "MacOS/Lupine"
    exe.parent.mkdir(parents=True)
    shutil.copyfile(binary, exe)
    exe.chmod(0o755)
    docs(resources, target)
    shutil.copyfile(ICONS / "lupine.icns", resources / "lupine.icns")
    info = contents / "Info.plist"
    info.write_bytes(plistlib.dumps(plist(version, build)))
    return app


def macos(work, binary, target, base, version, build):
    volume = work / "volume"
    app = make_app(volume, binary, target, version, build)
    run("plutil", "-lint", app / "Contents/Info.plist")
    run("codesign", "--force", "--sign", "-", app)
    run("codesign", "--verify", "--strict", app)
    if target in (host_target(), UNIVERSAL):
        offline_test(app / "Contents/MacOS/Lupine", version)
    (volume / "Applications").symlink_to("/Applications")
    dmg = work / (base + ".dmg")
    run("hdiutil", "create", "-volname", "Lupine", "-srcfolder", volume, "-format", "UDZO", dmg)
    run("hdiutil", "verify", dmg)
    return [dmg]


def publish(files, out, base):
    out.mkdir(parents=True, exist_ok=True)
    sums = files[0].parent / (base + ".sha256")
    write(sums, checksums(files))
    files = [*files, sums]
    for path in files:
        require(not os.path.lexists(out / path.name),
                f"Artifact already exists. Use a fresh --out directory for {path.name}")
    for path in files:
        destination = out / path.name
        with path.open("rb") as src, destination.open("xb") as dst:
            shutil.copyfileobj(src, dst)
        require(sha(destination) == sha(path), f"Checksum mismatch for {destination}")
        print(destination)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", choices=ALL_TARGETS, default=host_target())
    parser.add_argument("--out", type=Path, default=ROOT / "dist", help="destination directory")
    parser.add_argument("--binary", type=Path, help="reuse a trusted local Linux build")
    parser.add_argument("--portable-only", action="store_true", help="make just a Linux tar or Windows zip")
    parser.add_argument("--preflight", action="store_true", help="check build inputs and host tools only")
    args = parser.parse_args()
    target = args.target
    version, build = metadata()
    preflight(target, args)
    if args.preflight:
        print(f"Lupine {version} build {build}. Host tools found for {target}. No binary built.")
        return
    system = "linux" if target in LINUX else "windows" if target in WINDOWS else "macos"
    base = f"Lupine-{version}-{system}-{target.split('-')[0]}"
    with tempfile.TemporaryDirectory(prefix="lupine-pack-") as tmp:
        work = Path(tmp).resolve()
        binary = args.binary.resolve() if args.binary else compile_app(work, target, version, build)
        if target in LINUX or (target in WINDOWS and sys.platform == "win32"):
            offline_test(binary, version)
        if target in LINUX:
            files = [linux_archive(work, binary, target, base)]
            if not args.portable_only:
                files.append(debian(work, version, build, target))
        elif target in WINDOWS:
            files = windows(work, binary, target, base, version, build, args.portable_only)
            if sys.platform != "win32":
                print("Cross-build. Test the installer and GUI separately on Windows.")
        else:
            files = macos(work, binary, target, base, version, build)
        publish(files, args.out.resolve(), base)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        sys.exit(f"Packaging stopped. {error}")
