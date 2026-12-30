"""Replay the published counts independently. Never regenerate expected values in place."""

import argparse
import csv
import json
from collections import Counter
from hashlib import sha256
from itertools import product
from pathlib import Path

import numpy as np

HERE = Path(__file__).resolve().parent
SOURCES = "8a3bbeb54d0d2410fa866a17cd88d684f8ca8d347659d751e6654846ae343487"
TABLES = "a4f9f2c11b204e3fd97cdf01b22d549c1bf8ca7c4fd258abfca650ce90445c46"
COUNTS = "7142f05bdac59710338deba7e9699dcc94e21766e9a3a8dd087fe401e86d7b10"
DESKTOP = "1630077e22a783df737275deca3c885991b9e78c05da6022c75765795d1cc158"
GAMMA = (0, 0, 0)


def require(condition, message):
    if not condition:
        raise ValueError(message)


def checked_text(path, expected):
    text = path.read_text(encoding="utf-8")
    require(sha256(text.encode()).hexdigest() == expected, f"Digest mismatch for {path.name}")
    return text


def count(grid):
    """Both steps must agree in multiplicity. Return one count per wavevector."""
    m = grid.shape[1]
    require(np.isfinite(grid).all(), "Nonfinite frequency")
    require(not grid[:, 0, 0, 0, :3].any(), "Changed translation placeholders")
    reverse = (-np.arange(m)) % m
    reflected = grid[:, reverse][:, :, reverse][:, :, :, reverse]
    require(np.array_equal(grid, reflected), "Broken q and -q spectrum symmetry")
    # The original report used f * |f| < -0.0025. Check an independent form.
    require(np.min(abs(grid + 0.05)) > 1e-12, "Threshold contact requires review")
    weak = grid < -0.05
    require(np.array_equal(weak, grid * abs(grid) < -0.0025), "Threshold conversion error")
    coarse, fine = weak.sum(axis=-1)
    require(np.array_equal(coarse, fine), "Force steps disagree")
    return fine


def edges(m):
    """Positive axial steps visit every unordered torus edge once, including wraparound."""
    seen = set()
    for q in product(range(m), repeat=3):
        for axis in range(3):
            r = list(q)
            r[axis] = (r[axis] + 1) % m
            r = tuple(r)
            if GAMMA in (q, r):
                continue
            pair = tuple(sorted((q, r)))
            require(pair not in seen, "Repeated periodic edge")
            seen.add(pair)
            # In doubled coordinates the last coarse edge ends at zero.
            mid = [2 * i for i in q]
            mid[axis] += 1
            yield q, r, tuple(mid)
    require(len(seen) == 3 * m**3 - 6, "Missing periodic edge")


def totals(hi):
    """Recount using one representative per inversion orbit."""
    m = len(hi)
    histogram = Counter()
    for q in product(range(m), repeat=3):
        inv = tuple(-i % m for i in q)
        if q <= inv:
            histogram[int(hi[q])] += 1 if q == inv else 2
    require(sum(histogram.values()) == m**3, "Inversion weights lost points")
    stats = {
        "negative": m**3 - histogram[0],
        "multimode": m**3 - histogram[0] - histogram[1],
        "modes": sum(k * v for k, v in histogram.items()),
        "max_count": max(histogram),
    }
    require(
        list(stats.values()) == [np.sum(hi > 0), np.sum(hi > 1), hi.sum(), hi.max()],
        "Inversion-weighted multiplicities disagree",
    )
    return stats


def describe(lo, hi, mesh):
    require(np.array_equal(lo, hi[::2, ::2, ::2]), "Nesting mismatch")
    stats = Counter(disagree=0, invalid=0, bad_hi=0, **totals(hi))
    hidden = []
    for p, q, mid in mesh[4]:
        a, b, c = int(lo[p]), int(hi[mid]), int(lo[q])
        stats["edges"] += 1
        stats["different"] += a != c
        stats["extra"] += a != c and min(a, c) > 0
        stats["mid_outside_envelope"] += b < min(a, c) or b > max(a, c)
        if a == c and a != b:
            stats["hidden_mid"] += 1
            stats["hidden_from_zero" if a == 0 else "hidden_from_nonzero"] += 1
            hidden.append((p, mid, q, (a, b, c)))
    for p, q, _ in mesh[8]:
        a, b = int(hi[p]), int(hi[q])
        stats["fine_edges"] += 1
        stats["fine_different"] += a != b
        stats["fine_extra"] += a != b and min(a, b) > 0
    return stats, hidden


def controls(mesh):
    """Synthetic checks for disappearing pairs, wraparound and ambiguous observations."""
    hi = np.zeros((8, 8, 8), dtype=int)
    hi[7, 2, 2] = hi[1, 6, 6] = 2
    stats, paths = describe(hi[::2, ::2, ::2], hi, mesh)
    require(stats["multimode"] == 2 and stats["modes"] == 4, "Degenerate pair lost")
    require(len(paths) == 2 and stats["fine_different"] == 12, "Paired crossing lost")
    require(((3, 1, 1), (7, 2, 2), (0, 1, 1), (0, 2, 0)) in paths, "Wraparound lost")
    grid = np.ones((2, 4, 4, 4, 6))
    grid[:, 0, 0, 0, :3] = 0
    require(not count(grid).any(), "False positive")
    for indices, value, reason in [
        ((0, 1, 1, 1, 0), -1, "Broken q"),
        ((1, 2, 2, 2, 0), -1, "Force steps"),
        ((0, 2, 2, 2, 0), -0.05, "Threshold"),
        ((0, 0, 0, 0, 0), 1, "Changed translation"),
        ((1, 1, 1, 1, 1), np.nan, "Nonfinite"),
    ]:
        altered = grid.copy()
        altered[indices] = value
        try:
            count(altered)
        except ValueError as exc:
            require(str(exc).startswith(reason), f"Unexpected rejection for {reason}")
        else:
            raise ValueError(f"Failed control for {reason}")


def verify(root):
    mesh = {m: list(edges(m)) for m in (4, 8)}
    controls(mesh)
    checked_text(root / "tables.json", TABLES)
    sources = list(csv.DictReader(checked_text(root / "sources.csv", SOURCES).splitlines()))
    saved = list(csv.DictReader(checked_text(HERE / "counts.csv", COUNTS).splitlines()))
    require(len(sources) == len(saved) == 102, "Missing case")
    names = {f"{r['case']}_{m}" for r in sources for m in mesh}
    summary = Counter()
    demos = {}
    minima = sha256()
    largest_gap = 0.0
    with np.load(root / "spectra.npz", allow_pickle=False) as arrays:
        require(sorted(arrays.files) == sorted(names) and len(names) == 204, "Wrong grid keys")
        for src, expected in zip(sources, saved, strict=True):
            case = src["case"]
            require(expected["case"] == case, "Case order changed")
            grids = {}
            for m in mesh:
                key = f"{case}_{m}"
                grid = arrays[key]
                require(grid.shape == (2, m, m, m, 3 * int(src["atoms"])), f"Bad shape for {key}")
                require(grid.dtype == "<f8", f"Bad dtype for {key}")
                require(
                    sha256(grid.tobytes()).hexdigest() == src[f"grid{m}_sha256"], f"Changed {key}"
                )
                grids[m] = grid
            gap = abs(grids[4] - grids[8][:, ::2, ::2, ::2]).max()
            require(gap < 2.20e-10, f"Shared frequencies disagree for {case}")
            largest_gap = max(largest_gap, float(gap))
            stats, paths = describe(count(grids[4]), count(grids[8]), mesh)
            reference = {k: int(v) for k, v in expected.items() if k != "case"}
            require(stats == Counter(reference), f"Count mismatch for {case}")
            if paths:
                demos[case] = paths
            summary.update(stats)
            summary["cases_flagged"] += stats["negative"] > 0
            summary["cases_multiple"] += stats["multimode"] > 0
            summary["cases_fine_extra"] += stats["fine_extra"] > 0
            # Exactly reconstruct the separate 1.2.0 fixture from these signed branches.
            field = grids[8].min(axis=-1)
            field[:, 0, 0, 0] = grids[8][:, 0, 0, 0, 3:].min(axis=-1)
            minima.update(field.astype("<f4").tobytes())
    require(minima.hexdigest() == DESKTOP, "Rhizo desktop v1.2.0 minima mismatch")
    expected_totals = {
        "cases_flagged": 30,
        "cases_multiple": 27,
        "negative": 5765,
        "multimode": 2433,
        "modes": 8693,
        "fine_edges": 156060,
        "fine_different": 14606,
        "fine_extra": 5232,
        "cases_fine_extra": 19,
        "edges": 18972,
        "hidden_mid": 4,
    }
    total = {key: summary[key] for key in expected_totals}
    require(total == expected_totals, "Aggregate changes require review")
    require(list(demos) == ["first-B1-AgNi-random"], "Unexpected hidden midpoint case")
    return dict(cases=len(sources), **total, shared_gap_THz=largest_gap, hidden_paths=demos)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--inputs", type=Path, default=HERE)
    print(json.dumps(verify(parser.parse_args().inputs)))
