"""Analytic synthetic controls, independent of any particular electronic model."""

import math
import unittest

import numpy as np
from modecheck import inspect_state


class MomentumTest(unittest.TestCase):
    def setUp(self):
        self.x = np.array([[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 2.0, 0.0]])
        self.z = np.array([1, 6, 7])
        self.m = np.array([1.008, 12.011, 14.007])
        self.M = np.diag(np.repeat(self.m, 3))
        # The pair extension gradient annihilates all rigid motions.
        self.g = np.array([-1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0])
        self.inv_mass = 1 / self.m[0] + 1 / self.m[1]
        self.bond = np.outer(self.g, self.g) / self.inv_mass

    def test_positive_unequal_masses(self):
        hessian = 4 * self.M + 5 * self.bond
        r = inspect_state(self.x, self.z, hessian)
        np.testing.assert_allclose(r["values"], [4.0, 4.0, 9.0], atol=2e-13)
        self.assertEqual(r["negative"], 0)
        hz = math.sqrt(1.602176634e-19 / 1.66053906660e-27) * 1e10 / (2 * math.pi)
        self.assertAlmostEqual(r["log_product"], math.log(12 * (hz / 1e12) ** 3), places=11)
        self.assertAlmostEqual(r["lowest_cm"], 2 * hz / 29979245800, places=8)

    def test_negative_and_skew(self):
        hessian = self.M - 10 * self.bond
        hessian[0, 1] += 0.12
        hessian[1, 0] -= 0.12
        r = inspect_state(self.x, self.z, hessian)
        np.testing.assert_allclose(r["values"], [-9.0, 1.0, 1.0], atol=2e-13)
        self.assertEqual(r["negative"], 1)
        self.assertLess(r["lowest_cm"], 0)
        self.assertEqual(r["positive"], 2)
        self.assertAlmostEqual(
            r["log_product"],
            math.log(1.602176634e-19 / (1e-20 * 1.66053906660e-27 * (2 * math.pi * 1e12) ** 2)),
            places=12,
        )

    def test_rotations_and_translations_excluded(self):
        # Inject extreme stiffness along mass-covectors of all rigid directions.
        hessian = self.M + self.bond
        axes = np.eye(3)
        rigid = [np.tile(u, 3) for u in axes] + [np.cross(u, self.x).ravel() for u in axes]
        for j, mode in enumerate(rigid):
            y = self.M @ mode
            hessian += ((-1.0) ** j) * np.outer(y, y)
        r = inspect_state(self.x, self.z, hessian)
        np.testing.assert_allclose(r["values"], [1.0, 1.0, 2.0], atol=5e-13)

    def test_rotation_translation_permutation(self):
        rng = np.random.default_rng(8035)
        x = rng.normal(size=(26, 3))
        z = np.array([1] * 12 + [6] * 12 + [7] * 2)
        matrix = rng.normal(size=(78, 78))
        hessian = matrix @ matrix.T
        basis = np.linalg.qr(rng.normal(size=(3, 3)))[0]
        p = rng.permutation(26)
        orthogonal = np.kron(np.eye(26)[p], basis)
        old = inspect_state(x, z, hessian)
        new = inspect_state(x[p] @ basis.T + [6, -8, 10], z[p], orthogonal @ hessian @ orthogonal.T)
        self.assertEqual(len(old["values"]), 72)
        np.testing.assert_allclose(old["values"], new["values"], atol=5e-12, rtol=2e-12)
        self.assertAlmostEqual(old["log_product"], new["log_product"], places=9)

    def test_reject_degenerate_geometry_or_bad_input(self):
        with self.assertRaises(ValueError):
            inspect_state(self.x * [1, 0, 0], self.z, self.M)
        with self.assertRaises(ValueError):
            inspect_state(self.x, [1, 6, 8], self.M)
        with self.assertRaises(ValueError):
            inspect_state(self.x, self.z, self.M[:-1, :-1])
        self.M[0, 0] = np.nan
        with self.assertRaises(ValueError):
            inspect_state(self.x, self.z, self.M)


if __name__ == "__main__":
    unittest.main()
