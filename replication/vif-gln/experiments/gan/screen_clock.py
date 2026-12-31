"""Measure or independently rescore the CHOLMOD stream with the extra precision screen."""

import argparse
from collections import Counter
import gzip
import json
import os
from pathlib import Path
import time
import sys

import numpy as np
from analyze import timing
from challenge import HERE, LARGE, sequence
from cholesky import Factory, once, substitute
from compare import errors
from geometry import check, operator
from screen import Screened
from transfer import samples

SEED = 611073
ARMS = (
    "unblocked",
    "original",
    "adaptive",
)  # adaptive is the screened candidate for analyze.timing
SIZES = dict(local=15, mixed=29, cold=17)


def orders():
    rng = np.random.default_rng(SEED)
    return {
        k: {
            s: [rng.permutation(ARMS).tolist() for _ in range(5)]
            for s in (("local", "mixed") if k in LARGE else ("cold",))
        }
        for k in (*LARGE, "W256", "Z384")
    }


def trial(key, frames, arm, cvx, chol):
    if arm != "adaptive":
        answers, t = once(key, frames, "cholmod" if arm == "unblocked" else "adaptive", cvx, chol)
        t.update(method=arm, answers=answers)
        return t
    start = time.perf_counter_ns()
    cpu = time.process_time_ns()
    factory = Factory(frames[0].shape[0] - 3, cvx, chol)
    with substitute(factory):
        stream = Screened(operator(key))
        answers = [stream.decide(H) for H in frames]
    cpu = time.process_time_ns() - cpu
    wall = time.perf_counter_ns() - start
    return dict(
        method=arm, answers=answers, cpu=cpu * 1e-9, wall=wall * 1e-9, reused=factory.reused
    )


def measure(output):
    import cvxopt
    from cvxopt import cholmod

    check(
        cvxopt.__version__ == "1.3.2" and len(os.sched_getaffinity(0)) == 1,
        "Use pinned CVXOPT on one CPU",
    )
    check(
        all(
            os.environ.get(k) == "1"
            for k in (
                "OPENBLAS_NUM_THREADS",
                "OMP_NUM_THREADS",
                "MKL_NUM_THREADS",
                "BLIS_NUM_THREADS",
            )
        ),
        "Use one thread",
    )
    cholmod.options["supernodal"] = 2
    warm = [H for _, H, _ in sequence("W96")]
    for m in ARMS:
        trial("W96", warm, m, cvxopt, cholmod)
    records = {}
    for key, work in orders().items():
        records[key] = {}
        frames = [H for _, H, _ in (sequence(key) if key in LARGE else samples(key))]
        for name, plan in work.items():
            group = records[key][name] = []
            for order in plan:
                group.append([trial(key, frames[: SIZES[name]], m, cvxopt, cholmod) for m in order])
                print(key, name, len(group), file=sys.stderr, flush=True)
    raw = json.dumps(
        dict(cvxopt=cvxopt.__version__, seed=SEED, records=records), allow_nan=False
    ).encode()
    with output.open("xb") as f:
        f.write(gzip.compress(raw, mtime=0))


def audit(path):
    x = json.loads(gzip.decompress(path.read_bytes()))
    json.dumps(x, allow_nan=False)
    check(
        x["cvxopt"] == "1.3.2" and x["seed"] == SEED and list(x["records"]) == list(orders()),
        "Bad trial metadata",
    )
    panels = {}
    verdict = {w: [] for w in SIZES}
    total = 0
    for k, work in orders().items():
        ref = json.loads(
            (HERE / ("data" if k in LARGE else "additional") / "reference.json").read_text()
        )[k]
        targets = list((ref["frames"] if k in LARGE else ref).values())
        check(list(x["records"][k]) == list(work), "Missing stream")
        for w, order in work.items():
            rows = x["records"][k][w]
            rec = {clock: timing(rows, order, clock) for clock in ("cpu", "wall")}
            methods = rec["scores"] = {}
            failed = 0
            for m in ARMS:
                scores = []
                routes = Counter()
                for group in rows:
                    ans = next(r["answers"] for r in group if r["method"] == m)
                    for a, b in zip(ans, targets[: SIZES[w]], strict=True):
                        total += 1
                        routes[a["route"] if a else "unresolved"] += 1
                        if a is None:
                            failed += 1
                        else:
                            scores.append(errors(a, b))
                bad = sum(not s["ok"] for s in scores)
                failed += bad
                methods[m] = dict(
                    inaccurate=bad,
                    routes=dict(routes),
                    max_log=max((s["log"] or 0 for s in scores), default=None),
                    max_compliance=max((s["compliance"] or 0 for s in scores), default=None),
                )
            rec["failed"] = failed
            panels[k + "_" + w] = rec
            wall = rec["wall"]["unblocked"]
            verdict[w].append(failed == 0 and wall["ratio"] >= 1.2 and wall["wins"] >= 4)
    check(total == 1830, "Incomplete timing run")
    return dict(
        passed=True, n=total, speed_met={w: all(v) for w, v in verdict.items()}, measurements=panels
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--measure", type=Path)
    args = parser.parse_args()
    if args.measure:
        measure(args.measure)
    print(json.dumps(audit(args.measure or HERE / "cost.json.gz"), allow_nan=False, indent=2))
