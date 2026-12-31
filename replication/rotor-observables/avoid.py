"""Certificate for a strictly positive interval-wide gap after a single 15N label."""

from fractions import Fraction

import numpy as np
from exact import bareiss, count, frozen
from pencil import ROOT, SIGNS, require, save
from reduction import placements
from scipy.linalg import eigvalsh


def rounded(name="primary"):
    even, odd = frozen(name)
    sign = SIGNS.astype(np.int64)
    a = even + odd
    b = (even - odd) * sign
    return np.block([[a, b], [b.T, a * sign[:, None] * sign]])


def propose(k, a, b, lo=Fraction(0), hi=Fraction(1), depth=0):
    # This stage is only a proposal. The verifier reads the dyadic endpoints
    # and rational separators, never relies on the approximate eigenvalues.
    def freqs(m):
        return np.sqrt(eigvalsh(k / 2, np.diag(m), subset_by_index=[28, 29]))

    x = a + (b - a) * float(lo)
    y = a + (b - a) * float(hi)
    center = round(float(freqs((x + y) / 2).mean()) * 1000)
    if (
        freqs(np.minimum(x, y))[0] * 1000 < center - 95
        and freqs(np.maximum(x, y))[1] * 1000 > center + 95
    ):
        return [[str(lo), str(hi), center]]
    require(depth < 30, "requested bound unavailable")
    mid = (lo + hi) / 2
    return propose(k, a, b, lo, mid, depth + 1) + propose(k, a, b, mid, hi, depth + 1)


def inertia(k, m_num, m_den, milli):
    # Positive common factor 2*10^6*m_den after using k=2*10^6*K and
    # (m_num / m_den) in micro-u. Python integers avoid int64 overflow.
    mat = k.astype(object) * (1000000 * int(m_den))
    j = np.arange(len(k))
    mat[j, j] -= m_num.astype(object) * (2 * int(milli) ** 2)
    return count(bareiss(mat)[1])


def verify(cover):
    k = rounded()
    a, b = placements("tag")
    stop = Fraction(0)
    for left, right, milli in cover:
        lo, hi = Fraction(left), Fraction(right)
        require(0 <= lo == stop < hi <= 1 and type(milli) is int and milli > 95, "coverage")
        den = max(lo.denominator, hi.denominator)
        require(
            den <= 2**30 and (lo * den).denominator == (hi * den).denominator == 1, "dyadic mesh"
        )
        x = a * den + (b - a) * int(lo * den)
        y = a * den + (b - a) * int(hi * den)
        require(inertia(k, np.minimum(x, y), den, milli - 95) == 29, "lower separator")
        require(inertia(k, np.maximum(x, y), den, milli + 95) == 29, "upper separator")
        stop = hi
    require(stop == 1, "cover incomplete")
    # At t=0.1452 a second test bounds the minimum from above.
    change = (b - a) * 1452 + a * 10000
    require(inertia(k, change, 10000, 672516) == 28, "witness below")
    require(inertia(k, change, 10000, 672716) == 30, "witness above")
    return {"boxes": len(cover), "lower_cm": 0.190, "upper_cm": 0.200, "witness_t": 0.1452}


if __name__ == "__main__":
    mesh = propose(rounded(), *placements("tag"))
    print(len(mesh), flush=True)
    result = verify(mesh)
    save(ROOT / "avoidance.json", {"cover": mesh, "result": result})
    print(result)
