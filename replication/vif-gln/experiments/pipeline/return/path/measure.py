"""Release the Cu7 migrating atom in both directions without a symmetry constraint."""

import argparse
from hashlib import sha256
from importlib.metadata import version
import json
from pathlib import Path
import sys

import numpy as np

from verify import (
    A,
    COUNT,
    DIGEST,
    GTOL,
    HERE,
    MASS,
    N,
    STATES,
    STEP,
    UNIT,
    require,
    targets,
)


def measure(root, source, folder, benchmark):
    sys.path.insert(0, str(benchmark))
    from model import Cell, DATA
    from scipy.optimize import minimize

    require(
        DATA["Cu"][:2] == (A, MASS) and DATA["Cu"][3] == DIGEST, "Wrong copper model"
    )
    with np.load(source, allow_pickle=False) as archive:
        x, y = archive["x"], archive["y"]
    require(x.shape == y.shape == (COUNT, 3), "Wrong cell size")
    targets(x, y)
    folder.mkdir(parents=True)
    meta = dict(
        states=list(STATES),
        a_A=A,
        n=N,
        mass_u=MASS,
        atoms=COUNT,
        step_A=STEP,
        gtol=GTOL,
        potential_sha256=DIGEST,
        software={k: version(k) for k in ("lammps", "scipy", "numpy")},
        relaxations={},
    )
    observations = []

    def record(cell, z):
        e, f = cell.score(z)
        observations.append((z.copy(), f.copy(), e))

    cell = Cell(root, "Cu", N, x)
    try:
        record(cell, x)
        record(cell, y)
        for name, sgn in (("plus", 1), ("minus", -1)):
            initial = y.copy()
            initial[0] += sgn * STEP * UNIT
            record(cell, initial)

            def objective(vector):
                energy, f = cell.score(vector.reshape((-1, 3)))
                return energy, -f.ravel()

            start = cell.calls
            result = minimize(
                objective,
                initial.ravel(),
                method="L-BFGS-B",
                jac=True,
                options=dict(ftol=0.0, gtol=GTOL, maxiter=500, maxls=50, maxcor=20),
            )
            record(cell, result.x.reshape((-1, 3)))
            meta["relaxations"][name] = dict(
                success=bool(result.success),
                stop=str(result.message),
                iterations=int(result.nit),
                calls=cell.calls - start,
            )
    finally:
        cell.close()
    record_path = folder / "measurements.npz"
    pos, f, e = zip(*observations, strict=True)
    np.savez_compressed(record_path, positions=pos, forces=f, energies=e)
    meta["sha256"] = sha256(record_path.read_bytes()).hexdigest()
    (folder / "run.json").write_text(json.dumps(meta, indent=2, allow_nan=False) + "\n")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("tables", type=Path)
    p.add_argument("source", type=Path)
    p.add_argument("folder", type=Path)
    p.add_argument(
        "--benchmark", type=Path, default=HERE.parents[3] / "benchmarks" / "vacancy"
    )
    args = p.parse_args()
    measure(args.tables, args.source, args.folder, args.benchmark)
