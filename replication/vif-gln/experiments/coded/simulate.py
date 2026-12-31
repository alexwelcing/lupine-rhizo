"""Regenerate paired force experiments with the LAMMPS Python wheel."""

from pathlib import Path
import argparse
import importlib.metadata
import json
import hashlib
import platform
import time

import numpy as np
from coding import CASES, METHODS, STEP, run, frame, need, walsh, cost

HERE = Path(__file__).resolve().parent
MODELS = json.loads((HERE / "models.json").read_text())


def digest(x):
    return hashlib.sha256(np.ascontiguousarray(x, dtype="<f8").tobytes()).hexdigest()


def potential(root, case):
    need(case in CASES, "Model outside tested local family")
    import lammps

    symbol = case[:2]
    spec = MODELS[symbol]
    base = (
        Path(lammps.__file__).parent / "share/lammps/potentials" if symbol == "Si" else Path(root)
    )
    path = (base / spec["file"]).resolve()
    need(hashlib.sha256(path.read_bytes()).hexdigest() == spec["sha256"], "Unexpected potential")
    need(not any(c in str(path) for c in '\r\n"$'), "Unsupported path")
    rc = CASES[case][-1]
    if symbol != "Si":
        need(float(path.read_text().splitlines()[4].split()[-1]) == rc, "Table cutoff")
    else:
        need(rc == 2.0951 * 1.8, "SW cutoff")
    return path, symbol, spec["mass"], ("sw" if symbol == "Si" else "eam/alloy")


class Cell:
    def __init__(self, root, case, sites):
        from ctypes import c_double, c_int
        from lammps import lammps

        path, name, mass, style = potential(root, case)
        n, a, _, self.rc = CASES[case]
        self.lmp = lammps(cmdargs=["-log", "none", "-screen", "none"])
        lmp = self.lmp
        lo, hi = -0.125 * a, (n - 0.125) * a
        lmp.commands_string(f"""units metal
atom_style atomic
atom_modify sort 0 0.0
boundary p p p
region cube block {lo} {hi} {lo} {hi} {lo} {hi} units box
create_box 1 cube
mass 1 {mass}
pair_style {style}
pair_coeff * * "{path}" {name}
neighbor 0.3 bin
neigh_modify every 1 delay 0 check yes
thermo_style custom step pe
thermo_modify norm no""")
        if lmp.extract_setting("world_size") != 1:
            raise ValueError("Use one rank")
        k = len(sites)
        lmp.create_atoms(
            k,
            (c_int * k)(*range(1, k + 1)),
            (c_int * k)(*[1] * k),
            (c_double * (3 * k))(*sites.ravel()),
        )
        self.calls = 0
        self.side = n * a
        self.lo = lo

    def force(self, x):
        if not np.isfinite(x).all():
            raise ValueError("Invalid coordinates")
        a = self.lmp.numpy
        order = a.extract_atom("id")[: len(x)].copy() - 1
        a.extract_atom("x")[: len(x)] = (x[order] - self.lo) % self.side + self.lo
        self.lmp.command("run 0 post no")
        self.calls += 1
        force = np.empty_like(x)
        if self.lmp.get_natoms() != len(x):
            raise ArithmeticError("Lost atom")
        force[a.extract_atom("id")[: len(x)] - 1] = a.extract_atom("f")[: len(x)]
        return force

    def close(self):
        self.lmp.close()


def measure(root, case, x, method):
    cell = Cell(root, case, x)
    try:
        cell.force(x)
        wall = time.perf_counter()
        cpu = time.process_time()
        h, route = run(cell, x, method)
        cpu = time.process_time() - cpu
        wall = time.perf_counter() - wall
        need(cost(route) == cell.calls - 1, "Mismatched evaluations")
        need(np.isfinite(h).all(), "Nonfinite Hessian")
        return (
            h,
            route,
            dict(method=method, calls=cell.calls - 1, wall=wall, cpu=cpu, sha256=digest(h)),
        )
    finally:
        cell.close()


def witness(root, case, x, route, out):
    # Keep all raw force vectors from a largest group plus a direct check of each site.
    cell = Cell(root, case, x)
    key = max(range(len(route)), key=lambda k: len(route[k][1]))
    rows, batch = route[key]
    sites, codes = np.asarray(batch).T

    def moved(idx, sgn):
        z = x.copy()
        z[idx, 0] += STEP * sgn
        return cell.force(z)

    try:
        f = cell.force(x)
        coded = np.array([moved(sites, s) for s in walsh(rows)[:, codes]])
        individual = np.array([[moved(i, s) for s in (1, -1)] for i in sites])
        np.savez_compressed(
            out / (case + ".npz"), index=key, initial=f, combined=coded, singles=individual
        )
    finally:
        cell.close()


def main(root, out):
    out.mkdir(parents=True)
    rng = np.random.default_rng(27630)
    results = dict(
        engine={name: importlib.metadata.version(name) for name in ("numpy", "scipy", "lammps")},
        python=platform.python_version(),
        cases={},
    )
    for case in CASES:
        x, side, rc = frame(case)
        trials = []
        routes = {}
        for r in range(5 if case == "Cu5" else 1):
            order = rng.permutation(METHODS).tolist()
            values = {}
            measures = []
            for m in order:
                h, route, row = measure(root, case, x, m)
                values[m] = h
                if m not in routes:
                    routes[m] = route
                need(routes[m] == route, "Plan changed between repeats")
                measures.append(row)
                print(case, r + 1, m, row["calls"], round(row["wall"], 4), flush=True)
            for row in measures:
                delta = np.abs(values[row["method"]] - values["direct"])
                row.update(
                    max_abs=float(delta.max()),
                    rms=float(np.sqrt((delta**2).mean())),
                    entries=int(delta.size),
                    worst=list(map(int, np.unravel_index(delta.argmax(), delta.shape))),
                )
                if r == 0:
                    np.save(out / (case + "-" + row["method"] + ".npy"), delta.max(axis=0))
            trials.append(measures)
        np.savez_compressed(
            out / (case + "-errors.npz"),
            **{m: np.load(out / (case + "-" + m + ".npy")) for m in METHODS},
        )
        for m in METHODS:
            (out / (case + "-" + m + ".npy")).unlink()
        witness(root, case, x, routes["coded"], out)
        results["cases"][case] = dict(
            atoms=len(x), side=side, cutoff=rc, frame=digest(x), trials=trials, routes=routes
        )
        (out / "observations.json").write_text(
            json.dumps(results, separators=(",", ":"), allow_nan=False) + "\n"
        )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tables", type=Path)
    parser.add_argument("destination", type=Path)
    args = parser.parse_args()
    main(args.tables, args.destination)
