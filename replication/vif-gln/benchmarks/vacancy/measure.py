"""Compare every Cartesian probe against its symmetry equivalent, using fresh forces."""

import argparse
import json
from pathlib import Path
from time import perf_counter
import numpy as np
from model import Cell
from symmetry import actions, plan, expand


def full(cell, x, h):
    k = x.size
    H = np.empty((k, k))
    for j in range(k):
        z = x.copy()
        z.flat[j] += h
        plus = cell.score(z)[1]
        z.flat[j] -= 2 * h
        minus = cell.score(z)[1]
        H[:, j] = ((minus - plus) / (2 * h)).ravel()
    return H


def measure(root, states, out, case, h):
    meta = json.loads((states / f"{case}.json").read_text())
    el, n, a = meta["symbol"], meta["n"], meta["a"]
    prefix = f"{case}-{int(h * 1e6)}"
    audit = {}
    for key in ("x", "y"):
        name = out / f"{prefix}-{key}.npz"
        if name.exists():
            raise FileExistsError(name)
        with np.load(states / f"{case}.npz", allow_pickle=False) as data:
            x = data[key]
        c = Cell(root, el, n, x)
        _, f0 = c.score(x)
        begin = perf_counter()
        g = actions(x, n * a, a, key == "y")
        routing = plan(g)
        seeds = routing[0]
        start = perf_counter()
        rows = np.empty((len(seeds), x.size))
        for i, (j, sign) in enumerate(seeds):
            z = x.copy()
            z.flat[j] += sign * h
            rows[i] = (c.score(z)[1] - f0).ravel()
        sampled = perf_counter()
        hs = expand(rows, g, routing, h)
        finished = perf_counter()
        if c.calls != 1 + len(seeds):
            raise ValueError("Force count")
        print(case, h, key, len(seeds), round(finished - begin, 2), "s, full next", flush=True)
        # Subtracting f0 cancels in the centered stencil. Quantize noise for the archive.
        q = np.rint(rows * 1e11).astype(np.int64)
        np.savez_compressed(
            name, delta=q, step=h, xyz=x, a=a, side=n * a, mass=meta["mass"], state=key, element=el
        )
        # Keep this reference outside the timed block.
        t0 = perf_counter()
        hd = full(c, x, h)
        t1 = perf_counter()
        if c.calls != 1 + len(seeds) + 2 * x.size:
            raise ValueError("Dense coverage")
        c.close()
        err = float(abs(hs - hd).max())
        if err > 2e-6:
            raise ValueError(("Refuse unchecked reduction", err))
        audit[key] = dict(
            full_calls=2 * x.size,
            orbit_calls=len(seeds),
            common_reference=1,
            setup_s=start - begin,
            sample_s=sampled - start,
            expand_s=finished - sampled,
            orbit_s=finished - begin,
            full_s=t1 - t0,
            max_column_error=err,
            raw_asymmetry=float(abs(hd - hd.T).max()),
        )
        print(key, round(t1 - t0, 2), "s full", err, flush=True)
    (out / f"{prefix}.json").write_text(json.dumps(audit, indent=2) + "\n")


if __name__ == "__main__":
    cmd = argparse.ArgumentParser(description=__doc__)
    cmd.add_argument("root", type=Path)
    cmd.add_argument("states", type=Path)
    cmd.add_argument("out", type=Path)
    cmd.add_argument("cases", nargs="+")
    cmd.add_argument("--step", type=float, default=0.001)
    args = cmd.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    for case in args.cases:
        measure(args.root, args.states, args.out, case, args.step)
