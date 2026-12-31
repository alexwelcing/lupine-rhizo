"""Show a guarded adaptive choice on built-in GaN edits or compatible coordinate arrays."""

import argparse
import json
from pathlib import Path

import numpy as np

from compare import errors
from geometry import BOXES, EXTRA, check, frames, ideal, operator
from material import evaluate
from oracle import oracle
from router import Stream, shadow, matrix
from screen import Screened


def edits(key, source):
    if source is None:
        for name, x, side, types in frames(key):
            if name in ("nitrogen-0", "nitrogen-3", "nitrogen-6", "mirrored-6", "random-6"):
                yield name, x, side, types
        x, s, t = ideal(key)
        yield "compressed", x * 0.88, s * 0.88, t
        return
    # Sort persistent IDs before using any nominal permutation or defining the load.
    with np.load(source, allow_pickle=False) as z:
        ids, types, side, x = (z[name] for name in ("ids", "types", "side", "x"))
    ref, box, species = ideal(key)
    n = len(ref)
    check(ids.shape == (n,) and np.array_equal(np.sort(ids), np.arange(n)), "Invalid site IDs")
    order = np.argsort(ids)
    check(types.shape == (n,) and np.array_equal(types[order], species), "Wrong species for ID")
    check(side.shape == (3,) and np.array_equal(side, box), "Use the same fixed box")
    check(
        x.ndim == 3 and x.shape[0] > 0 and x.shape[1:] == (n, 3) and np.isrealobj(x),
        "Expected frames x N x 3",
    )
    for j, z in enumerate(x):
        yield str(j), np.array(z[order], dtype=float), side, types[order]


def inspect(key, source=None, compare=False, historical=False):
    R = operator(key)
    stream = Stream(R) if historical else Screened(R)
    x, s, t = ideal(key)
    _, _, H = evaluate(x, s, t)
    yield dict(frame="ideal", answer=stream.decide(H))
    for name, x, side, types in edits(key, source):
        try:
            _, f, H = evaluate(x, side, types)
        except ValueError as exc:
            yield dict(frame=name, status="outside_model", reason=str(exc))
            continue
        try:
            ans = stream.decide(H)
        except (ValueError, ArithmeticError, np.linalg.LinAlgError, RuntimeError) as exc:
            yield dict(frame=name, status="unresolved", reason=str(exc))
            continue
        if ans is None:
            yield dict(frame=name, status="unresolved", reason="Insufficient spectral margin")
            continue
        row = dict(
            frame=name,
            status="computed" if ans["valid"] else "nonpositive",
            max_force_component=float(np.abs(f).max()),
            answer=ans,
        )
        if compare:
            truth = oracle(H, 1)
            row["dense_comparison"] = errors(ans, truth)
            blind = shadow(matrix(H), R)
            row["unguarded_mirror_comparison"] = errors(blind["answer"], truth)
        yield row


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--box", choices=BOXES | EXTRA, default="W96")
    p.add_argument("--input", type=Path)
    p.add_argument("--compare", action="store_true", help="Compute a dense reference after routing")
    p.add_argument(
        "--historical",
        action="store_true",
        help="Run the original timed policy without the extra roundoff screen",
    )
    args = p.parse_args()
    print(
        json.dumps(
            list(inspect(args.box, args.input, args.compare, args.historical)),
            indent=2,
            allow_nan=False,
        )
    )
