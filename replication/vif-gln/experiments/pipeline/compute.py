"""Assemble signed Cartesian responses and analyze both stationary states."""

from pathlib import Path
from hashlib import sha256
import sys
import json

import numpy as np

HERE = Path(__file__).resolve().parent
for module in ("spectral", "coded"):
    sys.path.insert(0, str(HERE.parent / module))
import fast
from coding import STEP, CASES, graph, need
from symmetry import actions, plan, expand
from spectrum import prefactor

REF = HERE.parents[1] / "benchmarks/vacancy"
need(fast.REFERENCE.resolve() == REF.resolve(), "Use bundled vacancy benchmark")
METHODS = ["sequential_dense", "sequential_orbit", "packed_dense", "packed_orbit"]


def orders():
    rng = np.random.default_rng(12911)
    seq = rng.permutation(METHODS).tolist()
    return [seq[k:] + seq[:k] for k in range(4)] + [rng.permutation(METHODS).tolist()]


def states(case):
    with np.load(REF / "states" / (case + ".npz"), allow_pickle=False) as z:
        return [z["x"], z["y"]]


def baseline(case):
    values = []
    for key in ("x", "y"):
        with np.load(REF / "responses" / f"{case}-1000-{key}.npz", allow_pickle=False) as z:
            need(float(z["step"]) == STEP, "Wrong step")
            values.append(z["delta"] / 1e11)
    return values, json.loads((REF / "timings" / (case + "-1000.json")).read_text())


def packing(seeds, ops, two, four):
    # Each entry at a site is a signed seed and a symmetry that puts it there.
    p, signs = ops
    identity = int(np.flatnonzero(((p == np.arange(p.shape[1])) & (signs == 1)).all(1)).item())
    n = len(two)
    at = [[] for _ in range(n)]
    for k, (j, _) in enumerate(seeds):
        for g, idx in enumerate(p[:, j]):
            at[idx // 3].append((k, g))
    remaining = set(range(len(seeds)))
    groups = []
    for k, (j, _) in enumerate(seeds):
        if k not in remaining:
            continue
        remaining.remove(k)
        batch = [(k, identity)]
        allowed = ~four[j // 3]
        for i in np.flatnonzero(allowed):
            if not allowed[i]:
                continue
            for t, g in at[i]:
                if t in remaining:
                    remaining.remove(t)
                    batch.append((t, int(g)))
                    allowed &= ~four[i]
                    break
        groups.append(batch)
    need(not remaining, "Missing probe")
    return groups


def collect(case, cell, x, saddle, pack):
    n, a, _, rc = CASES[case]
    f0 = cell.force(x)
    ops = actions(x, n * a, a, saddle)
    route = plan(ops)
    seeds = route[0]
    p, s = ops
    rows = np.empty((len(seeds), x.size))
    if pack:
        _, two, four = graph(x, n * a, rc)
        groups = packing(seeds, ops, two, four)
    else:
        groups = [[(i, 0)] for i in range(len(seeds))]
    for group in groups:
        z = x.copy()
        if len(group) == 1:
            i, _ = group[0]
            j, sign = seeds[i]
            z.flat[j] += STEP * sign
            rows[i] = (cell.force(z) - f0).ravel()
            continue
        union = np.zeros(len(x), bool)
        for i, g in group:
            j, sign = seeds[i]
            idx = p[g, j]
            mask = two[idx // 3]
            need(not (union & mask).any(), "Overlapping support")
            union |= mask
            z.flat[idx] += STEP * sign * s[g, j]
        diff = cell.force(z) - f0
        for i, g in group:
            site = p[g, seeds[i][0]] // 3
            part = np.where(two[site, :, None], diff, 0.0)
            rows[i] = part.ravel()[p[g]] * s[g]
    need(cell.calls == 1 + len(groups), "Incorrect force count")
    return rows, groups, ops, route


def analyze(case, x, saddle, rows, ops, route, method):
    n, a, _, _ = CASES[case]
    raw = expand(rows, ops, route, STEP)
    asym = float(np.max(abs(raw - raw.T)))
    need(asym < 0.001, "Reciprocity")
    H = (raw + raw.T) / 2
    m = len(x)
    mean = H.reshape(m, 3, -1).mean(axis=0)
    acoustic = float(np.max(abs(mean)) * m)
    need(acoustic < 0.001, "Translation")
    both = mean.reshape(3, m, 3).mean(axis=1)
    H.reshape(m, 3, m, 3)[:] += (both + np.eye(3) / m)[None, :, None, :]
    H.reshape(m, 3, -1)[:] -= mean
    H.reshape(-1, m, 3)[:] -= mean.T[:, None, :]
    value, residual, dropped = fast.evaluate(
        (H, x, n * a, a, saddle, 63.546, acoustic), method + "_iter"
    )
    return dict(
        log_positive=value,
        eigen_residual=residual,
        discarded_norm=dropped,
        acoustic=acoustic,
        asymmetry=asym,
    )


def frequency(records):
    return prefactor(*[row["log_positive"] for row in records], 63.546)


def digest(rows):
    return sha256(np.ascontiguousarray(rows, dtype="<f8").tobytes()).hexdigest()
