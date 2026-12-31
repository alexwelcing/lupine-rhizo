"""Recompute both decisions and optionally diagonalize all directly evaluated columns."""

import argparse
from hashlib import sha256
import json
from pathlib import Path
import math
import sys
from statistics import median
import subprocess

import numpy as np
from trial import ARMS, CELLS, SEED, HERE, compute, design, need, positions
from evidence import authenticate, extract, geometry, inputs, read
import matching


def decision(m):
    accuracy = (
        m["physical_checks"]
        and m["max_force"] <= 1e-8
        and m["max_raw"] <= 1e-5
        and m["max_log"] <= 1e-6
        and m["max_relative"] <= 1e-7
    )
    cost = (
        5 * m["calls"][1] <= 4 * m["calls"][0]
        and m["wall"]["ratio"] >= 1.20
        and m["wall"]["wins"] >= 6
    )
    return dict(accuracy=accuracy, cost=cost, met=accuracy and cost)


def clocks(rounds, name):
    pairs = [
        [next(z[name] for z in r["results"] if z["method"] == a) for a in ARMS] for r in rounds
    ]
    need(
        len(pairs) == 8 and np.isfinite(pairs).all() and np.min(pairs) > 0,
        "Missing or invalid time",
    )
    a, b = map(median, zip(*pairs, strict=True))
    ratios = [x / y for x, y in pairs]
    return dict(seconds=[a, b], ratio=a / b, wins=sum(r > 1 for r in ratios), paired=ratios)


def child(path):
    run = subprocess.run(
        [sys.executable, "-B", str(HERE / path)], check=True, text=True, stdout=subprocess.PIPE
    )
    d = json.loads(run.stdout)
    need(d["passed"], "Failed " + path)
    return d


def states_ok(k, connect):
    base = compute.REF / "states" if k == "Cu6" else HERE
    details = read(base / (k + ".json"))
    ok = (
        details["atoms"] == 4 * int(k[-1]) ** 3 - 1
        and details["mass"] == 63.546
        and all(details[t]["force_max"] < 5e-5 for t in "xy")
    )
    if k == "Cu7":
        return ok and connect["connectivity_met"]
    path = read(compute.REF / "downhill.json")["cases"]["Cu6"]
    return ok and all(
        z["release_minus_saddle_ev"] < 0
        and z["release_outward_force_ev_per_A"] > 0
        and abs(z["endpoint_minus_minimum_ev"]) < 1e-7
        and z["max_site_error_A"] < 1e-4
        and z["other_endpoint_max_error_A"] > 1
        and z["force_max"] < 5e-5
        for z in [path["plus"], path["minus"]]
    )


def reference(k, arrays, metadata):
    logs = []
    freq = []
    gaps = []
    signs = []
    for i, x in enumerate(positions(k)):
        base = k + "-" + "xy"[i]
        row = metadata[base]
        need(
            row["coordinates"] == compute.digest(x) and row["calls"] == x.size * 2,
            "Changed Cartesian inputs",
        )
        w = arrays[base + "-eigenvalues"]
        need(
            w.shape == (x.size - 3,) and np.isfinite(w).all() and min(np.diff(w)) >= 0,
            "Invalid spectrum",
        )
        gaps.append(float(abs(w).min()))
        signs.append(int(sum(w < 0)))
        v = w[w > 0]
        logs.append(math.fsum(map(math.log, v)))
        hz = (
            np.sqrt(v)
            * math.sqrt(1.602176634e-19 / (1e-20 * 63.546 * 1.66053906660e-27))
            / (math.tau * 1e12)
        )
        freq.append(math.fsum(map(math.log, hz)))
    return dict(logs=logs, thz=math.exp(freq[0] - freq[1]), gaps=gaps, negative=signs)


def case(k, rounds, tape, arrays, metadata, connect, certificate, repeat):
    ref = reference(k, arrays, metadata)
    force = []
    raw = []
    schedule = {a: [] for a in ARMS}
    digests = {a: [] for a in ARMS}
    grid = []
    mismatches = None
    check_logs = {a: [] for a in ARMS}
    tape_matrices = {}
    for i, x in enumerate(positions(k)):
        t = "xy"[i]
        base = k + "-" + t
        ops, route, groups = geometry(k, i, x)
        schedule[ARMS[0]].append([[(j, 0)] for j in range(len(route[0]))])
        schedule[ARMS[1]].append(groups)
        for a in ARMS:
            with np.load(inputs(tape, k, a), allow_pickle=False) as src:
                probe = src[t]
            need(probe.shape == (len(route[0]), x.size) and np.isfinite(probe).all(), "Bad probe")
            digests[a].append(compute.digest(probe))
            tape_matrices[a] = probe
            residual = arrays[base + "-" + a]
            need(
                residual.shape == (x.size,) and np.isfinite(residual).all() and min(residual) >= 0,
                "Coverage",
            )
            raw.append(float(max(residual)))
            if repeat:
                check_logs[a].append(
                    compute.analyze(k, x, bool(i), probe, ops, route, a.split("_")[1])[
                        "log_positive"
                    ]
                )
        seq, packed = [tape_matrices[a] for a in ARMS]
        force.append(float(np.max(abs(seq - packed))))
        rounded = np.rint(seq * 1e11) / 1e11
        grid.append(float(arrays[base + "-rounded"][0]))
        if repeat:
            replay = compute.analyze(k, x, bool(i), rounded, ops, route, "dense")
            need(abs(replay["log_positive"] - grid[-1]) < 1e-9, "Grid mismatch")
        if k == "Cu6":
            if mismatches is None:
                mismatches = 0
            mismatches += int(np.count_nonzero(compute.baseline(k)[0][i] != rounded))
    sizes = [2 + sum(len(z) for z in schedule[a]) for a in ARMS]
    counts = certificate["cases"][k]["calls_including_references"]
    need(
        sizes == [counts["signed_seeds"], counts["candidate"]],
        "Different geometric and timed counts",
    )
    plan = {
        a: sha256(json.dumps(s, separators=(",", ":")).encode()).hexdigest()
        for a, s in schedule.items()
    }
    dlog = []
    rel = []
    for pair in rounds:
        need(pair["force_errors"] == force, "Changed raw error")
        for z in pair["results"]:
            a = z["method"]
            need(
                z["schedule_sha256"] == plan[a]
                and z["digests"] == digests[a]
                and z["calls"] == sizes[ARMS.index(a)],
                "Trial differs",
            )
            need(
                abs(z["frequency_thz"] - compute.frequency(z["states"])) < 1e-12,
                "Incorrect product",
            )
            for j, obs in enumerate(z["states"]):
                need(
                    obs["eigen_residual"] < 1e-8
                    and obs["acoustic"] < 0.001
                    and obs["asymmetry"] < 0.001
                    and np.sqrt(3) * obs["discarded_norm"] < 1e-4,
                    "Solver diagnostics",
                )
                if repeat:
                    need(abs(obs["log_positive"] - check_logs[a][j]) < 1e-9, "Changed analysis")
                dlog.append(abs(ref["logs"][j] - obs["log_positive"]))
            rel.append(abs(z["frequency_thz"] / ref["thz"] - 1))
    need(len(rel) == 16 and len(dlog) == 32, "Missing trials")
    grid_thz = compute.prefactor(*grid, 63.546)
    seq_thz = next(z["frequency_thz"] for z in rounds[0]["results"] if z["method"] == ARMS[0])
    m = dict(
        reference=ref,
        physical_checks=states_ok(k, connect)
        and ref["negative"] == [0, 1]
        and min(ref["gaps"]) >= 1e-5,
        max_force=max(force),
        max_raw=max(raw),
        max_log=max(dlog),
        max_relative=max(rel),
        calls=sizes,
        wall=clocks(rounds, "wall"),
        cpu=clocks(rounds, "cpu"),
        grid=dict(
            thz=grid_thz,
            relative_to_direct=abs(grid_thz / ref["thz"] - 1),
            relative_to_sequential=abs(grid_thz / seq_thz - 1),
            old_mismatches=mismatches,
        ),
    )
    return dict(**m, decision=decision(m))


def replay(direct=None, repeat=False, root=HERE):
    for lock in HERE.glob("*.sha256"):
        h, name = lock.read_text().strip().split()
        path = HERE / name
        need(
            path.resolve().is_relative_to(HERE) and sha256(path.read_bytes()).hexdigest() == h,
            "Changed " + name,
        )
    tape = root / "data"
    trial = authenticate(tape)
    need(trial["seed"] == SEED, "Different experiment")
    for (k, r, order), row in zip(design(), trial["rounds"], strict=True):
        need(
            (k, r, order) == (row["cell"], row["round"], [z["method"] for z in row["results"]]),
            "Changed design",
        )
    conn = child("path/verify.py")
    cert = child("certificate/verify.py")
    index = read(root / "comparison/direct.json")
    with np.load(root / "comparison/reference.npz", allow_pickle=False) as z:
        arrays = dict(z)
    if direct:
        new, values = extract(tape, direct)
        need(index == new and set(arrays) == set(values), "Different direct tape")
        for label, ref in arrays.items():
            if label.endswith(("-rounded", "-eigenvalues")):
                np.testing.assert_allclose(values[label], ref, rtol=1e-11, atol=1e-10)
            else:
                np.testing.assert_allclose(values[label], ref, rtol=0, atol=1e-13)
    cases = {
        k: case(
            k,
            [v for v in trial["rounds"] if v["cell"] == k],
            tape,
            arrays,
            index,
            conn,
            cert,
            repeat or direct is not None,
        )
        for k in CELLS
    }
    secondary = matching.verify(root / "matched", tape, cases["Cu7"]["reference"], direct)
    return dict(
        passed=True,
        primary_met=all(c["decision"]["met"] for c in cases.values()),
        cases=cases,
        matching=secondary,
        connectivity=conn,
        certificate=cert,
        direct_calls=sum(r["calls"] for r in index.values()),
        diagonalized=direct is not None,
        repeated_analysis=bool(repeat or direct),
    )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--direct", type=Path, help="Directory of direct Cartesian matrices")
    p.add_argument(
        "--deep",
        action="store_true",
        help="Repeat both timed analysis paths without regenerating forces",
    )
    p.add_argument(
        "--root", type=Path, default=HERE, help="A fresh data/comparison/matched directory tree"
    )
    args = p.parse_args()
    print(json.dumps(replay(args.direct, args.deep, args.root), allow_nan=False, indent=2))
