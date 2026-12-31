"""Check the finite two-row specialization of VIF.Partner.partner_floor.

Run python -B partner_check.py with NumPy. See identity.md for the argument
on the interval. Floating point does not certify the crossing bracket.
"""

import json
from itertools import product
from math import sqrt

import numpy as np

TOL = 2e-13
# Gökmen's Orb ordering is (column, row, spin). Pair entries use C order.
ORB = tuple(product(range(2), repeat=3))
U = sorted({i / 100 for i in range(101)} | {0.808240087239, 0.808240087240})


def check():
    errors = {}

    def close(name, seen, expected):
        delta = float(np.max(np.abs(np.asarray(seen) - expected)))
        if not np.isfinite(delta) or delta > TOL:
            raise ArithmeticError(f"{name}: residual {delta}")
        errors[name] = max(errors.get(name, 0.0), delta)

    def positive(name, matrix):
        close(name + "_symmetric", matrix, matrix.T)
        least = float(np.linalg.eigvalsh(matrix)[0])
        if not np.isfinite(least) or least < -TOL:
            raise ArithmeticError(f"{name}: minimum eigenvalue {least}")

    eye = np.eye(8)
    r = np.full(8, 3 / 8)
    h = np.zeros((8, 8))
    for i, (col, row, spin) in enumerate(ORB):
        h[i, ORB.index((1 - col, row, spin))] = -1
    c = (1 + sqrt(17)) / 4
    # One identical two-column block per (row, spin), interleaved in Orb order.
    s = sqrt(3 / (8 * (1 + c**2))) * (c * eye - h)
    gamma = s @ s
    positive("root", s)
    positive("density", gamma)
    positive("pauli_slack", eye - gamma)
    close("trace", np.trace(gamma), 3)
    rho = np.diag(gamma)
    close("density_diagonal", rho, r)

    # Column states are 00, 01, 10, 11 for each ordered channel pair.
    # Each row below defines a linear functional on this complex vector.
    plus, cross, minus, odd = np.array(
        [[1, 0, 0, 1], [0, 1, 1, 0], [1, 0, 0, -1], [0, 1, -1, 0]]
    ) / sqrt(2)
    forms = np.vstack((cross - plus / c, plus, minus, odd))
    groups = []
    for a, b in product(product(range(2), repeat=2), repeat=2):
        at = [8 * ORB.index((i, *a)) + ORB.index((j, *b)) for i, j in product(range(2), repeat=2)]
        groups.append((at, a[0] == b[0]))

    for u in U:
        W = np.zeros((8, 8))
        for i, a in enumerate(ORB):
            for j, b in enumerate(ORB):
                if a[0] == b[0]:
                    W[i, j] = 1 if a[1] == b[1] else u
        positive("W", W)
        v = 3 * (1 + u) / 4
        close("potential", W @ r, v)
        g = h + np.diag(W @ r)  # B = 0
        pair = np.kron(g, eye) + np.kron(eye, g.T) - np.diag(W.ravel())
        close("partner_symmetric", pair, pair.T)
        levels = np.linalg.eigvalsh(pair)

        # Of 16 ordered channel pairs, 8 have the same row and 8 differ.
        predicted = []
        for w in (1, u):
            d = sqrt(w * w + 16)
            predicted.extend([2 * v + x for x in (-w, 0, (-w - d) / 2, (-w + d) / 2)] * 8)
        close("partner_spectrum", levels, np.sort(predicted))
        t = 2 * v - 2 * c
        # Equality of matrices tests the sum of squares on all complex vectors
        # at the sampled input, up to the specified numerical tolerance.
        sos = np.zeros_like(pair)
        for at, same_row in groups:
            w = 1 if same_row else u
            weights = [2 * c, 1 - w, 2 * c - w, 2 * c]
            if min(weights) < 0:
                raise ArithmeticError("Negative square coefficient")
            sos[np.ix_(at, at)] = forms.T @ np.diag(weights) @ forms
        close("sum_of_squares", sos, pair - t * np.eye(64))
        close("partner_floor", levels[0], t)
        close("pair_equality", pair @ s.ravel(), t * s.ravel())
        close("pair_action", g @ s + s @ g - W * s, t * s)
        lower = 1.5 * t - 0.5 * (r @ W @ r)
        exact = 9 * (1 + u) / 8 - 3 * c
        value = np.trace(h @ gamma) + 0.5 * (rho @ W @ rho) - 0.5 * np.sum(W * s**2)
        close("floor_formula", lower, exact)
        close("saturation", value, lower)

    return {
        "passed": True,
        "partner_dimension": 64,
        "inputs": len(U),
        "included": [0, 0.808240087239, 0.808240087240, 0.98, 1],
        "max_occupation": float(np.linalg.eigvalsh(gamma)[-1]),
        "absolute_tolerance": TOL,
        "max_abs_residuals": errors,
    }


if __name__ == "__main__":
    print(json.dumps(check(), indent=2, sort_keys=True))
