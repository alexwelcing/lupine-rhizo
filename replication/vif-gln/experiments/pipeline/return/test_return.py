"""Numerical boundaries and negative controls for the new copper study."""

import copy
from pathlib import Path
import unittest

from verify import decision, clocks
from evidence import authenticate
from trial import design, ARMS, CELLS, HERE
import numpy as np


class Return(unittest.TestCase):
    def test_design(self):
        for k in CELLS:
            orders = [(r, order) for key, r, order in design() if key == k]
            self.assertEqual(sorted(r for r, _ in orders), list(range(1, 9)))
            self.assertEqual(sum(order[0] == ARMS[0] for _, order in orders), 4)

    def test_inclusive_and_exclusive_boundaries(self):
        record = dict(
            physical_checks=True,
            max_force=1e-8,
            max_raw=1e-5,
            max_log=1e-6,
            max_relative=1e-7,
            calls=[10, 8],
            wall=dict(wins=6, ratio=1.2),
        )
        self.assertTrue(decision(record)["met"])
        for label in ("max_force", "max_raw", "max_log", "max_relative"):
            d = dict(record)
            d[label] = np.nextafter(d[label], np.inf)
            self.assertFalse(decision(d)["met"])
        self.assertFalse(decision(dict(record, physical_checks=False))["met"])
        self.assertFalse(decision(dict(record, calls=[10, 9]))["met"])
        for k in ("wins", "ratio"):
            d = copy.deepcopy(record)
            d["wall"][k] -= 0.01
            self.assertFalse(decision(d)["cost"])

    def test_paired_order_and_negative_time(self):
        rounds = authenticate(HERE / "data")["rounds"]
        observations = [r for r in rounds if r["cell"] == "Cu7"]
        c = clocks(observations, "wall")
        observations[2]["results"].reverse()
        self.assertEqual(c, clocks(observations, "wall"))
        observations[0]["results"][0]["wall"] = 0.0
        with self.assertRaises(ValueError):
            clocks(observations, "wall")

    def test_tamper_digest(self):
        from tempfile import TemporaryDirectory
        import shutil

        with TemporaryDirectory() as d:
            path = Path(d)
            for file in (HERE / "data").iterdir():
                if file.suffix == ".json":
                    shutil.copyfile(file, path / file.name)
                elif file.suffix == ".npz":
                    (path / file.name).symlink_to(file)
            authenticate(path)
            with (path / "trials.json").open("a") as out:
                out.write(" ")
            with self.assertRaises(ValueError):
                authenticate(path)


if __name__ == "__main__":
    unittest.main()
