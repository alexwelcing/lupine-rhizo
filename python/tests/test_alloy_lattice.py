"""Regression, independent arithmetic and geometry checks for FCC-ALLOY-01."""
from __future__ import annotations

import csv
from decimal import Decimal as D
import importlib.util
import json
import math
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
import xml.etree.ElementTree as ET

if __name__ != "__main__":
    import pytest

    pytestmark = pytest.mark.unit

root = Path(__file__).resolve().parents[2]
folder = Path("replication/alloy-lattice")
spec = importlib.util.spec_from_file_location("alloy_lattice", root / folder / "replay.py")
r = importlib.util.module_from_spec(spec)
spec.loader.exec_module(r)


class AlloyReplayTests(unittest.TestCase):
    def setUp(self) -> None:
        self.data = r.load()

    def test_offline_outputs_and_figure(self) -> None:
        outputs = r.replay(self.data)
        r.verify(outputs)
        for name, n in [("points", 55), ("steps", 55), ("nickel", 8), ("motifs", 5)]:
            rows = list(csv.DictReader(outputs[name + ".csv"].splitlines()))
            self.assertEqual(len(rows), n)
        chart = ET.fromstring(outputs["comparison.svg"])
        self.assertEqual(len(chart.findall(".//{*}circle")), 24)
        self.assertEqual(len(chart.findall(".//{*}polyline")), 8)
        with TemporaryDirectory() as tmp:
            target = Path(tmp) / "steps.csv"
            target.write_text(outputs[target.name] + " ")
            with self.assertRaisesRegex(ValueError, "output drift"):
                r.verify({target.name: outputs[target.name]}, target.parent)

    def test_reader_table_matches_every_change_and_stress_flag(self) -> None:
        _, steps, _ = r.panel(r.campaign(self.data)[0], self.data[r.REFS])
        article = (r.HERE / "README.md").read_text(encoding="utf-8").splitlines()
        for model, name in zip(r.MODELS, r.NAMES, strict=True):
            cells = [name]
            for code in r.CODES:
                changes = []
                for before, after in r.CONTRASTS[:2]:
                    step = steps[code, model, before, after]
                    number = f"{step['change_mA']:+.3f}".replace("-", "−")
                    changes.append(f"**{number}**" if step["survives"] else number)
                cells.append(", ".join(changes))
            self.assertIn("| " + " | ".join(cells) + " |", article)

    def test_tampered_archive_and_replaced_digest(self) -> None:
        with TemporaryDirectory() as tmp:
            base = Path(tmp)
            names = (str(folder / "inputs.sha256"), str(folder / "PROTOCOL.md"), r.REPORT)
            for name in names:
                (base / name).parent.mkdir(parents=True, exist_ok=True)
                (base / name).write_bytes((root / name).read_bytes() + (b" " if name == r.REPORT else b""))
            with self.assertRaisesRegex(ValueError, "input drift"):
                r.load(base)
            (base / names[0]).write_bytes(b"")
            with self.assertRaisesRegex(ValueError, "input list drift"):
                r.load(base)

    def test_reject_duplicates_and_missing_cells(self) -> None:
        with self.assertRaisesRegex(ValueError, "duplicate"):
            json.loads('{"Ni":1,"Ni":2}', object_pairs_hook=r.unique)
        with self.assertRaisesRegex(ValueError, "non-finite"):
            json.loads('{"a0":NaN}', parse_constant=r.invalid)
        t = self.data[r.TARGETS]["candidates"]
        t.append(t[0])
        with self.assertRaisesRegex(ValueError, "duplicate"):
            r.campaign(self.data)
        t.pop()
        del self.data[r.REPORT]["candidates"]["hea-coni"]["per_model"]["chgnet"]
        with self.assertRaisesRegex(ValueError, "missing"):
            r.campaign(self.data)

    def test_no_model_or_unit_substitution(self) -> None:
        self.data[r.REPORT]["parameters"]["calculator_versions"]["chgnet"] = "other"
        with self.assertRaisesRegex(ValueError, "campaign"):
            r.campaign(self.data)
        item = self.data["data/y_matrix_runs/elastic_baseline/Ni_fcc_chgnet.evidence.json"]
        next(p for p in item["properties"] if p["name"] == "a0")["unit"] = "nm"
        with self.assertRaisesRegex(ValueError, "unit"):
            r.nickel(self.data)

    def test_all_directions_and_bounds(self) -> None:
        predictions, _ = r.campaign(self.data)
        points, steps, summary = r.panel(predictions, self.data[r.REFS])
        self.assertEqual(summary["increase_against_both_DFT"], [])
        self.assertEqual(summary["VASP"]["both_steps_increase"], ["mace-mpa-0-medium"])
        self.assertEqual(summary["OpenMX"]["both_steps_increase"], list(r.MODELS[:3]))
        self.assertEqual(summary["OpenMX"]["both_positive_under_stress"], ["chgnet"])
        self.assertEqual(summary["VASP"]["both_positive_under_stress"], [])
        self.assertEqual(summary["XRD"]["both_steps_increase"], [])
        # Recompute independently of residual() from the published reference columns.
        refs = {"VASP": [3514, 3521, 3535, 3566], "OpenMX": [3535, 3557, 3571, 3582],
                "XRD": [3540, 3570, 3570]}
        for code, actual in refs.items():
            for model in (*r.MODELS, r.GUESS):
                gaps = {}
                for label, truth in zip(r.LABELS, actual):
                    p = points[code, model, label]
                    signed = predictions[label][model]*1000 - truth
                    self.assertEqual(p["signed_mA"], signed)
                    gaps[label] = abs(signed)
                for x, y in r.CONTRASTS:
                    if y in gaps:
                        self.assertEqual(steps[code, model, x, y]["change_mA"], gaps[y] - gaps[x])
        self.assertEqual(points["VASP", "chgnet", "CoNi"]["radius_mA"], D("1.3"))
        self.assertEqual(points["XRD", "chgnet", "CoNi"]["radius_mA"], D("7.124"))
        self.assertNotIn(("XRD", "chgnet", "FeNi"), points)
        for model in r.MODELS:
            self.assertFalse(steps["XRD", model, "CoNi", "CrFeCoNi"]["survives"])
        for code, sign in [("VASP", 1), ("OpenMX", -1)]:
            s = steps[code, "mace-mpa-0-medium", "CrCoNi", "CrFeCoNi"]
            self.assertTrue(s["survives"] and s["DFT_directions_differ"])
            self.assertEqual(round(s["change_mA"], 3), D("7.115")*sign)
        s = steps["VASP", "chgnet", "CoNi", "CrCoNi"]
        self.assertEqual([round(s[k], 3) for k in ("low_mA", "high_mA")], [D("-6.207"), D("-0.585")])

    def test_absolute_crossing_ties_and_touching_zero(self) -> None:
        first = r.residual(D("3.501"), D("3.5"), D("0.002"))
        self.assertEqual(first["low_mA"], 0)
        tie = r.contrast(first, first)
        self.assertEqual(tie["direction"], "tie")
        self.assertFalse(tie["survives"])
        second = r.residual(D("3.496"), D("3.5"), D("0.001"))
        self.assertEqual(r.contrast(first, second)["low_mA"], 0)
        self.assertFalse(r.contrast(first, second)["survives"])

    def test_nickel_quarantine(self) -> None:
        rows = r.nickel(self.data)
        self.assertEqual([round(row["gap_minus_Ni_mA"], 3) for row in rows[1::2]],
                         list(map(D, ["-5.151", "2.857", "2.762", "7.973"])))
        self.assertEqual([row["ref_B_from_C_minus_table_GPa"] for row in rows], [10, 0]*4)
        self.assertTrue(json.loads(r.replay(self.data)["summary.json"])["elastic_quarantined"])

    def test_geometry_counts_and_off_site_rejection(self) -> None:
        _, targets = r.campaign(self.data)
        fixture = self.data[r.FIXTURE]
        rows = r.motifs(fixture, targets)
        self.assertEqual([(x["motifs"], x["unlike"]) for x in rows],
                         [(13, 332), (55, 435), (93, 483), (13, 332), (2, 432)])
        for row in rows:
            self.assertAlmostEqual(row["ideal_mix_kB_per_site"], math.log(row["species"]))
            self.assertAlmostEqual(row["shuffle_expected_fraction"], (108-108/row["species"])/107)
        xyz = fixture["row_fixtures"]["relaxation_stability"]["structures"][0]["positions"]
        original = xyz[1]
        xyz[1] = xyz[0]
        with self.assertRaisesRegex(ValueError, "duplicate"):
            r.motifs(fixture, targets)
        xyz[1] = [v + 1 for v in original]
        with self.assertRaisesRegex(ValueError, "off-site"):
            r.motifs(fixture, targets)

    def test_raw_periodic_distances_independently_confirm_grid_graph(self) -> None:
        _, targets = r.campaign(self.data)
        records = self.data[r.FIXTURE]["row_fixtures"]["relaxation_stability"]["structures"]
        for row in records:
            if row["material_id"] not in targets:
                continue
            side = float(row["cell"][0][0])
            coords = [tuple(map(float, p)) for p in row["positions"]]
            grid = [tuple(round(x*6/side) % 6 for x in p) for p in coords]
            for i, p in enumerate(coords):
                distances = sorted((sum(math.remainder(a-b, side)**2 for a, b in zip(p, q)), j)
                                   for j, q in enumerate(coords) if j != i)
                self.assertLess(distances[11][0], distances[12][0])
                self.assertEqual({grid[j] for _, j in distances[:12]}, r.neighbors(grid[i]))


if __name__ == "__main__":
    unittest.main()
