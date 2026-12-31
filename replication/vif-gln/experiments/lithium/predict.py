"""Fit on train only and seal all test predictions before the scoring pass."""

import argparse
import json
from collections import Counter
from hashlib import sha256
from math import ceil
from pathlib import Path

import numpy as np

from extract import LOCKS, ROOT, dump, require

MODELS = {
    "geometry": ("geometry",),
    "periodic": ("fourier",),
    "base": ("bvse", "geometry"),
    "augmented": ("bvse", "geometry", "fourier"),
    "real": ("bvse", "geometry", "direct"),
}
RANKS = ("li_peak", "li_clearance", "host_clearance")


def load(path):
    return json.loads(path.read_text())


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def schedule(catalog, data):
    parents = catalog["parents"]
    reserved = {x for ids in catalog["excluded"].values() for x in ids}
    require(
        set(catalog["excluded"]) == set(LOCKS)
        and len(reserved) == 72
        and reserved <= parents.keys(),
        "Reserved parents",
    )
    require(
        len(parents) == 867 and sum(len(d["edges"]) for d in parents.values()) == 1681, "Inventory"
    )
    expected = {min(p["edges"]): m for m, p in parents.items() if m not in reserved}
    require(set(data) == set(expected), "Selected paths")
    for e, row in data.items():
        m = expected[e]
        require(
            row["parent"] == m and e.startswith(m + "_") and row["split"] == parents[m]["split"],
            "Parent mismatch",
        )
        require(np.isfinite(row["bvse"]), "Missing baseline")
        if "failed" not in row:
            for key, n in (("geometry", 8), ("fourier", 4), ("direct", 4)):
                require(len(row[key]) == n and np.isfinite(row[key]).all(), "Feature dimension")
    split = {s: sorted(e for e in data if data[e]["split"] == s) for s in ("train", "val", "test")}
    require([len(ids) for ids in split.values()] == [595, 124, 76], "Unexpected split counts")
    return split


def targets(records, edges):
    values = []
    errors = {}
    for e in edges:
        series = records[e]["relative_ev"]
        y = float(np.ptp(series))
        require(len(series) >= 3 and series[0] == 0 and np.isfinite(y), "Profile")
        d = abs(y - records[e]["index_ev"])
        if d > 0.0005:
            errors[e] = d
        values.append(y)
    return np.array(values), errors


def raw(row, keys):
    result = []
    for k in keys:
        result.extend([row[k]] if k == "bvse" else row[k])
    return result


def score(data, train, targets, other):
    median = float(np.median(targets))
    good = [i for i, e in enumerate(train) if "failed" not in data[e]]
    labels = targets[good]
    predictions = {e: dict(median=median, bvse=data[e]["bvse"]) for e in other}
    for name, keys in MODELS.items():
        A = np.array([raw(data[train[i]], keys) for i in good])
        mu = A.mean(axis=0)
        sd = A.std(axis=0)
        sd[sd == 0] = 1
        X = (A - mu) / sd
        beta = np.linalg.solve(X.T @ X + 10 * np.eye(X.shape[1]), X.T @ (labels - labels.mean()))
        for e in other:
            row = data[e]
            if "failed" in row:
                predictions[e][name] = median
            else:
                z = (np.array(raw(row, keys)) - mu) / sd
                predictions[e][name] = round(float(max(0, labels.mean() + z @ beta)), 9)
    return predictions


def ledger(catalog, data, development):
    split = schedule(catalog, data)
    train, val, test = (split[s] for s in ("train", "val", "test"))
    require(set(development) == set(train + val), "Development data overlap or omission")
    yt, et = targets(development, train)
    yv, ev = targets(development, val)
    pred = score(data, train, yt, val + test)
    rank = ceil(0.9 * (len(val) + 1))
    q = {
        name: round(float(np.sort(abs(yv - np.array([pred[e][name] for e in val])))[rank - 1]), 9)
        for name in pred[val[0]]
    }
    return dict(
        q=q,
        quantile_rank=rank,
        development_errors={**et, **ev},
        failures={e: r["failed"] for e, r in data.items() if "failed" in r},
        test_predictions={e: pred[e] for e in test},
    )


def seal(root):
    inputs = ("inputs.json", "inventory.json", "development.json", "predictions.json")
    return {f: digest(root / f) for f in inputs}


def immutable(root):
    require(seal(root) == load(root / "seal.json"), "Changed predictors or inputs")
    require(
        digest(root / "seal.json") == (ROOT / "PREDICTIONS.sha256").read_text().split()[0],
        "Different prediction ledger",
    )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("data", type=Path)
    root = p.parse_args().data
    require(
        not (root / "test.json").exists(), "Make fresh predictions before extracting test scores"
    )
    report = ledger(
        load(root / "inventory.json"), load(root / "inputs.json"), load(root / "development.json")
    )
    dump(root / "predictions.json", report)
    dump(root / "seal.json", seal(root))
    print("Ledger SHA-256", digest(root / "seal.json"))
    print("Feature problems", Counter(report["failures"].values()))
    print("Development discrepancies", len(report["development_errors"]))
