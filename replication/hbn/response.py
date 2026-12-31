"""Independent-cutoff transfer and in-plane zone-center dipole-weight contrast."""

import numpy as np
from exact import sector
from information import TWINS, certify
from lattice import ROOT, bases, freq, masses, matrices, require, save, split
from moments import integer_model
from scipy.optimize import brentq

AXIS = np.arange(20001) * 0.1


def charges(model):
    text = (
        (ROOT / "qe" / model / "sheet.dyn1")
        .read_text()
        .split("Effective Charges E-U:")[1]
        .split("Effective Charges U-E:")[0]
    )
    rows = []
    for atom in text.split("atom #")[1:]:
        rows.append(np.array([np.fromstring(line, sep=" ") for line in atom.splitlines()[1:4]]))
    a, b = rows
    za, zb = a[0, 0], b[0, 0]
    require(
        za > 0 > zb and all(abs(m[:2, :2] - np.eye(2) * m[0, 0]).max() < 1e-6 for m in (a, b)),
        "in-plane charge",
    )
    return float(za), float(zb)


def oscillator(k, m, z):
    r = np.sqrt(1e6 / m)
    lam, u = np.linalg.eigh(k * r[:, None] * r)
    require(abs(lam[:2]).max() < 1e-3 and lam[2] > 1.0, "translations")
    omega = np.sqrt(np.maximum(0, lam))
    fields = np.tile(np.eye(2), (32, 1)) * np.repeat([z, -z], 32)[:, None] * r[:, None]
    strength = ((u.T @ fields) ** 2).sum(1)
    require(
        strength[:2].sum() < 1e-12 and abs(strength.sum() - (fields**2).sum()) < 1e-10,
        "spectral weight",
    )
    return omega, strength / strength.sum()


def broaden(w, y, width):
    s = width / np.sqrt(8 * np.log(2))
    p = np.exp(-0.5 * ((AXIS[:, None] - w) / s) ** 2) @ y / (s * np.sqrt(2 * np.pi))
    require(abs(np.trapezoid(p, AXIS) - 1) < 1e-8, "truncated")
    return p


def mirror(name, k):
    # Selected on the 46 Ry data, not the primary classical test.
    a, b = map(masses, [17767, 19909])
    u = 1325
    w = np.array([split(k, m) for m in [a, b]])
    counts = (w < u).sum(2).tolist()
    margin = float(abs(w - u).min())
    passed = counts == [[22, 24], [23, 23]] and margin > 0.05
    result = {"counts": counts, "clearance": margin, "pass": passed}
    if passed:
        z = integer_model(name)[0]
        result["exact"] = [sector(v.T @ z @ v, (v * v).T @ a, (v * v).T @ b, u) for v in bases()]
        for i, v in enumerate(result["exact"]):
            require(
                [r["negative"] for r in v["endpoints"]] == [c[i] for c in counts], "count check"
            )

        def at(t):
            m = (1 - t) * a + t * b
            lines = split(k, m)
            return np.array([lines[0, 22], lines[1, 23]])

        t = brentq(lambda x: float(np.subtract(*at(x))), 0, 1)
        w = float(at(t).mean())
        v = freq(k, a * (1 - t) + b * t)
        idx = np.sort(np.argsort(abs(v - w))[:2])
        require(max(abs(v[idx] - w)) < 1e-5, "crossing")
        result["intersection"] = {"t": t, "cm": w, "ranks": (idx + 1).tolist()}
    return result


def analyze(model):
    k = matrices(model)[0]
    raw = charges(model)
    z = (raw[0] - raw[1]) / 2
    rows = []
    for (a, b), rank in zip(TWINS, [53, 46], strict=True):
        waves = [oscillator(k, masses(i), z) for i in [a, b]]
        w = [float(v[0][rank - 1]) for v in waves]
        weight = [float(v[1][rank - 1]) for v in waves]
        tv = []
        for width in (4.0, 8.0):
            x, y = [broaden(*v, width) for v in waves]
            tv.append(float(np.trapezoid(abs(x - y), AXIS) / 2))
        cert = certify(integer_model(model)[0], [a, b], {"rank": rank, "values": w})
        rows.append(
            {
                "codes": [a, b],
                "rank": rank,
                "w": w,
                "gap": abs(w[0] - w[1]),
                "integer": cert,
                "over_two": cert["difference_lower_cm"] > 2.0,
                "weight": weight,
                "TV_4_8": tv,
                "over_one_percent": min(tv) > 0.01,
            }
        )
    return {
        "in_plane_eu": list(raw),
        "symmetrized_abs": z,
        "pairs": rows,
        "mirror": mirror(model, k),
    }


if __name__ == "__main__":
    save("response.json", {name: analyze(name) for name in ["coarse", "pbe", "fine"]})
