"""Eight character blocks via representative rows of the group-averaged operator."""

from pathlib import Path
import sys
import os
import numpy as np
from scipy import linalg
from scipy.sparse.linalg import eigsh

HERE = Path(__file__).resolve().parent
REFERENCE = Path(os.environ.get("RHIZO_VACANCY", HERE.parent.parent / "benchmarks/vacancy"))
sys.path.insert(0, str(REFERENCE))
from spectrum import characters, check
from symmetry import actions


def projected_blocks(H, x, side, a, saddle):
    """Compute all nontrivial columns through one averaged row per coordinate orbit."""
    p, s = actions(x, side, a, saddle, small=True)
    bases = characters((p, s))
    n = H.shape[0]
    roots = np.flatnonzero(p.min(axis=0) == np.arange(n))
    multiplicity = 8 // np.count_nonzero(p[:, roots] == roots, axis=0)
    check(multiplicity.sum() == n, "Coordinate orbit coverage")
    avg = np.empty((len(roots), n), dtype=float)
    squared = 0.0
    # E(H) = mean_g U_g.T H U_g. Check the norm of everything it discards.
    for start in range(0, len(roots), 48):
        rows = slice(start, start + 48)
        reps = roots[rows]
        rotated = np.empty((8, len(reps), n), dtype=float)
        for g in range(8):
            np.take(H[p[g, reps]], p[g], axis=1, out=rotated[g], mode="clip")
            rotated[g] *= s[g, reps, None]
            rotated[g] *= s[g]
        avg[rows] = rotated.mean(axis=0)
        rotated -= avg[rows]
        squared += np.einsum("gij,gij,i->", rotated, rotated, multiplicity[rows]) / 8
    residual = float(np.sqrt(squared))
    # The old three-generator bound is <= sqrt(3) times this off-block norm.
    check(np.sqrt(3) * residual < 1e-4, "Lost commutation")

    transpose = np.ascontiguousarray(avg.T)
    blocks = []
    for Q in bases:
        q = Q[roots, :].tocoo()
        check(np.array_equal(q.col, np.arange(Q.shape[1])), "Representative ordering")
        projected = Q.T @ transpose
        block = projected[:, q.row] / q.data
        check(np.max(abs(block - block.T)) < 1e-9, "Non-symmetric block")
        blocks.append((block + block.T) / 2)
    return blocks, bases, residual


def pivot(H, axis=None):
    """Compute log(product of positive modes) with a rank-one inertia check."""
    A = np.array(H, order="F", copy=True)
    gamma = 64.0
    if axis is not None:
        idx = np.flatnonzero(axis)
        A[np.ix_(idx, idx)] += gamma * np.outer(axis[idx], axis[idx])
    L = linalg.cholesky(A, lower=True, overwrite_a=True, check_finite=False)
    value = 2 * np.log(L.diagonal()).sum()
    residual = 0.0
    if axis is not None:
        y = linalg.solve_triangular(L, axis, lower=True, check_finite=False)
        ratio = 1 - gamma * (y @ y)
        check(ratio < -1e-6, "Unresolved determinant sign")
        # A negative Ritz pair is sufficient here because the factorization
        # and determinant ratio already constrain the inertia.
        w, v = eigsh(H, k=1, which="SA", v0=axis, tol=1e-11)
        check(w[0] < -1e-5, "Missing negative eigenpair")
        residual = np.linalg.norm(H @ v[:, 0] - w[0] * v[:, 0])
        check(residual < 1e-8 and abs(np.linalg.norm(v) - 1) < 1e-10, "Eigenpair residual")
        value += np.log(-ratio) - np.log(-w[0])
    return float(value), float(residual)


def evaluate(data, method):
    H, x, side, a, saddle, mass, acoustic = data
    axis = None
    if saddle:
        axis = np.zeros(len(H))
        axis[:2] = 1 / np.sqrt(2.0)
    if method == "dense_iter":
        value, residual = pivot(H, axis)
        return value, residual, 0.0
    check(method == "orbit_iter", "Unknown route")
    blocks, bases, dropped = projected_blocks(H, x, side, a, saddle)
    total, residual = 0.0, 0.0
    for i, (block, Q) in enumerate(zip(blocks, bases, strict=True)):
        u = None
        if saddle and i == 1:
            u = Q.T @ axis
            check(abs(u @ u - 1) < 1e-10, "Hop parity")
        value, r = pivot(block, u)
        total += value
        residual = max(residual, r)
    return total, residual, dropped
