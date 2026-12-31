"""Reconstruct the Cu activation-volume tensor and finite-difference slopes."""

import argparse
import json
from pathlib import Path

import numpy as np

DATA = Path(__file__).resolve().with_name("data.json")
CONVERSION = 160.2176634
VOLUME = 3.615**3 / 4


def require(check, message):
    if not check:
        raise ValueError(message)


def run(source=DATA):
    d = json.loads(Path(source).read_text())
    c = np.array(d["c_gpa"])
    require(np.max(abs(c - d["c_wider_gpa"])) < 0.01 and np.all(c > 0), "Bulk sensitivity")
    x, y = d["baseline"]
    barrier = y["energy_ev"] - x["energy_ev"]
    require(abs(barrier - 0.689) < 0.0005, "Baseline barrier")
    p = np.subtract(y["pressure_gpa"], x["pressure_gpa"]) * 2048
    # Reconstruct in cubic trace, traceless diagonal, and pure shear subspaces.
    iso = np.eye(3) * np.trace(p) / 3
    diag = np.diag(np.diag(p))
    omega = iso / (c[0] + 2 * c[1]) + (diag - iso) / (c[0] - c[1]) + (p - diag) / (2 * c[2])
    require(np.max(abs(omega - d["tensor"])) < 1e-9, "Compliance tensor")
    require(abs(omega.trace() - d["trace"]) < 1e-9 and abs(omega.trace() - 0.107) < 0.0005, "Trace")
    require(
        np.max(abs(omega - omega.T)) < 1e-9
        and abs(omega[0, 0] - omega[1, 1]) < 1e-8
        and np.max(abs(omega[2, :2])) < 1e-8,
        "Crystal symmetry",
    )
    published = np.array([[-0.481, -0.133, 0.0], [-0.133, -0.481, 0.0], [0.0, 0.0, 1.070]])
    directions = {"110": [1, 1, 0], "1m10": [1, -1, 0], "001": [0, 0, 1], "032": [0, 3, 2]}
    loads = {k: np.outer(v, v) / sum(q * q for q in v) for k, v in directions.items()}
    loads["hydro"] = np.eye(3)
    loads["shear"] = np.array([[0, 1, 0], [1, 0, 0], [0, 0, 0]])
    require(set(loads) == set(d["tests"]), "Missing or duplicated tests")
    shifts = []
    forces = []
    total_calls = 0
    slopes = {}
    for name, load in loads.items():
        test = d["tests"][name]
        require([t["step_gpa"] for t in test] == [0.025, 0.05], "Step sizes")
        predicted = float(np.trace(omega @ load))
        literal = float(np.trace(published @ load))
        estimates = []
        for t in test:
            require(
                np.array_equal(load, t["load"])
                and abs(predicted - t["dipole"]) < 1e-9
                and abs(literal - t["published_matrix"]) < 1e-9,
                "Load mismatch",
            )
            series = [t["points"][key] for key in ("minus", "plus")]
            for pair in series:
                require(len(pair) == 2, "Both stationary states required")
                for row in pair:
                    f = row["max_force"]
                    require(0 <= f < 1e-5 and row["calls"] >= 2, "Relaxation")
                    require(row["relaxed_ev"] <= row["affine_ev"] + 1e-9, "No decrease")
                    forces.append(f)
                    total_calls += row["calls"]
            for label in ("affine", "relaxed"):
                key = label + "_ev"
                jumps = [b[key] - a[key] for a, b in series]
                slope = (jumps[1] - jumps[0]) * CONVERSION / (VOLUME * 2 * t["step_gpa"])
                require(abs(slope - t[label]) < 1e-9, "Secant")
                shifts.append(abs(slope - predicted))
                if label == "relaxed":
                    estimates.append(slope)
        slopes[name] = {"tensor": predicted, "relaxed": estimates, "table_2": literal}
    require(max(shifts) < 0.0001, "Directional response")
    residual = abs(slopes["110"]["tensor"] - slopes["110"]["table_2"])
    require(residual > 0.06 and abs(2 * omega[0, 1] - published[0, 1]) < 0.0005, "Shear comparison")
    return {
        "barrier_ev": barrier,
        "trace": float(omega.trace()),
        "tensor": omega.tolist(),
        "slopes": slopes,
        "max_slope_difference": max(shifts),
        "max_force": max(forces),
        "strained_state_evaluations": len(forces),
        "force_calls_in_strained_checks": total_calls,
        "passed": True,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("results", nargs="?", type=Path, default=DATA)
    print(json.dumps(run(parser.parse_args().results), indent=2, allow_nan=False))
