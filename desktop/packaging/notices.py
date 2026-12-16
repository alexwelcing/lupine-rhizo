#!/usr/bin/env python3
"""Refresh the release's deduplicated crate notices after cargo fetch --locked."""
from hashlib import sha256
import json
from pathlib import Path
import subprocess

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
LICENSES = HERE / "licenses"


def sources(crate, directory, directories):
    """Supplement archives that omit the repository's top-level license."""
    paths = sorted(p for p in directory.iterdir() if p.is_file() and
                   p.name.upper().startswith(("LICENSE", "LICENCE", "COPYING",
                                              "COPYRIGHT", "UNLICENSE", "NOTICE")))
    if paths:
        return paths
    repo = crate.get("repository", "")
    if repo.endswith("/nsh"):
        nsh_paths = [LICENSES / "nsh.txt"]
        tp = directory / "third_party"
        if tp.is_dir():
            nsh_paths.extend(sorted(p for p in tp.rglob("*") if p.is_file() and
                                    p.name.upper().startswith(("LICENSE", "LICENCE", "COPYING",
                                                               "COPYRIGHT", "UNLICENSE", "NOTICE"))))
        return nsh_paths
    if repo.endswith("/objc2"):
        return [LICENSES / "objc2.txt", LICENSES / "mit.txt"]
    if repo.endswith("/rust-i18n"):
        return [directories["rust-i18n"] / "LICENSE"]
    if repo.endswith("/hexf"):
        return [LICENSES / "hexf.txt"]
    if repo.endswith("/RaTeX"):
        return [LICENSES / "ratex.txt"]
    if crate["name"] in {"taffy", "wuff"}:
        return [LICENSES / (crate["name"] + ".txt")]
    if crate["name"] in {"mac", "r-efi"} and "Apache-2.0" in crate["license"]:
        return [LICENSES / "apache.txt"]
    raise ValueError(f"Supply a license for {crate['name']} {crate['version']}")


def main():
    data = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--format-version", "1", "--frozen"], cwd=ROOT))
    crates = [p for p in data["packages"] if p.get("source")]
    directories = {p["name"]: Path(p["manifest_path"]).parent for p in crates}
    fingerprint = sha256((ROOT / "Cargo.lock").read_bytes()).hexdigest()
    out = ["Lupine dependency notices", f"Cargo.lock SHA-256 {fingerprint}", "",
           "This inventory includes build tools and dependencies for other targets.",
           "Numbers in brackets identify the license texts and notices below.",
           "For individual crate sources, visit https://crates.io/crates/<name>/<version>.",
           ""]
    texts = {}

    def add(path):
        body = path.read_text(encoding="utf-8").strip()
        if not body:
            raise ValueError(f"Empty license file {path}")
        number = texts.setdefault(body, len(texts) + 1)
        return f"[{number}]"

    for p in sorted(crates, key=lambda p: (p["name"], p["version"])):
        paths = sources(p, Path(p["manifest_path"]).parent, directories)
        refs = " ".join(add(path) for path in paths)
        out.append(f"{p['name']} {p['version']}  {p['license']}  {refs}")
    out.append("Rust standard library  https://github.com/rust-lang/rust  " +
               add(LICENSES / "apache.txt") + " " + add(LICENSES / "mit.txt"))
    for body, number in texts.items():
        out.extend(["", f"[{number}]", "", body])
    with (HERE / "THIRD-PARTY.txt").open("w", encoding="utf-8", newline="\n") as file:
        file.write("\n".join(out) + "\n")
    print(f"Collected {len(crates)} crates, {len(texts)} unique notices.")


if __name__ == "__main__":
    main()
