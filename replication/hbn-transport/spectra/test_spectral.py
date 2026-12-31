import json
import unittest
from itertools import combinations

import numpy as np
import spectral as s


class OpticalTests(unittest.TestCase):
    def test_mask_probabilities(self):
        for c in (507, 37230):
            clean = s.disorder(c, "maxent_0")
            self.assertTrue(np.array_equal(clean, c == s.CODES))
            random = s.disorder(c, "maxent_0.5")
            self.assertTrue(np.allclose(random, 1 / 12870))
            for q in s.RATES:
                per_site = s.disorder(c, f"maxent_{q:g}") @ (s.mask(c) != s.BITS)
                np.testing.assert_allclose(per_site, q, atol=1e-10)
            self.assertEqual(np.count_nonzero(s.disorder(c, "one_exchange")), 64)
        for p in (-0.1, 0.51):
            with self.assertRaises(ValueError):
                s.coefficients(p)

    def test_edges(self):
        edges = s.edges()
        self.assertEqual(len({tuple(sorted(e)) for e in edges}), 48)
        self.assertTrue((np.bincount(edges.ravel()) == 6).all())

    def test_small_shell_identity(self):
        # Independent small-slice enumeration of the alternating-inclusion coefficient.
        for n in range(1, 5):
            for j in range(1, n + 1):
                vals = np.zeros(n + 1, dtype=int)
                for c in combinations(range(2 * n), n):
                    h = set(c)
                    k = sum(i >= n for i in c)
                    prod = 1
                    for r in range(j):
                        prod *= int(r in h) - int(r + n in h)
                    vals[k] += prod
                self.assertEqual(vals.tolist(), s.response_factor(n, j))

    def test_fourth(self):
        data = s.attenuation()
        self.assertEqual(data["fourth_shell_numerators"], [1, 12, -22, -36, 90, -36, -22, 12, 1])
        self.assertAlmostEqual(data["maxent"][-1]["retention"], 0)

    def test_spectrum_symmetry(self):
        k, _ = s.average_stiffness("fine")
        a, b = [s.oscillator(k, s.masses(c), 1) for c in (5562, 37230)]
        xx = [s.sampled(np.array([u]), np.array([v]), *s.NOMINAL) for u, v in (a, b)]
        np.testing.assert_allclose(xx[0], xx[1], atol=1e-12, rtol=0)

    def test_perfect_and_random(self):
        ref = json.loads((s.HBN / "response.json").read_text())["fine"]["pairs"]
        saved = json.loads((s.HERE / "spectral.json").read_text())
        for j, letter in enumerate(s.CASES):
            for i, g in enumerate((4, 8)):
                v = saved["fine"]["profiles"][f"G{g}_L0"]["TV"][letter]
                self.assertAlmostEqual(v["maxent_0"], ref[j]["TV_4_8"][i], delta=2e-5)
                self.assertAlmostEqual(v["maxent_0.5"], 0, places=12)
            vv = saved["fine"]["profiles"]["G2_L7.6"]["TV"][letter]
            self.assertAlmostEqual(vv["patch_mix_0.125"], 0.75 * vv["maxent_0"])
            independent = saved["independent_flips"]["results"][letter]["TV"]
            self.assertAlmostEqual(independent[0], vv["maxent_0"])
            self.assertAlmostEqual(independent[-1], 0, places=12)
            for key, data in saved["fine"]["detectors"][letter].items():
                cap = saved["fine"]["ranks"][letter][key]["single_orbit_ceiling"]
                self.assertLessEqual(data["accuracy_one"], cap + 1e-10)

    def test_mirror_guard(self):
        result = s.mirror()
        self.assertAlmostEqual(result["maxent_0"]["both_pass"], 1)
        self.assertAlmostEqual(result["one_exchange"]["both_fixed"], 0)
        self.assertAlmostEqual(result["maxent_0.5"]["both_fixed"], (150 / 12870) ** 2)


if __name__ == "__main__":
    unittest.main()
