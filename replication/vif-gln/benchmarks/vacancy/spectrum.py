"""Sector decomposition, inertia check and harmonic prefactor in a cubic box."""

import numpy as np
from scipy import linalg, sparse
from symmetry import actions, plan, expand

# A Hessian eigenvalue in eV per A^2 divided by amu gives (2 pi THz)^2 after conversion.
THZ = np.sqrt(1.602176634e-19 / 1e-20 / 1.66053906660e-27) / (2 * np.pi * 1e12)


def check(ok, msg):
    if not ok:
        raise ValueError(msg)


def hessian(path):
    with np.load(path, allow_pickle=False) as data:
        x = data["xyz"]
        saddle = str(data["state"]) == "y"
        side, a = float(data["side"]), float(data["a"])
        ops = actions(x, side, a, saddle)
        routing = plan(ops)
        step = float(data["step"])
        raw = expand(data["delta"] / 1e11, ops, routing, step)
        mass = float(data["mass"])
    check(np.max(abs(raw - raw.T)) < 0.001, "Nonreciprocal forces")
    H = (raw + raw.T) / 2
    n = len(x)
    # P H P + (I-P), where I-P projects onto the three translations.
    mean = H.reshape(n, 3, -1).mean(axis=0)
    acoustic = float(np.max(abs(mean)) * n)
    check(acoustic < 0.001, "Large row sum")
    both = mean.reshape(3, n, 3).mean(axis=1)
    H.reshape(n, 3, n, 3)[:] += (both + np.eye(3) / n)[None, :, None, :]
    H.reshape(n, 3, -1)[:] -= mean
    H.reshape(-1, n, 3)[:] -= mean.T[:, None, :]
    return H, x, side, a, saddle, mass, acoustic


def characters(ops):
    # Each signed permutation orbit contributes at most one column per character.
    p, sign = ops
    reps = np.flatnonzero(p.min(axis=0) == np.arange(p.shape[1]))
    rows = p[:, reps].ravel()
    cols = np.tile(np.arange(len(reps)), 8)
    sectors = []
    for mask in range(8):
        chi = np.array([(-1) ** ((mask & g).bit_count()) for g in range(8)])
        val = (chi[:, None] * sign[:, reps]).ravel().astype(float)
        q = sparse.csr_matrix((val, (rows, cols)), shape=(p.shape[1], len(reps)))
        q.eliminate_zeros()
        norm = np.sqrt(np.asarray(q.multiply(q).sum(axis=0)).ravel())
        q = q[:, norm > 0]
        q.data /= norm[norm > 0][q.indices]
        sectors.append(q)
    Q = sparse.hstack(sectors, format="csr")
    err = Q.T @ Q - sparse.eye(p.shape[1])
    check(Q.shape[1] == p.shape[1] and np.max(abs(err.data), initial=0) < 1e-10, "Character basis")
    return sectors


def decompose(H, x, side, a, saddle):
    p, s = actions(x, side, a, saddle, small=True)
    sectors = characters((p, s))
    # Orthogonal projection onto the commutant. The discarded Frobenius norm
    # is bounded by half the root sum of squared generator commutators.
    r = 0.0
    for bit in (1, 2, 4):
        idx = p[bit]
        v = s[bit]
        for first in range(0, len(v), 192):
            sl = slice(first, first + 192)
            diff = H[idx[sl, None], idx] * v[sl, None] * v - H[sl]
            r += np.sum(diff * diff)
    bound = float(np.sqrt(r) / 2)
    check(bound < 1e-4, "Broken character symmetry")
    blocks = []
    for Q in sectors:
        A = Q.T @ H
        block = Q.T @ A.T
        blocks.append((block + block.T) / 2)
    return blocks, sectors, bound


def all_modes(H, saddle):
    v = linalg.eigvalsh(H, check_finite=False, driver="evd")
    check(np.count_nonzero(v < 0) == int(saddle) and abs(v).min() > 1e-5, "Unexpected inertia")
    return v


def pivot(H, axis=None):
    # Rank-one update along the mobile [110] coordinate. A positive updated
    # matrix plus a negative determinant ratio certifies one negative pivot.
    A = np.array(H, order="F", copy=True)
    gamma = 64.0
    if axis is not None:
        j = np.flatnonzero(abs(axis) > 1e-12)
        A[np.ix_(j, j)] += gamma * np.outer(axis[j], axis[j])
    L = linalg.cholesky(A, lower=True, overwrite_a=True, check_finite=False)
    value = 2 * np.log(L.diagonal()).sum()
    if axis is not None:
        y = linalg.solve_triangular(L, axis, lower=True, check_finite=False)
        ratio = 1 - gamma * (y @ y)
        check(ratio < -1e-6, "Unresolved sign")
        lowest = linalg.eigvalsh(H, subset_by_index=[0, 0], check_finite=False)[0]
        check(lowest < -1e-5, "Missing unstable mode")
        value += np.log(-ratio) - np.log(-lowest)
    return float(value)


def evaluate(data, method):
    H, x, side, a, saddle, mass, acoustic = data
    axis = None
    if saddle:
        axis = np.zeros(len(H))
        axis[:2] = 1 / np.sqrt(2.0)
    if method == "spectrum":
        v = all_modes(H, saddle)
        return float(np.log(v[int(saddle) :]).sum())
    if method == "dense":
        return pivot(H, axis)
    blocks, bases, bound = decompose(H, x, side, a, saddle)
    if method == "sectors":
        total = 0.0
        for i, (block, Q) in enumerate(zip(blocks, bases)):
            u = None
            if saddle and i == 1:
                u = Q.T @ axis
                check(abs(u @ u - 1) < 1e-10, "Hop parity mismatch")
            total += pivot(block, u)
        return total
    raise ValueError(method)


def diagnostics(data):
    H, x, side, a, saddle, mass, acoustic = data
    blocks, bases, bound = decompose(H, x, side, a, saddle)
    spectra = [linalg.eigvalsh(b) for b in blocks]
    all_v = np.sort(np.concatenate(spectra))
    negatives = [int((v < 0).sum()) for v in spectra]
    check(negatives == [0, int(saddle), 0, 0, 0, 0, 0, 0], "Wrong sector")
    gap = float(min(abs(all_v)))
    check(gap > bound + 1e-5, "Insufficient separation")
    return dict(
        acoustic=acoustic,
        offblock_bound=bound,
        nearest=gap,
        negative=negatives,
        dimensions=[len(v) for v in spectra],
        lowest=float(all_v[0]),
        log_positive=float(np.log(all_v[int(saddle) :]).sum()),
    )


def prefactor(x, y, mass):
    return float(THZ / np.sqrt(mass) * np.exp((x - y) / 2))
