"""Numerically check both sides of the formal Ewald identity on a skewed triclinic cell."""
import itertools, math
import numpy as np
cell = np.array([[4.1, 0.0, 0.0], [1.7, 3.6, 0.0], [-1.1, 0.9, 5.2]])   # rows = cell vectors
recip = np.linalg.inv(cell).T                                          # cell_i . recip_j = delta_ij (no 2 pi)
assert np.allclose(cell @ recip.T, np.eye(3))
V = abs(np.linalg.det(cell))
rng = range(-9, 10)
n = np.array(list(itertools.product(rng, rng, rng)), float)
for alpha in (0.05, 0.3, 1.2):
    for r in (np.zeros(3), np.array([0.7, -1.3, 2.2])):
        lhs = np.exp(-alpha * ((r + n @ cell) ** 2).sum(1)).sum()
        G = n @ recip
        rhs = ((math.pi / alpha) ** 1.5 / V * np.exp(-math.pi**2 * (G**2).sum(1) / alpha) * np.exp(2j * math.pi * (G @ r))).sum()
        print(f"alpha={alpha:<5} r={r}: real-space {lhs:.12f}  reciprocal {rhs.real:.12f}  |diff| {abs(lhs-rhs):.1e}")
