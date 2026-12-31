"""Rebuild the schedules and independently solve selected raw force systems."""

import argparse
from copy import deepcopy
import json
from pathlib import Path
from statistics import median

import numpy as np
from coding import CASES, METHODS, STEP, frame, graph, need, schedule, validate, cost, walsh
from simulate import digest, potential


def maximum(v):
    need(np.isfinite(v).all(), "Nonfinite array")
    return float(np.max(np.abs(v)))


def reject(fn, message):
    try:
        fn()
    except ValueError as error:
        need(message in str(error), "Unexpected rejection reason")
        return
    raise ValueError("Failed to detect " + message)


def geometry(x, side, rc):
    # Minimum-image all-pairs distances and sparse path counts, independent
    # of the production KD-tree and packed-bit planner.
    from scipy.sparse import csr_matrix

    sep = x[:, None] - x[None, :]
    sep -= side * np.round(sep / side)
    one = (sep * sep).sum(2) <= (rc + 2 * STEP + 1e-8) ** 2
    a = csr_matrix(one.astype(np.int32))
    two = (a @ a).toarray() > 0
    masks = graph(x, side, rc)
    need(np.array_equal(masks[0], one) and np.array_equal(masks[1], two), "Invalid neighborhoods")
    rng = np.random.default_rng(881)
    order = rng.permutation(len(x))
    test = graph(x[order] + rng.integers(-2, 3, size=x.shape) * side, side, rc)
    for p, q in zip(masks, test, strict=True):
        need(np.array_equal(p[np.ix_(order, order)], q), "Permutation or wrapping")
    return one, two


def corruption(route, one, two):
    batch = route[0][1]
    i, j = batch[0][0], batch[1][0]
    need(not two[i, j] and (two[i] & two[j]).any(), "Need separated inputs sharing outputs")
    bad = deepcopy(route)
    bad[0][1][1][1] = batch[0][1]
    reject(lambda: validate(bad, one, two), "Aliased")
    reject(lambda: validate(route + route[-1:], one, two), "duplicate")
    bad = deepcopy(route)
    bad[0][1][0][1] = 0
    reject(lambda: validate(bad, one, two), "constant")
    bad = deepcopy(route)
    bad[0][1][1][0] = int(np.flatnonzero(one[i] & (np.arange(len(one)) != i))[0])
    reject(lambda: validate(bad, one, two), "Shared energy")
    reject(lambda: potential(None, "Long-range"), "outside tested")

    # E = (u_i - u_j)^2 / 2 with u along x. The remote Hessian entry
    # is invisible to the assigned mask, even though a mixed test passes.
    def force(u, v):
        f = np.zeros(len(one))
        f[i] = v - u
        f[j] = u - v
        return f

    mixed = force(STEP, STEP) - force(STEP, 0) - force(0, STEP) + force(0, 0)
    column = (force(-STEP, 0) - force(STEP, 0)) / (2 * STEP)
    loss = maximum(column[~two[i]])
    need(maximum(mixed) == 0 and loss == 1, "Long-range control ineffective")
    return dict(
        aliased=True,
        duplicate=True,
        constant=True,
        shared_energy=True,
        unknown_model=True,
        long_range=dict(pair=[i, j], mixed_force=maximum(mixed), lost_curvature=loss),
    )


def independent(path, route, two):
    with np.load(path, allow_pickle=False) as z:
        k = int(z["index"])
        before = z["initial"]
        single = z["singles"]
        packed = z["combined"]
    n = len(two)
    rows, batch = route[k]
    sites, codes = np.asarray(batch).T
    need(len(batch) == max(len(b) for _, b in route), "Expected largest group")
    need(
        single.shape == (len(sites), 2, n, 3)
        and packed.shape == (rows, n, 3)
        and before.shape == (n, 3),
        "Witness shape",
    )
    # Sylvester recurrence, independent of the bit character formula.
    w = np.ones((1, 1))
    while len(w) < rows:
        w = np.block([[w, w], [w, -w]])
    need(
        np.array_equal(w, walsh(rows)) and np.array_equal(w.T @ w, rows * np.eye(rows)),
        "Invalid signs",
    )
    signs = w[:, codes]
    rebuilt = np.array(
        [
            before + (single[np.arange(len(sites)), (s < 0).astype(int)] - before).sum(0)
            for s in signs
        ]
    )
    additive = maximum(rebuilt - packed)
    direct = (single[:, 1] - single[:, 0]) / (2 * STEP)
    independent = np.zeros_like(direct)
    max_shared = 0
    for j in range(n):
        active = np.flatnonzero(two[sites, j])
        if not len(active):
            continue
        max_shared = max(max_shared, len(active))
        # Fit only active sources at each output atom, including a nuisance
        # constant for all even finite changes. No sign transform or zeroing
        # of tiny responses in the reference.
        a = np.column_stack([np.ones(rows), signs[:, active]])
        result, _, rank, _ = np.linalg.lstsq(a, packed[:, j], rcond=None)
        need(rank == a.shape[1], "Nonidentifiable witness")
        independent[active, j] = -result[1:] / STEP
    err = maximum(independent - direct)
    need(additive < 1e-9 and err <= 1e-7, "Independent witness failed")
    return dict(
        moved=len(batch),
        rows=rows,
        max_sources_at_one_site=max_shared,
        force_additivity_max=additive,
        least_squares_max=err,
    )


def timing(rounds, key):
    by_method = {
        m: [next(row[key] for row in trial if row["method"] == m) for trial in rounds]
        for m in METHODS
    }
    med = {m: median(series) for m, series in by_method.items()}
    result = {"median_seconds": med}
    for m in ("direct", "graph"):
        pairs = [a / b for a, b in zip(by_method[m], by_method["coded"], strict=True)]
        result[m] = dict(ratio=med[m] / med["coded"], pairs=pairs, wins=sum(v > 1 for v in pairs))
    return result


def gate(report):
    primary = report["Cu5"]
    calls = primary["calls"]
    accurate = all(
        max(row["max_abs"], row["witness"]["least_squares_max"]) <= 1e-7 for row in report.values()
    )
    savings = all(5 * calls["coded"] <= 4 * calls[m] for m in ("direct", "graph"))
    faster = all(
        primary["wall"][m]["wins"] >= 4 and primary["wall"][m]["ratio"] >= 1.2
        for m in ("direct", "graph")
    )
    return dict(
        accuracy=accurate, saving=savings, timing=faster, advance=accurate and savings and faster
    )


def audit(root):
    original = json.loads((root / "observations.json").read_text())
    replay = json.loads((root / "replay.json").read_text())
    need(set(original["cases"]) == set(replay) == set(CASES), "Incomplete cases")
    results = {}
    rng = np.random.default_rng(27630)
    for case in CASES:
        rec = original["cases"][case]
        x, side, rc = frame(case)
        n = len(x)
        need(
            [rec[k] for k in ("frame", "atoms", "side", "cutoff")] == [digest(x), n, side, rc],
            "Frame mismatch",
        )
        one, two = geometry(x, side, rc)
        routes = rec["routes"]
        need(set(routes) == set(METHODS), "Missing route")
        for m in METHODS:
            route = routes[m]
            validate(route, one, two)
            expected = schedule(x, side, rc, m)[0]
            need(route == json.loads(json.dumps(expected)), "Route changed")
        if case == "Cu5":
            controls = corruption(routes["coded"], one, two)
            probe = replay[case]
            alt = probe["flip"]
            need(0 <= probe["transformed_max_abs"] <= 1e-7, "Transformed frame")
            need(
                0 <= alt["max_abs"] <= 1e-7
                and alt["calls"] == 3 * sum(1 + len({c for _, c in b}) for _, b in routes["coded"]),
                "Flip control",
            )
        counts = {m: cost(routes[m]) for m in METHODS}
        metrics = {}
        with (
            np.load(root / (case + "-delta.npz"), allow_pickle=False) as diffs,
            np.load(root / (case + "-errors.npz"), allow_pickle=False) as cols,
        ):
            for m in METHODS:
                d = diffs[m] if m != "direct" else np.zeros((3 * n, 3 * n))
                need(
                    d.shape == (3 * n, 3 * n) and np.array_equal(np.abs(d).max(0), cols[m]),
                    "Raw column mismatch",
                )
                metrics[m] = (
                    maximum(d),
                    float(np.sqrt(np.mean(d * d))),
                    list(np.unravel_index(np.abs(d).argmax(), d.shape)),
                )
        trials = rec["trials"]
        need(len(trials) == (5 if case == "Cu5" else 1), "Incomplete trials")
        for trial in trials:
            need([t["method"] for t in trial] == rng.permutation(METHODS).tolist(), "Wrong order")
            for t in trial:
                m = t["method"]
                peak, rms, worst = metrics[m]
                need(
                    t["sha256"] == replay[case]["matrices"][m] and len(t["sha256"]) == 64,
                    "Rerun digest mismatch",
                )
                need(t["calls"] == counts[m] and t["entries"] == x.size**2, "Missing work")
                need(
                    t["max_abs"] == peak and t["worst"] == worst and abs(t["rms"] - rms) <= 1e-21,
                    "Residual mismatch",
                )
                need(all(np.isfinite(t[k]) and t[k] > 0 for k in ("wall", "cpu")), "Invalid timing")
        witness = independent(root / (case + ".npz"), routes["coded"], two)
        results[case] = dict(
            atoms=n,
            entries=x.size**2,
            calls=counts,
            max_abs=max(v[0] for v in metrics.values()),
            wall=timing(trials, "wall"),
            cpu=timing(trials, "cpu"),
            witness=witness,
        )
    return dict(
        passed=True,
        cases=results,
        decision=gate(results),
        controls=controls,
        permuted_max=probe["transformed_max_abs"],
        single_flip=alt,
    )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("directory", type=Path, nargs="?", default=Path(__file__).with_name("data"))
    print(json.dumps(audit(p.parse_args().directory), indent=2, allow_nan=False))
