"""Small controls for signs, inertia, angle labels, counts and interval logic."""

import json
import unittest
from fractions import Fraction

import numpy as np
from avoid import verify
from exact import bareiss, bernstein, count, isolate
from pencil import EXCHANGE, ROOT, full, mass, split
from reduction import parity_ok, placements, queries, runs
from transfer import count_area


class RotorChecks(unittest.TestCase):
    def test_interpolation(self):
        # Two roots, 1/5 and 3/5, and no aggregate sign change at the endpoints.
        intervals = isolate(bernstein([3, Fraction(-3, 4), 8]))
        self.assertEqual(len(intervals), 2)
        for pair, k in zip(intervals, [1, 3], strict=True):
            a, b = map(Fraction, pair)
            self.assertLess(a, Fraction(k, 5))
            self.assertGreater(b, Fraction(k, 5))
        with self.assertRaises(ValueError):
            isolate(bernstein([1, 0, 1]))

    def test_counts(self):
        rng = np.random.default_rng(58123)
        for size in (3, 8, 12):
            x = rng.integers(-10, 11, (size, size))
            a = x + x.T + np.eye(size, dtype=int)
            det, s = bareiss(a)
            self.assertEqual(count(s), int((np.linalg.eigvalsh(a) < 0).sum()))
            self.assertEqual(det < 0, count(s) % 2 == 1)
        with self.assertRaises(ValueError):
            bareiss([[0, 1], [1, 0]])
        with self.assertRaises(ValueError):
            bareiss([[1, 0], [1, 1]])

    def test_identity(self):
        k = full(split("primary")[0])
        np.testing.assert_allclose(k @ EXCHANGE, EXCHANGE @ k, atol=1e-8)
        for name in ("paired", "force", "tag", "flip"):
            a, b = placements(name)
            for m in (a, b):
                diag = np.diag(m)
                self.assertEqual(parity_ok(a, b), np.array_equal(diag @ EXCHANGE, EXCHANGE @ diag))
        with self.assertRaises(ValueError):
            mass([10])

    def test_tag(self):
        k = full(split("primary")[0])
        a, b = placements("tag")
        with self.assertRaises(ValueError):
            queries(k, a, b, arm="parity")

        def counts(kind, arm):
            return queries(k, *placements(kind), np.array([0.210]), arm)[0].item()

        self.assertEqual(counts("tag", "full"), counts("tag", "eliminate"))
        self.assertNotEqual(counts("tag", "full"), counts("force", "parity"))

    def test_singular_passive(self):
        a, b = placements("paired")
        from reduction import Q

        with self.assertRaises(ValueError):
            queries(Q**2 * np.diag(a / 1e6), a, b, arm="eliminate")

    def test_bad_cover(self):
        cover = json.loads((ROOT / "avoidance.json").read_text())["cover"]
        with self.assertRaises(ValueError):
            verify(cover[1:])
        with self.assertRaises(ValueError):
            verify([])

    def test_ranking_controls(self):
        import ranking

        data = json.loads((ROOT / "ranking.json").read_text())
        with self.assertRaisesRegex(ValueError, "missing carbon"):
            ranking.verify(data[:-1])
        data[0]["cover"][0][0] += 1
        with self.assertRaisesRegex(ValueError, "invalid cover"):
            ranking.verify_one(data[0])
        data[0]["cover"][0][0] -= 1
        data[0]["lower"] = 100000
        with self.assertRaisesRegex(ValueError, "30th too low"):
            ranking.verify_one(data[0])

    def test_area_and_runs(self):
        self.assertAlmostEqual(
            count_area(np.array([3.0, 3.0, 8.0]), np.array([2.0, 3.0, 11.0])), 2.0
        )
        self.assertEqual(runs(np.array([1, 1, 2, 1])), [[0, 1, 1], [2, 2, 2], [3, 3, 1]])


if __name__ == "__main__":
    unittest.main()
