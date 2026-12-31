"""Exploratory paired timing of CHOLMOD with and without mirror decomposition."""

import argparse
from collections import OrderedDict
import gzip
import hashlib
import json
import os
from pathlib import Path
import sys
import time

import numpy as np
from scipy import sparse, linalg

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import challenge
import cholesky
from geometry import check
import router

METHODS = ("mirror", "unprojected")
SEED = 261513
SIZES = {"local": 15, "mixed": 29}


def orders():
    rng = np.random.default_rng(SEED)
    return {
        k: {w: [rng.permutation(METHODS).tolist() for _ in range(5)] for w in SIZES}
        for k in ("W360", "Z512")
    }


class Original:
    def __init__(self, K, cvx, chol):
        self.A = K
        # Only this handle survives for all subsequent patches. Shifted and
        # fallback factorizations may overwrite each other, never this one.
        self.lu, self.log = cholesky.Factory(K.shape[0], cvx, chol)(K)
        mu = router.MAX_FLOOR
        for _ in range(12):
            try:
                router.factor(K - mu * sparse.eye(K.shape[0], format="csc"))
                self.gap = mu
                break
            except router.FAILED:
                mu /= 4
        else:
            raise linalg.LinAlgError("No positive floor")
        self.y = self.solve(router.loads(K.shape[0]))
        self.C = self.y[:3]

    def solve(self, b):
        y = self.lu.solve(b)
        if router.maxabs(self.A @ y - b) > 1e-9:
            raise linalg.LinAlgError("Unprojected solve residual")
        return y


class Plain:
    patch = router.Stream.patch

    def __init__(self):
        self.cache = OrderedDict()
        self.base = None

    def run(self, matrices, cvx, chol):
        K = router.matrix(matrices[0])
        try:
            m = self.base = Original(K, cvx, chol)
            yield router.result(m.log, m.C, "setup", m.gap, 0.0)
        except router.FAILED:
            yield router.full(K)
        for H in matrices[1:]:
            K = router.matrix(H)
            if self.base is not None:
                D = K - m.A
                s = float(np.abs(D.data).sum())
                if router.accepted(s, m.gap):
                    yield router.result(m.log, m.C, "reuse", m.gap, s)
                    continue
                try:
                    ans = self.patch(D)
                    if ans is not None:
                        yield ans
                        continue
                except router.FAILED:
                    pass
            yield router.full(K)


def once(key, matrices, method, cvx, chol):
    start = time.perf_counter_ns()
    cpu = time.process_time_ns()
    factory = cholesky.Factory(matrices[0].shape[0] - 3, cvx, chol)
    with cholesky.substitute(factory):
        if method == "mirror":
            out = challenge.solve_stream(key, matrices, "adaptive")
        else:
            out = list(Plain().run(matrices, cvx, chol))
    cpu = time.process_time_ns() - cpu
    wall = time.perf_counter_ns() - start
    return dict(
        method=method,
        cpu=cpu * 1e-9,
        wall=wall * 1e-9,
        reused=factory.reused,
        answers=out,
    )


def main(folder):
    import cvxopt
    from cvxopt import cholmod

    check(cvxopt.__version__ == "1.3.2", "Use pinned CVXOPT")
    check(len(os.sched_getaffinity(0)) == 1, "Pin one CPU")
    check(
        all(
            os.environ.get(k) == "1"
            for k in (
                "OPENBLAS_NUM_THREADS",
                "MKL_NUM_THREADS",
                "OMP_NUM_THREADS",
                "BLIS_NUM_THREADS",
            )
        ),
        "Limit threads",
    )
    folder.mkdir(parents=True)
    cholmod.options["supernodal"] = 2
    warm = [H for _, H, _ in challenge.sequence("W96")]
    for m in METHODS:
        once("W96", warm, m, cvxopt, cholmod)
    report = {}
    for key, streams in orders().items():
        report[key] = {}
        matrices = [H for _, H, _ in challenge.sequence(key)]
        for workload, order in streams.items():
            frames = matrices[: SIZES[workload]]
            trials = []
            for pair in order:
                trials.append([once(key, frames, m, cvxopt, cholmod) for m in pair])
                print(key, workload, len(trials), flush=True, file=sys.stderr)
            report[key][workload] = trials
    result = dict(seed=SEED, cvxopt=cvxopt.__version__, records=report)
    raw = gzip.compress(json.dumps(result, allow_nan=False).encode(), mtime=0)
    (folder / "trials.json.gz").write_bytes(raw)
    (folder / "trials.sha256").write_text(
        hashlib.sha256(raw).hexdigest() + "  trials.json.gz\n"
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path)
    main(parser.parse_args().destination)
