"""Central differences for an isolated C/H/N molecule with an equivariant gradient."""

import itertools
import math

import numpy as np
from molecule import check, rigid
from scipy.spatial.distance import cdist

STEP = 1e-3
ARMS = ("direct", "orbit")
MASSES = {1: 1.008, 6: 12.011, 7: 14.007}
SCALE = math.sqrt(1.602176634e-19 / 1.66053906660e-47) / (2 * math.pi * 1e12)
WAVE = 1e10 / 299792458.0


def broken(x):
    y = x.copy()
    y[10] += [0.011, -0.007, 0.005]
    return y


def identity(d):
    return np.arange(2 * d)[None, :]


def closed(images):
    keys = {tuple(row) for row in images}
    return (
        len(keys) == len(images)
        and tuple(range(images.shape[1])) in keys
        and all(tuple(i[j]) in keys for i in images for j in images)
    )


def actions(x, z):
    """Row g sends signed coordinate a to row[g,a]. Include reflections."""
    check(x.shape == (len(z), 3) and np.isfinite(x).all(), "invalid geometry")
    r = x - x.mean(axis=0)
    ops = []
    for axes in itertools.permutations(range(3)):
        for signs in itertools.product((1, -1), repeat=3):
            # image of axis j is signs[j] times axis axes[j]
            y = np.empty_like(r)
            y[:, axes] = r * signs
            mask = (cdist(y, r) <= 1e-8) & (z[:, None] == z[None, :])
            if not np.all(mask.sum(0) == 1) or not np.all(mask.sum(1) == 1):
                continue
            perm = mask.argmax(1)
            p = (3 * perm[:, None] + axes).ravel()
            flips = np.tile(np.array(signs) < 0, len(x))
            ops.append(np.column_stack([2 * p + flips, 2 * p + ~flips]).ravel())
    if ops and closed(np.array(ops)):
        return np.array(ops)
    return identity(x.size)


def schedule(x, z, arm):
    check(arm in ARMS, "unknown arm")
    group = actions(x, z) if arm == "orbit" else identity(x.size)
    return group, np.unique(group.min(axis=0))


def displace(x, key, h):
    y = x.copy()
    y.flat[key // 2] += -h if key % 2 else h
    return y


def recover(group, keys, grad, h=STEP):
    """Transport a whole Cartesian gradient by the same map as its probe."""
    d = group.shape[1] // 2
    check(grad.shape == (len(keys), d) and np.isfinite(grad).all() and h > 0, "invalid tape")
    out = np.empty((2 * d, d))
    filled = np.zeros(2 * d, dtype=bool)
    for op in group:
        p = op[::2] // 2
        sign = 1 - 2 * (op[::2] % 2)
        ids = op[keys]
        use = ~filled[ids]
        out[np.ix_(ids[use], p)] = grad[use] * sign
        filled[ids] = True
    check(filled.all(), "incomplete signed probe list")
    return (out[::2] - out[1::2]).T / (2 * h)


def eigensystem(x, z, hessian):
    roots = np.sqrt(np.repeat([MASSES[int(a)] for a in z], 3))
    orthogonal, s, _ = np.linalg.svd(roots[:, None] * rigid(x), full_matrices=True)
    check(len(s) == 6 and s[-1] > s[0] * 1e-10, "six rigid motions required")
    basis = orthogonal[:, 6:] / roots[:, None]
    return basis.T @ ((hessian + hessian.T) * 0.5) @ basis, basis


def wavenumber(w):
    return np.sign(w) * np.sqrt(abs(w)) * SCALE * WAVE


def spectrum(x, z, hessian):
    w = np.linalg.eigvalsh(eigensystem(x, z, hessian)[0])
    check(np.isfinite(w).all(), "invalid spectrum")
    return w, float(np.log(SCALE * np.sqrt(w[w > 0])).sum())


def stream(model, x, z, arm, h=STEP):
    group, keys = schedule(x, z, arm)
    tape = np.array([model(displace(x, k, h))[1].ravel() for k in keys])
    hessian = recover(group, keys, tape, h)
    vals, log = spectrum(x, z, hessian)
    return tape, vals, log
