"""Exploratory direct Cholesky and alternative backend. CVXOPT only for measurement."""

import argparse
from collections import Counter
from contextlib import contextmanager
import json
import os
from pathlib import Path
import sys
import time

import numpy as np
from scipy import linalg
from challenge import HERE, LARGE, WORKLOADS, ROUNDS, sequence, solve_stream, store
from geometry import EXTRA, check
from compare import errors
import transfer
import router

METHODS = ("dense", "cholmod", "adaptive")
SEED = 43307


def orders():
    rng = np.random.default_rng(SEED)
    return {
        key: {
            w: [rng.permutation(METHODS).tolist() for _ in range(ROUNDS)]
            for w in (WORKLOADS if key in LARGE else ("cold",))
        }
        for key in (*LARGE, *EXTRA)
    }


def dense(H):
    K = router.matrix(H)
    b = router.loads(K.shape[0])
    try:
        L = linalg.cholesky(K.toarray(order="F"), lower=True, overwrite_a=True, check_finite=False)
    except linalg.LinAlgError:
        return router.no_answer("indefinite")
    y = linalg.cho_solve((L, True), b, check_finite=False)
    check(router.maxabs(K @ y - b) < 1e-9, "Dense residual")
    return router.result(2 * np.log(L.diagonal()).sum(), y[:3], "dense")


class Solve:
    def __init__(self, handle, cvx, chol):
        self.handle, self.cvx, self.chol = handle, cvx, chol

    def solve(self, rhs):
        b = self.cvx.matrix(rhs)
        self.chol.solve(self.handle, b)
        return np.array(b)


class Factory:
    def __init__(self, d, cvx, chol):
        self.d, self.cvx, self.chol = d, cvx, chol
        self.symbolic = None
        self.reused = 0

    def __call__(self, A):
        # The full unblocked solves can share symbolic analysis only if
        # their actual sparsity agrees. Keep live parity factors distinct.
        cacheable = A.shape[0] == self.d
        if cacheable:
            A = A.tobsr(blocksize=(3, 3)).tocsr()
        C = A.tocoo()
        mask = C.row >= C.col
        i, j = C.row[mask].astype(np.int64), C.col[mask].astype(np.int64)
        X = self.cvx.spmatrix(C.data[mask], i, j, A.shape, tc="d")
        same = (
            cacheable
            and self.symbolic is not None
            and np.array_equal(self.i, i)
            and np.array_equal(self.j, j)
        )
        if same:
            handle = self.symbolic
            self.reused += 1
        else:
            handle = self.chol.symbolic(X, uplo="L")
            if cacheable:
                self.symbolic = handle
                self.i, self.j = i, j
        try:
            self.chol.numeric(X, handle)
        except ArithmeticError as exc:
            raise linalg.LinAlgError("Nonpositive Cholesky") from exc
        diag = np.array(self.chol.diag(handle)).ravel()
        check(len(diag) == A.shape[0] and np.min(diag) > 0, "Cholesky diagonal")
        return Solve(handle, self.cvx, self.chol), float(2 * np.log(diag).sum())


@contextmanager
def substitute(factory):
    # This optional single-thread timing driver is a standalone process.
    prior = router.factor
    try:
        router.factor = factory
        yield
    finally:
        router.factor = prior


def once(key, matrices, m, cvx, chol):
    start = time.perf_counter_ns()
    cpu = time.process_time_ns()
    factory = Factory(matrices[0].shape[0] - 3, cvx, chol)
    if m == "dense":
        out = [dense(H) for H in matrices]
    else:
        with substitute(factory):
            out = solve_stream(key, matrices, "sparse" if m == "cholmod" else "adaptive")
    cpu = time.process_time_ns() - cpu
    wall = time.perf_counter_ns() - start
    return out, dict(
        method=m,
        cpu=cpu * 1e-9,
        wall=wall * 1e-9,
        reused=factory.reused,
        routes=dict(Counter(r["route"] for r in out)),
    )


def run(destination):
    import cvxopt
    from cvxopt import cholmod

    check(cvxopt.__version__ == "1.3.2", "Use pinned CVXOPT")
    check(len(os.sched_getaffinity(0)) == 1, "Pin one CPU")
    check(
        all(
            os.environ.get(k) == "1"
            for k in ("OPENBLAS_NUM_THREADS", "MKL_NUM_THREADS", "OMP_NUM_THREADS")
        ),
        "Limit threads",
    )
    cholmod.options["supernodal"] = 2
    warm = [H for _, H, _ in sequence("W96")]
    for m in METHODS:
        once("W96", warm, m, cvxopt, cholmod)
    report = {}
    for key, streams in orders().items():
        report[key] = {}
        pool = sequence(key) if key in LARGE else transfer.samples(key)
        matrices = [H for _, H, _ in pool]
        ref = json.loads(
            (HERE / ("data" if key in LARGE else "additional") / "reference.json").read_text()
        )[key]
        if key in LARGE:
            ref = ref["frames"]
        for workload, arrangement in streams.items():
            cases = matrices[: dict(local=15, mixed=29, cold=17)[workload]]
            trials = []
            for methods in arrangement:
                rows = []
                for m in methods:
                    out, entry = once(key, cases, m, cvxopt, cholmod)
                    err = [
                        errors(a, b)
                        for a, b in zip(out, list(ref.values())[: len(cases)], strict=True)
                    ]
                    entry["failed"] = sum(not x["ok"] for x in err)
                    for metric in ("log", "compliance"):
                        entry[metric] = max(x[metric] or 0 for x in err)
                    rows.append(entry)
                trials.append(rows)
                print(key, workload, len(trials), flush=True, file=sys.stderr)
            report[key][workload] = trials
    store(destination, dict(seed=SEED, cvxopt=cvxopt.__version__, records=report))


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("output", type=Path)
    run(p.parse_args().output)
