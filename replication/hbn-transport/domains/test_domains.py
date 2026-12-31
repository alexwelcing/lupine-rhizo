"""Independent invariance, envelope, quadrature and refusal checks."""

import unittest
from fractions import Fraction
from math import pi

from counting import attenuation, stationarity
from domain import (
    PAIRS,
    REGIMES,
    P,
    draw,
    encode,
    guard,
    masses,
    matrices,
    measured,
    np,
    product,
    projection,
    repeated,
)
from scaling import coefficients, width_fraction
from verify_domains import compare, load


class Checks(unittest.TestCase):
    def test_refuse(self):
        k = matrices("tersoff_12")[0]
        x = repeated(507)
        guard(k, x)
        with self.assertRaises(ValueError):
            guard(k, draw(507, "swap_1", 1))
        v = np.zeros(len(k))
        v[[0, 288]] = (1, -1)
        with self.assertRaises(ValueError):
            guard(k + np.outer(v, v), x)

    def test_unfold(self):
        k = matrices("extep_12")[0]
        a, w, u = measured(k, masses(encode(draw(5100, "mosaic", 0)), 12))
        y, d = projection(a, u)
        np.testing.assert_allclose(P.T @ P, np.eye(64), atol=1e-14)
        np.testing.assert_allclose(y, ((P.T @ u) ** 2).sum(0) / 64, atol=1e-14)
        self.assertAlmostEqual(y @ (w * w), np.trace(P.T @ a @ P) / 64, places=6)
        self.assertAlmostEqual(
            d,
            np.linalg.norm((np.eye(576) - P @ P.T) @ a @ P) / np.linalg.norm(a @ P),
            places=12,
        )

    def test_folded_spectrum(self):
        for m in ("tersoff", "extep"):
            code = 2034
            a, w, u = measured(matrices(m + "_12")[0], masses(encode(repeated(code)), 12))
            y, d = projection(a, u)
            _, ref, _ = measured(matrices(m)[0], masses(code))
            self.assertLess(d, 1e-10)
            # For each eigenvector with appreciable projected mass, a small-cell
            # frequency must be present. Repeated levels may split that weight.
            delta = abs(w[:, None] - ref)
            self.assertLess(delta[y > 1e-8].min(1).max(), 1e-5)
            self.assertLess(delta[y > 1e-8].min(0).max(), 1e-5)

    def test_lorentzian(self):
        x = np.linspace(-2000, 2000, 80001)

        def y(t):
            return 4 / (pi * ((x - t) ** 2 + 16))

        self.assertAlmostEqual(np.trapezoid(y(1) * y(7), x), product(6, 8), places=9)

    def test_disorder(self):
        for cond in REGIMES:
            h = draw(2034, cond, 1)
            self.assertEqual(h.sum(), 72)
            if cond.startswith("swap_"):
                self.assertEqual((h != repeated(2034)).sum(), 2 * int(cond[5:]))
            if cond == "mosaic":
                np.testing.assert_equal(h.reshape(3, 4, 3, 4).sum((1, 3)), 8)
        self.assertEqual(stationarity("swap_1")[0], 0)
        self.assertEqual(stationarity("mosaic")[0], Fraction(1, 16**8))

    def test_contrast(self):
        self.assertEqual(attenuation(0), 1)
        self.assertEqual(attenuation(72), 1)
        self.assertEqual(attenuation(4), attenuation(68))
        for p, v in zip("AB", (5, 3), strict=True):
            cf = coefficients(*PAIRS[p])
            self.assertEqual(width_fraction(cf, 4), Fraction(v, 16))
            with self.assertRaises(ValueError):
                width_fraction(cf, 6)
            a, b = load("scaling")[p]["one_swap_counts"].values()
            self.assertFalse(set(a) & set(b))
            for j in (a, b):
                self.assertEqual(sum(j.values()), 72**2)

    def test_reject_missing(self):
        for x in [[True], [1, 2], [0], [float("nan")]]:
            with self.assertRaises(ValueError):
                compare(x, [1])


if __name__ == "__main__":
    unittest.main()
