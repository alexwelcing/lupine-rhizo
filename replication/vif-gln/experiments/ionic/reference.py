"""Independent full Ewald evaluation with the pinned LAMMPS wheel."""

from ctypes import c_double, c_int
from pathlib import Path
import argparse
import numpy as np
from lammps import lammps
from split import SALT, FLUORITE, STEP, frame, fluorite, plan, need


def generate(target, local_only=False, transfer=False):
    need(not target.exists(), "Use a fresh path")
    box = FLUORITE if transfer else SALT
    x, q = fluorite() if transfer else frame()
    n = len(q)
    engine = lammps(cmdargs=["-log", "none", "-screen", "none"])
    lo, hi = -0.5, box.side - 0.5
    engine.commands_string(f"""units metal
atom_style charge
atom_modify sort 0 0.0
boundary p p p
region cube block {lo} {hi} {lo} {hi} {lo} {hi} units box
create_box 1 cube
mass 1 1
pair_style coul/long {box.cutoff}
pair_coeff * *
pair_modify table 0
kspace_style ewald 1.0e-11
kspace_modify gewald {box.alpha} kmax/ewald 16 16 16
neighbor 0.5 bin
neigh_modify every 1 delay 0 check yes
thermo_style custom step pe""")
    if local_only:
        engine.command("kspace_modify compute no")
    need(engine.extract_setting("world_size") == 1, "Use one MPI rank")
    engine.create_atoms(
        n, (c_int * n)(*range(1, n + 1)), (c_int * n)(*[1] * n), (c_double * x.size)(*x.ravel())
    )
    a = engine.numpy

    def order():
        return a.extract_atom("id")[:n].copy() - 1

    a.extract_atom("q")[:n] = q[order()]

    def force(z):
        a.extract_atom("x")[:n] = z[order()]
        engine.command("run 0 post no")
        f = np.empty_like(z)
        idx = order()
        need(engine.get_natoms() == n and np.array_equal(np.sort(idx), np.arange(n)), "Atom loss")
        need(q.sum() == 0 and np.array_equal(a.extract_atom("q")[:n], q[idx]), "Charge")
        f[idx] = a.extract_atom("f")[:n]
        return f

    one, route = plan(x, box)
    i, j = [s for s, c in route[0][1][:2]]
    need(not one[i, j], "Expected separated pair")

    def plus(sites):
        z = x.copy()
        z[sites, 0] += STEP
        return force(z)

    mixed = np.array([force(x), plus([i]), plus([j]), plus([i, j])])
    matrix = np.empty((x.size, x.size))
    for k in range(x.size):
        z = x.copy()
        z.flat[k] += STEP
        y = x.copy()
        y.flat[k] -= STEP
        matrix[:, k] = ((force(y) - force(z)) / (2 * STEP)).ravel()
        if k % 100 == 0:
            print(k, flush=True)
    engine.close()
    np.savez_compressed(target, reference=matrix, mixed=mixed, pair=[i, j])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--local", action="store_true")
    parser.add_argument("--transfer", action="store_true")
    args = parser.parse_args()
    generate(args.destination, args.local, args.transfer)
