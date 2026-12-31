"""Exhaustive endpoint test for exactly equal binary circular autocorrelations."""

from collections import defaultdict
from itertools import combinations

import numpy as np
from lattice import canonical, mask, masses, matrices, pairs, perm, require, save, split


def population():
    classes = defaultdict(list)
    tally = 0
    mirror = perm(4)
    for code in range(1 << 16):
        if code.bit_count() != 8:
            continue
        b = mask(code)
        if np.array_equal(b, b[mirror]):
            tally += 1
            c = pairs(code)
            if c.count(8) == 1:
                classes[c].append(code)
    return tally, classes


def select(model="tersoff"):
    k, meta = matrices(model)
    grid = np.arange(25, 1651)
    total, classes = population()
    candidates = {}
    groups = set()
    for group in classes.values():
        for code in group:
            v = split(k, masses(code))
            x = canonical(code)
            groups.add(x)
            distance = abs(v.ravel()[:, None] - grid).min(0)
            counts = np.array([np.searchsorted(w, grid) for w in v])
            candidates[code] = x, canonical(65535 - code), distance, counts
    results = {}
    for complemented in [False, True]:
        best = None
        hits = 0
        combinations_tested = 0
        transitions = 0
        for group in classes.values():
            for a, b in combinations(group, 2):
                u, op, ra, ca = candidates[a]
                v, _, rb, cb = candidates[b]
                if u == v or (op == v) != complemented:
                    continue
                combinations_tested += 1
                diff = cb - ca
                margin = np.minimum(ra, rb)
                ids = np.flatnonzero((diff.sum(0) == 0) & (diff[0] != 0) & (margin > 1e-7))
                if len(ids) == 0:
                    continue
                hits += 1
                transitions += len(ids)
                j = int(ids[np.argmax(margin[ids])])
                key = (-round(float(margin[j]), 8), a, b, int(grid[j]))
                if best is None or best[0] > key:
                    best = (
                        key,
                        {
                            "codes": [a, b],
                            "threshold": int(grid[j]),
                            "counts": [ca[:, j].tolist(), cb[:, j].tolist()],
                            "clearance": float(margin[j]),
                            "autocorrelation": list(pairs(a)),
                        },
                    )
        results["complements" if complemented else "distinct"] = {
            "comparisons": combinations_tested,
            "with_hit": hits,
            "pair_threshold_hits": transitions,
            "choice": None if best is None else best[1],
        }
    require(total > 0, "empty")
    return {
        "model": model,
        "meta": meta,
        "symmetric": total,
        "primitive": len(candidates),
        "space_orbits_represented": len(groups),
        "pair_classes": len(classes),
        "search": results,
    }


if __name__ == "__main__":
    result = select()
    save("selection.json", result)
    print(result)
