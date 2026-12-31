"""Independent classical force records. Only needed for a fresh simulation."""

import argparse
import hashlib
from pathlib import Path

import lammps
import numpy as np


def simulate(model, n, h, a):
    fname = {"tersoff": "BNC.tersoff", "extep": "BN.extep"}[model]
    path = Path(lammps.__file__).parent / "share" / "lammps" / "potentials" / fname
    lmp = lammps.lammps(cmdargs=["-log", "none", "-screen", "none"])
    s = n * a
    u = np.sqrt(3) / 2
    lmp.commands_string(f"""
units metal
boundary p p p
atom_style atomic
atom_modify map array sort 0 0.0
region box prism 0 {s} 0 {s * u} 0 20 {-s / 2} 0 0 units box
create_box 2 box
mass 1 10.81
mass 2 14.0067
""")
    for sub in range(2):
        for i in range(n):
            for j in range(n):
                x = i + 0.07 + sub / 3
                y = j + 0.07 + sub * 2 / 3
                lmp.command(
                    f"create_atoms {1 + sub} single {(x - y / 2) * a} {a * u * y} 10 units box"
                )
    lmp.commands_string(f"""
pair_style {model}
pair_coeff * * "{path}" B N
neighbor 0.5 bin
neigh_modify every 1 check no
run 0 post no
""")
    count = 2 * n * n
    if lmp.get_natoms() != count:
        raise ValueError("atom count")

    def gather(name):
        return np.array(lmp.gather_atoms(name, 1, 3)).reshape(count, 3).copy()

    x = gather("x")
    f0 = gather("f")
    stress = lmp.get_thermo("pxx")
    samples = []
    # Compute all columns for n=4. Larger checks use one site per sublattice.
    ids = range(count) if n == 4 else [0, n * n]
    for site in ids:
        for axis in [0, 1]:
            for sign in [1, -1]:
                field = "xy"[axis]
                lmp.command(f"set atom {site + 1} {field} {x[site, axis] + sign * h:.16f}")
                lmp.command("run 0 post no")
                samples.append(gather("f"))
                lmp.command(f"set atom {site + 1} {field} {x[site, axis]:.16f}")
    version = lmp.version()
    lmp.close()
    return {
        "x": x,
        "forces": np.array(samples),
        "a": a,
        "h": h,
        "n": n,
        "base": f0,
        "pxx_bar": stress,
        "version": version,
        "potential": hashlib.sha256(path.read_bytes()).hexdigest(),
        "model": model,
    }


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("output", type=Path)
    p.add_argument("model", choices=["tersoff", "extep"])
    args = p.parse_args()
    args.output.mkdir(exist_ok=True)
    for tag, n, h in [("", 4, 0.001), ("_half", 4, 0.0005), ("_8", 8, 0.001), ("_12", 12, 0.001)]:
        records = simulate(args.model, n, h, 2.504)
        print(args.model, tag, records["version"], records["pxx_bar"], abs(records["base"]).max())
        with (args.output / f"{args.model}{tag}.npz").open("xb") as f:
            np.savez_compressed(f, **records)
