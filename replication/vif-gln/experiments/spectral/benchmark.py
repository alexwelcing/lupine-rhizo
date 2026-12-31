"""Retest determinant and sector analysis on the archived dense Hessians."""

import os

for var in ("OMP_NUM_THREADS", "OPENBLAS_NUM_THREADS", "MKL_NUM_THREADS", "BLIS_NUM_THREADS"):
    os.environ[var] = "1"

import argparse
import hashlib
import json
from pathlib import Path
import sys
import time
import numpy as np
import scipy
from fast import HERE, REFERENCE, check, evaluate
from spectrum import prefactor
import spectrum

METHODS = ("sectors", "dense_iter", "orbit_iter")
CASES = ("Cu4", "Al4", "Ni4", "Cu5", "Cu6", "Cu8")
TRIALS = 5
SEED = 8051


def orders():
    rng = np.random.default_rng(SEED)
    return {case: [rng.permutation(METHODS).tolist() for _ in range(TRIALS)] for case in CASES}


def checksum(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def provenance():
    scripts = ["PROTOCOL.md", "benchmark.py", "fast.py"]
    source = ["spectrum.py", "symmetry.py"]
    for name in CASES:
        source += [f"responses/{name}-1000-{k}.npz" for k in "xy"]
        source += [f"timings/{name}-1000.json"]
    return {
        "local": {k: checksum(HERE / k) for k in scripts},
        "vacancy": {k: checksum(REFERENCE / k) for k in source},
    }


def inputs(name):
    return [spectrum.hessian(REFERENCE / f"responses/{name}-1000-{k}.npz") for k in "xy"]


def reference(name):
    return json.loads((REFERENCE / f"timings/{name}-1000.json").read_text())


def validate(result, ref):
    for k, value in zip("xy", result["logs"], strict=True):
        check(abs(value - ref["diagnostics"][k]["log_positive"]) < 1e-6, "Log sum")
    check(abs(result["frequency_thz"] / ref["frequency_thz"] - 1) < 1e-7, "Product")
    check(result["wall_s"] > 0 and result["cpu_s"] > 0, "Invalid timer")
    if result["method"] == "sectors":
        check(result["eigen_residual"] is None, "Unmeasured residual")
    else:
        check(0 <= result["eigen_residual"] < 1e-8, "Negative mode residual")
        check(0 <= np.sqrt(3.0) * result["discarded_norm"] < 1e-4, "Symmetry")


def measure(pair, method, ref):
    cpu_start = time.process_time_ns()
    start = time.perf_counter_ns()
    if method == "sectors":
        values = [spectrum.evaluate(h, method) for h in pair]
        residual = dropped = None
    else:
        values, res, norms = zip(*(evaluate(h, method) for h in pair), strict=True)
        residual, dropped = max(res), max(norms)
    freq = prefactor(*values, pair[0][5])
    wall = time.perf_counter_ns() - start
    cpu = time.process_time_ns() - cpu_start
    result = dict(
        method=method,
        logs=list(values),
        frequency_thz=freq,
        wall_s=wall * 1e-9,
        cpu_s=cpu * 1e-9,
        eigen_residual=residual,
        discarded_norm=dropped,
    )
    validate(result, ref)
    return result


def run(directory):
    directory.mkdir(parents=True, exist_ok=False)
    metadata = dict(
        inputs_sha256=provenance(),
        numpy=np.__version__,
        scipy=scipy.__version__,
        python=sys.version.split()[0],
        seed=SEED,
        threads_requested=1,
        affinity_count=len(os.sched_getaffinity(0)) if hasattr(os, "sched_getaffinity") else None,
    )
    (directory / "setup.json").write_text(json.dumps(metadata, indent=2) + "\n")
    for case, runs in orders().items():
        pair, ref = inputs(case), reference(case)
        if case == "Cu4":
            for method in METHODS:
                measure(pair, method, ref)
        with (directory / f"{case}.jsonl").open("x") as fh:
            for index, order in enumerate(runs):
                for method in order:
                    result = measure(pair, method, ref)
                    record = dict(round=index, **result)
                    print(json.dumps(record, allow_nan=False), file=fh, flush=True)
                    print(
                        case, index, method, round(result["wall_s"], 4), file=sys.stderr, flush=True
                    )
        del pair


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("directory", type=Path)
    run(cli.parse_args().directory)
