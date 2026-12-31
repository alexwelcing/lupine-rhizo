"""In-plane Born–Oppenheimer force matrix, site symmetries and isotope masks."""

import json
from functools import lru_cache
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parent
DATA = ROOT / "data"
EV = 1.602176634e-19
AMU = 1.6605390666e-27
C = 29979245800
CONV = EV / (1.0e-20 * AMU * (2 * np.pi * C) ** 2)
B10, B11, N = 10012937, 11009305, 14006700  # micro-u, masses rounded here
D3 = []
ROT = np.array([[0, -1], [1, -1]])
MIR = np.array([[-1, 1], [0, 1]])
for power in range(3):
    for s in [np.eye(2, dtype=int), MIR]:
        D3.append(np.linalg.matrix_power(ROT, power) @ s)


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def save(name, obj):
    (ROOT / name).write_text(json.dumps(obj, indent=2, allow_nan=False, ensure_ascii=False) + "\n")


def read(name):
    return json.loads((ROOT / name).read_text())


def perm(n, mat=MIR, offset=(0, 0), sub=0):
    sites = np.indices((n, n)).reshape(2, -1)
    extra = (mat - np.eye(2, dtype=int)) @ np.array([1, 2]) * sub
    require(not (extra % 3).any(), "not a species-preserving operation")
    xy = (mat @ sites + (extra // 3 + offset)[:, None]) % n
    return xy[0] * n + xy[1]


def mask(code, n=4):
    return np.array([(code >> i) & 1 for i in range(n * n)], dtype=np.int64)


def encode(v):
    return sum(int(k) << i for i, k in enumerate(v))


def masses(code, n=4):
    return np.repeat(np.r_[B10 + (B11 - B10) * mask(code, n), np.full(n * n, N)], 2)


def pairs(code, n=4):
    v = mask(code, n).reshape(n, n)
    return tuple(int((v * np.roll(v, (i, j), (0, 1))).sum()) for i, j in np.ndindex(n, n))


@lru_cache
def ops(n):
    return np.array([perm(n, R, t) for R in D3 for t in np.ndindex(n, n)])


def canonical(code, n=4):
    return int((mask(code, n)[ops(n)] @ (1 << np.arange(n * n))).min())


@lru_cache
def reflection(n=4):
    mapping = np.concatenate([perm(n, sub=i) + i * n * n for i in [0, 1]])
    r = np.kron(np.eye(2 * n * n, dtype=int)[mapping], np.diag([-1, 1]))
    require(np.array_equal(r, r.T) and np.trace(r) == 0, "mirror")
    return r


@lru_cache
def bases(n=4):
    r = reflection(n)
    idx = np.argmax(abs(r), axis=0)
    # Unnormalized disjoint integer columns. Fixed sites carry only one sign per axis.
    out = []
    for p in [1, -1]:
        gen = np.eye(len(r), dtype=int) + p * r
        z = gen[:, (idx > np.arange(len(r))) | (np.diag(r) == p)]
        z //= abs(z).max(0)
        require(z.shape[1] == 2 * n * n and np.array_equal(r @ z, p * z), "basis")
        out.append(z)
    return tuple(out)


def matrices(model="tersoff"):
    if model in ("pbe", "coarse", "fine", "strain"):
        from dispersion import build

        return build(model)
    with np.load(DATA / (model + ".npz"), allow_pickle=False) as d:
        n = int(d["n"])
        h = float(d["h"])
        f = d["forces"]
        require(abs(d["base"]).max() < 1e-8 and abs(f[:, :, 2]).max() < 1e-7, "sheet forces")
        k = -(f[::2, :, :2] - f[1::2, :, :2]).reshape(len(f) // 2, -1).T / (2 * h)
        meta = {
            "model": str(d["model"]),
            "h": h,
            "stress_bar": float(d["pxx_bar"]),
            "potential_hash": str(d["potential"]),
        }
    if k.shape[1] == 4:
        # Rebuild remaining columns by translation of the two measured origins.
        x = k.reshape(2, n, n, 2, 2, 2)
        k = np.stack([np.roll(x, (i, j), (1, 2)) for i, j in np.ndindex(n, n)], axis=4)
        k = k.transpose(0, 1, 2, 3, 5, 4, 6).reshape(4 * n * n, -1)
    return clean(k, n, meta)


def clean(k, n, meta):
    r = reflection(n)
    trans = np.tile(np.eye(2), (2 * n * n, 1))
    proj = np.eye(len(k)) - trans @ trans.T / (2 * n * n)
    sym = proj @ ((k + k.T) / 2) @ proj
    avg = (sym + r @ sym @ r) / 2
    meta.update(
        skew=float(abs(k - k.T).max()),
        acoustic=float(abs(k @ trans).max()),
        mirror_fix=float(abs(sym - avg).max()),
        total_change=float(abs(k - avg).max()),
    )
    require(np.isfinite(avg).all(), "invalid Hessian")
    return (avg + avg.T) / 2 * CONV, meta


def check_symmetry(k, m, n=4):
    r = reflection(n)
    return np.array_equal(abs(r) @ m, m) and np.allclose(r @ k, k @ r, atol=1e-7, rtol=0)


def freq(k, m):
    u = np.sqrt(1e6 / m)
    w = np.linalg.eigvalsh(k * u[:, None] * u)
    require(w.min() > -1.0e-3, "negative in-plane frequency squared")
    return np.sqrt(np.maximum(0, w))


def split(k, m, n=4):
    require(check_symmetry(k, m, n), "incompatible mirror")
    return np.array([freq(z.T @ k @ z, (z * z).T @ m) for z in bases(n)])
