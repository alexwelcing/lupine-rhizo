"""Analytical force and stiffness on the four-bond plateau of LAMMPS GaN.tersoff."""

import numpy as np
from scipy.spatial import cKDTree
from scipy.sparse import coo_matrix
from geometry import check, wrap

# The Ga N N and N Ga Ga records are identical. The angular term uses
# m = 1, lambda3 = 0, beta = n = 1. See SOURCES.md.
GAMMA, C, D, Q = 0.001632, 65.207, 2.821, -0.518
A, B, L1, L2 = 6136.44, 3864.27, 2.93516, 2.63906


def bonds(x, side, types):
    n = len(x)
    check(
        x.shape == (n, 3) and side.shape == (3,) and types.shape == (n,) and n > 4, "Bad geometry"
    )
    check(np.isfinite(x).all() and np.isfinite(side).all() and min(side) > 6.21, "Unsupported box")
    check(
        np.isin(types, [1, 2]).all() and 2 * np.count_nonzero(types == 1) == n,
        "Expected GaN species",
    )
    tree = cKDTree(wrap(x, side), boxsize=side)
    pairs = tree.query_pairs(3.1001, output_type="ndarray")
    i, j = pairs.T
    check(len(i) == 2 * n and np.all(types[i] != types[j]), "Outside isolated four-bond domain")
    central = np.r_[i, j]
    check(np.all(np.bincount(central, minlength=n) == 4), "Coordination")
    idx = np.sort(np.r_[j, i][np.argsort(central)].reshape(n, 4), axis=1)
    delta = x[idx] - x[:, None]
    delta -= side * np.rint(delta / side)
    r = np.linalg.norm(delta, axis=2)
    check(r.min() > 0.1 and r.max() < 2.6999, "Bonds outside cutoff plateau")
    return idx, delta, r


def outer(u, v):
    return u[..., :, None] * v[..., None, :]


def local(delta, r):
    # Cartesian block derivatives wrt four relative bond vectors per center.
    n = len(r)
    u = delta / r[:, :, None]
    proj = np.eye(3) - outer(u, u)
    energy = np.zeros(n)
    grad = np.zeros((n, 12))
    hess = np.zeros((n, 12, 12))
    for j in range(4):
        a = slice(3 * j, 3 * j + 3)
        z = np.zeros(n)
        dz = np.zeros_like(grad)
        ddz = np.zeros_like(hess)
        for k in range(4):
            if k == j:
                continue
            b = slice(3 * k, 3 * k + 3)
            dot = (u[:, j] * u[:, k]).sum(1)
            v = dot - Q
            denom = D**2 + v**2
            z += GAMMA * (1 + C**2 / D**2 - C**2 / denom)
            gp = 2 * GAMMA * C**2 * v / denom**2
            gpp = 2 * GAMMA * C**2 * (1 - 4 * v * v / denom) / denom**2
            dc = np.zeros_like(grad)
            for l, m, block in ((j, k, a), (k, j, b)):
                e = u[:, l]
                w = u[:, m] - dot[:, None] * e
                dc[:, block] = w / r[:, l, None]
                h = outer(e, w) + outer(w, e) + dot[:, None, None] * proj[:, l]
                ddz[:, block, block] -= (gp / r[:, l] ** 2)[:, None, None] * h
            h = (gp / (r[:, j] * r[:, k]))[:, None, None] * (proj[:, j] @ proj[:, k])
            ddz[:, a, b] += h
            ddz[:, b, a] += h.transpose(0, 2, 1)
            dz += gp[:, None] * dc
            ddz += gpp[:, None, None] * outer(dc, dc)
        check(z.min() > 1e-12 and z.max() < 1e12, "Bond-order branch")
        rep = A * np.exp(-L1 * r[:, j])
        att = B * np.exp(-L2 * r[:, j])
        order = (1 + z) ** (-0.5)
        energy += 0.5 * (rep - att * order)
        fr = 0.5 * (-L1 * rep + L2 * att * order)
        frr = 0.5 * (L1**2 * rep - L2**2 * att * order)
        fz = 0.25 * att * order**3
        fzz = -0.375 * att * order**5
        dr = np.zeros_like(grad)
        dr[:, a] = u[:, j]
        grad += fr[:, None] * dr + fz[:, None] * dz
        hess[:, a, a] += (fr / r[:, j])[:, None, None] * proj[:, j]
        hess += (
            fz[:, None, None] * ddz
            + frr[:, None, None] * outer(dr, dr)
            + fzz[:, None, None] * outer(dz, dz)
        )
        hess -= (L2 * fz)[:, None, None] * (outer(dr, dz) + outer(dz, dr))
    return energy, grad, hess


def evaluate(x, side, types):
    idx, delta, r = bonds(x, side, types)
    n = len(idx)
    energy, grad, hess = local(delta, r)
    jac = np.hstack([-np.tile(np.eye(3), (4, 1)), np.eye(12)])
    ids = np.column_stack([np.arange(n), idx])
    force = np.zeros_like(x, dtype=float)
    np.add.at(force, ids, (-grad @ jac).reshape(n, 5, 3))
    block = jac.T @ hess @ jac
    dof = (3 * ids[:, :, None] + np.arange(3)).reshape(n, 15)
    H = coo_matrix(
        (block.ravel(), (np.repeat(dof, 15, axis=1).ravel(), np.tile(dof, (1, 15)).ravel())),
        shape=(3 * n, 3 * n),
    ).tocsr()
    check(
        np.isfinite(H.data).all() and np.max(abs((H - H.T).data), initial=0) < 1e-10, "Reciprocity"
    )
    H = ((H + H.T) * 0.5).tocsr()
    H.eliminate_zeros()
    return float(energy.sum()), force, H
