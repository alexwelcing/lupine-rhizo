"""Tests for the rigid-ion calculator. They need a built ``lupinectl`` and are skipped without one."""

from __future__ import annotations

from pathlib import Path

import numpy as np
import pytest
from ase.build import bulk

from lupine_distill.statics import (
    CalculationError,
    InputValidationError,
    compute_cubic_elastic_constants,
    compute_lattice,
)
from lupine_distill.statics.rigid_ion import RigidIonCalculator, find_lupinectl

_MODELS = Path(__file__).resolve().parents[2] / "distill/crates/lupine-atomistic/models"
_BINARY = find_lupinectl()

pytestmark = pytest.mark.unit
needs_engine = pytest.mark.skipif(_BINARY is None, reason="lupinectl is not built")


@needs_engine
def test_forces_and_stress_are_derivatives_of_the_energy() -> None:
    with RigidIonCalculator(_MODELS / "nacl-fumi-tosi.json") as calculator:
        atoms = bulk("NaCl", "rocksalt", a=5.7, cubic=True)
        atoms.rattle(0.1, seed=1)

        def energy(structure) -> float:
            structure.calc = calculator
            return structure.get_potential_energy()

        atoms.calc = calculator
        forces, stress = atoms.get_forces(), atoms.get_stress(voigt=False)
        h = 1e-4
        moved = [atoms.copy(), atoms.copy()]
        for structure, sign in zip(moved, (1, -1)):
            structure.positions[3, 1] += sign * h
        assert forces[3, 1] == pytest.approx(-(energy(moved[0]) - energy(moved[1])) / (2 * h), abs=1e-6)

        strain = np.array([[0, 0.5, 0], [0.5, 0, 0], [0, 0, 1]])
        strained = [atoms.copy(), atoms.copy()]
        for structure, sign in zip(strained, (1, -1)):
            structure.set_cell(atoms.cell.array @ (np.eye(3) + sign * h * strain), scale_atoms=True)
        slope = (energy(strained[0]) - energy(strained[1])) / (2 * h) / atoms.get_volume()
        assert stress[2, 2] + stress[0, 1] == pytest.approx(slope, abs=1e-7)
        assert calculator.audit["electrostatics"]["truncation_bound_ev"] <= 1e-6


@needs_engine
def test_runs_the_statics_functions_on_an_ionic_crystal() -> None:
    with RigidIonCalculator(_MODELS / "nacl-fumi-tosi.json") as calculator:
        lattice = compute_lattice(calculator, "NaCl", "rocksalt")
        assert lattice.a0_angstrom == pytest.approx(5.6196, abs=1e-3)
        elastic = compute_cubic_elastic_constants(
            calculator, "NaCl", "rocksalt", lattice.a0_angstrom
        )
        # Central forces on sites of inversion symmetry require C12 = C44 at zero pressure.
        assert elastic.c12_gpa == pytest.approx(elastic.c44_gpa, rel=5e-3)


@needs_engine
def test_reports_why_the_engine_refused() -> None:
    with RigidIonCalculator(_MODELS / "nacl-fumi-tosi.json") as calculator:
        other = bulk("LiF", "rocksalt", a=4.1)
        other.calc = calculator
        with pytest.raises(CalculationError, match="no parameters for Li"):
            other.get_potential_energy()
        # A refusal does not leave the calculator unusable.
        salt = bulk("NaCl", "rocksalt", a=5.64)
        salt.calc = calculator
        assert salt.get_potential_energy() < 0.0


def test_rejects_missing_files(tmp_path: Path) -> None:
    with pytest.raises(InputValidationError, match="model file missing"):
        RigidIonCalculator(tmp_path / "none.json")
    with pytest.raises(InputValidationError, match="lupinectl not found"):
        RigidIonCalculator(_MODELS / "nacl-fumi-tosi.json", lupinectl=tmp_path / "none")
