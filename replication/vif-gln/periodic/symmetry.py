"""Check the approximate AgNi reflection and try to refute exact count reuse."""

import itertools
import json
from fractions import Fraction
from pathlib import Path

import numpy as np
from spectral import EPS, TAU, FourierPath, project

HERE = Path(__file__).resolve().parent
AGNI = "first-B1-AgNi-random"
LEFT = np.array([19, 17, 51])
RIGHT = np.array([32, 17, 51])
DEN = 68
MIRROR = np.array([[-1, 0, 1], [0, 1, 0], [0, 0, 1]])


def geometry():
    """Exactly test the file's decimals, then fit a nearby Cartesian reflection."""
    raw = json.loads((HERE / "structures.json").read_text(), parse_float=Fraction)
    record = raw["structures"][AGNI]
    assert record["symbols"] == ["Ag", "Ni", "Ag", "Ni"]
    cell = np.array(record["cell"], dtype=object)
    sites = np.array(record["positions"], dtype=object)
    reciprocal = np.stack([np.cross(cell[i - 2], cell[i - 1]) for i in range(3)])
    volume = cell[0] @ reciprocal[0]
    reciprocal = reciprocal / volume
    assert np.array_equal(cell @ reciprocal.T, np.eye(3, dtype=int))

    # A non-lattice translation would exchange the two Ag sites. Its square must
    # then translate the original Ag site by an integer lattice vector.
    twice = 2 * (sites[2] - sites[0]) @ reciprocal.T
    assert any(x.denominator != 1 for x in twice)

    # Bound the first row of ANY lattice isometry with Cauchy-Schwarz.
    metric = cell @ cell.T
    assert all(metric[0, 0] * (v @ v) < 4 for v in reciprocal)
    rows = [r for r in itertools.product((-1, 0, 1), repeat=3) if r @ metric @ r == metric[0, 0]]
    assert rows == [(-1, 0, 0), (1, 0, 0)]
    assert all((r @ RIGHT - LEFT[0]) % DEN != 0 for r in rows)

    # The near-reflection fixes both Ag sites and exchanges the Ni sites.
    assert np.array_equal(MIRROR @ RIGHT, LEFT)
    assert np.array_equal(MIRROR @ MIRROR, np.eye(3))
    perm = [0, 3, 2, 1]
    cell, sites = cell.astype(float), sites.astype(float)
    u, _, vh = np.linalg.svd(np.linalg.solve(cell, MIRROR @ cell))
    rotation = u @ vh  # polar factor acting on Cartesian row vectors
    delta = sites @ rotation - sites[perm]
    delta -= delta[0].copy()
    shifts = np.rint(delta @ np.linalg.inv(cell)).astype(int)
    assert shifts.tolist() == [[0, 0, 0], [1, 0, -1], [0, 0, 0], [1, 0, 0]]
    errors = np.vstack((cell @ rotation - MIRROR @ cell, delta - shifts @ cell))
    mismatch = float(np.linalg.norm(errors, axis=1).max())
    assert 8e-6 < mismatch < 1e-5

    # Column a maps to row perm[a]. The q' phase compensates its image shift.
    phase = np.exp(-2j * np.pi * (shifts @ RIGHT) / DEN)
    permutation = np.eye(4)[:, perm]
    transform = np.kron(permutation * phase, rotation.T)
    wrong = np.kron(permutation, rotation.T)
    np.testing.assert_allclose(transform.conj().T @ transform, np.eye(12), rtol=0, atol=1e-12)
    return transform, wrong, mismatch


def direct(records, tag, i, q):
    with np.load(records / f"target-{tag}-{i}.npz", allow_pickle=False) as record:
        return project(record["phi"], record["tr"], record["B"], q, DEN)[0]


def audit(records):
    transform, wrong, mismatch = geometry()
    residuals, controls, spectral_deltas = [], [], []
    # Retrospective witnesses selected after inspecting the transition bands.
    witnesses = [(27934920, [0, 1]), (27957444, [1, 2])]
    scale = 10**8
    radius = 20 / scale
    margins = []
    for i in (0, 1):
        for a, b in [(19, 32), ("rect", "rect")]:
            left = direct(records, a, i, LEFT)
            right = direct(records, b, i, RIGHT)
            error = float(np.linalg.norm(right - transform @ left @ transform.conj().T, 2))
            control = float(np.linalg.norm(right - wrong @ left @ wrong.conj().T, 2))
            lam, mu = np.linalg.eigvalsh(left), np.linalg.eigvalsh(right)
            delta = float(abs(lam - mu).max())
            assert 1e-4 < delta <= error < 5.2e-4 and control > 38
            assert error + 2 * EPS < min(abs(lam - TAU))
            assert (lam < TAU).sum() == (mu < TAU).sum() == 1
            residuals.append(error)
            controls.append(control)
            spectral_deltas.append(delta)

        with np.load(records / f"{AGNI}_16_{i}.npz", allow_pickle=False) as src:
            path = FourierPath(np.fft.fftn(src["phi"], axes=(1, 2))[:, 4, 12])
        bands, _ = path.partition(0.25, 0.5)
        for numerator, expected in witnesses:
            for t, n in zip(
                (numerator / scale, (75000000 - numerator) / scale), expected, strict=True
            ):
                assert any(
                    r.count is None and r.lo < t - radius and t + radius < r.hi for r in bands
                )
                eig = np.linalg.eigvalsh(path.matrix(t))
                assert (eig < TAU).sum() == n and path.test_interval(t, radius, TAU) == n
                margins.append(float(min(abs(eig - TAU))))
    return {
        "exact_stored_lattice_match": False,
        "max_geometry_error_A": mismatch,
        "direct_comparisons": len(residuals),
        "max_mirror_residual_THz2": max(residuals),
        "min_unphased_residual_THz2": min(controls),
        "min_peak_spectrum_difference_THz2": min(spectral_deltas),
        "model_half_width": radius,
        "model_min_center_margin_THz2": min(margins),
        "model_witnesses": [
            {"t": x / scale, "reflected_t": (75000000 - x) / scale, "counts": counts}
            for x, counts in witnesses
        ],
    }


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Use unoptimized Python to keep all checks enabled.")
    print(json.dumps(audit(HERE / "records"), indent=2))
