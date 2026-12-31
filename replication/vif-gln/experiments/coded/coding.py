"""Geometry-only plans for centered differences of verified finite-range models."""

import numpy as np
from scipy.spatial import cKDTree

STEP = 0.001
CASES = {
    "Cu5": (5, 3.615, 501, 5.506786),
    "Cu4": (4, 3.615, 401, 5.506786),
    "Cu6": (6, 3.615, 601, 5.506786),
    "Al5": (5, 4.05, 502, 6.287210),
    "Si4": (4, 5.431, 403, 2.0951 * 1.80),
}
METHODS = ("direct", "graph", "coded")


def need(condition, msg):
    if not condition:
        raise ValueError(msg)


def frame(case):
    n, a, seed, rc = CASES[case]
    basis = np.array([[0.0, 0.0, 0.0], [0.5, 0.5, 0.0], [0.0, 0.5, 0.5], [0.5, 0.0, 0.5]])
    if case == "Si4":
        basis = np.vstack((basis, basis + 0.25))
    cells = np.indices((n,) * 3).reshape(3, -1).T
    x = a * (cells[:, None] + basis).reshape(-1, 3)[1:]
    x += np.random.default_rng(seed).normal(0, 0.025, size=x.shape)
    return x, n * a, rc


def graph(x, side, rc, h=STEP):
    need(np.isfinite(x).all() and 0 < rc + 2 * h < side / 2 and h > 0, "Unsupported cell or cutoff")
    n = len(x)
    tree = cKDTree(np.minimum(x % side, np.nextafter(side, 0)), boxsize=side)
    edges = tree.query_pairs(rc + 2 * h + 1e-8, output_type="ndarray")
    one = np.eye(n, dtype=bool)
    u, v = edges.T
    one[u, v] = one[v, u] = True

    def squared(adj):
        return np.array([adj[row].any(axis=0) for row in adj])

    two = squared(one)
    return one, two, squared(two)


def walsh(rows):
    need(rows in (2, 4, 8), "Unsupported code length")
    return np.array([[(-1.0) ** ((k & j).bit_count()) for j in range(rows)] for k in range(rows)])


def greedy(two, four, order, rows):
    # A bit masks the corresponding atom in this priority order.
    def encode(arr):
        data = np.packbits(arr[:, order], axis=1, bitorder="little")
        return [int.from_bytes(row, "little") for row in data]

    blocks = encode(two)
    conflicts = encode(four)
    pending = (1 << len(order)) - 1
    result = []
    while pending:
        available = pending
        batch = []
        for code in range(1, rows):
            allowed = available
            while allowed:
                bit = allowed & -allowed
                idx = int(order[bit.bit_length() - 1])
                pending ^= bit
                available &= ~blocks[idx]
                allowed &= ~conflicts[idx]
                batch.append((idx, code))
            if not available:
                break
        # No need to pay for unused high bits.
        height = 1 << max(c for _, c in batch).bit_length()
        result.append((height, batch))
    return result


def cost(plan):
    return 3 * sum(m for m, _ in plan)


def validate(route, one, two):
    seen = []
    for rows, batch in route:
        need(rows in (2, 4, 8) and len(batch) > 0, "Empty or invalid block")
        for j, (i, c) in enumerate(batch):
            need(0 <= i < len(one) and 0 < c < rows, "Invalid site or constant character")
            for u, v in batch[:j]:
                need(not (one[i] & one[u]).any(), "Shared energy term")
                need(c != v or not (two[i] & two[u]).any(), "Aliased response")
            seen.append(i)
    need(sorted(seen) == list(range(len(one))), "Incomplete or duplicate site")


def solve(g, method):
    need(method in ("graph", "coded"), "Unknown packing method")
    one, two, four = g
    rng = np.random.default_rng(1201)
    n = len(one)
    orderings = [
        np.arange(n),
        np.argsort(-two.sum(axis=1), kind="stable"),
        np.argsort(-four.sum(axis=1), kind="stable"),
    ] + [rng.permutation(n) for _ in range(4)]
    candidates = [
        greedy(two, four, order, m)
        for m in ((2,) if method == "graph" else (2, 4, 8))
        for order in orderings
    ]
    chosen = min(candidates, key=cost)
    validate(chosen, one, two)
    return chosen


def schedule(x, side, rc, method):
    need(method in METHODS, "Unknown method")
    if method == "direct":
        return [(2, [(i, 1)]) for i in range(len(x))], None
    g = graph(x, side, rc)
    return solve(g, method), g[1]


def run(cell, x, method):
    route, support = schedule(x, cell.side, cell.rc, method)
    n = len(x)
    hess = np.zeros((n, 3, n, 3), dtype=float)
    tables = {r: walsh(r) for r in (2, 4, 8)}
    for rows, batch in route:
        sites, codes = np.asarray(batch).T
        chars = tables[rows][:, codes]
        forces = np.empty((rows, n, 3))
        for axis in range(3):
            for j, sign in enumerate(chars):
                z = x.copy()
                z[sites, axis] += sign * STEP
                forces[j] = cell.force(z)
            if method == "direct":
                hess[sites[0], axis] = (forces[1] - forces[0]) / (2 * STEP)
            else:
                values = (tables[rows].T @ forces.reshape(rows, -1)).reshape(rows, n, 3)
                values /= -rows * STEP
                for i, c in batch:
                    mask = support[i]
                    hess[i, axis, mask] = values[c, mask]
    return hess.reshape(3 * n, 3 * n).T, route
