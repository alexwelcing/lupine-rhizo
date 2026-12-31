"""Analytic toy cases and corruption tests on temporary copies of the records."""

import json
import shutil
import tempfile
import unittest
from pathlib import Path

import numpy as np
from archived import HERE, read_pose
from sensitivity import check_inputs, direction, flattening, test_probe as replay_probe
from verify import (
    EV_KCAL_MOL,
    HYDROGEN,
    axis,
    check_pose,
    exchange,
    internal,
    metrics,
    rigid_slope,
    sector_support,
    twist,
)


class LocalDerivative(unittest.TestCase):
    def setUp(self):
        self.x = read_pose(HERE / "inputs" / "structures.npz", "minimum")[1]
        self.g = np.random.default_rng(368).normal(size=(26, 3))

    def test_internal_projection(self):
        x, g = self.x, self.g
        r = x - x.mean(0)
        inertia = np.sum(r**2) * np.eye(3) - r.T @ r
        omega = np.linalg.solve(inertia, np.cross(r, g).sum(0))
        expected = g - g.mean(0) - np.cross(omega, r)
        np.testing.assert_allclose(expected, internal(x, g), atol=1e-12, rtol=0)
        self.assertLess(metrics(x, g)["internal_step_linear_kcal_mol"], 0)

    def test_twist_derivative(self):
        x, g = self.x, self.g

        def rotate(sign):
            a = axis(x)
            q = x - x[0]
            angle = np.repeat([sign * 5.0e-6, -sign * 5.0e-6], 13)[:, None]
            return (
                x[0]
                + np.cos(angle) * q
                + np.sin(angle) * np.cross(a, q)
                + (1 - np.cos(angle)) * (q @ a)[:, None] * a
            )

        u, v = rotate(1), rotate(-1)
        self.assertAlmostEqual((twist(u) - twist(v)) / 2e-5, 1.0, places=8)
        numeric = np.sum((u - v) * g) * EV_KCAL_MOL / 2e-5
        self.assertAlmostEqual(rigid_slope(x, g), numeric, places=6)

    def test_sharp_bound_and_matched_motion(self):
        g = self.g.copy()
        g[11] = 0
        d = direction(g, 1)
        self.assertEqual(np.count_nonzero(np.linalg.norm(d, axis=1)), 3)
        self.assertAlmostEqual(float((g * d).sum()), sum(np.linalg.norm(g[i]) for i in HYDROGEN))
        self.assertAlmostEqual(twist(self.x + 0.01 * d), twist(self.x))
        f = flattening(self.x)
        self.assertAlmostEqual(twist(self.x + 0.01 * f), twist(self.x))
        for j in (0, 13):
            np.testing.assert_array_equal(f[j + 11], f[j + 12])
            h = self.x[j + 11 : j + 13].mean(0) - self.x[j + 10]
            self.assertLess(float(h @ f[j + 11]), 0)

    def test_sector_support(self):
        for sign, name in ((1, "even"), (-1, "odd")):
            v = np.zeros_like(self.g)
            combined = self.g + sign * exchange(self.g)
            for j in (11, 12):
                v[j] = combined[j] / np.linalg.norm(combined[j])
                v[j + 13] = sign * v[j] * [-1.0, -1.0, 1.0]
            np.testing.assert_allclose(exchange(v), sign * v, atol=1e-14)
            expected = sector_support(self.x, self.g)[name]["terminal_H_support_kcal_mol_A"]
            self.assertAlmostEqual(expected, np.sum(v * self.g) * EV_KCAL_MOL, places=10)
        altered = self.x.copy()
        altered[11, 2] += 0.001
        with self.assertRaisesRegex(ValueError, "C2 action"):
            sector_support(altered, self.g)

    def test_rotation_translation(self):
        q = np.linalg.qr(np.random.default_rng(287).normal(size=(3, 3)))[0]
        q[:, 0] *= np.linalg.det(q)
        x, g = self.x @ q + np.array([10.0, -1.0, 5.0]), self.g @ q
        self.assertAlmostEqual(twist(self.x), twist(x))
        np.testing.assert_allclose(direction(self.g, -1) @ q, direction(g, -1), atol=1e-13, rtol=0)
        np.testing.assert_allclose(flattening(self.x) @ q, flattening(x), atol=1e-13, rtol=0)
        self.assertAlmostEqual(rigid_slope(self.x, self.g), rigid_slope(x, g), places=9)


class CorruptionTests(unittest.TestCase):
    def test_information_loss(self):
        report = replay_probe(HERE / "records", HERE / "challenge")
        for grid in report["grids"]:
            a = grid["gap_kcal_mol"]
            b = grid["observed_probe_gap_kcal_mol"]
            error = grid["two_case_minimax_error_kcal_mol"]
            midpoint = (a + b) / 2
            self.assertAlmostEqual(max(abs(midpoint - a), abs(midpoint - b)), error)
            for estimate in np.linspace(-0.1, 0.1, 101):
                self.assertGreaterEqual(max(abs(estimate - a), abs(estimate - b)) + 1e-14, error)

    def test_modified_gradient(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            row = json.loads((HERE / "records" / "minimum.json").read_text())
            row["runs"][1]["gradient_hartree_bohr"][5][2] += 0.01
            (folder / "minimum.json").write_text(json.dumps(row))
            with self.assertRaisesRegex(ValueError, "translation sum rule"):
                check_pose(folder, "minimum")

    def test_integrity_of_prediction(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = shutil.copytree(HERE / "challenge", Path(tmp) / "challenge")
            (path / "forecast.json").write_text("{}")
            with self.assertRaisesRegex(ValueError, "forecast digest"):
                check_inputs(HERE / "records", path)

    def test_wrong_geometry_record(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = shutil.copytree(HERE / "challenge", Path(tmp) / "challenge")
            shutil.copy(HERE / "records" / "minimum.json", path / "minimum.json")
            with self.assertRaisesRegex(ValueError, "minimum input"):
                replay_probe(HERE / "records", path)


if __name__ == "__main__":
    unittest.main()
