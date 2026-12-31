"""Hamiltonian and congruence for the data graphics."""

from itertools import combinations
import numpy as np

# Independent 56-state construction with adjacent hopping partners.
states = list(combinations(range(8), 3))
hop = np.zeros((56, 56))
same = np.zeros(56)
facing = np.zeros(56)
for i, row in enumerate(states):
    for a, b in combinations(row, 2):
        if a % 2 == b % 2:
            if a // 4 == b // 4:
                same[i] += 1
            else:
                facing[i] += 1
    for a in row:
        if (a ^ 1) not in row:
            hop[i, states.index(tuple(sorted((set(row) - {a}) | {a ^ 1})))] = -1


def matrix(u):
    return hop + np.diag(same + u * facing)


def L(u):
    return (3 + 9 * u - 6 * np.sqrt(17)) / 8


def shifted(u):
    return matrix(u) - np.eye(56) * L(u)


def slopes():
    a, v = np.linalg.eigh(shifted(0))
    assert a.min() > 0
    S = (v / np.sqrt(a)) @ v.T
    return np.linalg.eigvalsh(S @ (shifted(1) - shifted(0)) @ S)
