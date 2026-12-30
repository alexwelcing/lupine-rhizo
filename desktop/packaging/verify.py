#!/usr/bin/env python3
"""Verify trusted release artifacts and exercise a Linux install under a private HOME."""
import argparse
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import time
import zipfile

from build import APP, check_pe, metadata, offline_test, require, sha


def verify_sums(manifest):
    paths = []
    for line in manifest.read_text(encoding="ascii").splitlines():
        expected, _, name = line.partition("  ")
        require(re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]*", name), f"Invalid filename in {manifest}")
        path = manifest.parent / name
        require(path not in paths and path.is_file() and not path.is_symlink(), f"Missing or duplicate {path}")
        require(sha(path) == expected, f"Checksum mismatch for {path}")
        paths.append(path)
    require(paths, f"No checksum entries in {manifest}")
    return paths


def extract(archive, directory):
    bundle = directory / "Lupine"
    bundle.mkdir()
    if archive.name.endswith(".tar.gz"):
        with tarfile.open(archive) as tar:
            for item in tar:
                path = bundle / Path(item.name).name
                require(item.isfile() and item.name == "Lupine/" + path.name, "Unexpected tar entry")
                with path.open("xb") as dest:
                    shutil.copyfileobj(tar.extractfile(item), dest)
                path.chmod(item.mode & 0o755)
    else:
        with zipfile.ZipFile(archive) as z:
            for item in z.infolist():
                path = bundle / Path(item.filename).name
                require(item.filename == "Lupine/" + path.name, "Unexpected ZIP entry")
                with path.open("xb") as dest, z.open(item) as src:
                    shutil.copyfileobj(src, dest)
    manifest = bundle / "SHA256SUMS"
    require(set(verify_sums(manifest)) | {manifest} == set(bundle.iterdir()), "Unlisted archive file")
    require("TensorLean" in (bundle / "NOTICES.txt").read_text(encoding="utf-8"), "Missing engine credits")
    studies = (bundle / "RESEARCH.md").read_text(encoding="utf-8")
    for path in ("research/README.md", "research/periodic/README.md"):
        require((Path(__file__).resolve().parent.parent / path).read_text(encoding="utf-8").strip()
                in studies, f"Missing bundled research credit for {path}")
    return bundle


def linux(archive, deb, root, version):
    require(sys.platform == "linux" and os.geteuid() != 0, "Run Linux checks on Linux as a regular user")
    bundle = extract(archive, root)
    offline_test(bundle / "lupine", version)
    home = root / "Test user 100% $local"
    data = home / "Application data"
    config = home / ".config"
    config.mkdir(parents=True)
    sentinel = config / "unrelated"
    sentinel.write_bytes(b"keep")
    env = {"PATH": os.defpath, "LANG": "C.UTF-8", "HOME": str(home), "XDG_DATA_HOME": str(data),
           "XDG_CONFIG_HOME": str(config), "XDG_CACHE_HOME": str(home / ".cache"),
           "XDG_RUNTIME_DIR": str(home), "DBUS_SESSION_BUS_ADDRESS": "unix:path=/nonexistent"}

    def invoke(*args, ok=True):
        result = subprocess.run(args, cwd=home, env=env, capture_output=True, timeout=60)
        require((result.returncode == 0) == ok,
                f"Unexpected exit {result.returncode} for {args}: {result.stderr.decode(errors='replace')}")

    installer = bundle / "install.py"
    link = home / ".local/bin/lupine-desktop"
    entry = data / "applications" / (APP + ".desktop")
    icon = data / "icons/hicolor/256x256/apps" / (APP + ".png")
    installed = home / ".local/opt" / APP
    link.parent.mkdir(parents=True)
    link.write_bytes(b"unmanaged")
    invoke(sys.executable, installer, ok=False)
    require(link.read_bytes() == b"unmanaged" and not installed.exists(), "Foreign file was disturbed")
    link.unlink()
    invoke(sys.executable, installer)
    invoke(sys.executable, installer)
    require(sha(link) == sha(bundle / "lupine") and sha(icon) == sha(bundle / "lupine.png"),
            "Installed application or icon differs")
    offline_test(link, version)
    invoke(link, "--save-study", "saved.json")
    study = home / "saved.json"
    saved = study.read_bytes()
    invoke(link, "--save-study", "saved.json", ok=False)
    require(study.read_bytes() == saved, "An existing study changed")
    study.write_bytes(saved + b"!")
    invoke(link, "--verify", "saved.json", ok=False)
    study.write_bytes(saved)
    if shutil.which("desktop-file-validate", path=os.defpath):
        invoke("desktop-file-validate", entry)
    if shutil.which("gio", path=os.defpath):
        # Exercise exactly the launcher's quoting, but ask for a file instead of a window.
        probe = root / "probe.desktop"
        text = entry.read_text(encoding="utf-8")
        probe.write_text("\n".join(line + " --save-study launched.json" if line.startswith("Exec=")
                                   else line for line in text.splitlines()), encoding="utf-8")
        invoke("gio", "launch", probe)
        for _ in range(100):
            if (home / "launched.json").exists():
                break
            time.sleep(0.05)
        invoke(link, "--verify", "launched.json")
    (bundle / "halides.csv").write_bytes(b"tampered")
    invoke(sys.executable, installer, ok=False)
    require(sha(installed / "halides.csv") != sha(bundle / "halides.csv"), "Damaged archive installed")
    invoke(sys.executable, installed / "install.py", "--uninstall")
    require(all(not os.path.lexists(p) for p in (link, entry, icon, installed)), "Uninstall left a launcher")
    require(sentinel.read_bytes() == b"keep" and study.read_bytes() == saved, "User files were disturbed")
    print("Verified Linux install, reinstall, launcher, study replay, conflict handling and removal.")
    if deb:
        debroot = root / "debian"
        invoke("dpkg-deb", "--extract", deb, debroot)
        binary = debroot / "usr/bin/lupine-desktop"
        require(sha(binary) == sha(bundle / "lupine"), "Debian and portable binaries differ")
        require((debroot / "usr/share/applications" / entry.name).is_file(), "No Debian launcher")
        offline_test(binary, version)
        print("Verified extracted Debian payload. No system package was installed.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("checksums", type=Path, help="the .sha256 file next to trusted local builds")
    args = parser.parse_args()
    paths = verify_sums(args.checksums.resolve())
    version, build = metadata()
    by_type = {path.suffix: path for path in paths}
    require(len(paths) == len(by_type), "Duplicate package type")
    with tempfile.TemporaryDirectory(prefix="lupine-verify-") as temp:
        root = Path(temp)
        if set(by_type) in ({".gz"}, {".gz", ".deb"}):
            linux(by_type[".gz"], by_type.get(".deb"), root, version)
        elif set(by_type) == {".zip"} and "macos-universal-experimental" in by_type[".zip"].name:
            from macos.check import verify_experimental
            verify_experimental(by_type[".zip"], version, build)
        elif set(by_type) in ({".zip"}, {".zip", ".exe"}):
            folder = extract(by_type[".zip"], root)
            binary = folder / "Lupine.exe"
            check_pe(binary)
            if ".exe" in by_type:
                check_pe(by_type[".exe"])
            print("Windows checksums, portable payload and x64 GUI headers verified.")
            if sys.platform == "win32":
                offline_test(binary, version)
            else:
                print("No Windows program ran in this check.")
        elif set(by_type) == {".dmg"} and sys.platform == "darwin":
            subprocess.run(["hdiutil", "verify", by_type[".dmg"]], check=True)
        else:
            raise ValueError("Expected one platform's package set. Verify Mac disk images on macOS.")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.SubprocessError, tarfile.TarError, zipfile.BadZipFile) as error:
        sys.exit(f"Verification stopped. {error}")
