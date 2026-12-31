"""Compare source bytes and optional fresh Lean axiom reports with the audit receipt."""

import argparse
import hashlib
import json
import re
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parent
ALLOWED = {"propext", "Classical.choice", "Quot.sound"}
SOURCE = "7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd"
MATHLIB = "56a005855ea17e0b0958f73ec801ae140b0a1679"


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def output(*args):
    run = subprocess.run(args, capture_output=True, encoding="utf8", check=False)
    require(run.returncode == 0, (run.stdout + run.stderr)[-2500:])
    return run.stdout.strip()


def parse(text):
    reports = {}
    for line in text.strip().splitlines():
        m = re.fullmatch(r"'(Rhizo\.[A-Za-z_0-9.]+)' depends on axioms: \[([^]]+)\]", line)
        require(m is not None, f"Unexpected Lean output {line!r}")
        name, raw = m.groups()
        items = raw.split(", ")
        require(set(items) <= ALLOWED and name not in reports, name)
        reports[name] = sorted(items)
    return reports


def compare_signs(certificate):
    # Cross-check only the reported leading-minor sign variations. The study's
    # separate exact determinant calculation must establish those signs.
    observed = json.loads(certificate.read_text())["primary"]
    for sector, counts in (("even", (14, 15)), ("odd", (15, 14))):
        for row, count in zip(observed[sector]["endpoints"], counts, strict=True):
            signs = row["leading_minor_signs"]
            require(len(signs) == 40 and signs[0] == "+" and set(signs) == {"+", "-"}, "signs")
            flips = sum(x != y for x, y in zip(signs[:-1], signs[1:], strict=True))
            require(row["negative"] == flips == count, "endpoint hypothesis")


def check(checkout=None, lean=False, certificate=None):
    receipt = json.loads((ROOT / "audit.json").read_text())
    require(receipt["vif_revision"] == SOURCE and receipt["mathlib_revision"] == MATHLIB, "pin")
    if checkout is not None:
        require(output("git", "-C", checkout, "rev-parse", "HEAD") == SOURCE, "revision")
        for name, value in receipt["vif_sha256"].items():
            require(digest(checkout / name) == value, name)
    if lean:
        require(checkout is not None, "--lean needs --checkout and the pinned Lake environment")
        require("version 4.35.0," in output("lean", "--version"), "Lean version")
    for name, record in receipt["extensions"].items():
        path = ROOT / name
        require(digest(path) == record["sha256"], name)
        queries = re.findall(r"^#print axioms (\S+)$", path.read_text(), re.MULTILINE)
        expected = record["axioms"]
        require(set(queries) == set(expected) and len(queries) == len(expected) > 0, name)
        require(all(set(v) <= ALLOWED for v in expected.values()), name)
        if lean:
            require(parse(output("lean", "-j1", path)) == expected, name)
    compare_signs(certificate or ROOT.parent / "certificate.json")
    return {
        "sources_and_receipt_match": True,
        "sign_variations_match": True,
        "checked_upstream_source": checkout is not None,
        "reran_lean": lean,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--checkout", type=Path, help="root of the pinned vif-lean checkout")
    parser.add_argument(
        "--lean", action="store_true", help="run in its configured Lean environment"
    )
    parser.add_argument("--certificate", type=Path, help="alternate path to certificate.json")
    args = parser.parse_args()
    print(json.dumps(check(args.checkout, args.lean, args.certificate), indent=2))
