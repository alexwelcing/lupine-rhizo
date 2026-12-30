"""Do the pseudopotentials get shear right? Ask an all-electron code the same question.

    python -m response.check_all_electron --home STAGE --out RESULTS [Al Cu ...]

Both codes strain the same crystal by the same amount on the same mesh with the same electronic
temperature, so mesh error cancels and what is left is the pseudopotential. The mesh is too coarse
for the constants themselves to be quoted; only the difference between the two columns means anything.
"""
from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import numpy as np

from .crystals import FCC, crystal
from .espresso import BOHR, Cores, EspressoSurface

HARTREE = 27.211386245988
RADIUS = dict(Al=2.4, Cu=2.2, Ag=2.45, Au=2.5, Pt=2.4, Pd=2.4, V=2.25, Nb=2.4, Mo=2.35, Ta=2.4, W=2.4, Pb=2.8)
CUTOFF = dict(Al=80, Cu=100, Ag=60, Au=80, Pt=80, Pd=100, V=80, Nb=80, Mo=60, Ta=60, W=60, Pb=60)
MESH, DEGAUSS_RY = 20, 0.01


def shapes(name, D):
    """The crystal at rest, and under the two volume-keeping shears of a cubic crystal."""
    rest = crystal(name)
    z = 1 / (1 - D * D)
    for label, f in (("rest", np.eye(3)), ("C'", np.diag([1 + D, 1 - D, z])),
                     ("C44", np.array([[1, D, 0], [D, 1, 0], [0, 0, z]]))):
        atoms = rest.copy()
        atoms.set_cell(np.asarray(rest.cell) @ f, scale_atoms=True)
        yield label, atoms


def elk(name, atoms, work: Path, species: str, threads: int, rgkmax: float) -> float:
    shutil.rmtree(work, ignore_errors=True)
    work.mkdir(parents=True)
    cell = "\n".join("  " + " ".join(f"{v / BOHR:.12f}" for v in row) for row in np.asarray(atoms.cell))
    (work / "elk.in").write_text(f"""tasks
  0

xctype
  20

avec
{cell}

sppath
  '{species}/'

atoms
  1                                 : nspecies
  '{name}.in'
  1                                 : natoms
  0.0 0.0 0.0  0.0 0.0 0.0

ngridk
  {MESH} {MESH} {MESH}

rmtall
  {RADIUS[name]}

rgkmax
  {rgkmax}

gmaxvr
  {2.12 * rgkmax:.2f}

lmaxapw
  10

lmaxo
  8

nempty
  8

stype
  3

swidth
  {DEGAUSS_RY / 2}

epspot
  1.e-7

epsengy
  1.e-7

maxscl
  100

""")
    env = dict(os.environ, OMP_NUM_THREADS=str(threads), OPENBLAS_NUM_THREADS="1")
    with (work / "out").open("w") as fh:
        subprocess.run(["elk-lapw"], cwd=work, env=env, stdout=fh, stderr=subprocess.STDOUT, timeout=10800)
    info = (work / "INFO.OUT").read_text()
    if "Convergence targets achieved" not in info:
        raise RuntimeError(f"Elk did not converge for {name}: {info[-300:]}")
    return float(re.findall(r"total energy\s*:\s*([-.0-9]+)", info)[-1]) * HARTREE


def main():
    p = argparse.ArgumentParser()
    p.add_argument("metals", nargs="*", default=sorted(RADIUS))
    p.add_argument("--home", type=Path, required=True)
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--species", default="/usr/share/elk-lapw/species")
    p.add_argument("--strain", type=float, default=0.02)
    p.add_argument("--rgkmax", type=float, default=8.5)
    p.add_argument("--ecut", type=float)
    p.add_argument("--cores", type=int, default=12)
    a = p.parse_args()
    a.out.mkdir(parents=True, exist_ok=True)
    cores = Cores(a.cores)

    def both(name):
        path = a.out / f"{name}.json"
        if path.is_file():
            return
        qe = EspressoSurface(a.home, a.out / "points", cores, xc="PBE", pseudo="sg15", ecut=a.ecut or CUTOFF[name],
                             grid=(MESH,) * 3, degauss=DEGAUSS_RY, smearing="fd", procs=4)
        energy = dict(espresso={}, elk={})
        for label, atoms in shapes(name, a.strain):
            energy["espresso"][label] = qe.one(atoms).energy
            cores.take(4)
            try:
                energy["elk"][label] = elk(name, atoms, a.out / "work" / f"{name}-{label.strip(chr(39))}", a.species, 4, a.rgkmax)
            finally:
                cores.give(4)
        volume = crystal(name).get_volume()
        c = {code: {k: (e[k] - e["rest"]) / (2 * a.strain**2 * volume) * 160.21766208 for k in ("C'", "C44")}
             for code, e in energy.items()}
        path.write_text(json.dumps(dict(material=name, structure="fcc" if name in FCC else "bcc", mesh=MESH,
                                        fermi_ry=DEGAUSS_RY, strain=a.strain, rgkmax=a.rgkmax, ecut=a.ecut or CUTOFF[name], energies_ev=energy, stiffness_gpa=c)))
        print("DONE", name, {k: {x: round(float(v), 1) for x, v in s.items()} for k, s in c.items()}, flush=True)

    with ThreadPoolExecutor(max(1, a.cores // 4)) as pool:
        for job in [pool.submit(both, m) for m in a.metals]:
            try:
                job.result()
            except Exception as ex:
                print("FAILED", repr(ex)[:400], flush=True)


if __name__ == "__main__":
    main()
