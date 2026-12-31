"""Score the archived CHOLMOD ablation offline, including every timed answer."""

import argparse
from collections import Counter
import gzip
import hashlib
import json
from pathlib import Path

from measure import HERE, METHODS, SEED, SIZES, orders
from analyze import timing
from challenge import HERE as GAN
from compare import errors
from geometry import check


def verify(folder):
    for root, name, lock in (
        (HERE, "PLAN.md", "PLAN.sha256"),
        (folder, "trials.json.gz", "trials.sha256"),
    ):
        check(
            (root / lock).read_text().strip().split()
            == [hashlib.sha256((root / name).read_bytes()).hexdigest(), name],
            "Changed record " + name,
        )
    data = json.loads(gzip.decompress((folder / "trials.json.gz").read_bytes()))
    json.dumps(data, allow_nan=False)
    check(
        data["cvxopt"] == "1.3.2" and data["seed"] == SEED, "Unexpected version or seed"
    )
    ref = json.loads((GAN / "data/reference.json").read_text())
    arrangement = orders()
    out = {}
    check(list(data["records"]) == list(arrangement), "Missing box")
    total, failures = 0, 0
    for key, streams in arrangement.items():
        check(list(data["records"][key]) == list(streams), "Missing stream")
        out[key] = {}
        for w, order in streams.items():
            targets = list(ref[key]["frames"].values())[: SIZES[w]]
            trials = data["records"][key][w]
            check(len(targets) == SIZES[w] and len(trials) == 5, "Missing cases")
            for pair, expected in zip(trials, order, strict=True):
                check([r["method"] for r in pair] == expected, "Changed timing order")
            counts = {}
            for method in METHODS:
                scored = []
                routes = []
                for pair in trials:
                    record = next(row for row in pair if row["method"] == method)
                    answers = record["answers"]
                    routes.append(dict(Counter(a["route"] for a in answers)))
                    for ans, truth in zip(answers, targets, strict=True):
                        scored.append(errors(ans, truth))
                check(
                    all(x == routes[0] for x in routes),
                    "Inconsistent routes across rounds",
                )
                failed = sum(not x["ok"] for x in scored)
                failures += failed
                total += len(scored)
                counts[method] = dict(
                    failed=failed,
                    n=len(scored),
                    routes_per_round=routes[0],
                    worst_log=max(x["log"] or 0 for x in scored),
                    worst_compliance=max(x["compliance"] or 0 for x in scored),
                )
            # Existing timing helper labels its numerator/denominator by name.
            series = [
                [
                    dict(
                        row,
                        method="adaptive"
                        if row["method"] == "mirror"
                        else row["method"],
                    )
                    for row in pair
                ]
                for pair in trials
            ]
            normalized = [
                ["adaptive" if m == "mirror" else m for m in pair] for pair in order
            ]
            summary = {}
            for clock in ("wall", "cpu"):
                value = timing(series, normalized, clock)
                med = value["median_s"]
                summary[clock] = dict(
                    unprojected_s=med["unprojected"],
                    mirror_s=med["adaptive"],
                    **value["unprojected"],
                )
            out[key][w] = dict(scores=counts, **summary)
    success = {}
    for w in SIZES:
        scores = [out[key][w]["wall"] for key in arrangement]
        success[w] = failures == 0 and all(
            r["ratio"] >= 1.2 and r["wins"] >= 4 for r in scores
        )
    return dict(
        passed=True,
        n=total,
        failed=failures,
        mirror_speed_met=success,
        measurements=out,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", nargs="?", type=Path, default=HERE / "data")
    print(json.dumps(verify(parser.parse_args().folder), indent=2, allow_nan=False))
