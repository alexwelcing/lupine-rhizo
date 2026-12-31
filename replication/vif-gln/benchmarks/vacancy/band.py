"""Independent climbing-image band. The band receives only the two endpoints."""

import argparse
import json
from pathlib import Path
import numpy as np
from scipy.spatial import cKDTree
from ase import Atoms
from ase.calculators.calculator import Calculator, all_changes
from ase.mep import NEB
from ase.optimize import FIRE
from model import Cell, lattice


class Energy(Calculator):
    implemented_properties = ["energy", "forces"]

    def __init__(self, cell):
        super().__init__()
        self.cell = cell

    def calculate(self, atoms=None, properties=("energy", "forces"), system_changes=all_changes):
        super().calculate(atoms, properties, system_changes)
        e, f = self.cell.score(self.atoms.positions)
        self.results = dict(energy=e, forces=f)


def band(root, states, name):
    case = json.loads((states / f"{name}.json").read_text())
    n, el, a = case["n"], case["symbol"], case["a"]
    with np.load(states / f"{name}.npz") as z:
        x = z["x"]
    ideal = lattice(n, a)[1:]
    final = ideal.copy()
    final[0] = 0
    mapped = (ideal[0] - final) % (n * a)
    d, p = cKDTree(ideal, boxsize=n * a).query(mapped)
    if max(d) > 1e-8 or len(np.unique(p)) != len(x):
        raise ValueError("Inversion mapping")
    end = final - (x - ideal)[p]
    cell = Cell(root, el, n, x)
    images = []
    for t in np.linspace(0, 1, 7) ** 1.1:
        image = Atoms(
            [el] * len(x), positions=(1 - t) * x + t * end, cell=np.eye(3) * n * a, pbc=True
        )
        image.calc = Energy(cell)
        images.append(image)
    neb = NEB(images, climb=True, method="improvedtangent", k=0.1, parallel=False)
    dyn = FIRE(neb, logfile=None)
    ok = dyn.run(fmax=5e-4, steps=900)
    residual = float(np.linalg.norm(neb.get_forces(), axis=1).max())
    energies = np.asarray([i.get_potential_energy() for i in images])
    at = int(energies.argmax())
    raw = float(np.linalg.norm(images[at].get_forces(), axis=1).max())
    with np.load(states / f"{name}.npz") as z:
        delta = images[at].positions - z["y"]
    diff = float(np.linalg.norm(delta - delta.mean(axis=0), axis=1).max())
    record = dict(
        converged=bool(ok),
        iterations=int(dyn.nsteps),
        calls=int(cell.calls),
        raw_peak_force=raw,
        band_force=residual,
        peak=at,
        relative_ev=(energies - energies[0]).tolist(),
        max_site_shift_A=diff,
    )
    cell.close()
    return record


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("root", type=Path)
    cli.add_argument("states", type=Path)
    cli.add_argument("output", type=Path)
    args = cli.parse_args()
    if args.output.exists():
        raise FileExistsError(str(args.output))
    results = {}
    for label in ("Cu4", "Cu8", "Al4", "Ni4"):
        results[label] = band(args.root, args.states, label)
        print(label, results[label], flush=True)
    args.output.write_text(json.dumps(results, indent=2) + "\n")
