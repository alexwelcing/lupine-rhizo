"""Fixed Born–Oppenheimer force constants and mass-dependent vibrational pencils."""

import json
from pathlib import Path

import numpy as np
from scipy.linalg import eigvalsh

ROOT = Path(__file__).resolve().parent
DATA = ROOT / "inputs"
HYDROGEN = (6, 7, 8, 9, 11, 12)
PROTIUM = 1007825
DEUTERIUM = 2014102
LIGHT_N = 14003074
HEAVY_N = 15000109
# Stiffness units are u (cm^-1)^2 after conversion from eV/angstrom^2.
CONV = 1.602176634e-19 / (1e-20 * 1.66053906660e-27 * (2 * np.pi * 29979245800) ** 2)
SIGNS = np.tile([-1.0, -1.0, 1.0], 13)
EXCHANGE = np.kron([[0, 1], [1, 0]], np.diag(SIGNS))
BASE = np.array([12000000] * 6 + [PROTIUM] * 4 + [LIGHT_N, PROTIUM, PROTIUM], dtype=np.int64)


def require(ok, msg):
    if not ok:
        raise ValueError(msg)


def save(path, data):
    path.write_text(json.dumps(data, indent=2, allow_nan=False, ensure_ascii=False) + "\n")


def mass(sites=()):
    m = BASE.copy()
    for j in sites:
        require(j in HYDROGEN, "not a hydrogen")
        m[j] = DEUTERIUM
    return np.repeat(m, 3)


def read(name):
    with np.load(DATA / (name + ".npz"), allow_pickle=False) as f:
        return f["x"], f["grad"], float(f["h"])


def split(name):
    x, g, h = read(name)
    require(g.shape == (156, 78) and h > 0 and np.isfinite(g).all(), "bad stencil")
    require(abs(x.ravel() - EXCHANGE @ x.ravel()).max() < 1e-10, "geometry violates C2")
    raw = (g[::2] - g[1::2]).T / (2 * h)
    sym = (raw + raw.T) / 2
    rot = np.column_stack([np.cross(e, x - x.mean(0)).ravel() for e in np.eye(3)])
    rigid = np.column_stack((np.tile(np.eye(3), (26, 1)), rot))
    basis = np.linalg.qr(rigid)[0]
    proj = np.eye(78) - basis @ basis.T
    clean = proj @ sym @ proj
    equiv = (clean + EXCHANGE @ clean @ EXCHANGE) / 2
    # The unnormalised embeddings (I, ±S) have Gram matrix 2I.
    a, b = equiv[:39, :39], equiv[:39, 39:] * SIGNS
    blocks = np.stack([a + b, a - b])
    blocks = (blocks + blocks.transpose(0, 2, 1)) / 2
    info = {
        "raw_skew_max": float(abs(raw - raw.T).max()),
        "rigid_change_max": float(abs(clean - sym).max()),
        "parity_change_max": float(abs(clean - equiv).max()),
    }
    return blocks * CONV, clean * CONV, info


def spectrum(mat, m):
    # Matrices use u (cm^-1)^2. Masses are stored in micro-u.
    vals = eigvalsh(mat, np.diag(m / 1e6), driver="gvd")
    return np.sqrt(np.maximum(vals, 0.0))


def sectors(blocks, m):
    return np.array([spectrum(b, m) for b in blocks])


def full(blocks):
    a, b = (blocks[0] + blocks[1]) / 2, (blocks[0] - blocks[1]) / 2
    s = np.diag(SIGNS)
    return np.block([[a, b @ s], [s @ b, s @ a @ s]])


def endpoint(blocks, j, q):
    v = sectors(blocks, mass([j]))
    return {"site": int(j), "counts": (v < q).sum(1).tolist(), "margin": float(abs(v - q).min())}
