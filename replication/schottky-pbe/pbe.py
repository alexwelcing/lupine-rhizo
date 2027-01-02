"""Schottky-pair energy of a rocksalt halide in PBE, in the supercell that run_schottky_panel.py uses.

Needs Quantum ESPRESSO (`pw.x`, `mpirun`), the GBRV v1.5 PBE pseudopotentials, numpy and ASE:

    python pbe.py LiF --pseudo-dir all_pbe_UPF_v1.5 --work /tmp/lif

The lattice constant is PBE's own. One cation and the anion farthest from it are removed, and the ions relax
at fixed cell from their ideal positions, sampling only the zone centre. The energies are then recomputed at
that geometry on a shifted 2x2x2 k-point grid. A 2x2x2 supercell takes between a minute (LiF) and half an
hour (NaCl) on four cores.
"""

import argparse
import json
import re
import subprocess
from pathlib import Path

import numpy as np
from ase.build import bulk
from ase.data import atomic_masses, atomic_numbers
from ase.io import read, write

RYDBERG = 13.605693123
ANIONS = ("F", "Cl", "Br", "I")


def pw(args, folder, atoms, points, relax=False):
    """Run pw.x and return (energy in eV, final positions)."""
    folder = args.work / folder
    folder.mkdir(parents=True, exist_ok=True)
    symbols = atoms.get_chemical_symbols()
    species = list(dict.fromkeys(symbols))
    files = {s: next(args.pseudo_dir.glob(f"{s.lower()}_pbe_*.UPF")).name for s in species}
    lines = [
        f"&control\n calculation='{'relax' if relax else 'scf'}', prefix='x', outdir='{folder / 'tmp'}',",
        f" pseudo_dir='{args.pseudo_dir.resolve()}', tprnfor=.true., nstep=100,",
        " forc_conv_thr=4d-4, etot_conv_thr=1d-5\n/",
        f"&system\n ibrav=0, nat={len(atoms)}, ntyp={len(species)}, ecutwfc=40, ecutrho=200\n/",
        "&electrons\n conv_thr=1d-9, mixing_beta=0.5\n/",
        "&ions\n ion_dynamics='bfgs'\n/" if relax else "",
        "ATOMIC_SPECIES",
        *(f" {s} {atomic_masses[atomic_numbers[s]]} {files[s]}" for s in species),
        "ATOMIC_POSITIONS angstrom",
        *(f" {s} {x:.9f} {y:.9f} {z:.9f}" for s, (x, y, z) in zip(symbols, atoms.positions)),
        f"K_POINTS {points}",
        "CELL_PARAMETERS angstrom",
        *(" %.9f %.9f %.9f" % tuple(v) for v in atoms.cell.array),
    ]
    (folder / "in").write_text("\n".join(lines) + "\n")
    command = [*args.launcher.split(), "pw.x", "-in", str(folder / "in")]
    output = subprocess.run(command, capture_output=True, text=True).stdout
    (folder / "out").write_text(output)
    energies = re.findall(r"!\s+total energy\s+=\s+(\S+)", output)
    if "JOB DONE" not in output or not energies or (relax and "End of BFGS" not in output):
        raise SystemExit(f"pw.x did not finish; see {folder / 'out'}")
    positions = atoms.positions.copy()
    if relax:
        final = output.split("Begin final coordinates")[1].split("ATOMIC_POSITIONS (angstrom)")[1]
        rows = final.strip().splitlines()[: len(atoms)]
        positions = np.array([[float(v) for v in row.split()[1:4]] for row in rows])
    return float(energies[-1]) * RYDBERG, positions


def lattice_constant(args, guess):
    scan = guess * np.linspace(0.985, 1.025, 5)
    energies = [
        pw(args, "lattice", bulk(args.formula, "rocksalt", a=a), "automatic\n 6 6 6 0 0 0")[0] for a in scan
    ]
    slopes = np.roots(np.polyder(np.polyfit(scan**-2.0, energies, 3)))
    minima = [x.real**-0.5 for x in slopes if abs(x.imag) < 1e-9 and x.real > 0]
    return min(minima, key=lambda a: abs(a - guess))


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("formula", help="such as LiF; cation first")
    parser.add_argument("--pseudo-dir", type=Path, required=True)
    parser.add_argument("--work", type=Path, required=True)
    parser.add_argument("--size", type=int, default=2, help="supercell repeat")
    parser.add_argument("--start", type=Path, help="structure to relax from instead of the ideal lattice")
    parser.add_argument("--lattice-constant", type=float, help="skip the lattice scan")
    parser.add_argument("--launcher", default="mpirun -np 4")
    args = parser.parse_args()

    anion = next(a for a in ANIONS if args.formula.endswith(a))
    radius = {"F": 4.06, "Cl": 5.15, "Br": 5.51, "I": 6.02}[anion]
    guess = radius + (0.55 if args.formula.startswith("Na") else 0.0)
    a0 = args.lattice_constant or lattice_constant(args, guess)
    perfect = bulk(args.formula, "rocksalt", a=a0, cubic=True).repeat((args.size,) * 3)
    symbols = perfect.get_chemical_symbols()
    others = [i for i, s in enumerate(symbols) if s != symbols[0]]
    partner = others[int(np.argmax(perfect.get_distances(0, others, mic=True)))]
    pair = perfect.copy()
    del pair[[0, partner]]
    if args.start:
        pair.positions = read(args.start).positions

    share = len(pair) / len(perfect)
    bulk_gamma, _ = pw(args, "perfect", perfect, "gamma")
    pair_gamma, pair.positions = pw(args, "pair", pair, "gamma", relax=True)
    write(args.work / "relaxed.extxyz", pair)
    grid = "automatic\n 2 2 2 1 1 1"
    bulk_grid, _ = pw(args, "perfect_grid", perfect, grid)
    pair_grid, _ = pw(args, "pair_grid", pair, grid)
    report = {
        "formula": args.formula,
        "supercell": args.size,
        "a0_angstrom": round(a0, 4),
        "schottky_pair_ev": round(pair_grid - share * bulk_grid, 4),
        "schottky_pair_zone_centre_ev": round(pair_gamma - share * bulk_gamma, 4),
    }
    (args.work / "result.json").write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps(report))


if __name__ == "__main__":
    main()
