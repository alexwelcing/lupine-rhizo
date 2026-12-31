# ruff: noqa: E402
"""Translation-resolved spectra on periodic 12 by 12 hBN disorder samples."""

import hashlib
import json
import os
import sys
from pathlib import Path

for v in [
    "OPENBLAS_NUM_THREADS",
    "OMP_NUM_THREADS",
    "MKL_NUM_THREADS",
    "BLIS_NUM_THREADS",
]:
    os.environ[v] = "1"

ROOT = Path(__file__).resolve().parent
SOURCE = Path(os.environ.get("HBN_ROOT", ROOT.parents[1] / "hbn"))
sys.path.insert(0, str(SOURCE))

import numpy as np
from lattice import (
    D3,  # noqa: F401
    encode,
    mask,
    masses,
    matrices,
    perm,
    require,
)

PAIRS = {"A": (507, 2034), "B": (5100, 37230)}
MODELS = ("tersoff", "extep")
REGIMES = ("ordered", "swap_1", "swap_4", "swap_9", "mosaic")
WIDTHS = (4, 8, 16)
SAMPLES = 20
ID = np.eye(2, dtype=int)
SITE = np.indices((12, 12))
REDUCED = ((SITE[0] % 4) * 4 + SITE[1] % 4).ravel()
ROWS = np.concatenate([(s * 32 + 2 * REDUCED[:, None] + np.arange(2)).ravel() for s in range(2)])
P = np.eye(64)[ROWS] / 3
ORDER = ROWS.argsort()
GENERATORS = [perm(12, ID, d) for d in ((4, 0), (0, 4))]
PERMS = [
    np.concatenate([((g + 144 * s)[:, None] * 2 + np.arange(2)).ravel() for s in (0, 1)])
    for g in GENERATORS
]


def repeated(code):
    return mask(code)[REDUCED]


def draw(code, condition, i):
    rng = np.random.Generator(
        np.random.PCG64([710313, code, (*REGIMES, "random").index(condition), i])
    )
    x = repeated(code)
    if condition.startswith("swap_"):
        for a in (0, 1):
            pos = rng.choice(np.flatnonzero(repeated(code) == a), int(condition[5:]), replace=False)
            x[pos] = 1 - a
    elif condition == "mosaic":
        for r, c in np.ndindex(3, 3):
            x.reshape(12, 12)[4 * r : 4 * r + 4, 4 * c : 4 * c + 4] = np.roll(
                mask(code).reshape(4, 4), rng.integers(0, 4, 2), axis=(0, 1)
            )
    elif condition == "random":
        x[:] = 0
        x[rng.choice(144, 72, replace=False)] = 1
    elif condition != "ordered":
        raise ValueError("unknown condition")
    require(x.shape == (144,) and x.sum() == 72, "composition")
    return x


def force_residual(k):
    return float(max(np.max(abs(k[t[:, None], t] - k)) for t in PERMS))


def periodic(x):
    return all(np.array_equal(x[g], x) for g in GENERATORS)


def guard(k, x):
    require(periodic(x) and force_residual(k) < 1e-5, "incompatible repetition")


def measured(k, m):
    z = np.sqrt(1e6 / m)
    a = k * z[:, None] * z
    lam, u = np.linalg.eigh(a)
    require(abs(lam[:2]).max() < 1e-3 and lam[2] > 1, "translations")
    w = np.sqrt(np.maximum(lam, 0))
    w[:2] = 0.0
    return a, w, u


def projection(a, u):
    # Reorder coordinates by their 4 by 4 residue, then reduce nine copies.
    p = u[ORDER].reshape(64, 9, 576).sum(1) / 3
    weights = (p * p).sum(0)
    require(abs(weights.sum() - 64) < 1e-9 and weights.max() < 1 + 1e-9, "dimension")
    dp = a[:, ORDER].reshape(576, 64, 9).sum(2) / 3
    leak = np.linalg.norm(dp - P @ (P.T @ dp)) / np.linalg.norm(dp)
    return weights / 64, float(leak)


def spectra(k, x):
    a, w, u = measured(k, masses(encode(x), 12))
    weights, leak = projection(a, u)
    return w, weights, leak


def product(delta, width):
    # L2 inner product of two equal-FWHM, unit-area Cauchy densities.
    return width / (np.pi * (delta**2 + width**2))


class Templates:
    def __init__(self, k, codes):
        w = np.array([measured(k, masses(c))[1] for c in codes])
        self.w = w.ravel()
        self.delta = np.repeat([1.0, -1.0], 64) / 64
        self.mid = np.ones(128) / 128
        self.norm = {}
        self.bias = {}
        for width in WIDTHS:
            v = product(self.w[:, None] - self.w, width) @ self.delta
            self.norm[width] = float(self.delta @ v)
            self.bias[width] = float(self.mid @ v)
            require(self.norm[width] > 1e-12, "indistinguishable templates")

    def apply(self, w, y):
        d = w[:, None] - self.w
        return np.array(
            [
                float((y @ product(d, lw) @ self.delta - self.bias[lw]) / self.norm[lw])
                for lw in WIDTHS
            ]
        )


def sample(k, x, t):
    w, y, leak = spectra(k, x)
    score = t.apply(w, y)
    if periodic(x):
        guard(k, x)
        require(leak < 1e-10, "periodic coupling")
    else:
        require(leak > 1e-10, "missing coupling")
    return {
        "mask": format(encode(x), "036x"),
        "periodic": periodic(x),
        "leak": leak,
        "score": score.tolist(),
    }


def summary(left, right):
    a, b = [np.array([r["score"] for r in group]) for group in [left, right]]
    compare = a[:, None, :] - b[None, :, :]
    correct = np.concatenate([a, -b], axis=0)
    se = (
        np.sqrt(a.var(axis=0, ddof=1) / len(a) + b.var(axis=0, ddof=1) / len(b))
        if len(a) > 1
        else np.zeros(3)
    )
    return {
        "mean1": a.mean(0).tolist(),
        "mean2": b.mean(0).tolist(),
        "mean_difference": (a.mean(0) - b.mean(0)).tolist(),
        "standard_error": se.tolist(),
        "classification": (0.5 + np.sign(correct).mean(0) * 0.5).tolist(),
        "auc": (0.5 + np.sign(compare).mean((0, 1)) * 0.5).tolist(),
        "leak_mean": float(np.mean([r["leak"] for r in left + right])),
        "rejected": sum(not r["periodic"] for r in left + right),
    }


def evaluate(model):
    k = matrices(model + "_12")[0]
    small = matrices(model)[0]
    residual = float(abs(k @ P - P @ small).max())
    require(residual < 1e-2 and force_residual(k) < 1e-5, "stiffness")
    null = []
    for i in range(SAMPLES):
        x = draw(0, "random", i)
        null.append((x, *spectra(k, x)))
    out = {"folding_residual": residual, "force_residual": force_residual(k)}
    for pair, codes in PAIRS.items():
        t = Templates(small, codes)
        rows = {
            "norm_squared": t.norm,
            "null": [
                {
                    "mask": format(encode(x), "036x"),
                    "leak": d,
                    "score": t.apply(w, y).tolist(),
                }
                for x, w, y, d in null
            ],
        }
        for cond in REGIMES:
            groups = [
                [sample(k, draw(c, cond, i), t) for i in range(1 if cond == "ordered" else SAMPLES)]
                for c in codes
            ]
            if cond == "ordered":
                for group, sign in zip(groups, [1, -1], strict=True):
                    require(
                        np.max(abs(np.array(group[0]["score"]) - 0.5 * sign)) < 1e-5,
                        "ordered template",
                    )
            rows[cond] = {"groups": groups, "stats": summary(*groups)}
        out[pair] = rows
    return out


def digest():
    return {
        p.name: hashlib.sha256(p.read_bytes()).hexdigest()
        for p in [
            ROOT / "DESIGN.md",
            SOURCE / "lattice.py",
            *[SOURCE / "data" / (m + suffix + ".npz") for m in MODELS for suffix in ("", "_12")],
        ]
    }


def report():
    return {
        "sources": digest(),
        "widths": WIDTHS,
        "models": {m: evaluate(m) for m in MODELS},
    }


if __name__ == "__main__":
    print(json.dumps(report(), allow_nan=False, indent=2))
