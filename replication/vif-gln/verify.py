"""Offline handoff verifier. Run with Python 3.12 after installing requirements.txt."""

import argparse
import hashlib
import json
import os
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent
CHECKS = {
    "archive": "periodic/archive",
    "periodic": "periodic",
    "framework": "framework",
    "energy": "energy",
}


def integrity():
    seen = set()
    for line in (ROOT / "SHA256SUMS").read_text(encoding="utf-8").splitlines():
        digest, name = line.split("  ", 1)
        path = ROOT / name
        if (
            not re.fullmatch("[a-f0-9]{64}", digest)
            or name in seen
            or not path.resolve().is_relative_to(ROOT)
        ):
            raise ValueError(f"Invalid manifest entry {name}")
        if hashlib.sha256(path.read_bytes()).hexdigest() != digest:
            raise ValueError(f"Changed file {name}")
        seen.add(name)
    if (
        not {
            "verify.py",
            "energy/Endpoints.lean",
            "Threshold.lean",
            "tour.py",
            *(f"{p}/verify.py" for p in CHECKS.values()),
        }
        <= seen
    ):
        raise ValueError("Incomplete handoff manifest")
    return len(seen)


def run(folder, command):
    env = dict(
        os.environ,
        PYTHONUTF8="1",
        OMP_NUM_THREADS="1",
        OPENBLAS_NUM_THREADS="1",
        MKL_NUM_THREADS="1",
    )
    output = subprocess.run(
        command,
        cwd=ROOT / folder,
        env=env,
        stdout=subprocess.PIPE,
        check=True,
        text=True,
        encoding="utf-8",
    )
    return output.stdout


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--only",
        choices=list(CHECKS),
        help="replay a single section after integrity checks",
    )
    parser.add_argument(
        "--lean", action="store_true", help="also check the standalone Lean arithmetic"
    )
    args = parser.parse_args()
    if not __debug__ or os.getenv("PYTHONOPTIMIZE"):
        parser.error("Use unoptimized Python to keep all numerical checks enabled")
    report = {
        "schema": "rhizo.vif-gln.replay.v1",
        "files_verified": integrity(),
        "lean": "skipped",
    }
    for label, folder in CHECKS.items():
        if not args.only or label == args.only:
            print(f"Checking {label}", file=sys.stderr, flush=True)
            result = json.loads(run(folder, [sys.executable, "-B", "verify.py"]))
            if not isinstance(result, dict) or not result or result.get("passed", True) is not True:
                raise ValueError(f"Missing or unsuccessful result for {label}")
            report[label] = result
    if not args.only:
        from fractions import Fraction

        from tour import alloy, walkthrough

        tour = walkthrough()
        if [alloy(Fraction(c))["flagged"] for c in ("0.005", "0.05", "0.06")] != [2, 1, 0]:
            raise ValueError("Unexpected threshold sensitivity in the guided example")
        for name in ("alloy", "framework", "energy"):
            if not (ROOT / tour[name]["next_test"]).is_file():
                raise ValueError(f"Missing review guide for {name}")
        report["tour"] = tour["schema"]
    if args.lean:
        version = run("energy", ["lean", "--version"])
        if "version 4.35.0," not in version:
            raise RuntimeError("Use Lean 4.35.0 for the arithmetic check")
        report["lean"] = []
        for folder, file in [(".", "Threshold.lean"), ("energy", "Endpoints.lean")]:
            output = run(folder, ["lean", file])
            if "sorryAx" in output or "declaration uses 'sorry'" in output:
                raise ValueError(f"Incomplete proof in {file}")
            report["lean"].extend(output.strip().splitlines())
    report["passed"] = True
    print(json.dumps(report, ensure_ascii=True, sort_keys=True, indent=2))


if __name__ == "__main__":
    main()
