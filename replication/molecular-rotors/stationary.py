"""Refine both near-saddles without the original angle and symmetry constraints."""

import argparse
from pathlib import Path

import numpy as np
from molecule import LABELS, NUMBERS, Model, check, twist
from release import descend, direction
from routes import eigensystem, stream
from verify import explicit, force, load


def corrected(x, g, hessian):
    reduced, basis = eigensystem(x, NUMBERS, hessian)
    step = -basis @ np.linalg.solve(reduced, basis.T @ g.ravel())
    check(abs(step).max() < 0.005, "outside local Newton regime")
    return x + step.reshape(x.shape)


def stationary(folder):
    ref = load(folder / "structures.npz")
    raw = load(folder / "releases.npz")
    c = load(folder / "controls.npz")
    model = Model()
    out = {}
    for k in LABELS[1:]:
        hessian = explicit(raw[k + "_direct"])
        y = corrected(ref[k], c[k + "_g"], hessian)
        out[k] = y
        e, g = model(y)
        out[k + "_E"] = e
        out[k + "_g"] = g
        tape = stream(model, y, NUMBERS, "direct")[0]
        out[k + "_direct"] = tape
        u, w = direction(y, explicit(tape))
        print(k, twist(y), force(g), w[0], flush=True)
        for sign, s in ((1, "plus"), (-1, "minus")):
            key = k + "_" + s
            x = y + sign * u
            estart = model(x)[0]
            z, message = descend(model, x)
            end, grad = model(z)
            out[key + "_start"] = x
            out[key + "_end"] = z
            out[key + "_energies"] = np.array([e, estart, end])
            out[key + "_gradient"] = grad
            out[key + "_termination"] = message
            out[key + "_tape"] = stream(model, z, NUMBERS, "direct")[0]
            print(key, twist(z), force(grad), flush=True)
    with (folder / "stationary.npz").open("xb") as f:
        np.savez_compressed(f, **out)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder", type=Path)
    stationary(p.parse_args().folder)
