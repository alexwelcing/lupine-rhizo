"""Offline protocol and negative controls. Run directly with FTLC set to the compiler."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
CANDIDATE = """import json, sys
from pathlib import Path
prompt = sys.stdin.read()
assert "barrier ≤ 40 meV" in prompt
Path("value").write_text("41" if "BAD_UNITS" in prompt else "41000")
print(json.dumps({"status": "candidate", "handoff": "Inspect value in meV."}))
"""
CHECKER = """from pathlib import Path
if Path("value").read_text() != "41":
    print("x" * 1000, "BAD_UNITS")
    raise SystemExit(1)
"""


@unittest.skipUnless(os.name == "posix" and shutil.which(os.environ.get("FTLC", "ftlc")),
                     "requires POSIX and FTLC")
class Loop(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.temp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(cls.temp.cleanup)
        cls.exe = Path(cls.temp.name) / "loop"
        subprocess.run([os.environ.get("FTLC", "ftlc"), "-std=c++23", HERE / "loop.cpp",
                        "-o", cls.exe], check=True)

    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.store = self.root / "work" / ".research"
        self.question = self.root / "question.txt"
        self.question.write_text("Test a synthetic barrier ≤ 40 meV.\n", encoding="utf-8")

    def launch(self, agent, checker=None, limit=2, ok=True):
        script = self.root / "agent.py"
        script.write_text(agent, encoding="utf-8")
        command = [sys.executable, "-I", HERE / "run.py", "--question", self.question,
                   "--workspace", self.store.parent, "--controller", self.exe,
                   "--max-rounds", str(limit), "--seconds", "1", "--agent", script]
        if checker:
            path = self.root / "check.py"
            path.write_text(checker)
            command.extend(["--verify", path])
        result = subprocess.run(command, capture_output=True, text=True, timeout=10)
        self.assertEqual(result.returncode == 0, ok, result.stderr)
        return result.stdout

    def receipt(self):
        return json.loads((self.store / "verification.json").read_text())

    def test_feedback_and_mutated_candidate(self):
        self.assertIn("2 · checked", self.launch(CANDIDATE, CHECKER))
        self.assertEqual(self.receipt(), {"status": "passed", "round": 2})
        (self.store.parent / "value").write_text("0")
        self.assertIn("2 · rejected", self.launch("raise AssertionError", CHECKER, ok=False))
        self.assertEqual(self.receipt()["status"], "failed")
        self.assertEqual(len(list(self.store.glob("round-*.json"))), 2)

    def test_pending_and_verifier_error_never_dispatch_another_round(self):
        self.assertIn("1 · pending", self.launch(CANDIDATE))
        self.launch("raise AssertionError", "raise SystemExit(2)", ok=False)
        self.assertEqual(self.receipt(), {"status": "check_error", "round": 1})
        self.assertFalse((self.store / "round-00000002.json").exists())

    @unittest.skipUnless(os.environ.get("OPENSTRIKER"), "requires an upstream checkout")
    def test_upstream_demo_checkpoint_parity(self):
        upstream = Path(os.environ["OPENSTRIKER"]).resolve()
        agent = upstream / "examples/demo.py"
        reference = self.root / "reference"
        subprocess.run([sys.executable, upstream / "harness.py", "--workspace", reference,
                        "--question", self.question, "--rounds", "2", "--",
                        sys.executable, "-I", agent], check=True, timeout=10)
        subprocess.run([sys.executable, "-I", HERE / "run.py", "--question", self.question,
                        "--workspace", self.store.parent, "--controller", self.exe,
                        "--max-rounds", "2", "--agent", agent, "--verify",
                        upstream / "examples/check_squares.py"], check=True, timeout=10)
        for name in ("question.txt", "round-00000001.json", "round-00000002.json"):
            self.assertEqual((reference / ".research" / name).read_bytes(), (self.store / name).read_bytes())
        self.assertEqual(self.receipt()["status"], "passed")

    def test_handoff_budget_lock_and_pin(self):
        import fcntl

        first = """print('{"status":"continue","handoff":"Δ energy"}')"""
        self.assertIn("1 · limit", self.launch(first, limit=1))
        self.assertIn("1 · limit", self.launch("raise AssertionError", limit=1))
        with (self.store / "lock").open("a") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            self.launch(first, ok=False)
        second = """import sys
assert 'Round 2. Previous handoff: Δ energy' in sys.stdin.read()
print('{"status":"blocked","handoff":"missing reference"}')
"""
        self.assertIn("2 · blocked", self.launch(second))
        self.assertIn("2 · blocked", self.launch("raise AssertionError", limit=3))
        self.question.write_text("Another question")
        self.launch(first, ok=False)

    def test_malformed_timeout_and_oversize_never_commit(self):
        for script in ["import time; time.sleep(5)", "print(' ' * 32769)",
                       """print('{"status":"approved","handoff":"x"}')""",
                       """print('{"status":"blocked","handoff":" "}')""",
                       """import json; print(json.dumps(dict(status="candidate", handoff="a"*4001)))"""]:
            with self.subTest(script=script):
                self.launch(script, ok=False)
                self.assertFalse(list(self.store.glob("round-*.json")))


if __name__ == "__main__":
    unittest.main()
