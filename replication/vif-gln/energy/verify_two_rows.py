"""Two integer witnesses, one valid from the upper bracket endpoint.

See transition.md. This argument requires only the functional lower estimate.
"""

from fractions import Fraction as Q
from itertools import combinations


def amplitude(state, abc):
    # The low bit indexes the column. Each higher label is a row-spin channel.
    if tuple(i // 2 for i in state) != (0, 1, 2):
        return 0
    a, b, c = [i % 2 for i in state]
    if a == b == c:
        return abc[0]
    return abc[1] if a == b else abc[2]


def trial(u, abc=(14, 20, 21)):
    norm = energy = 0
    for state in combinations(range(8), 3):
        amp = amplitude(state, abc)
        if not amp:
            continue
        norm += amp**2
        # In this order, the two ends of each hop are consecutive.
        for i in state:
            j = i ^ 1
            if j not in state:
                target = tuple(sorted((set(state) - {i}) | {j}))
                energy -= amp * amplitude(target, abc)
        for i, j in combinations(state, 2):
            if i % 2 == j % 2:
                energy += amp**2 * (1 if i // 4 == j // 4 else u)
    if norm != 2*abc[0]**2 + 2*abc[1]**2 + 4*abc[2]**2:
        raise ArithmeticError("Unexpected trial norm")
    return Q(energy, norm)


def floor(u, root_hi=Q(412311, 100000)):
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


def sharp_witness():
    """A small integer approximation to the positive guide, checked on the full basis."""
    abc = (20017, 28514, 30026)
    start = Q("0.808240087240")
    upper = Q("4.1231056256176606")
    margins = []
    for u in (start, Q(1)):
        e = trial(u, abc)
        if e != (-15119379134 + 5208963860*u) / 6033699674:
            raise ArithmeticError("Unexpected exact energy")
        margins.append(floor(u, upper) - e)
    if not 0 < margins[0] < margins[1]:
        raise ArithmeticError("Integer witness does not separate the interval")
    return {"amplitudes": list(abc), "from_u": str(start), "margin_lower": str(margins[0])}


if __name__ == "__main__":
    print(sharp_witness())
    for row in witness():
        print(row)
