"""Generate the two-ring molecule, electronic gradients and constrained profiles."""

import argparse
import json
from pathlib import Path

import numpy as np
from scipy import linalg, optimize

ROOT = Path(__file__).resolve().parent
NUMBERS = np.array(([6] * 6 + [1] * 4 + [7, 1, 1]) * 2, dtype=np.int32)
C2 = np.diag([-1.0, -1.0, 1.0])
BOHR = 0.529177210903
HA = 27.211386245988
KCAL = 23.060547830619
LABELS = ("minimum", "planar", "perpendicular")


def check(condition, msg):
    if not condition:
        raise ValueError(msg)


def start(angle=34.0, pyramid=0.31):
    phi = np.deg2rad(angle * 0.5)
    ex = np.array([1.0, 0.0, 0.0])
    b = np.array([0.0, np.cos(phi), np.sin(phi)])
    c = np.cross(ex, b)
    t = np.arange(6) * np.pi / 3
    unit = np.outer(np.cos(t), ex) + np.outer(np.sin(t), b)
    center = -2.13 * ex
    ring = center + 1.395 * unit
    hydrogens = center + 2.48 * unit[[1, 2, 4, 5]]
    nitrogen = ring[3] - 1.39 * ex
    amine = np.stack(
        [
            nitrogen,
            nitrogen - 0.445 * ex + 0.84 * b + pyramid * c,
            nitrogen - 0.445 * ex - 0.84 * b + pyramid * c,
        ]
    )
    left = np.vstack([ring, hydrogens, amine])
    return np.vstack([left, left @ C2])


def axes(x):
    axis = x[13] - x[0]
    axis /= np.linalg.norm(axis)

    def side(o):
        y = x[o + 1] + x[o + 2] - x[o + 4] - x[o + 5]
        y -= axis * (axis @ y)
        return y / np.linalg.norm(y)

    return axis, side(0), -side(13)


def twist(x):
    a, b, c = axes(x)
    return float(np.rad2deg(np.arctan2(a @ np.cross(c, b), c @ b)))


def rigid(x):
    q = x - x.mean(axis=0)
    return np.column_stack(
        [
            np.tile(np.eye(3), (len(x), 1)),
            np.stack([np.cross(t, q).ravel() for t in np.eye(3)], axis=1),
        ]
    )


class Model:
    def __init__(self, numbers=NUMBERS, method="GFN2-xTB", accuracy=1e-6):
        from tblite.interface import Calculator

        self.method = method
        self.numbers = numbers
        self.accuracy = accuracy
        self.calculator = Calculator
        self.calls = 0

    def __call__(self, x):
        self.calls += 1
        calc = self.calculator(
            self.method, self.numbers, np.ascontiguousarray(x / BOHR), charge=0.0, uhf=0
        )
        calc.set("verbosity", 0)
        calc.set("accuracy", self.accuracy)
        calc.set("max-iter", 500)
        r = calc.singlepoint()
        return float(r.get("energy")) * HA, r.get("gradient") * (HA / BOHR)


def frame(angle):
    # C2 symmetry fixes two translations. Pin the bridge midpoint and the
    # azimuth of its axis. The remaining optional twist constraint is linear.
    c = [np.eye(39)[1], np.eye(39)[2]]
    if angle is not None:
        v = np.zeros((13, 3))
        phi = np.deg2rad(angle * 0.5)
        v[[1, 2, 4, 5]] = np.outer([1, 1, -1, -1], [0.0, -np.sin(phi), np.cos(phi)])
        c.append(v.ravel())
    return linalg.null_space(np.stack(c))


def relax(model, x, angle=None):
    basis = frame(angle)

    def full(q):
        v = (basis @ q).reshape(-1, 3)
        return np.vstack([v, v @ C2])

    def fg(q):
        e, g = model(full(q))
        return e, basis.T @ (g[:13] + g[13:] @ C2).ravel()

    init = basis.T @ x[:13].ravel()
    r = optimize.minimize(fg, init, method="BFGS", jac=True, options={"gtol": 1e-7, "maxiter": 180})
    y = full(r.x)
    e, g = model(y)
    rec = {
        "angle": twist(y),
        "constraint": angle,
        "energy_eV": e,
        "max_force": float(np.linalg.norm(g, axis=1).max()),
        "free_gradient": float(np.max(abs(r.jac))),
        "termination": str(r.message),
        "iterations": int(r.nit),
    }
    return y, rec


def main(out):
    out.mkdir(parents=True, exist_ok=True)
    data = {}
    report = {}
    for k, angle in zip(LABELS, (None, 0.0, 90.0), strict=True):
        x, report[k] = relax(Model(), start(34 if angle is None else angle), angle)
        data[k] = x
        report[k]["delta_kcal"] = (report[k]["energy_eV"] - report["minimum"]["energy_eV"]) * KCAL
        print(k, report[k], flush=True)
    with (out / "structures.npz").open("xb") as handle:
        np.savez_compressed(handle, numbers=NUMBERS, **data)
    with (out / "states.json").open("x") as f:
        json.dump(report, f, indent=2, allow_nan=False)
        f.write("\n")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("output", type=Path)
    main(p.parse_args().output)
