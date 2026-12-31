"""Closed-form copper audit checks with no archived inputs or force engine."""

import math
import unittest

import numpy as np

from audit import contrasts, expand, prefactor, spectrum


class AuditTests(unittest.TestCase):
    def test_cubic_signed_displacements(self):
        # Center and six axis sites. Four orbit seeds can be read off by hand.
        x = np.vstack([np.zeros((1, 3)), np.eye(3), -np.eye(3)])
        d = x.size
        # Identical isotropic springs from the center to each axis site.
        star = np.column_stack((np.full(6, -1.0), np.eye(6)))
        expected = np.kron(star.T @ star, np.eye(3))
        rows = np.stack([-expected[:, 0], -expected[:, 3], expected[:, 3], -expected[:, 4]]) * 0.001
        # Add a finite-step even force term to both signs of a radial probe.
        rows[1:3, 3] += 3.0e-7
        H = expand(x, rows, False, 10)
        self.assertEqual(H.shape, (d, d))
        np.testing.assert_allclose(H, expected, atol=1.0e-13, rtol=0)
        with self.assertRaises(ValueError):
            expand(x, rows[:3], False, 10)
        x[2, 2] += 0.01
        with self.assertRaises(ValueError):
            expand(x, rows, False, 10)

    def test_orthogonal_contrasts(self):
        n = 9
        T = np.tile(np.eye(3), (n, 1))
        Q = contrasts(np.eye(3 * n))
        np.testing.assert_allclose(Q.T @ Q, np.eye(3 * n) - T @ T.T / n, atol=1e-14)
        np.testing.assert_allclose(Q @ Q.T, np.eye(3 * n - 3), atol=1e-14)
        np.testing.assert_allclose(Q @ T, 0, atol=1e-14)

    def test_known_ratio_and_mass(self):
        # Two sites with three relative eigenvalues. Only the first changes sign.
        def pair(values):
            return np.kron(np.array([[1.0, -1.0], [-1.0, 1.0]]) / 2, np.diag(values))

        a = pair([4.0, 9.0, 25.0])
        b = pair([-36.0, 9.0, 25.0])
        base = spectrum(a, False)
        saddle = spectrum(b, True)
        nu = prefactor(base, saddle)
        self.assertEqual((base["positive"], saddle["positive"]), (3, 2))
        self.assertAlmostEqual(base["gap"], 4.0)
        self.assertAlmostEqual(saddle["gap"], 9.0)
        self.assertAlmostEqual(saddle["lowest"], -36.0)
        expected = (
            2
            * math.sqrt(1.602176634e-19 / (1e-20 * 63.546 * 1.66053906660e-27))
            / (2 * math.pi * 1e12)
        )
        self.assertAlmostEqual(nu, expected, places=13)
        self.assertAlmostEqual(
            prefactor(spectrum(a, False, 4 * 63.546), spectrum(b, True, 4 * 63.546)),
            nu / 2,
        )
        for inputs in (
            (b, False),
            (pair([-1.0, -2.0, 3.0]), True),
            (pair([0.0, 1.0, 2.0]), False),
            (a.astype("f"), False),
        ):
            with self.assertRaises(ValueError):
                spectrum(*inputs)
        with self.assertRaises(ValueError):
            prefactor(saddle, base)


if __name__ == "__main__":
    unittest.main()
