"""Independent dense checks, branch exchange, asymmetry controls and zero-point sums."""

import json
from fractions import Fraction
from itertools import product

import numpy as np
from pencil import (
    BASE,
    CONV,
    DATA,
    HYDROGEN,
    ROOT,
    endpoint,
    full,
    mass,
    read,
    require,
    save,
    sectors,
    spectrum,
    split,
)
from reduction import Q, parity_ok, placements
from scipy.optimize import brentq, minimize_scalar

# CODATA-defined h, c and N_A, including 1/2 for zero point.
HALF_HC = 0.5 * 6.62607015e-34 * 29979245800 * 6.02214076e23 / 4184.0


def independent(name, m):
    # Separate full calculation from the stencil using a COM frame, SVD and
    # a mass-weighted orthogonal complement. No parity averaging.
    x, tape, h = read(name)
    g = (tape[::2] - tape[1::2]).T / (2 * h)
    weights = m.reshape(-1, 3)[:, 0] / 1e6
    r = x - np.average(x, weights=weights, axis=0)
    d = np.vstack(
        [np.tile(v, len(x)) for v in np.eye(3)] + [np.cross(r, v).ravel() for v in np.eye(3)]
    )
    root = np.sqrt(m / 1e6)
    # For comparison use the same Cartesian rigid-nullspace convention.
    # Recover it independently as a null basis of the six constraint rows.
    basis = np.linalg.svd(d, full_matrices=True)[2][6:].T
    compact = basis.T @ ((g + g.T) / 2) @ basis
    physical = (basis / root[:, None]) @ compact @ (basis / root[:, None]).T
    v = np.linalg.eigvalsh(physical) * CONV
    require(abs(v[:6]).max() < 0.001 and v[6] > 0.001, "six rigid and 72 positive modes required")
    return np.sqrt(v[6:])


def transfer(name):
    blocks, clean, meta = split(name)
    m0, m1 = mass([6]), mass([7])

    def at(t):
        return m0 * (1 - t) + m1 * t

    def pair(t):
        return sectors(blocks, at(t))[:, 14]

    ends = [endpoint(blocks, i, Q) for i in (6, 7)]
    diff = np.subtract(ends[1]["counts"], ends[0]["counts"])
    err = 0.0
    for t in (0.0, 0.5, 1.0):
        m = at(t)
        dense = independent(name, np.tile(m, 2))
        fast = np.sort(sectors(blocks, m).ravel())[6:]
        err = max(err, float(abs(fast - dense).max()))
    require(err < 1e-5, "direct residual")

    def order(t):
        return float(np.subtract(*pair(t)))

    crossing = None
    if order(0.0) * order(1.0) < 0:
        t = brentq(order, 0.0, 1.0, xtol=1e-13)
        v = pair(t)
        dense = spectrum(clean, np.tile(at(t), 2))
        indices = np.argsort(abs(dense - v[0]))[:2]
        require(abs(dense[indices] - v[0]).max() < 1e-5, "degeneracy absent in full calculation")
        crossing = {
            "t": t,
            "frequency": float(v.mean()),
            "full_indices": (np.sort(indices) + 1).tolist(),
            "direct_gap": float(np.ptp(dense[indices])),
        }
    return {
        "preprocess": meta,
        "endpoints": ends,
        "changes": diff.tolist(),
        "target_transfer": bool(
            np.array_equal(diff, [1, -1]) and min(x["margin"] for x in ends) > 0.05
        ),
        "branches_cm": [pair(0).tolist(), pair(1).tolist()],
        "exchange": crossing,
        "max_direct_error": err,
    }


def matches():
    x = read("primary")[0]
    y = read("alternate")[0]
    c = np.tile(BASE == 12000000, 2)

    def rms(z):
        a = z[c] - z[c].mean(0)
        b = x[c] - x[c].mean(0)
        left, _, right = np.linalg.svd(a.T @ b)
        return float(np.sqrt(np.mean(np.sum((a @ left @ right - b) ** 2, axis=1))))

    perm = np.r_[np.arange(13), 13 + np.array([0, 5, 4, 3, 2, 1, 9, 8, 7, 6, 10, 12, 11])]
    return {
        "carbon_rms_by_index": rms(y),
        "carbon_rms_reversed": rms(y[perm]),
        "permutation": perm.tolist(),
    }


def gap_test(name, kind):
    k = full(split(name)[0])
    m0, m1 = placements(kind)

    def frequencies(t):
        return spectrum(k, m0 * (1 - t) + m1 * t)[28:30]

    def gap(t):
        return float(np.ptp(frequencies(t)))

    # Local minimization around the best sampled gap. Only the parity argument
    # supplies a zero. A finite grid cannot exclude all other degeneracies.
    grid = np.linspace(0, 1, 201)
    j = int(np.argmin([gap(t) for t in grid]))
    minimum = minimize_scalar(
        gap,
        method="bounded",
        bounds=(grid[max(j - 1, 0)], grid[min(j + 1, 200)]),
        options={"xatol": 1e-12},
    )
    t = float(min([0, 1, minimum.x], key=gap))
    return {
        "parity_allowed": parity_ok(m0, m1),
        "counts": [int((spectrum(k, m) < Q).sum()) for m in (m0, m1)],
        "estimated_min_gap": gap(t),
        "t": t,
        "frequencies": frequencies(t).tolist(),
    }


def trace(steps=200):
    k = split("primary")[0]
    raw = full(k)
    a, b = placements("tag")
    c, d = placements("force")
    return [
        [
            float(t),
            *sectors(k, mass([6]) * (1 - t) + mass([7]) * t)[:, 14].tolist(),
            *spectrum(raw, a * (1 - t) + b * t)[28:30].tolist(),
            *spectrum(raw, c * (1 - t) + d * t)[28:30].tolist(),
        ]
        for t in np.linspace(0, 1, steps + 1)
    ]


def hits(cert):
    blocks = split("primary")[0]
    result = []
    for i, key in enumerate(("even", "odd")):
        lo, hi = map(Fraction, cert["primary"][key]["isolating_intervals"][0])
        require(hi - lo <= Fraction(1, 2**32), "bad enclosure")

        def shifted(t, i=i):
            return float(spectrum(blocks[i], mass([6]) * (1 - t) + mass([7]) * t)[14] - Q)

        t = brentq(shifted, 0.0, 1.0)
        # Enclosures apply to the quantized model only.
        require(abs(t - float((lo + hi) / 2)) < 1e-8, "rounded root disagrees")
        result.append({"parity": key, "unrounded_t": t, "rational_model_t": [float(lo), float(hi)]})
    return result


def count_area(a, b):
    # Integral of N_a(w)-N_b(w) over positive wavenumber, not squared frequency.
    knots = np.unique(np.r_[0.0, a, b])
    mid = (knots[1:] + knots[:-1]) / 2
    diff = np.searchsorted(a, mid) - np.searchsorted(b, mid)
    return float(diff @ np.diff(knots))


def zero_point(primary, other, energy):
    e = json.loads((DATA / energy).read_text())
    first, last = ("cis", "trans") if primary == "primary" else ("gfn1_a", "gfn1_b")
    delta = (e[last]["energy_eV"] - e[first]["energy_eV"]) * 23.060547830619
    blocks = [split(k)[0] for k in (primary, other)]
    rows = []
    for bits in product((0, 1), repeat=len(HYDROGEN)):
        sites = [j for j, b in zip(HYDROGEN, bits, strict=True) if b]
        m = mass(sites)
        freq = []
        for k in blocks:
            f = sectors(k, m)
            freq.append(np.sort(np.r_[f[0, 2:], f[1, 4:]]))
        a, b = freq
        z = float(HALF_HC * (b - a).sum())
        via = HALF_HC * count_area(a, b)
        require(abs(z - via) < 1e-10, "area law discrepancy")
        rows.append({"first_ring_D": sites, "delta_zpe": z, "total": delta + z, "area_check": via})
    return {
        "electronic_gap": delta,
        "ordinary": rows[0]["total"],
        "fully_D": rows[-1]["total"],
        "min": min(rows, key=lambda r: r["total"]),
        "max": max(rows, key=lambda r: r["total"]),
        "negative": sum(r["total"] < 0 for r in rows),
        "patterns": rows,
    }


def analyze(cert):
    return {
        "transfers": {
            name: transfer(name)
            for name in ("primary", "half", "double", "alternate", "gfn1_a", "gfn1_b")
        },
        "contacts": hits(cert),
        "alignment": matches(),
        "gaps": {
            name: {kind: gap_test(name, kind) for kind in kinds}
            for name, kinds in [
                ("primary", ["paired", "tag", "force", "flip"]),
                ("alternate", ["paired", "flip"]),
            ]
        },
        "gfn2": zero_point("primary", "alternate", "electronic.json"),
        "gfn1": zero_point("gfn1_a", "gfn1_b", "gfn1.json"),
    }


if __name__ == "__main__":
    report = analyze(json.loads((ROOT / "certificate.json").read_text()))
    save(ROOT / "transfer.json", report)
    for name, r in report["transfers"].items():
        print(name, r["changes"], r["exchange"])
    print(report["contacts"], report["gaps"])
    for name in ("gfn2", "gfn1"):
        a = report[name]
        print(name, {k: v for k, v in a.items() if k != "patterns"})
