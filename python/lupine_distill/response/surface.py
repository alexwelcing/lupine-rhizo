"""Anything that can answer "energy, forces, stress at this structure".

A surface only has to provide ``evaluate_many``. DFT codes run the list in parallel; models run it
in order. Energies are eV, forces eV/A, stresses GPa (positive = tension, ASE sign).
"""
from __future__ import annotations

from dataclasses import dataclass

import numpy as np


@dataclass
class Point:
    energy: float
    forces: np.ndarray
    stress: np.ndarray  # 3x3
    extra: dict


class AseSurface:
    """A model behind an ASE calculator."""

    noise_gpa = 1e-4

    def __init__(self, calculator):
        self.calculator = calculator
        self.calls = 0

    def evaluate_many(self, structures) -> list[Point]:
        from ase.units import GPa

        out = []
        for atoms in structures:
            atoms = atoms.copy()
            atoms.calc = self.calculator
            energy = float(atoms.get_potential_energy())
            forces = np.array(atoms.get_forces(), float)
            stress = np.array(atoms.get_stress(voigt=False), float) / GPa
            if not (np.isfinite(energy) and np.isfinite(forces).all() and np.isfinite(stress).all()):
                raise ValueError("model returned a non-finite value")
            self.calls += 1
            out.append(Point(energy, forces, stress, {}))
        return out
