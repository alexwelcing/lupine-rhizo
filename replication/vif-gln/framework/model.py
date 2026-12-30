"""Contact spring model from the RASPA2 IRMOF-1 geometry. See LICENSE-RASPA2."""

from itertools import permutations, product
from typing import NamedTuple

import numpy as np

# Cubic fractional coordinates in units of 1/10000. See README for the CIF digest.
SITES = (
    ("Zn", 2934, 2066, 2066),
    ("O", 2500, 2500, 2500),
    ("O", 2819, 2181, 1340),
    ("C", 2500, 2500, 1113),
    ("C", 2500, 2500, 538),
    ("C", 2829, 2171, 269),
    ("H", 3049, 1951, 448),
)
MASS = {"C": 12.011, "H": 1.008, "O": 15.999, "Zn": 65.38}
CUTOFF = {"C-H": 1.25, "C-C": 1.65, "C-O": 1.55, "O-Zn": 2.2}
CELL = (25.832 / 2) * (np.ones((3, 3)) - np.eye(3))


class Model(NamedTuple):
    symbols: tuple[str, ...]
    masses: np.ndarray
    i: np.ndarray
    j: np.ndarray
    image: np.ndarray
    stiffness: np.ndarray


def sites():
    """Expand the seven CIF sites exactly, collapsing centering copies."""
    cubic = set()
    for symbol, *pos in SITES:
        for axes in permutations(pos):
            for signs in product((-1, 1), repeat=3):
                x = np.multiply(axes, signs)
                for offset in ((0, 0, 0), (0, 1, 1), (1, 0, 1), (1, 1, 0)):
                    cubic.add((symbol, *tuple((x + 5000 * np.array(offset)) % 10000)))
    # Inverse of (ones - I)/2 is ones - 2I.
    primitive = {(z, *((sum(x) - 2 * v) % 10000 for v in x)) for z, *x in cubic}
    if len(cubic) != 424 or len(primitive) != 106:
        raise ValueError("Unexpected site multiplicity")
    ordered = sorted(primitive)
    return tuple(z for z, *_ in ordered), np.array([x for _, *x in ordered]) / 10000


def irmof():
    """One directed record per undirected contact. image shifts the j site."""
    symbols, f = sites()
    masses = np.array([MASS[z] for z in symbols])
    i, j = np.triu_indices(len(f), 1)
    cut = np.array([CUTOFF.get(f"{symbols[u]}-{symbols[v]}", 0) for u, v in zip(i, j, strict=True)])
    # The smallest singular value of CELL exceeds every cutoff. An integer
    # component outside [-1, 1] makes the fractional length at least one.
    if np.linalg.svd(CELL, compute_uv=False).min() <= max(CUTOFF.values()):
        raise ValueError("Image enumeration needs a larger search")
    delta = f[j] - f[i]
    records = []
    for image in product((-1, 0, 1), repeat=3):
        xyz = (delta + image) @ CELL
        length = np.linalg.norm(xyz, axis=1)
        for k in np.flatnonzero(length < cut):
            unit = xyz[k] / length[k]
            stiffness = 0.2 * np.eye(3) + 0.8 * np.outer(unit, unit)
            records.append((i[k], j[k], image, stiffness))
    return Model(symbols, masses, *(np.array(col) for col in zip(*records, strict=True)))


def full_matrix(model, q):
    """Direct complex Hermitian reference in the original image convention."""
    _, m, i, j, r, k = model
    blocks = np.zeros((len(m), len(m), 3, 3), dtype=complex)
    phases = np.exp(2j * np.pi * (r @ q))
    np.add.at(blocks, (i, i), k / m[i, None, None])
    np.add.at(blocks, (j, j), k / m[j, None, None])
    cross = -k * (phases / np.sqrt(m[i] * m[j]))[:, None, None]
    np.add.at(blocks, (i, j), cross)
    np.add.at(blocks, (j, i), cross.conj())
    return blocks.transpose(0, 2, 1, 3).reshape(3 * len(m), -1)


def doubled_cell(model):
    """Real-space springs on a 2 × 1 × 1 periodic repeat, without Bloch phases."""
    _, mass, i, j, r, spring = model
    n = len(mass)
    a = np.zeros((6 * n, 6 * n))
    for cell in (0, 1):
        for u, v, offset, k in zip(i, j, r, spring, strict=True):
            x = 3 * (cell * n + u)
            y = 3 * (((cell + offset[0]) % 2) * n + v)
            ix = np.r_[x : x + 3, y : y + 3]
            a[np.ix_(ix, ix)] += np.block([[k, -k], [-k, k]])
    root = np.sqrt(np.repeat(np.tile(mass, 2), 3))
    return a / np.outer(root, root)
