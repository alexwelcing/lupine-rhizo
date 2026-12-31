"""Compare analytical GaN energies, forces and entire raw Hessians with LAMMPS."""

import argparse
import json
from hashlib import sha256
from pathlib import Path

import numpy as np
from scipy.sparse import issparse

from generate import HERE, STEP, TABLE_SHA256, WHEEL, check, subset


def maximum(v):
    check(np.isfinite(v).all(), "Nonfinite discrepancy")
    return float(np.max(np.abs(v)))


def replay(directory):
    from material import evaluate

    meta = json.loads((directory / "manifest.json").read_text())
    check(meta["lammps"] == WHEEL and meta["table_sha256"] == TABLE_SHA256, "Reference model")
    obs = {}
    ncalls = 0
    nc = 0
    elements = 0
    for name, (x, side, types) in subset():
        path = directory / name
        check(sha256(path.read_bytes()).hexdigest() == meta["sha256"][name], "Record digest")
        d = 3 * len(x)
        with np.load(path, allow_pickle=False) as z:
            for key, expected in (
                ("x", x),
                ("side", side),
                ("types", types),
                ("columns", np.arange(d)),
                ("step", STEP),
            ):
                check(np.array_equal(z[key], expected), "Input mismatch in " + name)
            eref, fref, href = z["energy"], z["force"], z["hessian"]
        check(
            eref.ndim == 0 and fref.shape == (len(x), 3) and href.shape == (d, d), "Reference sizes"
        )
        energy, force, h = evaluate(x, side, types)
        check(
            np.ndim(energy) == 0
            and force.shape == fref.shape
            and issparse(h)
            and h.shape == href.shape,
            "Analytical sizes",
        )
        delta = h.toarray() - href
        peak = maximum(delta)
        bad = np.unravel_index(np.abs(delta).argmax(), delta.shape)
        obs[name[:-4]] = {
            "energy": maximum(energy - eref),
            "force": maximum(force - fref),
            "curvature": peak,
            "largest_at": [int(b) for b in bad],
            "raw_asymmetry": maximum(href - href.T),
        }
        nc += d
        elements += d * d
        ncalls += 1 + 2 * d
    check(len(obs) == len(meta["sha256"]) == 20 and nc == 15480, "Incomplete validation set")
    limits = {"energy": 1e-7, "force": 1e-8, "curvature": 1e-5}
    maxima = {key: max(r[key] for r in obs.values()) for key in limits}
    eligible = all(maxima[key] < limit for key, limit in limits.items())
    return {
        "passed": True,
        "criteria_met": eligible,
        "frames": len(obs),
        "columns": nc,
        "entries": elements,
        "force_evaluations": ncalls,
        "step": STEP,
        "limits": limits,
        "maxima": maxima,
        "records": obs,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path, nargs="?", default=HERE / "data")
    print(json.dumps(replay(parser.parse_args().directory), indent=2, allow_nan=False))
