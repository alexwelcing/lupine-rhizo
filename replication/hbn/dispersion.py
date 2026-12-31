"""Reconstruct a 4x4 Born-von Karman supercell from Quantum ESPRESSO q stars."""

from pathlib import Path

import numpy as np
from lattice import CONV, D3, ROOT, clean, perm, require

BOHR = 0.529177210903
RY = 13.605693122994
PRIMITIVE = np.array([[1.0, -0.5], [0, np.sqrt(3) / 2]])


def stars(folder):
    grid = {}
    for j in range(1, 5):
        raw = Path(folder, f"sheet.dyn{j}").read_text()
        lines = raw.splitlines()
        for n, line in enumerate(lines):
            if "Dynamical  Matrix in cartesian axes" not in line:
                continue
            q = np.fromstring(lines[n + 2].split("(")[1].split(")")[0], sep=" ")
            require(len(q) == 3 and q[2] == 0, "q vector")
            uv = 4 * PRIMITIVE.T @ q[:2]
            require(abs(uv - np.rint(uv)).max() < 1e-7, "noncommensurate")
            ij = tuple(np.rint(uv).astype(int) % 4)
            require(ij not in grid, "duplicate q")
            k = np.empty((6, 6), dtype=complex)
            for i in range(4):
                start = n + 4 + i * 4
                a, b = map(int, lines[start].split())
                require((a - 1, b - 1) == divmod(i, 2), "index order")
                block = np.array(
                    [list(map(float, t.split())) for t in lines[start + 1 : start + 4]]
                )
                k[3 * (a - 1) : 3 * a, 3 * (b - 1) : 3 * b] = block[:, ::2] + 1j * block[:, 1::2]
            require(abs(k - k.T.conj()).max() < 1e-6, "non-Hermitian")
            ii = [0, 1, 3, 4]
            require(abs(k[ii, :][:, [2, 5]]).max() < 1e-7, "z coupling")
            grid[ij] = k[np.ix_(ii, ii)] * RY / BOHR**2
    require(len(grid) == 16, "missing q")
    return grid


def symmetry_residual(k):
    res = []
    for r in D3:
        rot = PRIMITIVE @ r @ np.linalg.inv(PRIMITIVE)
        index = np.r_[perm(4, r), 16 + perm(4, r, sub=1)]
        op = np.kron(np.eye(32)[:, index], rot)
        res.append(float(abs(op.T @ k @ op - k).max()))
    return max(res)


def cartesian(grid, sign=1):
    ij = np.indices((4, 4)).reshape(2, 16).T
    k = np.zeros((2, 16, 2, 2, 16, 2), dtype=complex)
    for u, v in grid:
        phase = np.exp(2j * np.pi * sign * (ij @ np.array([u, v])) / 4)
        k += np.einsum("i,j,abcd->aibcjd", phase, phase.conj(), grid[u, v].reshape(2, 2, 2, 2)) / 16
    require(abs(k.imag).max() < 1e-6, "incomplete conjugate stars")
    return k.real.reshape(64, 64)


def build(model):
    g = stars(ROOT / "qe" / model)
    k = cartesian(g)
    symmetry = symmetry_residual(k)
    wrong_sign = symmetry_residual(cartesian(g, -1))
    require(symmetry < 1e-4 and wrong_sign > 0.1, "phase convention")
    # Character-by-character check without using a real-space force sum.
    stack = np.sort(np.concatenate([np.linalg.eigvalsh(m) for m in g.values()]))
    err = float(abs(stack - np.linalg.eigvalsh(k)).max())
    require(err < 1e-6, "Fourier mismatch")
    m = np.repeat([10.81, 14.0067], 2)
    vec = 1 / np.sqrt(m)
    squared = np.linalg.eigvalsh(g[0, 0] * vec[:, None] * vec) * CONV
    raw = np.sign(squared) * np.sqrt(abs(squared))
    return clean(
        k,
        4,
        {
            "model": model,
            "raw_gamma_cm": raw.tolist(),
            "point_symmetry": symmetry,
            "wrong_sign_residual": wrong_sign,
            "fourier_check": err,
        },
    )
