"""Unit tests for the Lupine TorchSim / ASE simulator plugin (passive + active + side-by-side)."""

from __future__ import annotations

import numpy as np
import pytest
from ase import Atoms
from ase.build import bulk
from ase.calculators.emt import EMT

from lupine_distill_runtime.simulator_plugin import (
    SIMULATOR_COMPARISON_SCHEMA,
    PluginThresholds,
    PotentialAdapter,
    assert_no_raw_coordinates,
    compare_torchsim_side_by_side,
    fp32_round_scalar,
    load_orb_calculator,
    resolve_problem_profile,
)


def _make_noisy_tf32_like_adapter(
    *,
    extensive_offset_ev: float = -4096.0,
    tf32_force_jitter: float = 0.0042,
    can_upgrade: bool = True,
) -> PotentialAdapter:
    """Create a deterministic potential modeling Ampere TF32 jitter + FP32 extensive energy readout."""
    base_calc = EMT()
    state = {"upgraded": False}

    def _eval(atoms: Atoms) -> tuple[float, np.ndarray, np.ndarray | None]:
        work = atoms.copy()
        work.calc = base_calc
        e_exact = float(work.get_potential_energy()) + extensive_offset_ev
        f_exact = np.asarray(work.get_forces(), dtype=np.float64)
        s_exact = np.asarray(work.get_stress(voigt=True), dtype=np.float64)
        if state["upgraded"]:
            return e_exact, f_exact, s_exact
        # Deterministic position-dependent mantissa truncation jitter (models TF32 10-bit mantissa roughness)
        # Discontinuous 10-bit TF32-like staircase quantization on position-dependent descriptor terms
        pos_q = np.round(np.asarray(atoms.get_positions(), dtype=np.float64) * 2048.0)
        raw_dir = np.stack(
            [
                np.sin(pos_q[:, 0] * 17.3 + 0.3),
                np.cos(pos_q[:, 1] * 29.7 + 0.7),
                np.sin(pos_q[:, 2] * 41.1 + 1.1),
            ],
            axis=-1,
        )
        norms = np.linalg.norm(raw_dir, axis=-1, keepdims=True)
        unit_dir = raw_dir / np.maximum(norms, 1e-8)
        unit_dir = unit_dir - np.mean(unit_dir, axis=0, keepdims=True)
        f_tf32 = np.asarray(
            np.asarray(f_exact + tf32_force_jitter * unit_dir, dtype=np.float32),
            dtype=np.float64,
        )
        e_fp32 = fp32_round_scalar(e_exact)
        return e_fp32, f_tf32, s_exact

    def _upgrade():
        state["upgraded"] = True
        return _eval, "float64-subtract-first"

    return PotentialAdapter(
        _eval,
        precision_label="float32-high (TF32 + FP32 readout)",
        upgrade_fn=_upgrade if can_upgrade else None,
    )


@pytest.mark.unit
def test_resolve_problem_profile_adapts_across_simulation_protocols() -> None:
    prof, key, _, unit, lower = resolve_problem_profile("auto", integrator_name="fire")
    assert (prof, key, unit, lower) == ("relaxation", "f_max_ev_per_a", "eV/A", True)

    prof, key, _, unit, lower = resolve_problem_profile("auto", integrator_name="velocity_verlet_nve")
    assert (prof, key, unit, lower) == ("md_nve", "abs_energy_drift_mev_per_atom", "meV/atom", True)

    prof, key, _, unit, lower = resolve_problem_profile("elastic_strain")
    assert (prof, key, unit, lower) == ("elastic_strain", "born_min_eigen_gpa", "GPa", False)


@pytest.mark.unit
def test_relaxation_side_by_side_active_beats_passive_and_retains_coordinates_on_site() -> None:
    atoms = bulk("Cu", "fcc", a=3.615, cubic=True) * (2, 2, 2)
    del atoms[0]  # vacancy defect
    rng = np.random.default_rng(7)
    atoms.positions += rng.normal(0.0, 0.045, size=atoms.positions.shape)

    thresholds = PluginThresholds(
        target_fmax_ev_per_a=0.0010,
        t4_erasure_trigger_mev=0.10,
        min_pair_distance_floor_a=1.80,
        stall_window_steps=5,
    )
    bundle = compare_torchsim_side_by_side(
        comparison_id="unit-cu-vacancy-relax",
        problem_title="Cu Vacancy Defect Relaxation (TF32/FP32 Baseline vs Lupine Active)",
        initial_atoms=atoms,
        passive_adapter=_make_noisy_tf32_like_adapter(can_upgrade=False),
        active_adapter=_make_noisy_tf32_like_adapter(can_upgrade=True),
        problem_profile="relaxation",
        max_steps=75,
        thresholds=thresholds,
        dt_fs=0.25,
    )

    assert bundle["schema"] == SIMULATOR_COMPARISON_SCHEMA
    assert bundle["raw_coordinates_retained_on_site"] is True
    assert_no_raw_coordinates(bundle)

    init_sha = bundle["initial_structure_commitment_sha256"]
    assert len(init_sha) == 64
    assert bundle["passive_run"]["frames"][0]["structure_commitment_sha256"] == init_sha
    assert bundle["active_run"]["frames"][0]["structure_commitment_sha256"] == init_sha

    assert bundle["active_run"]["converged_or_stable"] is True
    assert bundle["active_run"]["final_primary_metric"] < bundle["passive_run"]["final_primary_metric"]
    assert bundle["summary"]["primary_improvement_ratio"] > 1.5
    assert bundle["summary"]["interventions_count"] >= 1
    assert bundle["summary"]["harmful_interventions"] == 0


@pytest.mark.unit
def test_nve_md_side_by_side_active_subcycles_close_contact_collision() -> None:
    atoms = bulk("Cu", "fcc", a=3.615, cubic=True) * (2, 2, 2)
    # Create an energetic knock-on atom headed toward a neighbor (close-contact hazard)
    vel = np.zeros((len(atoms), 3), dtype=np.float64)
    direction = atoms.positions[1] - atoms.positions[0]
    direction = direction / np.linalg.norm(direction)
    atoms.positions[0] = atoms.positions[1] - 1.88 * direction
    vel[0] = 0.085 * direction

    passive_adapter = PotentialAdapter.from_ase_calculator(
        EMT(),
        precision_label="float32-readout",
        quantize_readout_fp32_until_upgraded=True,
    )
    active_adapter = PotentialAdapter.from_ase_calculator(
        EMT(),
        precision_label="float32-readout",
        quantize_readout_fp32_until_upgraded=True,
    )

    thresholds = PluginThresholds(
        target_nve_drift_mev_per_atom=2.0,
        min_pair_distance_floor_a=1.75,
    )
    bundle = compare_torchsim_side_by_side(
        comparison_id="unit-cu-recoil-nve",
        problem_title="Cu Energetic Recoil NVE Dynamics",
        initial_atoms=atoms,
        passive_adapter=passive_adapter,
        active_adapter=active_adapter,
        problem_profile="md_nve",
        max_steps=18,
        thresholds=thresholds,
        initial_velocities_a_per_fs=vel,
        dt_fs=2.2,
    )

    assert_no_raw_coordinates(bundle)
    assert bundle["problem_profile"] == "md_nve"
    assert bundle["active_run"]["final_primary_metric"] < bundle["passive_run"]["final_primary_metric"]
    assert bundle["summary"]["interventions_count"] >= 1


@pytest.mark.unit
def test_assert_no_raw_coordinates_rejects_coordinate_leakage() -> None:
    with pytest.raises(ValueError, match="Prohibited raw coordinate field"):
        assert_no_raw_coordinates({"frame": {"step": 1, "positions": [[0.0, 0.0, 0.0]]}})


@pytest.mark.unit
def test_load_orb_calculator_explains_closed_orb_v4_status() -> None:
    with pytest.raises(ValueError, match="Orb-v4 checkpoints are closed-weights behind CurieOS"):
        load_orb_calculator("orb-v4-large")
