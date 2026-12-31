"""Fixed-box LAMMPS evaluations for periodic vacancy migration."""

import hashlib
import json
from pathlib import Path
import numpy as np
from scipy.optimize import minimize
from lammps import lammps

DATA = {
    k: (r["a"], r["mass"], r["file"], r["sha256"])
    for k, r in json.loads(Path(__file__).with_name("models.json").read_text()).items()
}


def lattice(n, a):
    # Coordinates in integer half-lattice units. Site 0 is removed, site 1 migrates.
    q = np.indices((2 * n,) * 3).reshape(3, -1).T
    q = q[q.sum(axis=1) % 2 == 0]
    j = np.where((q == [1, 1, 0]).all(axis=1))[0].item()
    q[[1, j]] = q[[j, 1]]
    return q * (a / 2)


class Cell:
    def __init__(self, root, name, n, sites):
        from ctypes import c_double, c_int

        a, mass, rel, digest = DATA[name]
        path = (Path(root) / rel).resolve()
        if hashlib.sha256(path.read_bytes()).hexdigest() != digest:
            raise ValueError(f"Unexpected potential for {name}")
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
pair_style eam/alloy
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
        self.ids = np.arange(1, k + 1)
        self.side = n * a
        self.lo = lo

    def score(self, x):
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
        return float(self.lmp.get_thermo("pe")), force

    def close(self):
        self.lmp.close()


def relax(cell, start, tol=1e-7, ops=None):
    from symmetry import invariant

    before = cell.calls

    def objective(y):
        energy, f = cell.score(y.reshape(-1, 3))
        return energy, -(invariant(f, ops) if ops is not None else f).ravel()

    result = minimize(
        objective,
        start.ravel(),
        method="L-BFGS-B",
        jac=True,
        options=dict(ftol=0.0, gtol=tol, maxiter=500, maxls=50, maxcor=20),
    )
    x = result.x.reshape(-1, 3)
    if ops is not None:
        x = start + invariant(x - start, ops)
    e, f = cell.score(x)
    return x, dict(
        energy_ev=e,
        force_max=float(np.linalg.norm(f, axis=1).max()),
        calls=cell.calls - before,
        stop=str(result.message),
    )
