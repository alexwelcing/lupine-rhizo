"""Exact mean and variance of four-site counts for three disorder mechanisms."""

import json
from fractions import Fraction
from math import comb, sqrt

from domain import (
    D3,
    ID,
    PAIRS,
    REDUCED,
    REGIMES,
    SITE,
    mask,
    np,
    perm,
    repeated,
    require,
)

F = np.array([[0, 0], [0, 1], [0, 2], [1, 0]], dtype=int).T
ORIENT = np.array([d @ F for d in D3])
PLACES = np.mod(ORIENT[:, :, None, :] + SITE.reshape(2, -1)[None, :, :, None], 12)
SITES = (12 * PLACES[:, 0] + PLACES[:, 1]).reshape(-1, 4)
SIZE = len(SITES)
BITS = np.zeros((SIZE, 3), dtype=np.uint64)
for i, row in enumerate(SITES):
    for t in row:
        BITS[i, t // 64] |= np.uint64(1) << np.uint64(t % 64)
require(np.all(np.bitwise_count(BITS).sum(1) == 4), "wrong support")
UNIONS = BITS[:, None, :] | BITS[None, :, :]
LENGTH = np.bitwise_count(UNIONS).sum(2, dtype=np.int16)
TILES = (3 * (SITE[0] // 4) + SITE[1] // 4).ravel()
SHIFTS = np.array([perm(4, ID, d) for d in np.ndindex(4, 4)])


def retain(t, k):
    return Fraction(comb(t, k), comb(72, k))


def probability(k, j, r):
    return retain(72 - r, j) * retain(r, k - j)


def attenuation(r):
    return sum((-1) ** (4 - j) * comb(4, j) * probability(4, j, r) for j in range(5))


def moments(mean, second):
    var = second - mean**2
    require(var >= 0, "negative variance")
    return {
        "mean": str(mean),
        "variance": str(var),
        "mu": float(mean),
        "sd": sqrt(float(var)),
    }


def histograms(code):
    x = repeated(code)
    single = np.bincount(x[SITES].sum(1), minlength=5)
    bits = np.frombuffer(np.packbits(np.pad(x, (0, 48)), bitorder="little").tobytes(), dtype="<u8")
    hot = np.bitwise_count(UNIONS & bits).sum(2, dtype=np.int16)
    double = np.bincount((LENGTH * 9 + hot).ravel(), minlength=81).reshape(9, 9)
    return single, double


def swapped(single, double, r):
    mean = sum(int(n) * probability(4, j, r) for j, n in enumerate(single))
    second = sum(
        int(double[k, j]) * probability(k, j, r) for k in range(4, 9) for j in range(k + 1)
    )
    return moments(mean, second)


def uniform():
    mean = SIZE * Fraction(comb(72, 4), comb(144, 4))
    second = sum(
        int(n) * Fraction(comb(72, k), comb(144, k))
        for k, n in enumerate(np.bincount(LENGTH.ravel()))
    )
    return moments(mean, second)


def shift_options(code):
    # Bit p survives if the site is heavy when the tile is shifted by p.
    options = (mask(code)[SHIFTS].T @ (1 << np.arange(16))).astype(np.uint16)
    allowed = np.full((SIZE, 9), 65535, dtype=np.uint16)
    for i, row in enumerate(SITES):
        for s in row:
            allowed[i, TILES[s]] &= options[REDUCED[s]]
    return allowed


def mosaic(code):
    valid = shift_options(code)
    # The numerator of E[C^2] never exceeds 864^2 * 16^9 < 2^63.
    am = np.ones(SIZE, dtype=np.int64)
    both = np.ones((SIZE, SIZE), dtype=np.int64)
    for row in valid.T:
        am *= np.bitwise_count(row)
        both *= np.bitwise_count(row[:, None] & row)
    return moments(Fraction(int(am.sum()), 16**9), Fraction(int(both.sum()), 16**9))


def coherent_only(a, b):
    # With matched lower correlations only within-tile supports contribute
    # to the contrast. Compute these by independently averaging translations.
    same = np.ptp(TILES[SITES], axis=1) == 0

    def count(c):
        phases = mask(c)[SHIFTS]
        return int(phases[:, REDUCED[SITES[same]]].prod(2).sum())

    return Fraction(count(a) - count(b), 16)


def stationarity(cond):
    if cond == "mosaic":
        return Fraction(1, 16**8), Fraction(8, 9)
    if cond == "random":
        return Fraction(comb(16, 8), comb(144, 72)), Fraction(128, 143)
    r = 0 if cond == "ordered" else int(cond[5:])
    allowed = 0 if r % 9 else comb(8, r // 9) ** 2
    return Fraction(allowed, comb(72, r) ** 2), Fraction(32 * r * (72 - r), 9 * 72 * 71)


def count_record():
    out = {"random": uniform(), "periodicity": {}}
    for cond in (*REGIMES, "random"):
        ok, loss = stationarity(cond)
        out["periodicity"][cond] = {
            "probability": str(ok),
            "mean_lost_fourier_power": float(loss),
        }
    for name, (a, b) in PAIRS.items():
        for c in (a, b):
            require(len(np.unique(mask(c)[SHIFTS], axis=0)) == 16, "period of motif")
        h1, h2 = histograms(a), histograms(b)
        record = {}
        for cond in REGIMES:
            if cond == "mosaic":
                first, second = map(mosaic, (a, b))
                predicted = coherent_only(a, b)
            else:
                r = 0 if cond == "ordered" else int(cond[5:])
                first, second = swapped(*h1, r), swapped(*h2, r)
                predicted = (int(h1[0][4]) - int(h2[0][4])) * attenuation(r)
            contrast = Fraction(first["mean"]) - Fraction(second["mean"])
            require(contrast == predicted, "attenuation")
            original = int(h1[0][4]) - int(h2[0][4])
            record[cond] = {
                "first": first,
                "second": second,
                "delta": float(contrast),
                "retained": float(contrast / original),
                "retained_exact": str(contrast / original),
                "sd_independent_difference": sqrt(
                    float(Fraction(first["variance"]) + Fraction(second["variance"]))
                ),
            }
        out[name] = record
    return out


if __name__ == "__main__":
    print(json.dumps(count_record(), indent=2, allow_nan=False))
