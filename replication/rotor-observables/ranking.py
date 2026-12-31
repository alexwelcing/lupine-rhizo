"""A posteriori integer proof of the order of minimum gaps in a fixed window."""

import json
from concurrent.futures import ProcessPoolExecutor
from math import floor

import numpy as np
from avoid import inertia, rounded
from pencil import ROOT, require, save
from reduction import placements
from scipy.linalg import eigvalsh

# Fixed rational t grid for partition endpoints and witnesses.
DEN = 100 * 2**17
LO, HI = 8 * (DEN // 100), 30 * (DEN // 100)
TASKS = [(name, site) for name in ("primary", "gfn1_a") for site in range(6)]


def inputs(name, site):
    k = rounded(name)
    a, b = placements("paired")
    for m in [a, b]:
        m[3 * site : 3 * site + 3] = 13003355

    def masses(t):
        return a * DEN + (b - a) * t

    return k, masses


def propose(task):
    name, site = task
    k, masses = inputs(name, site)
    data = json.loads((ROOT / "challenge.json").read_text())[name]["refs"]
    ref = data[site]
    target = ref["gap"]
    closest = min(abs(target - row["gap"]) for i, row in enumerate(data) if i != site)
    low = floor(1000 * (target - min(0.045, closest * 0.55)))

    def pair(m):
        return np.sqrt(eigvalsh(k * 0.5, np.diag(m / DEN), subset_by_index=[28, 29])) * 1000

    def cover(i, j):
        a, b = masses(i), masses(j)
        below = floor(pair(np.minimum(a, b))[0]) + 1
        above = floor(pair(np.maximum(a, b))[1])
        if above - below >= low:
            return [[i, j, below]]
        require(j - i > 1, "insufficient resolution")
        mid = (i + j) // 2
        return cover(i, mid) + cover(mid, j)

    wt = round(ref["t"] * DEN)
    left, right = pair(masses(wt))
    return {
        "name": name,
        "site": site,
        "lower": low,
        "cover": cover(LO, HI),
        "witness": [wt, floor(left) - 1, floor(right) + 2],
    }


def verify_one(record):
    name, site = record["name"], record["site"]
    k, masses = inputs(name, site)
    low = record["lower"]
    require(type(low) is int and low > 0, "nonpositive bound")
    last = LO
    for i, j, w in record["cover"]:
        require(
            all(type(x) is int for x in [i, j, w]) and last == i < j <= HI and w > 0,
            "invalid cover",
        )
        a, b = masses(i), masses(j)
        require(inertia(k, np.minimum(a, b), DEN, w) == 29, "29th too high")
        require(inertia(k, np.maximum(a, b), DEN, w + low) == 29, "30th too low")
        last = j
    require(last == HI, "missing interval")
    t, left, right = record["witness"]
    require(
        all(type(x) is int for x in [t, left, right]) and LO <= t <= HI and 0 < left < right,
        "witness",
    )
    require(
        inertia(k, masses(t), DEN, left) == 28 and inertia(k, masses(t), DEN, right) == 30,
        "witness gap",
    )
    return (low, right - left, site)


def verify(records, workers=3):
    require([(r["name"], r["site"]) for r in records] == TASKS, "missing carbon")
    with ProcessPoolExecutor(max_workers=workers) as pool:
        bounds = list(pool.map(verify_one, records))
    results = {}
    for name, group in [("primary", bounds[:6]), ("gfn1_a", bounds[6:])]:
        order = sorted(group)
        require(
            all(a[0] < a[1] < b[0] < b[1] for a, b in zip(order[:-1], order[1:], strict=True)),
            "overlap",
        )
        prediction = json.loads((ROOT / "response.json").read_text())[name]["sites"]
        sites = [x[2] for x in order]
        require(
            sites == sorted(range(6), key=lambda i: prediction[i]["six"]["gap"]), "rank mismatch"
        )
        results[name] = {"sites_ascending": sites, "milli_cm_bounds": group}
    return results


if __name__ == "__main__":
    records = [propose(task) for task in TASKS]
    print([len(r["cover"]) for r in records], flush=True)
    save(ROOT / "ranking.json", records)
    print(verify(records))
