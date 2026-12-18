from __future__ import annotations

import json
from pathlib import Path
from types import SimpleNamespace

import lupine_distill_runtime.policy_engine as policy_engine_module
import numpy as np
import pytest
from lupine_distill_runtime.direction_gate import ROUND3_FROZEN_CAP_VERSION
from lupine_distill_runtime.policy_engine import (
    AutoPolicyEngine,
    PythonPolicyEngine,
    RustPolicyEngine,
    _resolve_distill_bin,
    build_policy_engine,
)
from lupine_distill_runtime.session import DistillSupportModel

pytestmark = pytest.mark.unit


class _PlainBiasSupport:
    correction = {"energy_bias_ev_per_atom": 0.01}
    diagnostics: dict = {}

    def correction_evidence(self):
        return dict(self.correction)

    def correct_prediction(self, prediction):
        return dict(prediction), [{"action": "accept", "reason": "bias_applied"}]


class _GatedSupport(_PlainBiasSupport):
    correction = {
        "direction_gated_correction_v1": {
            "schema": "lupine.distill.direction_gate.v1",
            "cells": {"energy:default": {"applied": True, "b": 1.1, "s": 0.02, "n_calibration": 3}},
        }
    }

    def correction_evidence(self):
        return dict(self.correction)


def _engine_with_fake_rust(tmp_path: Path, monkeypatch, calls: list) -> AutoPolicyEngine:
    distill_bin = tmp_path / "distill"
    distill_bin.write_text("test double", encoding="utf-8")

    def fake_run(argv, **_kwargs):
        calls.append(argv)
        if "--request-jsonl" in argv:
            requests = [
                json.loads(line)
                for line in Path(argv[argv.index("--request-jsonl") + 1]).read_text().splitlines()
            ]
            output_path = Path(argv[argv.index("--output") + 1])
            output_path.write_text(
                "".join(
                    json.dumps(
                        {
                            "corrected_prediction": request["prediction"],
                            "actions": [{"action": "accept", "reason": "runtime_guards_passed"}],
                            "decision": "accept",
                            "refused": False,
                        }
                    )
                    + "\n"
                    for request in requests
                ),
                encoding="utf-8",
            )
            return SimpleNamespace(returncode=0, stderr="", stdout="")
        request_path = Path(argv[argv.index("--request") + 1])
        request = json.loads(request_path.read_text(encoding="utf-8"))
        return SimpleNamespace(
            returncode=0,
            stderr="",
            stdout=json.dumps(
                {
                    "corrected_prediction": request["prediction"],
                    "actions": [{"action": "accept", "reason": "runtime_guards_passed"}],
                    "decision": "accept",
                    "refused": False,
                }
            ),
        )

    monkeypatch.setattr(policy_engine_module.subprocess, "run", fake_run)
    return AutoPolicyEngine(profile="accuracy", distill_bin=distill_bin)


def test_direction_gated_support_routes_to_rust_when_available(tmp_path, monkeypatch) -> None:
    """When the Rust distill binary is present, AutoPolicyEngine routes
    direction_gated_correction_v1 directly through RustPolicyEngine."""
    calls: list = []
    engine = _engine_with_fake_rust(tmp_path, monkeypatch, calls)
    single = engine.decide(
        row_id="energy_volume",
        mlip_id="chgnet",
        prediction={"material_id": "Ni-fcc", "energy_ev_per_atom": -5.0},
        support_model=_GatedSupport(),
    )
    decisions = engine.decide_many(
        row_id="energy_volume",
        mlip_id="chgnet",
        predictions=[{"material_id": "Ni-fcc", "energy_ev_per_atom": -5.0}],
        support_model=_GatedSupport(),
    )
    assert len(calls) == 2, "rust binary must be invoked for single and batch gated decisions"
    assert single.policy_engine == "rust"
    assert single.engine_used == "rust"
    assert len(decisions) == 1
    assert decisions[0].policy_engine == "rust"
    assert decisions[0].engine_used == "rust"
    assert "route_reason" not in decisions[0].raw


def test_direction_gated_support_falls_back_when_binary_unavailable(tmp_path) -> None:
    """When the distill binary path is absent, AutoPolicyEngine falls back
    gracefully to PythonPolicyEngine."""
    missing_bin = tmp_path / "missing-distill-bin"
    support_model = DistillSupportModel.fit(
        "energy_volume",
        [
            {
                "structure_id": "a1",
                "class": "inflation_ok",
                "energy_ev_per_atom": 1.3,
                "reference": {"energy_ev_per_atom": 1.0},
            },
            {
                "structure_id": "a2",
                "class": "inflation_ok",
                "energy_ev_per_atom": 2.8,
                "reference": {"energy_ev_per_atom": 2.0},
            },
            {
                "structure_id": "b1",
                "class": "wide_spread",
                "energy_ev_per_atom": 1.1,
                "reference": {"energy_ev_per_atom": 1.0},
            },
            {
                "structure_id": "b2",
                "class": "wide_spread",
                "energy_ev_per_atom": 2.4,
                "reference": {"energy_ev_per_atom": 2.0},
            },
        ],
    )
    engine = AutoPolicyEngine(profile="accuracy", distill_bin=missing_bin)
    assert engine.rust.available is False
    assert engine.name == "python_fallback"

    eval_predictions = [
        {"structure_id": "e1", "class": "inflation_ok", "energy_ev_per_atom": 6.75},
        {"structure_id": "e2", "class": "wide_spread", "energy_ev_per_atom": 5.0},
    ]
    single = engine.decide(
        row_id="energy_volume",
        mlip_id="chgnet",
        prediction=eval_predictions[0],
        support_model=support_model,
    )
    assert single.policy_engine == "python_fallback"
    assert single.engine_used == "python_fallback"
    assert single.raw["route_reason"] == "distill_binary_unavailable"
    assert abs(single.corrected_prediction["energy_ev_per_atom"] - 5.0) < 1e-12

    batch = engine.decide_many(
        row_id="energy_volume",
        mlip_id="chgnet",
        predictions=eval_predictions,
        support_model=support_model,
    )
    assert [d.engine_used for d in batch] == ["python_fallback", "python_fallback"]
    assert all(d.raw["route_reason"] == "distill_binary_unavailable" for d in batch)
    assert abs(batch[0].corrected_prediction["energy_ev_per_atom"] - 5.0) < 1e-12
    assert abs(batch[1].corrected_prediction["energy_ev_per_atom"] - 5.0) < 1e-12


def test_plain_bias_support_still_prefers_rust(tmp_path, monkeypatch) -> None:
    calls: list = []
    engine = _engine_with_fake_rust(tmp_path, monkeypatch, calls)
    decisions = engine.decide_many(
        row_id="energy_volume",
        mlip_id="chgnet",
        predictions=[{"material_id": "Ni-fcc", "energy_ev_per_atom": -5.0}],
        support_model=_PlainBiasSupport(),
    )
    assert len(calls) == 1, "rust remains the default for un-gated support"
    assert decisions[0].policy_engine != "python_fallback" or "route_reason" not in decisions[0].raw


@pytest.mark.parametrize(
    "factory",
    [
        pytest.param(lambda **kwargs: RustPolicyEngine(**kwargs), id="rust"),
        pytest.param(lambda **kwargs: AutoPolicyEngine(profile="accuracy", **kwargs), id="auto"),
        pytest.param(
            lambda **kwargs: build_policy_engine(
                "rust", profile="accuracy", env_field_report_path=None, **kwargs
            ),
            id="builder",
        ),
    ],
)
def test_binary_configuration_accepts_legacy_input_and_stores_canonical(tmp_path, factory):
    binary = tmp_path / "distill"
    for kwargs in (
        {"distill_bin": binary},
        {"atlas_distill_bin": binary},
        {"distill_bin": binary, "atlas_distill_bin": str(binary)},
    ):
        engine = factory(**kwargs)
        rust = getattr(engine, "rust", engine)
        assert rust.distill_bin == binary
        assert not hasattr(rust, "atlas_distill_bin")
    with pytest.raises(ValueError, match="conflicting distill_bin"):
        factory(distill_bin=binary, atlas_distill_bin=tmp_path / "other")


def test_binary_environment_accepts_legacy_and_rejects_conflicts(tmp_path, monkeypatch):
    canonical = tmp_path / "distill"
    monkeypatch.delenv("DISTILL_BIN", raising=False)
    monkeypatch.setenv("ATLAS_DISTILL_BIN", str(canonical))
    assert RustPolicyEngine().distill_bin == canonical
    monkeypatch.setenv("DISTILL_BIN", str(canonical))
    assert RustPolicyEngine().distill_bin == canonical
    monkeypatch.setenv("DISTILL_BIN", str(tmp_path / "other"))
    with pytest.raises(ValueError, match="conflicting DISTILL_BIN"):
        RustPolicyEngine()


def test_explicit_binary_overrides_environment(tmp_path, monkeypatch):
    monkeypatch.setenv("ATLAS_DISTILL_BIN", str(tmp_path / "legacy"))
    monkeypatch.delenv("DISTILL_BIN", raising=False)
    assert RustPolicyEngine(distill_bin=tmp_path / "distill").distill_bin == tmp_path / "distill"


def test_default_binary_discovery_uses_distill(tmp_path, monkeypatch):
    monkeypatch.delenv("DISTILL_BIN", raising=False)
    monkeypatch.delenv("ATLAS_DISTILL_BIN", raising=False)
    commands = []
    monkeypatch.setattr(
        policy_engine_module.shutil, "which", lambda command: commands.append(command)
    )
    engine = RustPolicyEngine()
    assert commands == ["distill"]
    executable = "distill.exe" if policy_engine_module.os.name == "nt" else "distill"
    assert engine.distill_bin == policy_engine_module._repo_root() / "distill" / "target" / "debug" / executable


def _compiled_distill_bin() -> Path:
    distill_bin = _resolve_distill_bin()
    if not distill_bin.is_file():
        pytest.skip(f"compiled Rust distill binary not available at {distill_bin}")
    return distill_bin


def _assert_direction_gate_action_parity(
    rust_actions: list[dict], py_actions: list[dict]
) -> None:
    rust_gate = [a for a in rust_actions if a.get("gate") == "direction_gate"]
    py_gate = [a for a in py_actions if a.get("gate") == "direction_gate"]
    assert len(rust_gate) == len(py_gate) == 1
    r_act, p_act = rust_gate[0], py_gate[0]
    assert r_act["action"] == p_act["action"]
    assert r_act["field"] == p_act["field"]
    assert r_act["class"] == p_act["class"]
    assert r_act["n_calibration"] == p_act["n_calibration"]
    assert r_act["cap_version"] == p_act["cap_version"]
    assert r_act["theorem_refs"] == p_act["theorem_refs"]
    if p_act["b"] is None:
        assert r_act["b"] is None
    else:
        assert abs(float(r_act["b"]) - float(p_act["b"])) < 1e-12
    if p_act["s"] is None:
        assert r_act["s"] is None
    else:
        assert abs(float(r_act["s"]) - float(p_act["s"])) < 1e-12
    if p_act["action"] == "skip_correction":
        assert r_act["applied"] is False
        assert r_act["reason"] == p_act["reason"]
        assert r_act["abstain_reason"] == p_act["abstain_reason"]
        if p_act["theorem_refs"]:
            assert r_act["theorem_ref"] == p_act["theorem_refs"][0]
    else:
        assert r_act["applied"] is True


def test_auto_engine_rust_vs_python_parity_direction_gate_regimes() -> None:
    """End-to-end parity (< 1e-12) between AutoPolicyEngine (Rust) and
    PythonPolicyEngine across inflation-admitted, deflation-admitted,
    mixed-sign-refused, wide-spread-refused, floor-refused, and unknown-class
    cases, including when ribbon_residual_correction_v1 is co-fitted."""
    distill_bin = _compiled_distill_bin()
    support_predictions = [
        # 1. inflation_admitted: ratios [1.3, 1.35, 1.4] -> b=1.35, s=0.1, b-1=0.35 > 2s=0.2
        {"structure_id": "inf1", "class": "inflation_admitted", "energy_ev_per_atom": -1.3, "reference": {"energy_ev_per_atom": -1.0}},
        {"structure_id": "inf2", "class": "inflation_admitted", "energy_ev_per_atom": -2.7, "reference": {"energy_ev_per_atom": -2.0}},
        {"structure_id": "inf3", "class": "inflation_admitted", "energy_ev_per_atom": -4.2, "reference": {"energy_ev_per_atom": -3.0}},
        # 2. deflation_admitted: ratios [0.5, 0.525, 0.55] -> b=0.525, s=0.05, 1-b=0.475 > 3s=0.15, b>=0.5
        {"structure_id": "def1", "class": "deflation_admitted", "energy_ev_per_atom": -0.5, "reference": {"energy_ev_per_atom": -1.0}},
        {"structure_id": "def2", "class": "deflation_admitted", "energy_ev_per_atom": -1.05, "reference": {"energy_ev_per_atom": -2.0}},
        {"structure_id": "def3", "class": "deflation_admitted", "energy_ev_per_atom": -1.65, "reference": {"energy_ev_per_atom": -3.0}},
        # 3. mixed_sign_hi: ratios [1.2, 0.9] -> b=1.05 > 1, direction refused
        {"structure_id": "mixh1", "class": "mixed_sign_hi", "energy_ev_per_atom": -1.2, "reference": {"energy_ev_per_atom": -1.0}},
        {"structure_id": "mixh2", "class": "mixed_sign_hi", "energy_ev_per_atom": -1.8, "reference": {"energy_ev_per_atom": -2.0}},
        # 4. mixed_sign_lo: ratios [0.8, 1.05] -> b=0.925 < 1, direction refused
        {"structure_id": "mixl1", "class": "mixed_sign_lo", "energy_ev_per_atom": -0.8, "reference": {"energy_ev_per_atom": -1.0}},
        {"structure_id": "mixl2", "class": "mixed_sign_lo", "energy_ev_per_atom": -2.1, "reference": {"energy_ev_per_atom": -2.0}},
        # 5. mixed_sign_eq: ratios [0.9, 1.1] -> b=1.0, direction refused (both theorem refs)
        {"structure_id": "mixe1", "class": "mixed_sign_eq", "energy_ev_per_atom": -0.9, "reference": {"energy_ev_per_atom": -1.0}},
        {"structure_id": "mixe2", "class": "mixed_sign_eq", "energy_ev_per_atom": -2.2, "reference": {"energy_ev_per_atom": -2.0}},
        # 6. wide_spread_inflation: ratios [1.1, 1.2] -> b=1.15, s=0.1, 0.15 <= 0.2 -> theorem_cap
        {"structure_id": "wsi1", "class": "wide_spread_inflation", "energy_ev_per_atom": -1.1, "reference": {"energy_ev_per_atom": -1.0}},
        {"structure_id": "wsi2", "class": "wide_spread_inflation", "energy_ev_per_atom": -2.4, "reference": {"energy_ev_per_atom": -2.0}},
        # 7. wide_spread_deflation: ratios [0.7, 0.8] -> b=0.75, s=0.1, 0.25 <= 0.3 -> theorem_cap
        {"structure_id": "wsd1", "class": "wide_spread_deflation", "energy_ev_per_atom": -0.7, "reference": {"energy_ev_per_atom": -1.0}},
        {"structure_id": "wsd2", "class": "wide_spread_deflation", "energy_ev_per_atom": -1.6, "reference": {"energy_ev_per_atom": -2.0}},
        # 8. floor_refused_deflation: ratios [0.3, 0.32] -> b=0.31 < 0.5 -> theorem_cap
        {"structure_id": "flr1", "class": "floor_refused_deflation", "energy_ev_per_atom": -0.3, "reference": {"energy_ev_per_atom": -1.0}},
        {"structure_id": "flr2", "class": "floor_refused_deflation", "energy_ev_per_atom": -0.64, "reference": {"energy_ev_per_atom": -2.0}},
    ]
    support_model = DistillSupportModel.fit("energy_volume", support_predictions)
    assert "direction_gated_correction_v1" in support_model.candidate_correction
    assert "ribbon_residual_correction_v1" in support_model.candidate_correction

    eval_predictions = [
        {"structure_id": "e_inf", "class": "inflation_admitted", "energy_ev_per_atom": -6.75},
        {"structure_id": "e_def", "class": "deflation_admitted", "energy_ev_per_atom": -2.625},
        {"structure_id": "e_mixh", "class": "mixed_sign_hi", "energy_ev_per_atom": -4.2},
        {"structure_id": "e_mixl", "class": "mixed_sign_lo", "energy_ev_per_atom": -3.7},
        {"structure_id": "e_mixe", "class": "mixed_sign_eq", "energy_ev_per_atom": -5.1},
        {"structure_id": "e_wsi", "class": "wide_spread_inflation", "energy_ev_per_atom": -4.6},
        {"structure_id": "e_wsd", "class": "wide_spread_deflation", "energy_ev_per_atom": -3.0},
        {"structure_id": "e_flr", "class": "floor_refused_deflation", "energy_ev_per_atom": -1.55},
        {"structure_id": "e_unseen", "class": "unseen_class", "energy_ev_per_atom": -4.0},
    ]

    auto_engine = AutoPolicyEngine(profile="accuracy", distill_bin=distill_bin)
    py_engine = PythonPolicyEngine("accuracy")

    rust_batch = auto_engine.decide_many(
        row_id="energy_volume",
        mlip_id="chgnet",
        predictions=eval_predictions,
        support_model=support_model,
    )
    py_batch = py_engine.decide_many(
        row_id="energy_volume",
        mlip_id="chgnet",
        predictions=eval_predictions,
        support_model=support_model,
    )
    assert len(rust_batch) == len(py_batch) == len(eval_predictions)

    for pred, rust_dec, py_dec in zip(eval_predictions, rust_batch, py_batch, strict=True):
        assert rust_dec.engine_used == "rust"
        assert rust_dec.policy_engine == "rust"
        assert rust_dec.decision == py_dec.decision
        assert rust_dec.refused == py_dec.refused
        rust_val = float(rust_dec.corrected_prediction["energy_ev_per_atom"])
        py_val = float(py_dec.corrected_prediction["energy_ev_per_atom"])
        assert abs(rust_val - py_val) < 1e-12, f"mismatch on {pred['class']}: {rust_val} vs {py_val}"
        _assert_direction_gate_action_parity(rust_dec.actions, py_dec.actions)

        rust_single = auto_engine.decide(
            row_id="energy_volume",
            mlip_id="chgnet",
            prediction=pred,
            support_model=support_model,
        )
        assert rust_single.engine_used == "rust"
        single_val = float(rust_single.corrected_prediction["energy_ev_per_atom"])
        assert abs(single_val - py_val) < 1e-12
        _assert_direction_gate_action_parity(rust_single.actions, py_dec.actions)


def test_auto_engine_rust_vs_python_parity_round3_frozen_and_tensors() -> None:
    """Verify Rust-vs-Python parity (< 1e-12) on round3-frozen borderline cap
    and multi-component force tensors."""
    distill_bin = _compiled_distill_bin()
    auto_engine = AutoPolicyEngine(profile="accuracy", distill_bin=distill_bin)
    py_engine = PythonPolicyEngine("accuracy")

    # Borderline ratios [1.15, 1.25] -> b=1.2, s=0.1: admitted under round3-frozen, refused under round4-v2
    borderline_support = [
        {"structure_id": "s1", "class": "A", "energy_ev_per_atom": 1.15, "reference": {"energy_ev_per_atom": 1.0}},
        {"structure_id": "s2", "class": "A", "energy_ev_per_atom": 2.5, "reference": {"energy_ev_per_atom": 2.0}},
    ]
    for cap_version in ("round4-v2", ROUND3_FROZEN_CAP_VERSION):
        model = DistillSupportModel.fit(
            "energy_volume", borderline_support, cap_version=cap_version
        )
        pred = {"structure_id": "e1", "class": "A", "energy_ev_per_atom": 6.0}
        r_dec = auto_engine.decide(
            row_id="energy_volume", mlip_id="chgnet", prediction=pred, support_model=model
        )
        p_dec = py_engine.decide(
            row_id="energy_volume", mlip_id="chgnet", prediction=pred, support_model=model
        )
        assert r_dec.engine_used == "rust"
        assert abs(
            float(r_dec.corrected_prediction["energy_ev_per_atom"])
            - float(p_dec.corrected_prediction["energy_ev_per_atom"])
        ) < 1e-12
        _assert_direction_gate_action_parity(r_dec.actions, p_dec.actions)

    # 2D force tensor scaling parity
    force_support = DistillSupportModel.fit(
        "forces",
        [
            {
                "structure_id": "f1",
                "class": "fcc",
                "forces_ev_per_angstrom": [[1.4, -2.8, 4.2]],
                "reference": {"forces_ev_per_angstrom": [[1.0, -2.0, 3.0]]},
            },
            {
                "structure_id": "f2",
                "class": "fcc",
                "forces_ev_per_angstrom": [[1.42, -2.84, 4.26]],
                "reference": {"forces_ev_per_angstrom": [[1.0, -2.0, 3.0]]},
            },
        ],
    )
    force_pred = {
        "structure_id": "fe1",
        "class": "fcc",
        "forces_ev_per_angstrom": [[2.82, -5.64, 8.46], [-1.41, 0.705, -2.115]],
    }
    r_force = auto_engine.decide(
        row_id="forces", mlip_id="chgnet", prediction=force_pred, support_model=force_support
    )
    p_force = py_engine.decide(
        row_id="forces", mlip_id="chgnet", prediction=force_pred, support_model=force_support
    )
    assert r_force.engine_used == "rust"
    r_arr = np.asarray(r_force.corrected_prediction["forces_ev_per_angstrom"], dtype=float)
    p_arr = np.asarray(p_force.corrected_prediction["forces_ev_per_angstrom"], dtype=float)
    assert r_arr.shape == p_arr.shape == (2, 3)
    assert float(np.max(np.abs(r_arr - p_arr))) < 1e-12
    _assert_direction_gate_action_parity(r_force.actions, p_force.actions)
