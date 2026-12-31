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
    "experiments": "experiments",
    "benchmarks": "benchmarks",
    "materials": "materials",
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
            "experiments/README.md",
            "experiments/METHOD.md",
            "experiments/ledger.json",
            "experiments/test_decisions.py",
            "experiments/pipeline/data/storage.json",
            "experiments/pipeline/data/sequential.npz",
            "experiments/pipeline/data/packed.npz",
            "experiments/pipeline/data/trials.json",
            *(f"experiments/pipeline/return/{name}" for name in (
                "PROTOCOL.md", "MATCHING.md", "README.md", "verify.py", "direct.py", "audit.py",
                "Cu7.npz", "certificate/alternate.json", "path/verify.py", "data/seal.json",
                "data/trials.json", "comparison/reference.npz", "matched/scores.json", "Copper.pdf")),
            "experiments/coded/data/observations.json",
            "experiments/coded/flip/data/results.json",
            "experiments/spectral/records/replay.json",
            "experiments/ionic/transfer.npz",
            "experiments/ionic/reference.npz",
            "experiments/nickel/data/records.npz",
            "experiments/lithium/data/seal.json",
            "experiments/lithium/report.json",
            *(f"experiments/gan/{file}" for file in (
                "frames.csv", "controls.csv", "near.csv", "report.json", "REPLAY.md",
                "NUMERICS.md", "TIMING.md", "cost.json.gz", "screen_clock.py",
                "unloaded.json", "screen.py", "limit/data/results.json", "ablation/data/trials.json.gz",
                "engine/primary.json", "equilibrium/verify.py", "probe.py", "router.py")),
            *(f"experiments/{key}/{file}" for key in ("pipeline", "coded", "coded/flip", "ionic", "lithium", "nickel", "spectral", "gan")
              for file in ("PROTOCOL.md", "PROTOCOL.sha256", "README.md", "verify.py")),
            "benchmarks/README.md",
            "benchmarks/result.svg",
            "benchmarks/titanate/verify.py",
            "benchmarks/titanate/outputs.json",
            "benchmarks/vacancy/verify.py",
            "benchmarks/vacancy/witness/x.npz",
            "benchmarks/vacancy/witness/y.npz",
            "benchmarks/vacancy/seeds.json",
            "benchmarks/vacancy/response/data.json",
            "materials/README.md",
            "materials/inputs.json",
            "materials/extra.json",
            "materials/paths.csv",
            "materials/paths.svg",
            "materials/periodic/results.json",
            "materials/molecular/replay.py",
            "materials/independent/result.json",
            "energy/Endpoints.lean",
            "energy/PartnerFloor.lean",
            "energy/vif/Minimum.lean",
            "energy/vif/Fock.lean",
            "energy/vif/Fixed.lean",
            "energy/vif/Equality.lean",
            "energy/vif/check.py",
            "energy/vif/audit.json",
            "energy/vif/AuditRhizo.lean",
            "energy/identity.py",
            "energy/partner_check.py",
            "media/make_lab.py",
            "media/Count.srt",
            "Count.mp4",
            "claims.json",
            "lab.html",
            "brief.pdf",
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
        "--lean", action="store_true", help="also check the Lean arithmetic and scalar energy proof"
    )
    parser.add_argument(
        "--vif", type=Path, metavar="CHECKOUT",
        help="also build the VIF matrix and occupation proofs against a pinned vif-lean checkout",
    )
    args = parser.parse_args()
    if args.vif and args.only and args.only != "energy":
        parser.error("Use --vif with --only energy or with all sections")
    if not __debug__ or os.getenv("PYTHONOPTIMIZE"):
        parser.error("Use unoptimized Python to keep all numerical checks enabled")
    report = {
        "schema": "rhizo.vif-gln.replay.v1",
        "files_verified": integrity(),
        "lean": "skipped",
        "vif_matrix": "skipped",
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
        for name in ("alloy", "framework", "energy", "experiments"):
            if not (ROOT / tour[name]["next_test"]).is_file():
                raise ValueError(f"Missing review guide for {name}")
        report["tour"] = tour["schema"]
        report["lab"] = run(".", [sys.executable, "-B", "media/make_lab.py", "--check"]).strip()
    # Tie each chapter to a successful replay, independently of the prose.
    claims = json.loads((ROOT / "claims.json").read_text(encoding="utf-8"))
    if [x["from"] for x in claims["chapters"]] != list(range(0, 120, 20)):
        raise ValueError("Expected all six film chapters")
    matched = []
    for chapter in claims["chapters"]:
        if not (ROOT / chapter["read"]).is_file() or chapter["until"] != chapter["from"] + 20:
            raise ValueError(f"Invalid claim index for {chapter['title']}")
        for key, expected in chapter["checks"].items():
            if args.only and key.partition(".")[0] != args.only:
                continue
            value = report
            for part in key.split("."):
                value = value[int(part)] if isinstance(value, list) else value[part]
            if value != expected:
                raise ValueError(f"Evidence for {key} differs from the figure index")
            matched.append(key)
    report["matched_evidence"] = matched
    if args.lean:
        version = run("energy", ["lean", "--version"])
        if "version 4.35.0," not in version:
            raise RuntimeError("Use Lean 4.35.0 for the arithmetic check")
        report["lean"] = []
        report["lean_files"] = []
        for folder, file in [
            (".", "Threshold.lean"),
            ("energy", "Endpoints.lean"),
            ("energy", "PartnerFloor.lean"),
        ]:
            output = run(folder, ["lean", "-DwarningAsError=true", file])
            if "sorryAx" in output or "declaration uses 'sorry'" in output:
                raise ValueError(f"Incomplete proof in {file}")
            report["lean_files"].append(file)
            report["lean"].extend(output.strip().splitlines())
    if args.vif:
        audit = json.loads(run("energy/vif", [sys.executable, "-B", "check.py", str(args.vif.resolve())]))
        saved = json.loads((ROOT / "energy/vif/audit.json").read_text(encoding="utf-8"))
        if audit != saved or audit.get("passed") is not True:
            raise ValueError("VIF matrix replay differs from the recorded audit")
        report["vif_matrix"] = audit
    report["passed"] = True
    print(json.dumps(report, ensure_ascii=True, sort_keys=True, indent=2))


if __name__ == "__main__":
    main()
