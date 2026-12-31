"""Evaluate every Cartesian displacement from a fresh copy of the original structure."""

import argparse
from hashlib import sha256
import json
from pathlib import Path
import sys

import numpy as np

HERE = Path(__file__).resolve().parent
VACANCY = HERE.parents[2] / "benchmarks/vacancy"
sys.path.insert(0, str(VACANCY))
from model import Cell


def collect(root, n, x):
    h = 0.001
    cell = Cell(root, "Cu", n, x)
    try:
        A = np.empty((x.size, x.size), order="F")
        for j in range(x.size):
            pos = x.copy()
            neg = x.copy()
            pos.flat[j] += h
            neg.flat[j] -= h
            plus = cell.score(pos)[1]
            minus = cell.score(neg)[1]
            A[:, j] = ((minus - plus) / (2 * h)).ravel()
        if cell.calls != 2 * x.size or not np.isfinite(A).all():
            raise ValueError("Incomplete direct stencil")
        return A
    finally:
        cell.close()


def main(root, out):
    out.mkdir(parents=True)
    meta = {}
    for n in (6, 7):
        key = "Cu" + str(n)
        src = (VACANCY / "states" if n == 6 else HERE) / (key + ".npz")
        raw = {}
        with np.load(src, allow_pickle=False) as archive:
            for tag in ("x", "y"):
                x = archive[tag]
                H = collect(root, n, x)
                raw[tag] = H
                meta[key + "-" + tag] = dict(
                    calls=2 * x.size,
                    coordinates=sha256(np.ascontiguousarray(x, dtype="<f8").tobytes()).hexdigest(),
                    raw=sha256(np.ascontiguousarray(H, dtype="<f8").tobytes()).hexdigest(),
                )
                print(key, tag, 2 * x.size, flush=True)
        np.savez(out / (key + ".npz"), **raw)
    (out / "direct.json").write_text(json.dumps(meta, indent=2) + "\n")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("tables", type=Path)
    p.add_argument("output", type=Path)
    args = p.parse_args()
    main(args.tables, args.output)
