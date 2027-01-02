"""Interaction of charged defects with their own periodic images.

A supercell repeats its defects. Two vacancies of opposite charge attract each other and all images of each
other, which lowers the energy of the cell. Measured formation energies refer to vacancies far apart, so the
two can only be compared after removing that attraction. To leading order it is the energy of the same point
charges in the same cell, divided by the static dielectric constant ``eps``::

    E(far apart) ~ E(cell) - E_Ewald(charges) / eps

The rest falls off as 1/L^3. For rigid-ion LiF and NaCl it is 0.05-0.1 eV in a 64-atom cell and at most
0.02 eV from 216 atoms on (``data/defects/schottky_box_size``).

This holds for a calculation that contains long-range electrostatics, such as DFT or a rigid-ion model. A
short-ranged potential does not have this size dependence, so a larger cell does not recover the energy
either; see the same data.
"""

from __future__ import annotations

import math
from typing import Final, Sequence

import numpy as np
from ase.units import Bohr, Hartree

from lupine_distill.statics.defect_results import SchottkyFormationResult
from lupine_distill.statics.errors import InputValidationError
from lupine_distill.statics.structures import build_structure

#: e^2 / (4 pi eps0) in eV * Angstrom.
COULOMB_EV_ANGSTROM: Final[float] = Hartree * Bohr
#: Both sums stop where their Gaussian factor is exp(-36), about 2e-16.
_REACH: Final[float] = 6.0


def _lattice_points(rows: np.ndarray, radius: float) -> np.ndarray:
    """Vectors of a lattice out to at least ``radius``, without the zero vector."""
    spacing = 1.0 / np.linalg.norm(np.linalg.inv(rows), axis=0)
    limits = np.ceil(radius / spacing).astype(int) + 1
    grid = np.indices(2 * limits + 1).reshape(3, -1).T - limits
    return grid[np.any(grid != 0, axis=1)] @ rows


def point_charge_energy_ev(
    cell_angstrom: np.ndarray,
    positions_angstrom: np.ndarray,
    charges_e: Sequence[float],
) -> float:
    """Ewald energy of point charges in a periodic cell, in vacuum (eV).

    A cell with a net charge is neutralized by a uniform background. Meant for a handful of charges; the
    Rust engine (``lupine_atomistic::ewald``) handles large systems.
    """
    rows = np.asarray(cell_angstrom, dtype=float)
    positions = np.asarray(positions_angstrom, dtype=float)
    charges = np.asarray(charges_e, dtype=float)
    if rows.shape != (3, 3) or positions.shape != (len(charges), 3) or len(charges) == 0:
        raise InputValidationError("need a 3x3 cell and one position per charge")
    if not all(np.all(np.isfinite(x)) for x in (rows, positions, charges)):
        raise InputValidationError("cell, positions and charges must be finite")
    volume = abs(float(np.linalg.det(rows)))
    if volume < 1e-9:
        raise InputValidationError("the cell has no volume")

    alpha = math.sqrt(math.pi) / volume ** (1.0 / 3.0)
    wrapped = (positions @ np.linalg.inv(rows) % 1.0) @ rows
    span = float(np.linalg.norm(np.abs(rows).sum(axis=0)))
    images = _lattice_points(rows, _REACH / alpha + span)
    waves = _lattice_points(np.linalg.inv(rows).T, _REACH * alpha / math.pi)
    erfc = np.vectorize(math.erfc, otypes=[float])

    short = 0.0
    for i, qi in enumerate(charges):
        for j, qj in enumerate(charges):
            offset = wrapped[j] - wrapped[i]
            r = np.linalg.norm(images + offset, axis=1)
            r = r[r < _REACH / alpha]
            if i != j:
                direct = float(np.linalg.norm(offset))
                if direct < 1e-6:
                    raise InputValidationError("two charges share a position")
                r = np.append(r, direct)
            short += 0.5 * qi * qj * float(np.sum(erfc(alpha * r) / r))
    g2 = np.sum(waves**2, axis=1)
    factors = np.abs(np.exp(2j * np.pi * (waves @ wrapped.T)) @ charges) ** 2
    long = float(np.sum(np.exp(-(math.pi**2) * g2 / alpha**2) / g2 * factors)) / (
        2.0 * math.pi * volume
    )
    smeared = alpha / math.sqrt(math.pi) * float(np.sum(charges**2))
    background = math.pi / (2.0 * volume * alpha**2) * float(np.sum(charges)) ** 2
    return float(COULOMB_EV_ANGSTROM * (short + long - smeared - background))


def schottky_image_energy_ev(
    result: SchottkyFormationResult, *, ion_charge: float, dielectric_constant: float
) -> float:
    """Leading interaction of a Schottky pair with itself and its images in its supercell (eV).

    Negative. Subtract it from ``result.schottky_pair_ev`` to estimate the energy of vacancies far apart.
    ``ion_charge`` is the charge number of the removed cation, 1 for alkali halides and 2 for MgO.
    """
    if not (math.isfinite(dielectric_constant) and dielectric_constant >= 1.0):
        raise InputValidationError(
            f"dielectric_constant must be finite and >= 1, got {dielectric_constant!r}"
        )
    if not (math.isfinite(ion_charge) and ion_charge != 0.0):
        raise InputValidationError(f"ion_charge must be finite and nonzero, got {ion_charge!r}")
    perfect = build_structure(
        result.formula, result.structure_type, result.a0_angstrom
    ).repeat(result.supercell)
    sites = perfect.positions[list(result.removed_indices)]
    energy = point_charge_energy_ev(perfect.cell.array, sites, (-ion_charge, ion_charge))
    return energy / dielectric_constant


__all__ = ["COULOMB_EV_ANGSTROM", "point_charge_energy_ev", "schottky_image_energy_ev"]
