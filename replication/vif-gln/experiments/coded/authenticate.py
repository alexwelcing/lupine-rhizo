"""Fresh untimed full replay. Retain the signed residual of every Cartesian entry."""

import argparse
import json
from pathlib import Path
import numpy as np
from coding import CASES, frame, need, STEP, graph
from simulate import measure, Cell


def secondary(root, case, x, route, support, ref):
    # Nonorthogonal control: one all-positive measurement, then flip one color
    # at a time. It recovers the same target with k+1 calls for k active colors.
    cell = Cell(root, case, x)
    result = np.zeros_like(ref)
    try:
        for rows, batch in route:
            ids, codes = np.asarray(batch).T
            for axis in range(3):
                z = x.copy()
                z[ids, axis] += STEP
                plus = cell.force(z)
                for c in np.unique(codes):
                    y = z.copy()
                    flip = ids[codes == c]
                    y[flip, axis] = x[flip, axis] - STEP
                    response = (cell.force(y) - plus) / (2 * STEP)
                    for i in flip:
                        mask = support[i]
                        result[:, 3 * i + axis].reshape(-1, 3)[mask] = response[mask]
        return dict(calls=cell.calls, max_abs=float(np.abs(result - ref).max()))
    finally:
        cell.close()


def audit(tables, results, target):
    need(
        not (target / "replay.json").exists() and not list(target.glob("*-delta.npz")),
        "Use a fresh replay location",
    )
    target.mkdir(exist_ok=True, parents=True)
    replay = {}
    for case in CASES:
        x, side, rc = frame(case)
        ref, _, r = measure(tables, case, x, "direct")
        records = {"direct": r["sha256"]}
        residuals = {}
        for m in ("graph", "coded"):
            other, route, s = measure(tables, case, x, m)
            residuals[m] = other - ref
            records[m] = s["sha256"]
        np.savez_compressed(target / (case + "-delta.npz"), **residuals)
        item = dict(matrices=records)
        if case == "Cu5":
            rng = np.random.default_rng(488)
            order = rng.permutation(len(x))
            z = x[order] + rng.integers(-2, 3, size=x.shape) * side
            perm, _, _ = measure(tables, case, z, "coded")
            keys = (3 * order[:, None] + np.arange(3)).ravel()
            item["transformed_max_abs"] = float(np.max(np.abs(perm - ref[np.ix_(keys, keys)])))
            item["flip"] = secondary(tables, case, x, route, graph(x, side, rc)[1], ref)
        replay[case] = item
        print(case, item, flush=True)
        (target / "replay.json").write_text(json.dumps(replay, indent=2, allow_nan=False) + "\n")
    obs = json.loads((results / "observations.json").read_text())
    for c, info in replay.items():
        for trial in obs["cases"][c]["trials"]:
            for row in trial:
                need(
                    info["matrices"][row["method"]] == row["sha256"],
                    "Matrix bytes differ, compare errors instead",
                )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for name in ("tables", "results", "destination"):
        p.add_argument(name, type=Path)
    a = p.parse_args()
    audit(a.tables, a.results, a.destination)
