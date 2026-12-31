"""Actions on the site and Cartesian indices, including displacement signs."""

from itertools import permutations, product
import numpy as np
from scipy.spatial import cKDTree


def group(saddle, small=False):
    if saddle or small:
        # These three commuting operations reverse [110], [1 -1 0], and [001].
        swap = np.eye(3, dtype=int)[[1, 0, 2]]
        u = np.diag([-1, -1, 1]) @ swap
        z = np.diag([1, 1, -1])
        gens = [u, swap, z]
        for mask in range(8):
            m = np.eye(3, dtype=int)
            for bit, g in enumerate(gens):
                if mask & (1 << bit):
                    m = m @ g
            yield m
    else:
        for perm in permutations(range(3)):
            for s in product([-1, 1], repeat=3):
                yield np.eye(3, dtype=int)[list(perm)] * np.array(s)


def actions(x, side, a, saddle, small=False, tol=1e-8):
    c = a * np.array([0.25, 0.25, 0.0]) if saddle else np.zeros(3)

    def wrap(y):
        return np.remainder(y + side / 8, side).clip(0, np.nextafter(side, 0.0))

    tree = cKDTree(wrap(x), boxsize=side)
    p, sign = [], []
    for m in group(saddle, small):
        d, b = tree.query(wrap((x - c) @ m.T + c))
        if d.max() > tol or len(np.unique(b)) != len(b):
            raise ValueError("Broken symmetry: use full evaluation")
        axis = abs(m).argmax(axis=0)
        p.append((3 * b[:, None] + axis).ravel())
        sign.append(np.tile(m.sum(axis=0), len(b)))
    return np.array(p), np.array(sign, dtype=np.int8)


def invariant(u, ops):
    p, s = ops
    return ((u.ravel()[p] * s).mean(axis=0)).reshape(u.shape)


def plan(ops):
    """Map every signed Cartesian displacement to one explicitly run calculation."""
    p, s = ops
    targets = np.full((2, p.shape[1]), -1, dtype=int)
    rotations = targets.copy()
    seeds = []
    for j in range(p.shape[1]):
        for neg in (0, 1):
            if targets[neg, j] >= 0:
                continue
            label = (s[:, j] < 0) ^ bool(neg)
            targets[label.astype(int), p[:, j]] = len(seeds)
            rotations[label.astype(int), p[:, j]] = np.arange(len(p))
            seeds.append((j, 1 - 2 * neg))
    if targets.min() < 0:
        raise ValueError("Incomplete probe orbits")
    return seeds, targets, rotations


def expand(force, ops, routing, step):
    p, s = ops
    seeds, targets, rotations = routing
    nd = p.shape[1]
    if force.shape != (len(seeds), nd) or not np.isfinite(force).all():
        raise ValueError("Invalid probes")
    h = np.zeros((nd, nd))
    for j in range(nd):
        for k, w in enumerate((-1, 1)):
            g = rotations[k, j]
            h[j, p[g]] += w * force[targets[k, j]] * s[g]
    return h.T / (2 * step)
