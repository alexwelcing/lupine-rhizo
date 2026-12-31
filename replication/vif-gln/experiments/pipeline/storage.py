"""Audit quantization after the observed archive discrepancy."""

from math import log1p, expm1
import json
from pathlib import Path
import argparse

import numpy as np
from scipy.linalg import eigvalsh
from compute import states, baseline, actions, plan, expand, CASES, STEP, need, prefactor, digest

GAP = 0.25
CASE = "Cu6"


def envelope(d, t, gap=GAP):
    delta = d * t / (2 * STEP)
    if not 0 <= delta < gap:
        return None
    # Symmetrization and the orthogonal translation projection are
    # contractions. Include all d modes in each half-log for safety.
    upper = -d * log1p(-delta / gap)
    return expm1(upper) if upper < 700 else None


def select(d, gap=GAP):
    for b in range(1, 63):
        value = envelope(d, 2.0**-b, gap)
        if value is not None and value < 5e-8:
            return b, value
    return None, None


def binary(rows, bits):
    scaled = np.rint(np.ldexp(rows, bits))
    need(np.isfinite(scaled).all() and np.max(abs(scaled)) < 2.0**63, "Scale exceeds int64")
    return np.ldexp(scaled.astype(np.int64).astype(float), -bits)


def full(x, saddle, force):
    n, a, _, _ = CASES[CASE]
    ops = actions(x, n * a, a, saddle)
    raw = expand(force, ops, plan(ops), STEP)
    H = (raw + raw.T) / 2
    # Independent translation projection by three normalized vectors.
    Q = np.tile(np.eye(3), (len(x), 1)) / np.sqrt(len(x))
    H -= (H @ Q) @ Q.T
    H -= Q @ (Q.T @ H)
    H += Q @ Q.T
    vals = eigvalsh((H + H.T) / 2, driver="evd", check_finite=True)
    need(np.count_nonzero(vals < 0) == int(saddle), "Wrong inertia")
    return float(np.log(vals[vals > 0]).sum()), float(np.min(np.abs(vals)))


def diagnostic(folder):
    pair = states(CASE)
    ref, obs = baseline(CASE)
    d = int(pair[0].size)
    bits, cap = select(d)
    need(bits is not None and select(d, 1e-18) == (None, None), "Abstention test")
    stats = {}
    for scheme in ("sequential", "packed"):
        with np.load(folder / (scheme + ".npz"), allow_pickle=False) as z:
            raw = [z[k] for k in "xy"]
        old = [np.rint(q * 1e11) / 1e11 for q in raw]
        fine = [binary(q, bits) for q in raw]
        mismatch = sum(np.count_nonzero(a != b) for a, b in zip(old, ref, strict=True))
        item = dict(archived_integer_mismatches=int(mismatch), digests=list(map(digest, raw)))
        for label, tape in [("source", raw), ("original_grid", old), ("binary", fine)]:
            values = [
                full(x, bool(j), rows) for j, (x, rows) in enumerate(zip(pair, tape, strict=True))
            ]
            logs, gaps = zip(*values, strict=True)
            item[label] = dict(logs=logs, gaps=gaps, frequency_thz=prefactor(*logs, 63.546))
        need(min(item["source"]["gaps"]) >= GAP, "Gap too small to use this estimate")
        for key in ("original_grid", "binary"):
            item[key]["relative_to_source"] = abs(
                item[key]["frequency_thz"] / item["source"]["frequency_thz"] - 1
            )
        stats[scheme] = item
    return dict(
        cases=stats,
        bits=bits,
        bound=cap,
        previous_bound=envelope(d, 2.0 ** (1 - bits)),
        step=2.0**-bits,
        archived_thz=obs["frequency_thz"],
        dimension=d,
        assumed_gap=GAP,
    )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder", type=Path)
    print(json.dumps(diagnostic(p.parse_args().folder), allow_nan=False, indent=2))
