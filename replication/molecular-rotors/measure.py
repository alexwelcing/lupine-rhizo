"""Record six paired timings with every gradient and the original spectral answers."""

import argparse
import json
import os
import platform
import time
from importlib.metadata import version
from pathlib import Path

import numpy as np
from molecule import LABELS, NUMBERS, Model, check
from routes import ARMS, stream


def orders():
    return [
        ARMS[:: 1 if k == 0 else -1]
        for k in np.random.default_rng(42609).permutation([0] * 3 + [1] * 3)
    ]


def measure(folder):
    variables = [
        "OPENBLAS_NUM_THREADS",
        "OMP_NUM_THREADS",
        "MKL_NUM_THREADS",
        "BLIS_NUM_THREADS",
        "NUMEXPR_NUM_THREADS",
    ]
    check(all(os.getenv(k) == "1" for k in variables), "set all thread counts to one")
    poses = dict(np.load(folder / "structures.npz"))
    check(np.array_equal(poses["numbers"], NUMBERS), "species")
    model = Model()
    for state in LABELS:
        model(poses[state])
    tape = {}
    report = {
        "python": platform.python_version(),
        "arch": platform.machine(),
        "os": platform.system(),
        "versions": {k: version(k) for k in ("numpy", "scipy", "tblite", "cffi", "pycparser")},
        "threads": {k: os.getenv(k) for k in variables},
        "pinned": len(os.sched_getaffinity(0)) if hasattr(os, "sched_getaffinity") else None,
        "trials": [],
    }
    for i, order in enumerate(orders()):
        for arm in order:
            count = model.calls
            c = time.process_time()
            t = time.perf_counter()
            answers = [stream(model, poses[k], NUMBERS, arm) for k in LABELS]
            wall = time.perf_counter() - t
            cpu = time.process_time() - c
            trial = {"pair": i, "arm": arm, "calls": model.calls - count, "wall": wall, "cpu": cpu}
            report["trials"].append(trial)
            print(trial, flush=True)
            for k, (grad, w, log) in zip(LABELS, answers, strict=True):
                key = f"{i}_{arm}_{k}"
                tape[key] = grad
                tape[key + "_values"] = w
                tape[key + "_log"] = log
    with (folder / "trials.npz").open("xb") as f:
        np.savez_compressed(f, **tape)
    with (folder / "timing.json").open("x") as f:
        json.dump(report, f, indent=2, allow_nan=False)
        f.write("\n")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder", type=Path)
    measure(p.parse_args().folder)
