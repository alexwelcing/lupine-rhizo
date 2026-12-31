"""Adversarial decision tests. Boundary fixtures include mutations of recorded data."""

import copy
import json
import unittest

import numpy as np
from verify import HERE, checksums, evaluate
from coded.coding import STEP, graph, walsh


def local_fixture():
    # Exactly on all four primary boundaries.
    wall = {m: dict(wins=4, ratio=1.2) for m in ("direct", "graph")}
    cu = dict(
        max_abs=1e-7,
        witness=dict(least_squares_max=0.0),
        entries=9,
        calls=dict(direct=10, graph=10, coded=8),
        wall=wall,
    )
    flip = dict(direct=10, walsh=8, flip=8, entries=9)
    names = ("Cu4", "Cu5", "Cu6", "Al5", "Si4")
    return dict(
        passed=True,
        decision=dict(advance=True, accuracy=True, saving=True, timing=True),
        cases={k: copy.deepcopy(cu) for k in names},
        flip=dict(cases={k: flip for k in names}),
    )


class Checks(unittest.TestCase):
    def test_finite_nonlinear_probes(self):
        # Finite two-point signals with independent, large even terms.
        for size in (2, 4, 8):
            w = walsh(size)
            np.testing.assert_array_equal(w.T @ w, size * np.eye(size))
            for mask in range(1, 1 << (size - 1)):
                active = [i for i in range(1, size) if mask & (1 << (i - 1))]
                x = w[:, active] * 0.25
                f = 7 + (x * x + np.arange(1, len(active) + 1) * x**3).sum(1)
                np.testing.assert_array_equal(
                    -(w[:, active].T @ f) / (0.25 * size), -np.arange(1, len(active) + 1) / 16
                )

    def test_cutoff_includes_opposite_displacements(self):
        x = np.array([[0.0, 0.0, 0.0], [1 + 2 * STEP, 0.0, 0.0], [8.999, 0.0, 0.0]])
        one, _, _ = graph(x, 10.0, 1.0)
        self.assertTrue(one[0, 1] and one[0, 2])
        with self.assertRaises(ValueError):
            graph(x, 2.0, 1.0)

    def test_local_boundary(self):
        d = local_fixture()
        self.assertTrue(evaluate("coded", d)["primary_met"])
        for key, value in (("wins", 3), ("ratio", 1.199999)):
            v = copy.deepcopy(d)
            v["cases"]["Cu5"]["wall"]["graph"][key] = value
            v["decision"].update(timing=False, advance=False)
            self.assertFalse(evaluate("coded", v)["primary_met"])

    def test_reject_silent_accuracy_failure(self):
        d = local_fixture()
        d["cases"]["Si4"]["max_abs"] = 1.000001e-7
        with self.assertRaises(ValueError):
            evaluate("coded", d)
        d["decision"].update(accuracy=False, advance=False)
        self.assertFalse(evaluate("coded", d)["primary_met"])

    def test_reject_missing_or_nonfinite(self):
        d = local_fixture()
        d["cases"]["Cu5"]["max_abs"] = float("nan")
        with self.assertRaises(ValueError):
            evaluate("coded", d)
        d = local_fixture()
        d["flip"]["cases"].pop("Cu6")
        with self.assertRaises(ValueError):
            evaluate("coded", d)

    def test_timing_reversal(self):
        wall = dict(dense_over_orbit=1.2, orbit_wins=4)
        times = {k: dict(wall=wall) for k in ("Cu4", "Ni4", "Al4", "Cu8")}
        data = dict(passed=True, cu8_timing_target_met=True, timings=times)
        self.assertTrue(evaluate("spectral", data)["primary_met"])
        wall.update(orbit_wins=3)
        data["cu8_timing_target_met"] = False
        self.assertFalse(evaluate("spectral", data)["primary_met"])

    def test_zero_upper_endpoint_blocks_advancement(self):
        deltas = {k: dict(observed_ev=-0.05, ci_ev=[-0.09, -0.001]) for k in ("base", "bvse")}
        d = dict(
            passed=True,
            advance=True,
            discrepancies={},
            primary=dict(augmented_minus=deltas, n_test=76),
        )
        self.assertTrue(evaluate("lithium", d)["primary_met"])
        deltas["bvse"]["ci_ev"][1] = 0
        d["advance"] = False
        self.assertFalse(evaluate("lithium", d)["primary_met"])
        deltas["bvse"]["ci_ev"][1] = -0.001
        d["discrepancies"] = {"synthetic": 0.1}
        self.assertFalse(evaluate("lithium", d)["primary_met"])

    def test_followup_does_not_replace_failed_primary(self):
        d = dict(
            passed=True,
            phase_test_met=False,
            engine_match_met=True,
            followup={"total_max": 1e-10},
            max_abs_by_radius={"15": 1.01e-6},
            omitted_max=0.1,
            wrong_sign_max=0.2,
            complex_force_max=1e-14,
            translation_rewrap_max=1e-13,
            transfer=dict(
                radius=14,
                bound=1e-9,
                previous_bound=1e-7,
                max_abs={"total": 1e-10},
                residual_to_16=0.0,
                transfer_met=True,
            ),
        )
        got = evaluate("ionic", d)
        self.assertFalse(got["primary_met"])
        self.assertTrue(got["transfer_met"])

    def test_gan_needs_both_sizes_and_signs(self):
        d = json.loads((HERE / "gan/report.json").read_text())
        d.update(
            passed=True,
            ablation={"mirror_speed_met": {"local": True, "mixed": False}},
            limit={"summary": {"methods": {"stream": {"counts": {}}}}},
            cost={"speed_met": {"local": True, "cold": False, "mixed": False}},
            equilibrium={"stream_met": False},
            screen={
                "screen_met": False,
                "groups": {
                    key: {"methods": {"stream": {"failures": []}}}
                    for key in ("toy", "hidden", "rotated")
                },
            },
        )
        w = d["clocks"]["Z512_local"]["original"]["wall"]["sparse"]
        w.update(wins=4, ratio=1.2)
        self.assertTrue(evaluate("gan", d)["primary_met"])
        w["wins"] = 3
        with self.assertRaises(ValueError):
            evaluate("gan", d)
        d["decision"].update(local_speed=False, primary_met=False)
        self.assertFalse(evaluate("gan", d)["primary_met"])
        d["artificial_springs"]["wrong_inertia"] = 1
        with self.assertRaises(ValueError):
            evaluate("gan", d)
        d["decision"]["numerical"] = False
        self.assertFalse(evaluate("gan", d)["numerical"])

    def test_change_to_seal(self):
        item = json.loads((HERE / "ledger.json").read_text())["lithium"]
        item["locks"]["data/seal.json"] = "0" * 64
        with self.assertRaises(ValueError):
            checksums("lithium", item)

    def test_archive_failure_cannot_be_overridden_by_fresh_data(self):
        x = dict(
            passed=True,
            archived_max_relative=1.01e-7,
            archive_log_max=1e-8,
            force_max=1e-12,
            fresh_full_max_relative=1e-12,
            binary_storage_max_relative=1e-12,
            binary_estimate=1e-9,
            wall=dict(sequential_dense=dict(wins=5, ratio=1.4)),
            calls=dict(packed=5, sequential=10),
            decision=dict(primary_met=False, accuracy_met=False, cost_met=True),
        )
        report = evaluate("pipeline", x)
        self.assertTrue(report["fresh_reference_agrees"])
        self.assertFalse(report["primary_met"])

    def test_ingesting_failed_result(self):
        with self.assertRaises(ValueError):
            evaluate("nickel", dict(passed=False))


if __name__ == "__main__":
    unittest.main()
