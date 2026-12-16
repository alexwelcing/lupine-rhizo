"""Check the active runtime and the actual Ni declarations without an archived relay.

The old small-strain comparison and the current calibration rule answer different
questions. In particular, the two models here are not a calibration set.
"""

from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess

import pytest

from lupine_distill_runtime.direction_gate import direction_gated_correction
from lupine_distill_runtime.events import RuntimeEventLog

LEAN = Path(__file__).resolve().parents[3] / "lean-spec"
SHEAR = LEAN / "OpenDistillationFactory" / "Materials" / "NeuralSymbolic"
SHAPES = LEAN / "LupineEvidence" / "Shapes" / "Certificates.lean"
# Literal deci-GPa from the historical Ni sweep. Inputs are independent of Lean.
SWEEP = {"mace_mp_0": (924, "reject"), "chgnet": (1012, "review")}
REFERENCE = 1247


def verdict(prediction: int, reference: int) -> str:
    return "reject" if 4 * abs(prediction - reference) > reference else "review"


@pytest.mark.unit
@pytest.mark.parametrize("prediction,expected", [
    (749, "reject"), (750, "review"), (751, "review"),
    (1249, "review"), (1250, "review"), (1251, "reject"),
])
def test_strict_rejection_both_directions(prediction, expected):
    assert verdict(prediction, 1000) == expected


def declaration(model: str) -> Path:
    return SHEAR / f"{model.capitalize()}ShearBound.lean"


def names(model: str) -> tuple[str, str]:
    _, status = SWEEP[model]
    prefix = f"Lupine.NeuralSymbolic.{model}.{model}_"
    return prefix + "curvature_" + status, prefix + "shear_strain_beyond_manifold_is_invalid"


@pytest.mark.integration
@pytest.mark.parametrize("model", SWEEP)
def test_shear_event_keeps_units_status_source_and_theorem(tmp_path, model):
    prediction, expected = SWEEP[model]
    status = verdict(prediction, REFERENCE)
    assert status == expected
    source = declaration(model).read_bytes()
    curve, boundary = names(model)
    log = RuntimeEventLog()
    log.emit("shear_replay", attributes={
        "openinference.span.kind": "EVALUATOR",
        "lupine.proof.status": status,
        "lupine.theorem.name": curve,
        "lupine.boundary.name": boundary,
        "lupine.model": model,
        "lupine.observable": "C44_shear",
        "lupine.structure": "Ni-fcc-shear-sweep",
        "lupine.reference_dGPa": REFERENCE,
        "lupine.prediction_dGPa": prediction,
        "lupine.source_sha256": hashlib.sha256(source).hexdigest(),
    })
    destination = tmp_path / "receipts" / "evidence.jsonl"
    log.write_jsonl(destination)
    row = json.loads(destination.read_bytes())
    assert row == log.events[0]
    assert row["schema"] == "lupine.distill.runtime_event.v1"
    data = row["attributes"]
    assert data["lupine.proof.status"] == expected
    for name in (curve, boundary):
        assert f"theorem {name.split('.')[-1]} :" in source.decode()
    # No unrelated model is allowed to fill out the calibration set.
    result = direction_gated_correction([prediction / REFERENCE])
    assert not result.applied and result.abstain_reason == "insufficient_calibration"
    assert result.corrected_value(prediction) == prediction


@pytest.mark.integration
@pytest.mark.parametrize("ratios,reason,applied", [
    ([1.03125, 1.09375, 1.125], "theorem_cap", False),
    ([0.875, 0.75, 0.8125], "theorem_cap", False),
    ([0.75, 1.125, 1.0625], "direction", False),
    ([1.125, 0.875, 0.8125], "direction", False),
    ([1.125, 1.15625, 1.125], None, True),
    ([0.75, 0.78125, 0.75], None, True),
])
def test_live_gate_records_its_decision_without_a_relay(tmp_path, ratios, reason, applied):
    decision = direction_gated_correction(ratios)
    log = RuntimeEventLog()
    log.emit("direction_gate", decision=decision.to_dict())
    artifact = tmp_path / "replay.jsonl"
    log.write_jsonl(artifact)
    result = json.loads(artifact.read_bytes())["decision"]
    assert result["applied"] is applied
    assert result["abstain_reason"] == reason
    assert result["cap_version"] == "round4-v2"
    assert result["n_calibration"] == len(ratios)
    if applied:
        assert decision.corrected_value(100) == pytest.approx(100 / decision.b)
    else:
        assert decision.corrected_value(100) == 100
        assert result["theorem_refs"]
        for ref in result["theorem_refs"]:
            module, theorem = ref.split()
            assert module == "Shapes.Certificates"
            assert re.search(
                rf"^theorem {re.escape(theorem)}\s", SHAPES.read_text(encoding="utf-8"), re.M
            )


def binding(model: str) -> str:
    prediction, status = SWEEP[model]
    ns = f"Lupine.NeuralSymbolic.{model}"
    curve, boundary = names(model)
    relation = ">" if status == "reject" else "≤"
    # Application of the real theorem at a type derived from the *two* fields
    # fails if its literal difference drifts, even within the same verdict.
    return f"""
open {ns} in
example : refC44_dGPa = {REFERENCE} ∧ elasticC44_dGPa = {prediction} := by decide
open {ns} in
example : validatedStrain_e4 = 1000 ∧ outsideManifold 1000 = false := by decide
open {ns} in
example : outsideManifold 1300 = true := {boundary}
open {ns} in
example : ((refC44_dGPa - elasticC44_dGPa) + (elasticC44_dGPa - refC44_dGPa)) * 4
    {relation} refC44_dGPa := {curve}
#print axioms {curve}
#print axioms {boundary}
"""


@pytest.mark.integration
def test_checked_declarations_and_a_wrong_input(tmp_path):
    if not shutil.which("lean") and not os.environ.get("LUPINE_REQUIRE_LEAN"):
        pytest.skip("Lean unavailable (required for just verify-heavy)")
    src = "\n".join(declaration(m).read_text(encoding="utf-8") + binding(m) for m in SWEEP)

    def compile_source(contents):
        path = tmp_path / "CheckShear.lean"
        path.write_text(contents, encoding="utf-8")
        return subprocess.run(
            ["lean", str(path)], cwd=LEAN, timeout=90,
            capture_output=True, text=True, encoding="utf-8",
        )

    # Resolve the references from actual abstentions in the Lean environment too.
    refs = {
        ref.split()[1]
        for ratios in ([1.125, 1.25], [0.7, 0.95], [1.2, 0.9], [0.75, 1.125])
        for ref in direction_gated_correction(ratios).theorem_refs
    }
    assert len(refs) == 4
    checks = "\n".join(f"#check Lupine.Shapes.{name}" for name in sorted(refs))
    run = compile_source(src + "\n" + SHAPES.read_text(encoding="utf-8") + "\n" + checks)
    assert run.returncode == 0, run.stdout + run.stderr
    assert "sorry" not in (run.stdout + run.stderr).lower()
    for model in SWEEP:
        for name in names(model):
            assert f"'{name}' does not depend on any axioms" in run.stdout
    wrong = src.replace("elasticC44_dGPa : Nat := 924", "elasticC44_dGPa : Nat := 925")
    assert wrong != src
    rejected = compile_source(wrong)
    assert rejected.returncode != 0
    assert names("mace_mp_0")[0] in rejected.stdout and "type mismatch" in rejected.stdout.lower()
