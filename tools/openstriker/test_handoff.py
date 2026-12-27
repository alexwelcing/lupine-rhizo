"""Exercise the frozen MC6 question and native research loop together, offline."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
COMPILER = os.environ.get("FTLC", "ftlc")
TASK = "local:handoff:mc6"
ADAPTER = """import json, sys

prompt = sys.stdin.read()
if "C2 → Z2" not in prompt or "**Abstained**" not in prompt or "Linked evidence bundles (0)" not in prompt:
    raise SystemExit("Expected the frozen Z2 abstention")
# Exclusive creation also makes a second adapter invocation fail.
with open("prompt.txt", "x", encoding="utf-8") as stream:
    stream.write(prompt)
print(json.dumps({"status": "blocked", "handoff": "Missing spin-orbit reference. Preserve abstention."}))
"""


@unittest.skipUnless(sys.platform == "linux" and shutil.which(COMPILER), "requires Linux and FTLC")
class Handoff(unittest.TestCase):
    def test_verified_abstention_survives_restart(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bundle, work = root / "inputs", root / "work"
            controller, adapter = root / "controller", root / "adapter.py"
            adapter.write_text(ADAPTER, encoding="utf-8")
            for mode in ("freeze", "verify"):
                subprocess.run([sys.executable, "-I", HERE / "materials.py", mode, "MC6", bundle],
                               check=True, timeout=60)
            question = bundle / "question.txt"
            normalized = question.read_text(encoding="utf-8").strip()
            subprocess.run([COMPILER, "-std=c++23", HERE / "loop/loop.cpp", "-o", controller],
                           check=True, timeout=60)
            command = [
                sys.executable, "-I", HERE / "loop/run.py", "--controller", controller,
                "--agent", adapter, "--question", question, "--workspace", work,
                "--agenda-task-id", TASK, "--max-rounds", "2", "--seconds", "5",
            ]
            store = work / ".research"
            checkpoint = store / "round-00000001.json"
            for attempt in range(2):
                result = subprocess.run(command, check=True, timeout=15, text=True, stdout=subprocess.PIPE)
                self.assertEqual(result.stdout.strip(), "Round 1 · blocked")
                self.assertIn(normalized, (work / "prompt.txt").read_text(encoding="utf-8"))
                self.assertEqual(list(store.glob("round-*.json")), [checkpoint])
                if attempt == 0:
                    original = checkpoint.read_bytes()
                    self.assertEqual(json.loads(original)["status"], "blocked")
                else:
                    self.assertEqual(checkpoint.read_bytes(), original)
                self.assertEqual(json.loads((store / "agenda-receipt.json").read_bytes()), {
                    "agenda_task_id": TASK,
                    "result_metadata": {
                        "workflow": "openstriker", "outcome": "blocked", "round": 1,
                        "question_sha256": hashlib.sha256(normalized.encode()).hexdigest(),
                        "review_required": True,
                    },
                })
                self.assertFalse((store / "verification.json").exists())


if __name__ == "__main__":
    unittest.main()
