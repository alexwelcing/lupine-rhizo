"""Independent force and energy oracle. Requires the LAMMPS Python library."""

import hashlib
import io
import json
import subprocess
import sys
from pathlib import Path

import lammps
import numpy as np


def compare(exe):
    path = Path(lammps.__file__).parent / "share/lammps/potentials/BNC.tersoff"
    digest = hashlib.sha256(path.read_bytes()).hexdigest()
    if digest != "5504ddf4c442688a590f9f0a927c78d97f5c684dc99378fbb74a7b0ab81a04b4":
        raise RuntimeError("potential mismatch")
    cases = []
    rng = np.random.default_rng(19587)
    for nx, ny in [(8, 8), (32, 8), (32, 16), (64, 8)]:
        a = 2.504
        lx = nx * a
        ly = ny * a * np.sqrt(3) / 2
        for amp in [0.001, 0.1]:
            q = rng.uniform(-amp, amp, size=(2 * nx * ny, 3))
            out = subprocess.check_output(
                [
                    exe,
                    str(nx),
                    str(ny),
                    str(a),
                    "2",
                    "0.75",
                    "60",
                    "350",
                    "250",
                    "1",
                    "4000",
                    "0",
                    "0",
                ],
                input=" ".join(map(str, q.ravel())),
                text=True,
            )
            energy = float(out.splitlines()[0])
            force = np.loadtxt(io.StringIO(out), skiprows=1)
            lmp = lammps.lammps(cmdargs=["-screen", "none", "-log", "none"])
            lines = [
                "units metal",
                "boundary p p p",
                "atom_style atomic",
                "atom_modify map array sort 0 0.0",
                f"region b block 0 {lx} 0 {ly} 0 20 units box",
                "create_box 2 b",
                "mass 1 10.012937",
                "mass 2 14.0067",
            ]
            for k, (s, j, i) in enumerate(np.ndindex(2, ny, nx)):
                x, y, z = (
                    np.array(
                        [(i - 0.5 * j + 0.2) * a, (j + s * 2 / 3 + 0.1) * a * np.sqrt(3) / 2, 10]
                    )
                    + q[k]
                )
                lines.append(
                    f"create_atoms {s + 1} single {x % lx:.15f} {y % ly:.15f} {z:.15f} units box"
                )
            lines.extend(["pair_style tersoff", f'pair_coeff * * "{path}" B N', "run 0 post no"])
            lmp.commands_string("\n".join(lines))
            other = np.array(lmp.gather_atoms("f", 1, 3)).reshape(-1, 3).copy()
            delta = abs(float(lmp.get_thermo("pe")) - energy)
            err = float(abs(force - other).max())
            cases.append(
                {
                    "nx": nx,
                    "ny": ny,
                    "amp": amp,
                    "energy_total_delta_eV": delta,
                    "max_force_delta_eV_A": err,
                }
            )
            if not (err < 1.0e-8 and delta < 1.0e-7):
                raise ValueError(cases[-1])
            version = lmp.version()
            lmp.close()
    return {"lammps": version, "potential": digest, "checks": cases}


if __name__ == "__main__":
    print(json.dumps(compare(sys.argv[1]), indent=2))
