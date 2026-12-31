"""Frozen orthorhombic supercells, mirrors and four paths per box."""

import numpy as np
from scipy.spatial import cKDTree
from scipy.sparse import csr_matrix

BOXES = {"W96": (3, 2, 2), "Z64": (2, 2, 2), "W360": (5, 3, 3), "Z512": (4, 4, 4)}
EXTRA = {"W256": (4, 4, 2), "Z384": (4, 4, 3)}
SCALES = (1e-12, 1e-9, 1e-7, 1e-5, 1e-3, 1e-2, 3e-2)
PATHS = ("nitrogen", "gallium", "mirrored", "random")


def check(ok, why):
    if not ok:
        raise ValueError(why)


def ideal(key):
    reps = (BOXES | EXTRA)[key]
    if key.startswith("W"):
        lattice = 3.19 * np.array([1.0, np.sqrt(3.0), np.sqrt(8.0 / 3)])
        sites = np.array(
            [
                [0, 0, 0],
                [0, 1 / 3, 1 / 8],
                [0, 1 / 3, 0.5],
                [0, 0, 5 / 8],
                [0.5, 0.5, 0],
                [0.5, 5 / 6, 1 / 8],
                [0.5, 5 / 6, 0.5],
                [0.5, 0.5, 5 / 8],
            ]
        )
    else:
        lattice = np.full(3, 4.51)
        fcc = np.array([[0.0, 0.0, 0.0], [0.0, 0.5, 0.5], [0.5, 0.0, 0.5], [0.5, 0.5, 0.0]])
        sites = np.stack([fcc, fcc + 0.25], axis=1).reshape(-1, 3)
    cells = np.indices(reps).reshape(3, -1).T
    x = (cells[:, None] + sites).reshape(-1, 3) * lattice
    types = np.tile([1, 2], len(x) // 2)
    check(len(x) == int(key[1:]), "Incorrect structure size")
    return x, lattice * reps, types


def wrap(x, side):
    return np.minimum(x % side, np.nextafter(side, 0))


def reflection(key):
    x, side, types = ideal(key)
    r = np.diag([-1, 1, 1]) if key.startswith("W") else np.eye(3, dtype=int)[[1, 0, 2]]
    dist, idx = cKDTree(wrap(x, side), boxsize=side).query(wrap(x @ r, side))
    check(max(dist) < 1e-10 and (idx[idx] == np.arange(len(x))).all(), "Invalid reflection")
    check(
        idx[0] == 0 and idx[1] == 1 and np.array_equal(types[idx], types), "Load or species changed"
    )
    return r, idx


def operator(key):
    # R sends a displacement vector to the reflected, reordered displacement.
    r, idx = reflection(key)
    col = (3 * (idx[1:, None] - 1) + abs(r).argmax(1)).ravel()
    d = len(col)
    return csr_matrix((np.tile(r.sum(1), d // 3).astype(float), (np.arange(d), col)), shape=(d, d))


def frames(key):
    x, box, types = ideal(key)
    r, p = reflection(key)
    yield "ideal", x, box, types
    rng = np.random.default_rng(7291 + list(BOXES | EXTRA).index(key))
    local = np.zeros_like(x)
    local[1, 0] = 1.0
    other = np.zeros_like(x)
    site = int(np.flatnonzero((types == 1) & (np.arange(len(x)) != p))[0])
    other[site] = [1.0, -2.0, 3.0]
    field = rng.normal(size=x.shape)
    sym = (field + field[p] @ r) / 2
    fields = [local, other, sym, rng.normal(size=x.shape)]
    for name, v in zip(PATHS, fields, strict=True):
        v = v / np.linalg.norm(v, axis=1).max()
        for i, h in enumerate(SCALES):
            yield name + "-" + str(i), x + h * v, box, types
