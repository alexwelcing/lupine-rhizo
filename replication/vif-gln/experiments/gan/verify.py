"""Audit stored results. Add --deep to regenerate all decisions and dense references."""

from pathlib import Path
from concurrent.futures import ThreadPoolExecutor
from hashlib import sha256
import argparse
import json
import subprocess
import sys
import numpy as np

import analyze
import challenge
import parity
import transfer
from geometry import BOXES, EXTRA, check
from analyze import read

ROOT = Path(__file__).resolve().parent


def compare(a, b):
    if isinstance(b, dict):
        check(isinstance(a, dict) and set(a) == set(b), "Different keys")
        for key in b:
            compare(a[key], b[key])
    elif isinstance(b, list):
        check(isinstance(a, list) and len(a) == len(b), "Different list")
        for x, y in zip(a, b, strict=True):
            compare(x, y)
    elif isinstance(b, float):
        check(np.isclose(a, b, atol=1e-9, rtol=1e-8), "Changed calculation")
    else:
        check(a == b, "Changed decision")


def child(name, *options):
    result = subprocess.run(
        [sys.executable, "-B", str(ROOT / name), *options],
        check=True,
        text=True,
        cwd=ROOT,
        stdout=subprocess.PIPE,
    )
    return json.loads(result.stdout)


def checks():
    for lock in sorted(ROOT.glob("*.sha256")):
        expected, name = lock.read_text().strip().split()
        item = ROOT / name
        check(
            item.resolve().is_relative_to(ROOT)
            and sha256(item.read_bytes()).hexdigest() == expected,
            "Changed record " + name,
        )


def reconstruct(deep):
    original = read(ROOT / "extra/earlier.json")
    checked = []
    for folder, keys, source in [("data", BOXES, challenge), ("additional", EXTRA, transfer)]:
        a = read(ROOT / folder / "answers.json")
        b = read(ROOT / folder / "reference.json")
        for key in keys:
            if not deep and key not in ("W96", "Z64"):
                continue
            print("Checking " + key, file=sys.stderr, flush=True)
            compare(source.predictions(key), a[key])
            compare(source.reference(key), b[key])
            compare(parity.panel(key), original[key])
            checked.append(key)
    if deep:
        compare(parity.predict(), read(ROOT / "extra/near.json"))
        compare(parity.reference(), read(ROOT / "extra/dense.json"))
    return checked


def replay(deep=False):
    checks()
    engine = child("engine/verify.py")
    compare(engine, read(ROOT / "engine/primary.json"))
    if deep:
        compare(child("engine/compare_stencil.py"), read(ROOT / "engine/stencil.json"))
    result, tables = analyze.metrics(ROOT, engine)
    for name, rows in tables.items():
        check(
            (ROOT / name).read_text() == analyze.csv_string(rows), "Case ledger mismatch in " + name
        )
    compare(result, read(ROOT / "report.json"))
    # Run the independent high-precision sweep alongside the binary64 replay.
    flags = ["--deep"] if deep else []
    with ThreadPoolExecutor(max_workers=2) as pool:
        stress = pool.submit(child, "unloaded.py", *flags)
        equilibrium = pool.submit(child, "equilibrium/verify.py", *flags)
        checked = reconstruct(deep)
        result["limit"] = child("limit/verify.py", *flags)
        result["ablation"] = child("ablation/verify.py")
        result["cost"] = child("screen_clock.py")
        result["screen"] = stress.result()
        result["equilibrium"] = equilibrium.result()
    for study in ("limit", "ablation", "screen", "equilibrium", "cost"):
        check(result[study]["passed"], "Incomplete " + study)
    result.update(passed=True, rerun_boxes=checked, reran_near_panel=deep)
    return result


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--deep", action="store_true")
    print(json.dumps(replay(p.parse_args().deep), allow_nan=False, indent=2))
