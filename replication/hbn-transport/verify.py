"""Verify both manifests and replay the numerical study from the bundled records."""

# ruff: noqa: E402
import argparse
import csv
import hashlib
import json
import math
import os
import subprocess
import sys
import tempfile
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

for lib in ("OMP", "OPENBLAS", "MKL", "NUMEXPR", "BLIS"):
    os.environ[lib + "_NUM_THREADS"] = "1"

import cubic
import guard_replay
import independent
import resolution
import scattering
import tables
import transport

ROOT = Path(__file__).resolve().parent


def manifest(base):
    files = set()
    for line in (base / "SHA256SUMS").read_text().splitlines():
        expected, name = line.split("  ", 1)
        p = base / name
        if (
            name in files
            or not p.resolve().is_relative_to(base)
            or hashlib.sha256(p.read_bytes()).hexdigest() != expected
        ):
            raise ValueError(name)
        files.add(name)
    return len(files)


def compare(actual, expected, location):
    if isinstance(expected, dict):
        if expected.keys() != actual.keys():
            raise ValueError(location)
        for name in expected:
            compare(actual[name], expected[name], f"{location}/{name}")
    elif isinstance(expected, list):
        for i, (a, b) in enumerate(zip(actual, expected, strict=True)):
            compare(a, b, f"{location}/{i}")
    elif isinstance(expected, float):
        if not math.isclose(actual, expected, rel_tol=2e-7, abs_tol=1e-8):
            raise ValueError((location, actual, expected))
    elif actual != expected:
        raise ValueError((location, actual, expected))


def check(obj, stem):
    value = json.loads(json.dumps(obj, allow_nan=False))
    compare(value, json.loads((ROOT / (stem + ".json")).read_text()), stem)


def run(subdir, *args):
    return subprocess.check_output(
        [sys.executable, "-B", *args], cwd=ROOT / subdir, text=True
    ).strip()


def csv_check(per):
    with tempfile.TemporaryDirectory() as d:
        p = Path(d) / "export.csv"
        transport.export(per, p)
        with p.open() as a, (ROOT / "runs.csv").open() as b:
            for i, (x, y) in enumerate(zip(csv.reader(a), csv.reader(b), strict=True)):
                if i == 0:
                    compare(x, y, "header")
                else:
                    compare(x[:3], y[:3], "run")
                    compare(list(map(float, x[3:])), list(map(float, y[3:])), f"row {i}")


def mesh_check(k):
    check(cubic.run(k), f"third/cube{k}")


def verify(full, workers=1):
    hashes = {p.name: manifest(p) for p in [ROOT, ROOT.parent / "hbn"]}
    for folder, suite in [
        (".", "test_transport"),
        ("domains", "test_domains"),
        ("spectra", "test_spectral"),
    ]:
        run(folder, "-m", "unittest", "-q", suite)
    run("theory", "premises.py")
    path = ROOT / "traces"
    heat, per = transport.replay(path)
    check(heat, "transport")
    if (
        tables.render(json.loads((ROOT / "transport.json").read_text()))
        != (ROOT / "TABLES.md").read_text()
    ):
        raise ValueError("results supplement")
    if heat["runs"] != 344 or len(list(path.glob("*.txt.gz"))) != 344:
        raise ValueError("run count")
    csv_check(per)
    guard = guard_replay.archived(ROOT / "guard_before.json", path)
    check(guard, "guard_report")
    check(independent.audit(path), "independent")
    check(resolution.sensitivity(), "resolution")
    check(scattering.audit(), "third/summary")
    meshes = scattering.MESHES if full else (4,)
    if full:
        with ProcessPoolExecutor(max_workers=workers) as pool:
            grids = [pool.submit(mesh_check, k) for k in reversed(meshes)]
            domains = pool.submit(run, "domains", "verify_domains.py", "--full")
            spectra = pool.submit(run, "spectra", "spectral.py", "--check")
            for job in grids:
                job.result()
            domain = json.loads(domains.result())
            spectra.result()
    else:
        mesh_check(4)
        domain = json.loads(run("domains", "verify_domains.py"))
    return {
        "offline_replay": "passed",
        "files_verified": hashes,
        "runs_reanalyzed": heat["runs"],
        "primary_decision": heat["positive_gate"],
        "guard_replays": guard,
        "ordered_vs_random_percent_95": {
            p: heat["panels"][p]["vs_random"]["pct"] for p in ["short", "long"]
        },
        "independent_estimator": "passed",
        "measurement_sensitivity": "passed",
        "cubic_meshes_recomputed": meshes,
        "domains": domain,
        "all_spectra_recomputed": full,
        "separate_steps": [
            "Lean compilation",
            "force oracles",
            "new dynamics",
            "prior hBN study analyses",
        ],
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--full", action="store_true")
    parser.add_argument(
        "--workers", type=int, default=1, help="Parallel processes for the full calculation"
    )
    args = parser.parse_args()
    print(json.dumps(verify(args.full, args.workers), indent=2, allow_nan=False))
