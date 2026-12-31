"""Randomized edits at previously unseen sites. See TRANSFER.md."""

import argparse
import json
import os
from pathlib import Path
import sys
import time
import numpy as np

from challenge import METHODS, ROUNDS, solve_stream, store, seal
from geometry import EXTRA, check, ideal, operator
from material import evaluate
from router import matrix, full, Stream, shadow

SEED = 123604


def samples(key):
    x, side, types = ideal(key)
    _, _, H = evaluate(x, side, types)
    yield "ideal", H, dict(moved=0, amplitude=0.0)
    rng = np.random.default_rng(83112 + list(EXTRA).index(key))
    sites = rng.permutation(np.arange(2, len(x)))
    pos = 0
    for count in (1, 2, 8, len(x)):
        for j in range(16):
            if count == len(x):
                ids = np.arange(count)
            else:
                ids = sites[pos : pos + count]
                pos += count
            check(len(ids) == count, "Site exhaustion")
            change = rng.normal(size=(count, 3))
            amp = 10 ** rng.uniform(-9, np.log10(0.03))
            y = x.copy()
            y[ids] += change * amp / np.max(np.linalg.norm(change, axis=1))
            _, _, H = evaluate(y, side, types)
            yield (
                f"move{count}-{j:02d}",
                H,
                dict(moved=count, amplitude=amp, sites="all" if count == len(x) else ids.tolist()),
            )


def predictions(key):
    R = operator(key)
    stream = Stream(R)
    out = {}
    for label, H, meta in samples(key):
        K = matrix(H)
        out[label] = dict(**meta, adaptive=stream.decide(H), sparse=full(K), mirror=shadow(K, R))
    return out


def reference(key):
    from oracle import oracle

    return {label: oracle(H, 1) for label, H, _ in samples(key)}


def orders():
    rng = np.random.default_rng(SEED)
    return {k: [rng.permutation(METHODS).tolist() for _ in range(ROUNDS)] for k in EXTRA}


def run(folder):
    check(len(os.sched_getaffinity(0)) == 1, "Pin one CPU")
    check(
        all(
            os.environ.get(k) == "1"
            for k in ("OPENBLAS_NUM_THREADS", "MKL_NUM_THREADS", "OMP_NUM_THREADS")
        ),
        "Limit threads",
    )
    folder.mkdir(parents=True)
    answer = {key: predictions(key) for key in EXTRA}
    store(folder / "answers.json", answer)
    timed = {}
    for key, order in orders().items():
        matrices = [H for _, H, _ in samples(key)][:17]
        trials = []
        for pair in order:
            trial = []
            for method in pair:
                start = time.perf_counter_ns()
                cpu = time.process_time_ns()
                guesses = solve_stream(key, matrices, method)
                cpu = time.process_time_ns() - cpu
                wall = time.perf_counter_ns() - start
                expected = [v[method] for v in answer[key].values()][:17]
                check(guesses == expected, "Changed transfer decisions")
                trial.append(dict(method=method, wall=wall * 1e-9, cpu=cpu * 1e-9))
            trials.append(trial)
            print(key, len(trials), file=sys.stderr, flush=True)
        timed[key] = trials
    store(folder / "times.json", dict(seed=SEED, records=timed))
    store(folder / "seal.json", seal(folder))


def score(folder):
    check(json.loads((folder / "seal.json").read_text()) == seal(folder), "Invalid transfer seal")
    store(folder / "reference.json", {k: reference(k) for k in EXTRA})


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("pass_name", choices=("predict", "reference"))
    p.add_argument("folder", type=Path)
    args = p.parse_args()
    (run if args.pass_name == "predict" else score)(args.folder)
