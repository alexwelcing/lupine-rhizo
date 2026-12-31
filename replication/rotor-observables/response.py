"""At one doublet, enrich the two-mode projection by four displacement responses."""

import numpy as np
from carbon import LEFT, RIGHT
from pencil import ROOT, full, require, save, split
from predict import DM
from reduction import placements
from scipy.linalg import eigh, eigvalsh
from scipy.optimize import brentq, minimize_scalar

MODELS = ["primary", "gfn1_a"]


def minimum(gap, size):
    grid = np.linspace(LEFT, RIGHT, size)
    y = [gap(t) for t in grid]
    options = [(y[0], LEFT), (y[-1], RIGHT)]
    for i in range(1, size - 1):
        if y[i] <= min(y[i - 1], y[i + 1]):
            v = minimize_scalar(
                gap, bounds=(grid[i - 1], grid[i + 1]), method="bounded", options={"xatol": 1e-12}
            )
            require(v.success, "local fit")
            options.append((v.fun, float(v.x)))
    g, t = min(options)
    return {"gap": g, "t": t, "boundary": t in (LEFT, RIGHT)}


def refined(gap):
    c = minimum(gap, 221)
    f = minimum(gap, 441)
    require(abs(c["gap"] - f["gap"]) < 1e-6, "grid effect")
    return f


def forecast(model):
    blocks = split(model)[0]
    a, b = [m / 1e6 for m in placements("paired")]
    dt = b - a

    def difference(t):
        m = np.diag((a + t * dt)[:39])
        v = [eigvalsh(k, m, subset_by_index=[14, 14])[0] for k in blocks]
        return v[0] - v[1]

    t0 = brentq(difference, LEFT, RIGHT, xtol=1e-14)
    m = a + t0 * dt
    k = full(blocks)
    lam, vec = eigh(k, np.diag(m))
    center = lam[28:30].mean()
    require(
        abs(lam[28] - lam[29]) < 1e-5 and min(lam[30] - center, center - lam[27]) > 1, "isolation"
    )
    double = vec[:, 28:30]
    deriv = double.T @ (dt[:, None] * double)
    _, rotate = eigh(deriv)
    double = double @ rotate
    keep = np.r_[0:28, 30:78]
    remote = vec[:, keep]

    def correction(delta):
        coeffs = remote.T @ (delta[:, None] * double)
        return remote @ ((center / (lam[keep] - center))[:, None] * coeffs)

    def project(basis, tag):
        reduced = basis.T @ k @ basis
        slopes = basis.T @ (dt[:, None] * basis)
        offset = basis.T @ (tag[:, None] * basis)
        vals = eigvalsh(reduced)
        ranks = np.sort(np.argsort(abs(vals - center))[:2])
        lo, hi = ranks
        require(hi == lo + 1 and abs(vals[ranks] - center).max() < 1e-5, "projection")

        def gap(t):
            metric = np.eye(len(reduced)) + (t - t0) * slopes + offset
            v = np.sqrt(eigvalsh(reduced, metric)[ranks])
            return float(v[1] - v[0])

        return refined(gap)

    sites = []
    for i in range(6):
        tag = np.zeros(len(m))
        tag[3 * i : 3 * i + 3] = DM
        cand = np.column_stack([double, correction(dt), correction(tag)]) * np.sqrt(m)[:, None]
        require(np.linalg.matrix_rank(cand) == 6, "dependent response")
        basis = np.linalg.qr(cand)[0] / np.sqrt(m)[:, None]
        linear = np.sqrt(center) * abs(double[:, 0] @ (tag * double[:, 1]))
        sites.append(
            {"site": i, "linear": linear, "two": project(double, tag), "six": project(basis, tag)}
        )
    return {"center": t0, "nu": np.sqrt(center), "sites": sites}


if __name__ == "__main__":
    save(ROOT / "response.json", {name: forecast(name) for name in MODELS})
