"""Independent numerical checks in column-first orbital order.

The branch decisions in bounds.py never consume these floating-point results.
"""

from itertools import combinations

import numpy as np


def _operators():
    # Spin orbital bits are (column, row, spin) from high to low. A hop flips
    # the column, so its sign now depends on the occupied orbitals in between.
    states = tuple(combinations(range(8), 3))
    many = np.zeros((56, 56))
    same = np.zeros(56)
    facing = np.zeros(56)
    for i, state in enumerate(states):
        for a, b in combinations(state, 2):
            if a // 4 == b // 4:
                if a // 2 == b // 2:
                    same[i] += 1
                else:
                    facing[i] += 1
        for position, a in enumerate(state):
            b = a ^ 4
            if b not in state:
                target = tuple(sorted((set(state) - {a}) | {b}))
                sign = (-1) ** (position + target.index(b))
                many[states.index(target), i] -= sign
    if not np.array_equal(many, many.T) or not (many.min() == -1 and many.max() == 1):
        raise ArithmeticError("Invalid fermionic hops")
    return many, same, facing


HOP, SAME, FACING = _operators()


def dense(u):
    """Return E₀, reduced E₀, Müller at the attaining density, and analytic L."""
    hamiltonian = HOP + np.diag(SAME + u * FACING)
    e0 = np.linalg.eigvalsh(hamiltonian)[0]
    z = -np.sqrt(2.0)
    reduced = np.array([[1 + 2 * u, -1, z], [-1, 1, z], [z, z, u - 1]])
    e3 = np.linalg.eigvalsh(reduced)[0]

    # Build the one-body operators and evaluate the functional directly.
    h = np.zeros((8, 8))
    w = np.zeros_like(h)
    for i in range(8):
        h[i, i ^ 4] = -1
        for j in range(8):
            if i // 4 == j // 4:
                w[i, j] = 1 if i // 2 == j // 2 else u
    c = (1 + np.sqrt(17.0)) / 4
    y = np.sqrt(3 / (c * c + 1))
    x = c * y
    root = (x * np.eye(8) - y * h) / np.sqrt(8)
    gamma = root @ root
    if (
        abs(np.trace(gamma) - 3) > 1e-13
        or np.linalg.eigvalsh(root).min() < 0
        or np.linalg.eigvalsh(gamma).max() > 1
    ):
        raise ArithmeticError("Inadmissible attaining density")
    rho = np.diag(gamma)
    functional = np.trace(h @ gamma) + 0.5 * (rho @ w @ rho - np.sum(w * root**2))
    minimum = 9 * (1 + u) / 8 - 3 * c
    return tuple(float(v) for v in (e0, e3, functional, minimum))
