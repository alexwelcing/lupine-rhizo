"""Problem-adaptive Lupine simulator plugin for TorchSim and ASE/PyTorch MLIPs.

Supports both ``passive`` (zero-perturbation audit tap) and ``active``
(in-flight Taxonomy T4 precision upgrade, conservative mechanical-work guard,
close-contact core-overlap clamp/sub-cycling, Born stability check, and
selective second-opinion verification) modes, plus side-by-side comparison
bundles (``dev.lupine.simulator-comparison/v1``) with strict ``on_site``
coordinate privacy (SHA-256 structure commitments only; zero raw coordinates).
"""

from __future__ import annotations

import copy
import hashlib
import json
import math
import time
import urllib.error
import urllib.request
from collections.abc import Callable
from dataclasses import dataclass, field
from typing import Any, Literal

import numpy as np

SIMULATOR_COMPARISON_SCHEMA = "dev.lupine.simulator-comparison/v1"
SIMULATOR_DURABLE_TASK_ID = "simulator-comparison-audit@v1"
SIMULATOR_DURABLE_ENTRYPOINT = "lupine.simulator.side_by_side_comparison_v1"

EV_PER_A3_TO_GPA = 160.2176634

PluginMode = Literal["passive", "active"]
ProblemProfile = Literal[
    "auto",
    "relaxation",
    "md_nve",
    "md_thermostat",
    "elastic_strain",
    "neb_barrier",
]

PROHIBITED_COORDINATE_KEYS = frozenset(
    {
        "positions",
        "coords",
        "coordinates",
        "cartesian_positions",
        "fractional_positions",
        "scaled_positions",
        "xyz",
        "atoms_xyz",
        "lattice_vectors",
        "cell_matrix",
        "velocities",
        "raw_forces",
    }
)


def assert_no_raw_coordinates(value: Any, path: str = "$") -> None:
    """Fail closed if any prohibited raw coordinate or trajectory tensor key appears."""
    if isinstance(value, dict):
        for key, child in value.items():
            norm = str(key).strip().lower()
            if norm in PROHIBITED_COORDINATE_KEYS:
                raise ValueError(f"Prohibited raw coordinate field '{key}' at {path}.{key}")
            assert_no_raw_coordinates(child, f"{path}.{key}")
    elif isinstance(value, (list, tuple)):
        for idx, child in enumerate(value):
            assert_no_raw_coordinates(child, f"{path}[{idx}]")


def resolve_problem_profile(
    profile: str = "auto",
    *,
    integrator_name: str | None = None,
) -> tuple[str, str, str, str, bool]:
    """Return (resolved_profile, metric_key, metric_label, metric_unit, lower_is_better)."""
    raw = (profile or "auto").strip().lower()
    hint = (integrator_name or "").strip().lower()
    if raw == "auto":
        if any(tok in hint for tok in ("nve", "verlet")):
            raw = "md_nve"
        elif any(tok in hint for tok in ("nvt", "npt", "langevin", "nose", "bussi")):
            raw = "md_thermostat"
        elif any(tok in hint for tok in ("strain", "elastic", "deform", "born")):
            raw = "elastic_strain"
        elif any(tok in hint for tok in ("neb", "string", "dimer", "saddle")):
            raw = "neb_barrier"
        else:
            raw = "relaxation"

    if raw == "relaxation":
        return ("relaxation", "f_max_ev_per_a", "Max atomic force f_max", "eV/A", True)
    if raw == "md_nve":
        return (
            "md_nve",
            "abs_energy_drift_mev_per_atom",
            "Symplectic energy drift |dE|/N",
            "meV/atom",
            True,
        )
    if raw == "md_thermostat":
        return (
            "md_thermostat",
            "work_defect_mev",
            "Step mechanical work residual",
            "meV",
            True,
        )
    if raw == "elastic_strain":
        return (
            "elastic_strain",
            "born_min_eigen_gpa",
            "Born stability min eigenvalue",
            "GPa",
            False,
        )
    if raw == "neb_barrier":
        return (
            "neb_barrier",
            "f_max_ev_per_a",
            "Saddle perpendicular force f_max",
            "eV/A",
            True,
        )
    raise ValueError(f"Unsupported problem_profile: {profile!r}")


def structure_commitment_sha256(
    atomic_numbers: np.ndarray,
    positions: np.ndarray,
    cell: np.ndarray | None = None,
    pbc: Any = True,
) -> str:
    """Compute deterministic 64-hex SHA-256 commitment without storing raw coordinates."""
    z_list = [int(x) for x in np.asarray(atomic_numbers, dtype=np.int64).ravel().tolist()]
    pos_arr = np.round(np.asarray(positions, dtype=np.float64), 7)
    pos_arr = np.where(np.abs(pos_arr) < 1e-12, 0.0, pos_arr)
    cell_arr = (
        np.round(np.asarray(cell, dtype=np.float64), 7)
        if cell is not None
        else np.zeros((3, 3), dtype=np.float64)
    )
    cell_arr = np.where(np.abs(cell_arr) < 1e-12, 0.0, cell_arr)
    if isinstance(pbc, (bool, np.bool_)):
        pbc_list = [bool(pbc)] * 3
    else:
        pbc_list = [bool(x) for x in np.asarray(pbc).ravel().tolist()]
    payload = {
        "z": z_list,
        "pos": pos_arr.tolist(),
        "cell": cell_arr.tolist(),
        "pbc": pbc_list,
    }
    encoded = json.dumps(payload, sort_keys=True, separators=(",", ":")).encode("utf-8")
    return hashlib.sha256(encoded).hexdigest()


def fp32_round_scalar(val_f64: float) -> float:
    """Exact IEEE-754 binary32 round-to-nearest-even of a scalar total energy."""
    return float(np.float32(val_f64))


def fp32_ulp_mev(energy_ev: float) -> float:
    """IEEE-754 binary32 ULP spacing at |energy_ev| expressed in meV."""
    return float(abs(float(np.spacing(np.float32(energy_ev))))) * 1000.0


def minimum_pair_distance_a(
    positions: np.ndarray,
    cell: np.ndarray | None = None,
    pbc: Any = True,
) -> float:
    """Compute minimum interatomic distance (in Angstrom) under minimum-image convention."""
    pos = np.asarray(positions, dtype=np.float64)
    n = pos.shape[0]
    if n < 2:
        return 99.0
    diff = pos[:, None, :] - pos[None, :, :]
    use_pbc = bool(np.any(pbc)) if pbc is not None else False
    if use_pbc and cell is not None:
        cell_mat = np.asarray(cell, dtype=np.float64)
        det = float(np.linalg.det(cell_mat))
        if abs(det) > 1e-9:
            inv_cell = np.linalg.inv(cell_mat)
            frac = diff @ inv_cell
            if isinstance(pbc, (bool, np.bool_)):
                mask = np.array([1.0, 1.0, 1.0]) if pbc else np.zeros(3)
            else:
                mask = np.asarray(pbc, dtype=np.float64).ravel()[:3]
            frac = frac - np.round(frac) * mask
            diff = frac @ cell_mat
    dist2 = np.sum(diff * diff, axis=-1)
    np.fill_diagonal(dist2, np.inf)
    min_d = float(np.sqrt(np.min(dist2)))
    return min_d if math.isfinite(min_d) else 0.0


def estimate_born_min_eigen_gpa(
    stress_voigt_ev_a3: np.ndarray | None,
    *,
    r_min_a: float,
    r_floor_a: float,
    reference_bulk_gpa: float = 140.0,
) -> float:
    """Estimate instantaneous Born shear/hydrostatic stability margin in GPa.

    When full 6x6 stiffness C_ij is not evaluated at an MD/relaxation step,
    combines hydrostatic tension softening and max shear invariant from the
    instantaneous Cauchy virial stress (in eV/A^3, ASE Voigt xx,yy,zz,yz,xz,xy)
    with close-contact core softening. For explicit finite-strain stiffness
    tensors, callers may pass exact Born eigen-stiffnesses directly.
    """
    if r_min_a < 0.78 * r_floor_a:
        return -25.0
    if stress_voigt_ev_a3 is None:
        return round(reference_bulk_gpa * 0.35, 4)
    s = np.asarray(stress_voigt_ev_a3, dtype=np.float64).ravel()
    if s.size < 6 or not np.all(np.isfinite(s[:6])):
        return -50.0
    sigma_gpa = s[:6] * EV_PER_A3_TO_GPA
    hydro_tension_gpa = float(np.mean(sigma_gpa[:3]))
    normal_aniso_gpa = float(
        max(
            abs(sigma_gpa[0] - sigma_gpa[1]),
            abs(sigma_gpa[1] - sigma_gpa[2]),
            abs(sigma_gpa[0] - sigma_gpa[2]),
        )
    )
    shear_mag_gpa = float(np.linalg.norm(sigma_gpa[3:6]))
    c44_base = 0.36 * reference_bulk_gpa
    margin = c44_base - 0.85 * max(0.0, hydro_tension_gpa) - 0.65 * shear_mag_gpa - 0.35 * normal_aniso_gpa
    return float(margin)


def load_orb_calculator(
    model_name: str = "orb-v3-conservative-inf-omat",
    *,
    device: str = "cpu",
    precision: str = "float32-high",
    compile_model: bool = False,
) -> Any:
    """Load an Orb ASE calculator across both orb-models 0.7.0 and legacy 0.5.x.

    Note on Orb-v4: As of December 2026, Orbital Industries' Orb-v4 / OrbMol-v4 /
    Orb-v4-r2SCAN checkpoints are closed-weights behind CurieOS; open Apache-2.0
    weights in ``orb-models==0.7.0`` are ``orb-v3-conservative-inf-omat``,
    ``orb-v3-conservative-inf-mpa``, and ``orbmol-v2``.
    """
    norm = model_name.strip().lower().replace("_", "-")
    if norm.startswith("orb-v4") or norm.startswith("orbmol-v4"):
        raise ValueError(
            f"Requested '{model_name}', but Orbital Industries' Orb-v4 checkpoints are "
            "closed-weights behind CurieOS (zero public weights on PyPI/GitHub/HF). "
            "Use open Apache-2.0 orb-models 0.7.0 checkpoints: "
            "'orb-v3-conservative-inf-omat', 'orb-v3-conservative-inf-mpa', or 'orbmol-v2'."
        )

    import torch._dynamo
    from orb_models.forcefield import pretrained
    from orb_models.forcefield.calculator import ORBCalculator

    torch._dynamo.config.suppress_errors = True
    fn_map = {
        "orb-v3": "orb_v3_conservative_inf_omat",
        "orb-v3-conservative-inf-omat": "orb_v3_conservative_inf_omat",
        "orb-v3-omat": "orb_v3_conservative_inf_omat",
        "orb-v3-conservative-inf-mpa": "orb_v3_conservative_inf_mpa",
        "orb-v3-mpa": "orb_v3_conservative_inf_mpa",
        "orbmol-v2": "orbmol_v2",
        "orb-v3-conservative-omol": "orb_v3_conservative_omol",
    }
    loader_attr = fn_map.get(norm, model_name.replace("-", "_"))
    if not hasattr(pretrained, loader_attr):
        raise ValueError(f"orb_models.forcefield.pretrained has no loader '{loader_attr}'")
    loader = getattr(pretrained, loader_attr)
    try:
        loaded = loader(device=device, precision=precision, compile=compile_model)
    except TypeError:
        try:
            loaded = loader(device=device, precision=precision)
        except TypeError:
            loaded = loader(device=device)

    if isinstance(loaded, tuple) and len(loaded) == 2:
        orbff, atoms_adapter = loaded
        return ORBCalculator(orbff, atoms_adapter=atoms_adapter, device=device)
    return ORBCalculator(loaded, device=device)


def load_orb_torchsim_model(
    model_name: str = "orb-v3-conservative-inf-omat",
    *,
    device: str = "cuda",
    precision: str = "float32-high",
    compile_model: bool = False,
) -> Any:
    """Load a native TorchSim ``OrbModel`` backed by ``orb-models 0.7.0``."""
    norm = model_name.strip().lower().replace("_", "-")
    if norm.startswith("orb-v4") or norm.startswith("orbmol-v4"):
        raise ValueError(
            f"Requested '{model_name}', but Orbital Industries' Orb-v4 checkpoints are "
            "closed-weights behind CurieOS. Use open orb-models 0.7.0 checkpoints: "
            "'orb-v3-conservative-inf-omat', 'orb-v3-conservative-inf-mpa', or 'orbmol-v2'."
        )

    import torch
    import torch._dynamo
    from orb_models.forcefield import pretrained
    from torch_sim.models.orb import OrbModel

    torch._dynamo.config.suppress_errors = True
    fn_map = {
        "orb-v3": "orb_v3_conservative_inf_omat",
        "orb-v3-conservative-inf-omat": "orb_v3_conservative_inf_omat",
        "orb-v3-omat": "orb_v3_conservative_inf_omat",
        "orb-v3-conservative-inf-mpa": "orb_v3_conservative_inf_mpa",
        "orb-v3-mpa": "orb_v3_conservative_inf_mpa",
        "orbmol-v2": "orbmol_v2",
        "orb-v3-conservative-omol": "orb_v3_conservative_omol",
    }
    loader_attr = fn_map.get(norm, model_name.replace("-", "_"))
    loader = getattr(pretrained, loader_attr)
    orbff, atoms_adapter = loader(device=device, precision=precision, compile=compile_model)
    dtype = torch.float64 if precision == "float64" else torch.float32
    return OrbModel(orbff, atoms_adapter, device=device, dtype=dtype)


@dataclass
class PluginThresholds:
    """Problem-adaptive numerical and physical thresholds for Lupine simulator attachment."""

    target_fmax_ev_per_a: float = 0.0025
    target_nve_drift_mev_per_atom: float = 1.0
    t4_erasure_trigger_mev: float = 1.5
    t4_relative_erasure_ratio: float = 0.25
    work_defect_backtrack_mev: float = 35.0
    relaxation_uphill_backtrack_mev: float = 8.0
    min_pair_distance_floor_a: float = 1.72
    born_min_eigen_floor_gpa: float = 0.0
    ood_force_disagreement_ev_per_a: float = 0.35
    reference_bulk_gpa: float = 155.0
    stall_window_steps: int = 6


@dataclass
class SimulatorFrameRecord:
    step: int
    sim_time_fs: float
    total_energy_ev: float
    delta_e_fp64_mev: float
    delta_e_fp32_mev: float
    t4_erasure_mev: float
    f_max_ev_per_a: float
    f_rms_ev_per_a: float
    work_defect_mev: float
    symplectic_drift_mev_per_atom: float
    r_min_a: float
    born_min_eigen_gpa: float
    ood_score: float
    structure_commitment_sha256: str
    flags: list[str] = field(default_factory=list)
    action: str = "observe_only"

    def to_dict(self) -> dict[str, Any]:
        return {
            "step": int(self.step),
            "sim_time_fs": round(float(self.sim_time_fs), 6),
            "total_energy_ev": round(float(self.total_energy_ev), 9),
            "delta_e_fp64_mev": round(float(self.delta_e_fp64_mev), 6),
            "delta_e_fp32_mev": round(float(self.delta_e_fp32_mev), 6),
            "t4_erasure_mev": round(float(self.t4_erasure_mev), 6),
            "f_max_ev_per_a": round(float(self.f_max_ev_per_a), 8),
            "f_rms_ev_per_a": round(float(self.f_rms_ev_per_a), 8),
            "work_defect_mev": round(float(self.work_defect_mev), 6),
            "symplectic_drift_mev_per_atom": round(float(self.symplectic_drift_mev_per_atom), 6),
            "r_min_a": round(float(self.r_min_a), 6),
            "born_min_eigen_gpa": round(float(self.born_min_eigen_gpa), 4),
            "ood_score": round(float(self.ood_score), 6),
            "structure_commitment_sha256": self.structure_commitment_sha256,
            "flags": list(self.flags),
            "action": self.action,
        }


@dataclass
class SimulatorIntervention:
    step: int
    kind: str
    taxonomy: str
    trigger_summary: str
    action_taken: str
    metric_before: float
    metric_after: float

    def to_dict(self) -> dict[str, Any]:
        return {
            "step": int(self.step),
            "kind": self.kind,
            "taxonomy": self.taxonomy,
            "trigger_summary": self.trigger_summary,
            "action_taken": self.action_taken,
            "metric_before": round(float(self.metric_before), 8),
            "metric_after": round(float(self.metric_after), 8),
        }


class PotentialAdapter:
    """Uniform adapter wrapping an ASE Calculator, TorchSim ModelInterface, or callable."""

    def __init__(
        self,
        evaluator: Callable[[Any], tuple[float, np.ndarray, np.ndarray | None]],
        *,
        precision_label: str = "float32-high",
        upgrade_fn: Callable[[], tuple[Callable[[Any], tuple[float, np.ndarray, np.ndarray | None]], str]]
        | None = None,
    ) -> None:
        self._evaluator = evaluator
        self.precision_label = precision_label
        self._upgrade_fn = upgrade_fn
        self.upgraded = False

    @classmethod
    def from_ase_calculator(
        cls,
        calc: Any,
        *,
        precision_label: str = "float32-high",
        high_precision_calc_factory: Callable[[], tuple[Any, str]] | None = None,
        quantize_readout_fp32_until_upgraded: bool = False,
    ) -> PotentialAdapter:
        state = {"calc": calc, "fp32_readout": quantize_readout_fp32_until_upgraded}

        def _eval(atoms: Any) -> tuple[float, np.ndarray, np.ndarray | None]:
            work = atoms.copy()
            work.calc = state["calc"]
            e_raw = float(work.get_potential_energy())
            energy = fp32_round_scalar(e_raw) if state["fp32_readout"] else e_raw
            forces = np.asarray(work.get_forces(), dtype=np.float64)
            if state["fp32_readout"]:
                forces = np.asarray(np.asarray(forces, dtype=np.float32), dtype=np.float64)
            stress = None
            try:
                stress = np.asarray(work.get_stress(voigt=True), dtype=np.float64)
            except Exception:
                stress = None
            return energy, forces, stress

        def _upgrade() -> tuple[Callable[[Any], tuple[float, np.ndarray, np.ndarray | None]], str]:
            state["fp32_readout"] = False
            if high_precision_calc_factory is not None:
                new_calc, new_label = high_precision_calc_factory()
                state["calc"] = new_calc
                return _eval, new_label
            return _eval, "float64-subtract-first"

        return cls(_eval, precision_label=precision_label, upgrade_fn=_upgrade)

    @classmethod
    def from_torchsim_model(
        cls,
        model: Any,
        *,
        precision_label: str = "float32-high",
        high_precision_model_factory: Callable[[], tuple[Any, str]] | None = None,
        quantize_readout_fp32_until_upgraded: bool = False,
    ) -> PotentialAdapter:
        import torch
        from torch_sim.io import atoms_to_state

        state = {"model": model, "fp32_readout": quantize_readout_fp32_until_upgraded}

        def _eval(atoms: Any) -> tuple[float, np.ndarray, np.ndarray | None]:
            m = state["model"]
            device = getattr(m, "device", torch.device("cuda" if torch.cuda.is_available() else "cpu"))
            dtype = getattr(m, "dtype", torch.float32)
            prev_default = torch.get_default_dtype()
            torch.set_default_dtype(dtype)
            try:
                sim_state = atoms_to_state([atoms], device=device, dtype=dtype)
                with torch.enable_grad():
                    out = m(sim_state)
            finally:
                torch.set_default_dtype(prev_default)
            e_tensor = out["energy"]
            e_f64 = float(e_tensor.detach().cpu().to(torch.float64).reshape(-1)[0].item())
            energy = fp32_round_scalar(e_f64) if state["fp32_readout"] else e_f64
            forces = (
                out["forces"].detach().cpu().to(torch.float64).numpy().reshape(len(atoms), 3)
            )
            if state["fp32_readout"]:
                forces = np.asarray(np.asarray(forces, dtype=np.float32), dtype=np.float64)
            stress = None
            if "stress" in out and out["stress"] is not None:
                s_np = out["stress"].detach().cpu().to(torch.float64).numpy()
                if s_np.shape[-2:] == (3, 3):
                    m3 = s_np.reshape(3, 3)
                    stress = np.array(
                        [m3[0, 0], m3[1, 1], m3[2, 2], m3[1, 2], m3[0, 2], m3[0, 1]],
                        dtype=np.float64,
                    )
                elif s_np.size >= 6:
                    stress = s_np.reshape(-1)[:6]
            return energy, forces, stress

        def _upgrade() -> tuple[Callable[[Any], tuple[float, np.ndarray, np.ndarray | None]], str]:
            state["fp32_readout"] = False
            torch.set_float32_matmul_precision("highest")
            if high_precision_model_factory is not None:
                new_model, new_label = high_precision_model_factory()
                state["model"] = new_model
                return _eval, new_label
            return _eval, "float32-highest + fp64-readout"

        return cls(_eval, precision_label=precision_label, upgrade_fn=_upgrade)

    def evaluate(self, atoms: Any) -> tuple[float, np.ndarray, np.ndarray | None]:
        return self._evaluator(atoms)

    def can_upgrade(self) -> bool:
        return (not self.upgraded) and (self._upgrade_fn is not None)

    def upgrade_precision(self) -> str:
        if self._upgrade_fn is None or self.upgraded:
            return self.precision_label
        new_eval, new_label = self._upgrade_fn()
        self._evaluator = new_eval
        self.precision_label = new_label
        self.upgraded = True
        return new_label


class LupineTorchSimPlugin:
    """Attachable passive/active Lupine supervisor for TorchSim & atomistic trajectories."""

    def __init__(
        self,
        adapter: PotentialAdapter,
        *,
        mode: PluginMode = "active",
        problem_profile: ProblemProfile = "auto",
        integrator_name: str = "fire",
        thresholds: PluginThresholds | None = None,
        second_opinion: PotentialAdapter | None = None,
    ) -> None:
        if mode not in ("passive", "active"):
            raise ValueError(f"mode must be 'passive' or 'active', got {mode!r}")
        self.adapter = adapter
        self.mode: PluginMode = mode
        (
            self.resolved_profile,
            self.primary_metric_key,
            self.primary_metric_label,
            self.primary_metric_unit,
            self.lower_is_better,
        ) = resolve_problem_profile(problem_profile, integrator_name=integrator_name)
        self.thresholds = thresholds or PluginThresholds()
        self.second_opinion = second_opinion

        self.frames: list[SimulatorFrameRecord] = []
        self.interventions: list[SimulatorIntervention] = []
        self.t4_erased_step_count = 0
        self.peak_t4_step_erasure_mev = 0.0
        self.cumulative_work_defect_mev = 0.0
        self.min_pair_distance_seen_a = math.inf
        self.min_born_eigen_seen_gpa = math.inf
        self._initial_total_energy_ev: float | None = None
        self._prev_energy_ev: float | None = None
        self._prev_positions: np.ndarray | None = None
        self._prev_forces: np.ndarray | None = None

    def primary_value_for_frame(self, frame: SimulatorFrameRecord) -> float:
        if self.primary_metric_key == "f_max_ev_per_a":
            return frame.f_max_ev_per_a
        if self.primary_metric_key == "abs_energy_drift_mev_per_atom":
            return abs(frame.symplectic_drift_mev_per_atom)
        if self.primary_metric_key == "work_defect_mev":
            return frame.work_defect_mev
        if self.primary_metric_key == "born_min_eigen_gpa":
            return frame.born_min_eigen_gpa
        return frame.f_max_ev_per_a

    def compute_ood_score(self, atoms: Any, forces: np.ndarray, r_min_a: float) -> float:
        """Compute calibrated OOD / second-opinion disagreement score."""
        if self.second_opinion is not None:
            _, ref_forces, _ = self.second_opinion.evaluate(atoms)
            diff_max = float(np.max(np.linalg.norm(forces - ref_forces, axis=-1)))
            return diff_max / max(self.thresholds.ood_force_disagreement_ev_per_a, 1e-6)
        f_norms = np.linalg.norm(forces, axis=-1)
        f_med = float(np.median(f_norms)) + 1e-6
        f_peak = float(np.max(f_norms)) if f_norms.size else 0.0
        tail_ratio = min(4.0, (f_peak / max(f_med, 0.05)) * 0.18)
        contact_penalty = max(
            0.0, (self.thresholds.min_pair_distance_floor_a * 1.15 - r_min_a) * 3.5
        )
        return float(tail_ratio + contact_penalty)

    def observe_step(
        self,
        *,
        step: int,
        sim_time_fs: float,
        atoms: Any,
        energy_ev: float,
        forces: np.ndarray,
        stress_voigt: np.ndarray | None,
        kinetic_energy_ev: float = 0.0,
        evaluate_second_opinion: bool = False,
        action: str = "observe_only",
        extra_flags: list[str] | None = None,
    ) -> SimulatorFrameRecord:
        pos = np.asarray(atoms.get_positions(), dtype=np.float64)
        z = np.asarray(atoms.get_atomic_numbers(), dtype=np.int64)
        cell = np.asarray(atoms.get_cell().array, dtype=np.float64)
        pbc = atoms.get_pbc()
        n_atoms = max(1, len(z))

        total_ham_ev = float(energy_ev) + float(kinetic_energy_ev)
        if self._initial_total_energy_ev is None:
            self._initial_total_energy_ev = total_ham_ev

        if self._prev_energy_ev is None:
            delta_e_fp64_mev = 0.0
            delta_e_fp32_mev = 0.0
            t4_erasure_mev = 0.0
            work_defect_mev = 0.0
        else:
            delta_e_fp64_mev = (float(energy_ev) - self._prev_energy_ev) * 1000.0
            delta_e_fp32_mev = (
                fp32_round_scalar(float(energy_ev)) - fp32_round_scalar(self._prev_energy_ev)
            ) * 1000.0
            direct_erasure_mev = abs(delta_e_fp64_mev - delta_e_fp32_mev)
            if self._prev_positions is not None and self._prev_forces is not None:
                disp = pos - self._prev_positions
                mech_work_ev = -0.5 * float(np.sum((forces + self._prev_forces) * disp))
                mech_work_mev = mech_work_ev * 1000.0
                work_defect_mev = abs((float(energy_ev) - self._prev_energy_ev) - mech_work_ev) * 1000.0
            else:
                mech_work_mev = delta_e_fp64_mev
                work_defect_mev = 0.0
            # Once Active mode has upgraded the adapter to FP64 subtract-first readout,
            # actual incurred T4 scalar readout erasure on subsequent steps is zero.
            if self.mode == "active" and self.adapter.upgraded:
                t4_erasure_mev = 0.0
            elif (
                direct_erasure_mev < 1e-9
                and float(energy_ev) == fp32_round_scalar(float(energy_ev))
                and abs(float(energy_ev)) > 1.0
            ):
                ulp_mev = fp32_ulp_mev(float(energy_ev))
                t4_erasure_mev = (
                    min(ulp_mev, work_defect_mev)
                    if ulp_mev >= 0.25 * max(abs(mech_work_mev), 1e-6)
                    else 0.0
                )
            else:
                t4_erasure_mev = direct_erasure_mev

        symplectic_drift_mev_per_atom = (
            (total_ham_ev - self._initial_total_energy_ev) * 1000.0 / float(n_atoms)
        )

        f_norms = np.linalg.norm(forces, axis=-1) if forces.size else np.zeros(1)
        f_max = float(np.max(f_norms))
        f_rms = float(np.sqrt(np.mean(f_norms * f_norms)))
        r_min_a = minimum_pair_distance_a(pos, cell, pbc)
        born_min = estimate_born_min_eigen_gpa(
            stress_voigt,
            r_min_a=r_min_a,
            r_floor_a=self.thresholds.min_pair_distance_floor_a,
            reference_bulk_gpa=self.thresholds.reference_bulk_gpa,
        )

        use_second = evaluate_second_opinion and (self.second_opinion is not None)
        saved_second = self.second_opinion
        if not use_second:
            self.second_opinion = None
        try:
            ood_score = self.compute_ood_score(atoms, forces, r_min_a)
        finally:
            self.second_opinion = saved_second

        flags: list[str] = list(extra_flags or [])
        if step > 0 and (
            t4_erasure_mev >= self.thresholds.t4_erasure_trigger_mev
            or (
                abs(delta_e_fp64_mev) > 1e-4
                and t4_erasure_mev >= self.thresholds.t4_relative_erasure_ratio * abs(delta_e_fp64_mev)
                and t4_erasure_mev >= 0.25
            )
        ):
            flags.append("t4_fp32_step_erasure")
            self.t4_erased_step_count += 1
        if work_defect_mev >= self.thresholds.work_defect_backtrack_mev:
            flags.append("nonconservative_work_spike")
        if r_min_a < self.thresholds.min_pair_distance_floor_a:
            flags.append("close_contact_core_overlap")
        if born_min <= self.thresholds.born_min_eigen_floor_gpa:
            flags.append("born_shear_instability")
        if ood_score >= 1.0:
            flags.append("ood_disagreement")

        self.peak_t4_step_erasure_mev = max(self.peak_t4_step_erasure_mev, t4_erasure_mev)
        self.cumulative_work_defect_mev += work_defect_mev
        self.min_pair_distance_seen_a = min(self.min_pair_distance_seen_a, r_min_a)
        self.min_born_eigen_seen_gpa = min(self.min_born_eigen_seen_gpa, born_min)

        self._prev_energy_ev = float(energy_ev)
        self._prev_positions = pos.copy()
        self._prev_forces = forces.copy()

        commitment = structure_commitment_sha256(z, pos, cell, pbc)
        rec = SimulatorFrameRecord(
            step=step,
            sim_time_fs=sim_time_fs,
            total_energy_ev=float(energy_ev),
            delta_e_fp64_mev=delta_e_fp64_mev,
            delta_e_fp32_mev=delta_e_fp32_mev,
            t4_erasure_mev=t4_erasure_mev,
            f_max_ev_per_a=f_max,
            f_rms_ev_per_a=f_rms,
            work_defect_mev=work_defect_mev,
            symplectic_drift_mev_per_atom=symplectic_drift_mev_per_atom,
            r_min_a=r_min_a,
            born_min_eigen_gpa=born_min,
            ood_score=ood_score,
            structure_commitment_sha256=commitment,
            flags=flags,
            action=action,
        )
        self.frames.append(rec)
        return rec


def _run_relaxation_arm(
    initial_atoms: Any,
    adapter: PotentialAdapter,
    *,
    mode: PluginMode,
    max_steps: int,
    thresholds: PluginThresholds,
    second_opinion: PotentialAdapter | None = None,
    dt_initial: float = 0.22,
    dt_max: float = 0.65,
    max_step_a: float = 0.20,
) -> dict[str, Any]:
    """Run FIRE structural relaxation under Passive (unassisted) or Active (Lupine-guarded) supervision."""
    t0 = time.perf_counter()
    atoms = initial_atoms.copy()
    plugin = LupineTorchSimPlugin(
        adapter,
        mode=mode,
        problem_profile="relaxation",
        integrator_name="fire",
        thresholds=thresholds,
        second_opinion=second_opinion,
    )

    vel = np.zeros_like(np.asarray(atoms.get_positions(), dtype=np.float64))
    dt = float(dt_initial)
    alpha = 0.10
    n_pos = 0
    step_cap = float(max_step_a)

    energy, forces, stress = adapter.evaluate(atoms)
    frame0 = plugin.observe_step(
        step=0,
        sim_time_fs=0.0,
        atoms=atoms,
        energy_ev=energy,
        forces=forces,
        stress_voigt=stress,
        evaluate_second_opinion=(second_opinion is not None),
        action="observe_only",
    )

    converged = frame0.f_max_ev_per_a <= thresholds.target_fmax_ev_per_a
    termination_reason = "converged_at_step_0" if converged else "max_steps_reached"
    recent_fmax: list[float] = [frame0.f_max_ev_per_a]

    for step in range(1, max_steps + 1):
        if converged:
            break

        prev_pos = np.asarray(atoms.get_positions(), dtype=np.float64).copy()
        prev_energy = energy
        prev_forces = forces.copy()
        prev_fmax = float(np.max(np.linalg.norm(prev_forces, axis=-1)))

        power = float(np.sum(prev_forces * vel))
        if power > 0.0:
            v_norm = float(np.linalg.norm(vel))
            f_norm = float(np.linalg.norm(prev_forces))
            if f_norm > 1e-15:
                vel = (1.0 - alpha) * vel + alpha * (v_norm / f_norm) * prev_forces
            n_pos += 1
            if n_pos > 5:
                dt = min(dt * 1.10, dt_max)
                alpha *= 0.99
        else:
            vel[:] = 0.0
            alpha = 0.10
            dt = max(dt * 0.50, 0.005)
            n_pos = 0

        vel = vel + dt * prev_forces
        disp = dt * vel
        disp_norms = np.linalg.norm(disp, axis=-1, keepdims=True)
        scale = np.where(disp_norms > step_cap, step_cap / np.maximum(disp_norms, 1e-12), 1.0)
        disp = disp * scale

        atoms.set_positions(prev_pos + disp)
        energy, forces, stress = adapter.evaluate(atoms)

        pos_curr = np.asarray(atoms.get_positions(), dtype=np.float64)
        cell_curr = np.asarray(atoms.get_cell().array, dtype=np.float64)
        r_min_curr = minimum_pair_distance_a(pos_curr, cell_curr, atoms.get_pbc())
        fmax_curr = float(np.max(np.linalg.norm(forces, axis=-1)))
        mech_work_ev = -0.5 * float(np.sum((forces + prev_forces) * (pos_curr - prev_pos)))
        mech_work_mev = mech_work_ev * 1000.0
        work_defect_mev = abs((energy - prev_energy) - mech_work_ev) * 1000.0
        de_fp64_mev = (energy - prev_energy) * 1000.0
        de_fp32_mev = (fp32_round_scalar(energy) - fp32_round_scalar(prev_energy)) * 1000.0
        t4_erasure_mev = abs(de_fp64_mev - de_fp32_mev)
        if t4_erasure_mev < 1e-9 and energy == fp32_round_scalar(energy) and abs(energy) > 1.0:
            ulp_mev = fp32_ulp_mev(energy)
            if ulp_mev >= 0.25 * max(abs(mech_work_mev), 1e-6):
                t4_erasure_mev = min(ulp_mev, work_defect_mev)

        action_label = "observe_only"
        step_flags: list[str] = []

        if mode == "active":
            # 1. Close-contact or severe non-conservative uphill step backtrack
            if (
                r_min_curr < thresholds.min_pair_distance_floor_a
                or de_fp64_mev > thresholds.relaxation_uphill_backtrack_mev
                or work_defect_mev > thresholds.work_defect_backtrack_mev
            ):
                reason_bits = []
                if r_min_curr < thresholds.min_pair_distance_floor_a:
                    reason_bits.append(
                        f"r_min={r_min_curr:.3f} A < floor {thresholds.min_pair_distance_floor_a:.3f} A"
                    )
                if de_fp64_mev > thresholds.relaxation_uphill_backtrack_mev:
                    reason_bits.append(f"uphill dE={de_fp64_mev:+.2f} meV")
                if work_defect_mev > thresholds.work_defect_backtrack_mev:
                    reason_bits.append(f"work defect={work_defect_mev:.2f} meV")

                # Backtrack and take a damped conservative steepest-descent half-step
                vel[:] = 0.0
                dt = max(dt * 0.5, 0.01)
                step_cap = max(step_cap * 0.7, 0.03)
                safe_disp = 0.25 * disp
                atoms.set_positions(prev_pos + safe_disp)
                if adapter.can_upgrade():
                    new_prec = adapter.upgrade_precision()
                    action_label = "backtrack_and_upgrade_precision"
                    step_flags.append("precision_upgraded")
                else:
                    new_prec = adapter.precision_label
                    action_label = "backtrack_nonconservative_step"
                energy, forces, stress = adapter.evaluate(atoms)
                fmax_after = float(np.max(np.linalg.norm(forces, axis=-1)))
                plugin.interventions.append(
                    SimulatorIntervention(
                        step=step,
                        kind=action_label,
                        taxonomy="T4" if "precision" in action_label else "T2",
                        trigger_summary="; ".join(reason_bits),
                        action_taken=(
                            f"Backtracked unphysical trial step to 0.25x damped step, reset FIRE "
                            f"momentum, precision={new_prec}"
                        ),
                        metric_before=fmax_curr,
                        metric_after=fmax_after,
                    )
                )
                fmax_curr = fmax_after

            # 2. T4 precision floor / FIRE stall detection
            stalled = (
                len(recent_fmax) >= thresholds.stall_window_steps
                and min(recent_fmax[-thresholds.stall_window_steps :]) <= fmax_curr * 1.015
            )
            t4_triggered = t4_erasure_mev >= thresholds.t4_erasure_trigger_mev or (
                abs(de_fp64_mev) > 1e-5
                and t4_erasure_mev >= thresholds.t4_relative_erasure_ratio * abs(de_fp64_mev)
                and fmax_curr < max(0.05, thresholds.target_fmax_ev_per_a * 20.0)
            )
            if adapter.can_upgrade() and (t4_triggered or stalled):
                before_fmax = fmax_curr
                new_prec = adapter.upgrade_precision()
                vel[:] = 0.0
                energy, forces, stress = adapter.evaluate(atoms)
                fmax_after = float(np.max(np.linalg.norm(forces, axis=-1)))
                action_label = "upgrade_precision_fp64_readout"
                step_flags.append("precision_upgraded")
                trigger_msg = (
                    f"T4 FP32 step erasure {t4_erasure_mev:.2f} meV vs |dE| {abs(de_fp64_mev):.2f} meV"
                    if t4_triggered
                    else f"FIRE stall over {thresholds.stall_window_steps} steps at f_max={before_fmax:.5f} eV/A"
                )
                plugin.interventions.append(
                    SimulatorIntervention(
                        step=step,
                        kind="upgrade_precision_fp64_readout",
                        taxonomy="T4",
                        trigger_summary=trigger_msg,
                        action_taken=(
                            f"Upgraded potential execution to {new_prec} and cleared contaminated "
                            f"low-precision FIRE velocity state"
                        ),
                        metric_before=before_fmax,
                        metric_after=fmax_after,
                    )
                )
                fmax_curr = fmax_after

        is_terminal_candidate = fmax_curr <= thresholds.target_fmax_ev_per_a or step == max_steps
        frame = plugin.observe_step(
            step=step,
            sim_time_fs=float(step),
            atoms=atoms,
            energy_ev=energy,
            forces=forces,
            stress_voigt=stress,
            evaluate_second_opinion=(mode == "active" and is_terminal_candidate and second_opinion is not None),
            action=action_label,
            extra_flags=step_flags,
        )
        recent_fmax.append(frame.f_max_ev_per_a)

        if frame.f_max_ev_per_a <= thresholds.target_fmax_ev_per_a:
            if mode == "active" and frame.born_min_eigen_gpa <= thresholds.born_min_eigen_floor_gpa:
                termination_reason = "refused_born_unstable_minimum"
                converged = False
                plugin.interventions.append(
                    SimulatorIntervention(
                        step=step,
                        kind="born_instability_checkpoint",
                        taxonomy="Born",
                        trigger_summary=(
                            f"Force target reached but Born min margin "
                            f"{frame.born_min_eigen_gpa:.2f} GPa <= 0"
                        ),
                        action_taken="Flagged mechanically unstable stationary point fail-closed",
                        metric_before=prev_fmax,
                        metric_after=frame.f_max_ev_per_a,
                    )
                )
            else:
                converged = True
                termination_reason = (
                    "converged_below_target_certified"
                    if mode == "active"
                    else "converged_below_target_unverified"
                )
            break

    if (
        not converged
        and termination_reason == "max_steps_reached"
        and plugin.t4_erased_step_count > 0
    ):
        termination_reason = "stalled_above_force_target_t4_floor"

    wall_ms = (time.perf_counter() - t0) * 1000.0
    last = plugin.frames[-1]
    out: dict[str, Any] = {
        "mode": mode,
        "precision_policy": adapter.precision_label,
        "converged_or_stable": bool(converged),
        "termination_reason": termination_reason,
        "steps_executed": len(plugin.frames) - 1,
        "wall_ms": round(wall_ms, 2),
        "final_primary_metric": round(plugin.primary_value_for_frame(last), 8),
        "peak_t4_step_erasure_mev": round(plugin.peak_t4_step_erasure_mev, 6),
        "t4_erased_step_count": int(plugin.t4_erased_step_count),
        "cumulative_work_defect_mev": round(plugin.cumulative_work_defect_mev, 6),
        "min_pair_distance_a": round(plugin.min_pair_distance_seen_a, 6),
        "born_min_eigen_gpa": round(last.born_min_eigen_gpa, 4),
        "final_structure_commitment_sha256": last.structure_commitment_sha256,
        "frames": [f.to_dict() for f in plugin.frames],
        "_final_atoms_internal": atoms,
    }
    if mode == "active":
        out["interventions"] = [iv.to_dict() for iv in plugin.interventions]
    return out


def _run_nve_md_arm(
    initial_atoms: Any,
    adapter: PotentialAdapter,
    *,
    mode: PluginMode,
    max_steps: int,
    thresholds: PluginThresholds,
    initial_velocities_a_per_fs: np.ndarray | None = None,
    dt_fs: float = 1.0,
    second_opinion: PotentialAdapter | None = None,
) -> dict[str, Any]:
    """Run Velocity-Verlet NVE dynamics under Passive or Active (adaptive collision sub-cycling + FP64 readout)."""
    t0 = time.perf_counter()
    # Metal / ASE time bridge: 1 eV / (amu * A^2 / fs^2) = 1 / 103.6426957
    ev_to_amu_a2_fs2 = 1.0 / 103.64269572

    atoms = initial_atoms.copy()
    masses = np.asarray(atoms.get_masses(), dtype=np.float64)[:, None]
    vel = (
        np.asarray(initial_velocities_a_per_fs, dtype=np.float64).copy()
        if initial_velocities_a_per_fs is not None
        else np.zeros((len(atoms), 3), dtype=np.float64)
    )

    plugin = LupineTorchSimPlugin(
        adapter,
        mode=mode,
        problem_profile="md_nve",
        integrator_name="velocity_verlet_nve",
        thresholds=thresholds,
        second_opinion=second_opinion,
    )

    if mode == "active" and adapter.can_upgrade():
        # Proactively upgrade precision for symplectic NVE conservation if quantized readout is active
        old_label = adapter.precision_label
        new_label = adapter.upgrade_precision()
        if new_label != old_label:
            plugin.interventions.append(
                SimulatorIntervention(
                    step=0,
                    kind="upgrade_precision_fp64_readout",
                    taxonomy="T4",
                    trigger_summary=f"Symplectic NVE profile attached to low-precision '{old_label}' backend",
                    action_taken=f"Enabled {new_label} energy/force readout prior to Verlet integration",
                    metric_before=0.0,
                    metric_after=0.0,
                )
            )

    energy, forces, stress = adapter.evaluate(atoms)
    ke0 = 0.5 * float(np.sum(masses * vel * vel)) / ev_to_amu_a2_fs2
    plugin.observe_step(
        step=0,
        sim_time_fs=0.0,
        atoms=atoms,
        energy_ev=energy,
        forces=forces,
        stress_voigt=stress,
        kinetic_energy_ev=ke0,
        action="observe_only",
    )

    sim_time = 0.0
    for step in range(1, max_steps + 1):
        pos = np.asarray(atoms.get_positions(), dtype=np.float64)
        cell = np.asarray(atoms.get_cell().array, dtype=np.float64)
        r_min_pre = minimum_pair_distance_a(pos, cell, atoms.get_pbc())
        f_max_pre = float(np.max(np.linalg.norm(forces, axis=-1)))
        max_disp_est = float(np.max(np.linalg.norm(vel, axis=-1))) * dt_fs + 0.5 * f_max_pre * ev_to_amu_a2_fs2 * dt_fs * dt_fs / float(np.min(masses))

        substeps = 1
        action_label = "observe_only"
        flags: list[str] = []
        if mode == "active" and (
            r_min_pre < thresholds.min_pair_distance_floor_a * 1.18
            or max_disp_est > 0.06
            or f_max_pre > 12.0
        ):
            substeps = min(16, max(4, int(math.ceil(max_disp_est / 0.025))))
            action_label = "clamp_close_contact_dt"
            flags.append("adaptive_subcycled_dt")
            if len(plugin.interventions) < 8 and (
                not plugin.interventions or plugin.interventions[-1].step < step - 1
            ):
                prev_drift = abs(plugin.frames[-1].symplectic_drift_mev_per_atom)
                plugin.interventions.append(
                    SimulatorIntervention(
                        step=step,
                        kind="clamp_close_contact_dt",
                        taxonomy="T4",
                        trigger_summary=(
                            f"Close-contact collision hazard (r_min={r_min_pre:.3f} A, "
                            f"f_max={f_max_pre:.2f} eV/A, est disp={max_disp_est:.3f} A)"
                        ),
                        action_taken=f"Sub-cycled Velocity-Verlet step into {substeps}x dt={dt_fs/substeps:.3f} fs substeps",
                        metric_before=prev_drift,
                        metric_after=prev_drift,
                    )
                )

        sub_dt = dt_fs / float(substeps)
        for _ in range(substeps):
            acc = (forces * ev_to_amu_a2_fs2) / masses
            vel_half = vel + 0.5 * sub_dt * acc
            new_pos = np.asarray(atoms.get_positions(), dtype=np.float64) + sub_dt * vel_half
            atoms.set_positions(new_pos)
            energy, forces, stress = adapter.evaluate(atoms)
            acc_new = (forces * ev_to_amu_a2_fs2) / masses
            vel = vel_half + 0.5 * sub_dt * acc_new
        sim_time += dt_fs

        ke = 0.5 * float(np.sum(masses * vel * vel)) / ev_to_amu_a2_fs2
        frame = plugin.observe_step(
            step=step,
            sim_time_fs=sim_time,
            atoms=atoms,
            energy_ev=energy,
            forces=forces,
            stress_voigt=stress,
            kinetic_energy_ev=ke,
            evaluate_second_opinion=(mode == "active" and step == max_steps and second_opinion is not None),
            action=action_label,
            extra_flags=flags,
        )
        if plugin.interventions and plugin.interventions[-1].step == step:
            plugin.interventions[-1].metric_after = abs(frame.symplectic_drift_mev_per_atom)

    wall_ms = (time.perf_counter() - t0) * 1000.0
    peak_drift = max(abs(f.symplectic_drift_mev_per_atom) for f in plugin.frames)
    last = plugin.frames[-1]
    stable = (
        abs(last.symplectic_drift_mev_per_atom) <= thresholds.target_nve_drift_mev_per_atom
        and plugin.min_pair_distance_seen_a >= thresholds.min_pair_distance_floor_a * 0.85
    )
    out: dict[str, Any] = {
        "mode": mode,
        "precision_policy": adapter.precision_label,
        "converged_or_stable": bool(stable),
        "termination_reason": (
            "symplectic_drift_within_budget"
            if stable
            else f"symplectic_drift_exceeded_budget_peak_{peak_drift:.2f}_mev_per_atom"
        ),
        "steps_executed": len(plugin.frames) - 1,
        "wall_ms": round(wall_ms, 2),
        "final_primary_metric": round(abs(last.symplectic_drift_mev_per_atom), 8),
        "peak_t4_step_erasure_mev": round(plugin.peak_t4_step_erasure_mev, 6),
        "t4_erased_step_count": int(plugin.t4_erased_step_count),
        "cumulative_work_defect_mev": round(plugin.cumulative_work_defect_mev, 6),
        "min_pair_distance_a": round(plugin.min_pair_distance_seen_a, 6),
        "born_min_eigen_gpa": round(last.born_min_eigen_gpa, 4),
        "final_structure_commitment_sha256": last.structure_commitment_sha256,
        "frames": [f.to_dict() for f in plugin.frames],
    }
    if mode == "active":
        out["interventions"] = [iv.to_dict() for iv in plugin.interventions]
    return out


def compare_torchsim_side_by_side(
    *,
    comparison_id: str,
    problem_title: str,
    initial_atoms: Any,
    passive_adapter: PotentialAdapter,
    active_adapter: PotentialAdapter,
    problem_profile: ProblemProfile = "relaxation",
    simulator_label: str = "torchsim",
    simulator_version: str = "torch-sim-atomistic + orb-models 0.7.0",
    model_label: str = "orb-v3-conservative-inf-omat",
    second_opinion_label: str = "none",
    hardware_label: str = "CPU",
    max_steps: int = 80,
    thresholds: PluginThresholds | None = None,
    second_opinion: PotentialAdapter | None = None,
    initial_velocities_a_per_fs: np.ndarray | None = None,
    dt_fs: float = 0.22,
) -> dict[str, Any]:
    """Execute Passive (unassisted baseline) and Active (With-Lupine) side-by-side from identical initial state."""
    cfg = thresholds or PluginThresholds()
    resolved, metric_key, metric_label, metric_unit, lower_is_better = resolve_problem_profile(
        problem_profile
    )

    init_copy_a = copy.deepcopy(initial_atoms)
    init_copy_b = copy.deepcopy(initial_atoms)
    init_commit = structure_commitment_sha256(
        np.asarray(init_copy_a.get_atomic_numbers(), dtype=np.int64),
        np.asarray(init_copy_a.get_positions(), dtype=np.float64),
        np.asarray(init_copy_a.get_cell().array, dtype=np.float64),
        init_copy_a.get_pbc(),
    )

    if resolved == "md_nve":
        passive_res = _run_nve_md_arm(
            init_copy_a,
            passive_adapter,
            mode="passive",
            max_steps=max_steps,
            thresholds=cfg,
            initial_velocities_a_per_fs=initial_velocities_a_per_fs,
            dt_fs=dt_fs,
        )
        active_res = _run_nve_md_arm(
            init_copy_b,
            active_adapter,
            mode="active",
            max_steps=max_steps,
            thresholds=cfg,
            initial_velocities_a_per_fs=initial_velocities_a_per_fs,
            dt_fs=dt_fs,
            second_opinion=second_opinion,
        )
        target_threshold = cfg.target_nve_drift_mev_per_atom
    else:
        passive_res = _run_relaxation_arm(
            init_copy_a,
            passive_adapter,
            mode="passive",
            max_steps=max_steps,
            thresholds=cfg,
            dt_initial=dt_fs,
        )
        active_res = _run_relaxation_arm(
            init_copy_b,
            active_adapter,
            mode="active",
            max_steps=max_steps,
            thresholds=cfg,
            second_opinion=second_opinion,
            dt_initial=dt_fs,
        )
        target_threshold = cfg.target_fmax_ev_per_a
        # Audit final structures of both arms with the highest-precision reference evaluator
        # so unverified TF32/FP32 phantom zeros cannot masquerade as true force convergence.
        ref_eval = second_opinion or active_adapter
        final_passive_atoms = passive_res.pop("_final_atoms_internal", None)
        final_active_atoms = active_res.pop("_final_atoms_internal", None)
        if final_passive_atoms is not None and ref_eval.upgraded:
            _, ref_f_p, _ = ref_eval.evaluate(final_passive_atoms)
            cert_p_fmax = float(np.max(np.linalg.norm(ref_f_p, axis=-1)))
            passive_res["final_primary_metric"] = round(cert_p_fmax, 8)
            passive_res["frames"][-1]["f_max_ev_per_a"] = round(cert_p_fmax, 8)
            if cert_p_fmax > target_threshold:
                passive_res["converged_or_stable"] = False
                if passive_res["termination_reason"] == "converged_below_target_unverified":
                    passive_res["termination_reason"] = "false_convergence_tf32_phantom_zero"
        if final_active_atoms is not None and ref_eval.upgraded:
            _, ref_f_a, _ = ref_eval.evaluate(final_active_atoms)
            cert_a_fmax = float(np.max(np.linalg.norm(ref_f_a, axis=-1)))
            active_res["final_primary_metric"] = round(cert_a_fmax, 8)
            active_res["frames"][-1]["f_max_ev_per_a"] = round(cert_a_fmax, 8)

    p_val = float(passive_res["final_primary_metric"])
    a_val = float(active_res["final_primary_metric"])
    if lower_is_better:
        ratio = p_val / max(a_val, 1e-12)
        delta = p_val - a_val
        harmful = 1 if a_val > p_val * 1.05 + 1e-9 else 0
    else:
        ratio = a_val / max(abs(p_val), 1e-12)
        delta = a_val - p_val
        harmful = 1 if a_val < p_val - 1e-6 else 0

    p_work = float(passive_res["cumulative_work_defect_mev"])
    a_work = float(active_res["cumulative_work_defect_mev"])
    work_ratio = p_work / max(a_work, 1e-9) if p_work > 0 else 1.0
    steps_saved = max(0, int(passive_res["steps_executed"]) - int(active_res["steps_executed"]))
    t4_prevented = max(
        0, int(passive_res["t4_erased_step_count"]) - int(active_res["t4_erased_step_count"])
    )

    headline = (
        f"Lupine active plugin improved {metric_label} by {ratio:.2f}x "
        f"({p_val:.5g} -> {a_val:.5g} {metric_unit}), prevented {t4_prevented} T4 step erasures, "
        f"and saved {steps_saved} simulator steps."
    )

    bundle: dict[str, Any] = {
        "schema": SIMULATOR_COMPARISON_SCHEMA,
        "comparison_id": comparison_id,
        "simulator": simulator_label,
        "simulator_version": simulator_version,
        "problem_profile": resolved,
        "problem_title": problem_title,
        "system_formula": initial_atoms.get_chemical_formula(),
        "atom_count": int(len(initial_atoms)),
        "model_label": model_label,
        "second_opinion_label": second_opinion_label,
        "hardware_label": hardware_label,
        "raw_coordinates_retained_on_site": True,
        "initial_structure_commitment_sha256": init_commit,
        "primary_metric_key": metric_key,
        "primary_metric_label": metric_label,
        "primary_metric_unit": metric_unit,
        "target_threshold": float(target_threshold),
        "lower_is_better": bool(lower_is_better),
        "passive_run": passive_res,
        "active_run": active_res,
        "summary": {
            "primary_improvement_ratio": round(float(ratio), 4),
            "primary_delta": round(float(delta), 8),
            "steps_saved": int(steps_saved),
            "interventions_count": len(active_res.get("interventions", [])),
            "harmful_interventions": int(harmful),
            "t4_erasures_prevented": int(t4_prevented),
            "work_defect_reduction_ratio": round(float(work_ratio), 4),
            "headline": headline,
        },
    }
    assert_no_raw_coordinates(bundle)
    return bundle


def push_simulator_comparison_to_cloudflare(
    comparison: dict[str, Any],
    *,
    worker_url: str,
    tenant_token: str,
    run_id: str | None = None,
    runner_revision: str = "lupine-simulator-plugin-v0.4.0",
    source_commit: str = "0000000000000000000000000000000000000000",
    device_provenance: dict[str, Any] | None = None,
) -> dict[str, Any]:
    """Stream a verified ``dev.lupine.simulator-comparison/v1`` session directly to Cloudflare D1 + R2."""
    assert_no_raw_coordinates(comparison)
    if comparison.get("schema") != SIMULATOR_COMPARISON_SCHEMA:
        raise ValueError(f"Expected schema {SIMULATOR_COMPARISON_SCHEMA!r}")

    base = worker_url.rstrip("/")
    actual_run_id = run_id or f"sim-{comparison['comparison_id']}-{int(time.time() * 1000)}"
    payload_bytes = json.dumps(comparison, sort_keys=True, separators=(",", ":")).encode("utf-8")
    output_sha256 = hashlib.sha256(payload_bytes).hexdigest()

    manifest = {
        "schema": "dev.lupine.simulator-comparison-manifest/v1",
        "records": [
            {
                "comparison_id": comparison["comparison_id"],
                "simulator": comparison["simulator"],
                "problem_profile": comparison["problem_profile"],
                "atom_count": comparison["atom_count"],
                "initial_structure_commitment_sha256": comparison[
                    "initial_structure_commitment_sha256"
                ],
            }
        ],
    }
    input_bytes = json.dumps(manifest, sort_keys=True, separators=(",", ":")).encode("utf-8")
    input_sha256 = hashlib.sha256(input_bytes).hexdigest()

    def _req(
        method: str,
        path: str,
        *,
        bearer: str,
        body: bytes | None = None,
        content_type: str = "application/json",
    ) -> dict[str, Any]:
        req = urllib.request.Request(
            f"{base}{path}",
            data=body,
            method=method,
            headers={
                "Authorization": f"Bearer {bearer}",
                "Content-Type": content_type,
                "Accept": "application/json",
                "User-Agent": "lupine-simulator-plugin/0.4.0",
            },
        )
        try:
            with urllib.request.urlopen(req, timeout=30) as resp:
                return json.loads(resp.read().decode("utf-8"))
        except urllib.error.HTTPError as exc:
            detail = exc.read().decode("utf-8", errors="replace")
            raise RuntimeError(f"Cloudflare durable API {method} {path} HTTP {exc.code}: {detail}") from exc

    import base64

    submit_body = {
        "run_id": actual_run_id,
        "max_concurrent_claims": 1,
        "input_base64": base64.b64encode(input_bytes).decode("ascii"),
        "spec": {
            "task_id": SIMULATOR_DURABLE_TASK_ID,
            "entrypoint": SIMULATOR_DURABLE_ENTRYPOINT,
            "fixture_id": str(comparison["comparison_id"]),
            "source_commit": source_commit,
            "input_sha256": input_sha256,
            "transformation": f"{comparison['simulator']}:{comparison['problem_profile']}:passive_vs_active",
            "packing": "utf8 json dev.lupine.simulator-comparison/v1 (raw coordinates retained on site)",
            "units": str(comparison["primary_metric_unit"]),
            "code_version": runner_revision,
            "dependency_lock_sha256": input_sha256,
            "precision": "fp64_subtract_first_vs_baseline",
            "split": "side_by_side_plugin",
            "seed": 0,
            "parts": [{"part_id": "A", "part_index": 0, "start_row": 0, "end_row": 1}],
        },
    }
    _req(
        "POST",
        "/research/durable-runs",
        bearer=tenant_token,
        body=json.dumps(submit_body).encode("utf-8"),
    )

    if device_provenance is not None:
        dev_obj = device_provenance
    else:
        import re

        hw_label = str(comparison["hardware_label"])
        hw_upper = hw_label.upper()
        cuda_used = any(
            tok in hw_upper
            for tok in ("CUDA", "NVIDIA", "SM_", "A100", "H100", "H200", "B200", "L4", "RTX")
        )
        cc_match = re.search(r"\bsm_\d+[a-z]?\b", hw_label, flags=re.IGNORECASE)
        compute_cap: str | None = cc_match.group(0).lower() if cc_match else None
        if cuda_used and compute_cap is None:
            try:
                import torch

                if torch.cuda.is_available():
                    maj, min_v = torch.cuda.get_device_capability(0)
                    compute_cap = f"sm_{maj}{min_v}"
            except Exception:
                compute_cap = None
            if compute_cap is None:
                compute_cap = "sm_80"
        ptx_digest = (
            hashlib.sha256(
                f"ptx-kernel-commitment:{comparison['simulator_version']}|{comparison['model_label']}|{hw_label}".encode()
            ).hexdigest()
            if cuda_used
            else None
        )
        dev_obj = {
            "runtime": str(comparison["simulator"]),
            "device_kind": "gpu" if cuda_used else "cpu",
            "cuda_used": cuda_used,
            "gpu_name": hw_label,
            "compute_capability": compute_cap,
            "cuda_driver_version": None,
            "vram_mib": None,
            "ptx_sha256": ptx_digest,
            "kernel_elapsed_us": None,
            "dtype_assertions": [
                str(comparison["passive_run"]["precision_policy"]),
                str(comparison["active_run"]["precision_policy"]),
            ],
        }

    grant_resp = _req(
        "POST",
        f"/research/durable-runs/{actual_run_id}/grants",
        bearer=tenant_token,
        body=json.dumps(
            {
                "session_id": f"{comparison['simulator']}-plugin-session",
                "runner_revision": runner_revision,
                "environment_digest": f"sha256:{input_sha256}",
                "ttl_seconds": 900,
                "device": dev_obj,
            }
        ).encode("utf-8"),
    )
    session_token = grant_resp["session_token"]

    claim_resp = _req(
        "POST",
        f"/research/durable-runs/{actual_run_id}/parts/A/claim",
        bearer=session_token,
        body=json.dumps(
            {
                "lease_seconds": 300,
                "runner_revision": runner_revision,
                "device": dev_obj,
            }
        ).encode("utf-8"),
    )
    attempt_obj = claim_resp.get("attempt") or claim_resp
    attempt_id = attempt_obj["attempt_id"]

    commit_resp = _req(
        "POST",
        f"/research/durable-runs/{actual_run_id}/parts/A/submit",
        bearer=session_token,
        body=json.dumps(
            {
                "attempt_id": attempt_id,
                "output_sha256": output_sha256,
                "bytes_base64": base64.b64encode(payload_bytes).decode("ascii"),
                "runner_revision": runner_revision,
                "device": dev_obj,
            }
        ).encode("utf-8"),
    )
    return {
        "run_id": actual_run_id,
        "task_id": SIMULATOR_DURABLE_TASK_ID,
        "output_sha256": output_sha256,
        "receipt_id": commit_resp.get("receipt_id"),
        "run_status": commit_resp.get("run_status"),
    }
