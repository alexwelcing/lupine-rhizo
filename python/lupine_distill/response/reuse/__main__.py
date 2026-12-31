"""Run periodic operators through one reuse session. Emit a JSON record per input."""

import argparse
import json
from pathlib import Path
from time import perf_counter

import numpy as np

from . import Operator, ReuseEngine, Springs


def load(path, units, guard):
    with np.load(path, allow_pickle=False) as data:
        if "phi" in data:
            return Operator.from_grid(data["phi"], units=units, guard=guard)
        return Operator.from_springs(
            Springs(*(data[key] for key in Springs._fields)), units=units, guard=guard
        )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("files", nargs="+", type=Path, help="Ordered NPZ model snapshots")
    parser.add_argument("--units", required=True, help="Spectral units shared by the inputs")
    parser.add_argument("--guard", required=True, type=float)
    parser.add_argument("--threshold", required=True, action="append", type=float)
    parser.add_argument(
        "--q",
        action="append",
        type=float,
        nargs=3,
        help="Repeat for multiple fractional q. Defaults to the full finite grid.",
    )
    parser.add_argument("--rows", action="store_true", help="Include per-query decisions")
    args = parser.parse_args()
    engine = ReuseEngine()
    for path in args.files:
        start = perf_counter()
        op = load(path, args.units, args.guard)
        points = args.q
        if points is None:
            if op.grid is None:
                parser.error("Specify at least one --q for spring inputs")
            points = (np.indices(op.grid).reshape(3, -1).T / op.grid).tolist()
        scan = engine.scan(op, points, args.threshold)
        record = {
            **scan.report,
            "thresholds": args.threshold,
            "wavevectors": len(points),
            "load_and_scan_s": perf_counter() - start,
        }
        if args.rows:
            record["rows"] = [
                {"q": q, "answers": [a._asdict() for a in row]}
                for q, row in zip(points, scan.rows, strict=True)
            ]
        print(json.dumps(record, allow_nan=False, sort_keys=True))


if __name__ == "__main__":
    main()
