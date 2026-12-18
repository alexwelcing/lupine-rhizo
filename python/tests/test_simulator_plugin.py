"""Unit tests for the Lupine TorchSim / ASE simulator plugin (passive + active + side-by-side)."""

from __future__ import annotations

import numpy as np
import pytest
from ase import Atoms
from ase.build import bulk
from ase.calculators.emt import EMT
from lupine_distill_runtime.simulator_plugin import (
    FOUNDATION_INT32_STRIDE_ATOM_LIMITS,
    LPT1_FLAG_HAS_CALM_GAMMA,
    LPT1_FLAG_HAS_DEFORMING_CELL,
    LPT1_FLAG_HAS_T4_VECTORS,
    LPT1_MAGIC,
    SIMULATOR_COMPARISON_SCHEMA,
    LupineLiveHook,
    LupineTorchSimPlugin,
    PluginThresholds,
    PotentialAdapter,
    assert_no_raw_coordinates,
    audit_open_backend_ptx_hazards,
    build_argyrodite_saddle_atoms,
    compare_torchsim_side_by_side,
    encode_lpt1_trajectory,
    fp32_round_scalar,
    list_open_weights_models,
    list_torchsim_literature_presets,
    load_orb_calculator,
    promote_edge_indices_to_int64,
    push_simulator_comparison_to_cloudflare,
    resolve_int32_stride_atom_limit,
    resolve_open_weights_model,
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


@pytest.mark.unit
def test_open_weights_model_catalog_enforces_openness_and_license_policy() -> None:
    all_open = list_open_weights_models(commercial_only=False)
    commercial_open = list_open_weights_models(commercial_only=True)
    assert len(all_open) >= 10
    assert all(m["weights_ungated"] is True for m in all_open)
    ids_all = {m["model_id"] for m in all_open}
    assert {"grace-2l-oam-l", "grace-3l-oam-l", "grace-2l-r2scan-l", "pet-mad-s-1.6.0", "mace-mpa-0", "mace-matpes-r2scan-0", "mace-off23-m"} <= ids_all

    ids_comm = {m["model_id"] for m in commercial_open}
    assert {"pet-mad-s-1.6.0", "pet-spice-s-0.2.0", "mace-mpa-0", "mace-off23-m", "nequix-mp-1-pft"} <= ids_comm
    assert "grace-2l-oam-l" not in ids_comm
    assert "mace-matpes-r2scan-0" not in ids_comm

    with pytest.raises(ValueError, match="closed-weights behind proprietary CurieOS"):
        resolve_open_weights_model("orb-v4-r2scan")

    with pytest.raises(ValueError, match="academic non-commercial"):
        resolve_open_weights_model("grace-2l-oam-l", require_commercial_permissive=True)

    resolved_pet = resolve_open_weights_model("pet-mad-s", require_commercial_permissive=True)
    assert resolved_pet["model_id"] == "pet-mad-s-1.6.0"
    assert resolved_pet["license_spdx"] == "BSD-3-Clause"


@pytest.mark.unit
def test_native_calm_gamma_propagates_to_ood_score() -> None:
    atoms = bulk("Cu", "fcc", a=3.615, cubic=True)
    adapter = PotentialAdapter.from_ase_calculator(EMT(), precision_label="fp32-kokkos")
    adapter.last_native_uq_gamma = 1.42
    plugin = LupineTorchSimPlugin(adapter, mode="passive", problem_profile="relaxation")
    energy, forces, stress = adapter.evaluate(atoms)
    rec = plugin.observe_step(
        step=1,
        sim_time_fs=0.2,
        atoms=atoms,
        energy_ev=energy,
        forces=forces,
        stress_voigt=stress,
    )
    assert abs(rec.ood_score - 1.42) < 1e-6
    assert "ood_disagreement" in rec.flags


@pytest.mark.unit
def test_one_line_lupine_live_hook_attaches_to_ase_fire_and_tracks_pareto_steps() -> None:
    from ase.optimize import FIRE

    atoms = bulk("Cu", "fcc", a=3.615, cubic=True) * (2, 2, 2)
    del atoms[0]
    rng = np.random.default_rng(13)
    atoms.positions += rng.normal(0.0, 0.04, size=atoms.positions.shape)
    atoms.calc = EMT()

    adapter = _make_noisy_tf32_like_adapter(can_upgrade=True)
    dyn = FIRE(atoms, logfile=None)
    hook = LupineLiveHook.attach(
        dyn,
        atoms,
        model="grace-2l-oam-l",
        mode="active",
        adapter=adapter,
        thresholds=PluginThresholds(target_fmax_ev_per_a=0.002, t4_erasure_trigger_mev=0.10),
    )
    dyn.run(fmax=0.02, steps=12)

    pareto = hook.pareto_summary()
    assert pareto["total_steps"] >= 2
    assert pareto["precision_upgraded"] is True
    assert pareto["fast_kernel_steps"] >= 1
    bundle = hook.to_comparison_bundle()
    assert bundle["schema"] == SIMULATOR_COMPARISON_SCHEMA
    assert_no_raw_coordinates(bundle)


@pytest.mark.unit
def test_push_simulator_comparison_to_cloudflare_sets_user_agent_and_cuda_provenance(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    import io
    import json
    import urllib.request

    atoms = bulk("Cu", "fcc", a=3.615, cubic=True)
    bundle = compare_torchsim_side_by_side(
        comparison_id="unit-cf-push-cuda-provenance",
        problem_title="Cu CUDA Provenance Smoke Test",
        initial_atoms=atoms,
        passive_adapter=_make_noisy_tf32_like_adapter(can_upgrade=False),
        active_adapter=_make_noisy_tf32_like_adapter(can_upgrade=True),
        problem_profile="relaxation",
        max_steps=4,
        hardware_label="NVIDIA A100-SXM4-40GB (sm_80, CUDA 12.8)",
    )

    captured_requests: list[tuple[str, dict[str, str], dict[str, object]]] = []

    class _FakeResp:
        def __init__(self, payload: dict[str, object]) -> None:
            self._buf = io.BytesIO(json.dumps(payload).encode("utf-8"))

        def read(self) -> bytes:
            return self._buf.read()

        def __enter__(self) -> _FakeResp:
            return self

        def __exit__(self, *args: object) -> None:
            return None

    def _fake_urlopen(req: urllib.request.Request, timeout: int = 30) -> _FakeResp:
        assert timeout == 30
        headers = {k.lower(): v for k, v in req.header_items()}
        body_dict = json.loads((req.data or b"{}").decode("utf-8"))
        captured_requests.append((req.full_url, headers, body_dict))
        if req.full_url.endswith("/grants"):
            return _FakeResp({"session_token": "sess_test_123"})
        if req.full_url.endswith("/parts/A/claim"):
            return _FakeResp({"attempt": {"attempt_id": "att_test_1"}})
        if req.full_url.endswith("/parts/A/submit"):
            return _FakeResp({"receipt_id": "rcpt_test_1", "run_status": "completed"})
        return _FakeResp({"ok": True})

    monkeypatch.setattr(urllib.request, "urlopen", _fake_urlopen)

    res = push_simulator_comparison_to_cloudflare(
        bundle,
        worker_url="https://durable-control.example.invalid",
        tenant_token="tenant_placeholder_token",
        run_id="sim-unit-test-run",
    )

    assert res["run_id"] == "sim-unit-test-run"
    assert res["run_status"] == "completed"
    assert len(captured_requests) == 4
    for _, hdrs, _ in captured_requests:
        assert hdrs.get("user-agent") == "lupine-simulator-plugin/0.4.2"

    submit_dev = captured_requests[-1][2]["device"]
    assert isinstance(submit_dev, dict)
    assert submit_dev["cuda_used"] is True
    assert submit_dev["compute_capability"] == "sm_80"
    assert submit_dev["ptx_sha256"] is None


@pytest.mark.unit
def test_push_simulator_comparison_preserves_explicit_64hex_executed_ptx_sha256(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    import io
    import json
    import urllib.request

    atoms = bulk("Cu", "fcc", a=3.615, cubic=True)
    bundle = compare_torchsim_side_by_side(
        comparison_id="unit-cf-push-attested-ptx",
        problem_title="Cu Attested PTX Provenance Test",
        initial_atoms=atoms,
        passive_adapter=_make_noisy_tf32_like_adapter(can_upgrade=False),
        active_adapter=_make_noisy_tf32_like_adapter(can_upgrade=True),
        problem_profile="relaxation",
        max_steps=4,
        hardware_label="NVIDIA A100-SXM4-40GB (sm_80, CUDA 12.8)",
    )
    attested_ptx_sha = "f194ae8e881c5a944d61a2369b9467b92f74293a7e0e83571a9284efac660a0b"
    bundle["executed_ptx_sha256"] = attested_ptx_sha

    captured_requests: list[tuple[str, dict[str, str], dict[str, object]]] = []

    class _FakeResp:
        def __init__(self, payload: dict[str, object]) -> None:
            self._buf = io.BytesIO(json.dumps(payload).encode("utf-8"))

        def read(self) -> bytes:
            return self._buf.read()

        def __enter__(self) -> _FakeResp:
            return self

        def __exit__(self, *args: object) -> None:
            return None

    def _fake_urlopen(req: urllib.request.Request, timeout: int = 30) -> _FakeResp:
        assert timeout == 30
        headers = {k.lower(): v for k, v in req.header_items()}
        body_dict = json.loads((req.data or b"{}").decode("utf-8"))
        captured_requests.append((req.full_url, headers, body_dict))
        if req.full_url.endswith("/grants"):
            return _FakeResp({"session_token": "sess_test_123"})
        if req.full_url.endswith("/parts/A/claim"):
            return _FakeResp({"attempt": {"attempt_id": "att_test_1"}})
        if req.full_url.endswith("/parts/A/submit"):
            return _FakeResp({"receipt_id": "rcpt_test_1", "run_status": "completed"})
        return _FakeResp({"ok": True})

    monkeypatch.setattr(urllib.request, "urlopen", _fake_urlopen)

    push_simulator_comparison_to_cloudflare(
        bundle,
        worker_url="https://durable-control.example.invalid",
        tenant_token="tenant_placeholder_token",
        run_id="sim-unit-attested-ptx",
    )
    submit_dev = captured_requests[-1][2]["device"]
    assert isinstance(submit_dev, dict)
    assert submit_dev["ptx_sha256"] == attested_ptx_sha

    # Malformed / non-lowercase-64-hex executed_ptx_sha256 must fail closed to None
    captured_requests.clear()
    bundle["executed_ptx_sha256"] = "NOT_A_VALID_64_LOWERCASE_HEX_DIGEST"
    push_simulator_comparison_to_cloudflare(
        bundle,
        worker_url="https://durable-control.example.invalid",
        tenant_token="tenant_placeholder_token",
        run_id="sim-unit-malformed-ptx",
    )
    submit_dev_bad = captured_requests[-1][2]["device"]
    assert isinstance(submit_dev_bad, dict)
    assert submit_dev_bad["ptx_sha256"] is None


@pytest.mark.unit
def test_elastic_strain_born_audit_rescues_false_t4_born_instability() -> None:
    atoms = bulk("Cu", "fcc", a=3.615, cubic=True) * (2, 2, 2)
    bundle = compare_torchsim_side_by_side(
        comparison_id="unit-cu-elastic-born",
        problem_title="Cu Finite-Strain Born-Cone Precision Audit",
        initial_atoms=atoms,
        passive_adapter=_make_noisy_tf32_like_adapter(extensive_offset_ev=-2048.0, can_upgrade=False),
        active_adapter=_make_noisy_tf32_like_adapter(extensive_offset_ev=-2048.0, can_upgrade=True),
        problem_profile="elastic_strain",
        max_steps=14,
        thresholds=PluginThresholds(born_min_eigen_floor_gpa=0.0),
        preset_id="torchsim-bcc-v-born-elastic",
        category="Refractory BCC Elasticity",
        paper_citation="Born (1940); Fu et al. (2025)",
    )
    assert_no_raw_coordinates(bundle)
    assert bundle["problem_profile"] == "elastic_strain"
    assert bundle["preset_id"] == "torchsim-bcc-v-born-elastic"
    assert bundle["passive_run"]["converged_or_stable"] is False
    assert bundle["active_run"]["converged_or_stable"] is True
    assert bundle["active_run"]["final_primary_metric"] > 0.0
    assert bundle["summary"]["harmful_interventions"] == 0


@pytest.mark.unit
def test_neb_barrier_saddle_hyperplane_and_literature_preset_registry() -> None:
    presets = list_torchsim_literature_presets()
    assert len(presets) == 4
    for p in presets:
        assert not str(p["primary_model"]).startswith("orb")
        assert not str(p["second_opinion_model"]).startswith("orb")
        assert p["primary_model"] != p["second_opinion_model"]
    argy, hop_idx, tangent = build_argyrodite_saddle_atoms(supercell_reps=(1, 1, 1))
    assert len(argy) == 51
    assert 0 <= hop_idx < len(argy)
    assert abs(float(np.linalg.norm(tangent)) - 1.0) < 1e-6

    cu_atoms = bulk("Cu", "fcc", a=3.615, cubic=True) * (2, 2, 2)
    del cu_atoms[0]
    cu_atoms.positions[0] += np.array([0.35, 0.25, 0.10])
    bundle = compare_torchsim_side_by_side(
        comparison_id="unit-cu-saddle-hyperplane",
        problem_title="Cu Saddle Hyperplane Optimization",
        initial_atoms=cu_atoms,
        passive_adapter=_make_noisy_tf32_like_adapter(can_upgrade=False),
        active_adapter=_make_noisy_tf32_like_adapter(can_upgrade=True),
        problem_profile="neb_barrier",
        max_steps=50,
        thresholds=PluginThresholds(target_fmax_ev_per_a=0.0015, stall_window_steps=5),
        hopping_atom_index=0,
        reaction_tangent=np.array([1.0, 0.0, 0.0]),
    )
    assert_no_raw_coordinates(bundle)
    assert bundle["problem_profile"] == "neb_barrier"
    assert bundle["active_run"]["final_primary_metric"] < bundle["passive_run"]["final_primary_metric"]
    assert bundle["summary"]["harmful_interventions"] == 0


@pytest.mark.unit
def test_live_hook_async_background_streaming_and_counterfactual_shadow(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    import lupine_distill_runtime.simulator_plugin as sp
    from ase.optimize import FIRE

    pushed: list[tuple[str, dict[str, object]]] = []

    def _fake_push(
        comparison: dict[str, object],
        *,
        worker_url: str,
        tenant_token: str,
        run_id: str | None = None,
        runner_revision: str = "",
        source_commit: str = "",
        device_provenance: dict[str, object] | None = None,
    ) -> dict[str, object]:
        assert_no_raw_coordinates(comparison)
        rid = str(run_id or "auto")
        pushed.append((rid, comparison))
        return {"run_id": rid, "run_status": "completed", "receipt_id": f"rcpt-{len(pushed)}"}

    monkeypatch.setattr(sp, "push_simulator_comparison_to_cloudflare", _fake_push)

    atoms = bulk("Cu", "fcc", a=3.615, cubic=True) * (2, 2, 2)
    del atoms[0]
    rng = np.random.default_rng(19)
    atoms.positions += rng.normal(0.0, 0.04, size=atoms.positions.shape)
    atoms.calc = EMT()

    adapter = _make_noisy_tf32_like_adapter(can_upgrade=True)
    dyn = FIRE(atoms, logfile=None)
    with LupineLiveHook.attach(
        dyn,
        atoms,
        model="grace-2l-oam-l",
        mode="active",
        adapter=adapter,
        hardware_label="Tesla T4 (sm_75, CUDA 12.8)",
        worker_url="https://durable-control.example.invalid",
        tenant_token="tenant_placeholder_token",
        run_id="live-unit-hook",
        stream_every_steps=4,
        async_stream=True,
        thresholds=PluginThresholds(target_fmax_ev_per_a=0.002, t4_erasure_trigger_mev=0.10),
    ) as hook:
        dyn.run(fmax=0.015, steps=14)

    assert len(hook.cloud_receipts) >= 2
    assert pushed[-1][0].endswith("-final")
    final_bundle = hook.to_comparison_bundle()
    assert_no_raw_coordinates(final_bundle)
    assert final_bundle["hardware_label"] == "Tesla T4 (sm_75, CUDA 12.8)"
    assert final_bundle["passive_run"]["precision_policy"] == "counterfactual_fp32_readout_shadow_floor"
    assert len(final_bundle["passive_run"]["frames"]) == len(final_bundle["active_run"]["frames"])


@pytest.mark.unit
def test_stream_live_side_by_side_relaxation_emits_incremental_checkpoints(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    import lupine_distill_runtime.simulator_plugin as sp

    snapshots: list[tuple[int, str]] = []
    cloud_pushes: list[str] = []

    def _fake_push(
        comparison: dict[str, object],
        *,
        worker_url: str,
        tenant_token: str,
        run_id: str | None = None,
        runner_revision: str = "",
        source_commit: str = "",
        device_provenance: dict[str, object] | None = None,
    ) -> dict[str, object]:
        assert_no_raw_coordinates(comparison)
        rid = str(run_id or "auto")
        cloud_pushes.append(rid)
        return {"run_id": rid, "run_status": "completed"}

    monkeypatch.setattr(sp, "push_simulator_comparison_to_cloudflare", _fake_push)

    atoms = bulk("Cu", "fcc", a=3.615, cubic=True) * (2, 2, 2)
    del atoms[0]
    atoms.positions[0] += np.array([0.14, -0.09, 0.05])

    def _on_snap(step_no: int, snap: dict[str, object]) -> None:
        assert_no_raw_coordinates(snap)
        active = snap["active_run"]
        assert isinstance(active, dict)
        snapshots.append((step_no, str(active["termination_reason"])))

    bundle = sp.stream_live_side_by_side_relaxation(
        comparison_id="unit-live-side-by-side",
        problem_title="Live Side-by-Side Cu Defect Stream",
        initial_atoms=atoms,
        passive_adapter=_make_noisy_tf32_like_adapter(can_upgrade=False),
        active_adapter=_make_noisy_tf32_like_adapter(can_upgrade=True),
        hardware_label="NVIDIA A100-SXM4-40GB (sm_80, CUDA 12.8)",
        max_steps=36,
        thresholds=PluginThresholds(target_fmax_ev_per_a=0.002, stall_window_steps=5),
        worker_url="https://durable-control.example.invalid",
        tenant_token="tenant_placeholder_token",
        run_id="live-sbs-unit",
        stream_every_steps=8,
        async_stream=False,
        on_snapshot=_on_snap,
    )

    assert len(snapshots) >= 3
    assert snapshots[0][0] == 1
    assert snapshots[0][1] == "live_session_in_progress"
    assert snapshots[-1][1] != "live_session_in_progress"
    assert len(cloud_pushes) == len(snapshots)
    assert "-s0001-" in cloud_pushes[0]
    assert cloud_pushes[-1].endswith("-final")
    assert bundle["active_run"]["final_primary_metric"] < bundle["passive_run"]["final_primary_metric"]
    assert bundle["summary"]["harmful_interventions"] == 0


@pytest.mark.unit
def test_phase2_ptx_int32_stride_and_tf32_guards_detect_and_mitigate_hazards() -> None:
    # 1. Exact foundation int32 stride wraparound thresholds match TensorLean Phase 2 sm_90 proofs
    assert FOUNDATION_INT32_STRIDE_ATOM_LIMITS["esen"] == 4279
    assert FOUNDATION_INT32_STRIDE_ATOM_LIMITS["uma"] == 4279
    assert FOUNDATION_INT32_STRIDE_ATOM_LIMITS["orb"] == 34952
    assert FOUNDATION_INT32_STRIDE_ATOM_LIMITS["mace"] == 46603
    assert FOUNDATION_INT32_STRIDE_ATOM_LIMITS["upet"] == 83886
    assert FOUNDATION_INT32_STRIDE_ATOM_LIMITS["grace"] == 83886
    assert resolve_int32_stride_atom_limit("mace-mpa-0") == ("mace", 46603)
    assert resolve_int32_stride_atom_limit("pet-mad-s-1.6.0") == ("upet", 83886)
    assert resolve_int32_stride_atom_limit("eSEN-30M-OAM") == ("esen", 4279)

    # 2. An 86-structure TorchSim batch of 50-atom supercells (4,300 effective atoms >= 4,279)
    # wraps signed int32 flat edge pointers in eSEN/UMA-L and stalls under one-pass TF32
    hazard_audit = audit_open_backend_ptx_hazards(
        atom_count=50,
        batch_structures=86,
        model_name="eSEN-30M-OAM",
        problem_profile="relaxation",
        target_fmax_ev_per_a=0.001,
        allow_tf32=True,
        precision_label="float32-high (TF32)",
        edge_index_dtype="int32",
    )
    assert hazard_audit["effective_atoms"] == 4300
    assert hazard_audit["requires_int64_edge_stride"] is True
    assert hazard_audit["int32_stride_hazard"] is True
    assert hazard_audit["tf32_stall_hazard"] is True
    assert "t4_int32_edge_stride_overflow_risk" in hazard_audit["flags"]
    assert "t4_onepass_tf32_force_stall_risk" in hazard_audit["flags"]
    assert (
        "jet_hermite_receiver_gather_fp64@sm90_86b05edb00"
        in hazard_audit["verified_ptx_certificates"]
    )
    assert (
        "tf32x3_multisplit_force_dot4_fp32@sm90_5b82195d7c"
        in hazard_audit["verified_ptx_certificates"]
    )

    # 3. promote_edge_indices_to_int64 converts int32/uint32 graph buffers on SimState & dicts
    graph_dict = {
        "edge_index": np.array([[0, 1, 2], [1, 2, 0]], dtype=np.int32),
        "neighbors": np.array([1, 2, 0], dtype=np.uint32),
        "weights": np.array([0.5, 0.5, 0.5], dtype=np.float64),
    }
    promoted_dict, count_dict = promote_edge_indices_to_int64(graph_dict)
    assert count_dict == 2
    assert promoted_dict["edge_index"].dtype == np.int64
    assert promoted_dict["neighbors"].dtype == np.int64
    assert promoted_dict["weights"].dtype == np.float64

    class _DummySimState:
        def __init__(self) -> None:
            self.positions = np.zeros((47000, 3), dtype=np.float32)
            self.row = np.arange(47000, dtype=np.int32)
            self.col = np.arange(47000, dtype=np.int32)

    dummy_state = _DummySimState()
    adapter = PotentialAdapter.from_ase_calculator(EMT(), precision_label="float32-high (TF32)")
    passive_plugin = LupineTorchSimPlugin(
        adapter, mode="passive", problem_profile="relaxation", model_name="mace-mpa-0"
    )
    passive_audit = passive_plugin.audit_ptx_guards(dummy_state, allow_tf32=True)
    assert passive_audit["int32_stride_hazard"] is True
    assert dummy_state.row.dtype == np.int32

    active_plugin = LupineTorchSimPlugin(
        adapter, mode="active", problem_profile="relaxation", model_name="mace-mpa-0"
    )
    active_audit = active_plugin.audit_ptx_guards(dummy_state, allow_tf32=False)
    assert active_audit["int32_stride_hazard"] is False
    assert active_audit["edge_index_dtype"] == "int64"
    assert dummy_state.row.dtype == np.int64
    assert dummy_state.col.dtype == np.int64
    assert adapter.promoted_int64_index_tensors == 2
    assert "promoted_2_edge_index_buffers_to_int64" in active_audit["mitigations_applied"]


def _recv_exact(sock: object, n_bytes: int) -> bytes:
    import socket as _socket

    assert isinstance(sock, _socket.socket)
    chunks: list[bytes] = []
    rem = n_bytes
    while rem > 0:
        part = sock.recv(rem)
        if not part:
            raise AssertionError(f"Unexpected EOF with {rem} bytes remaining")
        chunks.append(part)
        rem -= len(part)
    return b"".join(chunks)


def _read_ws_binary_frame(sock: object) -> tuple[int, bytes]:
    import struct

    hdr2 = _recv_exact(sock, 2)
    opcode_byte = hdr2[0]
    assert (hdr2[1] & 0x80) == 0, "Server-to-client RFC-6455 frames must be unmasked"
    length_code = hdr2[1] & 0x7F
    if length_code <= 125:
        payload_len = length_code
    elif length_code == 126:
        (payload_len,) = struct.unpack("!H", _recv_exact(sock, 2))
    else:
        (payload_len,) = struct.unpack("!Q", _recv_exact(sock, 8))
    return opcode_byte, _recv_exact(sock, payload_len)


@pytest.mark.unit
def test_encode_lpt1_trajectory_header_alignment_and_quantization() -> None:
    import struct

    # 5 atoms (odd atom count exercises pad4(5)=8, pad4(30)=32, pad4(15)=16)
    z = np.array([29, 29, 29, 14, 6], dtype=np.int64)
    cell0 = np.array([[10.0, 0.0, 0.0], [0.0, 10.0, 0.0], [0.0, 0.0, 10.0]], dtype=np.float64)
    pos0 = np.array(
        [
            [0.0, 0.0, 0.0],
            [1.8, 1.8, 0.0],
            [1.8, 0.0, 1.8],
            [0.0, 1.8, 1.8],
            [3.6, 3.6, 3.6],
        ],
        dtype=np.float64,
    )
    init_sha = "deadbeefcafebabe0123456789abcdef0123456789abcdef0123456789abcdef"
    frame_sha1 = "feedface112233445566778899aabbccddeeff00112233445566778899aabbcc"

    deformed_cell = cell0.copy()
    deformed_cell[1, 0] = 0.25  # bx = 0.25 -> triggers HAS_DEFORMING_CELL (0x0004)
    pos1 = pos0.copy()
    pos1[0] = np.array([0.32, -0.18, 0.09])
    t4_vec = np.array(
        [
            [0.12, -0.09, 0.0],
            [0.0, 0.02, -0.01],
            [-0.03, 0.0, 0.01],
            [0.01, 0.01, -0.02],
            [0.0, 0.0, 0.0],
        ],
        dtype=np.float64,
    )
    gammas = np.array([0.20, 0.60, 1.00, 1.80, 2.50], dtype=np.float64)

    blob = encode_lpt1_trajectory(
        atomic_numbers=z,
        cell0=cell0,
        pos0=pos0,
        initial_structure_commitment_sha256=init_sha,
        passive_frames=[
            {
                "step": 0,
                "positions": pos0,
                "cell": cell0,
                "structure_commitment_sha256": init_sha,
            }
        ],
        active_frames=[
            {
                "step": 0,
                "positions": pos0,
                "cell": cell0,
                "structure_commitment_sha256": init_sha,
            },
            {
                "step": 7,
                "positions": pos1,
                "cell": deformed_cell,
                "t4_force_vectors": t4_vec,
                "calm_gamma": gammas,
                "structure_commitment_sha256": frame_sha1,
            },
        ],
        pbc=True,
    )

    assert len(blob) % 4 == 0
    (
        magic,
        ver,
        flags,
        n_atoms,
        n_passive,
        n_active,
        pbc_mask,
        pos_scale_a,
        prefix12,
    ) = struct.unpack("<4sHHHHHHf12s", blob[:32])
    assert magic == LPT1_MAGIC
    assert ver == 1
    assert flags == (
        LPT1_FLAG_HAS_T4_VECTORS | LPT1_FLAG_HAS_CALM_GAMMA | LPT1_FLAG_HAS_DEFORMING_CELL
    )
    assert (n_atoms, n_passive, n_active, pbc_mask) == (5, 1, 2, 7)
    assert pos_scale_a >= 1e-6
    assert prefix12 == bytes.fromhex(init_sha[:24])

    # Anchor block: atomic_numbers padded to 8 B (3 trailing 0x00 bytes), cell0 (36 B), pos0 (60 B)
    assert blob[32:40] == bytes([29, 29, 29, 14, 6, 0, 0, 0])
    anchor_end = 32 + 8 + 36 + (12 * 5)
    # Keyframe size: 16 hdr + 36 cell + 32 disp (pad4(30)) + 16 t4 (pad4(15)) + 8 calm (pad4(5)) = 108 B
    kf_size = 16 + 36 + 32 + 16 + 8
    assert len(blob) == anchor_end + 3 * kf_size

    kf2 = blob[anchor_end + 2 * kf_size : anchor_end + 3 * kf_size]
    step_u16, reserved_u16, f_t4_max, sha8 = struct.unpack("<HHf8s", kf2[:16])
    assert (step_u16, reserved_u16) == (7, 0)
    assert abs(f_t4_max - 0.15) < 1e-6  # sqrt(0.12^2 + (-0.09)^2) == 0.15
    assert sha8 == bytes.fromhex(frame_sha1[:16])

    # Verify disp padding trailing 2 bytes are 0x00 and reconstructed pos1[0] matches
    disp_block = kf2[16 + 36 : 16 + 36 + 32]
    assert disp_block[30:32] == b"\x00\x00"
    disp_vals = np.frombuffer(disp_block[:30], dtype="<i2").reshape(5, 3)
    recon_pos0 = pos0.astype(np.float32) + disp_vals.astype(np.float32) * pos_scale_a
    assert np.max(np.abs(recon_pos0 - pos1.astype(np.float32))) <= pos_scale_a + 1e-6

    # Verify calm_q quantization: [0.20, 0.60, 1.00, 1.80, 2.50] / 0.02 -> [10, 30, 50, 90, 125, 0, 0, 0]
    calm_block = kf2[16 + 36 + 32 + 16 :]
    assert calm_block == bytes([10, 30, 50, 90, 125, 0, 0, 0])


@pytest.mark.unit
def test_lupine_live_hook_on_site_lptraj_0600_and_loopback_ws_capability_gate(
    tmp_path: object,
) -> None:
    import base64
    import hashlib
    import json
    import socket
    import struct
    from pathlib import Path
    from urllib.parse import parse_qs

    from ase.optimize import FIRE

    assert isinstance(tmp_path, Path)
    traj_path = tmp_path / "live_onsite.lptraj"

    atoms = bulk("Cu", "fcc", a=3.615, cubic=True) * (2, 2, 2)
    del atoms[0]  # 31 atoms (odd atom count exercises all 4-byte padding paths!)
    rng = np.random.default_rng(23)
    atoms.positions += rng.normal(0.0, 0.045, size=atoms.positions.shape)
    atoms.calc = EMT()

    adapter = _make_noisy_tf32_like_adapter(can_upgrade=True)
    adapter.last_native_uq_gamma_per_atom = np.linspace(0.24, 1.48, len(atoms))
    adapter.last_native_uq_gamma = 1.48

    dyn = FIRE(atoms, logfile=None)
    hook = LupineLiveHook.attach(
        dyn,
        atoms,
        model="grace-2l-oam-l",
        mode="active",
        adapter=adapter,
        thresholds=PluginThresholds(target_fmax_ev_per_a=0.002, t4_erasure_trigger_mev=0.10),
        on_site_traj_path=traj_path,
        on_site_ws_port=0,
    )
    try:
        assert hook.on_site_ws_port is not None and hook.on_site_ws_port > 0
        assert hook.on_site_ws_cap is not None and len(hook.on_site_ws_cap) == 64
        assert hook.on_site_ws_fragment == (
            f"#on_site_ws=127.0.0.1:{hook.on_site_ws_port}&cap={hook.on_site_ws_cap}"
        )
        frag_params = parse_qs(hook.on_site_ws_fragment.lstrip("#"))
        assert frag_params["on_site_ws"] == [f"127.0.0.1:{hook.on_site_ws_port}"]
        assert frag_params["cap"] == [hook.on_site_ws_cap]

        # 1. Wrong capability token MUST be rejected with HTTP 403 Forbidden and 0 LPT1 bytes
        with socket.create_connection(("127.0.0.1", hook.on_site_ws_port), timeout=5.0) as bad_sock:
            bad_req = (
                f"GET /onsite?cap={'0' * 64} HTTP/1.1\r\n"
                f"Host: 127.0.0.1:{hook.on_site_ws_port}\r\n"
                "Upgrade: websocket\r\n"
                "Connection: Upgrade\r\n"
                "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n"
                "Sec-WebSocket-Version: 13\r\n\r\n"
            ).encode("ascii")
            bad_sock.sendall(bad_req)
            bad_resp = b""
            while True:
                part = bad_sock.recv(1024)
                if not part:
                    break
                bad_resp += part
            assert bad_resp.startswith(b"HTTP/1.1 403 Forbidden")
            assert LPT1_MAGIC not in bad_resp

        # 2. Valid capability token upgrades cleanly and streams binary LPT1 frames live
        with socket.create_connection(("127.0.0.1", hook.on_site_ws_port), timeout=5.0) as ws_sock:
            ws_key = "dGhlIHNhbXBsZSBub25jZQ=="
            expected_accept = base64.b64encode(
                hashlib.sha1(
                    (ws_key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").encode("ascii")
                ).digest()
            ).decode("ascii")
            ok_req = (
                f"GET /onsite?cap={hook.on_site_ws_cap} HTTP/1.1\r\n"
                f"Host: 127.0.0.1:{hook.on_site_ws_port}\r\n"
                "Upgrade: websocket\r\n"
                "Connection: Upgrade\r\n"
                f"Sec-WebSocket-Key: {ws_key}\r\n"
                "Sec-WebSocket-Version: 13\r\n\r\n"
            ).encode("ascii")
            ws_sock.sendall(ok_req)
            resp_hdr = b""
            while b"\r\n\r\n" not in resp_hdr:
                resp_hdr += _recv_exact(ws_sock, 1)
            hdr_txt = resp_hdr.decode("ascii")
            assert hdr_txt.startswith("HTTP/1.1 101 Switching Protocols")
            assert f"Sec-WebSocket-Accept: {expected_accept}" in hdr_txt

            dyn.run(fmax=0.02, steps=8)

            streamed_frames: list[bytes] = []
            for _ in range(hook.step_index):
                opcode, payload = _read_ws_binary_frame(ws_sock)
                assert opcode == 0x82
                assert payload[:4] == LPT1_MAGIC
                assert len(payload) % 4 == 0
                streamed_frames.append(payload)

            assert len(streamed_frames) == hook.step_index

        # 3. Late-connecting authenticated client immediately receives latest LPT1 snapshot
        with socket.create_connection(("127.0.0.1", hook.on_site_ws_port), timeout=5.0) as late_sock:
            late_req = (
                f"GET /onsite?cap={hook.on_site_ws_cap} HTTP/1.1\r\n"
                f"Host: 127.0.0.1:{hook.on_site_ws_port}\r\n"
                "Upgrade: websocket\r\n"
                "Connection: Upgrade\r\n"
                "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n"
                "Sec-WebSocket-Version: 13\r\n\r\n"
            ).encode("ascii")
            late_sock.sendall(late_req)
            late_hdr = b""
            while b"\r\n\r\n" not in late_hdr:
                late_hdr += _recv_exact(late_sock, 1)
            assert late_hdr.startswith(b"HTTP/1.1 101 Switching Protocols")
            opcode_late, latest_ws_blob = _read_ws_binary_frame(late_sock)
            assert opcode_late == 0x82

        # 4. Verify 0o600 .lptraj file permissions & byte-exact match with latest WebSocket payload
        assert traj_path.is_file()
        assert (traj_path.stat().st_mode & 0o777) == 0o600
        disk_blob = traj_path.read_bytes()
        assert disk_blob == latest_ws_blob
        assert disk_blob == streamed_frames[-1]

        magic, ver, flags, n_atoms, n_passive, n_active, pbc_mask, _scale, prefix12 = struct.unpack(
            "<4sHHHHHHf12s", disk_blob[:32]
        )
        assert (magic, ver, n_atoms, pbc_mask) == (LPT1_MAGIC, 1, 31, 7)
        assert n_passive == hook.step_index and n_active == hook.step_index
        assert (flags & LPT1_FLAG_HAS_T4_VECTORS) != 0
        assert (flags & LPT1_FLAG_HAS_CALM_GAMMA) != 0

        # 5. Paired comparison JSON MUST remain 100% coordinate-free and leak zero capability tokens
        doc = hook.to_comparison_doc()
        assert_no_raw_coordinates(doc)
        assert prefix12 == bytes.fromhex(doc["initial_structure_commitment_sha256"][:24])
    finally:
        final_doc = hook.finalize()

    assert_no_raw_coordinates(final_doc)
    serialized = json.dumps(final_doc)
    assert "positions" not in serialized
    assert str(hook.on_site_ws_cap) not in serialized
