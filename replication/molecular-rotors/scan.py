"""Exploratory inter-ring scan with both relative amine orientations."""

import argparse
import json
from pathlib import Path

import numpy as np
from molecule import KCAL, NUMBERS, Model, relax, start
from release import descend
from routes import stream


def scan(folder):
    model = Model()
    # At a 0-degree tilt the second branch has trans pyramids. A 90-degree
    # rotation of the local transverse frame leaves the physical ring plane
    # angle unchanged modulo 180 but reverses the relative amine orientation.
    coords = {}
    report = {}
    for offset, name in ((0, "cis"), (180, "trans")):
        for theta in [None, *range(0, 91, 5)]:
            angle = None if theta is None else theta + offset
            x, rec = relax(model, start(offset + 34 if theta is None else angle), angle)
            key = f"{name}_{theta}"
            e, g = model(x)
            report[key] = rec
            coords[key] = x
            coords[key + "_g"] = g
            coords[key + "_E"] = e
            print(
                key,
                rec["angle"],
                (e - report["cis_None"]["energy_eV"]) * KCAL,
                rec["free_gradient"],
                flush=True,
            )
    # Construct an opposite NH2 start directly, independent of the ring constraint.
    y = start()
    y[24:26] = start(pyramid=-0.31)[24:26]
    x, message = descend(model, y)
    e, g = model(x)
    coords["independent"] = x
    coords["independent_g"] = g
    coords["independent_E"] = e
    coords["independent_tape"] = stream(model, x, NUMBERS, "direct")[0]
    report["independent"] = message
    with (folder / "profile.npz").open("xb") as f:
        np.savez_compressed(f, **coords)
    with (folder / "profile.json").open("x") as f:
        json.dump(report, f, indent=2, allow_nan=False)
        f.write("\n")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder", type=Path)
    scan(p.parse_args().folder)
