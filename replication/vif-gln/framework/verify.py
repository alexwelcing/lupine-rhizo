"""Replay the framework count test offline. Use --record for the full receipt."""

import argparse
import json
from collections import Counter
from itertools import product
from pathlib import Path
from statistics import median
from time import perf_counter

import numpy as np
from model import doubled_cell, full_matrix, irmof
from reuse import GUARD, InteriorCounter, WindingError, check_hermitian, image_gauge
from stress import stress

HERE = Path(__file__).resolve().parent
THRESHOLDS = (0.005, 0.02, 0.1, 0.5)
GRID = np.array(list(product(np.arange(4) / 4, repeat=3)))


def check(truth, message):
    if not truth:
        raise ValueError(message)


def rejected(fn, error, message):
    try:
        fn()
    except error:
        return
    raise ValueError(message)


def tests(m, mask, family):
    """Small independent checks, including deliberate violations of assumptions."""
    g = np.zeros(3)
    d0 = full_matrix(m, g)
    gamma = np.linalg.eigvalsh(d0)
    check(
        np.sum(np.abs(gamma) < GUARD) == 3 and gamma.min() > -GUARD,
        "acoustic null space",
    )
    translations = np.tile(np.eye(3), (len(mask), 1)) * np.repeat(np.sqrt(m.masses), 3)[:, None]
    check(np.max(abs(d0 @ translations)) < 1e-12, "translation residual")
    x = np.linalg.eigvalsh(full_matrix(m, (0.5, 0, 0)))
    folded = np.sort(np.r_[gamma, x])
    check(
        np.max(abs(folded - np.linalg.eigvalsh(doubled_cell(m)))) < 1e-10,
        "cell folding",
    )

    # For this q, freezing a nontrivial interior without first fixing the
    # image gauge gives an incorrect count even though the matrix is Hermitian.
    q = np.full(3, 0.25)
    d = full_matrix(m, q)
    ix = np.repeat(~mask, 3)
    wrong = d.copy()
    wrong[np.ix_(ix, ix)] = family.central
    true = int(np.sum(np.linalg.eigvalsh(d) < 0.005))
    naive = int(np.sum(np.linalg.eigvalsh(wrong) < 0.005))
    check(true != naive, "naive control did not expose the missing phases")
    # Compare the gauged interior to Gamma at a nonspecial wavevector,
    # then relabel *all* sites, leaving the geometry and stiffness fixed.
    q = np.array([0.125, 0.25, 0.375])
    d = full_matrix(m, q)
    check(np.max(abs(d.conj() - full_matrix(m, -q))) < 1e-12, "reciprocity")
    check(np.max(abs(d - full_matrix(m, q + [1, -2, 3]))) < 1e-12, "periodicity")
    u = np.repeat(np.exp(2j * np.pi * (family.gauge @ q)), 3)
    gauged = (u[:, None] * d * u.conj()[None, :])[np.ix_(ix, ix)]
    check(np.max(abs(gauged - family.central)) < 1e-12, "gauge residual")
    shift = np.arange(len(mask) * 3).reshape(-1, 3) % 5 - 2
    shifted = m._replace(image=m.image + shift[m.i] - shift[m.j])
    other = InteriorCounter(shifted, mask)
    expected = np.linalg.eigvalsh(d)
    for result, t in zip(other.evaluate(q, THRESHOLDS), THRESHOLDS, strict=True):
        check(
            result.method == "schur" and result.below == np.sum(expected < t),
            "image relabeling",
        )

    # The Zn-only interface has no internal contacts. A carbon boundary
    # also exercises the q-dependent off-diagonals in A.
    carbon = np.array(m.symbols) == "C"
    alternative = InteriorCounter(m, carbon)
    check(
        np.any(carbon[m.i] & carbon[m.j] & np.any(m.image != 0, axis=1)),
        "missing interface image",
    )
    for result, t in zip(alternative.evaluate(q, THRESHOLDS), THRESHOLDS, strict=True):
        check(
            result.method == "schur" and result.below == np.sum(expected < t),
            "carbon partition",
        )

    # Force invalid winding both with actual edges and with parallel images.
    h = np.array(m.symbols) == "H"
    refused = InteriorCounter(m, h)
    bad = refused.evaluate(q, [0.005])[0]
    check(
        bad.method == "full-winding" and bad.below == np.sum(expected < 0.005),
        "winding fallback",
    )
    parallel = [(0, 1, np.array(r)) for r in ((0, 0, 0), (1, 0, 0))]
    rejected(
        lambda: image_gauge(2, parallel, np.ones(2, dtype=bool)),
        WindingError,
        "parallel winding missed",
    )

    pole = family.levels[0]
    fallback = family.evaluate(q, [pole])[0]
    check(
        fallback.method == "full-interior-pole" and fallback.below == np.sum(expected < pole),
        "interior pole did not trigger a correct full solve",
    )
    for t in (0.0, GUARD / 4):
        acoustic = family.evaluate(g, [t])[0]
        check(
            acoustic.method == "unresolved" and acoustic.below is None,
            "unresolved acoustic boundary counted",
        )
    rejected(lambda: family.evaluate(q, [float("nan")]), ValueError, "nonfinite threshold")
    rejected(lambda: family.evaluate([0, np.inf, 0], [0]), ValueError, "nonfinite wavevector")
    rejected(
        lambda: InteriorCounter(m._replace(masses=m.masses * 0), mask),
        ValueError,
        "zero mass",
    )
    rejected(
        lambda: InteriorCounter(m._replace(image=m.image + 0.5), mask),
        ValueError,
        "nonintegral shift",
    )
    tampered = d.copy()
    tampered[0, 1] += 1j
    rejected(lambda: check_hermitian(tampered), ValueError, "non-Hermitian input")
    return {
        "acoustic_nullity": 3,
        "folded_dofs": int(len(folded)),
        "quarter_vector_count": true,
        "naive_frozen_interior_count": naive,
        "pole": fallback.method,
        "hydrogen_interface": bad.method,
        "at_acoustic_threshold": acoustic.method,
    }


def verify(model, mask):
    solver = InteriorCounter(model, mask)
    check(not solver.fallback, "expected an admissible interior")
    counts = []
    diagnostics = []
    for q in GRID:
        full = full_matrix(model, q)
        check_hermitian(full)
        reference = np.linalg.eigvalsh(full)
        check(reference.min() > -GUARD, "negative eigenvalue in positive spring model")
        row = solver.evaluate(q, THRESHOLDS)
        for t, r in zip(THRESHOLDS, row, strict=True):
            gap = float(np.min(abs(reference - t)))
            check(gap > GUARD, "full reference too close to threshold")
            check(r.below == np.sum(reference < t), f"mismatch at {q} and {t}")
            check(r.method == "schur", "unexpected fallback on the selected grid")
            check(GUARD < r.margin <= gap + 1e-11, "unexpected margin estimate")
            diagnostics.append([gap, r.margin])
        counts.append([r.below for r in row])

    # q and -q have identical counts. Keep both in the record.
    matrix = np.array(counts).reshape(4, 4, 4, len(THRESHOLDS))
    for idx in product(range(4), repeat=3):
        check(
            np.array_equal(matrix[idx], matrix[tuple(-x for x in idx)]),
            "inversion error",
        )
    z = model.symbols
    contacts = Counter(f"{z[i]}-{z[j]}" for i, j in zip(model.i, model.j, strict=True))
    interior_edges = (~mask[model.i]) & (~mask[model.j])
    nonlocal_edges = interior_edges & np.any(model.image != 0, axis=1)
    histograms = []
    for t, row in zip(THRESHOLDS, np.array(counts).T, strict=True):
        histograms.append(
            {
                "threshold": t,
                "interior_below": int(np.sum(solver.levels < t)),
                "total_count_histogram": {str(k): v for k, v in sorted(Counter(row).items())},
            }
        )
    report = {
        "model": "IRMOF-1 contact springs, dimensionless",
        "elements": dict(Counter(z)),
        "contacts": dict(contacts),
        "sites": len(mask),
        "active_sites_reimaged": int(np.any(solver.gauge != 0, axis=1).sum()),
        "interior_edges_crossing_cell": int(nonlocal_edges.sum()),
        "degrees": {
            "full": len(mask) * 3,
            "interior": int((~mask).sum() * 3),
            "interface": int(mask.sum() * 3),
        },
        "thresholds": list(THRESHOLDS),
        "guard": GUARD,
        "grid": "4 x 4 x 4, fractional (i,j,k)/4, k fastest",
        "summary": histograms,
        "count_rows": counts,
        "comparisons": len(diagnostics),
        "controls": tests(model, mask, solver),
    }
    return report, np.min(diagnostics, axis=0)


def benchmark(m, mask, runs):
    """One full eigensolve per q answers every shift. Include Schur preparation."""

    def full():
        counts = []
        for q in GRID:
            ev = np.linalg.eigvalsh(full_matrix(m, q))
            counts.append([int(np.sum(ev < t)) for t in THRESHOLDS])
        return counts

    def reuse():
        solver = InteriorCounter(m, mask)
        return [[ans.below for ans in solver.evaluate(q, THRESHOLDS)] for q in GRID]

    reference = full()
    check(reuse() == reference, "warmup mismatch")
    times = {fn.__name__: [] for fn in (full, reuse)}
    for i in range(runs):
        for fn in (full, reuse) if i % 2 == 0 else (reuse, full):
            start = perf_counter()
            values = fn()
            times[fn.__name__].append(perf_counter() - start)
            check(values == reference, "timed scan mismatch")
    return {
        "numpy": np.__version__,
        "seconds": times,
        "median_seconds": {k: median(v) for k, v in times.items()},
    }


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    mode = cli.add_mutually_exclusive_group()
    mode.add_argument("--record", action="store_true", help="print the recomputed receipt")
    mode.add_argument("--benchmark", type=int, metavar="PAIRS", help="print optional scan timings")
    args = cli.parse_args()
    m = irmof()
    mask = np.array(m.symbols) == "Zn"
    result, margins = verify(m, mask)
    if args.record:
        print(json.dumps(result, indent=2, sort_keys=True))
    else:
        check(
            result == json.loads((HERE / "results.json").read_text()),
            "receipt mismatch",
        )
        for filename, size in (("timings.json", 6), ("timings-repeat.json", 8)):
            measurements = json.loads((HERE / filename).read_text())
            for name in ("full", "reuse"):
                samples = measurements["seconds"][name]
                check(
                    len(samples) == size and all(np.isfinite(x) and x > 0 for x in samples),
                    "invalid timing samples",
                )
                check(
                    measurements["median_seconds"][name] == median(samples),
                    "timing summary mismatch",
                )
        if args.benchmark is not None:
            check(args.benchmark > 0, "benchmark needs positive pair count")
            print(json.dumps(benchmark(m, mask, args.benchmark), indent=2))
        else:
            print(
                json.dumps(
                    {
                        "passed": True,
                        "comparisons": result["comparisons"],
                        "degrees": result["degrees"],
                        "guard": GUARD,
                        "min_direct_gap": float(f"{margins[0]:.3g}"),
                        "min_estimated_margin": float(f"{margins[1]:.3g}"),
                        "controls": result["controls"],
                        "stress": stress()[0],
                    },
                    sort_keys=True,
                )
            )
