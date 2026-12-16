"""In-run Lupine Distill runtime primitives for MLIP runners."""

from .direction_gate import GatedCorrection, direction_gated_correction
from .instrumented import InstrumentedCalculator
from .leakage import LeakageGuard, StructureFingerprint
from .policy import RuntimePolicy
from .policy_engine import AutoPolicyEngine, DistillDecision, PythonPolicyEngine, RustPolicyEngine
from .session import DistillSession, DistillSupportModel
from .simulator_plugin import (
    SIMULATOR_COMPARISON_SCHEMA,
    SIMULATOR_DURABLE_ENTRYPOINT,
    SIMULATOR_DURABLE_TASK_ID,
    LupineTorchSimPlugin,
    PluginThresholds,
    PotentialAdapter,
    SimulatorFrameRecord,
    SimulatorIntervention,
    assert_no_raw_coordinates,
    compare_torchsim_side_by_side,
    load_orb_calculator,
    load_orb_torchsim_model,
    push_simulator_comparison_to_cloudflare,
    resolve_problem_profile,
    structure_commitment_sha256,
)

__all__ = [
    "AutoPolicyEngine",
    "DistillDecision",
    "DistillSession",
    "DistillSupportModel",
    "GatedCorrection",
    "InstrumentedCalculator",
    "LeakageGuard",
    "LupineTorchSimPlugin",
    "PluginThresholds",
    "PotentialAdapter",
    "PythonPolicyEngine",
    "RuntimePolicy",
    "RustPolicyEngine",
    "SIMULATOR_COMPARISON_SCHEMA",
    "SIMULATOR_DURABLE_ENTRYPOINT",
    "SIMULATOR_DURABLE_TASK_ID",
    "SimulatorFrameRecord",
    "SimulatorIntervention",
    "StructureFingerprint",
    "assert_no_raw_coordinates",
    "compare_torchsim_side_by_side",
    "direction_gated_correction",
    "load_orb_calculator",
    "load_orb_torchsim_model",
    "push_simulator_comparison_to_cloudflare",
    "resolve_problem_profile",
    "structure_commitment_sha256",
]
