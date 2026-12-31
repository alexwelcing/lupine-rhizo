"""Obtain independent GaN force and curvature records from the LAMMPS wheel."""

import argparse
from hashlib import sha256
from importlib.metadata import version
from pathlib import Path

import numpy as np

WHEEL = "2025.7.22.4.0"
TABLE_SHA256 = "d8319a826216f562e653696ab08aece9072c35429f6e2ec138ec34d6e27dccd3"


def check(ok, message):
    if not ok:
        raise ValueError(message)


def potential():
    import lammps

    check(version("lammps") == WHEEL, "Use the pinned LAMMPS wheel")
    path = Path(lammps.__file__).resolve().parent / "share/lammps/potentials/GaN.tersoff"
    check(sha256(path.read_bytes()).hexdigest() == TABLE_SHA256, "GaN.tersoff mismatch")
    check(not any(c in str(path) for c in '\r\n"$'), "Unsupported potential path")
    return path


def sample(x, side, types, step, columns):
    """Return total energy, forces, and unsymmetrized Cartesian Hessian columns.

    Orthorhombic periodic box, Cartesian coordinates in angstrom, metal units.
    Input type 1 is Ga, type 2 is N. Column 3*i+d displaces atom i along axis d.
    No relaxation, projection, symmetry transport, or force compression is used.
    """
    x = np.asarray(x, dtype=float)
    side = np.asarray(side, dtype=float)
    types = np.asarray(types)
    columns = np.asarray(list(columns))
    step = float(step)
    check(x.ndim == 2 and x.shape[1] == 3 and len(x) and np.isfinite(x).all(), "Sites")
    n = len(x)
    check(side.shape == (3,) and np.isfinite(side).all() and (side > 0).all(), "Box")
    check(types.shape == (n,) and np.isin(types, [1, 2]).all(), "Species")
    check(np.isfinite(step) and 0 < step < min(side) / 2, "Invalid displacement")
    check(
        columns.ndim == 1
        and np.issubdtype(columns.dtype, np.integer)
        and len(columns) == len(np.unique(columns))
        and np.all((columns >= 0) & (columns < x.size)),
        "Provide distinct, zero-based Cartesian column indices",
    )
    path = potential()
    from lammps import lammps

    def wrap(y):
        out = y % side
        # A tiny negative coordinate can round to exactly the upper face.
        return np.where(out == side, 0.0, out)

    x = wrap(x)
    engine = lammps(cmdargs=["-log", "none", "-screen", "none"])
    try:
        check(engine.extract_setting("world_size") == 1, "Use one rank")
        bounds = " ".join(f"0 {d:.17g}" for d in side)
        engine.commands_string(f"""units metal
atom_style atomic
atom_modify sort 0 0.0
boundary p p p
region cell block {bounds} units box
create_box 2 cell
mass 1 69.723
mass 2 14.007
pair_style tersoff
pair_coeff * * "{path}" Ga N
neighbor 0.3 bin
neigh_modify every 1 delay 0 check no
thermo_style custom step pe
thermo_modify norm no""")
        count = engine.create_atoms(n, range(1, n + 1), types.astype(int), x.ravel())
        check(count == n, "Atom creation failed")
        arrays = engine.numpy
        index = np.arange(n)

        def order():
            ids = arrays.extract_atom("id")[:n].copy() - 1
            check(engine.get_natoms() == n and np.array_equal(np.sort(ids), index), "Atom IDs")
            check(np.array_equal(arrays.extract_atom("type")[:n], types[ids]), "Type mapping")
            return ids

        def force(y):
            arrays.extract_atom("x")[:n] = wrap(y)[order()]
            engine.command("run 0 post no")
            f = np.empty_like(x)
            f[order()] = arrays.extract_atom("f")[:n]
            check(np.isfinite(f).all(), "Nonfinite force")
            return f

        f0 = force(x)
        energy = float(engine.get_thermo("pe"))
        check(np.isfinite(energy), "Nonfinite energy")
        h = np.empty((x.size, len(columns)))
        for k, j in enumerate(columns):
            plus = x.copy()
            minus = x.copy()
            plus.flat[j] += step
            minus.flat[j] -= step
            check(minus.flat[j] < x.flat[j] < plus.flat[j], "Unresolved displacement")
            h[:, k] = ((force(minus) - force(plus)) / (2 * step)).ravel()
        check(np.isfinite(h).all(), "Nonfinite curvature")
        return energy, f0, h
    finally:
        engine.close()


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("frame", type=Path, help="NPZ containing x, side, types, step, columns")
    p.add_argument("destination", type=Path)
    args = p.parse_args()
    with np.load(args.frame, allow_pickle=False) as z:
        inputs = {k: z[k] for k in ("x", "side", "types", "step", "columns")}
    e, f, h = sample(**inputs)
    with args.destination.open("xb") as out:
        np.savez_compressed(
            out, **inputs, energy=e, force=f, hessian=h, lammps=WHEEL, table_sha256=TABLE_SHA256
        )
