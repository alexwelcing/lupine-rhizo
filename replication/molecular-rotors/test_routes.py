"""Synthetic equivariant force law and adversarial tests for the archive replay."""

import json
import unittest

import numpy as np
from molecule import NUMBERS, ROOT, start
from routes import STEP, actions, broken, closed, recover, schedule, stream
from verify import expand, explicit, load, measure_state, timing


class RouteTests(unittest.TestCase):
    def test_swap_with_fixed_sites_and_negative_sign(self):
        # Four equivalent H sites around C with N on the z axis.
        x = np.array([[1.0, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 0], [0, 0, 1.5]])
        z = np.array([1, 1, 1, 1, 6, 7])
        group, keys = schedule(x, z, "orbit")
        self.assertEqual(len(group), 8)
        self.assertTrue(any(op[0] == 2 * (3 * 3 + 1) + 1 for op in group))
        self.assertTrue(any(op[24] == 26 for op in group))
        self.assertLess(len(keys), 2 * x.size)

        def law(y):
            r = y[:, None, :] - y[None, :, :]
            return 0.0, ((1 + (r * r).sum(2))[:, :, None] * r * (z[:, None] * z)[..., None]).sum(1)

        a, w, log_direct = stream(law, x, z, "direct")
        b, v, m = stream(law, x, z, "orbit")
        np.testing.assert_allclose(
            recover(group, keys, b), (a[::2] - a[1::2]).T / (2 * STEP), atol=1e-9
        )
        np.testing.assert_allclose(w, v, atol=1e-9)
        self.assertAlmostEqual(log_direct, m, places=8)

    def test_species_and_orientations(self):
        x = start()
        z = NUMBERS.copy()
        self.assertEqual(len(actions(x + 4.0, z)), 2)
        z[10] = 6
        self.assertEqual(len(actions(x, z)), 1)
        self.assertEqual(len(actions(broken(x), NUMBERS)), 1)
        # No signed permutation represents the twofold axis in a generic frame.
        basis = np.linalg.qr(np.random.default_rng(22).normal(size=(3, 3)))[0]
        self.assertEqual(len(actions(x @ basis, NUMBERS)), 1)
        self.assertEqual(len(actions(np.zeros_like(x), NUMBERS)), 1)
        self.assertFalse(closed(np.array([[0, 1, 2], [1, 2, 0]])))

    def test_incomplete_and_nonfinite(self):
        x = start()
        group, k = schedule(x, NUMBERS, "orbit")
        with self.assertRaises(ValueError):
            recover(group, k[:-1], np.zeros((77, 78)))
        with self.assertRaises(ValueError):
            recover(group, k, np.full((78, 78), np.nan))
        with self.assertRaises(ValueError):
            explicit(np.zeros((155, 78)))
        with self.assertRaises(ValueError):
            expand(np.zeros((156, 78)))

    def test_timing_order_and_counts(self):
        for key, invalid in (("arm", "both"), ("calls", 0), ("wall", np.nan), ("pair", 1)):
            r = json.loads((ROOT / "timing.json").read_text())
            r["trials"][0][key] = invalid
            with self.assertRaises(ValueError):
                timing(r)

    def test_modified_gradient_fails_score_replay(self):
        a = load(ROOT / "trials.npz")
        x = load(ROOT / "structures.npz")["minimum"]
        a["0_orbit_minimum"][3, 4] += 0.01
        with self.assertRaises(ValueError):
            measure_state("minimum", x, a)


if __name__ == "__main__":
    unittest.main()
