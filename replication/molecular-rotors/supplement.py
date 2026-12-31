"""Check the second orientation, tiny displacements and the repeat timings."""

import argparse
import json
from pathlib import Path

import numpy as np
from molecule import NUMBERS, ROOT, Model, check
from routes import ARMS, recover, schedule, stream
from verify import acceptable, audit, compare, expand, explicit, load, near, peak


def poses(folder):
    x = load(folder / "structures.npz")["minimum"]
    yield "alternate", load(folder / "profile.npz")["trans_None"]
    for label, dx in (("inside", 9e-9), ("outside", 1.2e-8)):
        y = x.copy()
        y[10, 0] += dx
        yield label, y


def collect(folder):
    model = Model()
    raw = {}
    for k, x in poses(folder):
        for arm in ARMS:
            raw[k + "_" + arm] = stream(model, x, NUMBERS, arm)[0]
    with (folder / "boundary.npz").open("xb") as f:
        np.savez_compressed(f, **raw)


def replay(folder):
    raw = load(folder / "boundary.npz")
    out = {}
    for k, x in poses(folder):
        group, keys = schedule(x, NUMBERS, "orbit")
        orbit = raw[k + "_orbit"]
        direct = raw[k + "_direct"]
        full = expand(orbit) if len(keys) == 78 else orbit
        reduced = recover(group, keys, orbit)
        near(explicit(full), reduced, 1e-11)
        delta = compare(x, explicit(direct), reduced)
        out[k] = {
            "calls": len(keys),
            "worst_gradient": peak(full - direct),
            "delta": delta,
            "within_numerical_limits": acceptable(delta),
        }
    return out


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--collect", action="store_true")
    p.add_argument("--folder", type=Path, default=ROOT)
    args = p.parse_args()
    if args.collect:
        collect(args.folder)
    result = {"diagnostic": replay(args.folder)}
    if not args.collect:
        repeat = args.folder / "repeat"
        for k in ("structures.npz", "controls.npz", "states.json"):
            check(
                (repeat / k).read_bytes() == (args.folder / k).read_bytes(),
                "repeat inputs disagree",
            )
        result["second_series"] = audit(repeat)
    print(json.dumps(result, indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
