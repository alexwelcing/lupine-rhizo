"""Query threshold counts on mass paths, with and without a symmetry label."""

import itertools
import os
import platform
import time

import numpy as np
from pencil import HEAVY_N, LIGHT_N, SIGNS, full, mass, require, save, split

GRID = np.linspace(0.0, 1.0, 1001)
Q = 672
ARMS = ("full", "parity", "eliminate")


def placements(kind):
    result = []
    for j in (6, 7):
        x = np.hstack([mass([j]), mass([15 - j if kind == "flip" else j])])
        if kind == "tag":
            x[30:33] = HEAVY_N
        elif kind == "force":
            x = x.astype(float)
            x[30:33] = x[69:72] = (HEAVY_N + LIGHT_N) / 2
        elif kind not in ("flip", "paired"):
            raise ValueError(kind)
        result.append(x)
    return result


def parity_ok(start, stop):
    return all(np.array_equal(m[:39], m[39:]) for m in (start, stop))


def queries(k, m0, m1, grid=GRID, arm="full"):
    require(arm in ARMS, "route")
    allowed = parity_ok(m0, m1)
    if arm == "parity":
        require(allowed, "unequal masses on exchanged sites")
    if arm != "full" and allowed:
        a = k[:39, :39]
        b = k[:39, 39:] * SIGNS
        systems = (a + b, a - b)
        m0, m1 = m0[:39], m1[:39]
    else:
        systems = (k,)
    result = np.zeros(len(grid), dtype=np.int64)
    gap = np.inf
    removed = []
    for system in systems:
        base = system - Q**2 * np.diag(m0 / 1e6)
        change = -(Q**2) * (m1 - m0) / 1e6
        if arm == "eliminate":
            fixed = np.flatnonzero(change == 0)
            active = np.flatnonzero(change != 0)
            passive = base[np.ix_(fixed, fixed)]
            bridge = base[np.ix_(fixed, active)]
            vals = np.linalg.eigvalsh(passive)
            require(abs(vals).min() > 1e-10 * abs(vals).max(), "unsafe passive block")
            removed.append(
                {
                    "size": len(fixed),
                    "negative": int((vals < 0).sum()),
                    "min_abs": float(abs(vals).min()),
                }
            )
            result += (vals < 0).sum()
            base = base[np.ix_(active, active)] - bridge.T @ np.linalg.solve(passive, bridge)
            base = (base + base.T) / 2
            change = change[active]
        seq = np.broadcast_to(base, (len(grid), *base.shape)).copy()
        j = np.arange(len(base))
        seq[:, j, j] += grid[:, None] * change
        values = np.linalg.eigvalsh(seq)
        gap = min(gap, float(abs(values).min()))
        result += (values < 0).sum(axis=1)
    require(gap > 1e-6, "grid near a singular shift")
    return result, gap, removed


def runs(sequence):
    starts = np.r_[0, np.flatnonzero(np.diff(sequence)) + 1]
    ends = np.r_[starts[1:] - 1, len(sequence) - 1]
    return [[int(a), int(b), int(sequence[a])] for a, b in zip(starts, ends, strict=True)]


def compare(k, kind):
    m0, m1 = placements(kind)
    direct, gap, _ = queries(k, m0, m1)
    reduced, gapr, removed = queries(k, m0, m1, arm="eliminate")
    require(np.array_equal(direct, reduced), "elimination failure")
    if parity_ok(m0, m1):
        require(np.array_equal(direct, queries(k, m0, m1, arm="parity")[0]), "parity mismatch")
    return direct, {
        "parity_allowed": parity_ok(m0, m1),
        "runs": runs(direct),
        "min_full_abs": gap,
        "min_reduced_abs": gapr,
        "removed": removed,
    }


def controls():
    k = full(split("primary")[0])
    tests = {kind: compare(k, kind) for kind in ("paired", "tag", "force")}
    errors = tests["tag"][0] != tests["force"][0]
    return {
        "routes": {key: v[1] for key, v in tests.items()},
        "wrong": int(errors.sum()),
        "differences": runs(errors.astype(int)),
    }


def clock(path):
    env = (
        "OPENBLAS_NUM_THREADS",
        "MKL_NUM_THREADS",
        "BLIS_NUM_THREADS",
        "NUMEXPR_NUM_THREADS",
        "OMP_NUM_THREADS",
    )
    require(all(os.environ.get(v) == "1" for v in env), "use one thread")
    k = full(split("primary")[0])
    m0, m1 = placements("paired")
    ref = [queries(k, m0, m1, arm=arm)[0] for arm in ARMS]
    require(all(np.array_equal(v, ref[0]) for v in ref), "warmup mismatch")
    trials = []
    for order in itertools.permutations(ARMS):
        row = []
        for arm in order:
            cpu = time.process_time()
            tic = time.perf_counter()
            answers = queries(k, m0, m1, arm=arm)
            wall = time.perf_counter() - tic
            used = time.process_time() - cpu
            require(np.array_equal(answers[0], ref[0]), "clocked count disagreement")
            row.append({"arm": arm, "wall": wall, "cpu": used, "counts": runs(answers[0])})
        trials.append(row)
        print([round(i["wall"], 5) for i in row], flush=True)
    save(
        path,
        {
            "python": platform.python_version(),
            "arch": platform.machine(),
            "numpy": np.__version__,
            "threads": {v: os.environ[v] for v in env},
            "affinity_count": len(os.sched_getaffinity(0))
            if hasattr(os, "sched_getaffinity")
            else None,
            "trials": trials,
        },
    )


def summarize(times, reference):
    values = {key: [] for key in ARMS}
    for order, trial in zip(itertools.permutations(ARMS), times["trials"], strict=True):
        for method, row in zip(order, trial, strict=True):
            require(method == row["arm"] and row["counts"] == reference, "recorded order or counts")
            require(0 < row["wall"] < np.inf and 0 < row["cpu"] < np.inf, "nonpositive clock")
            values[method].append(row["wall"])
    medians = {key: float(np.median(v)) for key, v in values.items()}
    return {
        "seconds": medians,
        "full_over_reduced": medians["full"] / medians["eliminate"],
        "parity_over_reduced": medians["parity"] / medians["eliminate"],
        "reduced_wins_both": sum(c < min(a, b) for a, b, c in zip(*values.values(), strict=True)),
    }


if __name__ == "__main__":
    import argparse
    from pathlib import Path

    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("output", type=Path)
    path = p.parse_args().output
    require(not path.exists(), "use a new path")
    clock(path)
