"""Leading three-phonon linewidths for a periodic Tersoff isotope sheet."""

import json
import sys
from functools import lru_cache
from itertools import permutations
from pathlib import Path

import numpy as np
from scipy.special import voigt_profile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "hbn"))
from lattice import CONV, masses, matrices, require  # noqa: E402

A = 2.504
VEC = A * np.array(
    [[0, 1 / np.sqrt(3), 0], [0.5, -0.5 / np.sqrt(3), 0], [-0.5, -0.5 / np.sqrt(3), 0]]
)
EV = 1.602176634e-19
AMU = 1.6605390666e-27
HBAR = 6.62607015e-34 / (2 * np.pi)
UNIT = HBAR * 2 * np.pi * 29979245800 / EV  # eV per inverse cm
KB = 1.380649e-23 / EV
AX = np.arange(0, 2300.01, 0.1)
TWINS = [507, 2034, 5100, 37230]
SWEEPS = (6.0, 12.0, 24.0)  # Gaussian sigma in cm^-1 in the energy integral
IDX = np.arange(96).reshape(32, 3)
PLANE = IDX[:, :2].ravel()
FLEX = IDX[:, 2]


def gradient(d):
    # d contains the three outgoing bond vectors on one center.
    u = d.reshape(3, 3)
    r = np.sqrt((u * u).sum(1))
    v = u / r[:, None]
    c = v @ v.T
    h = c + 0.89
    denom = 4.3484**2 + h * h
    coeff = 25000**2 * 1.25724e-7
    z = 1.25724e-7 + coeff / 4.3484**2 * h * h / denom
    np.fill_diagonal(z, 0.0)
    z = z.sum(1)
    p = z**0.72751
    b = (1 + p) ** (-0.5 / 0.72751)
    a = 690 * np.exp(-3.568 * r)
    attr = 170 * np.exp(-2.199 * r) * b
    f = (2.199 * attr - 3.568 * a)[:, None] * v
    dp = attr * 0.5 * p / ((1 + p) * z)
    weights = (dp[None, :] + dp[:, None]) * 2 * coeff * h / (denom**2)
    np.fill_diagonal(weights, 0.0)
    f += (weights @ v - ((weights * c).sum(1))[:, None] * v) / r[:, None]
    return f.ravel()


@lru_cache(None)
def derivatives(h=0.0001):
    # Complex step differentiates the analytic star gradient. Differentiate
    # this Hessian at real displacements for the third derivatives.
    eye = np.eye(9)

    def second(x):
        return np.array([gradient(x + 1j * 1e-18 * t).imag / 1e-18 for t in eye])

    x = VEC.ravel()
    h2 = second(x)
    h3 = np.array([(second(x + h * t) - second(x - h * t)) / (2 * h) for t in eye])
    h3s = sum(h3.transpose(p) for p in permutations(range(3))) / 6
    require(abs(h2 - h2.T).max() < 1e-10 and abs(h3 - h3s).max() < 3e-5, "star symmetry")
    return h2, h3s


@lru_cache(None)
def layout():
    target = []
    moves = []
    sg = []
    for s, i, j in np.ndindex(2, 4, 4):
        t = 1 - 2 * s
        for di, dj in [(0, 0), (0, -t), (-t, -t)]:
            a, b = i + di, j + dj
            target.append((1 - s) * 16 + (a % 4) * 4 + b % 4)
            moves.append((a // 4, b // 4))
            sg.append(t)
    return np.array(target), np.array(moves), np.array(sg)


def jac(q, mu):
    # Relative displacements include a sign for stars centered at nitrogen.
    target, moves, sg = layout()
    p = np.exp(2j * np.pi * (moves @ q)) if any(q) else np.ones(len(sg))
    mat = np.zeros((96, 32), dtype=p.dtype)
    row = np.arange(96)
    mat[row, row // 3] = -sg
    mat[row, target] = sg * p
    return np.kron(mat / np.sqrt(mu), np.eye(3)).reshape(32, 9, 96)


def solve(q, mu):
    v = jac(q, mu)
    h = derivatives()[0]
    k = (v.swapaxes(1, 2).conj() @ (h @ v)).sum(0)
    require(abs(k[np.ix_(PLANE, FLEX)]).max() < 1e-9, "mirror coupling")
    spectra = []
    for sel in (PLANE, FLEX):
        vals, vec = np.linalg.eigh(k[np.ix_(sel, sel)])
        require(vals.min() > -1e-8, "unstable")
        omega = np.sqrt(np.maximum(vals, 0) * CONV)
        vec3 = np.zeros((96, len(sel)), dtype=v.dtype)
        vec3[sel] = vec
        spectra.append((omega, vec3))
    return k, spectra, v


def zpf(w):
    require(w.min() > 0, "acoustic")
    return np.sqrt(HBAR * 1e20 / (2 * AMU * 2 * np.pi * 29979245800 * w))


def parent(code):
    mu = masses(code)[::2] / 1e6
    k, spectra, v = solve((0.0, 0.0), mu)
    require(max(w[0] for w, e in spectra) < 1e-3 and spectra[0][0][1] < 1e-3, "translations")
    w, eig = spectra[0]
    ref = matrices("tersoff")[0]
    scale = np.sqrt(np.repeat(mu, 2))
    diff = abs(k[np.ix_(PLANE, PLANE)] * scale[None, :] * scale[:, None] - ref / CONV).max()
    require(diff < 0.001, "force comparison")
    field = (
        np.tile(np.eye(3)[:, :2], (32, 1))
        * np.repeat(np.r_[np.ones(16), -np.ones(16)] / np.sqrt(mu), 3)[:, None]
    )
    weights = ((eig.T @ field) ** 2).sum(1)
    weights /= weights.sum()
    sel = np.flatnonzero(weights > 1e-8)
    require(sel.min() > 1 and weights[sel].sum() > 0.999999, "discarded weight")
    # Retain possible dark partners when diagnosing near degeneracies.
    nearest = abs(w[:, None] - w[None, :]) + np.eye(64) * 1e5
    require(nearest[sel].min() > 1.0e-6, "degenerate parent")
    g = (v @ eig[:, sel]) * zpf(w[sel])
    h3 = derivatives()[1].reshape(9, -1)
    interaction = (g.transpose(2, 0, 1) @ h3).reshape(len(sel), 32, 9, 9)
    return mu, w[sel], weights[sel], sel + 1, interaction, float(diff), float(nearest[sel].min())


def channels(w, a2, nu, temp, widths):
    # Ordered partner pairs. The factor 1/2 applies to decay only.
    n = np.zeros_like(nu) if temp == 0 else 1 / np.expm1(nu * UNIT / (KB * temp))
    e1, e2 = nu[:, None], nu[None, :]
    n1, n2 = n[:, None], n[None, :]
    decay = w[:, None, None] - e1 - e2
    plus = w[:, None, None] + e1 - e2
    output = []
    for sigma in widths:

        def spread(delta, sigma=sigma):
            return np.exp(-0.5 * (delta / sigma) ** 2) / (np.sqrt(2 * np.pi) * sigma)

        loss = (a2 * spread(decay) * (0.5 * (1 + n1 + n2))).sum((1, 2))
        # Reverse channel included in the ordered sum.
        gain = (a2 * spread(plus) * (n1 - n2)).sum((1, 2))
        output.append([loss, gain])
    return 2 * np.pi * np.array(output) / UNIT**2


def rate(code, mesh):
    mu, w, weights, ranks, maps, diff, nearest = parent(code)
    totals = np.zeros((2, len(SWEEPS), 2, len(w)))
    require(mesh % 2 == 0, "even shifted mesh")
    for i, j in np.ndindex(mesh // 2, mesh):
        q = (np.array([i, j]) + 0.5) / mesh - 0.5
        _, spectra, v = solve(q, mu)
        for axis, (nu, eig) in enumerate(spectra):
            # Incoming and outgoing eigenvectors at opposite wavevectors.
            x = (v @ eig) * zpf(nu)
            inds = np.arange(2, 9, 3) if axis else np.array([0, 1, 3, 4, 6, 7])
            x = x[:, inds]
            core = maps[:, :, inds][:, :, :, inds]
            # Contract local derivatives before summing over all 32 centers.
            dim = 32 * len(inds)
            scatter = x.reshape(dim, -1).conj().T @ (core @ x).reshape(len(w), dim, -1)
            amp2 = scatter.real**2 + scatter.imag**2
            totals[axis] += channels(w, amp2, nu, 300.0, SWEEPS) * 2 / mesh**2
    allwidth = totals.sum((0, 2))
    require(allwidth.min() > 0, "nonpositive rate")
    return {
        "rank": ranks.tolist(),
        "cm": w.tolist(),
        "weights": weights.tolist(),
        "min_spacing": nearest,
        "max_stiffness_error": diff,
        "width_cm": allwidth.tolist(),
        "components_cm": totals[:, 1].tolist(),
    }


def line(rec, i):
    w = np.array(rec["cm"])
    gamma = 0 if i < 0 else 0.5 * np.array(rec["width_cm"][i])
    spectrum = voigt_profile(AX[:, None] - w, 2 / np.sqrt(8 * np.log(2)), gamma) @ rec["weights"]
    area = np.trapezoid(spectrum, AX)
    require(area > 0.98, "integration")
    return spectrum / area


def summarize(rec):
    out = {}
    for a, b in [(507, 2034), (5100, 37230)]:
        one, two = rec[str(a)], rec[str(b)]
        out[str(a)] = [
            float(0.5 * np.trapezoid(abs(line(one, j) - line(two, j)), AX)) for j in [-1, 0, 1, 2]
        ]
    return out


def run(mesh):
    rec = {str(c): rate(c, mesh) for c in TWINS}
    return {"mesh": mesh, "sigma": SWEEPS, "masks": rec, "tv": summarize(rec)}


if __name__ == "__main__":
    n = int(sys.argv[1])
    print(json.dumps(run(n), indent=2, allow_nan=False))
