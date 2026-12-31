"""Check the PBE analytic gradients at fixed geometries using NumPy only."""

import argparse
import hashlib
import json
import math
from pathlib import Path

import numpy as np
from archived import (
    BOHR_ANGSTROM,
    HERE,
    KCAL_PER_HARTREE,
    read_energies,
    read_pose,
    require,
)

HARTREE_EV = 27.211386245988
EV_KCAL_MOL = KCAL_PER_HARTREE / HARTREE_EV
CASES = ("minimum", "alternate", "planar", "perpendicular")
FORCE_TOL = 1e-4
HYDROGEN = np.array([11, 12, 24, 25])


def design(name):
    h = hashlib.sha256((HERE / (name + ".md")).read_bytes()).hexdigest()
    require(h == (HERE / (name + ".sha256")).read_text().split()[0], f"{name} digest")


def unit(vec):
    return vec / np.linalg.norm(vec)


def axis(x):
    return unit(x[13] - x[0])


def twist(x):
    # Use the directed angle from the reversed right-ring transverse to the left.
    a = axis(x)
    dirs = []
    for j in (0, 13):
        y = x[j + 1] + x[j + 2] - x[j + 4] - x[j + 5]
        dirs.append(unit(y - (y @ a) * a))
    p, q = dirs
    return float(np.arctan2(a @ np.cross(-q, p), -q @ p))


def rigid_slope(x, g):
    # Rotate each half through ±1/2 rad per rad of relative angle.
    a = axis(x)
    lv = np.cross(a, x[:13] - x[0])
    rv = np.cross(a, x[13:] - x[13])
    tangent = np.vstack([lv, -rv]) * 0.5
    h = 1e-6
    deriv = (twist(x + h * tangent) - twist(x - h * tangent)) / (2 * h)
    require(abs(deriv - 1) < 1e-8, "relative twist orientation")
    return float(np.sum(g * tangent) * EV_KCAL_MOL)


def internal(x, g):
    center = x - x.mean(axis=0)
    rotation = np.column_stack([np.cross(a, center).ravel() for a in np.eye(3)])
    rigid = np.column_stack([np.tile(np.eye(3), (len(x), 1)), rotation])
    require(np.linalg.matrix_rank(rigid) == 6, "rigid motions")
    q = np.linalg.qr(rigid, mode="reduced")[0]
    flat = g.ravel()
    child = flat - q @ (q.T @ flat)
    require(abs(rigid.T @ child).max() < 1e-9, "unresolved rigid forces")
    return child.reshape(x.shape)


def norm_max(arr):
    return float(np.linalg.norm(arr, axis=1).max())


def metrics(x, g):
    gfree = internal(x, g)
    peak = norm_max(g)
    free_peak = norm_max(gfree)
    inc = -gfree * 0.001 / free_peak if free_peak > 1e-14 else np.zeros_like(gfree)
    return {
        "max_atom_eV_A": peak,
        "max_atom_index": int(np.linalg.norm(g, axis=1).argmax()),
        "meets_force_threshold": peak < FORCE_TOL,
        "internal_max_atom_eV_A": free_peak,
        "net_force_norm_eV_A": float(np.linalg.norm(g.sum(axis=0))),
        "net_torque_norm_eV": float(np.linalg.norm(np.cross(x - x.mean(axis=0), g).sum(axis=0))),
        "twist_deg": math.degrees(twist(x)),
        "rigid_slope_kcal_mol_rad": rigid_slope(x, g),
        "internal_step_peak_A": norm_max(inc),
        "internal_step_linear_kcal_mol": float(np.sum(g * inc) * EV_KCAL_MOL),
        "internal_step_twist_change_deg": math.degrees(twist(x + inc) - twist(x)),
    }


def exchange(y):
    return np.roll(y, 13, axis=0) * [-1.0, -1.0, 1.0]


def sector_support(x, g):
    # Test only the same labeled rotation as the mass-pencil study. We never
    # align a structure here in order to repair a failed symmetry check.
    require(norm_max(x - exchange(x)) < 1e-10, "C2 action does not fix coordinates")
    out = {}
    for sign, label in ((1, "even"), (-1, "odd")):
        field = 0.5 * (g + sign * exchange(g))
        atom_slope = np.linalg.norm(field[HYDROGEN], axis=1).sum()
        pair_slope = sum(
            np.linalg.norm(g[j] + sign * g[j + 13] * [-1.0, -1.0, 1.0]) for j in (11, 12)
        )
        require(abs(atom_slope - pair_slope) < 1e-12, "pair maximum")
        out[label] = {
            "max_gradient_eV_A": norm_max(field),
            "terminal_H_support_kcal_mol_A": float(atom_slope * EV_KCAL_MOL),
        }
    return out


def check_pose(records, pose):
    inputs = HERE / "inputs"
    file = inputs / ("alternate.npz" if pose == "alternate" else "structures.npz")
    z, x, _ = read_pose(file, pose)
    require(np.array_equal(z, np.array(([6] * 6 + [1] * 4 + [7, 1, 1]) * 2)), "atom order")
    old = read_energies(file, inputs, pose)
    new = read_energies(file, records, pose)
    energy_shift = float(abs(old - new).max())
    require(energy_shift <= 1e-7, "energy mismatch " + pose)
    row = json.loads((records / f"{pose}.json").read_text())
    previous = json.loads((inputs / f"{pose}.json").read_text())
    gradients = []
    for run, source in zip(row["runs"], previous["runs"], strict=True):
        require(run["npts"] == source["npts"], "grid sizes")
        require(
            run["grid_response"] is True and run["auxbasis_response"] is True,
            "response terms",
        )
        grad = np.array(run["gradient_hartree_bohr"], dtype=float)
        require(grad.shape == (26, 3) and np.isfinite(grad).all(), "gradient shape")
        g = grad * (HARTREE_EV / BOHR_ANGSTROM)
        require(np.linalg.norm(g.sum(axis=0)) < 1e-5, "translation sum rule")
        gradients.append(g)
    return x, new, np.array(gradients), energy_shift


def replay(records, cases=CASES):
    design("DESIGN")
    result = {}
    for pose in cases:
        x, _, gradients, shift = check_pose(records, pose)
        coarse, fine = [metrics(x, g) for g in gradients]
        if pose != "alternate":
            for grid, grad in zip((coarse, fine), gradients, strict=True):
                grid["exploratory_C2"] = sector_support(x, grad)
        result[pose] = {
            "max_energy_replay_error_hartree": shift,
            "grid_1": coarse,
            "grid_2": fine,
            "grid_change_peak_vector_eV_A": norm_max(gradients[1] - gradients[0]),
            "grid_change_rigid_slope_kcal_mol_rad": fine["rigid_slope_kcal_mol_rad"]
            - coarse["rigid_slope_kcal_mol_rad"],
        }
    return {"records_verified": True, "threshold_eV_A": FORCE_TOL, "poses": result}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--records", type=Path, default=HERE / "records")
    parser.add_argument("--poses", choices=CASES, nargs="+", default=CASES)
    args = parser.parse_args()
    print(json.dumps(replay(args.records, args.poses), indent=2, allow_nan=False))
