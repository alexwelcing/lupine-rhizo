"""Finite real-space and reciprocal-space operators for a neutral Coulomb test."""

from typing import NamedTuple
import sys
from pathlib import Path
import numpy as np
from scipy.special import erfc

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "coded"))
from coding import STEP, graph, greedy, need, walsh, cost

SIDE = 16.92
RC = 7.8
ALPHA = 0.42
KE = 14.399645


class Box(NamedTuple):
    side: float
    cutoff: float
    alpha: float


SALT = Box(SIDE, RC, ALPHA)
FLUORITE = Box(10.92, 5.25, 0.61)


def fluorite():
    fcc = np.array([[0.0, 0.0, 0.0], [0.5, 0.5, 0.0], [0.0, 0.5, 0.5], [0.5, 0.0, 0.5]])
    offsets = np.indices((2, 2, 2)).reshape(3, -1).T
    neg = 0.25 + 0.5 * offsets

    def repeat(sites):
        return (offsets[:, None] + sites).reshape(-1, 3) * 5.46

    x = np.vstack([repeat(fcc)[1:], repeat(neg)[2:]])
    q = np.repeat([2.0, -1.0], [31, 62])
    return x + np.random.default_rng(26357).normal(0, 0.04, x.shape), q


def frame():
    index = np.indices((6, 6, 6)).reshape(3, -1).T
    q = (-1.0) ** (index.sum(1))
    x = index * (SIDE / 6) + np.random.default_rng(17291).normal(0, 0.025, (len(q), 3))
    return x, q


def plan(x, box=SALT):
    # Here the short-range interactions are pair terms, unlike the site energies
    # of many-body EAM/SW. The input and output conflicts each shrink by one level.
    one, two, _ = graph(x, box.side, box.cutoff)
    seq = np.arange(len(x))
    routes = [greedy(one, two, seq, m) for m in (2, 4, 8)]
    route = min(routes, key=cost)
    seen = []
    for rows, batch in route:
        for j, (u, c) in enumerate(batch):
            for v, d in batch[:j]:
                need(not one[u, v] and (c != d or not two[u, v]), "Pair conflict")
            seen.append(u)
    need(sorted(seen) == list(seq), "Missing site")
    return one, route


def real_coded(x, q, match_engine=False, box=SALT):
    side, rc, alpha = box
    one, route = plan(x, box)
    i, j = np.where(np.triu(one, 1))

    def real(z):
        delta = z[i] - z[j]
        delta -= side * np.rint(delta / side)
        r = np.linalg.norm(delta, axis=1)
        t = alpha * r
        if match_engine:
            # Abramowitz & Stegun 7.1.26, with the rounded factor in
            # LAMMPS src/ewald_const.h. This is an engine-matching diagnostic.
            y = 1 / (1 + 0.3275911 * t)
            coeff = [0.254829592, -0.284496736, 1.421413741, -1.453152027, 1.061405429]
            value = (y * np.polynomial.polynomial.polyval(y, coeff) + 1.12837917 * t) * np.exp(
                -t * t
            )
        else:
            value = erfc(t) + 2 / np.sqrt(np.pi) * t * np.exp(-t * t)
        scalar = KE * q[i] * q[j] * value / r**3
        v = delta * np.where(r < rc, scalar, 0)[:, None]
        f = np.zeros_like(z)
        np.add.at(f, i, v)
        np.add.at(f, j, -v)
        return f

    result = np.zeros((len(x), 3, len(x), 3))
    for rows, batch in route:
        sites, codes = np.asarray(batch).T
        table = walsh(rows)
        for axis in range(3):
            forces = []
            for w in table:
                z = x.copy()
                z[sites, axis] += w[codes] * STEP
                forces.append(real(z))
            for i0, c in batch:
                out = one[i0]
                result[i0, axis, out] = -np.einsum(
                    "t,tij->ij", table[:, c], np.asarray(forces)[:, out]
                ) / (rows * STEP)
    return result.reshape(x.size, x.size).T


def modes(radius, box=SALT):
    m = np.arange(-radius, radius + 1)
    n = np.array(np.meshgrid(m, m, m, indexing="ij")).reshape(3, -1).T
    k2 = (n * n).sum(1)
    half = (n @ np.array([(2 * radius + 1) ** 2, 2 * radius + 1, 1])) > 0
    g = n[(k2 <= radius**2) & half] * (2 * np.pi / box.side)
    gg = (g * g).sum(1)
    weights = 8 * np.pi * KE / box.side**3 * np.exp(-gg / (4 * box.alpha**2)) / gg
    return g, weights


def reciprocal(x, q, radius, box=SALT):
    g, w = modes(radius, box)
    phase = x @ g.T
    basis = q[:, None] * np.concatenate([np.cos(phase), np.sin(phase)], axis=1)
    # Pairwise cosine differences from real and imaginary phase components.
    result = np.empty((len(x), 3, len(x), 3))
    for axis in range(3):
        for d in range(3):
            kernel = w * g[:, axis] * np.sin(STEP * g[:, d]) / STEP
            block = (basis * np.tile(kernel, 2)) @ basis.T
            np.fill_diagonal(block, 0.0)
            np.fill_diagonal(block, -block.sum(1))
            result[:, axis, :, d] = block
    return result.reshape(x.size, x.size)


def scalar_check(x, q, source, direction, radius=15):
    # Separate complete cube of positive and negative vectors. Recompute both
    # structure factors from scratch, including the moving site's phase.
    grid = np.indices((2 * radius + 1,) * 3).reshape(3, -1).T - radius
    norms = np.linalg.norm(grid, axis=1)
    g = grid[(norms > 0) & (norms <= radius)] * 2 * np.pi / SIDE
    sq = (g * g).sum(1)
    coeff = 4 * np.pi * KE / SIDE**3 * np.exp(-sq / (4 * ALPHA**2)) / sq

    def force(sign):
        z = x.copy()
        z[source, direction] += sign * STEP
        p = q[:, None] * np.exp(1j * (z @ g.T))
        return ((p * np.conj(p.sum(0))).imag * coeff) @ g

    return ((force(-1) - force(1)) / (2 * STEP)).reshape(-1)
