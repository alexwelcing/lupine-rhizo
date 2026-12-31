"""Small-stress activation volume for one [110] Cu vacancy hop.

Run with the adjacent model module on PYTHONPATH. The zero-stress states are
supplied independently. This script does not import fitted elastic constants.
"""

import argparse
import json
from pathlib import Path

import numpy as np
from model import DATA, Cell, lattice
from scipy.optimize import minimize
from scipy.spatial import cKDTree

N = 8
A = DATA["Cu"][0]
L = N * A
OMEGA = A**3 / 4
EV_A3_TO_GPA = 160.2176634
MIT = np.array([[-0.481, -0.133, 0.0], [-0.133, -0.481, 0.0], [0.0, 0.0, 1.070]])


def require(test, message):
    if not test:
        raise ValueError(message)


def box(root, n, pos, h):
    cell = Cell(root, "Cu", n, pos)
    lmp = cell.lmp
    lmp.commands_string(f"""thermo_style custom step pe pxx pyy pzz pxy pxz pyz
thermo_modify norm no
change_box all triclinic
change_box all x scale {1 + h[0, 0]} y scale {1 + h[1, 1]} z scale {1 + h[2, 2]} xy delta {cell.side * h[0, 1]} xz delta {cell.side * h[0, 2]} yz delta {cell.side * h[1, 2]} remap units box""")
    return cell


def pressure(cell):
    p = (
        np.array([cell.lmp.get_thermo("p" + ij) for ij in ("xx", "yy", "zz", "xy", "xz", "yz")])
        * 1e-4
    )
    return p[[[0, 3, 4], [3, 1, 5], [4, 5, 2]]]


def score(cell, pos):
    a = cell.lmp.numpy
    order = a.extract_atom("id")[: len(pos)].copy() - 1
    a.extract_atom("x")[: len(pos)] = pos[order]
    cell.lmp.command("run 0 post no")
    cell.calls += 1
    f = np.empty_like(pos)
    require(cell.lmp.get_natoms() == len(pos), "Lost atoms")
    f[a.extract_atom("id")[: len(pos)] - 1] = a.extract_atom("f")[: len(pos)]
    return float(cell.lmp.get_thermo("pe")), f


def affine(pos, n, h):
    center = (n / 2 - 0.125) * A
    return (pos - center) @ (np.eye(3) + h).T + center


def elastic(root, step):
    probe = lattice(4, A)
    # Longitudinal and simple shear strains superpose to first order.
    h = np.zeros((3, 3))
    h[0, 0] = h[0, 1] = step
    pressures = []
    for sign in (-1, 1):
        b = box(root, 4, probe, sign * h)
        score(b, affine(probe, 4, sign * h))
        pressures.append(pressure(b))
        b.close()
    c = (pressures[0] - pressures[1]) / (2 * step)
    require(
        abs(c[1, 1] - c[2, 2]) < 0.001 and c[0, 0] > c[1, 1] > 0 and c[0, 1] > 0, "Cubic stiffness"
    )
    return np.array([c[0, 0], c[1, 1], c[0, 1]])


def inversion(pos, center):
    tree = cKDTree((pos + A / 8) % L, boxsize=L)
    d, p = tree.query((2 * center - pos + A / 8) % L)
    require(d.max() < 1e-8 and np.array_equal(p[p], np.arange(len(pos))), "Lost inversion")
    return p


def strained(root, x, h, p):
    cell = box(root, N, x, h)
    start = affine(x, N, h)

    def project(u):
        return (u - u[p]) / 2

    def fun(q):
        e, f = score(cell, start + project(q.reshape(start.shape)))
        return e, -project(f).ravel()

    frozen, f = score(cell, start)
    result = minimize(
        fun,
        np.zeros(x.size),
        jac=True,
        method="L-BFGS-B",
        options={"maxiter": 400, "maxcor": 20, "ftol": 0.0, "gtol": 1e-7, "maxls": 40},
    )
    e, f = score(cell, start + project(result.x.reshape(start.shape)))
    calls = cell.calls
    cell.close()
    residual = float(np.linalg.norm(f, axis=1).max())
    require(residual < 1e-5, f"Force residual {residual}")
    return {"affine_ev": frozen, "relaxed_ev": e, "calls": calls, "max_force": residual}


def virial(root, x):
    cell = box(root, N, x, np.zeros((3, 3)))
    e, f = score(cell, x)
    p = pressure(cell)
    cell.close()
    require(np.linalg.norm(f, axis=1).max() < 1e-5, "Reference force")
    return {"energy_ev": e, "pressure_gpa": p.tolist()}


def compliance(s, c):
    c11, c12, c44 = c
    normal = np.linalg.solve((c11 - c12) * np.eye(3) + c12, np.diag(s))
    return np.diag(normal) + (s - np.diag(np.diag(s))) / (2 * c44)


def projection(matrix, load):
    return float(np.sum(matrix * load))


def sensitivity(root, states, load, step, c, omega):
    # Upper-triangular deformation gives the desired infinitesimal symmetric
    # strain plus a rigid rotation, to first order in pressure.
    strain = -step * compliance(load, c)
    h = strain + np.triu(strain, 1) - np.tril(strain, -1)
    rows = {}
    for label, sign in (("minus", -1), ("plus", 1)):
        rows[label] = [strained(root, x, sign * h, p) for x, p in states]

    def slope(key):
        jump = lambda side: rows[side][1][key] - rows[side][0][key]
        return (jump("plus") - jump("minus")) * EV_A3_TO_GPA / (2 * step * OMEGA)

    return {
        "step_gpa": step,
        "load": load.tolist(),
        "dipole": projection(omega, load),
        "published_matrix": projection(MIT, load),
        "affine": slope("affine_ev"),
        "relaxed": slope("relaxed_ev"),
        "points": rows,
    }


def calculate(root, archive):
    with np.load(archive, allow_pickle=False) as data:
        x, y = data["x"], data["y"]
    require(x.shape == y.shape == (4 * N**3 - 1, 3), "Cu8 required")
    c = elastic(root, 1e-6)
    wider = elastic(root, 2e-6)
    require(abs(c - wider).max() < 0.01, "Stiffness sensitivity")
    states = [(x, inversion(x, np.zeros(3))), (y, inversion(y, A * np.array([0.25, 0.25, 0.0])))]
    ref = [virial(root, z) for z, p in states]
    dp = np.subtract(ref[1]["pressure_gpa"], ref[0]["pressure_gpa"])
    omega = 4 * N**3 * compliance(dp, c)
    out = {
        "c_gpa": c.tolist(),
        "c_wider_gpa": wider.tolist(),
        "baseline": ref,
        "tensor": omega.tolist(),
        "trace": float(np.trace(omega)),
        "tests": {},
    }
    print("Virial", c, wider, omega, flush=True)
    axes = {
        "110": [1.0, 1.0, 0.0],
        "1m10": [1.0, -1.0, 0.0],
        "001": [0.0, 0.0, 1.0],
        "032": [0.0, 3.0, 2.0],
    }
    cases = {key: np.outer(v, v) / np.dot(v, v) for key, v in axes.items()}
    cases["hydro"] = np.eye(3)
    cases["shear"] = np.array([[0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 0.0]])
    for label, load in cases.items():
        out["tests"][label] = []
        for step in (0.025, 0.05):
            r = sensitivity(root, states, load, step, c, omega)
            out["tests"][label].append(r)
            print(
                label,
                step,
                r["dipole"],
                r["published_matrix"],
                r["affine"],
                r["relaxed"],
                flush=True,
            )
    return out


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("state", type=Path)
    p.add_argument("output", type=Path)
    args = p.parse_args()
    data = calculate(args.root, args.state)
    with args.output.open("x") as f:
        json.dump(data, f, indent=2, allow_nan=False)
        f.write("\n")
