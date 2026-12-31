"""Check the schedule search, residuals and independently decoded force witnesses."""

import argparse
import hashlib
import json
from pathlib import Path

import numpy as np
from scipy.sparse import csr_matrix

from challenge import (
    BASE,
    CASES,
    HERE,
    STEP,
    candidates,
    cost,
    digest,
    flip_cost,
    frame,
    need,
    orders,
    validate,
)

LIMIT = 1.0e-7


def file_hash(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def integrity(root, name):
    checksum, expected = (root / f"{name}.sha256").read_text().strip().split()
    need(
        expected == ("PROTOCOL.md" if name == "PROTOCOL" else "results.json")
        and file_hash(root / expected) == checksum,
        "Digest mismatch",
    )


def rebuild(x, side, rc):
    d = x[:, None] - x[None, :]
    d -= side * np.rint(d / side)
    one = (d * d).sum(2) <= (rc + 2 * STEP + 1.0e-8) ** 2

    def squared(a):
        b = csr_matrix(a, dtype=np.int32)
        return (b @ b).toarray() > 0

    two = squared(one)
    four = squared(two)
    return one, two, four


def maximum(a):
    need(np.isfinite(a).all(), "Nonfinite values")
    return float(np.max(abs(a)))


def witness(z, route, two):
    n = len(two)
    key = int(z["index"])
    need(key == max(range(len(route)), key=lambda k: len(route[k][1])), "Wrong witness")
    sites, colors = np.asarray(route[key][1]).T
    unique = np.unique(colors)
    signs = z["signs"]
    groups = np.array([np.where(colors == c, -1, 1) for c in unique])
    need(np.array_equal(signs, np.vstack([np.ones(len(sites)), groups])), "Probe signs")
    f = z["combined"]
    ref = z["single"]
    need(f.shape == (1 + len(unique), n, 3) and ref.shape == (len(sites), 2, n, 3), "Witness shape")
    # Fit an independent constant and one signed coefficient per distinct color.
    representatives = [int(np.flatnonzero(colors == c)[0]) for c in unique]
    matrix = np.column_stack([np.ones(len(signs)), signs[:, representatives]])
    coefficients = np.linalg.solve(matrix, f.reshape(len(signs), -1)).reshape(-1, n, 3)
    expected = (ref[:, 1] - ref[:, 0]) / (2 * STEP)
    inferred = np.zeros_like(expected)
    for k, (site, color) in enumerate(zip(sites, colors, strict=True)):
        column = 1 + int(np.flatnonzero(unique == color)[0])
        mask = two[site]
        inferred[k, mask] = -coefficients[column, mask] / STEP
    err = maximum(expected - inferred)
    need(err <= LIMIT, "Witness error")
    return err


def audit(root):
    integrity(HERE, "PROTOCOL")
    integrity(root, "results")
    results = json.loads((root / "results.json").read_text())
    baseline = json.loads((BASE / "data/observations.json").read_text())["cases"]
    need(set(results) == set(CASES), "Coverage")
    report = {}
    for case, order in orders().items():
        item = results[case]
        rows = item["records"]
        need(item["order"] == order and [r["method"] for r in rows] == order, "Trial order")
        rec = {r["method"]: r for r in rows}
        x, side, rc = frame(case)
        need(item["frame"] == digest(x) == baseline[case]["frame"], "Frames differ")
        one, two, four = rebuild(x, side, rc)
        options = candidates(two, four)
        budgets = [
            3 * sum(1 + np.unique(np.asarray(batch)[:, 1]).size for _, batch in route)
            for route in options
        ]
        best = int(np.argmin(budgets))
        flip = rec["flip"]
        route = flip["route"]
        validate(route, one, two)
        need(
            flip["budgets"] == budgets
            and flip["winner"] == best
            and route == json.loads(json.dumps(options[best])),
            "Flip selection",
        )
        original = min(options, key=cost)
        need(baseline[case]["routes"]["coded"] == json.loads(json.dumps(original)), "Walsh route")
        need(
            item["walsh_on_flip"] == cost(route) and item["flip_on_walsh"] == flip_cost(original),
            "Alternate costs",
        )
        need(
            rec["coded"]["calls"] == cost(original)
            and rec["direct"]["calls"] == 2 * x.size
            and flip["calls"] == min(budgets),
            "Cost",
        )
        for row in rows:
            need(0 < row["wall"] < np.inf and 0 < row["cpu"] < np.inf, "Timings")
            need(0 <= row["rms"] <= row["max_abs"] <= LIMIT, "Accuracy")
        need(rec["direct"]["max_abs"] == 0, "Direct baseline")
        same_bytes = all(
            row["sha256"] == rec[row["method"]]["sha256"]
            for trial in baseline[case]["trials"]
            for row in trial
            if row["method"] in ("direct", "coded")
        )
        if root.resolve() == (HERE / "data").resolve():
            need(same_bytes, "Current and earlier direct or coded bytes differ")
        if same_bytes:
            for row in baseline[case]["trials"][0]:
                if row["method"] == "coded":
                    for field in ("max_abs", "rms"):
                        np.testing.assert_allclose(
                            row[field], rec["coded"][field], rtol=1.0e-10, atol=1.0e-19
                        )
        archive = root / f"{case}.npz"
        need(file_hash(archive) == item["archive_sha256"], "Archive digest")
        with np.load(archive, allow_pickle=False) as z:
            delta = z["residual"]
            need(
                delta.shape == (x.size, x.size) and maximum(delta) == flip["max_abs"],
                "Signed residual",
            )
            np.testing.assert_allclose(
                np.sqrt(np.mean(delta**2)), flip["rms"], rtol=1.0e-10, atol=1.0e-19
            )
            err = witness(z, route, two)
        report[case] = {
            "direct": rec["direct"]["calls"],
            "walsh": rec["coded"]["calls"],
            "flip": flip["calls"],
            "flip_max_abs": flip["max_abs"],
            "entries": int(delta.size),
            "witness_max_abs": err,
            "matched_earlier_bytes": same_bytes,
        }
    return {"passed": True, "cases": report}


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", nargs="?", type=Path, default=HERE / "data")
    try:
        result = audit(p.parse_args().root)
    except (
        ArithmeticError,
        AssertionError,
        OSError,
        ValueError,
        IndexError,
        KeyError,
        TypeError,
        np.linalg.LinAlgError,
    ) as e:
        print(json.dumps({"passed": False, "error": str(e)}))
        raise SystemExit(1)
    print(json.dumps(result, indent=2, allow_nan=False))
