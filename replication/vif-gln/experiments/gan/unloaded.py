"""Direct high-precision check of cancellations invisible to the three loads."""

import argparse
import math
import json
from pathlib import Path
from collections import Counter

import numpy as np
from scipy import sparse

from compare import errors
from geometry import BOXES, EXTRA, check, operator
from challenge import sequence, store
from transfer import samples
from router import Stream, matrix, full, result
from oracle import oracle
from screen import Screened, decimal_answer

ROOT = Path(__file__).resolve().parent


def read(path):
    return json.loads((ROOT / path).read_text())


def lift(K):
    n = K.shape[0]
    T = np.vstack((-np.tile(np.eye(3), (1, n // 3)), np.eye(n)))
    H = T @ K @ T.T
    # Duplicate the lower triangle of the new pin block after summation.
    H = np.tril(H) + np.tril(H, -1).T
    check(np.array_equal(H[3:, 3:], K), "Changed grounded input")
    return sparse.csr_matrix(H)


def attempt(function, H):
    try:
        a = function(H)
    except ValueError as exc:
        if str(exc) != "Unresolved dense load":
            raise
        a = None
    return a


def run(H0, R, H):
    methods = {"stream": Stream(R), "screened": Screened(R)}
    for s in methods.values():
        check(s.decide(H0)["valid"], "Bad base")
    return {m: attempt(s.decide, H) for m, s in methods.items()} | {
        "full": attempt(full, matrix(H)),
        "dense": oracle(H, 1),
    }


def toy():
    R = sparse.diags([-1.0, 1.0, 1.0] * 2, format="csr")
    K = np.eye(6)
    K[3:5, 3:5] = [[3.0, 3.0], [3.0, 3.0 + 3e-10]]
    expected = result(math.log(3 * (K[4, 4] - 3)), np.eye(3), "analytic")
    return dict(answers=run(lift(np.eye(6)), R, lift(K)), reference=expected)


def ideal_input():
    with np.load(ROOT / "limit/data/ideal.npz", allow_pickle=False) as z:
        return sparse.csr_matrix(z["H"])


def new_cases(rotated):
    H0 = ideal_input()
    K = matrix(H0).toarray()
    for j in (6, 49, 124):
        v = K[:, j].copy()
        denom = K[j, j]
        if rotated:
            v += (4 / 3) * K[:, j + 1]
            denom = v[j] + (4 / 3) * v[j + 1]
        weight = np.outer(v, v)
        for p in (7, 9, 10, 11, 13):
            for sign in (1, -1):
                delta = sign * 10.0 ** (-p)
                H = lift(K - weight * ((1 - delta) / denom))
                yield f"{j}/{sign * p}", H0, H


def previous_cases():
    H = ideal_input().toarray()
    known = read("limit/data/results.json")
    for row, case in zip(known["rows"], known["decimal"]["records"], strict=True):
        x = H.copy()
        z = row["diagonal"] - x[3, 3]
        x[3, 3] = row["diagonal"]
        x[0, 0] += z
        x[0, 3] -= z
        x[3, 0] -= z
        s = Screened(operator("Z64"))
        s.decide(sparse.csr_matrix(H))
        ref = case["truth"]
        if ref["valid"]:
            ref = result(float(ref["logdet"]), np.array(ref["compliance"], dtype=float), "limit")
        yield (
            str(row["side"] * row["exponent"]),
            dict(reference=ref, answers={"screened": s.decide(sparse.csr_matrix(x))}),
        )


def material_cases():
    for folder, keys, fn in (("data", BOXES, sequence), ("additional", EXTRA, samples)):
        truth = read(f"{folder}/reference.json")
        saved = read(f"{folder}/answers.json")
        for key in keys:
            s = Screened(operator(key))
            a = saved[key] if key in EXTRA else saved[key]["frames"]
            b = truth[key] if key in EXTRA else truth[key]["frames"]
            for name, H, _ in fn(key):
                answer = s.decide(H)
                if key in EXTRA and name == "ideal":
                    continue
                yield (
                    key + "/" + name,
                    dict(
                        reference=b[name],
                        original=a[name]["adaptive"]["route"],
                        answers={"screened": answer},
                    ),
                )


def panel(rotated):
    raw = {}
    for label, H0, H in new_cases(rotated):
        raw[label] = dict(
            answers=run(H0, operator("Z64"), H), reference=decimal_answer(matrix(H), 70, True)
        )
    return raw


def collect():
    return dict(
        toy={"exact": toy()},
        hidden=panel(False),
        rotated=panel(True),
        previous=dict(previous_cases()),
        material=dict(material_cases()),
    )


def score(data):
    groups = {}
    for name, count in (
        ("toy", 1),
        ("hidden", 30),
        ("rotated", 30),
        ("previous", 20),
        ("material", 244),
    ):
        rows = data[name]
        methods = (
            ("stream", "full", "dense", "screened")
            if name in ("toy", "hidden", "rotated")
            else ("screened",)
        )
        check(
            len(rows) == count and all(set(x["answers"]) == set(methods) for x in rows.values()),
            "Coverage",
        )
        group = {}
        for method in methods:
            routes = Counter()
            failed = []
            max_log = max_c = 0.0
            for key, row in rows.items():
                a = row["answers"][method]
                if a is None:
                    routes["refused"] += 1
                    continue
                routes[a.get("route", method)] += 1
                test = errors(a, row["reference"])
                if not test["ok"]:
                    failed.append(key)
                max_log = max(max_log, test["log"] or 0.0)
                max_c = max(max_c, test["compliance"] or 0.0)
            group[method] = dict(
                routes=dict(routes), failures=failed, worst_log=max_log, worst_compliance=max_c
            )
        groups[name] = dict(
            n=count, positive=sum(r["reference"]["valid"] for r in rows.values()), methods=group
        )
    changed = [
        k
        for k, r in data["material"].items()
        if (r["answers"]["screened"] or {}).get("route") != r["original"]
    ]
    met = all(
        not g["methods"]["screened"]["failures"]
        and "refused" not in g["methods"]["screened"]["routes"]
        for g in groups.values()
    )
    return dict(groups=groups, material_changes=changed, screen_met=met)


def audit(deep):
    data = read("unloaded.json")
    report = score(data)
    check(
        score({"toy": {"exact": toy()}, **{k: v for k, v in data.items() if k != "toy"}}) == report,
        "Changed witness",
    )
    if deep:
        fresh = collect()
        check(list(fresh) == list(data) and score(fresh) == report, "Stress outcomes changed")
        for panel, rows in fresh.items():
            for k, row in rows.items():
                old = data[panel][k]
                check(errors(row["reference"], old["reference"])["ok"], "Changed reference")
                for m, v in row["answers"].items():
                    w = old["answers"][m]
                    check(
                        (v is None and w is None)
                        or (
                            v is not None
                            and w is not None
                            and v.get("route", m) == w.get("route", m)
                            and errors(v, w)["ok"]
                        ),
                        "Different result",
                    )
    return dict(passed=True, deep=deep, **report)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--collect", type=Path)
    p.add_argument("--deep", action="store_true")
    args = p.parse_args()
    if args.collect:
        fresh = collect()
        store(args.collect, fresh)
        summary = score(fresh)
    else:
        summary = audit(args.deep)
    print(json.dumps(summary, indent=2, allow_nan=False))
