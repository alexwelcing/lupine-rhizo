"""Test the frozen forecast by solving the coupled 78-dimensional systems."""

import json

import numpy as np
from pencil import ROOT, full, require, save, split
from predict import DM
from reduction import placements
from scipy.linalg import eigvalsh
from scipy.optimize import brentq, minimize_scalar
from scipy.stats import spearmanr

LEFT, RIGHT = 0.08, 0.30


def check():
    expected = json.loads((ROOT / "prediction.json").read_text())["sites"]
    blocks = split("primary")[0]
    k = full(blocks)
    a, b = [m / 1e6 for m in placements("paired")]

    def search(site, scale, size):
        base = a.copy()
        base[3 * site : 3 * site + 3] += DM * scale

        def window(t):
            r = (base + t * (b - a)) ** (-0.5)
            return np.sqrt(eigvalsh(k * r[:, None] * r, subset_by_index=[27, 30]))

        def gap(t):
            w = window(t)
            return float(w[2] - w[1])

        ts = np.linspace(LEFT, RIGHT, size)
        vals = np.array([gap(t) for t in ts])
        cand = [(gap(t), t) for t in [LEFT, RIGHT]]
        for j in range(1, size - 1):
            if vals[j] <= min(vals[j - 1], vals[j + 1]):
                v = minimize_scalar(
                    gap, bounds=(ts[j - 1], ts[j + 1]), method="bounded", options={"xatol": 1e-13}
                )
                require(v.success, "local fit")
                cand.append((v.fun, float(v.x)))
        delta, t = min(cand)
        w = window(t)
        return {
            "t": t,
            "gap": delta,
            "neighbor": min(w[1] - w[0], w[3] - w[2]),
            "boundary": t in (LEFT, RIGHT),
            "sampled_minima": len(cand) - 2,
        }

    def restore(i):
        def diff(t):
            m = (a + t * (b - a))[:39].copy()
            m[3 * i : 3 * i + 3] += DM
            f = [np.sqrt(eigvalsh(mat, np.diag(m), subset_by_index=[14, 14])[0]) for mat in blocks]
            return float(f[0] - f[1])

        roots = []
        ts = np.linspace(LEFT, RIGHT, 441)
        y = [diff(t) for t in ts]
        for j in range(len(y) - 1):
            if y[j] * y[j + 1] <= 0:
                roots.append(brentq(diff, ts[j], ts[j + 1]))
        return roots

    rows = []
    for i, forecast in enumerate(expected):
        require(i == forecast["site"], "site order")
        small, true = [search(i, s, 441) for s in (0.001, 1.0)]
        peer = search(i + 13, 1, 441)
        for trial, site, scale in [(true, i, 1), (small, i, 0.001), (peer, i + 13, 1)]:
            require(abs(search(site, scale, 221)["gap"] - trial["gap"]) < 1e-6, "grid effect")
        require(abs(peer["gap"] - true["gap"]) < 1e-6, "exchange failure")
        linear = forecast["gap"] * 0.001
        error = abs(small["gap"] - linear)
        rows.append(
            {
                "site": i,
                "small": small,
                "small_relative_error": error / linear if linear else None,
                "limit_pass": bool(error <= (0.01 * linear if linear else 1e-6)),
                "full": true,
                "partner": peer,
                "paired_roots": restore(i),
            }
        )
    measured = np.array([r["full"]["gap"] for r in rows])

    def score(key):
        f = np.array([d[key] for d in expected])
        return {
            "mae": float(np.mean(abs(f - measured))),
            "rho": float(spearmanr(f, measured).statistic),
            "largest": int(np.argmax(f)),
        }

    dot, norm = score("gap"), score("motion")
    top = int(np.argmax(measured))
    return {
        "rows": rows,
        "directional": dot,
        "motion": norm,
        "largest": top,
        "finite_pass": dot["largest"] == top and dot["mae"] < norm["mae"],
    }


if __name__ == "__main__":
    results = check()
    save(ROOT / "carbon.json", results)
    print(results)
