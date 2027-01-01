"""No dynamics. Check frozen inputs, synthetic traces, comparisons and consent."""

import contextlib
import csv
import io
import json
import subprocess
import tempfile
import unittest
from dataclasses import replace
from pathlib import Path
from unittest.mock import patch

import analysis
import launch
import numpy as np
from plan import DISCARD, PARENTS, STAGES, cases, check_manifest, summary


def trace(job):
    n = job.args[10]
    x = np.zeros((n, 7 + job.nx))
    x[:, 0] = np.arange(n)
    x[:, 1] = 12
    x[:, 2] = -12
    x[:DISCARD, 1:3] *= 8
    x[:, 5] = 1.6
    x[:, 6] = 2.3
    x[:, 7:] = 300
    x[:, 7:11] = 321
    x[:, 7 + job.nx // 2 : 11 + job.nx // 2] = 279
    f = io.StringIO()
    np.savetxt(f, x, fmt="%g")
    return f.getvalue()


def diagnostics(args):
    rows = []
    for i in range(args[10]):
        sub = 2 if i < 2 else 1
        rows.append(f"{i} {args[9] * sub} {args[4] / sub} 0 1 2.6\n")
    return "".join(rows)


class Specification(unittest.TestCase):
    def test_manifest(self):
        check_manifest()
        jobs = [j for stage in STAGES for j in cases(stage)]
        self.assertEqual(len({j.key for j in jobs}), 680)
        self.assertEqual(
            [summary(s)["atom_steps"] for s in STAGES],
            [235929600000, 11072962560000, 7650410496000],
        )
        self.assertEqual(summary("pilot", 4, 3.0)["scheduled_hours"], 5.825)
        self.assertEqual([len(list(cases(s))) for s in STAGES], [8, 512, 160])

    def test_blocks(self):
        pilot = {c.seed for c in cases("pilot")}
        jobs = list(cases("core"))
        self.assertFalse(pilot.intersection(c.seed for c in jobs))
        self.assertEqual(len({c.seed for c in jobs}), 64)
        for n in (128, 256, 512):
            for code in PARENTS:
                samples = [c for c in jobs if c.parent == code and c.nx == n]
                self.assertEqual(len(samples), 64 if n == 512 else 32)
                for c in samples:
                    self.assertEqual(c.args[9] * c.args[4], 12000)
        for j in cases("checks"):
            parent = next(k for k in jobs if k.seed == j.seed and k.arm == j.arm)
            if j.panel != "wide":
                np.testing.assert_array_equal(j.masses(), parent.masses())
            self.assertEqual(j.args[4] * j.args[9], 12000)

    def test_assignment(self):
        for seed in range(4):
            job = replace(next(cases("core")), nx=128, parent=PARENTS[seed], seed=seed)
            nx, ny = job.nx, job.ny

            def bits(arm, job=job, nx=nx, ny=ny):
                return replace(job, arm=arm).masses()[: nx * ny].reshape(ny, nx) > 11

            i, j = np.indices((nx, ny)).transpose(0, 2, 1)
            fixed = bits("aligned")
            self.assertEqual(np.count_nonzero(bits("swaps") != fixed), nx * ny // 16)
            bath = ((i - j / 2 + 2) % (nx / 2)) < 4
            np.testing.assert_array_equal(bits("interior")[bath], fixed[bath])
            for d in (4, 8, 16):
                x, y = job.domain_ids(d)
                tile = x + y * nx // d
                mosaic = bits(f"d{d}")
                group = np.argsort(tile.ravel())
                self.assertTrue((np.bincount(tile.ravel()) == d * d).all())
                self.assertTrue(
                    (mosaic.ravel()[group].reshape(-1, d * d).sum(1) == d * d // 2).all()
                )
                # Each domain must match at least one global translation of the parent.
                ok = np.zeros(tile.max() + 1, dtype=bool)
                for di, dj in np.ndindex(4, 4):
                    eq = (mosaic == fixed[(j + dj) % ny, (i + di) % nx]).ravel()[group]
                    ok |= eq.reshape(-1, d * d).all(1)
                self.assertTrue(ok.all())
            with self.assertRaises(ValueError):
                job.domain_ids(32)

    def test_windows_and_guard(self):
        for job in [
            next(cases("pilot")),
            *[c for c in cases("checks") if c.block == 0 and c.arm == "aligned"],
        ]:
            self.assertEqual(job.args[10], 62 if job.panel == "longer" else 38)
            self.assertEqual(job.row()["settling_ps"], 144)
            self.assertEqual(job.row()["production_ps"], 576 if job.panel == "longer" else 288)
            if job.stage == "pilot":
                self.assertEqual(job.row()["steps"], 960000)
                m = analysis.observe(job, io.StringIO(trace(job)))
                w = m["settling"]
                self.assertAlmostEqual(w["primary_144ps"]["path_nW"], m["path_W"] * 1e9)
                self.assertAlmostEqual(
                    w["previous_72ps"]["path_nW"] / w["primary_144ps"]["path_nW"], 2.75
                )
            log = diagnostics(job.args)
            analysis.observe(job, io.StringIO(trace(job)), io.StringIO(log))
            for col, value in [(0, 5), (1, 3), (2, 0), (3, 1), (4, 0), (5, 2)]:
                x = np.loadtxt(io.StringIO(log))
                x[0, col] = value
                f = io.StringIO()
                np.savetxt(f, x)
                f.seek(0)
                with self.assertRaises(ValueError):
                    analysis.observe(job, io.StringIO(trace(job)), f)

    def test_current_and_rejections(self):
        j = next(cases("pilot"))
        data = trace(j)
        m = analysis.observe(j, io.StringIO(data))
        self.assertAlmostEqual(m["path_W"] / (1.602176634e-19 * 1e12), 0.5)
        self.assertAlmostEqual(m["strip_delta_K"], 42)
        self.assertEqual(m["imbalance_pct"], 0)
        x = np.loadtxt(io.StringIO(data))
        for col, value in [(0, 5), (1, np.nan), (5, 1.9), (6, 2.1), (3, 4), (12, -1)]:
            a = x.copy()
            a[12, col] = value
            f = io.StringIO()
            np.savetxt(f, a)
            f.seek(0)
            with self.assertRaises(ValueError):
                analysis.observe(j, f)

    def test_planning(self):
        out = analysis.planning()
        self.assertAlmostEqual(
            out["archive"]["random"]["archived_sd_log_points"], 1.752466, places=5
        )
        self.assertAlmostEqual(out["joint_lower_bound"], 0.801977, places=5)
        with self.assertRaises(ValueError):
            analysis.paired([1] * 8, [507] * 8)

    def test_decision(self):
        rows = []
        for j in cases("core"):
            k = 1.03 if j.arm == "aligned" else 1.0
            rows.append(
                {
                    "key": j.key,
                    "panel": j.panel,
                    "arm": j.arm,
                    "block": j.block,
                    "parent": j.parent,
                    "path_W": 1.0,
                    "strip_delta_K": 35.0,
                    "mean_K": 300.0,
                    "k_app_W_mK": k,
                    "first_k": k,
                    "last_k": k,
                    "imbalance_pct": 0.0,
                    "integration_pct": 0.0,
                    "half_change_pct": 0.0,
                    "M_atom_steps_per_s": 2.0,
                }
            )
        self.assertEqual(analysis.summarize("core", rows)["decision"], "both exceed 1%")
        for r in rows:
            if r["arm"] == "d4":
                r["k_app_W_mK"] = 1.04
        self.assertEqual(
            analysis.summarize("core", rows)["decision"], "joint improvement unresolved"
        )
        rows[0]["integration_pct"] = 0.6
        self.assertEqual(analysis.summarize("core", rows)["decision"], "hold")
        with self.assertRaises(ValueError):
            analysis.summarize("core", rows[1:])

    def test_dry_run(self):
        with (
            patch.object(launch, "check_manifest"),
            patch.object(subprocess, "run") as proc,
            contextlib.redirect_stdout(io.StringIO()),
        ):
            launch.run(launch.parser().parse_args(["pilot"]))
            for opts in [
                ["--approve", "core", "--hours", "1"],
                ["--approve", "pilot", "--hours", "19"],
                ["--approve", "pilot", "--hours", "1", "--workers", "5"],
            ]:
                with self.assertRaises(ValueError):
                    launch.run(
                        launch.parser().parse_args(
                            ["pilot", "--engine", __file__, "--root", "other", *opts]
                        )
                    )
            proc.assert_not_called()

    def test_synthetic_pipeline(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            synthetic = {tuple(j.args[:2]): trace(j).encode() for j in cases("pilot")}

            def dummy(argv, stdout, stderr, **kwargs):
                stderr.write(diagnostics(list(map(float, argv[1:11])) + [int(argv[11])]).encode())
                stdout.write(synthetic[int(argv[1]), int(argv[2])])

            args = launch.parser().parse_args(
                [
                    "pilot",
                    "--engine",
                    __file__,
                    "--root",
                    temp,
                    "--approve",
                    "pilot",
                    "--hours",
                    "1",
                ]
            )
            with (
                patch.object(launch, "check_manifest"),
                patch.object(subprocess, "run", side_effect=dummy) as proc,
                contextlib.redirect_stdout(io.StringIO()),
            ):
                for stage in ["core", "checks"]:
                    denied = launch.parser().parse_args(
                        [
                            stage,
                            "--approve",
                            stage,
                            "--engine",
                            __file__,
                            "--root",
                            temp,
                            "--hours",
                            "1",
                        ]
                    )
                    with self.assertRaisesRegex(ValueError, "review"):
                        launch.run(denied)
                launch.run(args)
                self.assertEqual(proc.call_count, 8)
                with self.assertRaises(FileExistsError):
                    launch.run(args)
                path = root / "pilot"
                self.assertTrue(json.loads((path / "report.json").read_text())["engineering_ok"])
                with (path / "runs.csv").open() as f:
                    self.assertEqual(len(list(csv.DictReader(f))), 8)
                next(path.glob("*.txt")).write_text("bad")
                with self.assertRaises(ValueError):
                    analysis.read_stage("pilot", path, launch.identity(Path(__file__)))


if __name__ == "__main__":
    unittest.main()
