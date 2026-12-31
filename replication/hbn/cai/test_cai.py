"""Recheck recovered data and the identifiability limit in the laser power fit."""

import json
import unittest

import numpy as np
from replay import HERE, KAPPA, POWERS, audit, calculate, fit_slope, radial_factor


class ChartChecks(unittest.TestCase):
    def setUp(self):
        self.inputs = json.loads((HERE / "observations.json").read_text())

    def test_reference(self):
        self.assertEqual(audit(), json.loads((HERE / "results.json").read_text()))

    def test_split(self):
        z = calculate(self.inputs)
        self.assertTrue(all(abs(r["bulk_center_error_cm"]) < 1 for r in z["Raman"].values()))
        self.assertTrue(all(abs(r["bulk_width_error_cm"]) < 0.5 for r in z["Raman"].values()))
        for h in z["heating"].values():
            self.assertLess(abs(h["dG_dT_cm_K"]["slope"] - h["dG_dT_reported"][0]), 0.0002)
        for k, row in z["conductivity"].items():
            err = abs(row["difference"]) / row["one_pixel_W_mK"]
            if k.startswith("1L"):
                self.assertGreater(err, 10)
            else:
                self.assertLess(err, 1.2)

    def test_radial(self):
        # Infinite-tail approximation to the finite-well factor at R/r0 ≈ 6.
        a = np.log(1.9 / 0.32) + 0.5 * (np.euler_gamma - np.log(2))
        self.assertAlmostEqual(a, radial_factor(), 11)
        self.assertAlmostEqual(round(radial_factor() / np.log(1.9 / 0.32), 2), 0.97)

    def test_shift(self):
        z = calculate(self.inputs)
        for name, x in POWERS.items():
            x = np.array(x)
            h = z["heating"][name]
            px = h["adversarial_shift_to_published_mean_px"]
            self.assertLess(px, 1.0)
            target = h["slope_for_published_mean_cm_mW"]
            sign = np.sign(target - h["dG_dP_cm_mW"]["slope"])
            centers = self.inputs["s4_centers_px"][name] + sign * px * np.sign(x - x.mean())
            slope = fit_slope(x, centers * 80 / 453, 80 / 453)["slope"]
            self.assertAlmostEqual(slope, target)
            self.assertAlmostEqual(
                h["diagnostic_constant_kappa_W_mK"] * h["dG_dP_cm_mW"]["slope"] / slope,
                KAPPA["1L" + name][0],
            )

    def test_bad_observations(self):
        self.inputs["fig2b_xy_px"]["10"].pop()
        with self.assertRaises(ValueError):
            calculate(self.inputs)
        self.inputs = json.loads((HERE / "observations.json").read_text())
        self.inputs["fig2c_s7_xy_px"]["1L11"].reverse()
        with self.assertRaises(ValueError):
            calculate(self.inputs)
        self.inputs = json.loads((HERE / "observations.json").read_text())
        self.inputs["s4_centers_px"]["11"][10] = float("nan")
        with self.assertRaises(ValueError):
            calculate(self.inputs)


if __name__ == "__main__":
    unittest.main()
