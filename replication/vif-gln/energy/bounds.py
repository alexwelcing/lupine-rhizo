"""Rational enclosures for the finite, three-electron model in transition.md.

The determinant test proposes a bracket. Before returning, each bracket has to pass
a separate positive-definiteness check against the full occupation-basis Hamiltonian.
No eigensolver is used in these decisions.
"""

import argparse
import json
from dataclasses import dataclass
from fractions import Fraction as Q
from itertools import combinations
from math import isqrt

ROOT_SCALE = 10**36
ROOT_FLOOR = isqrt(17 * ROOT_SCALE**2)
LEFT = Q("0.808240087239")
RIGHT = Q("0.808240087240")
STATES = tuple(combinations(range(8), 3))
INDEX = {state: i for i, state in enumerate(STATES)}


@dataclass(frozen=True)
class Interval:
    low: Q
    high: Q

    def __post_init__(self):
        if not isinstance(self.low, Q) or not isinstance(self.high, Q):
            raise TypeError("Use exact fractions for both endpoints")
        if self.low > self.high:
            raise ValueError("Reversed bounds")

    def pair(self):
        return [str(self.low), str(self.high)]


def check_u(u):
    if not isinstance(u, Q):
        raise TypeError("Specify u as a Fraction, for example Fraction('0.8')")
    if not 0 <= u <= 1:
        raise ValueError("This certificate requires 0 ≤ u ≤ 1")


def mueller(u):
    """Enclose the analytic minimum. A larger root gives a lower energy."""
    check_u(u)
    base = 9 * (1 + u) / 8 - Q(3, 4)
    scale = Q(3, 4 * ROOT_SCALE)
    return Interval(base - scale * (ROOT_FLOOR + 1), base - scale * ROOT_FLOOR)


def diagonal(u, z):
    """Diagonal of K − zI in the normalized class basis."""
    return (1 + 2 * u - z, 1 - z, u - 1 - z)


def threshold_determinant(u):
    """Enclose det(K − LI) by directed endpoints, using positivity of the factors."""
    bound = mueller(u)
    a, b, d = diagonal(u, bound.high)
    a_hi, b_hi, d_hi = diagonal(u, bound.low)
    if not (a_hi >= a >= b > Q(5, 2) and b <= b_hi and d_hi >= d > 0):
        raise ArithmeticError("Cannot justify enclosure signs")
    return Interval(
        (a * b - 1) * d - 2 * (a_hi + b_hi) - 4,
        (a_hi * b_hi - 1) * d_hi - 2 * (a + b) - 4,
    )


def reduced_positive(u, z):
    """Sylvester's criterion on K − zI. The radicals cancel exactly."""
    a, b, d = diagonal(u, z)
    second = a * b - 1
    return a > 0 and second > 0 and second * d - 2 * (a + b) - 4 > 0


def full_positive(u, z):
    """Test strict positivity of H − zI in the 56-dimensional occupation basis.

    Order by channel, then by column. Allowed hops are between adjacent orbitals,
    so no occupied orbital lies between them. The hopping matrix elements are −1.
    """
    check_u(u)
    if not isinstance(z, Q):
        raise TypeError("The spectral shift must be an exact fraction")
    # Start with the full shifted matrix, without using the three-class reduction.
    a = [[Q(0)] * len(STATES) for _ in STATES]
    for i, state in enumerate(STATES):
        a[i][i] = -z
        for p, q in combinations(state, 2):
            if p % 2 == q % 2:
                a[i][i] += 1 if p // 4 == q // 4 else u
        for p in state:
            q = p ^ 1
            if q not in state:
                target = tuple(sorted((set(state) - {p}) | {q}))
                a[i][INDEX[target]] = Q(-1)

    # Only the lower triangle is needed for symmetric elimination. A zero pivot
    # also fails strict positivity, so no division by a singular pivot occurs.
    for j, row in enumerate(a):
        pivot = row[j]
        if pivot <= 0:
            return False
        active = [k for k in range(j + 1, len(a)) if a[k][j]]
        for i in active:
            factor = a[i][j] / pivot
            for k in active:
                if k > i:
                    break
                a[i][k] -= factor * a[k][j]
    return True


def certify_ground(u, candidate):
    """Reject a bracket if either exact check on the full space fails."""
    if not full_positive(u, candidate.low) or full_positive(u, candidate.high):
        raise ArithmeticError("Full Hamiltonian rejects proposed energy interval")
    return candidate


def ground(u, iterations=60):
    """Enclose the ground energy in (low, high], returned as a closed interval."""
    check_u(u)
    if type(iterations) is not int or not 1 <= iterations <= 256:
        raise ValueError("iterations must be an integer from 1 to 256")
    # Positive repulsions and ≤ 3 hops per row give E0 ≥ −3.
    # The split-pair Rayleigh value u−1 is nonpositive.
    low, high = Q(-4), Q(0)
    for _ in range(iterations):
        mid = (low + high) / 2
        if reduced_positive(u, mid):
            low = mid
        else:
            high = mid
    return certify_ground(u, Interval(low, high))


def ordering(delta):
    if delta.high < 0:
        return "below"
    if delta.low > 0:
        return "above"
    return "unresolved"


def compare(start, stop=None, iterations=60):
    """Bound M_min − E0 for every u in the input interval, in hopping units."""
    if stop is None:
        stop = start
    check_u(start)
    check_u(stop)
    domain = Interval(start, stop)
    # Both energies are nondecreasing in u. We bound them separately, without
    # assuming monotonicity of their difference.
    left = ground(start, iterations)
    right = left if start == stop else ground(stop, iterations)
    energy = Interval(left.low, right.high)
    functional = Interval(mueller(start).low, mueller(stop).high)
    delta = Interval(functional.low - energy.high, functional.high - energy.low)
    return {
        "u": domain.pair(),
        "iterations": iterations,
        "ground": energy.pair(),
        "mueller_min": functional.pair(),
        "mueller_minus_ground": delta.pair(),
        "ordering": ordering(delta),
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=compare.__doc__)
    parser.add_argument("start", type=Q, help="exact decimal or rational in [0, 1]")
    parser.add_argument("stop", nargs="?", type=Q, help="optional upper end of u range")
    parser.add_argument("--iterations", type=int, default=60)
    args = parser.parse_args()
    try:
        print(json.dumps(compare(args.start, args.stop, args.iterations), indent=2))
    except ValueError as error:
        parser.error(str(error))
