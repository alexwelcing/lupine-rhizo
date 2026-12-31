"""Check the distribution, replay the numerical evidence, and run fault tests."""

import hashlib
import json
import math
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent


def check(obj, message):
    if not obj:
        raise ValueError(message)


def close(a, b, path=""):
    if isinstance(a, dict):
        check(a.keys() == b.keys(), "fields " + path)
        for k in a:
            close(a[k], b[k], path + "/" + k)
    elif isinstance(a, list):
        for i, (x, y) in enumerate(zip(a, b, strict=True)):
            close(x, y, f"{path}/{i}")
    elif isinstance(a, float):
        check(
            math.isfinite(a) and math.isclose(a, b, rel_tol=1e-10, abs_tol=5e-8),
            "numeric mismatch " + path,
        )
    else:
        check(type(a) is type(b) and a == b, "mismatch " + path)


def invoke(*argv):
    env = os.environ.copy()
    for key in (
        "OPENBLAS_NUM_THREADS",
        "OMP_NUM_THREADS",
        "MKL_NUM_THREADS",
        "BLIS_NUM_THREADS",
        "NUMEXPR_NUM_THREADS",
    ):
        env[key] = "1"
    return subprocess.run(
        [sys.executable, "-B", *argv],
        cwd=ROOT,
        check=True,
        stdout=subprocess.PIPE,
        env=env,
        text=True,
        encoding="utf-8",
    ).stdout


def main():
    files = {}
    for line in (ROOT / "SHA256SUMS").read_text().splitlines():
        digest, rel = line.split("  ", 1)
        path = (ROOT / rel).resolve()
        check(
            path.is_relative_to(ROOT)
            and rel not in files
            and hashlib.sha256(path.read_bytes()).hexdigest() == digest,
            "integrity " + rel,
        )
        files[rel] = digest
    ledger = json.loads((ROOT / "ledger.json").read_text())
    for name, h in ledger["design"].items():
        check(files[name] == h, "plan mismatch")
    for name, expected in ledger["replay"].items():
        check(name in files and expected in files, "unlisted files")
        actual = json.loads(invoke(name))
        close(json.loads((ROOT / expected).read_text()), actual)
    check(invoke("export_xyz.py") == (ROOT / "structures.xyz").read_text(), "XYZ")
    invoke("-m", "unittest", "discover")
    faults = json.loads(invoke("dft/check_faults.py"))
    check(faults["rejected"] == 7, "fault tests")
    print(
        json.dumps(
            {
                "replay": "passed",
                "files": len(files),
                "reports": list(ledger["replay"].values()),
                "dft_faults_rejected": faults["rejected"],
            },
            indent=2,
        )
    )


if __name__ == "__main__":
    main()
