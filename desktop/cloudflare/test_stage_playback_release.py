"""Offline regression tests for the one-asset desktop rollout."""
from hashlib import sha256
import os
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import stage_playback_release as stage


def digest(data):
    return sha256(data).hexdigest()


def manifest(assets):
    return "".join(f"{digest(data)}  {name}\n" for name, data in sorted(assets.items())).encode()


class PlaybackRelease(unittest.TestCase):
    def setUp(self):
        workspace = TemporaryDirectory()
        self.addCleanup(workspace.cleanup)
        self.out = Path(workspace.name) / "dist"
        self.local = Path(workspace.name) / stage.STAGE
        self.local.write_bytes(b"new playback")
        self.origin = "https://desktop.example.invalid"
        self.enterContext(patch.dict(os.environ, DESKTOP_ORIGIN=self.origin))
        before = {name: name.encode() for name in stage.BASELINE}
        after = {**before, stage.STAGE: self.local.read_bytes()}
        self.live = {**before, "SHA256SUMS": manifest(before)}
        self.desired = {**after, "SHA256SUMS": manifest(after)}
        self.enterContext(patch.multiple(
            stage, ORIGIN_SHA=digest(self.origin.encode()), LOCAL_STAGE=self.local,
            BASELINE={name: digest(data) for name, data in before.items()},
            STAGE_SHA=digest(after[stage.STAGE]), BEFORE_SHA=digest(manifest(before)),
            AFTER_SHA=digest(manifest(after)),
        ))
        self.curl = self.enterContext(patch.object(stage.subprocess, "check_output", side_effect=self.get))

    def get(self, args):
        self.assertEqual(args[:2], ["curl", "--disable"])
        self.assertNotIn("--location", args)
        self.assertTrue(args[-1].startswith(self.origin + "/"))
        name = args[-1][len(self.origin) + 1:] or "index.html"
        return self.live[name] + b"200"

    def test_stage_preserves_other_assets_and_verifies_live_in_memory(self):
        stage.release(self.out)
        files = {p.relative_to(self.out).as_posix(): p.read_bytes()
                 for p in self.out.rglob("*") if p.is_file()}
        self.assertEqual(files, self.desired)
        self.live = files
        self.local.unlink()
        stage.release(None)

    def test_wrong_host_and_existing_output_stop_before_network(self):
        with patch.dict(os.environ, DESKTOP_ORIGIN=self.origin + ".invalid"):
            with self.assertRaisesRegex(ValueError, "DESKTOP_ORIGIN"):
                stage.release(self.out)
        self.out.mkdir()
        with self.assertRaisesRegex(ValueError, "already exist"):
            stage.release(self.out)
        self.curl.assert_not_called()

    def test_reject_redirect_and_unreviewed_manifest(self):
        self.curl.side_effect = [self.live["SHA256SUMS"] + b"302", b"../other\n200"]
        for message in ("HTTP 200", "live SHA256SUMS"):
            with self.assertRaisesRegex(ValueError, message):
                stage.release(self.out)
        self.assertFalse(self.out.exists())

    def test_fail_closed_on_drift_at_any_stage(self):
        self.local.write_bytes(b"wrong build")
        with self.assertRaisesRegex(ValueError, "local playback"):
            stage.release(self.out)
        self.live["lupine.wasm"] = b"wrong WASM"
        with self.assertRaisesRegex(ValueError, "lupine.wasm"):
            stage.release(self.out)
        self.assertFalse(self.out.exists())
        with self.assertRaisesRegex(ValueError, "live SHA256SUMS"):
            stage.release(None)
        self.live = {**self.desired, stage.STAGE: b"stale"}
        with self.assertRaisesRegex(ValueError, stage.STAGE):
            stage.release(None)

    def test_manifest_must_still_match_after_fetching(self):
        self.curl.side_effect = [
            self.live["SHA256SUMS"] + b"200",
            *(self.live[name] + b"200" for name in stage.BASELINE),
            b"changed during staging200",
        ]
        with self.assertRaisesRegex(ValueError, "live SHA256SUMS"):
            stage.release(self.out)
        self.assertFalse(self.out.exists())


class ReleasePins(unittest.TestCase):
    def test_production_pins_match_checked_in_build(self):
        target = {**stage.BASELINE, stage.STAGE: stage.STAGE_SHA}
        # The previous playback pin is the live baseline for the full desktop rollout.
        import deploy_desktop
        self.assertEqual(digest(stage.LOCAL_STAGE.read_bytes()), deploy_desktop.STAGE_SHA)
        for pins, expected in [(stage.BASELINE, stage.BEFORE_SHA), (target, stage.AFTER_SHA)]:
            lines = "".join(f"{pins[name]}  {name}\n" for name in sorted(pins))
            self.assertEqual(digest(lines.encode()), expected)


if __name__ == "__main__":
    unittest.main()
