"""Tests for the interaction of charged defects with their periodic images."""

from __future__ import annotations

import dataclasses
import math

import numpy as np
import pytest

from lupine_distill.statics import (
    InputValidationError,
    SchottkyFormationResult,
    build_structure,
    point_charge_energy_ev,
    schottky_image_energy_ev,
)
from lupine_distill.statics.finite_size import COULOMB_EV_ANGSTROM

pytestmark = pytest.mark.unit


def _schottky(formula: str, a0: float, repeat: int, pair_ev: float) -> SchottkyFormationResult:
    """The pair that ``compute_schottky_formation`` removes: an atom and the farthest counter-ion."""
    perfect = build_structure(formula, "rocksalt", a0).repeat((repeat,) * 3)
    symbols = perfect.get_chemical_symbols()
    others = [i for i, s in enumerate(symbols) if s != symbols[0]]
    distances = perfect.get_distances(0, others, mic=True)
    partner = others[int(np.argmax(distances))]
    return SchottkyFormationResult(
        formula=formula,
        structure_type="rocksalt",
        a0_angstrom=a0,
        supercell=(repeat,) * 3,
        removed_indices=(0, partner),
        removed_species=(symbols[0], symbols[partner]),
        pair_separation_angstrom=float(distances.max()),
        n_atoms_perfect=len(perfect),
        e_bulk_ev=0.0,
        e_defect_ev=pair_ev,
        schottky_pair_ev=pair_ev,
        schottky_per_vacancy_ev=pair_ev / 2.0,
        n_relax_steps=1,
        fmax=0.01,
        optimizer="FIRE",
        max_steps=500,
        wall_time_seconds=0.0,
    )


class TestPointChargeEnergy:
    @pytest.mark.parametrize(
        ("positions", "charges", "madelung", "nearest"),
        [
            ([[0, 0, 0], [0.5, 0.5, 0.5]], [1, -1], 1.762674773070988, math.sqrt(3) / 2),
            (
                [
                    [x / 2, y / 2, z / 2]
                    for x in (0, 1)
                    for y in (0, 1)
                    for z in (0, 1)
                ],
                [1, -1, -1, 1, -1, 1, 1, -1],
                4 * 1.747564594633182,
                0.5,
            ),
        ],
        ids=["CsCl", "NaCl"],
    )
    def test_matches_madelung_constants(self, positions, charges, madelung, nearest) -> None:
        a = 5.3
        energy = point_charge_energy_ev(a * np.eye(3), a * np.array(positions), charges)
        expected = -COULOMB_EV_ANGSTROM * madelung / (a * nearest)
        assert energy == pytest.approx(expected, rel=1e-12)

    def test_matches_the_rust_engine_for_a_skewed_charged_cell(self) -> None:
        cell = np.array([[6.1, 0, 0], [2.3, 5.2, 0], [-1.9, 1.4, 6.6]])
        positions = [[0.3, 0.2, 0.1], [2.9, 1.7, 3.3], [4.4, 3.9, 5.2], [1.0, 4.1, 2.2]]
        charges = [1.3, -0.7, 0.9, -0.4]
        energy = point_charge_energy_ev(cell, np.array(positions), charges)
        # lupine_atomistic::ewald_sum and the definition in lean-spec's EwaldSplit.lean.
        assert energy == pytest.approx(-8.522764251585, rel=2e-8)
        # The same crystal described by another cell and by other images.
        other = np.array([cell[0], cell[1] + cell[0], cell[2] - 2 * cell[1]])
        moved = np.array(positions) + np.array([[0], [1], [-3], [2]]) * cell[2]
        assert point_charge_energy_ev(other, moved, charges) == pytest.approx(energy, rel=1e-12)

    @pytest.mark.parametrize(
        ("cell", "positions", "charges"),
        [
            (np.zeros((3, 3)), [[0, 0, 0]], [1]),
            (np.eye(3), [[0, 0, 0], [1, 0, 0]], [1, -1]),
            (np.eye(3), [[0, 0, 0]], [1, -1]),
            (np.eye(3), [[0, 0, math.nan]], [1]),
        ],
        ids=["no volume", "same site", "wrong length", "not finite"],
    )
    def test_rejects_bad_input(self, cell, positions, charges) -> None:
        with pytest.raises(InputValidationError):
            point_charge_energy_ev(cell, np.array(positions, dtype=float), charges)


class TestSchottkyImageEnergy:
    def test_recovers_the_far_apart_limit_of_rigid_ion_crystals(self) -> None:
        """Energies of relaxed rigid-ion crystals up to 4,096 ions (data/defects/schottky_box_size)."""
        nacl = {2: 1.9838, 3: 2.1580, 4: 2.2572, 5: 2.3274, 6: 2.3695, 8: 2.4242}
        lif = {2: 1.5518, 3: 1.5833, 4: 1.6118, 5: 1.6433, 6: 1.6629, 8: 1.6887}
        for formula, a0, eps, limit, energies in (
            ("NaCl", 5.6196, 4.281, 2.579, nacl),
            ("LiF", 4.0508, 12.502, 1.762, lif),
        ):
            for repeat, pair in energies.items():
                result = _schottky(formula, a0, repeat, pair)
                image = schottky_image_energy_ev(
                    result, ion_charge=1, dielectric_constant=eps
                )
                assert image < 0.0
                margin = 0.1 if repeat == 2 else 0.02
                assert pair - image == pytest.approx(limit, abs=margin), (formula, repeat)
                # Without the correction even 4,096 ions are not enough.
                assert limit - pair > 0.07

    def test_scales_with_charge_and_screening(self) -> None:
        result = _schottky("MgO", 4.25, 2, 4.0)
        single = schottky_image_energy_ev(result, ion_charge=1, dielectric_constant=1.0)
        double = schottky_image_energy_ev(result, ion_charge=2, dielectric_constant=10.0)
        assert double == pytest.approx(0.4 * single, rel=1e-12)

    @pytest.mark.parametrize(("charge", "eps"), [(1, 0.5), (1, math.nan), (0, 5), (math.inf, 5)])
    def test_rejects_bad_input(self, charge, eps) -> None:
        with pytest.raises(InputValidationError):
            schottky_image_energy_ev(
                _schottky("LiF", 4.07, 2, 1.0), ion_charge=charge, dielectric_constant=eps
            )

    def test_uses_the_removed_atoms_of_the_result(self) -> None:
        far = _schottky("LiF", 4.07, 2, 1.0)
        near = dataclasses.replace(far, removed_indices=(0, 1))
        energies = [
            schottky_image_energy_ev(r, ion_charge=1, dielectric_constant=9.0) for r in (near, far)
        ]
        assert energies[0] < energies[1] < 0.0
