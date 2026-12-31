"""Run from the study or via the main verifier. No electronic-structure install needed."""

import os

for name in ("OMP_NUM_THREADS", "OPENBLAS_NUM_THREADS", "MKL_NUM_THREADS"):
    os.environ[name] = "1"
from itertools import product
import json
import subprocess
import sys
import numpy as np
from panel import HERE, Torus, audit, check, table, triage
from direct import direct
from figure import draw
from budget import classify, contrast, definitions, observables, range_interval


def invariants(path):
    frame = path["input_images"][3]
    x = np.array(frame["positions_angstrom"])
    cell = np.array(frame["cell_angstrom"])
    t = Torus(cell, frame["symbols"])
    f = t.coefficients(x)
    shift = np.array([0.3, -0.1, 0.2])
    y = x.copy()
    y[1:] += shift
    c = t.coefficients(y)
    p, m = t.compare(f, c)
    check(p > 0.1 and m < 1e-12, "Phase loss test")
    y[0] += shift
    y[9] -= 2 * cell[1] + cell[0]
    y[[35, 79]] = y[[79, 35]]
    check(t.compare(f, t.coefficients(y))[0] < 1e-12, "Translation, lattice or permutation")
    check(np.max(abs(c - f * np.exp(-1j * (t.G @ shift)))) < 1e-10, "Phase convention")
    return dict(host_only_phase=p, host_only_magnitude=m)


def controls(data, rows):
    res = invariants(data["path0"])
    queues = [r["initial_path"] for r in data["rows"]]
    real = np.array([direct(q) for q in queues])
    low = np.array([r["peak_li"] for r in rows])
    high = np.array([triage(q, 8.0)["peak_li"] for q in queues])
    for values, limit in ((low, 1.6e-5), (high, 2.4e-8)):
        check(
            np.max(abs(values - real)) < limit
            and np.array_equal(np.argsort(values), np.argsort(real)),
            "Real-space density or order",
        )
    res.update(
        max_density_error_6=float(max(abs(low - real))),
        max_density_error_8=float(max(abs(high - real))),
        max_relative_error_6=float(max(abs(low / real - 1))),
    )
    return res


def verify_budget():
    box = {1: (0, 1), 2: (1, 2), 3: (2, 3), 4: (4, 4)}
    receipt = classify(box, 2)
    # Exhaust corners, with equalities in both tie orders.
    for i in box:
        ranks = []
        for e in product(*box.values()):
            ranks += [1 + sum(v < e[i - 1] for v in e), sum(v <= e[i - 1] for v in e)]
        check((min(ranks), max(ranks)) == (receipt[i]["best"], receipt[i]["worst"]), "Ranks")
    check(classify({"a": None, "b": (1, 2)}, 1)["a"]["state"] == "unresolved", "Missing bound")


def run(script):
    return json.loads(
        subprocess.check_output([sys.executable, "-B", str(HERE / script)], text=True)
    )


def main():
    data = json.loads((HERE / "inputs.json").read_text())
    check(data["rows"][0]["initial_path"] == data["path0"]["input_images"], "Path zero")
    rows, panel = audit(data)
    check(table(rows) == (HERE / "paths.csv").read_text(), "Path table")
    check(
        panel["active"] == {"n": 23, "outside": 21}
        and panel["unanimous"] == {"n": 9, "outside": 8}
        and panel["recovered"] == {"n": 20, "outside": 18}
        and panel["full"]["reversed"] == 60
        and panel["recovered_pairs"] == 47,
        "Campaign comparison",
    )
    verify_budget()
    check(range_interval([(1, 2), (4, 5), None]) == (2, np.inf), "Unobserved frame")
    check(range_interval([(-2, -1), (-1, 3)]) == (0, 5), "Overlapping intervals")
    budget = contrast(rows)
    check(
        budget["exchanged"] == {16: [5, 11], 26: [13, 3]}
        and budget["wrong_if_40_mev_assumed"] == [16, 26],
        "Five-path exchange",
    )
    check(panel["full"]["scores"]["peak_li"]["top"] == [0, 14, 12, 6, 24], "Input queue")
    sensitivity = definitions(data)
    check(
        sensitivity["first_five"]["span"] == budget["vasp"]
        and sensitivity["first_five"]["lower_endpoint"] == [29, 27, 26, 17, 5]
        and set(sensitivity["interior_mev"]) == {5, 14, 29},
        "Endpoint contrast",
    )
    res = dict(
        panel=panel, shortlist=budget, definitions=sensitivity, controls=controls(data, rows)
    )
    res["molecular"] = run("molecular/replay.py")
    res["fixed"] = run("periodic/verify.py")
    res["extensions"] = run("periodic/extensions.py")
    ext = res["extensions"]
    for profile in ext["profiles"].values():
        for side in profile.values():
            side["observables"] = observables(side["relative_ev"])
    g = ext["gaps_ev"]
    check(
        g["input"]["024"] < -0.054
        and g["input"]["01234"] > 0.109
        and g["relaxed"]["01234"] < -0.101,
        "Observed order changes",
    )
    check(
        res["fixed"]["failed"] == 6
        and res["fixed"]["converged"] == 12
        and abs(ext["transfers"]["near_rest_interaction_ev"] + 1.958762) < 1e-5,
        "Force control",
    )
    a = np.array(ext["independent_grids_ev"]["input"])
    check(
        np.all(a[:, 0] < 0)
        and np.all(a[:, 1:] > 0)
        and np.all(np.array(ext["independent_grids_ev"]["relaxed"]) < 0),
        "Independent grids",
    )
    check(
        ext["profiles"]["26"]["input"]["hermite_ev"] < ext["profiles"]["16"]["input"]["hermite_ev"],
        "Interpolation check",
    )
    check(draw(ext["profiles"]) == (HERE / "paths.svg").read_text(), "Figure mismatch")
    grid_checks = {}
    for indices in ((0, 2, 4), (0, 1, 2, 3, 4)):
        ranges = {}
        for i in ("16", "26"):
            energies = ext["profiles"][i]["input"]["relative_ev"]
            ranges[i] = range_interval(
                [(e, e) if j in indices else None for j, e in enumerate(energies)]
            )
        grid_checks["".join(map(str, indices))] = classify(ranges, 1)
    check(
        grid_checks["024"]["26"]["state"] == "unresolved"
        and grid_checks["01234"]["26"]["state"] == "out",
        "Grid boundary",
    )
    res["grid_checks"] = grid_checks
    res["passed"] = True
    print(json.dumps(res, indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
