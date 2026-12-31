"""One exploratory comparison using the exact frames and candidate family of the main study."""

import argparse
import hashlib
import json
import sys
import time
from pathlib import Path

import numpy as np

HERE = Path(__file__).resolve().parent
BASE = HERE.parent
if not (BASE / "coding.py").is_file():
    BASE = BASE / "coded"
sys.path.insert(0, str(BASE))
from coding import CASES, STEP, cost, frame, graph, greedy, need, validate
from simulate import Cell, digest, measure

ORDER_SEED = 59700


def orders():
    rng = np.random.default_rng(ORDER_SEED)
    return {case: rng.permutation(["direct", "coded", "flip"]).tolist() for case in CASES}


def flip_cost(route):
    return 3 * sum(1 + len({color for _, color in batch}) for _, batch in route)


def candidates(two, four):
    n = len(two)
    rng = np.random.default_rng(1201)
    priority = [
        np.arange(n),
        np.argsort(-two.sum(1), kind="stable"),
        np.argsort(-four.sum(1), kind="stable"),
    ]
    priority += [rng.permutation(n) for _ in range(4)]
    return [greedy(two, four, order, m) for m in (2, 4, 8) for order in priority]


def solve(cell, x):
    one, two, four = graph(x, cell.side, cell.rc)
    options = candidates(two, four)
    budgets = [flip_cost(route) for route in options]
    winner = budgets.index(min(budgets))
    route = options[winner]
    validate(route, one, two)
    n = len(x)
    h = np.zeros((n, 3, n, 3))
    for _, batch in route:
        sites, colors = np.asarray(batch).T
        groups = [sites[colors == c] for c in np.unique(colors)]
        for d in range(3):
            z = x.copy()
            z[sites, d] += STEP
            plus = cell.force(z)
            for group in groups:
                y = z.copy()
                y[group, d] = x[group, d] - STEP
                delta = (cell.force(y) - plus) / (2 * STEP)
                for i in group:
                    h[i, d, two[i]] = delta[two[i]]
    return h.reshape(x.size, x.size).T, route, budgets, winner


def timed(root, case, x):
    cell = Cell(root, case, x)
    try:
        cell.force(x)
        wall = time.perf_counter()
        cpu = time.process_time()
        h, route, budgets, winner = solve(cell, x)
        cpu = time.process_time() - cpu
        wall = time.perf_counter() - wall
        need(flip_cost(route) == cell.calls - 1, "Calls")
        need(np.isfinite(h).all(), "Nonfinite force response")
        return (
            h,
            route,
            {
                "method": "flip",
                "calls": cell.calls - 1,
                "wall": wall,
                "cpu": cpu,
                "sha256": digest(h),
                "budgets": budgets,
                "winner": winner,
                "route": route,
            },
        )
    finally:
        cell.close()


def witness(root, case, x, route):
    """Separate x-axis measurements for one large batch, outside timing."""
    key = max(range(len(route)), key=lambda k: len(route[k][1]))
    sites, colors = np.asarray(route[key][1]).T
    cell = Cell(root, case, x)
    try:

        def force(ids, sign):
            z = x.copy()
            z[ids, 0] += STEP * sign
            return cell.force(z)

        signs = np.vstack(
            [np.ones(len(sites))] + [np.where(colors == c, -1.0, 1.0) for c in np.unique(colors)]
        )
        together = np.array([force(sites, row) for row in signs])
        single = np.array([[force(i, s) for s in [1, -1]] for i in sites])
        return {"index": key, "signs": signs, "combined": together, "single": single}
    finally:
        cell.close()


def main(root, out):
    out.mkdir(exist_ok=False, parents=True)
    results = {}
    for case, order in orders().items():
        x, _, _ = frame(case)
        records = []
        matrices = {}
        routes = {}
        for method in order:
            if method == "flip":
                h, route, row = timed(root, case, x)
            else:
                h, route, row = measure(root, case, x, method)
            print(
                case, method, row["calls"], round(row["wall"], 3), round(row["cpu"], 3), flush=True
            )
            matrices[method] = h
            routes[method] = route
            records.append(row)
        for row in records:
            diff = matrices[row["method"]] - matrices["direct"]
            row["max_abs"] = float(np.abs(diff).max())
            row["rms"] = float(np.sqrt(np.mean(diff**2)))
        archive = out / (case + ".npz")
        np.savez_compressed(
            archive,
            residual=matrices["flip"] - matrices["direct"],
            **witness(root, case, x, routes["flip"]),
        )
        results[case] = {
            "order": order,
            "frame": digest(x),
            "records": records,
            "flip_on_walsh": flip_cost(routes["coded"]),
            "walsh_on_flip": cost(routes["flip"]),
            "archive_sha256": hashlib.sha256(archive.read_bytes()).hexdigest(),
        }
        (out / "results.json").write_text(
            json.dumps(results, separators=(",", ":"), allow_nan=False) + "\n"
        )
    (out / "results.sha256").write_text(
        hashlib.sha256((out / "results.json").read_bytes()).hexdigest() + "  results.json\n"
    )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("out", type=Path)
    a = p.parse_args()
    main(a.root, a.out)
