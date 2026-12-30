"""Offline regression checks for the 2026-12-28 public record."""
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest

if __name__ != "__main__":
    import pytest

    pytestmark = pytest.mark.unit

tool = Path(__file__).resolve().parents[2] / "tools/verify_public_replays.py"
spec = importlib.util.spec_from_file_location("verify_public_replays", tool)
v = importlib.util.module_from_spec(spec)
spec.loader.exec_module(v)


class PublicReplayTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.raw = {p: (v.ROOT / p).read_bytes() for p in v.INPUTS}
        cls.record = v.RECORD.read_bytes()

    def test_offline_record(self):
        v.verify(self.raw, self.record)
        data = v.replay(self.raw)
        self.assertEqual(data["halides"]["round_first"]["above"], 174)
        self.assertEqual(data["halides"]["subtract_first"]["above"], 0)
        self.assertEqual(data["halides"]["round_first"]["erased_frame_reference_meV"],
                         [[24, 277, 1.179749554]])
        self.assertTrue(all(x["corrected_eV"] > x["raw_eV"] and not x["passed"]
                            for x in data["z3"]["mae_vs_DFT"].values()))

    def test_byte_pins_including_non_numeric_edits(self):
        for p in v.INPUTS:
            with self.subTest(path=p), self.assertRaisesRegex(ValueError, "input mismatch"):
                v.verify({**self.raw, p: self.raw[p] + b"\n"}, self.record)
        with self.assertRaisesRegex(ValueError, "unexpected record"):
            v.verify(self.raw, self.record.replace(b"72.4014", b"79.0000"))

    def test_duplicate_or_nonfinite_frame(self):
        row = b"frame_id,reference_id,retained,base_ev,frame_ev\n"
        with self.assertRaisesRegex(ValueError, "repeated frame"):
            v.halides(row + b"1,0,true,10,11\n" * 2)
        with self.assertRaisesRegex(ValueError, "nonfinite"):
            v.halides(row + b"1,0,true,10,nan\n")

    def test_separate_cohorts_and_image_identity(self):
        panel, counts, run = (json.loads(self.raw[p]) for p in (v.Z1_PANEL, v.Z1_COUNTS, v.Z1_RUN))
        report = v.barriers(panel, counts, run)
        projected = report["projected_evaluation_counts"]
        self.assertEqual([projected[k]["paths"] for k in ("available", "all_four")], [29, 26])
        self.assertEqual([projected["available"][k] for k in ("separate", "shared", "available_images")],
                         [558, 154, 167])
        self.assertEqual(report["amended_pilot"]["recorded_anchor_evaluations"], 129)
        run["per_path"][0]["anchors_evaluated"][0] = 1
        with self.assertRaisesRegex(ValueError, "dense image coverage"):
            v.barriers(panel, counts, run)
        counts["per_path"][0]["union_anchor_indices"].pop()
        with self.assertRaisesRegex(ValueError, "projected anchors"):
            v.projections(counts["per_path"])

    def test_correction_sign_and_holdout_identity(self):
        panel, split, report = (json.loads(self.raw[p]) for p in (v.Z3_PANEL, v.Z3_SPLITS, v.Z3_ERRORS))
        rows = report["models"]["chgnet"]["test_rows"]
        rows[0]["delta_correction_ev"] *= -1
        with self.assertRaisesRegex(ValueError, "correction sign"):
            v.adsorption(panel, split, report)
        rows[0] = rows[1]
        with self.assertRaisesRegex(ValueError, "holdout identity"):
            v.adsorption(panel, split, report)
        split["splits"]["delta_train"][0] = rows[0]["candidate_id"]
        with self.assertRaisesRegex(ValueError, "overlapping split"):
            v.adsorption(panel, split, report)

    def test_untrusted_checksum_list_rejected_before_paths(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp)
            (path / "SHA256SUMS").write_bytes(b"0  ../outside\n")
            with self.assertRaisesRegex(ValueError, "unexpected release checksum list"):
                v.verify_assets(path)


if __name__ == "__main__":
    unittest.main()
