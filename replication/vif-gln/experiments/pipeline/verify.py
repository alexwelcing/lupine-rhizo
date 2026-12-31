"""Offline check of every signed seed, schedule, measurement and storage decision."""

from pathlib import Path
import argparse
import json
from statistics import median

import numpy as np
from compute import (
    HERE,
    METHODS,
    CASES,
    states,
    baseline,
    orders,
    graph,
    actions,
    plan,
    packing,
    analyze,
    digest,
    frequency,
    need,
)
from storage import diagnostic, select, envelope


def peak(z):
    need(np.isfinite(z).all(), "Nonfinite observations")
    return float(np.abs(z).max())


def schedule_check(x, saddle, groups):
    n, a, _, rc = CASES["Cu6"]
    ops = actions(x, n * a, a, saddle)
    seeds = plan(ops)[0]
    _, two, four = graph(x, n * a, rc)
    expected = packing(seeds, ops, two, four)
    need(groups == json.loads(json.dumps(expected)), "Changed schedule")
    p, s = ops
    seen = []
    for batch in groups:
        mask = np.zeros(len(x), bool)
        for k, g in batch:
            j, _ = seeds[k]
            site = p[g, j] // 3
            need(not np.any(two[site] & mask), "Overlap")
            mask |= two[site]
            seen.append(k)
    need(sorted(seen) == list(range(len(seeds))), "Missing seed")
    if not saddle:
        # Recreate the incorrect assumption in the aborted run.
        i, j = (p[0, seeds[k][0]] // 3 for k in (0, 163))
        need((i, j) == (857, 548) and (two[i] & two[j]).any(), "Failure control")
        identity = groups[0][0][1]
        need(
            identity != 0
            and np.array_equal(p[identity], np.arange(x.size))
            and np.all(s[identity] == 1),
            "Identity changed",
        )
    return ops, plan(ops)


def timing(trials, key):
    times = {
        m: [next(row[key] for row in trial if row["method"] == m) for trial in trials]
        for m in METHODS
    }
    need(all(np.isfinite(v).all() and min(v) > 0 for v in times.values()), "Nonpositive timing")
    med = {m: median(series) for m, series in times.items()}
    out = dict(median_seconds=med)
    for m in METHODS[:-1]:
        pairs = [x / y for x, y in zip(times[m], times["packed_orbit"], strict=True)]
        out[m] = dict(
            ratio=med[m] / med["packed_orbit"], wins=sum(x > 1 for x in pairs), pairs=pairs
        )
    return out


def replay(folder, deep):
    pair = states("Cu6")
    archive, ref = baseline("Cu6")
    schedules = json.loads((folder / "schedule.json").read_text())
    ops = [schedule_check(x, bool(i), schedules["packed"][i]) for i, x in enumerate(pair)]
    record = json.loads((folder / "trials.json").read_text())
    need(len(record) == 5, "Incomplete run")
    for trial, order in zip(record, orders(), strict=True):
        need(order == [row["method"] for row in trial], "Wrong order")
    counts = {}
    forces = {}
    for method in ("sequential", "packed"):
        with np.load(folder / (method + ".npz"), allow_pickle=False) as z:
            forces[method] = [z[k] for k in "xy"]
        need(len(schedules[method]) == 2, "Wrong number of states")
        counts[method] = sum(len(g) + 1 for g in schedules[method])
        for i, rows in enumerate(forces[method]):
            need(rows.shape == archive[i].shape, "Records missing")
            if method == "sequential":
                need(
                    schedules[method][i] == [[[j, 0]] for j in range(len(rows))], "Sequential order"
                )
    diag = json.loads((folder / "storage.json").read_text())
    if deep:
        repeat = diagnostic(folder)
        for method in forces:
            for label in ("source", "original_grid", "binary"):
                for key in ("logs", "gaps", "frequency_thz"):
                    np.testing.assert_allclose(
                        repeat["cases"][method][label][key],
                        diag["cases"][method][label][key],
                        rtol=1e-11,
                        atol=1e-10,
                    )
    d = pair[0].size
    need(
        select(d) == (diag["bits"], diag["bound"])
        and diag["previous_bound"] >= 5e-8
        and abs(envelope(d, diag["step"]) - diag["bound"]) < 1e-20,
        "Resolution selection",
    )
    delta = []
    logs = []
    frequencies = []
    vs_raw = []
    storage_errors = []
    for method in METHODS:
        scheme, solver = method.split("_")
        tape = forces[scheme]
        hashes = list(map(digest, tape))
        st = diag["cases"][scheme]
        need(
            hashes == st["digests"] and min(st["source"]["gaps"]) >= 0.25,
            "Invalid storage reference",
        )
        rounding = abs(st["binary"]["frequency_thz"] / st["source"]["frequency_thz"] - 1)
        storage_errors.append(rounding)
        need(abs(rounding - st["binary"]["relative_to_source"]) < 1e-14, "Quantization effect")
        if scheme == "sequential" and folder.resolve() == (HERE / "data").resolve():
            need(
                all(
                    np.array_equal(np.rint(a * 1e11), np.rint(b * 1e11))
                    for a, b in zip(tape, archive, strict=True)
                ),
                "Different archived integers",
            )
            need(
                abs(st["original_grid"]["frequency_thz"] / ref["frequency_thz"] - 1) < 1e-9,
                "Archived factor",
            )
        exact = [analyze("Cu6", x, bool(i), tape[i], *ops[i], solver) for i, x in enumerate(pair)]
        for trial in record:
            row = next(r for r in trial if r["method"] == method)
            need(
                row["calls"] == counts[scheme] and row["digests"] == hashes, "Force count or digest"
            )
            for k, b in [("sequential", forces["sequential"]), ("archived", archive)]:
                err = [peak(u - v) for u, v in zip(tape, b, strict=True)]
                need(err == row["error_" + k], "Inconsistent force error")
                delta.extend(err)
            for i, saved in enumerate(row["states"]):
                need(
                    0 <= saved["eigen_residual"] < 1e-8
                    and 0 <= np.sqrt(3) * saved["discarded_norm"] < 1e-4,
                    "Solve checks",
                )
                need(abs(saved["log_positive"] - exact[i]["log_positive"]) < 1e-8, "Log replay")
                logs.append(
                    abs(saved["log_positive"] - ref["diagnostics"]["xy"[i]]["log_positive"])
                )
            f = row["frequency_thz"]
            need(
                abs(f / frequency(row["states"]) - 1) < 1e-11
                and abs(f / frequency(exact) - 1) < 1e-8,
                "Frequency replay",
            )
            frequencies.append(abs(f / ref["frequency_thz"] - 1))
            vs_raw.append(abs(f / diag["cases"]["sequential"]["source"]["frequency_thz"] - 1))
    wall = timing(record, "wall")
    primary = wall["sequential_dense"]
    ok = max(delta) <= 1e-8 and max(logs) <= 1e-6 and max(frequencies) <= 1e-7
    faster = (
        primary["ratio"] >= 1.2
        and primary["wins"] >= 4
        and 5 * counts["packed"] <= 4 * counts["sequential"]
    )
    return dict(
        passed=True,
        decision=dict(primary_met=ok and faster, accuracy_met=ok, cost_met=faster),
        wall=wall,
        cpu=timing(record, "cpu"),
        calls=counts,
        archived_max_relative=max(frequencies),
        archive_log_max=max(logs),
        force_max=max(delta),
        fresh_full_max_relative=max(vs_raw),
        binary_storage_max_relative=max(storage_errors),
        binary_estimate=diag["bound"],
        storage_recomputed=deep,
        initial_run="aborted",
    )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--deep", action="store_true")
    p.add_argument("directory", type=Path, nargs="?", default=HERE / "data")
    args = p.parse_args()
    print(json.dumps(replay(args.directory, args.deep), indent=2, allow_nan=False))
