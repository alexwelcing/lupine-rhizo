"""Count all 56 levels at two guarded shifts by integer arithmetic. See crosscheck.md."""

import json
from fractions import Fraction as Q
from math import lcm

POINTS = ("0", "0.808240087239", "0.808240087240", "1")
MARGIN = Q(1, 10**14)


def shifted(u, z):
    """Build a positive integer multiple of H(u) - zI in spin, column, row order."""
    states = [m for m in range(256) if m.bit_count() == 3]
    index = {m: i for i, m in enumerate(states)}
    scale = lcm(u.denominator, z.denominator)
    repulsion = u.numerator * (scale // u.denominator)
    shift = z.numerator * (scale // z.denominator)
    matrix = [[0] * len(states) for _ in states]
    onsite = facing = positive = negative = 0
    for i, m in enumerate(states):
        # Site masks pick out both spin orbitals. Sites (0,1) share a column,
        # as do (2,3). Distinct pairs on the same site cost one hopping unit.
        a, b, c, d = [(m & (0x11 << j)).bit_count() for j in range(4)]
        same = (a, b, c, d).count(2)
        across = a * b + c * d
        matrix[i][i] = scale * same + repulsion * across - shift
        onsite += same
        facing += across
        for p in (0, 1, 4, 5):
            # Each p ↔ p+2 bond has one intervening orbital. Its occupation
            # reverses the bare hopping sign exactly once.
            bond = 0b101 << p
            if (m & bond).bit_count() == 1:
                flip = bool(m & (2 << p))
                matrix[i][index[m ^ bond]] = scale if flip else -scale
                positive += int(flip)
                negative += int(not flip)
    if (len(states), onsite, facing, positive, negative) != (56, 24, 48, 40, 80):
        raise ArithmeticError("Wrong occupancy or signed hop totals")
    if any(row != list(col) for row, col in zip(matrix, zip(*matrix, strict=True), strict=True)):
        raise ArithmeticError("Asymmetric hopping matrix")
    return matrix


def count_below(matrix):
    """Count sign changes in successive leading minors by Bareiss elimination."""
    n = len(matrix)
    previous = 1
    changes = 0
    for k, row in enumerate(matrix):
        minor = row[k]
        if minor == 0:
            raise ArithmeticError("Zero leading minor prevents this inertia test")
        changes += (minor < 0) != (previous < 0)
        for i in range(k + 1, n):
            target = matrix[i]
            for j in range(k + 1, i + 1):
                value = minor * target[j] - target[k] * matrix[j][k]
                target[j], remainder = divmod(value, previous)
                if remainder:
                    raise ArithmeticError("Non-exact determinant division")
        previous = minor
    return changes


def guarded_counts(u, margin):
    """Use two rational shifts that straddle the analytic value by at least margin."""
    denominator = 10**18
    lower = Q(4123105625617660549, denominator)
    upper = lower + Q(1, denominator)
    if not (lower > 0 and lower**2 < 17 < upper**2):
        raise ArithmeticError("Invalid radical enclosure")
    low = (3 + 9 * u - 6 * upper) / 8 - margin
    high = (3 + 9 * u - 6 * lower) / 8 + margin
    return [count_below(shifted(u, z)) for z in (low, high)]


def check():
    """Certify matching counts and detect the deliberately oversized left guard."""
    counts = []
    for point in POINTS:
        a, b = guarded_counts(Q(point), MARGIN)
        if a != b:
            raise ArithmeticError(f"Level inside the guard at u={point}")
        counts.append(a)
    if counts != [0, 0, 4, 4]:
        raise ArithmeticError(f"Unexpected level counts {counts}")
    wide = guarded_counts(Q(POINTS[1]), 10 * MARGIN)
    if wide != [0, 4]:
        raise ArithmeticError("Wide guard should straddle the lowest levels")
    return {
        "u": list(POINTS),
        "counts": counts,
        "guard": str(MARGIN),
        "wide_left_counts": wide,
    }


if __name__ == "__main__":
    print(json.dumps(check(), indent=2))
