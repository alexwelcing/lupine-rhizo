"""Test physical decisions on intentionally modified copies of the release records."""

from hashlib import sha256
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

import numpy as np

from verify import HERE, SIDE, audit


def modified(edit):
    source = HERE / "data"
    with np.load(source / "measurements.npz", allow_pickle=False) as z:
        data = dict(z)
    meta = json.loads((source / "run.json").read_text())
    edit(data, meta)
    with TemporaryDirectory() as directory:
        folder = Path(directory)
        path = folder / "measurements.npz"
        np.savez(path, **data)
        meta["sha256"] = sha256(path.read_bytes()).hexdigest()
        (folder / "run.json").write_text(json.dumps(meta))
        return audit(folder)


class Connectivity(unittest.TestCase):
    def test_wrong_vacancy(self):
        def swap(d, m):
            d["positions"][[3, 5]] = d["positions"][[5, 3]]

        result = modified(swap)
        self.assertFalse(result["connectivity_met"])
        self.assertFalse(result["branches"]["minus"]["labels_match"])

    def test_wrapped_displacement(self):
        def shift(d, m):
            d["positions"][5, 1::2, 0] += SIDE
            d["positions"][5] += [-0.01, 0.02, 0.01]

        self.assertTrue(modified(shift)["connectivity_met"])

    def test_force_is_a_norm(self):
        def raised(d, m):
            d["forces"][3, 2, :] = [4e-5, 4e-5, 0]

        self.assertFalse(modified(raised)["connectivity_met"])

    def test_failed_relaxation(self):
        def stop(d, m):
            m["relaxations"]["plus"]["success"] = False

        self.assertFalse(modified(stop)["connectivity_met"])

    def test_initial_label(self):
        def shift(d, m):
            d["positions"][2, 0, 2] += 1e-3

        with self.assertRaisesRegex(ValueError, "Wrong initial displacement"):
            modified(shift)


if __name__ == "__main__":
    unittest.main()
