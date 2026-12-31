"""Small counterexamples for disjoint-mask lower bounds and witnesses."""

import unittest

import numpy as np

from verify import certify, lower_bound


class CertificateTests(unittest.TestCase):
    def test_triangle_invalidates_pair_limit(self):
        with self.assertRaisesRegex(ValueError, "Triangle"):
            lower_bound([1, 2, 4], [6, 5, 3], np.array([[0, 1, 2]]))

    def test_other_image_can_find_a_partner(self):
        info = lower_bound([3, 1, 2], [0, 4, 2], np.array([[0, 0, 2], [0, 1, 2]]))
        self.assertEqual(info["isolated_seeds"], 1)
        self.assertEqual(info["lower"], 2)

    def test_reject_bad_schedule(self):
        masks = [1, 3, 4]
        loc = np.array([[0, 1, 2]])
        a, b, c = [(i, 0) for i in range(3)]
        self.assertEqual(certify([[a, c], [b]], masks, loc), 2)
        for proposal in ([[a, b], [c]], [[a, c], [a]], [[a, c]], [[a, c], [(1, -1)]]):
            with self.assertRaises(ValueError):
                certify(proposal, masks, loc)


if __name__ == "__main__":
    unittest.main()
