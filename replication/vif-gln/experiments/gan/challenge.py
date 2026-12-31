"""Route, time and independently score the GaN challenge in separate passes."""

import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import sys
import time

import numpy as np
from scipy import sparse
import scipy
from geometry import BOXES, frames, operator, check, ideal
from material import evaluate
from router import Stream, matrix, full, shadow

HERE = Path(__file__).resolve().parent
METHODS = ("sparse", "adaptive")
WORKLOADS = ("local", "mixed")
LARGE = ("W360", "Z512")
ROUNDS = 5
SEED = 4811


def store(p, record):
    with p.open("x") as f:
        json.dump(record, f, indent=2, allow_nan=False)
        f.write("\n")


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def seal(folder):
    return {name: digest(folder / name) for name in ("answers.json", "times.json")}


def sequence(key):
    for label, x, side, types in frames(key):
        energy, f, H = evaluate(x, side, types)
        yield label, H, dict(energy=energy, force_max=float(np.abs(f).max()), nnz=H.nnz)


def springs(key, H):
    v = np.array([1.0, 1.0, 0.0]) / np.sqrt(2) if key.startswith("W") else np.array([1.0, 0.0, 0.0])
    C = np.array(full(matrix(H))["compliance"])
    crit = 1 / float(v @ C @ v)
    # Preserve translations by applying a rank-one change to a relative displacement.
    u = sparse.csr_matrix(
        (np.r_[-v, v], (np.arange(6), np.zeros(6, dtype=int))), shape=(H.shape[0], 1)
    )
    for label, side in (("soft", -1), ("unstable", 1)):
        alpha = crit * (1 + side * 1e-5)
        yield label, H - (u @ u.T) * alpha, alpha


def invariants(key):
    rng = np.random.default_rng(11001)
    x, s, t = ideal(key)
    x[1, 0] += 0.02
    e, f, H = evaluate(x, s, t)
    p = rng.permutation(len(t))
    z = x[p] + s * rng.integers(-2, 3, size=x.shape)
    a, b, C = evaluate(z, s, t[p])
    c = (3 * p[:, None] + np.arange(3)).ravel()
    check(
        abs(e - a) < 1e-8
        and np.max(abs(f[p] - b)) < 1e-9
        and np.max(abs((C - H[c][:, c]).data), initial=0) < 1e-8,
        "Permutation or wrapping",
    )
    wrong = t.copy()
    wrong[[0, 1]] = wrong[[1, 0]]
    controls = {}
    for name, y, box, types in (
        ("species_swap", x, s, wrong),
        ("compressed", x * 0.88, s * 0.88, t),
    ):
        try:
            evaluate(y, box, types)
        except ValueError as exc:
            check("four-bond domain" in str(exc), "Unexpected rejection")
            controls[name] = True
        else:
            controls[name] = False
    return dict(**controls, permutation_rewrap=True)


def predictions(key):
    out = {}
    R = operator(key)
    stream = Stream(R)
    for label, H, meta in sequence(key):
        if label == "ideal":
            base = H
        K = matrix(H)
        out[label] = dict(**meta, adaptive=stream.decide(H), sparse=full(K), mirror=shadow(K, R))
    tests = {}
    for label, H, alpha in springs(key, base):
        K = matrix(H)
        tests[label] = dict(
            alpha=alpha, adaptive=stream.decide(H), sparse=full(K), mirror=shadow(K, R)
        )
    return dict(frames=out, springs=tests, controls=invariants(key))


def reference(key):
    from oracle import oracle

    out = {}
    for label, H, _ in sequence(key):
        if label == "ideal":
            base = H
        deep = key not in LARGE and (label == "ideal" or label.endswith("-6"))
        out[label] = oracle(H, 1, deep)
    tests = {label: oracle(H, 1) for label, H, _ in springs(key, base)}
    return dict(frames=out, springs=tests)


def orders():
    rng = np.random.default_rng(SEED)
    return {
        key: {w: [rng.permutation(METHODS).tolist() for _ in range(ROUNDS)] for w in WORKLOADS}
        for key in LARGE
    }


def solve_stream(key, matrices, method):
    if method == "sparse":
        return [full(matrix(H)) for H in matrices]
    check(method == "adaptive", "Unknown method")
    model = Stream(operator(key))
    return [model.decide(H) for H in matrices]


def timed(key, order, expected):
    matrices = [H for _, H, _ in sequence(key)]
    out = {}
    for workload in WORKLOADS:
        source = matrices[:15] if workload == "local" else matrices
        records = []
        for pair in order[workload]:
            trial = []
            for method in pair:
                start = time.perf_counter_ns()
                cpu = time.process_time_ns()
                guesses = solve_stream(key, source, method)
                cpu = time.process_time_ns() - cpu
                wall = time.perf_counter_ns() - start
                wanted = [v[method] for v in expected["frames"].values()][: len(source)]
                check(
                    len(guesses) == len(wanted) and guesses == wanted,
                    "Timing answers differ from routing pass",
                )
                trial.append(dict(method=method, wall=wall * 1e-9, cpu=cpu * 1e-9))
            records.append(trial)
            print(key, workload, len(records), flush=True, file=sys.stderr)
        out[workload] = records
    return out


def generate(folder):
    folder.mkdir(parents=True)
    check(len(os.sched_getaffinity(0)) == 1, "Pin one CPU for timing")
    check(
        all(
            os.environ.get(k) == "1"
            for k in ("OPENBLAS_NUM_THREADS", "MKL_NUM_THREADS", "OMP_NUM_THREADS")
        ),
        "Limit threads",
    )
    answer = {}
    for key in BOXES:
        print("Routing", key, file=sys.stderr, flush=True)
        answer[key] = predictions(key)
    store(folder / "answers.json", answer)
    for key in ("W96", "Z64"):
        warm = [H for _, H, _ in sequence(key)]
        for method in METHODS:
            solve_stream(key, warm, method)
    trials = {k: timed(k, plan, answer[k]) for k, plan in orders().items()}
    store(
        folder / "times.json",
        dict(
            python=sys.version.split()[0],
            numpy=np.__version__,
            scipy=scipy.__version__,
            cpu_count=1,
            seed=SEED,
            records=trials,
        ),
    )
    store(folder / "seal.json", seal(folder))


def score(folder):
    check(json.loads((folder / "seal.json").read_text()) == seal(folder), "Invalid prediction seal")
    store(folder / "reference.json", {key: reference(key) for key in BOXES})


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("pass_name", choices=("predict", "reference"))
    p.add_argument("folder", type=Path)
    args = p.parse_args()
    (generate if args.pass_name == "predict" else score)(args.folder)
