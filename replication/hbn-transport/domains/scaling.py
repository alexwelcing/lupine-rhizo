"""General domain-width dependence, exact composition error and one-swap checks."""

import json
from fractions import Fraction

from counting import (
    ORIENT,
    PAIRS,
    REDUCED,
    SHIFTS,
    SITES,
    SIZE,
    TILES,
    attenuation,
    histograms,
    mask,
    moments,
    np,
    probability,
    repeated,
    require,
    swapped,
)


def coefficients(a, b):
    def orientation_sum(code):
        phases = mask(code)[SHIFTS]
        return np.array([phases[:, 4 * (pts[0] % 4) + pts[1] % 4].prod(1).sum() for pts in ORIENT])

    d = orientation_sum(a) - orientation_sum(b)
    span = np.ptp(ORIENT, axis=2)
    require(int(d.sum()) != 0, "zero initial contrast")
    alpha = Fraction(int(-(d * span.sum(1)).sum()), int(d.sum()))
    beta = Fraction(int((d * span.prod(1)).sum()), int(d.sum()))
    return alpha, beta


def width_fraction(coeff, width):
    require(width >= 4 and width % 4 == 0, "invalid tile size")
    alpha, beta = coeff
    return 1 + alpha / width + beta / width**2


def joint_direct(code, r):
    # Each tile has a uniform phase. For every support, convolve its local
    # initial occupancy distributions then apply the conditional exchange law.
    phases = mask(code)[SHIFTS]
    total = np.zeros(5, dtype=np.int64)
    for sites in SITES:
        j = TILES[sites]
        u = np.array([1], dtype=np.int64)
        for tile in np.unique(j):
            v = phases[:, REDUCED[sites[j == tile]]].sum(1)
            u = np.convolve(u, np.bincount(v))
        # All empty tiles allow every translated phase.
        total[: len(u)] += u * 16 ** (9 - len(np.unique(j)))
    require(total.sum() == SIZE * 16**9, "sample space")
    return sum(int(n) * probability(4, j, r) for j, n in enumerate(total)) / 16**9


def one_exchange(code):
    # Only 8*72 representatives. Symmetry of the repeated mask lets us translate
    # the first endpoint into the origin tile, preserving every relative offset.
    x = repeated(code)
    i, j = np.meshgrid(np.flatnonzero((TILES == 0) & (x == 1)), np.flatnonzero(x == 0))
    z = np.tile(x, (len(i.ravel()), 1))
    z[np.arange(len(z)), i.ravel()] = 0
    z[np.arange(len(z)), j.ravel()] = 1
    counts = z[:, SITES].prod(2).sum(1)
    exact = moments(Fraction(int(counts.sum()), len(z)), Fraction(int(counts @ counts), len(z)))
    require(exact == swapped(*histograms(code), 1), "one-exchange moment disagreement")
    return {str(int(x)): int(n) * 9 for x, n in enumerate(np.bincount(counts)) if n}


def scaling():
    results = {}
    for pair, (a, b) in PAIRS.items():
        coeff = coefficients(a, b)
        base = int(repeated(a)[SITES].prod(1).sum() - repeated(b)[SITES].prod(1).sum())
        both = joint_direct(a, 4) - joint_direct(b, 4)
        require(
            both == base * width_fraction(coeff, 4) * attenuation(4),
            "combined prediction",
        )
        require(
            all(
                width_fraction(coeff, domain_size) < width_fraction(coeff, domain_size + 4)
                for domain_size in range(4, 64, 4)
            ),
            "monotonicity",
        )
        by_error = {}
        for e in (Fraction(0), Fraction(1, 72), Fraction(1, 18), Fraction(1, 8)):
            factor = (1 - 2 * e) ** 4
            minimum = None
            if factor > Fraction(1, 2):
                minimum = next(
                    domain_size
                    for domain_size in range(4, 1000, 4)
                    if width_fraction(coeff, domain_size) * factor >= Fraction(1, 2)
                )
            by_error[str(e)] = {
                "large_sheet_swap_factor": str(factor),
                "minimum_L_for_half": minimum,
                "examples": {
                    str(domain_size): float(width_fraction(coeff, domain_size) * factor)
                    for domain_size in (4, 8, 12, 16, 20, 40)
                },
            }
        results[pair] = {
            "coefficients": [str(c) for c in coeff],
            "one_swap_counts": {str(c): one_exchange(c) for c in (a, b)},
            "combined_12_L4_r4": str(both / base),
            "asymptotic": by_error,
        }
    return results


if __name__ == "__main__":
    print(json.dumps(scaling(), indent=2, allow_nan=False))
