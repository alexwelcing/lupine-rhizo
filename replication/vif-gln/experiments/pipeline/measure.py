"""Time a continuous Cu6 calculation with no reused force evaluations."""

from pathlib import Path
import argparse
import json
import time
import os
import numpy as np
from compute import METHODS, states, baseline, collect, analyze, frequency, digest, orders, need
from simulate import Cell


def once(root, case, pair, method):
    scheme, solver = method.split("_")
    measurements = []
    forces = []
    schedule = []
    cells = [Cell(root, case, x) for x in pair]
    try:
        start = time.perf_counter()
        cpu = time.process_time()
        for k, x in enumerate(pair):
            rows, groups, ops, routing = collect(case, cells[k], x, bool(k), scheme == "packed")
            obs = analyze(case, x, bool(k), rows, ops, routing, solver)
            measurements.append(obs)
            forces.append(rows)
            schedule.append(groups)
        thz = frequency(measurements)
        cpu = time.process_time() - cpu
        wall = time.perf_counter() - start
        result = dict(
            method=method,
            calls=sum(c.calls for c in cells),
            frequency_thz=thz,
            wall=wall,
            cpu=cpu,
            states=measurements,
            digests=[digest(z) for z in forces],
        )
        return result, forces, schedule
    finally:
        for cell in cells:
            cell.close()


def main(root, out):
    out.mkdir(parents=True)
    need(
        all(
            os.environ[k] == "1"
            for k in ("OPENBLAS_NUM_THREADS", "OMP_NUM_THREADS", "MKL_NUM_THREADS")
        ),
        "Set thread limits",
    )
    need(len(os.sched_getaffinity(0)) == 1, "Pin one CPU")
    for method in (METHODS[0], METHODS[-1]):
        once(root, "Cu4", states("Cu4"), method)
    pair = states("Cu6")
    archive, _ = baseline("Cu6")
    schedules = {}
    trials = []
    for r, order in enumerate(orders()):
        rows = []
        tape = {}
        for method in order:
            obs, tape[method], schedule = once(root, "Cu6", pair, method)
            scheme = method.split("_")[0]
            if scheme not in schedules:
                np.savez_compressed(out / (scheme + ".npz"), x=tape[method][0], y=tape[method][1])
                schedules[scheme] = schedule
            need(schedule == schedules[scheme], "Schedule changed")
            rows.append(obs)
            print(
                r + 1, method, round(obs["wall"], 3), obs["calls"], obs["frequency_thz"], flush=True
            )
        for row in rows:
            response = tape[row["method"]]
            for key, ref in [("sequential", tape[METHODS[0]]), ("archived", archive)]:
                row["error_" + key] = [
                    float(np.max(abs(a - b))) for a, b in zip(response, ref, strict=True)
                ]
        trials.append(rows)
        (out / "trials.json").write_text(json.dumps(trials, indent=2, allow_nan=False) + "\n")
    (out / "schedule.json").write_text(json.dumps(schedules, separators=(",", ":")) + "\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tables", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    main(args.tables, args.output)
