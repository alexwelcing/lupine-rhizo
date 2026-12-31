import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
import numpy as np

from geometry import ideal
from probe import inspect


class Probe(unittest.TestCase):
    def test_walkthrough(self):
        rows = list(inspect("W96", compare=True))
        self.assertEqual(
            [r["answer"]["route"] for r in rows[:-1]],
            ["setup", "reuse", "patch", "patch", "mirror", "sparse"],
        )
        self.assertEqual(rows[-1]["status"], "outside_model")
        self.assertTrue(all(r["dense_comparison"]["ok"] for r in rows[1:-1]))
        self.assertFalse(rows[2]["unguarded_mirror_comparison"]["ok"])

    def test_additional_demo_boxes(self):
        for key in ("W256", "Z384"):
            rows = list(inspect(key))
            self.assertEqual(len(rows), 7)
            self.assertTrue(all(r["status"] == "computed" for r in rows[1:-1]))
            self.assertEqual(rows[-1]["status"], "outside_model")

    def test_reorder_and_invalid_ids(self):
        x, side, t = ideal("Z64")
        order = np.random.default_rng(152).permutation(len(t))
        x[1, 0] += 0.01
        with TemporaryDirectory() as d:
            p = Path(d) / "frames.npz"
            np.savez(p, x=x[None, order], types=t[order], side=side, ids=order)
            row = list(inspect("Z64", p, True))[-1]
            self.assertTrue(row["dense_comparison"]["ok"])
            order[0] = order[1]
            np.savez(p, x=x[None, order], types=t[order], side=side, ids=order)
            with self.assertRaises(ValueError):
                list(inspect("Z64", p))


if __name__ == "__main__":
    unittest.main()
