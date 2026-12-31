"""Collect off-symmetry, base-gradient and step-size controls outside the clock."""

import argparse
from pathlib import Path

import numpy as np
from molecule import LABELS, NUMBERS, Model
from routes import ARMS, STEP, broken, stream


def controls(folder):
    data = dict(np.load(folder / "structures.npz"))
    model = Model()
    minimum = data["minimum"]
    disturbed = broken(minimum)
    result = {}
    for k in LABELS:
        result[k + "_E"], result[k + "_g"] = model(data[k])
    for arm in ARMS:
        result[arm] = stream(model, disturbed, NUMBERS, arm)[0]
        print(arm, model.calls, flush=True)
    for name, factor in (("half", 0.5), ("double", 2.0)):
        result[name] = stream(model, minimum, NUMBERS, "direct", h=factor * STEP)[0]
        print(name, model.calls, flush=True)
    with (folder / "controls.npz").open("xb") as f:
        np.savez_compressed(f, **result)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder", type=Path)
    controls(p.parse_args().folder)
