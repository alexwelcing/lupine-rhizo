"""Membership of the k lowest ranges under a supplied envelope of target errors."""

import math


def range_interval(images):
    """Conservative range bounds. An unobserved image may have any energy."""
    known = [pair for pair in images if pair is not None]
    if not images or any(not (math.isfinite(a) and math.isfinite(b) and a <= b) for a, b in known):
        raise ValueError("Provide at least one image and ordered finite observations")
    if not known:
        return (0.0, math.inf)
    low, high = zip(*known)
    minimum = max(0.0, max(low) - min(high))
    maximum = max(high) - min(low) if len(known) == len(images) else math.inf
    return minimum, maximum


def classify(intervals, k):
    """Ties can break either way. Missing evidence means [0, infinity] for a range."""
    if not 0 < k < len(intervals):
        raise ValueError("Invalid budget")
    bounds = {}
    for key, limits in intervals.items():
        low, high = limits if limits is not None else (0.0, math.inf)
        if not (0 <= low <= high and math.isfinite(low)):
            raise ValueError("Expected ordered, nonnegative range bounds")
        bounds[key] = (low, high)
    output = {}
    for key, (low, high) in bounds.items():
        best = 1 + sum(b < low for other, (a, b) in bounds.items() if key != other)
        worst = 1 + sum(a <= high for other, (a, b) in bounds.items() if key != other)
        state = "in" if worst <= k else "out" if best > k else "unresolved"
        output[key] = dict(best=best, worst=worst, state=state)
    return output


def contrast(rows, k=5):
    ids = [r["path"] for r in rows]
    gpaw = {r["path"]: r["gpaw_ev"] for r in rows}
    vasp = {r["path"]: r["vasp_ev"] for r in rows}
    g = sorted(ids, key=gpaw.get)
    v = sorted(ids, key=vasp.get)
    # This uniform transfer assumption is explicitly falsified on these data.
    hypothetical = classify({i: (max(0.0, x - 0.040), x + 0.040) for i, x in gpaw.items()}, k)
    actual = classify({i: (x, x) for i, x in vasp.items()}, k)
    unknown = classify(dict.fromkeys(ids), k)
    return dict(
        gpaw=g[:k],
        vasp=v[:k],
        gpaw_margin_ev=gpaw[g[k]] - gpaw[g[k - 1]],
        vasp_margin_ev=vasp[v[k]] - vasp[v[k - 1]],
        exchanged={i: [g.index(i) + 1, v.index(i) + 1] for i in sorted(set(g[:k]) ^ set(v[:k]))},
        wrong_if_40_mev_assumed=[
            i
            for i in ids
            if hypothetical[i]["state"] != "unresolved"
            and hypothetical[i]["state"] != actual[i]["state"]
        ],
        unresolved_without_bounds=sum(r["state"] == "unresolved" for r in unknown.values()),
    )


def observables(energies):
    peak, minimum = max(energies), min(energies)
    floor = min(energies[0], energies[-1])
    return dict(
        span=peak - minimum,
        lower_endpoint=peak - floor,
        forward=peak - energies[0],
        reverse=peak - energies[-1],
        interior_depth=floor - minimum,
        endpoint_peak=peak in (energies[0], energies[-1]),
    )


def definitions(dataset):
    data = {x["index"]: observables(x["reference_profile"]) for x in dataset["rows"]}
    return dict(
        first_five={
            k: sorted(data, key=lambda i: data[i][k])[:5]
            for k in ("span", "lower_endpoint", "forward", "reverse")
        },
        interior_mev={
            i: 1000 * r["interior_depth"] for i, r in data.items() if r["interior_depth"] > 0
        },
        endpoint_peaks=[i for i, r in data.items() if r["endpoint_peak"]],
    )
