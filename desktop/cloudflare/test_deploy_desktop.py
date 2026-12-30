"""Offline tests for the full desktop rollout. No network or account needed."""
from hashlib import sha256
from io import BytesIO
from pathlib import Path
import tarfile
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import deploy_desktop as rollout
from deploy_desktop import cf, pins


class ReleaseBundle(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(TemporaryDirectory()))
        self.files = {"dist/" + k: b"example" for k in rollout.ASSETS}
        for k in ("lupine.svg", pins.STAGE):
            path = cf.ROOT.parent / "assets" if k == "lupine.svg" else cf.ROOT / "assets"
            self.files["dist/" + k] = (path / k).read_bytes()
        self.files["dist/SHA256SUMS"] = rollout.manifest({
            k[5:]: sha256(v).hexdigest() for k, v in self.files.items()})
        for name in ("src/worker.mjs", "wrangler.toml"):
            self.files[name] = (cf.ROOT / name).read_bytes()

    def check(self):
        archive = self.root / "release.tar.gz"
        with tarfile.open(archive, "w:gz") as tar:
            for name, blob in self.files.items():
                item = tarfile.TarInfo("Lupine-cloudflare-wasm/" + name)
                item.size = len(blob)
                tar.addfile(item, BytesIO(blob))
        return rollout.prepare(archive, sha256(archive.read_bytes()).hexdigest(), self.root / "out")

    def test_bundle(self):
        self.assertEqual(sorted(self.check()), rollout.ASSETS)
        self.assertEqual(rollout.BASELINE_VERSION, "1.1.0")
        self.assertEqual(sha256(rollout.manifest(rollout.BASELINE)).hexdigest(),
                         "5949d930041bbf62a14e182d8ca970626823f73852076c38dc298bf3d411a043")

    def test_web_version(self):
        import build_web

        self.assertIn(f"Lupine Desktop {rollout.VERSION}", build_web.INDEX_HTML)
        self.assertIn(f'version: "{rollout.VERSION}"', self.files["src/worker.mjs"].decode())

    def test_stale_file(self):
        self.files["dist/lupine.wasm"] = b"another binary"
        with self.assertRaisesRegex(ValueError, "manifest"):
            self.check()

    def test_reject_unknown_path(self):
        self.files["../outside"] = b"data"
        with self.assertRaisesRegex(ValueError, "member"):
            self.check()
        self.assertFalse((self.root / "outside").exists())

    def test_reject_changed_module(self):
        self.files["src/worker.mjs"] = b"unexpected"
        with self.assertRaisesRegex(ValueError, "worker"):
            self.check()


class ReleaseSwitch(unittest.TestCase):
    def setUp(self):
        self.switch = self.enterContext(patch.object(cf, "switch"))
        self.bindings = self.enterContext(patch.object(cf, "bindings", return_value={"same": True}))
        self.active = self.enterContext(patch.object(cf, "active", return_value="new"))
        self.check = self.enterContext(patch.object(rollout, "check_live"))
        self.confirm = self.enterContext(patch.object(rollout, "confirm"))

    def activate(self):
        rollout.activate("origin", "prior", "new", {"a": "digest"}, {"version": "1.1.0"})

    def test_health_version(self):
        self.activate()
        self.confirm.assert_called_once_with("origin", "new", {"a": "digest"}, {"version": "1.2.0"})

    def test_reject_changed_bindings(self):
        self.bindings.side_effect = ["a", "b"]
        with self.assertRaisesRegex(ValueError, "bindings"):
            self.activate()
        self.switch.assert_not_called()

    def test_live_failure_restores_original(self):
        self.confirm.side_effect = [ValueError("stale"), None]
        with self.assertRaisesRegex(ValueError, "stale"):
            self.activate()
        self.assertEqual([c.args[:2] for c in self.switch.call_args_list],
                         [("prior", "new"), ("new", "prior")])
        self.confirm.assert_called_with("origin", "prior", rollout.BASELINE, {"version": "1.1.0"})

    def test_concurrent_change_not_overwritten(self):
        self.confirm.side_effect = cf.ChangedDeployment("changed")
        with self.assertRaises(cf.ChangedDeployment):
            self.activate()
        self.switch.assert_called_once()
