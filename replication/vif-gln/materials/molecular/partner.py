"""Independent endpoint audit of the saved Coulomb integrals and trial matrices."""

import numpy as np

EV = 27.211386245988
GUARD = 1e-7  # Hartree per side, a numerical allowance, not interval arithmetic


def coulomb(eri, d):
    return np.einsum("pqrs,rs->pq", eri, d)


def exchange(eri):
    n = len(eri)
    return eri.transpose(0, 2, 1, 3).reshape(n * n, n * n)


def need(ok, msg):
    if not ok:
        raise ValueError(msg)


def evaluate(h, eri, N, enuc, R, B, D):
    n = len(h)
    need(np.ndim(N) == 0 and np.isfinite(N) and N == int(N), "Integer particle count")
    N, enuc = int(N), float(enuc)
    need(N % 2 == 0 and 0 < N < 2 * n and np.isfinite(enuc), "Particle number or nuclei")
    for x in (h, R, B, D):
        need(
            x.shape == (n, n) and np.isfinite(x).all() and np.max(abs(x - x.T)) < 1e-10,
            "Non-symmetric or non-finite matrix",
        )
    need(eri.shape == (n, n, n, n) and np.isfinite(eri).all(), "Invalid ERI")
    for ax in [(1, 0, 2, 3), (0, 1, 3, 2), (2, 3, 0, 1)]:
        need(np.max(abs(eri - eri.transpose(ax))) < 1e-10, "ERI symmetry")
    need(np.linalg.eigvalsh(eri.reshape(n * n, n * n))[0] > -1e-10, "Coulomb positivity")
    need(np.linalg.eigvalsh(B)[0] >= -1e-10, "Penalty positivity")
    occ, v = np.linalg.eigh(D)
    need(
        occ[0] > -1e-10 and occ[-1] < 2 + 1e-10 and abs(D.trace() - N) < 1e-9,
        "Upper density or Pauli constraint",
    )
    eye = np.eye(n)
    J = coulomb(eri, R)
    g = h + J + B
    # Direct double indexing (p,r ; q,s) in the audit.
    T = (
        np.einsum("pq,rs->prqs", g, eye)
        + np.einsum("pq,rs->prqs", eye, g)
        - eri.transpose(0, 2, 1, 3)
    ).reshape(n * n, n * n)
    t, a = np.linalg.eigh(T)
    lower = enuc + N * t[0] / 2 - 2 * B.trace() - np.sum(R * J) / 2

    def value(x, root):
        return (
            enuc
            + np.sum(h * x)
            + np.einsum("pqrs,pq,rs", eri, x, x) / 2
            - np.einsum("pqrs,pr,qs", eri, root, root) / 2
        )

    X = (v * np.sqrt(np.maximum(occ, 0))) @ v.T
    need(np.linalg.norm(X @ X - D) < 1e-9, "Density root")
    upper = value(D, X)
    rhf = value(2 * eye[:, : N // 2] @ eye[: N // 2], np.sqrt(2) * eye[:, : N // 2] @ eye[: N // 2])
    residual = np.linalg.norm(T @ a[:, 0] - t[0] * a[:, 0])
    need(
        residual < 1e-9 and upper >= lower - 1e-9 and lower <= rhf + 1e-9, "Pair residual or bound"
    )
    gap = float((upper - lower + 2 * GUARD) * EV)
    return dict(
        lower_ha=float(lower - GUARD),
        upper_ha=float(upper + GUARD),
        width_mev=gap * 1000,
        usable=bool(gap < 0.001),
        determinant_ha=float(rhf),
        pair_residual=float(residual),
    )
