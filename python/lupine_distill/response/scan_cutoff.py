"""How high the plane-wave cutoff must go: pressure at a fixed cell for each element and functional.

A finite basis pushes on the cell, so the pressure left at a cutoff, compared with the highest
cutoff tried, is the basis error that would leak into the stiffness.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import numpy as np

from .crystals import METALS, crystal
from .espresso import Cores, EspressoSurface, grid_for

p = argparse.ArgumentParser()
p.add_argument("--home", type=Path, required=True)
p.add_argument("--out", type=Path, required=True)
p.add_argument("--cores", type=int, required=True)
p.add_argument("--cutoffs", type=int, nargs="+", default=[60, 80, 100, 120, 150, 190])
a = p.parse_args()
cores = Cores(a.cores)


def one(job):
    name, xc, pseudo = job
    atoms = crystal(name)
    row = []
    for e in a.cutoffs:
        try:
            s = EspressoSurface(a.home, a.out / "points", cores, xc=xc, pseudo=pseudo, ecut=e,
                                grid=grid_for(atoms, 0.45), degauss=0.02, procs=2)
            row.append(np.trace(s.one(atoms).stress) / 3)
        except Exception as ex:
            row.append(float("nan"))
            print("FAILED", job, e, str(ex)[-200:].replace("\n", " "), flush=True)
    print(f"{name:4s}{xc:7s}{pseudo:5s}", " ".join(f"{e}:{v - row[-1]:.2f}" for e, v in zip(a.cutoffs, row)), flush=True)


jobs = [(m, x, q) for m in METALS + ["Ti", "Si", "MgO"] for x, q in (("PBE", "sg15"), ("r2SCAN", "sg15"), ("PBE", "dojo"))]
with ThreadPoolExecutor(24) as pool:
    list(pool.map(one, jobs))
print("FINISHED")
