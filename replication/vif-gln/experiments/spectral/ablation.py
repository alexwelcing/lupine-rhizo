"""Exploratory Cu8 comparison of four assembly and eigensolver combinations."""

import argparse
import json
from pathlib import Path
from statistics import median
import time

import benchmark as bench
import fast
import numpy as np
from spectrum import check, decompose, pivot, prefactor

VARIANTS = ("legacy_direct", "legacy_iter", "orbit_direct", "orbit_iter")
SEED = 8052


def order():
    generator = np.random.default_rng(SEED)
    return [generator.permutation(VARIANTS).tolist() for _ in range(3)]


def evaluate(data, variant):
    H, x, side, a, saddle = data[:5]
    axis = np.zeros(len(H))
    axis[:2] = 1 / np.sqrt(2.0)
    project = fast.projected_blocks if variant.startswith("orbit") else decompose
    blocks, bases, norm = project(H, x, side, a, saddle)
    guard = float(np.sqrt(3) * norm) if variant.startswith("orbit") else norm
    total, residual = 0.0, None
    for i, (block, Q) in enumerate(zip(blocks, bases, strict=True)):
        u = None
        if saddle and i == 1:
            u = Q.T @ axis
            check(abs(u @ u - 1) < 1e-10, "Hop parity")
        if variant.endswith("direct"):
            value = pivot(block, u)
        else:
            value, err = fast.pivot(block, u)
            residual = max(residual or 0.0, err)
        total += value
    return total, residual, guard


def validate(row, reference):
    for k, v in zip("xy", row["logs"], strict=True):
        check(abs(v - reference["diagnostics"][k]["log_positive"]) < 1e-6, "Ablation log sum")
    for r in reference["spectrum"]:
        check(abs(row["frequency_thz"] / r["frequency_thz"] - 1) < 1e-7, "Ablation prefactor")
    for t in ("wall_s", "cpu_s"):
        check(0 < row[t] < np.inf, "Ablation timing")
    check(0 <= row["guard"] < 1e-4, "Ablation commutation")
    if row["variant"].endswith("iter"):
        check(0 <= row["residual"] < 1e-8, "Ablation residual")
    else:
        check(row["residual"] is None, "Ablation direct")


def measure(pair, variant, reference):
    cpu = time.process_time_ns()
    start = time.perf_counter_ns()
    values, residuals, guards = zip(*(evaluate(data, variant) for data in pair), strict=True)
    result = prefactor(*values, pair[0][5])
    wall = time.perf_counter_ns() - start
    cpu = time.process_time_ns() - cpu
    row = dict(
        variant=variant,
        logs=values,
        frequency_thz=result,
        residual=residuals[1],
        guard=max(guards),
        wall_s=wall * 1e-9,
        cpu_s=cpu * 1e-9,
    )
    validate(row, reference)
    return row


def run(file):
    with file.open("x") as fh:
        small, ref = bench.inputs("Cu4"), bench.reference("Cu4")
        for variant in VARIANTS:
            measure(small, variant, ref)
        pair, ref = bench.inputs("Cu8"), bench.reference("Cu8")
        for i, variants in enumerate(order()):
            for v in variants:
                row = dict(round=i, **measure(pair, v, ref))
                print(json.dumps(row, allow_nan=False), file=fh, flush=True)
                print(i, v, row["wall_s"], flush=True)


def timing(rows, t):
    m = {v: median(row[t] for row in rows if row["variant"] == v) for v in VARIANTS}
    return dict(
        medians_s=m,
        legacy_over_orbit_direct=m["legacy_direct"] / m["orbit_direct"],
        legacy_over_orbit_iter=m["legacy_iter"] / m["orbit_iter"],
        direct_over_iter_legacy=m["legacy_direct"] / m["legacy_iter"],
        direct_over_iter_orbit=m["orbit_direct"] / m["orbit_iter"],
    )


def audit(file):
    ref = bench.reference("Cu8")
    rows = [json.loads(row) for row in file.read_text().splitlines()]
    expected = [(i, v) for i, vs in enumerate(order()) for v in vs]
    check([(r["round"], r["variant"]) for r in rows] == expected, "Ablation order")
    with np.load(bench.REFERENCE / "responses/Cu8-1000-x.npz", allow_pickle=False) as inp:
        mass = float(inp["mass"])
    for row in rows:
        validate(row, ref)
        check(
            abs(prefactor(*row["logs"], mass) / row["frequency_thz"] - 1) < 1e-12, "Ablation logs"
        )
    return dict(wall=timing(rows, "wall_s"), cpu=timing(rows, "cpu_s"))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    run(args.output)
    print(json.dumps(audit(args.output), indent=2))
