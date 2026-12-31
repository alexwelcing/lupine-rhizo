"""Fixed-cell equilibrium under conservative, balanced loads. Generate new records."""

import argparse
import json
import sys
from hashlib import sha256
from pathlib import Path

import numpy as np
from scipy import linalg

HERE = Path(__file__).resolve().parent
sys.path.insert(1, str(HERE.parent))
from geometry import check, ideal, reflection
from material import evaluate

BOXES = ("W96", "Z64", "W360", "Z512")
LEVELS = (1e-6, 1e-3, 1e-2, 0.1, -0.1)
STEP = 1e-5
PLAN = "d0189decfa9e2083e7aa4f031022821e744b4ffd5f1869bd4cab52b12b136ba2"


def peak(a):
    check(np.isfinite(a).all(), "Nonfinite quantity")
    return float(np.abs(a).max())


def loads(box):
    x, _, _ = ideal(box)
    r, _ = reflection(box)
    yield "free", 0.0, np.zeros_like(x)
    for name, raw in [
        ("even", x[1] - x[0]),
        ("odd", np.array([1.0, 0.0, 0.0]) if box[0] == "W" else np.array([1.0, -1.0, 0.0])),
    ]:
        u = raw / np.linalg.norm(raw)
        check(peak(r @ u - (1 if name == "even" else -1) * u) < 1e-14, "Bad direction")
        for val in LEVELS:
            f = np.zeros_like(x)
            f[1] = val * u
            f[0] = -f[1]
            yield name, val, f


def relax(start, side, types, external):
    x = start.copy()
    state = evaluate(x, side, types)
    trace = []
    for _ in range(18):
        _, bare, H = state
        grad = -(bare + external)
        residual = peak(grad)
        trace.append(residual)
        if residual < 1e-11:
            return x, trace
        p = linalg.solve(H[3:, 3:].toarray(), -grad[1:].ravel(), assume_a="pos")
        for trial in range(16):
            y = x.copy()
            y[1:] += 2.0**-trial * p.reshape(-1, 3)
            candidate = evaluate(y, side, types)
            if peak(candidate[1] + external) < residual:
                x, state = y, candidate
                break
        else:
            break
    check(peak(state[1] + external) < 1e-10, "No convergence")
    return x, trace


def generate(output):
    from engine.lammps_check import TABLE_SHA256, WHEEL, sample

    check(sha256((HERE / "PROTOCOL.md").read_bytes()).hexdigest() == PLAN, "Changed plan")
    output.mkdir(parents=True)
    meta = {"step": STEP, "lammps": WHEEL, "table": TABLE_SHA256, "sha256": {}}
    for box in BOXES:
        nominal, side, types = ideal(box)
        base = nominal
        coord, energies, forces, columns, iterations = [], [], [], [], []
        for name, val, external in loads(box):
            x, trace = relax(base, side, types, external)
            if not val:
                base = x.copy()
            energy, force, column = sample(x, side, types, STEP, [3])
            print(box, name, val, len(trace) - 1, trace[-1], flush=True)
            coord.append(x)
            energies.append(energy)
            forces.append(force)
            columns.append(column[:, 0])
            iterations.append(len(trace) - 1)
        p = output / (box + ".npz")
        np.savez_compressed(
            p, x=coord, energy=energies, force=forces, column=columns, iterations=iterations
        )
        meta["sha256"][box] = sha256(p.read_bytes()).hexdigest()
    (output / "manifest.json").write_text(json.dumps(meta, indent=2, allow_nan=False) + "\n")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("destination", type=Path)
    generate(p.parse_args().destination)
