"""Exact two- and three-point information and a trace identity for the full supercell."""

from itertools import combinations
from math import lcm

import numpy as np
from choose import population
from lattice import (
    B10,
    B11,
    DATA,
    N,
    canonical,
    mask,
    masses,
    matrices,
    pairs,
    read,
    reflection,
    require,
    save,
)

SHIFTS = np.array(
    [
        np.roll(np.arange(16).reshape(4, 4), (-i, -j), axis=(0, 1)).ravel()
        for i, j in np.ndindex(4, 4)
    ]
)
INDICES = np.array(
    [
        (v[None, :, None] * 2 + np.arange(2) + 32 * np.arange(2)[:, None, None]).ravel()
        for v in SHIFTS
    ]
)
SCALE = 10**6
COMMON = lcm(B10, B11, N)


def before_rounding(model):
    k = matrices(model)[0]
    t = k[INDICES[:, :, None], INDICES[:, None, :]].mean(0)
    r = reflection()
    t = (t + t.T) / 2
    t = (t + r @ t @ r) / 2
    return k, t


def integer_model(model):
    k, t = before_rounding(model)
    r = reflection()
    # Fix tie decisions across BLAS builds. Independently reconstruct the matrix
    # and demand agreement within half an integer unit plus roundoff.
    with np.load(DATA / "integer.npz", allow_pickle=False) as stored:
        z = stored[model]
    require(
        z.shape == t.shape and z.dtype == np.int64 and abs(z - t * SCALE).max() <= 0.501,
        "integer model bound",
    )
    require(np.array_equal(z, z.T) and np.array_equal(z @ r, r @ z), "rounded matrix symmetry")
    require(all(np.array_equal(z, z[p[:, None], p]) for p in INDICES), "lost translation")
    error = float(abs(z / SCALE - k).max())
    return z, error


def triple(code):
    v = mask(code)
    p = v[SHIFTS]
    return (p * v) @ p.T


def weights(z):
    # W[d,e] is the trace around a B(0), B(d), B(e) loop, before the mass factors.
    blocks = z[:32, :32].reshape(16, 2, 16, 2).transpose(0, 2, 1, 3).astype(object)
    return np.array(
        [
            [int(np.trace(blocks[0, i] @ blocks[i, j] @ blocks[j, 0])) for j in range(16)]
            for i in range(16)
        ],
        dtype=object,
    )


def traces(z, code):
    m = masses(code)
    y = z.astype(object) * (COMMON // m.astype(object))[:, None]
    y2 = y @ y
    return [int(np.trace(y)), int(np.trace(y2)), int((y2 * y.T).sum())]


def distinguish():
    _, classes = population()
    tri = {i: triple(i) for group in classes.values() for i in group}
    cases = {}
    for comp in (False, True):
        eligible = []
        for group in classes.values():
            for i, j in combinations(group, 2):
                if canonical(i) != canonical(j) and (canonical(i ^ 65535) == canonical(j)) == comp:
                    eligible.append((i, j))
        cases["complements" if comp else "distinct"] = eligible
    return tri, cases


def report(model):
    a, b = read("selection.json")["search"]["distinct"]["choice"]["codes"]
    z, error = integer_model(model)
    w = weights(z)
    tri, cases = distinguish()
    tally = {}
    cubic = {i: int((w * t).sum()) for i, t in tri.items()}
    for name, group in cases.items():
        tally[name] = {
            "pairs": len(group),
            "same_three_point": sum(np.array_equal(tri[i], tri[j]) for i, j in group),
            "same_cubic_trace": sum(cubic[i] == cubic[j] for i, j in group),
        }
    ta, tb = traces(z, a), traces(z, b)
    delta = (COMMON // B11 - COMMON // B10) ** 3 * (cubic[b] - cubic[a])
    require(ta[:2] == tb[:2] and tb[2] - ta[2] == delta, "trace mismatch")
    x, y = [np.fft.fft2(mask(i).reshape(4, 4)) for i in (a, b)]
    require(
        pairs(a) == pairs(b) and np.allclose(abs(x), abs(y), rtol=0, atol=1e-12), "pair mismatch"
    )
    for t, c in zip((tri[a], tri[b]), [a, b], strict=True):
        # Independent bispectrum check: Fourier transform the three-point count.
        f = np.fft.fft2(mask(c).reshape(4, 4))
        bispec = np.array(
            [
                [
                    f[i, j] * f[row, m] * f[-((i + row) % 4), -((j + m) % 4)]
                    for row, m in np.ndindex(4, 4)
                ]
                for i, j in np.ndindex(4, 4)
            ]
        )
        require(
            abs(np.fft.fftn(t.reshape(4, 4, 4, 4)).reshape(16, 16) - bispec).max() < 1e-9,
            "bispectrum",
        )
    where = np.argwhere(tri[a] != tri[b])[0]
    return {
        "survey": tally,
        "max_stiffness_change": error,
        "mass_denominator": str(COMMON),
        "trace_numerators": [list(map(str, x)) for x in [ta, tb]],
        "relative_cubic_difference": delta / ta[2],
        "cubic_delta": str(delta),
        "example_displacements": [list(map(int, divmod(int(i), 4))) for i in where],
        "triangle_counts": [int(tri[i][tuple(where)]) for i in [a, b]],
    }


if __name__ == "__main__":
    result = {name: report(name) for name in ("tersoff", "extep", "pbe", "coarse", "fine")}
    save("moments.json", result)
