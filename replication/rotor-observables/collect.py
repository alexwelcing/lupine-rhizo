"""Extract original stencils and regenerate the follow-up GFN1-xTB checks."""

import argparse
import json
import sys
from pathlib import Path

import numpy as np

SOURCE = Path(__file__).resolve().parent / "rotor_source"
sys.path.insert(0, str(SOURCE))
from molecule import NUMBERS, Model, relax, start  # noqa: E402
from routes import stream  # noqa: E402


def record(output, label, x, grad, step):
    with (output / (label + ".npz")).open("xb") as f:
        np.savez_compressed(f, x=x, grad=grad, h=step)


def archive(folder, output):
    with (
        np.load(folder / "structures.npz") as s,
        np.load(folder / "trials.npz") as t,
        np.load(folder / "controls.npz") as c,
    ):
        record(output, "primary", s["minimum"], t["0_direct_minimum"], 0.001)
        for name, h in (("half", 0.0005), ("double", 0.002)):
            record(output, name, s["minimum"], c[name], h)
    profile = json.loads((folder / "profile.json").read_text())
    with (output / "electronic.json").open("x") as f:
        json.dump({k: profile[k + "_None"] for k in ("cis", "trans")}, f, indent=2)
        f.write("\n")
    with np.load(folder / "profile.npz") as s, np.load(folder / "boundary.npz") as b:
        record(output, "alternate", s["trans_None"], b["alternate_direct"], 0.001)


def gfn1(output):

    model = Model(method="GFN1-xTB")
    info = {}
    for label, angle in (("gfn1_a", 34.0), ("gfn1_b", 214.0)):
        x, info[label] = relax(model, start(angle))
        print(label, info[label], flush=True)
        grad = stream(model, x, NUMBERS, "direct")[0]
        record(output, label, x, grad, 0.001)
    with (output / "gfn1.json").open("x") as f:
        json.dump(info, f, indent=2)
        f.write("\n")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("output", type=Path)
    p.add_argument("--archive", type=Path)
    p.add_argument("--gfn1", action="store_true")
    args = p.parse_args()
    args.output.mkdir(exist_ok=True, parents=True)
    if args.archive:
        archive(args.archive, args.output)
    if args.gfn1:
        gfn1(args.output)
