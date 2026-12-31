#!/usr/bin/env python3
"""Check the GLN reference lock offline or compare exact upstream files on request.

No GLN source is executed, built or imported. A source match establishes provenance
only. Lean and the atomistic tests independently check the local applications.
"""

import argparse
import hashlib
import json
import re
import sys
import urllib.request
from http.client import HTTPException
from pathlib import Path

LOCK = Path(__file__).resolve().with_name("gln-sources.json")
# Review changes to both the pin and its local applications before updating this
# digest of compact, sorted JSON. With no upstream files, CI can still spot drift.
LOCK_SHA256 = "81c10c9006d5476b3f0e82e4c659e0b91dc89c38b85ce152e3ab799cb9cd0cab"
MAX_BYTES = 512 * 1024


def read_lock() -> dict:
    lock = json.loads(LOCK.read_text(encoding="utf-8"))
    canonical = json.dumps(lock, sort_keys=True, separators=(",", ":")).encode()
    if hashlib.sha256(canonical).hexdigest() != LOCK_SHA256:
        raise ValueError("GLN lock changed. Review pinned hashes, lemmas and local uses.")
    cli = (LOCK.parent.parent / "distill/src/gln_check.rs").read_text(encoding="utf-8")
    if f'const REVISION: &str = "{lock["commit"]}";' not in cli:
        raise ValueError("CLI reports a different GLN revision")
    for path, item in lock["files"].items():
        if "local" in item:
            local = LOCK.parent.parent / item["local"]
            if item["anchor"] not in local.read_text(encoding="utf-8"):
                raise ValueError(f"{path} has no matching local application in {item['local']}")
    return lock


def declarations(source: str) -> set[str]:
    """Read the namespace and section forms present in these hash-pinned Lean files.

    This narrow check runs only after exact byte comparison. It does not attempt
    to parse general Lean syntax or check theorem types.
    """
    scopes: list[str] = []
    found = set()
    for line in source.splitlines():
        if line.startswith("namespace "):
            scopes.append(line.split()[1])
        elif line in ("section", "noncomputable section"):
            scopes.append("")
        elif line == "end" or line.startswith("end "):
            if not scopes or scopes.pop() != line[3:].strip():
                raise ValueError("unexpected Lean scope boundary")
        elif match := re.match(r"(?:@\[[^]]+\] )?(?:theorem|lemma) (\S+)", line):
            found.add(".".join([s for s in scopes if s] + [match[1]]))
    return found


def check_source(path: str, item: dict, data: bytes) -> None:
    if hashlib.sha256(data).hexdigest() != item["sha256"]:
        raise ValueError(f"SHA-256 mismatch for {path}")
    if path.endswith(".lean"):
        missing = set(item["lemmas"]) - declarations(data.decode())
        if missing:
            raise ValueError(f"missing declaration in {path}: {sorted(missing)}")
    elif path == "comparator.json":
        config = json.loads(data)
        if (
            config["challenge_module"] != "Challenge"
            or config["solution_module"] != "Results.All"
            or set(config["permitted_axioms"]) != {"propext", "Classical.choice", "Quot.sound"}
            or "GaussianFoundations.Mat.app_natural" not in config["theorem_names"]
        ):
            raise ValueError("GLN comparison contract differs from the reviewed version")


def self_test() -> None:
    # Test the name check independently by giving the changed namespace a matching hash.
    sample = (
        b"namespace Outer\nnamespace Inner\nsection\nend\n"
        b"theorem target : True := by trivial\nend Inner\nend Outer\n"
    )
    entry = {"sha256": hashlib.sha256(sample).hexdigest(), "lemmas": ["Outer.Inner.target"]}
    check_source("sample.lean", entry, sample)
    renamed = sample.replace(b"Inner", b"Other")
    for data, digest, expected in [
        (sample + b" ", entry["sha256"], "SHA-256 mismatch"),
        (renamed, hashlib.sha256(renamed).hexdigest(), "missing declaration"),
    ]:
        try:
            check_source("sample.lean", {**entry, "sha256": digest}, data)
        except ValueError as exc:
            if not str(exc).startswith(expected):
                raise
        else:
            raise ValueError(f"self-test failed to detect {expected}")


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args, **kwargs):
        return None


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--source-root", type=Path, help="compare files from a local GLN checkout")
    mode.add_argument("--fetch", action="store_true", help="compare pinned files over HTTPS")
    mode.add_argument("--self-test", action="store_true", help="run offline checks only (default)")
    args = parser.parse_args()
    try:
        lock = read_lock()
        self_test()
        print(f"OK GLN lock, local references and mutation tests at {lock['commit']}")
        if not args.source_root and not args.fetch:
            print("Offline checks only. Upstream bytes were not read.")
            return 0
        if args.source_root:
            root = args.source_root.resolve(strict=True)
        else:
            opener = urllib.request.build_opener(NoRedirect)
            base = f"https://raw.githubusercontent.com/{lock['repository']}/{lock['commit']}"
        for path, item in lock["files"].items():
            if args.source_root:
                source = (root / path).resolve(strict=True)
                if not source.is_relative_to(root) or not source.is_file():
                    raise ValueError(
                        f"expected a regular source file inside the checkout for {path}"
                    )
                with source.open("rb") as stream:
                    data = stream.read(MAX_BYTES + 1)
            else:
                with opener.open(f"{base}/{path}", timeout=20) as response:
                    data = response.read(MAX_BYTES + 1)
            check_source(path, item, data)
            print("OK SHA-256", path, *item.get("lemmas", []))
    except (HTTPException, OSError, ValueError) as exc:
        print(f"GLN reference check failed: {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
