"""Integer endpoint inertia and exhaustive rational Bernstein isolation of threshold contacts."""

try:
    from gmpy2 import mpz as integer
except ImportError:
    integer = int
import json
from fractions import Fraction
from math import comb

import numpy as np
from pencil import DATA, ROOT, mass, require, save, split


def bareiss(a):
    """Symmetric fraction-free elimination. Refuse a vanishing leading minor."""
    d = len(a)
    m = [[integer(int(x)) for x in row] for row in a]
    require(
        all(len(row) == d for row in m) and m == list(map(list, zip(*m, strict=True))),
        "square symmetric integer matrix required",
    )
    signs = "+"
    prev = 1
    for k in range(d):
        pivot = m[k][k]
        require(pivot != 0, "zero leading minor, pivoting required")
        signs += "+" if pivot > 0 else "-"
        for i in range(k + 1, d):
            for j in range(i, d):
                q, r = divmod(pivot * m[i][j] - m[k][i] * m[k][j], prev)
                require(r == 0, "non-integral Bareiss update")
                m[i][j] = q
        prev = pivot
    return int(prev), signs


def bernstein(samples):
    # Interpolate det at j/n, 0 <= j <= n. Solve the Bernstein evaluation
    # system after dropping a common positive factor n^n from the coefficients.
    n = len(samples) - 1
    m = [
        [Fraction(comb(n, k) * i**k * (n - i) ** (n - k)) for k in range(n + 1)] + [Fraction(val)]
        for i, val in enumerate(samples)
    ]
    for k in range(n + 1):
        m[k] = [v / m[k][k] for v in m[k]]
        for i in range(n + 1):
            if i != k:
                m[i] = [a - m[i][k] * b for a, b in zip(m[i], m[k], strict=True)]
    return [row[-1] for row in m]


def bisect(coeff):
    left, right = [coeff[0]], [coeff[-1]]
    while len(coeff) > 1:
        coeff = [(a + b) / 2 for a, b in zip(coeff[:-1], coeff[1:], strict=True)]
        left.append(coeff[0])
        right.append(coeff[-1])
    return left, right[::-1]


def variations(coeff):
    signs = [v > 0 for v in coeff if v]
    return sum(a != b for a, b in zip(signs[:-1], signs[1:], strict=True))


def isolate(coeff, lo=Fraction(0), hi=Fraction(1), depth=0):
    require(coeff[0] and coeff[-1], "exact boundary root, require manual isolation")
    changes = variations(coeff)
    if not changes:
        return []
    if changes == 1 and depth >= 32:
        return [[str(lo), str(hi)]]
    require(depth < 60, "unseparated zeros")
    left, right = bisect(coeff)
    mid = (lo + hi) / 2
    return isolate(left, lo, mid, depth + 1) + isolate(right, mid, hi, depth + 1)


def count(signs):
    return sum(a != b for a, b in zip(signs[:-1], signs[1:], strict=True))


def sector(base, m0, m1, q):
    n = int(np.count_nonzero(m1 - m0))
    values = []
    ends = []
    for i in range(n + 1):
        mat = n * base.astype(object) - q * q * np.diag((n - i) * m0 + i * m1).astype(object)
        det, signs = bareiss(mat)
        if i in (0, n):
            ends.append({"leading_minor_signs": signs, "negative": count(signs)})
        values.append(det)
    # One extra exact determinant checks interpolation away from the fitting nodes.
    co = bernstein(values)
    at = Fraction(1, n + 1)
    from_poly = sum(v * comb(n, k) * at**k * (1 - at) ** (n - k) for k, v in enumerate(co)) * n**n
    extra, _ = bareiss((n + 1) * base.astype(object) - q * q * np.diag(n * m0 + m1).astype(object))
    require(from_poly * (n + 1) ** len(base) == extra * n ** len(base), "interpolation mismatch")
    roots = isolate(co)
    return {
        "endpoints": ends,
        "degree_limit": n,
        "initial_variations": variations(co),
        "isolating_intervals": roots,
    }


def frozen(name):
    # The integer model is stored explicitly to avoid cross-platform rounding ties.
    raw, _, _ = split(name)
    rounded = np.array(json.loads((DATA / (name + "_micro.json")).read_text()))
    require(rounded.dtype.kind == "i" and rounded.shape == (2, 39, 39), "integer model")
    require(np.array_equal(rounded, rounded.transpose(0, 2, 1)), "asymmetric model")
    require(abs(rounded / 1e6 - raw).max() < 0.501e-6, "rounding bound")
    return rounded


def audit(name, decision):
    rounded = frozen(name)
    s = mass([decision["start"]["site"]])
    f = mass([decision["end"]["site"]])
    return {
        label: sector(b, s, f, decision["q_cm"])
        for label, b in zip(("even", "odd"), rounded, strict=True)
    }


if __name__ == "__main__":
    choice = json.loads((ROOT / "decision.json").read_text())["choice"]
    report = {name: audit(name, choice) for name in ("primary", "alternate")}
    print(report)
    save(ROOT / "certificate.json", report)
