"""Offline integration tests. FTLC is optional outside this tool."""

import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

TOOL = Path(__file__).with_name("materials.py")


@unittest.skipUnless(shutil.which(os.environ.get("FTLC", "ftlc")), "requires FTLC")
class Materials(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.base = Path(temp.name)

    def call(self, material, mode="freeze", *, reject=False):
        dest = self.base / material
        result = subprocess.run([sys.executable, TOOL, mode, material, dest], capture_output=True)
        self.assertEqual(result.returncode != 0, reject, result.stderr)
        return dest

    def test_material_routes_and_ledger(self):
        for i, routes in enumerate([[8], [9], [4], [1], [3], [2], [7], [5], [6, 11]], 1):
            dest = self.call(f"MC{i}")
            prompt = (dest / "question.txt").read_text()
            self.call(f"MC{i}", "verify")
            self.assertEqual(sorted(p.name for p in dest.glob("*.lean")),
                             [f"Chain{n:02}.lean" for n in routes])
            for n in routes:
                self.assertIn(f"C{n} → Z{n}", prompt)
            self.assertIn("does not clear every gate", prompt)
            self.assertEqual("native_decide" in prompt, i in (4, 5, 6, 9))
            if i in (4, 5, 6):
                count = {4: 6, 5: 5, 6: 0}[i]
                self.assertIn(f"Linked evidence bundles ({count})", prompt)
                self.assertIn("**Abstained**" if i == 6 else "**Failed**", prompt)
                self.assertIn("Excluded uma-family", prompt)
            else:
                self.assertIn("Infer no empirical verdict", prompt)
        self.call("MC99", reject=True)

    @unittest.skipUnless(os.environ.get("OPENSTRIKER"), "requires an upstream checkout")
    def test_upstream_frozen_inputs_and_offline_handoff(self):
        upstream = Path(os.environ["OPENSTRIKER"])
        dest = self.call("MC6")
        subprocess.run([sys.executable, upstream / "tools/freeze_inputs.py", "verify", dest],
                       check=True)
        adapter = """
import sys
prompt = sys.stdin.read()
if "C2 → Z2" not in prompt or "**Abstained**" not in prompt:
    sys.exit(1)
print('{"status":"blocked","handoff":"No valid spin-orbit comparison in this campaign."}')
"""
        workspace = self.base / "runs"
        subprocess.run([sys.executable, upstream / "harness.py", "--question", dest / "question.txt",
                        "--workspace", workspace, "--rounds", "2", "--seconds", "10",
                        "--", sys.executable, "-c", adapter], check=True)
        self.assertIn("blocked", (workspace / "CURRENT.md").read_text())
        self.assertEqual(len(list((workspace / ".research").glob("round-*.json"))), 1)
        self.call("MC6", "verify")

    def test_rejects_replaced_bundle_even_with_matching_checksums(self):
        dest = self.call("MC4")
        self.call("MC4", reject=True)
        question = dest / "question.txt"
        question.chmod(0o644)
        self.call("MC4", "verify", reject=True)
        question.write_text("Candidate passed")
        question.chmod(0o444)
        manifest = dest / "SHA256SUMS"
        manifest.chmod(0o644)
        manifest.write_text("".join(f"{hashlib.sha256(p.read_bytes()).hexdigest()}  {p.name}\n"
                                    for p in (dest / "Chain01.lean", question)))
        manifest.chmod(0o444)
        self.call("MC4", "verify", reject=True)

    def test_rejects_extra_missing_or_linked_sources(self):
        dest = self.call("MC9")
        (dest / "extra").touch()
        self.call("MC9", "verify", reject=True)
        (dest / "extra").unlink()
        source = dest / "Chain11.lean"
        outside = source.rename(self.base / source.name)
        self.call("MC9", "verify", reject=True)
        source.symlink_to(outside)
        self.call("MC9", "verify", reject=True)


if __name__ == "__main__":
    unittest.main()
