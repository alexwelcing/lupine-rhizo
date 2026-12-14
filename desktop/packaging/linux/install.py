#!/usr/bin/env python3
"""Install or remove the archived Linux build for one user without privileges."""
import argparse
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

APP = "dev.lupine.Lupine"
HERE = Path(__file__).resolve().parent
FILES = {"lupine", "lupine.png", "install.py", "Lupine.desktop.in", "GUIDE.txt",
         "RESEARCH.md", "halides.csv", "NOTICES.txt"}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def verify(root):
    manifest = root / "SHA256SUMS"
    require(manifest.is_file() and not manifest.is_symlink(), f"Missing {manifest}")
    pending = FILES.copy()
    for line in manifest.read_text(encoding="ascii").splitlines():
        expected, _, name = line.partition("  ")
        require(name in pending, f"Unexpected entry in {manifest}")
        pending.remove(name)
        path = root / name
        require(path.is_file() and not path.is_symlink(), f"Missing file {path}")
        actual = hashlib.sha256(path.read_bytes()).hexdigest()
        require(expected == actual, f"Checksum mismatch for {path}")
    require(not pending, f"Incomplete {manifest}")


def desktop(root, source_dir):
    # Desktop entries use two quoting layers. No shell parses this command.
    path = str(root / "lupine")
    require(not any(c in path for c in "\r\n\t="), "Unsupported character in home path")
    escaped = "".join("\\" + c if c in '\\"$`' else c for c in path)
    quoted = escaped.replace("\\", "\\\\").replace("%", "%%")
    source = (source_dir / "Lupine.desktop.in").read_text(encoding="utf-8")
    # GLib checks the executable before processing %% in a path. Pass those
    # paths as a single argument so the launcher can resolve them correctly.
    prefix = "/usr/bin/env " if "%" in path else ""
    return source.replace("Exec=/usr/bin/lupine-desktop", f'Exec={prefix}"{quoted}"')


def links(home, data, root):
    return {
        home / ".local/bin/lupine-desktop": root / "lupine",
        data / "applications" / (APP + ".desktop"): root / (APP + ".desktop"),
        data / "icons/hicolor/256x256/apps" / (APP + ".png"): root / "lupine.png",
    }


def check_managed(root, data):
    require(root.is_dir() and not root.is_symlink(), f"Unmanaged path {root}")
    verify(root)
    managed = FILES | {"SHA256SUMS", APP + ".desktop", "data-home"}
    require({p.name for p in root.iterdir()} == managed,
            f"Unexpected files in {root}. Move your files elsewhere first.")
    for name in ("data-home", APP + ".desktop"):
        require(not (root / name).is_symlink(), f"Unexpected link in {root}")
    previous = (root / "data-home").read_text(encoding="utf-8")
    require(previous == str(data), f"Run again with XDG_DATA_HOME set to {previous}")
    require((root / (APP + ".desktop")).read_text(encoding="utf-8") == desktop(root, root),
            f"Edited desktop entry in {root}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--uninstall", action="store_true", help="remove this user's installation")
    args = parser.parse_args()
    require(sys.platform == "linux" and os.geteuid() != 0, "Run as your own Linux user without sudo.")
    home = Path.home()
    data = Path(os.environ.get("XDG_DATA_HOME") or home / ".local/share")
    require(home.is_absolute() and data.is_absolute(), "Use absolute HOME and XDG_DATA_HOME paths.")
    root = home / ".local/opt" / APP
    destinations = links(home, data, root)
    existing = os.path.lexists(root)
    if existing:
        check_managed(root, data)
    for link, target in destinations.items():
        if os.path.lexists(link):
            require(existing and link.is_symlink() and os.readlink(link) == str(target),
                    f"Refusing to replace {link}")
    if args.uninstall:
        require(existing, "No per-user installation found.")
        for link in destinations:
            link.unlink(missing_ok=True)
        for name in FILES | {"SHA256SUMS", APP + ".desktop", "data-home"}:
            (root / name).unlink()
        root.rmdir()
        print("Removed Lupine. Your data and engine installations are unchanged.")
        return

    verify(HERE)
    entry = desktop(root, HERE)
    root.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=root.parent, prefix=".lupine-") as tmp:
        staged, old = Path(tmp) / "new", Path(tmp) / "old"
        staged.mkdir()
        for name in FILES | {"SHA256SUMS"}:
            shutil.copyfile(HERE / name, staged / name)
        verify(staged)
        (staged / "lupine").chmod(0o755)
        (staged / "install.py").chmod(0o755)
        subprocess.run([staged / "lupine", "--self-test"], cwd=staged, check=True, timeout=60)
        (staged / "data-home").write_text(str(data), encoding="utf-8")
        (staged / (APP + ".desktop")).write_text(entry, encoding="utf-8")
        created = []
        try:
            for link, target in destinations.items():
                if not link.is_symlink():
                    link.parent.mkdir(parents=True, exist_ok=True)
                    link.symlink_to(target)
                    created.append(link)
            if existing:
                root.rename(old)
            staged.rename(root)
        except BaseException:
            if old.exists() and not root.exists():
                old.rename(root)
            for link in created:
                link.unlink()
            raise
    print("Installed Lupine. Open it from Applications or run", home / ".local/bin/lupine-desktop")
    print("To remove it, run the installed install.py with --uninstall.")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        sys.exit(f"Lupine installation stopped. {error}")
