"""A direct three-electron trial witness for 0.81 ≤ u ≤ 1.

See transition.md. This argument requires only the functional lower estimate.
"""

from fractions import Fraction as Q
from itertools import combinations


def amplitude(state):
    # The low bit indexes the column. Each higher label is a row-spin channel.
    if tuple(i // 2 for i in state) != (0, 1, 2):
        return 0
    a, b, c = [i % 2 for i in state]
    if a == b == c:
        return 14
    return 20 if a == b else 21


def trial(u):
    norm = energy = 0
    for state in combinations(range(8), 3):
        amp = amplitude(state)
        if not amp:
            continue
        norm += amp**2
        # In this order, the two ends of each hop are consecutive.
        for i in state:
            j = i ^ 1
            if j not in state:
                target = tuple(sorted((set(state) - {i}) | {j}))
                energy -= amp * amplitude(target)
        for i, j in combinations(state, 2):
            if i % 2 == j % 2:
                energy += amp**2 * (1 if i // 4 == j // 4 else u)
    if norm != 2956:
        raise ArithmeticError("Unexpected trial norm")
    return Q(energy, norm)


def floor(u):
    root_hi = Q(412311, 100000)
    c = (1 + root_hi) / 4
    # Positive principal minors of cI minus the quadratic form matrix.
    if not (root_hi**2 > 17 and c > Q(1, 2) and c * (c - Q(1, 2)) > 1):
        raise ArithmeticError("Bad quadratic bound")
    return Q(9, 8) * (1 + u) - 3 * c


def witness():
    # Both estimates are affine, so the two endpoints suffice.
    rows = []
    for u in (Q(81, 100), Q(1)):
        t = trial(u)
        f = floor(u)
        if t != (-1851 + 637 * u) / 739 or f <= t:
            raise ArithmeticError("Trial failed to separate the energies")
        rows.append({"u": str(u), "trial": str(t), "floor": str(f), "margin": str(f - t)})
    return rows


if __name__ == "__main__":
    for row in witness():
        print(row)
