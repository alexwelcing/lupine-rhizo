"""Independent limits and challenge cases for the Yuan reanalysis."""

import unittest

import numpy as np
from heat import first_sustained, fit, hankel_laplace, invariance, layer, model
from replay import paper, raman, transient


class Yuan(unittest.TestCase):
    def test_half_space(self):
        # Hankel-Laplace impulse of a homogeneous, uncoated half-space.
        t = np.geomspace(1e-10, 2.8e-6, 22)
        cv = 2200 * 740
        kz, kr, w = 3.5, 585, 41e-6
        exact = 1 / np.sqrt(np.pi * t * kz * cv) / (1 + 8 * kr * t / (cv * w**2))
        for n, m, tolerance in [(14, 22, 3e-6), (19, 42, 1e-9)]:
            s, f, q = hankel_laplace(t, w, n, m)
            _, z = layer(s, q, kz, kr, 1, cv)
            h = np.real((f * z).sum((1, 2)))
            np.testing.assert_allclose(h, exact, rtol=tolerance, atol=0)

    def test_exact_nuisance_symmetry(self):
        self.assertLess(invariance()["max_delta_compensated"], 1.0e-9)

    def test_negative_control(self):
        t, v = transient()
        v[10] = np.nan
        with self.assertRaises(ValueError):
            fit(t, v)
        with self.assertRaises(ValueError):
            model(t[::-1])
        with self.assertRaises(ValueError):
            model(t)([400, 0, 40])

    def test_inverse_consistency(self):
        t = np.geomspace(20, 2500, 80)
        expected = np.array([460.0, 4.5, 45.0])
        signal = model(t)(expected)
        result = fit(t, signal)
        recovered = [result[k] for k in ("kr_W_mK", "kz_W_mK", "R_m2K_GW")]
        np.testing.assert_allclose(recovered, expected, rtol=2e-5)

    def test_sustained(self):
        t = np.arange(4)
        s = np.array([[0.0, 0, 0], [1, 0, 0], [0.2, 1, 0.8], [-0.7, 0.4, 0.5]])
        self.assertEqual(first_sustained(t, s), 3.0)
        with self.assertRaises(ValueError):
            first_sustained(t[:-1], s[:-1])

    def test_peak_width_disagreement(self):
        for entry, row in zip(raman(paper()), paper(), strict=True):
            self.assertEqual(round(entry["center_cm"]), row[1])
            self.assertGreater(abs(entry["width_minus_text_cm"]), 0.75)
