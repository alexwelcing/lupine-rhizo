import unittest
from fractions import Fraction

import numpy as np
from avoid import audit
from dispersion import cartesian, stars, symmetry_residual
from exact import bareiss, bernstein, count, isolate
from fingerprint import key
from information import TWINS, fourth
from lattice import ROOT, canonical, freq, masses, matrices, pairs, read, split
from moments import triple
from paths import broken


class Tests(unittest.TestCase):
    def test_inertia(self):
        det, signs = bareiss([[2, 3], [3, 2]])
        self.assertEqual((det, count(signs)), (-5, 1))
        for m in ([[0, 1], [1, 0]], [[1, 2], [3, 1]]):
            with self.assertRaises(ValueError):
                bareiss(m)

    def test_contacts(self):
        # (3t - 1)(3t - 2), sampled at 0, 1/2 and 1.
        intervals = isolate(bernstein([8, -1, 8]))
        self.assertEqual(len(intervals), 2)
        for j, (left, right) in enumerate(intervals, 1):
            self.assertTrue(Fraction(left) < Fraction(j, 3) < Fraction(right))
        with self.assertRaises(ValueError):
            isolate(bernstein([0, 1]))

    def test_refuse_mass_and_force_violations(self):
        for kind in ("mass", "bond"):
            k, a, b = broken("tersoff", kind)
            for m in (a, b):
                with self.assertRaisesRegex(ValueError, "mirror"):
                    split(k, m)

    def test_no_missing_interval(self):
        r = read("avoidance.json")[0]
        r["cover"].pop(0)
        with self.assertRaisesRegex(ValueError, "partition"):
            audit(r)

    def test_residual_ambiguity(self):
        for a, b in TWINS:
            self.assertNotEqual(canonical(a), canonical(b))
            self.assertEqual(pairs(a), pairs(b))
            self.assertTrue(np.array_equal(triple(a), triple(b)))
            self.assertNotEqual(fourth(a), fourth(b))
            self.assertNotEqual(key(a), key(b))

    def test_bad_mask(self):
        for code in (-1, 65536, 1.25):
            with self.assertRaises(ValueError):
                key(code)

    def test_phase_sign(self):
        g = stars(ROOT / "qe" / "fine")
        self.assertLess(symmetry_residual(cartesian(g)), 1e-4)
        self.assertGreater(symmetry_residual(cartesian(g, -1)), 0.1)

    def test_full_reference(self):
        k, _ = matrices("fine")
        for c in (17767, 19909):
            m = masses(c)
            np.testing.assert_allclose(
                freq(k, m)[2:], np.sort(split(k, m).ravel())[2:], atol=1e-7, rtol=0
            )


if __name__ == "__main__":
    unittest.main()
