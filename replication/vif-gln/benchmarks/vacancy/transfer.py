"""Retest the Cu8 displacements on two other tabulated EAM models."""

import json
from pathlib import Path
from phonopy_counts import from_actions
from symmetry import actions
from pack import compare

HERE = Path(__file__).resolve().parent


def validate(x, side, a, key, probes):
    ops = actions(x, side, a, key == "y")
    audit = from_actions(ops, [dict(number=p[0], displacement=p[1:]) for p in probes])
    if audit["site_lower_bound"] != len(probes):
        raise ValueError("Invalid stencil")
    return audit


if __name__ == "__main__":
    import argparse
    import numpy as np
    from prepare import prepare

    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("root", type=Path)
    cli.add_argument("states", type=Path)
    cli.add_argument("out", type=Path)
    cli.add_argument("el", choices=["Al", "Ni"])
    args = cli.parse_args()
    case = args.el + "8"
    stem = args.states / case
    args.states.mkdir(exist_ok=True, parents=True)
    if stem.with_suffix(".json").exists() or args.out.exists():
        raise FileExistsError("Use new outputs")
    r, frames = prepare(args.root, args.el, 8)
    seeds = json.loads((HERE / "seeds.json").read_text())
    for key, x in frames.items():
        validate(x, 8 * r["a"], r["a"], key, seeds[key])
    np.savez_compressed(stem.with_suffix(".npz"), **frames)
    stem.with_suffix(".json").write_text(json.dumps(r, indent=2) + "\n")
    report = compare(args.root, args.states, HERE, case, "phonopy", 1)
    args.out.write_text(json.dumps(report, indent=2) + "\n")
