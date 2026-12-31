"""Offline molecular study replay. Lean and fresh electronic reruns are separate."""
# ruff: noqa: E402  # Thread configuration must precede NumPy import.

import argparse
import hashlib
import json
import math
import os
import subprocess
import sys

for variable in (
    "OPENBLAS_NUM_THREADS",
    "OMP_NUM_THREADS",
    "MKL_NUM_THREADS",
    "NUMEXPR_NUM_THREADS",
    "BLIS_NUM_THREADS",
):
    os.environ[variable] = "1"

import avoid
import carbon
import challenge
import exact
import paired
import predict
import ranking
import response
import transfer
from aligned import enumerate_patterns
from choose import select
from pencil import ROOT, require
from reduction import controls, summarize


def digest(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()


def checksums():
    records = {}
    for row in (ROOT / "SHA256SUMS").read_text().splitlines():
        h, name = row.split("  ", 1)
        p = (ROOT / name).resolve()
        require(
            p.is_relative_to(ROOT) and name not in records and digest(p) == h,
            "altered file " + name,
        )
        records[name] = h
    for name in (
        "DESIGN.md",
        "REDUCTION.md",
        "decision.json",
        "certificate.json",
        "avoidance.json",
        "theory/audit.json",
        "pbe/sensitivity.json",
        "infrared/result.json",
        "counts.json",
        "transfer.json",
    ):
        require(name in records, "missing digest " + name)
    return len(records)


def stored(name):
    return json.loads((ROOT / name).read_text())


def compare(a, b, msg):
    if isinstance(a, dict):
        require(a.keys() == b.keys(), "keys " + msg)
        for k, v in a.items():
            compare(v, b[k], msg + "/" + k)
    elif isinstance(a, list):
        for i, (x, y) in enumerate(zip(a, b, strict=True)):
            compare(x, y, msg + f"/{i}")
    elif isinstance(a, float):
        require(
            math.isfinite(a) and math.isclose(a, b, abs_tol=1e-7, rel_tol=1e-9), "number " + msg
        )
    else:
        require(type(a) is type(b) and a == b, "value " + msg)


def invoke(folder, *args):
    return subprocess.run(
        [sys.executable, "-B", *args],
        cwd=ROOT / folder,
        check=True,
        text=True,
        stdout=subprocess.PIPE,
    ).stdout


def core(quick):
    decision = select()
    compare(decision, stored("decision.json"), "decision")
    choice = decision["choice"]
    require(
        choice["q_cm"] == 672 and [choice[k]["site"] for k in ("start", "end")] == [6, 7],
        "selection changed",
    )
    require(choice["margin"] > 0.05, "insufficient clearance")
    cert = {name: exact.audit(name, choice) for name in ("primary", "alternate")}
    require(cert == stored("certificate.json"), "exact certificate differs")
    for i, branch in enumerate(("even", "odd")):
        info = cert["primary"][branch]
        require(
            [r["negative"] for r in info["endpoints"]]
            == [choice[k]["counts"][i] for k in ("start", "end")],
            "inertia",
        )
        require(len(info["isolating_intervals"]) == 1, "contact")
        require(not cert["alternate"][branch]["isolating_intervals"], "alternate")
    summary = transfer.analyze(cert)
    compare(summary, stored("transfer.json"), "transfer")
    crossing = summary["transfers"]["primary"]["exchange"]
    require(crossing and crossing["direct_gap"] < 1e-5, "crossing")
    compare(transfer.trace(), stored("curves.json"), "curves")
    count = controls()
    count["timing"] = summarize(stored("timing.json"), count["routes"]["paired"]["runs"])
    compare(count, stored("counts.json"), "controls")
    invoke(".", "-m", "unittest", "test_rotor")
    compare(predict.forecast(), stored("prediction.json"), "carbon forecast")
    compare(paired.outside(), stored("paired.json"), "paired carbon")
    compare(
        {n: response.forecast(n) for n in response.MODELS}, stored("response.json"), "mode response"
    )
    result = challenge.score()
    compare(result, stored("challenge.json"), "dense reference")
    order = None
    if not quick:
        compare(carbon.check(), stored("carbon.json"), "first test")
        alt = stored("avoidance.json")
        require(avoid.verify(alt["cover"]) == alt["result"], "tagged gap")
        compare(enumerate_patterns(), stored("aligned.json"), "all placements")
        order = ranking.verify(stored("ranking.json"))
    return {
        "carbon_ranking_certificate": order,
        "second_model": result["gfn1_a"]["scores"],
        "choice": choice,
        "crossing": crossing,
        "exact_15N_cover_checked": not quick,
        "aligned_patterns_checked": 0 if quick else 4096,
        "count_grid": 1001,
        "timing": count["timing"],
    }


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument(
        "--quick",
        action="store_true",
        help="omit the interval covers, additional carbon controls and full H/D enumeration",
    )
    quick = p.parse_args().quick
    n = checksums()
    result = core(quick)
    proof = json.loads(invoke("theory", "check_proofs.py"))
    require(proof["sources_and_receipt_match"] and proof["sign_variations_match"], "Lean receipt")
    ir = json.loads(invoke("infrared", "check_ir.py"))
    compare(ir, stored("infrared/result.json"), "infrared")
    faults = json.loads(invoke("infrared", "faults.py"))
    require(len(faults["detected"]) == 5 and ir["numerical_criteria_met"], "IR controls")
    compare(json.loads(invoke("pbe", "verify.py")), stored("pbe/gradients.json"), "PBE forces")
    compare(
        json.loads(invoke("pbe", "sensitivity.py")), stored("pbe/sensitivity.json"), "PBE energies"
    )
    invoke("pbe", "-m", "unittest", "test_gradients")
    print(
        json.dumps(
            {
                "replay": "passed",
                "files": n,
                **result,
                "infrared": True,
                "PBE_records": True,
                "formal_receipt": proof,
            },
            indent=2,
            allow_nan=False,
        )
    )


if __name__ == "__main__":
    main()
