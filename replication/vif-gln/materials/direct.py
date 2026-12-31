"""Real-space cross-check of the reciprocal-space crowding calculation."""

from itertools import product
import numpy as np
from panel import SIGMA


def direct(frames):
    first = frames[0]
    cell = np.array(first["cell_angstrom"])
    site = np.array(first["positions_angstrom"])[1:]
    lithium = site[np.array(first["symbols"])[1:] == "Li"]
    lower = np.linalg.svd(cell, compute_uv=False)[-1]
    radius = 10 * SIGMA
    n = int(np.ceil(radius / lower + 0.5))
    shifts = np.array(list(product(range(-n, n + 1), repeat=3)))

    def density(x):
        f = (lithium - x) @ np.linalg.inv(cell)
        offsets = (f - np.rint(f))[:, None] + shifts
        d2 = np.sum((offsets @ cell) ** 2, axis=-1)
        return np.exp(-d2[d2 <= radius**2] / (2 * SIGMA**2)).sum() / (2 * np.pi * SIGMA**2) ** 1.5

    return max(density(frame["positions_angstrom"][0]) for frame in frames)
