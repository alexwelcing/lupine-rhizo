"""Reproduce the new fixed-volume copper cell with the original state solver."""

import argparse
import json
import sys
from pathlib import Path
import numpy as np

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[2] / "benchmarks/vacancy"))
from prepare import prepare


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("tables", type=Path)
    p.add_argument("output", type=Path)
    args = p.parse_args()
    data, states = prepare(args.tables, "Cu", 7)
    args.output.mkdir(exist_ok=True, parents=True)
    with (args.output / "Cu7.npz").open("xb") as output:
        np.savez_compressed(output, **states)
    with (args.output / "Cu7.json").open("x") as f:
        json.dump(data, f, indent=2, allow_nan=False)
        f.write("\n")
