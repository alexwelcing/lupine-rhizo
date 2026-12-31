"""Exploratory two-sided downhill checks, without symmetry or torsion constraints."""

import argparse
from pathlib import Path

import numpy as np
from molecule import KCAL, LABELS, NUMBERS, Model, check, twist
from routes import eigensystem, identity, recover, stream, wavenumber
from scipy.optimize import minimize


def direction(x, hessian):
    reduced, basis = eigensystem(x, NUMBERS, hessian)
    w, vectors = np.linalg.eigh(reduced)
    check((w < 0).sum() == 1, "one unstable direction required")
    u = (basis @ vectors[:, 0]).reshape(x.shape)
    # Deterministic sign and amplitude. Peak atomic displacement is 0.12 angstrom.
    u *= np.sign(u.flat[np.argmax(abs(u))]) * 0.12 / np.linalg.norm(u, axis=1).max()
    return u, w


def descend(model, y):
    def objective(q):
        e, g = model(q.reshape(-1, 3))
        return e, g.ravel()

    r = minimize(
        objective, y.ravel(), jac=True, method="BFGS", options={"gtol": 2e-6, "maxiter": 240}
    )
    return r.x.reshape(-1, 3), str(r.message)


def releases(folder):
    data = dict(np.load(folder / "structures.npz"))
    model = Model()
    result = {}
    base = model(data["minimum"])[0]
    for k in LABELS[1:]:
        x = data[k]
        e, g = model(x)
        check(np.linalg.norm(g, axis=1).max() < 1e-4, "force threshold")
        # New independent stencil. No results from either timed arm are required.
        tape = stream(model, x, NUMBERS, "direct")[0]
        result[k + "_direct"] = tape
        hessian = recover(identity(x.size), np.arange(2 * x.size), tape)
        u, w = direction(x, hessian)
        print(k, "first modes", wavenumber(w[:4]), flush=True)
        for sign, name in ((1, "plus"), (-1, "minus")):
            key = k + "_" + name
            y = x + sign * u
            estart = model(y)[0]
            z, message = descend(model, y)
            end, grad = model(z)
            print(
                key,
                (estart - e) * KCAL,
                twist(z),
                (end - base) * KCAL,
                np.linalg.norm(grad, axis=1).max(),
                message,
                flush=True,
            )
            result[key + "_start"] = y
            result[key + "_end"] = z
            result[key + "_energies"] = np.array([e, estart, end])
            result[key + "_gradient"] = grad
            result[key + "_termination"] = message
            result[key + "_tape"] = stream(model, z, NUMBERS, "direct")[0]
    with (folder / "releases.npz").open("xb") as f:
        np.savez_compressed(f, **result)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder", type=Path)
    releases(p.parse_args().folder)
