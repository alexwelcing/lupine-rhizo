"""The rollout must not disturb an unrelated deployment or a changed bridge."""
import unittest
from io import BytesIO
from unittest.mock import call, patch

import deploy_playback as deploy


class Deployment(unittest.TestCase):
    def setUp(self):
        self.fetch = self.enterContext(patch.object(deploy.stage, "fetch", return_value=b"manifest"))
        self.enterContext(patch.object(deploy.stage, "BEFORE_SHA", deploy.stage.sha256(b"manifest").hexdigest()))
        self.enterContext(patch.object(deploy.stage, "AFTER_SHA", deploy.stage.sha256(b"manifest").hexdigest()))
        self.api = self.enterContext(patch.object(deploy, "api"))
        self.active = self.enterContext(patch.object(deploy, "active", side_effect=["old"]))
        self.bindings = self.enterContext(patch.object(deploy, "bindings", return_value={"ASSETS": {}}))
        self.verify = self.enterContext(patch.object(deploy, "verify"))

    def run_release(self):
        deploy.activate("origin", {"ok": True}, "old", "new")

    def versions(self):
        return [c.args[1]["versions"] for c in self.api.call_args_list if len(c.args) > 1]

    def test_success(self):
        self.run_release()
        self.assertEqual(self.versions(), [[{"version_id": "new", "percentage": 100}]])
        self.verify.assert_called_once_with("origin", {"ok": True}, "new")

    def test_changed_binding(self):
        self.bindings.side_effect = [{"ASSETS": {}}, {}]
        with self.assertRaises(RuntimeError):
            self.run_release()
        self.assertFalse(self.versions())

    def test_changed_module(self):
        self.api.side_effect = ["old module", "new module"]
        with self.assertRaisesRegex(ValueError, "module drift"):
            self.run_release()
        self.assertFalse(self.versions())

    def test_drift_after_upload(self):
        self.fetch.return_value = b"another release"
        with self.assertRaises(ValueError):
            self.run_release()
        self.assertFalse(self.versions())

    def test_another_operator_activated_candidate(self):
        self.active.side_effect = ["new"]
        with self.assertRaises(deploy.ChangedDeployment):
            self.run_release()
        self.assertFalse(self.versions())

    def test_other_release_before_switch(self):
        self.active.side_effect = ["other", "other"]
        with self.assertRaises(RuntimeError):
            self.run_release()
        self.assertFalse(self.versions())

    def test_rollback_and_verify(self):
        self.active.side_effect = ["old", "new", "new"]
        self.verify.side_effect = [ValueError("unhealthy"), None]
        with self.assertRaisesRegex(ValueError, "unhealthy"):
            self.run_release()
        self.assertEqual(self.versions(), [
            [{"version_id": "new", "percentage": 100}],
            [{"version_id": "old", "percentage": 100}],
        ])
        self.assertEqual(self.verify.call_args, call("origin", {"ok": True}, "old", rollback=True))

    def test_concurrent_rollout_after_switch(self):
        self.active.side_effect = ["old", "other"]
        self.verify.side_effect = ValueError("new version active")
        with self.assertRaises(ValueError):
            self.run_release()
        self.assertEqual(len(self.versions()), 1)


class Guards(unittest.TestCase):
    def test_module_digest_and_entry(self):
        def response(js):
            body = BytesIO(b'--version\r\nContent-Disposition: form-data; name="worker.mjs"; filename="worker.mjs"\r\n'
                           b'Content-Type: application/javascript+module\r\n\r\n' + js + b'\r\n--version--\r\n')
            body.headers = {"content-type": "multipart/form-data; boundary=version", "cf-entrypoint": "worker.mjs"}
            return body
        self.assertNotEqual(deploy.modules(response(b"a")), deploy.modules(response(b"b")))
        missing = response(b"a")
        missing.headers["cf-entrypoint"] = "missing"
        with self.assertRaises(ValueError):
            deploy.modules(missing)

    def test_no_split_traffic(self):
        with patch.object(deploy, "api", return_value={"deployments": [{"versions": [
            {"version_id": "a", "percentage": 60}, {"version_id": "b", "percentage": 40},
        ]}]}):
            with self.assertRaisesRegex(ValueError, "in-progress"):
                deploy.active()

    def test_missing_bridge(self):
        with patch.object(deploy.stage, "fetch", return_value=b'{"ok":true,"service":"lupine-desktop"}'):
            with self.assertRaisesRegex(ValueError, "binding"):
                deploy.health("origin")

    def test_reject_missing_secrets(self):
        with patch.object(deploy, "api", return_value={"resources": {"bindings": [
            {"name": "CONTROL_PLANE", "type": "service", "service": "glim-think-v1"},
            {"name": "ASSETS", "type": "assets"},
        ]}}):
            with self.assertRaisesRegex(ValueError, "bindings"):
                deploy.bindings("old")
