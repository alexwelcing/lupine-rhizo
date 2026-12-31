"""Endpoint selection only. No interior mass or second conformer enters this program."""

from itertools import combinations

import numpy as np
from pencil import HYDROGEN, ROOT, endpoint, mass, save, sectors, split


def select():
    blocks, _, info = split("primary")
    grid = np.arange(25, 4001)
    values = {k: sectors(blocks, mass([k])) for k in HYDROGEN}
    counts = {k: (w[:, :, None] < grid).sum(1) for k, w in values.items()}
    margins = {k: abs(w[:, :, None] - grid).min(axis=(0, 1)) for k, w in values.items()}
    cases = []
    best = None
    for a, b in combinations(HYDROGEN, 2):
        delta = counts[b] - counts[a]
        margin = np.minimum(margins[a], margins[b])
        ids = np.flatnonzero((delta[0] != 0) & (delta.sum(0) == 0) & (margin > 1e-8))
        spans = (
            []
            if not len(ids)
            else [
                [int(grid[z[0]]), int(grid[z[-1]])]
                for z in np.split(ids, np.flatnonzero(np.diff(ids) > 1) + 1)
            ]
        )
        cases.append({"pair": [a, b], "intervals_cm": spans, "points": len(ids)})
        if not len(ids):
            continue
        idx = ids[np.argmax(margin[ids])]
        if best is None or margin[idx] > best["margin"]:
            i, j = (a, b) if delta[0, idx] > 0 else (b, a)
            q = int(grid[idx])
            best = {
                "q_cm": q,
                "margin": float(margin[idx]),
                "start": endpoint(blocks, i, q),
                "end": endpoint(blocks, j, q),
            }
    return {"primary_preprocessing": info, "candidates": cases, "choice": best}


if __name__ == "__main__":
    result = select()
    save(ROOT / "decision.json", result)
    print(result["choice"], sum(z["points"] for z in result["candidates"]))
