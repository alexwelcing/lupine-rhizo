"""Optional fresh EAM run. Requires ASE and the pinned LAMMPS build and tables."""

import argparse
import csv
import hashlib
import json
from pathlib import Path

import ase
import lammps
import numpy as np
from ase import Atoms, units
from ase.build import make_supercell
from ase.calculators.lammpslib import LAMMPSlib
from spectral import hermitian

HERE = Path(__file__).resolve().parent
INPUTS = json.loads((HERE / "structures.json").read_text())
TABLES = Path(lammps.__file__).resolve().parent / "share/lammps/potentials"
SCALE = (1000 * units.fs / (2 * np.pi)) ** 2
AGNI = "first-B1-AgNi-random"


def calculator(case):
    pair = case.split("-")[2]
    syms = [pair[:2], pair[2:]]
    return LAMMPSlib(
        lmpcmds=["pair_style eam"]
        + [f'pair_coeff {i} {i} "{TABLES / (s + "_u3.eam")}"' for i, s in enumerate(syms, 1)],
        atom_types={s: i for i, s in enumerate(syms, 1)},
        keep_alive=True,
        log_file=None,
    )


def geometry(p, basis):
    x = make_supercell(p, basis, wrap=False, order="cell-major")
    tr = np.rint((x.positions[:: len(p)] - p.positions[0]) @ np.linalg.inv(p.cell.array)).astype(
        int
    )
    np.testing.assert_allclose(
        x.positions.reshape(len(tr), -1, 3) - p.positions,
        np.broadcast_to((tr @ p.cell.array)[:, None, :], (len(tr), len(p), 3)),
        rtol=0,
        atol=1e-8,
    )
    return x, tr


def forces(p, x, case, h):
    c = calculator(case)
    x.calc = c
    ref = x.positions.copy()
    n = 3 * len(p)
    phi = np.empty((len(x) // len(p), n, n))
    try:
        peak = np.max(np.linalg.norm(x.get_forces(), axis=1))
        if not np.isfinite(peak) or peak > 5.1e-5:
            raise ValueError(f"{case} peak force {peak} outside protocol")
        for j in range(n):
            step = np.zeros_like(ref)
            step.flat[j] = h
            x.positions[:] = ref + step
            plus = x.get_forces()
            x.positions[:] = ref - step
            minus = x.get_forces()
            phi[..., j] = ((minus - plus) / (2 * h)).reshape(-1, n)
    finally:
        c.clean()
    roots = np.sqrt(np.repeat(p.get_masses(), 3))
    phi *= SCALE / np.outer(roots, roots)
    return {"phi": phi, "peak": peak, "step": h}


def energy_pairs(p, dest):
    """Independent total energies for the two weak directions and a positive control."""
    cell = json.loads((HERE / "results/cell.json").read_text())
    x, tr = geometry(p, np.array(cell["matrix"]))
    ref = x.positions.copy()
    phase = np.exp((2j * np.pi / 8) * (tr @ np.array([3, 2, 6])))
    with np.load(dest / f"{AGNI}_8_1.npz") as saved:
        d = np.fft.fftn(saved["phi"], axes=(0, 1, 2))[3, 2, 6]
    eig, vec = np.linalg.eigh(hermitian(d)[0])
    c = calculator(AGNI)
    x.calc = c
    records = []
    try:
        base = x.get_potential_energy()
        for k in range(3):
            w = vec[:, k].reshape(-1, 3) / np.sqrt(p.get_masses())[:, None]
            mode = (phase[:, None, None] * w).reshape(-1, 3)
            for quadrature, disp in [("cos", mode.real), ("sin", mode.imag)]:
                u = disp / np.linalg.norm(disp, axis=1).max()
                mass_norm = (np.sum(u * u, axis=1) * x.get_masses()).sum()
                for h in (0.01, 0.005):
                    x.positions[:] = ref + h * u
                    plus = x.get_potential_energy()
                    x.positions[:] = ref - h * u
                    minus = x.get_potential_energy()
                    curvature = (plus + minus - 2 * base) / (h**2 * mass_norm) * SCALE
                    records.append(
                        {
                            "branch": k + 1,
                            "quadrature": quadrature,
                            "peak_A": h,
                            "mass_norm_amu": mass_norm,
                            "base_eV": base,
                            "plus_minus_base_eV": plus - base,
                            "minus_minus_base_eV": minus - base,
                            "mean_delta_meV_per_atom": 500 * (plus + minus - 2 * base) / len(x),
                            "predicted_THz2": eig[k],
                            "energy_THz2": curvature,
                            "delta_THz2": curvature - eig[k],
                        }
                    )
    finally:
        c.clean()
    with (dest / "curvature.csv").open("x", newline="") as f:
        writer = csv.DictWriter(f, fieldnames=records[0].keys(), lineterminator="\n")
        writer.writeheader()
        writer.writerows(records)


def generate(dest):
    if ase.__version__ != "3.30.0" or lammps.__version__ != 20250722:
        raise ValueError("Use the versions in requirements-forces.txt")
    for name, digest in INPUTS["tables"].items():
        if hashlib.sha256((TABLES / name).read_bytes()).hexdigest() != digest:
            raise ValueError("Unexpected Foiles table " + name)
    dest.mkdir(parents=True, exist_ok=False)
    targets = json.loads((HERE / "results/target.json").read_text())
    # Only the integer basis is reused. No model outputs enter force calculations.
    bases = {x["q"][0]: np.array(x["cell"]) for x in targets}
    bases["rect"] = np.diag([68, 4, 4])
    for case, record in INPUTS["structures"].items():
        p = Atoms(
            record["symbols"],
            positions=record["positions"],
            cell=record["cell"],
            pbc=True,
        )
        n = 3 * len(p)
        for i, h in enumerate((0.00025, 0.000125)):
            print(f"{case}, step {h} Å", flush=True)
            for m in [8, 16] if case.startswith("first-") else [8]:
                data = forces(p, p.repeat(m), case, h)
                data["phi"] = data["phi"].reshape(m, m, m, n, n)
                np.savez_compressed(dest / f"{case}_{m}_{i}.npz", **data)
            if case == AGNI:
                data = forces(p, p.repeat((64, 4, 4)), case, h)
                data["phi"] = data["phi"].reshape(64, 4, 4, n, n)
                np.savez_compressed(dest / f"line64-{i}.npz", **data)
                for tag, basis in bases.items():
                    x, tr = geometry(p, basis)
                    np.savez_compressed(
                        dest / f"target-{tag}-{i}.npz",
                        B=basis,
                        tr=tr,
                        **forces(p, x, case, h),
                    )
        if case == AGNI:
            energy_pairs(p, dest)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="New, empty location. Must not already exist.")
    generate(parser.parse_args().output)
