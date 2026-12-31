"""Mass-weighted frequencies from a basis orthogonal to rigid translations."""

import argparse
import sys
from pathlib import Path

import numpy as np
from scipy.linalg import eigvalsh

from relax import BOXES, check, evaluate, ideal, peak


def mass(types):
    return np.where(types == 1, 69.723, 14.007)


def spectrum(H, types):
    m = mass(types)
    weights = np.repeat(1 / np.sqrt(m), 3)
    matrix = H.toarray()
    matrix *= weights[:, None]
    matrix *= weights[None, :]
    v = np.sqrt(m / m.sum())
    translations = np.kron(v[:, None], np.eye(3))
    check(peak(matrix @ translations) < 1e-10, "Nonzero rigid translations")
    # Reflect the normalized mass vector onto -e_0. Use three copies of
    # this orthogonal map, then discard the known translation coordinates.
    v[0] += 1
    U = np.kron((v / np.linalg.norm(v))[:, None], np.eye(3))
    check(peak((translations - 2 * U @ (U.T @ translations))[3:]) < 1e-13, "Bad complement")
    matrix -= 2 * U @ (U.T @ matrix)
    matrix -= 2 * (matrix @ U) @ U.T
    reduced = matrix[3:, 3:]
    check(peak(matrix[:3]) < 1e-10 and peak(reduced - reduced.T) < 1e-10, "Projection failed")
    return eigvalsh((reduced + reduced.T) * 0.5, driver="evd", check_finite=True)


def generate(folder):
    out = {}
    for key in BOXES:
        _, side, types = ideal(key)
        with np.load(folder / (key + ".npz"), allow_pickle=False) as z:
            out[key] = np.array([spectrum(evaluate(x, side, types)[2], types) for x in z["x"]])
        print(key, out[key].shape, out[key].min(), file=sys.stderr, flush=True)
    with (folder / "eigenvalues.npz").open("xb") as output:
        np.savez_compressed(output, **out)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder", type=Path)
    generate(p.parse_args().folder)
