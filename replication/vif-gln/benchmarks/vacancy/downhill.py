"""Release both ways from an fcc hop midpoint with no symmetry constraints."""

import argparse
import json
from pathlib import Path
import numpy as np

CASES = ("Cu8", "Cu4", "Al4", "Ni4", "Cu5", "Cu6")
STEP = 0.20
LIMITS = {"energy_ev": 1e-7, "position_A": 1e-4, "force_ev_per_A": 5e-5}


def wrap(delta, side):
    return delta - np.rint(delta / side) * side


def opposite(x, y, a, n):
    """Invert about the hop midpoint. Index the result by original site labels."""
    # Integer half-lattice triples for hosts; the migrating atom keeps index 0.
    d = np.array([1, 1, 0])
    host = np.rint(2 * y[1:] / a).astype(int) % (2 * n)
    labels = {tuple(v): i + 1 for i, v in enumerate(host)}
    if (
        len(labels) != 4 * n**3 - 2
        or tuple(d) in labels
        or (0, 0, 0) in labels
        or np.any(host.sum(axis=1) % 2)
    ):
        raise ValueError("Incorrect fcc host labels")
    p = np.array([0] + [labels[tuple(v)] for v in (d - host) % (2 * n)])
    if not np.array_equal(p[p], np.arange(len(x))):
        raise ValueError("Host permutation is not an involution")
    offset = 0.5 * a * d
    if np.max(abs(wrap(y + y[p] - offset, n * a))) > 1e-8:
        raise ValueError("Projected midpoint lacks inversion symmetry")
    return offset - x[p]


def compare(z, reference, side):
    delta = wrap(z - reference, side)
    shift = delta.mean(axis=0)
    residual = np.linalg.norm(delta - shift, axis=1)
    return float(residual.max()), float(np.linalg.norm(shift))


def release(cell, x, y, other, sign, reference, saddle, tol):
    from model import relax

    initial = y.copy()
    direction = np.array([1.0, 1.0, 0.0]) / np.sqrt(2.0)
    initial[0] += sign * STEP * direction
    release_ev, f0 = cell.score(initial)
    z, report = relax(cell, initial, tol=tol, ops=None)
    target, wrong = (x, other) if sign > 0 else (other, x)
    error, shift = compare(z, target, cell.side)
    wrong_error, _ = compare(z, wrong, cell.side)
    return dict(
        **report,
        sign=sign,
        release_minus_saddle_ev=release_ev - saddle,
        release_outward_force_ev_per_A=float(f0[0] @ (sign * direction)),
        endpoint_minus_minimum_ev=report["energy_ev"] - reference,
        max_site_error_A=error,
        removed_shift_A=shift,
        other_endpoint_max_error_A=wrong_error,
    )


def check_case(results, require_stop=True):
    for name, sign in [("plus", 1), ("minus", -1)]:
        r = results[name]
        if not (
            r["sign"] == sign
            and (not require_stop or r["stop"].startswith("CONVERGENCE:"))
            and abs(r["energy_ev"] - results["minimum_ev"] - r["endpoint_minus_minimum_ev"]) < 1e-10
            and 0 <= r["max_site_error_A"] < LIMITS["position_A"]
            and r["other_endpoint_max_error_A"] > 1.0
            and abs(r["endpoint_minus_minimum_ev"]) < LIMITS["energy_ev"]
            and 0 <= r["force_max"] < LIMITS["force_ev_per_A"]
            and r["release_minus_saddle_ev"] < 0
            and r["release_outward_force_ev_per_A"] > 0
        ):
            raise ValueError(f"Failed downhill comparison for {name}: {r}")


def evaluate(root, states, case, tol=1e-6):
    from model import Cell, DATA

    meta = json.loads((states / f"{case}.json").read_text())
    symbol, n, a = meta["symbol"], meta["n"], meta["a"]
    if f"{symbol}{n}" != case or DATA[symbol][0] != a:
        raise ValueError("Incorrect system metadata")
    with np.load(states / f"{case}.npz", allow_pickle=False) as data:
        x, y = data["x"], data["y"]
    other = opposite(x, y, a, n)
    cell = Cell(root, symbol, n, y)
    try:
        reference = cell.score(x)[0]
        saddle = cell.score(y)[0]
        if (
            abs(reference - meta["x"]["energy_ev"]) > LIMITS["energy_ev"]
            or abs(saddle - meta["y"]["energy_ev"]) > LIMITS["energy_ev"]
        ):
            raise ValueError("Reference energy mismatch")
        results = dict(minimum_ev=reference, saddle_ev=saddle)
        for key, sign in [("plus", 1), ("minus", -1)]:
            results[key] = release(cell, x, y, other, sign, reference, saddle, tol)
        check_case(results, require_stop=tol == 1e-6)
        return results
    finally:
        cell.close()


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("states", type=Path)
    args = p.parse_args()

    def trial(tol):
        return {name: evaluate(args.root, args.states, name, tol) for name in CASES}

    first = trial(1e-7)
    cases = trial(1e-6)
    report = dict(
        step_A=STEP,
        limits=LIMITS,
        initial_trial=dict(gtol=1e-7, cases=first),
        gtol=1e-6,
        cases=cases,
    )
    print(json.dumps(report, indent=2, allow_nan=False))
