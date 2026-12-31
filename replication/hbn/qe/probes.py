"""Finite-displacement PBE check in AA' bulk hBN and a vacuum-separated sheet."""

import hashlib
import json
import re
import subprocess
import sys
from pathlib import Path

HASHES = [
    "1b0f89b1ffb6f052ec5381784090285fc99124b4ff9f341374a5b004b306a3e5",
    "311bcb45ca5ad404fbab64e88d1bbe2e762c4582d841747fb9fbf4eb7f533e4a",
]
POTENTIALS = [f"{e}.n-rrkjus_psl.1.0.0.UPF" for e in "BN"]


def setup(sample, sublattice, step, mesh, a=2.504, cutoff=46, height=15.0):
    bulk = sample == "bulk"
    xyz = (
        [
            ("B", 1 / 3, 2 / 3, 1 / 4),
            ("B", 2 / 3, 1 / 3, 3 / 4),
            ("N", 2 / 3, 1 / 3, 1 / 4),
            ("N", 1 / 3, 2 / 3, 3 / 4),
        ]
        if bulk
        else [("B", 0, 0, 0.5), ("N", 1 / 3, 2 / 3, 0.5)]
    )
    atoms = []
    for e, x, y, z in xyz:
        dx = (step / a) * (1 if z <= 0.5 else -1) if e == sublattice else 0
        atoms.append(f"{e} {x + dx:.16f} {y:.16f} {z:.16f}")
    positions = "\n".join(atoms)
    return f"""&CONTROL
 calculation='scf', prefix='bn', pseudo_dir='../',outdir='./run',
 tstress=.true.,tprnfor=.true.,disk_io='none'
/
&SYSTEM
 ibrav=4, a={a}, c={6.66 if bulk else height}, nat={len(xyz)}, ntyp=2,
 ecutwfc={cutoff}, ecutrho={cutoff * 8}, occupations='fixed'
/
&ELECTRONS
 conv_thr=1.0d-12, mixing_beta=0.55
/
ATOMIC_SPECIES
B 10.81 {POTENTIALS[0]}
N 14.0067 {POTENTIALS[1]}
ATOMIC_POSITIONS crystal
{positions}
K_POINTS automatic
{mesh} {mesh} {mesh // 2 if bulk else 1} 0 0 0
"""


def run(args, exe):
    for name, digest in zip(POTENTIALS, HASHES, strict=True):
        assert hashlib.sha256(Path("..", name).read_bytes()).hexdigest() == digest
    inp = setup(*args)
    Path("pw.in").write_text(inp)
    p = subprocess.run([exe, "-in", "pw.in"], stdout=subprocess.PIPE, check=True, text=True)
    s = p.stdout
    Path("pw.out").write_text(s)
    if "JOB DONE" not in s or "convergence has been achieved" not in s:
        raise ValueError("SCF failed")
    forces = [
        list(map(float, line.split("=")[-1].split()))
        for line in s.splitlines()
        if re.search(r"atom\s+\d+\s+type\s+\d+\s+force =", line)
    ]
    if len(forces) != (4 if args[0] == "bulk" else 2):
        raise ValueError("force records")
    return {
        "args": args,
        "input_hash": hashlib.sha256(inp.encode()).hexdigest(),
        "version": re.search(r"Program PWSCF\s+v.(\S+)", s)[1],
        "force_Ry_bohr": forces,
        "energy_Ry": float(re.search(r"!\s+total energy\s+=\s+(\S+)", s)[1]),
        "kpoints": int(re.search(r"number of k points=\s+(\d+)", s)[1]),
    }


def cases(group):
    if group == "bulk":
        return [["bulk", e, h, m] for m, h in [(8, 0.005), (12, 0.005), (8, 0.0025)] for e in "BN"]
    if group == "sheet":
        return [
            ["sheet", "B", h, m, a, c, d]
            for h, m, a, c, d in [
                (0.005, 8, 2.504, 46, 15),
                (0.005, 12, 2.504, 46, 15),
                (0.0025, 12, 2.504, 46, 15),
                (0.005, 12, 2.504, 56, 15),
                (0.005, 12, 2.504, 46, 20),
                (0.005, 12, 2.48963360527, 46, 15),
                (0.005, 12, 2.514, 46, 15),
            ]
        ]
    raise ValueError("group")


if __name__ == "__main__":
    for i, args in enumerate(cases(sys.argv[1])):
        path = Path(f"point{i}.json")
        if path.exists():
            continue
        result = run(args, sys.argv[2])
        print(result, flush=True)
        path.write_text(json.dumps(result, indent=2) + "\n")
