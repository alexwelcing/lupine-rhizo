"""Mirror-aware endpoint reductions, full-path challenges, and character folding."""

from fractions import Fraction

import numpy as np
from choose import select
from exact import sector
from lattice import (
    CONV,
    bases,
    check_symmetry,
    freq,
    masses,
    matrices,
    read,
    reflection,
    require,
    save,
    split,
)
from moments import integer_model
from scipy.optimize import brentq, minimize_scalar


def choice():
    return read("selection.json")["search"]["distinct"]["choice"]


def contacts(name):
    z, error = integer_model(name)
    a, b = map(masses, choice()["codes"])
    out = []
    for v in bases():
        m0, m1 = [(v * v).T @ m for m in (a, b)]
        out.append(sector(v.T @ z @ v, m0, m1, choice()["threshold"]))
    return out


def transfer(name):
    k, meta = matrices(name)
    c = choice()
    a, b = map(masses, c["codes"])
    w = np.array([split(k, m) for m in (a, b)])
    u = c["threshold"]
    clear = float(np.min(abs(w - u)))
    counts = (w < u).sum(2)
    changes = counts[1] - counts[0]
    grid = np.arange(25, 1651)
    dif = np.asarray([[np.searchsorted(g, grid) for g in row] for row in w])
    dif = dif[1] - dif[0]
    js = np.flatnonzero(
        (dif.sum(0) == 0) & (dif[0] != 0) & (np.min(abs(w.ravel()[:, None] - grid), axis=0) > 1e-7)
    )
    rank = 16

    def at(t):
        return split(k, a * (1 - t) + b * t)[:, rank]

    def difference(t):
        x, y = at(t)
        return float(x - y)

    roots = []
    if difference(0) * difference(1) < 0:
        x = brentq(difference, 0, 1, xtol=1e-13)
        nu = float(at(x).mean())
        full = freq(k, a * (1 - x) + b * x)
        ix = np.sort(np.argsort(abs(full - nu))[:2])
        require(max(abs(full[ix] - nu)) < 1e-6, "missing crossing")
        roots.append(
            {
                "t": x,
                "frequency": nu,
                "ranks": (ix + 1).tolist(),
                "full_gap": float(np.ptp(full[ix])),
            }
        )
    for t in [0, 0.3, 0.5, 1]:
        m = a * (1 - t) + b * t
        require(
            abs(freq(k, m)[2:] - np.sort(split(k, m).ravel())[2:]).max() < 1e-6, "direct mismatch"
        )
    summary = {
        "meta": meta,
        "counts": counts.tolist(),
        "clearance": clear,
        "rank17": w[:, :, rank].tolist(),
        "frozen_pass": bool(clear > 0.05 and np.array_equal(changes, [1, -1])),
        "rank17_reversal": roots,
        "other_hits_inclusive": grid[js].tolist(),
    }
    if not name.endswith("_half"):
        exact = contacts(name)
        for i, v in enumerate(exact):
            require(
                [e["negative"] for e in v["endpoints"]] == counts[:, i].tolist(), "integer count"
            )
            for lo, hi in v["isolating_intervals"]:
                require(Fraction(hi) - Fraction(lo) <= Fraction(1, 2**32), "enclosure")
        summary["integer_check"] = exact
        search = select(name)
        summary["screen"] = search["search"]
    return summary


def folding(name):
    k = matrices(name)[0]
    k8 = matrices(name + "_8")[0]
    # Character 1 under translations by four sites. Four replicas, column norm one.
    ids = [
        sub * 32 + 2 * ((i % 4) * 4 + (j % 4)) + axis for sub, i, j, axis in np.ndindex(2, 8, 8, 2)
    ]
    p = np.eye(64)[ids] / 2
    residual = float(np.max(abs(k8 @ p - p @ k)))
    require(residual < 0.01, "inconsistent folded Hessian")
    errors = []
    counts = []
    for code in choice()["codes"]:
        m = masses(code)
        m8 = m[ids]
        ref = freq(k, m)
        large = freq(k8, m8)
        errors.append(float(abs(large[:, None] - ref[None, 2:]).min(0).max()))
        counts.append(int((large < choice()["threshold"]).sum()))
    require(max(errors) < 1e-5, "frequency folding")
    return {"full_8_counts": counts, "error_cm": errors, "embedding_residual": residual}


def broken(name, kind):
    k = matrices(name)[0]
    a, b = [masses(x) for x in choice()["codes"]]
    if kind == "bond":
        # Vertical B7–N7 spring plus its implicit periodic images.
        z = np.zeros(len(k))
        z[15], z[47] = 1, -1
        k += 2 * CONV * np.outer(z, z)
    elif kind == "mass":
        for m in [a, b]:
            require(m[6] != m[14], "exchange requires unlike sites")
            m[[6, 7, 14, 15]] = m[[14, 15, 6, 7]]
    else:
        raise ValueError(kind)
    require(not check_symmetry(k, a) and not check_symmetry(k, b), "missed violation")
    return k, a, b


def stress(name, kind):
    k, a, b = broken(name, kind)
    q = choice()["threshold"]
    r = reflection()
    restored = (k + r @ k @ r) / 2
    ma, mb = [(m + abs(r) @ m) / 2 for m in [a, b]]

    def scan(mat, left, right):
        def spectrum(t):
            return freq(mat, left * (1 - t) + right * t)

        def gap(t):
            return float(np.ptp(spectrum(t)[32:34]))

        ts = np.linspace(0, 1, 1001)
        values = np.array([spectrum(t) for t in ts])
        diffs = values[:, 33] - values[:, 32]
        candidates = [(gap(t), t) for t in [0.0, 1.0]]
        for i in np.flatnonzero((diffs[1:-1] < diffs[:-2]) & (diffs[1:-1] <= diffs[2:])) + 1:
            res = minimize_scalar(
                gap, bounds=(ts[i - 1], ts[i + 1]), method="bounded", options={"xatol": 1e-12}
            )
            require(res.success, "local minimum")
            candidates.append((res.fun, res.x))
        return (values < q).sum(1), list(min(candidates))

    real, x = scan(k, a, b)
    fake, y = scan(restored, ma, mb)
    return {
        "blocked": True,
        "wrong_counts": int((real != fake).sum()),
        "grid": 1001,
        "coupled_gap_t": x,
        "forced_gap_t": y,
    }


def main(models):
    return {
        name: {
            "transfer": transfer(name),
            **(
                {
                    "folding": folding(name),
                    "half": transfer(name + "_half"),
                    "mass": stress(name, "mass"),
                    "bond": stress(name, "bond"),
                }
                if name in ("tersoff", "extep")
                else {}
            ),
        }
        for name in models
    }


if __name__ == "__main__":
    save("paths.json", main(["tersoff", "extep", "pbe", "coarse", "fine"]))
