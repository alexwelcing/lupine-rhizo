"""Run periodic operators through one reuse session. Emit a JSON record per input."""

import argparse
import json
from pathlib import Path
from time import perf_counter

import numpy as np

from . import ReuseEngine, Springs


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
    parser.add_argument("--policy", choices=("auto", "direct", "reuse"), default="auto")
    parser.add_argument("--rows", action="store_true", help="Include per-query decisions")
    args = parser.parse_args()
    engine = ReuseEngine(policy=args.policy)
    for path in args.files:
        start = perf_counter()
        points = args.q
        with np.load(path, allow_pickle=False) as data:
            if "phi" in data:
                source = data["phi"]
                run = engine.scan_grid
                if points is None:
                    grid = source.shape[:3]
                    points = (np.indices(grid).reshape(3, -1).T / grid).tolist()
            else:
                if points is None:
                    parser.error("Specify at least one --q for spring inputs")
                source = Springs(*(data[key] for key in Springs._fields))
                run = engine.scan_springs
        scan = run(source, points, args.threshold, units=args.units, guard=args.guard)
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
