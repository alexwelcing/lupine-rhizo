"""Offline hBN audit. Fresh electronic calculations and Lean compilation are separate."""

# ruff: noqa: E402
import hashlib
import json
import math
import os
import subprocess
import sys

for key in [
    "OMP_NUM_THREADS",
    "MKL_NUM_THREADS",
    "OPENBLAS_NUM_THREADS",
    "BLIS_NUM_THREADS",
    "NUMEXPR_NUM_THREADS",
]:
    os.environ[key] = "1"

import avoid
import catalogue
import crosscheck
import fingerprint
import information
import mechanism
import moments
import paths
import raman
import response
import sensitivity
import strain
import structures
from choose import select
from lattice import ROOT, read, require

ELECTRONIC = ["pbe", "coarse", "fine"]
MODELS = ["tersoff", "extep", *ELECTRONIC]


def offdisk():
    lines = (ROOT / "SHA256SUMS").read_text().splitlines()
    names = set()
    for line in lines:
        h, name = line.split("  ", 1)
        path = (ROOT / name).resolve()
        require(
            path.is_relative_to(ROOT)
            and name not in names
            and hashlib.sha256(path.read_bytes()).hexdigest() == h,
            "integrity " + name,
        )
        names.add(name)
    require(
        {
            "qe/pbe/sheet.dyn4",
            "qe/fine/sheet.dyn4",
            "qe/strain/sheet.dyn4",
            "theory/Complement.lean",
            "mechanism.json",
            "data/integer.npz",
            "sheets.extxyz",
            "theory/Sheet.lean",
            "theory/Isotope.lean",
            "response.json",
            "information.json",
            "yuan/report.json",
            "cai/results.json",
            "paths.json",
            "fingerprint.json",
        }
        <= names,
        "incomplete manifest",
    )
    return len(names)


def invoke(folder, *args):
    return subprocess.run(
        [sys.executable, "-B", *args],
        cwd=ROOT / folder,
        check=True,
        capture_output=False,
        stdout=subprocess.PIPE,
        text=True,
    ).stdout


def compare(x, y, path):
    if isinstance(y, dict):
        require(isinstance(x, dict) and x.keys() == y.keys(), "keys " + path)
        for k in y:
            compare(x[k], y[k], path + "/" + k)
    elif isinstance(y, list):
        for i, (a, b) in enumerate(zip(x, y, strict=True)):
            compare(a, b, path + "/" + str(i))
    elif isinstance(y, float):
        require(
            math.isfinite(x)
            and math.isclose(
                x,
                y,
                rel_tol=1e-5 if path.startswith("yuan") else 1e-8,
                abs_tol=1.0e-4 if path.startswith("yuan") else 1.0e-6,
            ),
            "numeric mismatch " + path,
        )
    else:
        require(x == y and type(x) is type(y), "mismatch " + path)


def check(name, x):
    compare(json.loads(json.dumps(x, allow_nan=False)), read(name + ".json"), name)
    return x


def run():
    n = offdisk()
    require(
        (ROOT / "sheets.extxyz").read_text() == structures.archive(), "isotope coordinate export"
    )
    for d, out in (("yuan", "report"), ("cai", "results")):
        check(d + "/" + out, json.loads(invoke(d, "replay.py")))
        invoke(d, "-m", "unittest", "-q", "test_" + d)
    invoke(".", "-m", "unittest", "-q", "test_hbn")
    results = check("raman", raman.replay())
    check("selection", select())
    check("catalogue", catalogue.survey())
    metrics = check("crosscheck", crosscheck.crosscheck())
    check("pooled", crosscheck.pooled_crosscheck())
    key = check("fingerprint", fingerprint.validate())
    check("moments", {m: moments.report(m) for m in MODELS})
    check("lifted", {str(m): information.verify_lift(m) for m in [3, 5]})
    explanation = check("mechanism", mechanism.replay())
    info = check("information", {m: information.compute(m) for m in MODELS})
    steps = check("paths", paths.main(MODELS))
    avoidances = avoid.verify(read("avoidance.json"))
    signals = check("response", {m: response.analyze(m) for m in ELECTRONIC})
    check("sensitivity", {m: sensitivity.audit(m) for m in ELECTRONIC})
    expanded = check("strain", strain.run())
    return {
        "offline_replay": "passed",
        "files": n,
        "fresh_scf": False,
        "lean_rebuilt_by_this_command": False,
        "survey_keys": key["keys_by_stage"],
        "first_distinct_moment_64": [
            p["original"]["first_unequal"] for p in explanation["force_models"]["fine"]
        ],
        "pairs": metrics["inversion_pairs"],
        "Cai_sheet_DFPT_64_mae": results["Cai_1L"]["fine"]["mae"],
        "Cai_sheet_pw_mae": results["Cai_1L"]["pw"]["mae"],
        "Yuan_bulk_pw_mae": results["Yuan"]["pw"]["mae"],
        "classical_interval_bounds": avoidances,
        "strain_contrasts": [c["gap"] for c in expanded["response"]["pairs"]],
        "strained": {k: expanded[k] for k in ("nominal", "scaled", "rank_reversal")},
        "primary_prediction": {m: steps[m]["transfer"]["frozen_pass"] for m in MODELS},
        "response": {
            m: {
                "secondary": signals[m]["mirror"]["pass"],
                "gaps": [r["gap"] for r in signals[m]["pairs"]],
                "TV": [r["TV_4_8"] for r in signals[m]["pairs"]],
                "triple_floor": info[m]["limits"][2]["minimax"],
            }
            for m in ELECTRONIC
        },
    }


if __name__ == "__main__":
    print(json.dumps(run(), indent=2, allow_nan=False))
