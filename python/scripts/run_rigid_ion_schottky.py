"""Schottky-pair energy of a rigid-ion crystal against the size of its supercell.

A rigid-ion crystal has exact long-range electrostatics, so it shows how far the energy of a small supercell
is from that of vacancies far apart, and how much of the gap ``schottky_image_energy_ev`` recovers. The
dielectric constant is that of the model itself, from the force that opposes a uniform shift of its two
sublattices.

Run (needs ``cargo build --release --bin lupinectl`` in ``distill/``; about two minutes):
    python python/scripts/run_rigid_ion_schottky.py \
        --model distill/crates/lupine-atomistic/models/nacl-fumi-tosi.json --formula NaCl \
        --out data/defects/schottky_box_size/rigid_ion_NaCl.json
"""

from __future__ import annotations

import argparse
import json
import math
import sys
from pathlib import Path

_HERE = Path(__file__).resolve()
if str(_HERE.parents[1]) not in sys.path:
    sys.path.insert(0, str(_HERE.parents[1]))

from lupine_distill.statics import (  # noqa: E402
    build_structure,
    compute_lattice,
    compute_schottky_formation,
    schottky_image_energy_ev,
)
from lupine_distill.statics.finite_size import COULOMB_EV_ANGSTROM  # noqa: E402
from lupine_distill.statics.rigid_ion import RigidIonCalculator  # noqa: E402

SCHEMA = "lupine.rigid_ion_schottky.v1"


def static_dielectric_constant(
    calculator: RigidIonCalculator, formula: str, a0: float, ion_charge: float
) -> float:
    """Static dielectric constant of a rocksalt crystal of rigid ions.

    In a field E the sublattices separate by u with q E = K u, which polarizes the crystal by q u per
    formula unit. K is measured at zero macroscopic field, as the lattice sum has no surface term.
    """
    crystal = build_structure(formula, "rocksalt", a0)
    cations = crystal.numbers == crystal.numbers[0]
    shift = 1e-3
    forces = []
    for sign in (1.0, -1.0):
        moved = crystal.copy()
        moved.positions[cations, 0] += sign * shift
        moved.calc = calculator
        forces.append(moved.get_forces()[0, 0])
    stiffness = (forces[1] - forces[0]) / (2.0 * shift)
    volume = crystal.get_volume() / cations.sum()
    return 1.0 + 4.0 * math.pi * COULOMB_EV_ANGSTROM * ion_charge**2 / (volume * stiffness)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=(__doc__ or "").splitlines()[0])
    parser.add_argument("--model", required=True, type=Path, help="rigid-ion model file")
    parser.add_argument("--formula", required=True, help="1:1 rocksalt compound, cation first")
    parser.add_argument("--ion-charge", type=float, default=1.0)
    parser.add_argument("--sizes", default="2,3,4,5,6,8", help="supercell repeats")
    parser.add_argument("--fmax", type=float, default=2e-3, help="eV/Angstrom")
    parser.add_argument("--out", required=True, type=Path)
    args = parser.parse_args(argv)

    cells = []
    with RigidIonCalculator(args.model) as calculator:
        a0 = compute_lattice(calculator, args.formula, "rocksalt").a0_angstrom
        epsilon = static_dielectric_constant(calculator, args.formula, a0, args.ion_charge)
        print(f"{args.formula}: a0 = {a0:.4f} A, static dielectric constant {epsilon:.3f}")
        for size in (int(x) for x in args.sizes.split(",")):
            result = compute_schottky_formation(
                calculator,
                args.formula,
                "rocksalt",
                a0,
                supercell=(size,) * 3,
                fmax=args.fmax,
                max_steps=5000,
            )
            image = schottky_image_energy_ev(
                result, ion_charge=args.ion_charge, dielectric_constant=epsilon
            )
            cells.append(
                {
                    "supercell": size,
                    "atoms_perfect": result.n_atoms_perfect,
                    "pair_separation_angstrom": round(result.pair_separation_angstrom, 4),
                    "schottky_pair_ev": round(result.schottky_pair_ev, 5),
                    "image_energy_ev": round(image, 5),
                    "schottky_pair_far_apart_ev": round(result.schottky_pair_ev - image, 5),
                }
            )
            print("  ", cells[-1], flush=True)
    model = json.loads(args.model.read_text(encoding="utf-8"))
    report = {
        "schema": SCHEMA,
        "formula": args.formula,
        "model": {"name": model["name"], "source": model["source"]},
        "a0_angstrom": round(a0, 5),
        "static_dielectric_constant": round(epsilon, 4),
        "ion_charge": args.ion_charge,
        "fmax_ev_per_angstrom": args.fmax,
        "cells": cells,
    }
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
