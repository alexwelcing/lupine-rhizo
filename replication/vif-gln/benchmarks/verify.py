"""Offline independent-study entry point. Outputs a single JSON object."""

import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
from figure import figure

HERE = Path(__file__).resolve().parent


def run(folder, script, *flags):
    return json.loads(
        subprocess.check_output(
            [sys.executable, "-B", script, *flags],
            cwd=HERE / folder,
            text=True,
            env=dict(
                os.environ, OPENBLAS_NUM_THREADS="1", OMP_NUM_THREADS="1", MKL_NUM_THREADS="1"
            ),
        )
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--deep", action="store_true", help="Rebuild every large Cartesian Hessian")
    args = parser.parse_args()
    vacancy = run("vacancy", "verify.py", *(["--deep"] if args.deep else []))
    lithium = run("titanate", "verify.py")
    controls = run("titanate", "checks.py")
    if not (
        vacancy["passed"]
        and lithium["passed"]
        and controls == dict(invalid_rejected=4, edge_cases=4)
        and figure() == (HERE / "result.svg").read_text()
    ):
        raise ValueError("Benchmark review incomplete")
    print(
        json.dumps(
            dict(passed=True, vacancy=vacancy, titanate=lithium, controls=controls),
            indent=2,
            allow_nan=False,
        )
    )
