"""Check stationary force balance, full spectra and harmonic-product decisions."""

import argparse
import json
import sys
from collections import Counter
from hashlib import sha256
from math import exp, expm1, fsum
from pathlib import Path

import numpy as np

sys.path.insert(1, str(Path(__file__).resolve().parent.parent))
from engine.lammps_check import TABLE_SHA256, WHEEL
from geometry import operator, reflection
from router import Stream, full, matrix, shadow

from relax import BOXES, HERE, LEVELS, PLAN, STEP, check, evaluate, ideal, loads, peak
from spectrum import mass, spectrum

LIMIT = 1e-7
METHODS = ("stream", "sparse", "blind", "budgeted")


def ratio(answer, reference, true):
    if not (answer["valid"] and reference["valid"]):
        return {"within": False, "route": answer["route"]}
    log = 0.5 * (answer["logdet"] - reference["logdet"])
    delta = log - true
    rel = abs(expm1(delta))
    return {
        "route": answer["route"],
        "log_ratio": log,
        "absolute_log_error": abs(delta),
        "relative_error": rel,
        "within": abs(delta) <= LIMIT and rel <= LIMIT,
    }


def inspect(key, folder, eigs, deep, manifest):
    from scipy.sparse import issparse

    nominal, side, types = ideal(key)
    n = len(types)
    count = 1 + 2 * len(LEVELS)
    p = folder / (key + ".npz")
    check(sha256(p.read_bytes()).hexdigest() == manifest["sha256"][key], "Engine record changed")
    with np.load(p, allow_pickle=False) as z:
        coords, energy, forces, cols, iterations = [
            z[k] for k in ("x", "energy", "force", "column", "iterations")
        ]
    check(
        coords.shape == forces.shape == (count, n, 3)
        and energy.shape == iterations.shape == (count,)
        and cols.shape == (count, 3 * n)
        and eigs.shape == (count, 3 * n - 3),
        "Missing record",
    )
    check(np.isfinite(eigs).all() and np.all(np.diff(eigs, axis=1) >= 0), "Invalid spectra")
    check(np.all(eigs > 0), "Nonpositive physical mode")
    R = operator(key)
    stream = Stream(R)
    states = []
    summary = []
    # Mass factor linking the grounded determinant to the product of
    # all positive eigenvalues of the mass-weighted unpinned matrix.
    masses = mass(types)
    log_mass = 3 * (np.log(masses.sum()) - np.log(masses).sum())
    for i, (path, val, external) in enumerate(loads(key)):
        x = coords[i]
        check(
            peak(x[0] - nominal[0]) == 0 and peak(x - nominal) < min(side) / 4, "Gauge or wrapping"
        )
        e, f, H = evaluate(x, side, types)
        check(issparse(H), "Missing analytical derivative")
        # No eigenspectra or engine results reach the stream.
        adaptive = stream.decide(H)
        K = matrix(H)
        unconditional = shadow(K, R)
        answers = {"stream": adaptive, "sparse": full(K), "blind": unconditional["answer"]}
        raw = eigs[i]
        if deep or n <= 96:
            check(peak(raw - spectrum(H, types)) < 1e-10, "Spectrum replay")
        check(answers["sparse"]["valid"], "Stability disagreement")
        check(
            abs(answers["sparse"]["logdet"] + log_mass - fsum(np.log(raw))) < 1e-7, "Mass identity"
        )
        tip = (x[1] - nominal[1]) - (x[0] - nominal[0])
        work = float(external[1] @ tip)
        state = {
            "frame": key,
            "direction": path,
            "load": val,
            "iterations": int(iterations[i]),
            "bare_ev": e,
            "loaded_ev": e - work,
            "work_ev": work,
            "max_site_motion": float(np.linalg.norm(x - nominal, axis=1).max()),
            "net_residual": peak(f + external),
            "lammps_net": peak(forces[i] + external),
            "energy_error": abs(e - float(energy[i])),
            "force_error": peak(forces[i] - f),
            "sample_column_error": peak(cols[i] - H[:, [3]].toarray().ravel()),
            "minimum_mode_squared": float(raw.min()),
            "route": adaptive["route"],
            "guarded_mirror": unconditional["take"],
        }
        states.append(state)
        if i == 0:
            base = answers
            continue
        truth = 0.5 * fsum(np.log(raw) - np.log(eigs[0]))
        row = {
            "frame": key,
            "direction": path,
            "load": val,
            "log_ratio": truth,
            "product_ratio": exp(truth),
        }
        for k, answer in answers.items():
            row[k] = ratio(answer, base[k], truth)
        bound = expm1(0.5 * (adaptive.get("log_bound", 0.0) + base["stream"].get("log_bound", 0.0)))
        need_full = bound > LIMIT / 2 or not adaptive["valid"] or not base["stream"]["valid"]
        row["budgeted"] = row["sparse"] if need_full else row["stream"]
        row["budget_fallback"] = need_full
        row["omission_cap"] = bound
        summary.append(row)
    r, idx = reflection(key)
    a, b = coords[-2:] - nominal
    odd = {
        "configuration_max": peak(a @ r - b[idx]),
        "log_difference": abs(summary[-2]["log_ratio"] - summary[-1]["log_ratio"]),
    }
    return states, summary, odd


def audit(folder, deep):
    check(sha256((HERE / "PROTOCOL.md").read_bytes()).hexdigest() == PLAN, "Design changed")
    manifest = json.loads((folder / "manifest.json").read_text())
    check(
        (manifest["table"], manifest["lammps"], manifest["step"]) == (TABLE_SHA256, WHEEL, STEP),
        "Engine mismatch",
    )
    if folder.resolve() == (HERE / "data").resolve():
        expected = {"manifest.json", "eigenvalues.npz", *(key + ".npz" for key in BOXES)}
        for line in (HERE / "records.sha256").read_text().splitlines():
            digest, name = line.split("  ")
            check(name in expected, "Unexpected record")
            expected.remove(name)
            check(sha256((folder / name).read_bytes()).hexdigest() == digest, "Changed archive")
        check(not expected, "Missing archive")
    states, rows, odd = [], [], {}
    with np.load(folder / "eigenvalues.npz", allow_pickle=False) as z:
        for key in BOXES:
            group, answers, odd[key] = inspect(key, folder, z[key], deep, manifest)
            states.extend(group)
            rows.extend(answers)
    check(len(states) == 44 and len(rows) == 40, "Coverage")
    maxima = {
        k: max(s[k] for s in states)
        for k in (
            "net_residual",
            "lammps_net",
            "energy_error",
            "force_error",
            "sample_column_error",
            "max_site_motion",
        )
    }
    results = {}
    for name in METHODS:
        failures = [(r["frame"], r["direction"], r["load"]) for r in rows if not r[name]["within"]]
        results[name] = {
            "out_of_tolerance": len(failures),
            "failures": failures,
            "max_relative": max(r[name].get("relative_error", 0.0) for r in rows),
            "max_log": max(r[name].get("absolute_log_error", 0.0) for r in rows),
            "routes": dict(Counter(r[name]["route"] for r in rows)),
        }
    stationary = (
        maxima["net_residual"] < 1e-10
        and maxima["lammps_net"] < 1e-10
        and maxima["energy_error"] < 1e-7
        and maxima["force_error"] < 1e-8
    )
    symmetry = all(
        s["configuration_max"] < 1e-9 and s["log_difference"] < LIMIT for s in odd.values()
    )
    return {
        "passed": True,
        "stationary_met": stationary,
        "mirror_pair_met": symmetry,
        "stream_met": stationary and symmetry and results["stream"]["out_of_tolerance"] == 0,
        "diagonalized": 44 if deep else 22,
        "maxima": maxima,
        "lowest_mode_squared": min(s["minimum_mode_squared"] for s in states),
        "comparison": results,
        "extra_fallbacks": sum(r["budget_fallback"] for r in rows),
        "odd_check": odd,
        "states": states,
        "ratios": rows,
    }


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("directory", nargs="?", type=Path, default=HERE / "data")
    p.add_argument("--deep", action="store_true")
    opts = p.parse_args()
    print(json.dumps(audit(opts.directory, opts.deep), indent=2, allow_nan=False))
