#!/usr/bin/env python3
"""
Tracks B, C & Runtime CUDA sm_90 PTX Pipeline for TMS 2027 Error-Geometry v2
("From Transferability to Prediction: The Error Geometry of Interatomic Potentials").

Executes on Colab NVIDIA GPU immediately after Track A (`results-elastic-AE-{pbe,r2scan}-v1.json`):
1. Track B — Multi-Lineage Foundation MLIP Panel, FP32 vs FP64 T4 Finite-Strain Audit, &
   True Sloppy-Model Parameter Jacobian Gram Spectra:
   - Evaluates live GPU checkpoints (`mace-mp-small`, `mace-mp-medium`, `mace-mp-large`,
     `mace-mpa-0-medium`, `mace-omat-0-medium`, `sevennet-0`, `orb-v3-conservative`, `chgnet`)
     in BOTH float64 and float32 (where supported by backend) across all 17 union cubic metals
     through the exact `harness.py` finite-strain algorithm, plus integrates the 8 committed
     MatPES 4x2 cells (`m3gnet`, `tensornet`, `qet`, `chgnet_matpes` x `{pbe, r2scan}`)
     -> M >= 14 checkpoints across >= 7 distinct lineage blocks!
   - Quantifies real neural-network FP32 vs FP64 T4 finite-strain stiffness corruption (GPa)
     and Participation Ratio (PR) drift.
   - Computes lineage-weighted inter-model residual geometry against Track A All-Electron PBE,
     Track A All-Electron r2SCAN, and Simmons & Wang Experiment in both GPa and dimensionless
     relative gauges, tested against both Lineage Sign-Flip Nulls and Haar O(3) Born-Cone Nulls.
   - Computes exact autograd parameter-space readout Jacobians J_m(theta) = d(C11,C12,C44)/d(theta)
     and observable Gram spectra G_m(theta) = J_m(theta) J_m(theta)^T, comparing true parameter
     hyper-ribbons against inter-model residual covariance C.
2. Track C — Prospective Chart-Local 3-Vector Error Prediction on 452 de Jong (2015) VASP PBE
   Cubic Crystals (63 Randomized Compound Clusters 21/21/21 + 3 Isolated OOD Unary Clusters)
   & Zero-Shot OOD Transfer to Track A 17 All-Electron Metals:
   - Fits 8-D Procrustes-aligned Platonic-JEPA crystal chart strictly on `train` (138 compounds, 0 unaries).
   - Trains WeightSpace Labs `weightspacelabs/theta-3B` 128-D hypersphere `8 -> 4 -> 3` ReLU
     3-vector micro-specialists strictly on `train`, builds a 16-specialist weight-space zoo
     (`pipeline.encode`) + 128-D hypersphere perturbation stiffness Gram spectrum, and clips
     decoded FP64 weights `(W1, b1, W2, b2)` into `[-10, 10]` BEFORE conformal calibration.
   - Calibrates the pre-registered one-score simultaneous 3-coordinate cluster-exchangeable
     conformal quantile `S_g = Quantile_0.90_{i in g}(max_k |r_ik - rhat_ik| / s_k)` at rank
     `20 / 21` (`>= 20/22 = 90.91%` marginal new-cluster coverage) strictly ONCE on `conformal_cal`.
3. Runtime CUDA `sm_90` PTX Compilation & Conformance:
   - Compiles `voigt_finite_strain_fp64.sm90.ptx`, `voigt_finite_strain_buggy_fp32.sm90.ptx`,
     and `theta_born_elastic_vector_gate_fp64.sm90.ptx` (`nvcc -O3 -arch=sm_90 --fmad=false --ptx`)
     plus native GPU shared library, verifying `< 1e-6 GPa` agreement with FP64 `spec_math`,
     `0` Mouhat-Coudert Born violations, and bit-exact zero mutation on refused rows, then
     evaluates untouched `confirmatory_test` ONCE against all 6 required comparators.
"""
from __future__ import annotations

from collections import defaultdict
import ctypes
import gzip
import hashlib
import io
import json
import math
import os
from pathlib import Path
import subprocess
import sys
import time

os.environ["TORCH_FORCE_NO_WEIGHTS_ONLY_LOAD"] = "1"
os.environ["TOKENIZERS_PARALLELISM"] = "false"

WORK_DIR = Path("/content/tms2027_bc_work")
OUT_DIR = WORK_DIR / "out"
PTX_DIR = OUT_DIR / "ptx"
OUT_DIR.mkdir(parents=True, exist_ok=True)
PTX_DIR.mkdir(parents=True, exist_ok=True)

PREREG_MANIFEST_SHA256 = "c392005ebabb1e0cbfd772b3ddb700ef949bc97b11412df34e8a6ea4bd98b17d"
PREREG_CONTENT_HASH = "sha256:e2093e8a9ad1818c3aa195df1797250d06ae635ab3ebb4dc6efdb5d3bcfd4ccc"
EXPECTED_DEJONG_GZ_SHA256 = "8c3b342f75da7e7baa1b769b59554485fd647f4cb1da9318d0d1ba3b3b838183"
EXPECTED_DEJONG_LOCK_SHA256 = "cc964423549f8bcfebb042a7b80834d66e5c2352711820b5c12503da0ea6b927"


def ensure_packages() -> None:
    print("[1/8] Checking / installing GPU MLIP & Theta-3B packages...", flush=True)
    base_pkgs = [
        ("ase", "ase>=3.23.0"),
        ("scipy", "scipy>=1.11.0"),
        ("chgnet", "chgnet>=0.4.0"),
        ("mace", "mace-torch>=0.3.16"),
        ("theta", "wsl-theta"),
    ]
    missing = []
    for mod, pkg in base_pkgs:
        try:
            __import__(mod)
        except ImportError:
            missing.append(pkg)
    if missing:
        subprocess.check_call(
            [sys.executable, "-m", "pip", "install", "--prefer-binary", "--progress-bar", "off", *missing]
        )
    # Optional extra independent lineage packages (SevenNet, Orb-v3)
    for mod, pkg in [("sevenn", "sevenn"), ("orb_models", "orb-models")]:
        try:
            __import__(mod)
        except ImportError:
            try:
                subprocess.check_call(
                    [sys.executable, "-m", "pip", "install", "--prefer-binary", "--progress-bar", "off", pkg]
                )
            except Exception as exc:
                print(f"      [optional pkg note] {pkg}: {exc}", flush=True)


ensure_packages()

import numpy as np
from scipy.stats import ortho_group
import torch
import torch.nn as nn
import torch.nn.functional as F
from torch.func import functional_call
from ase import Atoms
from ase.build import bulk
from ase.io import read as ase_read
from ase.units import GPa as ASE_GPA
from theta import WeightSpacePipeline
from theta.windowing import Window, to_state_dict

SEED = 20261208
torch.manual_seed(SEED)
np.random.seed(SEED)
torch.backends.cuda.matmul.allow_tf32 = False
torch.backends.cudnn.allow_tf32 = False

FCC_PRIMARY_8 = ["Al", "Cu", "Ni", "Ag", "Au", "Pt", "Pd", "Pb"]
FCC_EXT_2 = ["Ca", "Sr"]
BCC_7 = ["Fe", "Cr", "Mo", "W", "V", "Nb", "Ta"]
ALL_17_METALS = FCC_PRIMARY_8 + FCC_EXT_2 + BCC_7
STRUCTURE_17 = {el: ("fcc" if el in FCC_PRIMARY_8 + FCC_EXT_2 else "bcc") for el in ALL_17_METALS}
A0_GUESS_17 = {
    "Al": 4.05, "Cu": 3.61, "Ni": 3.52, "Ag": 4.09, "Au": 4.08,
    "Pt": 3.92, "Pd": 3.89, "Pb": 4.95, "Ca": 5.58, "Sr": 6.08,
    "Fe": 2.87, "Cr": 2.88, "Mo": 3.15, "W": 3.16,
    "V": 3.03, "Nb": 3.30, "Ta": 3.30,
}
EXP_REF_15_GPA = {
    "Al": (107.0, 60.9, 28.3), "Cu": (169.0, 122.0, 75.3), "Ni": (247.0, 153.0, 122.0),
    "Ag": (124.0, 93.4, 46.1), "Au": (192.4, 162.9, 39.8), "Pt": (346.7, 250.7, 76.5),
    "Pd": (234.1, 176.1, 71.2), "Pb": (49.5, 42.3, 14.9),
    "Fe": (230.0, 135.0, 117.0), "Cr": (350.0, 67.0, 100.8), "Mo": (463.7, 157.8, 109.2),
    "W": (522.4, 204.4, 160.6), "V": (232.4, 119.4, 43.7), "Nb": (246.5, 134.5, 28.7),
    "Ta": (266.3, 158.2, 87.4),
}


def sha256_bytes(b: bytes) -> str:
    return hashlib.sha256(b).hexdigest()


def mouhat_born_stable(c11: float, c12: float, c44: float, eps: float = 0.0) -> bool:
    return (c11 - c12 > eps) and (c11 + 2.0 * c12 > 3.0 * eps) and (c44 > eps)


def pr_of_cov(mat_3x3: np.ndarray) -> float:
    evals = np.maximum(np.linalg.eigvalsh(mat_3x3), 0.0)
    s1 = float(np.sum(evals))
    s2 = float(np.sum(evals ** 2))
    return (s1 * s1 / s2) if s2 > 1e-18 else float("nan")


# --- Exact harness.py finite-strain stiffness evaluator ---
def strain_iso(eps: float) -> np.ndarray:
    return np.eye(3, dtype=np.float64) * eps


def strain_volconst(eps: float) -> np.ndarray:
    return np.diag([1.0 + eps, 1.0 + eps, 1.0 / ((1.0 + eps) ** 2)]) - np.eye(3, dtype=np.float64)


def strain_shear(eps: float) -> np.ndarray:
    f = np.eye(3, dtype=np.float64)
    f[0, 1] = eps
    f[1, 0] = eps
    return f - np.eye(3, dtype=np.float64)


def compute_harness_elastic_17(element: str, eval_energy_fn, eps_max: float = 0.005) -> dict:
    """Identical strain-energy protocol to replication/error-geometry/harness.py."""
    st = STRUCTURE_17[element]
    a_guess = A0_GUESS_17[element]
    tmpl = bulk(element, st, a=a_guess, cubic=True)
    s_eos = np.linspace(-0.05, 0.05, 11)
    eos_frames = []
    for eps in s_eos:
        at = tmpl.copy()
        at.set_cell(at.cell * (1.0 + eps), scale_atoms=True)
        eos_frames.append(at)
    e_eos = np.array(eval_energy_fn(eos_frames), dtype=np.float64)
    c_eos = np.polyfit(s_eos, e_eos, 2)
    eps_min = float(-c_eos[1] / (2.0 * c_eos[0]))
    a0_opt = float(a_guess * (1.0 + eps_min))
    fit_eos = np.polyval(c_eos, s_eos)
    r2_a0 = float(1.0 - np.sum((e_eos - fit_eos) ** 2) / max(1e-18, np.sum((e_eos - e_eos.mean()) ** 2)))

    base = bulk(element, st, a=a0_opt, cubic=True)
    v0 = float(base.get_volume())
    eps_iso = np.linspace(-eps_max * 2.0, eps_max * 2.0, 9)
    eps_grid = np.linspace(-eps_max, eps_max, 9)

    all_frames = []
    for fn, grid in ((strain_iso, eps_iso), (strain_volconst, eps_grid), (strain_shear, eps_grid)):
        for eps in grid:
            at = base.copy()
            fmat = np.eye(3) + fn(float(eps))
            at.set_cell(at.cell @ fmat.T, scale_atoms=True)
            all_frames.append(at)

    e_all = np.array(eval_energy_fn(all_frames), dtype=np.float64)
    e_i, e_vc, e_sh = e_all[:9], e_all[9:18], e_all[18:27]

    def fit_curv(grid, es):
        c = np.polyfit(grid, es, 2)
        curv = float(2.0 * c[0] / v0)
        fe = np.polyval(c, grid)
        r2 = float(1.0 - np.sum((es - fe) ** 2) / max(1e-18, np.sum((es - es.mean()) ** 2)))
        return curv, r2

    k_curv, r2_iso = fit_curv(eps_iso, e_i)
    vc_curv, r2_vc = fit_curv(eps_grid, e_vc)
    sh_curv, r2_sh = fit_curv(eps_grid, e_sh)

    k_gpa = k_curv / 9.0 / ASE_GPA
    vc_gpa = vc_curv / 6.0 / ASE_GPA
    c44 = sh_curv / 4.0 / ASE_GPA
    c11 = (3.0 * k_gpa + 2.0 * vc_gpa) / 3.0
    c12 = (3.0 * k_gpa - vc_gpa) / 3.0

    # Also record centered 3-point second-difference C44 at inner step eps = 0.0025 (indices 6, 4, 2)
    # and eps = 0.00125 (indices 5, 4, 3) to test real neural-network second-difference T4 cancellation!
    c44_3pt_0025 = float(((e_sh[6] - e_sh[4]) + (e_sh[2] - e_sh[4])) / (4.0 * v0 * (0.0025 ** 2)) / ASE_GPA)
    c44_3pt_00125 = float(((e_sh[5] - e_sh[4]) + (e_sh[3] - e_sh[4])) / (4.0 * v0 * (0.00125 ** 2)) / ASE_GPA)

    failures = []
    if r2_a0 < 0.99:
        failures.append(f"a0_R2={r2_a0:.4f}")
    for r2, nm in ((r2_iso, "iso"), (r2_vc, "volconst"), (r2_sh, "shear")):
        if r2 < 0.95:
            failures.append(f"{nm}_R2={r2:.4f}")

    return {
        "element": element,
        "structure": st,
        "a0_ang": round(a0_opt, 5),
        "v0_ang3": round(v0, 5),
        "C11": float(c11),
        "C12": float(c12),
        "C44": float(c44),
        "C44_3pt_0p0025": c44_3pt_0025,
        "C44_3pt_0p00125": c44_3pt_00125,
        "R2_iso": round(r2_iso, 6),
        "R2_volconst": round(r2_vc, 6),
        "R2_shear": round(r2_sh, 6),
        "shear_energies_ev": [float(x) for x in e_sh],
        "mouhat_born_stable": mouhat_born_stable(float(c11), float(c12), float(c44), 0.0),
        "failures": failures,
    }


def load_mlip_panel():
    print("[2/8] Loading multi-lineage foundation MLIP panel on GPU (FP64 & FP32)...", flush=True)
    import ase.constraints
    try:
        import ase.filters
        for _attr in ("ExpCellFilter", "FrechetCellFilter", "StrainFilter", "UnitCellFilter"):
            if not hasattr(ase.constraints, _attr) and hasattr(ase.filters, _attr):
                setattr(ase.constraints, _attr, getattr(ase.filters, _attr))
    except Exception:
        pass

    from chgnet.model.dynamics import CHGNetCalculator
    from chgnet.model.model import CHGNet
    from mace.calculators import mace_mp

    device = "cuda" if torch.cuda.is_available() else "cpu"
    panel = {}

    mace_specs = [
        ("mace-mp-small", "small", "L1_MACE_MPtrj"),
        ("mace-mp-medium", "medium", "L1_MACE_MPtrj"),
        ("mace-mp-large", "large", "L1_MACE_MPtrj"),
        ("mace-mpa-0-medium", "medium-mpa-0", "L2_MACE_MPA0"),
        ("mace-omat-0-medium", "medium-omat-0", "L3_MACE_OMat24"),
    ]
    for mid, tag, lineage in mace_specs:
        try:
            c64 = mace_mp(model=tag, device=device, default_dtype="float64")
            c32 = mace_mp(model=tag, device=device, default_dtype="float32")
            for c in (c64, c32):
                for m in c.models:
                    m.eval()
                    for p in m.parameters():
                        p.requires_grad_(False)
            panel[mid] = {"kind": "mace", "tag": tag, "lineage": lineage, "calc_f64": c64, "calc_f32": c32}
            print(f"      Loaded {mid} ({tag}, lineage={lineage}, FP64+FP32)", flush=True)
        except Exception as exc:
            print(f"      [skip] {mid}: {exc}", flush=True)

    # CHGNet (Lineage 4)
    chg = CHGNet.load(use_device=device)
    chg.eval()
    for p in chg.parameters():
        p.requires_grad_(False)
    chg_calc = CHGNetCalculator(model=chg, use_device=device)
    panel["chgnet"] = {"kind": "chgnet", "tag": "0.3.0", "lineage": "L4_CHGNet_MPtrj", "model": chg, "calc": chg_calc}
    print("      Loaded chgnet (0.3.0, lineage=L4_CHGNet_MPtrj)", flush=True)

    # SevenNet-0 (Lineage 5, if available)
    try:
        from sevenn.sevennet_calculator import SevenNetCalculator
        s7_64 = None
        s7_32 = SevenNetCalculator("7net-0", device=device)
        panel["sevennet-0"] = {"kind": "ase_generic", "tag": "7net-0", "lineage": "L5_SevenNet0", "calc_f32": s7_32, "calc_f64": s7_64}
        print("      Loaded sevennet-0 (7net-0, lineage=L5_SevenNet0)", flush=True)
    except Exception as exc:
        print(f"      [note] sevennet-0 unavailable: {exc}", flush=True)

    # Orb-v3 conservative (Lineage 6, if available)
    try:
        from orb_models.forcefield import pretrained
        from orb_models.forcefield.calculator import ORBCalculator
        orb_ff = pretrained.orb_v3_conservative_inf_omat(device=device, precision="float64")
        orb_ff32 = pretrained.orb_v3_conservative_inf_omat(device=device, precision="float32-high")
        panel["orb-v3-omat"] = {
            "kind": "ase_generic",
            "tag": "orb-v3-conservative-inf-omat",
            "lineage": "L6_OrbV3_OMat",
            "calc_f64": ORBCalculator(orb_ff, device=device),
            "calc_f32": ORBCalculator(orb_ff32, device=device),
        }
        print("      Loaded orb-v3-omat (lineage=L6_OrbV3_OMat, FP64+FP32)", flush=True)
    except Exception as exc:
        print(f"      [note] orb-v3-omat unavailable: {exc}", flush=True)

    return panel


def eval_energies_mace_fast(calc, frames: list[Atoms], batch_size: int = 32, want_invariant_desc: bool = False):
    from mace.tools import torch_geometric
    model = calc.models[0]
    e_unit = float(getattr(calc, "energy_units_to_eV", 1.0))
    energies = []
    descs = []
    with torch.no_grad():
        for start in range(0, len(frames), batch_size):
            chunk = frames[start:start + batch_size]
            configs = [calc._atoms_to_batch(at.copy()) for at in chunk]
            if len(configs) == 1:
                b = configs[0]
                d = calc._clone_batch(b).to_dict() if hasattr(calc, "_clone_batch") else b.to_dict()
                out = model(d, compute_force=False, compute_virials=False, compute_stress=False)
                energies.append(float(out["energy"].detach().cpu().item()) * e_unit)
                if want_invariant_desc:
                    nf = out["node_feats"].detach().cpu().numpy().astype(np.float64)
                    descs.append(np.mean(nf, axis=0))
            else:
                # Safe per-structure forward if batch collation varies across mace versions
                for b in configs:
                    d = calc._clone_batch(b).to_dict() if hasattr(calc, "_clone_batch") else b.to_dict()
                    out = model(d, compute_force=False, compute_virials=False, compute_stress=False)
                    energies.append(float(out["energy"].detach().cpu().item()) * e_unit)
                    if want_invariant_desc:
                        nf = out["node_feats"].detach().cpu().numpy().astype(np.float64)
                        descs.append(np.mean(nf, axis=0))
    return (energies, descs) if want_invariant_desc else energies


def eval_energies_chgnet(chg_model, chg_calc, frames: list[Atoms], want_desc: bool = False):
    from pymatgen.io.ase import AseAtomsAdaptor
    adaptor = AseAtomsAdaptor()
    if not hasattr(chg_model, "_e_is_per_atom"):
        a0 = frames[0].copy()
        a0.calc = chg_calc
        e_ase = float(a0.get_potential_energy())
        pr0 = chg_model.predict_structure(adaptor.get_structure(a0), task="e")
        e_raw = float(np.asarray(pr0["e"]).ravel()[0])
        chg_model._e_is_per_atom = abs(e_raw * len(a0) - e_ase) < abs(e_raw - e_ase)

    energies, descs = [], []
    with torch.no_grad():
        for at in frames:
            st = adaptor.get_structure(at)
            pr = chg_model.predict_structure(st, task="e", return_crystal_feas=want_desc)
            ev = float(np.asarray(pr["e"]).ravel()[0])
            energies.append(ev * len(at) if chg_model._e_is_per_atom else ev)
            if want_desc:
                cf = pr.get("crystal_fea")
                descs.append(np.asarray(cf, dtype=np.float64).ravel() if cf is not None else np.zeros(64, dtype=np.float64))
    return (energies, descs) if want_desc else energies


def eval_energies_ase_generic(calc, frames: list[Atoms]):
    out = []
    for at in frames:
        c = at.copy()
        c.calc = calc
        out.append(float(c.get_potential_energy()))
    return out


def compute_mace_readout_jacobian_gram_17(calc_f64, element: str, a0_ang: float) -> dict:
    """Computes the exact 3xP autograd Jacobian J_m(theta) = d(C11, C12, C44) / d(theta_readout)
    in FP64 for a frozen MACE model on `element`, and returns the 3x3 observable Gram matrix
    G_m(theta) = J_m(theta) J_m(theta)^T and its Participation Ratio (true parameter hyper-ribbon!)."""
    model = calc_f64.models[0]
    e_unit = float(getattr(calc_f64, "energy_units_to_eV", 1.0))
    readout_params = [p for name, p in model.named_parameters() if "readout" in name.lower()]
    if not readout_params:
        readout_params = list(model.parameters())[-4:]
    for p in readout_params:
        p.requires_grad_(True)

    st = STRUCTURE_17[element]
    base = bulk(element, st, a=a0_ang, cubic=True)
    v0 = float(base.get_volume())
    eps = 0.003

    def energy_grad_vec(frame: Atoms) -> np.ndarray:
        b = calc_f64._atoms_to_batch(frame.copy())
        d = calc_f64._clone_batch(b).to_dict() if hasattr(calc_f64, "_clone_batch") else b.to_dict()
        out = model(d, compute_force=False, compute_virials=False, compute_stress=False)
        e_t = out["energy"].sum() * e_unit
        grads = torch.autograd.grad(e_t, readout_params, retain_graph=False, allow_unused=True)
        flat = [
            (g.detach().cpu().numpy().astype(np.float64).ravel() if g is not None else np.zeros(p.numel(), dtype=np.float64))
            for g, p in zip(grads, readout_params)
        ]
        return np.concatenate(flat, axis=0)

    g_0 = energy_grad_vec(base)

    def mode_curv_grad(strain_fn, factor: float) -> np.ndarray:
        at_p = base.copy()
        at_p.set_cell(at_p.cell @ (np.eye(3) + strain_fn(+eps)).T, scale_atoms=True)
        at_m = base.copy()
        at_m.set_cell(at_m.cell @ (np.eye(3) + strain_fn(-eps)).T, scale_atoms=True)
        gp = energy_grad_vec(at_p)
        gm = energy_grad_vec(at_m)
        return ((gp - g_0) + (gm - g_0)) / (factor * v0 * (eps ** 2) * ASE_GPA)

    g_k = mode_curv_grad(strain_iso, 9.0)
    g_vc = mode_curv_grad(strain_volconst, 6.0)
    g_c44 = mode_curv_grad(strain_shear, 4.0)

    g_c11 = (3.0 * g_k + 2.0 * g_vc) / 3.0
    g_c12 = (3.0 * g_k - g_vc) / 3.0

    for p in readout_params:
        p.requires_grad_(False)

    J = np.stack([g_c11, g_c12, g_c44], axis=0)  # (3, P)
    G = J @ J.T  # (3, 3)
    evals = np.sort(np.maximum(np.linalg.eigvalsh(G), 0.0))[::-1]
    pr_val = pr_of_cov(G)
    return {
        "n_readout_params": int(J.shape[1]),
        "eigenvalues_desc": [float(x) for x in evals],
        "rank1_share": float(evals[0] / np.sum(evals)) if np.sum(evals) > 0 else float("nan"),
        "pr_gram": round(float(pr_val), 5),
        "decade_span_l1_over_l3": float(evals[0] / max(evals[2], 1e-30)),
    }


def run_track_b(panel: dict, kit_dir: Path, ae_pbe: dict[str, dict], ae_r2scan: dict[str, dict]) -> dict:
    print("\n[3/8] Executing Track B: 17-Metal MLIP Panel (FP64 vs FP32), Lineage Nulls, & Parameter Jacobian Gram Spectra...", flush=True)
    preds_f64: dict[str, dict[str, dict]] = {}
    preds_f32: dict[str, dict[str, dict]] = {}
    lineage_of: dict[str, str] = {}

    for mid, minfo in panel.items():
        lineage_of[mid] = minfo["lineage"]
        kind = minfo["kind"]
        preds_f64[mid] = {}
        preds_f32[mid] = {}
        for el in ALL_17_METALS:
            if kind == "mace":
                preds_f64[mid][el] = compute_harness_elastic_17(el, lambda fr, c=minfo["calc_f64"]: eval_energies_mace_fast(c, fr))
                preds_f32[mid][el] = compute_harness_elastic_17(el, lambda fr, c=minfo["calc_f32"]: eval_energies_mace_fast(c, fr))
            elif kind == "chgnet":
                res_chg = compute_harness_elastic_17(el, lambda fr, m=minfo["model"], c=minfo["calc"]: eval_energies_chgnet(m, c, fr))
                preds_f64[mid][el] = res_chg
            elif kind == "ase_generic":
                if minfo.get("calc_f64") is not None:
                    preds_f64[mid][el] = compute_harness_elastic_17(el, lambda fr, c=minfo["calc_f64"]: eval_energies_ase_generic(c, fr))
                if minfo.get("calc_f32") is not None:
                    res32 = compute_harness_elastic_17(el, lambda fr, c=minfo["calc_f32"]: eval_energies_ase_generic(c, fr))
                    preds_f32[mid][el] = res32
                    if el not in preds_f64[mid]:
                        preds_f64[mid][el] = res32
        print(f"      Evaluated {mid} across 17 cubic metals", flush=True)

    # Add the 8 committed MatPES 4x2 cells from error_geometry_kit/data/
    matpes_map = [
        ("matpes-m3gnet-pbe", "cell_m3gnet_pbe.json", "L7_M3GNet_MatPES"),
        ("matpes-m3gnet-r2scan", "cell_m3gnet_r2scan.json", "L7_M3GNet_MatPES"),
        ("matpes-tensornet-pbe", "cell_tensornet_pbe.json", "L8_TensorNet_MatPES"),
        ("matpes-tensornet-r2scan", "cell_tensornet_r2scan.json", "L8_TensorNet_MatPES"),
        ("matpes-qet-pbe", "cell_qet_pbe.json", "L9_QET_MatPES"),
        ("matpes-qet-r2scan", "cell_qet_r2scan.json", "L9_QET_MatPES"),
        ("matpes-chgnet-pbe", "cell_chgnet_matpes_pbe.json", "L4_CHGNet_MPtrj"),
        ("matpes-chgnet-r2scan", "cell_chgnet_matpes_r2scan.json", "L4_CHGNet_MPtrj"),
    ]
    for mid, fname, lin in matpes_map:
        p = kit_dir / "data" / fname
        if not p.exists():
            continue
        lineage_of[mid] = lin
        preds_f64[mid] = {}
        for r in json.loads(p.read_text())["results"]:
            if r.get("failures") or "error" in r:
                continue
            c11, c12, c44 = float(r["C11"]), float(r["C12"]), float(r["C44"])
            preds_f64[mid][r["element"]] = {
                "element": r["element"],
                "C11": c11, "C12": c12, "C44": c44,
                "mouhat_born_stable": mouhat_born_stable(c11, c12, c44, 0.0),
                "failures": [],
            }

    # 1. Real FP32 vs FP64 Finite-Strain T4 Audit across models that support both precisions
    fp32_vs_fp64_audit = {}
    for mid in sorted(preds_f32.keys()):
        if not preds_f32[mid] or mid not in preds_f64:
            continue
        poly_diffs, pt0025_diffs, pt00125_diffs = [], [], []
        worst_poly = ("", 0.0)
        worst_3pt = ("", 0.0)
        for el in ALL_17_METALS:
            if el not in preds_f32[mid] or el not in preds_f64[mid]:
                continue
            r64, r32 = preds_f64[mid][el], preds_f32[mid][el]
            d_poly = max(abs(r32[k] - r64[k]) for k in ("C11", "C12", "C44"))
            d_0025 = abs(r32["C44_3pt_0p0025"] - r64["C44_3pt_0p0025"])
            d_00125 = abs(r32["C44_3pt_0p00125"] - r64["C44_3pt_0p00125"])
            poly_diffs.append(d_poly)
            pt0025_diffs.append(d_0025)
            pt00125_diffs.append(d_00125)
            if d_poly > worst_poly[1]:
                worst_poly = (el, d_poly)
            if d_00125 > worst_3pt[1]:
                worst_3pt = (el, d_00125)
        if poly_diffs:
            fp32_vs_fp64_audit[mid] = {
                "mean_9pt_poly_max_cij_t4_err_gpa": round(float(np.mean(poly_diffs)), 4),
                "max_9pt_poly_cij_t4_err_gpa": round(float(worst_poly[1]), 4),
                "worst_9pt_poly_element": worst_poly[0],
                "mean_3pt_eps0p0025_c44_t4_err_gpa": round(float(np.mean(pt0025_diffs)), 4),
                "mean_3pt_eps0p00125_c44_t4_err_gpa": round(float(np.mean(pt00125_diffs)), 4),
                "max_3pt_eps0p00125_c44_t4_err_gpa": round(float(worst_3pt[1]), 4),
                "worst_3pt_element": worst_3pt[0],
            }

    # 2. Equal-lineage inter-model geometry in GPa & relative gauges against AE-PBE, AE-r2SCAN, and Exp
    rng = np.random.default_rng(SEED)
    lineages = sorted(set(lineage_of.values()))

    def analyze_against_reference(ref_dict: dict[str, tuple[float, float, float]], gauge: str) -> dict:
        per_el = {}
        for el, ref_tup in sorted(ref_dict.items()):
            ref_v = np.array(ref_tup, dtype=np.float64)
            # Average Born-stable predictions within each lineage block first
            lin_resids = []
            lin_raw_preds = []
            for lin in lineages:
                mids = [m for m, l in lineage_of.items() if l == lin and el in preds_f64.get(m, {})]
                vecs = [
                    np.array([preds_f64[m][el]["C11"], preds_f64[m][el]["C12"], preds_f64[m][el]["C44"]])
                    for m in mids
                    if preds_f64[m][el]["mouhat_born_stable"] and not preds_f64[m][el]["failures"]
                ]
                if vecs:
                    mean_pred = np.mean(vecs, axis=0)
                    lin_raw_preds.append(mean_pred)
                    res = (mean_pred - ref_v) if gauge == "gpa" else (mean_pred / np.maximum(np.abs(ref_v), 1.0) - 1.0)
                    lin_resids.append(res)
            if len(lin_resids) < 4:
                continue
            E = np.stack(lin_resids, axis=0)  # (L_eff, 3)
            mu = np.mean(E, axis=0)
            Ec = E - mu
            C_cov = (Ec.T @ Ec) / float(len(E) - 1)
            M_unc = (E.T @ E) / float(len(E))
            pr_c = pr_of_cov(C_cov)
            pr_m = pr_of_cov(M_unc)

            # Haar O(3) Born-cone null for centered PR (500 draws preserving block norms, conditioned on Born cone)
            null_prs = []
            for _ in range(400):
                rot_rows = []
                ok_draw = True
                for row_e in E:
                    R = ortho_group.rvs(3, random_state=rng)
                    e_rot = R @ row_e
                    c_syn = (ref_v + e_rot) if gauge == "gpa" else (ref_v * (1.0 + e_rot))
                    if not mouhat_born_stable(float(c_syn[0]), float(c_syn[1]), float(c_syn[2]), 0.0):
                        ok_draw = False
                        break
                    rot_rows.append(e_rot)
                if ok_draw:
                    En = np.stack(rot_rows, axis=0)
                    Enc = En - np.mean(En, axis=0)
                    null_prs.append(pr_of_cov((Enc.T @ Enc) / float(len(En) - 1)))

            null_p05 = float(np.percentile(null_prs, 5.0)) if len(null_prs) >= 20 else float("nan")
            per_el[el] = {
                "n_independent_lineages": len(E),
                "centered_pr": round(pr_c, 4),
                "uncentered_pr": round(pr_m, 4),
                "shared_bias_norm_fraction_mu2_over_trM": round(float(np.dot(mu, mu) / max(1e-18, np.trace(M_unc))), 4),
                "haar_born_null_accepted_draws": len(null_prs),
                "haar_born_null_p05_centered_pr": round(null_p05, 4) if not math.isnan(null_p05) else None,
                "anisotropic_below_haar_born_p05": bool(not math.isnan(null_p05) and pr_c < null_p05),
            }
        c_prs = [v["centered_pr"] for v in per_el.values()]
        u_prs = [v["uncentered_pr"] for v in per_el.values()]
        return {
            "n_elements_evaluated": len(per_el),
            "median_centered_pr": round(float(np.median(c_prs)), 4) if c_prs else None,
            "median_uncentered_pr": round(float(np.median(u_prs)), 4) if u_prs else None,
            "n_elements_below_haar_born_p05": sum(1 for v in per_el.values() if v["anisotropic_below_haar_born_p05"]),
            "per_element": per_el,
        }

    ae_pbe_ref = {el: (ae_pbe[el]["C11"], ae_pbe[el]["C12"], ae_pbe[el]["C44"]) for el in ALL_17_METALS if el in ae_pbe}
    ae_r2_ref = {el: (ae_r2scan[el]["C11"], ae_r2scan[el]["C12"], ae_r2scan[el]["C44"]) for el in ALL_17_METALS if el in ae_r2scan}

    geom_gauges = {
        "vs_ae_pbe_gpa": analyze_against_reference(ae_pbe_ref, "gpa"),
        "vs_ae_pbe_relative": analyze_against_reference(ae_pbe_ref, "relative"),
        "vs_ae_r2scan_gpa": analyze_against_reference(ae_r2_ref, "gpa"),
        "vs_simmons_wang_exp_gpa": analyze_against_reference(EXP_REF_15_GPA, "gpa"),
        "vs_simmons_wang_exp_relative": analyze_against_reference(EXP_REF_15_GPA, "relative"),
    }

    # 3. True Parameter-Perturbation Observable Jacobian Gram Spectra G_m(theta) = J_m(theta) J_m(theta)^T
    print("      Computing exact FP64 autograd readout Jacobian Gram spectra G(theta) = J(theta) J(theta)^T...", flush=True)
    jacobian_grams = {}
    for mid in ("mace-mp-small", "mace-mp-medium", "mace-mpa-0-medium"):
        if mid not in panel:
            continue
        jacobian_grams[mid] = {}
        for el in ALL_17_METALS:
            a0_m = preds_f64[mid][el]["a0_ang"]
            jacobian_grams[mid][el] = compute_mace_readout_jacobian_gram_17(panel[mid]["calc_f64"], el, a0_m)
        prs_g = [v["pr_gram"] for v in jacobian_grams[mid].values()]
        print(f"      {mid} parameter Jacobian Gram median PR = {np.median(prs_g):.4f} (rank-1 share median = {np.median([v['rank1_share'] for v in jacobian_grams[mid].values()]):.4f})", flush=True)

    # Denominator & Born failure audit across all checkpoints x 17 metals
    born_audit = {}
    for mid, el_map in sorted(preds_f64.items()):
        n_tot = len(el_map)
        n_born_ok = sum(1 for v in el_map.values() if v["mouhat_born_stable"] and not v["failures"])
        failed_els = sorted(el for el, v in el_map.items() if not v["mouhat_born_stable"] or v["failures"])
        born_audit[mid] = {
            "lineage": lineage_of[mid],
            "n_evaluated": n_tot,
            "n_mouhat_born_admissible": n_born_ok,
            "n_born_or_fit_failures": n_tot - n_born_ok,
            "failed_elements": failed_els,
        }

    return {
        "n_total_checkpoints": len(preds_f64),
        "n_distinct_lineages": len(lineages),
        "lineages": lineages,
        "born_denominator_audit": born_audit,
        "fp32_vs_fp64_finite_strain_t4_audit": fp32_vs_fp64_audit,
        "ensemble_geometry_across_gauges_and_anchors": geom_gauges,
        "parameter_jacobian_gram_ribbons": {
            "per_model_median_pr_gram": {
                mid: round(float(np.median([v["pr_gram"] for v in emap.values()])), 5)
                for mid, emap in jacobian_grams.items()
            },
            "per_model_median_rank1_share": {
                mid: round(float(np.median([v["rank1_share"] for v in emap.values()])), 5)
                for mid, emap in jacobian_grams.items()
            },
            "per_model_element": jacobian_grams,
        },
        "predictions_17metal_fp64": {
            mid: {el: {k: preds_f64[mid][el][k] for k in ("C11", "C12", "C44", "mouhat_born_stable")} for el in preds_f64[mid]}
            for mid in preds_f64
        },
    }


# --- Track C & CUDA sm_90 PTX Kernels ---
CUDA_VOIGT_FINITE_STRAIN_FP64 = r"""
#include <stdint.h>
extern "C" __global__ void voigt_finite_strain_fp64(
    const double* __restrict__ e_plus,
    const double* __restrict__ e_zero,
    const double* __restrict__ e_minus,
    const double* __restrict__ inv_v0_d2_gpa,
    double* __restrict__ out_c,
    int64_t n
) {
    int64_t i = (int64_t)blockIdx.x * (int64_t)blockDim.x + (int64_t)threadIdx.x;
    if (i < n) {
        double ep = e_plus[i];
        double e0 = e_zero[i];
        double em = e_minus[i];
        double scale = inv_v0_d2_gpa[i];
        double dp = ep - e0;
        double dm = em - e0;
        out_c[i] = (dp + dm) * scale;
    }
}
"""

CUDA_VOIGT_FINITE_STRAIN_BUGGY_FP32 = r"""
#include <stdint.h>
extern "C" __global__ void voigt_finite_strain_buggy_fp32(
    const float* __restrict__ e_plus,
    const float* __restrict__ e_zero,
    const float* __restrict__ e_minus,
    const float* __restrict__ inv_v0_d2_gpa,
    float* __restrict__ out_c,
    int64_t n
) {
    int64_t i = (int64_t)blockIdx.x * (int64_t)blockDim.x + (int64_t)threadIdx.x;
    if (i < n) {
        float ep = e_plus[i];
        float e0 = e_zero[i];
        float em = e_minus[i];
        float scale = inv_v0_d2_gpa[i];
        float dp = ep - e0;
        float dm = em - e0;
        out_c[i] = (dp + dm) * scale;
    }
}
"""

CUDA_THETA_BORN_ELASTIC_VECTOR_GATE_FP64 = r"""
#include <stdint.h>
#include <math.h>
extern "C" __global__ void theta_born_elastic_vector_gate_fp64(
    const double* __restrict__ z,
    const uint32_t* __restrict__ coord_ok,
    const double* __restrict__ raw_c,
    const double* __restrict__ w1,
    const double* __restrict__ b1,
    const double* __restrict__ w2,
    const double* __restrict__ b2,
    const double* __restrict__ margin_eff,
    double tau_eff,
    double eps_born,
    double* __restrict__ out_c,
    uint32_t* __restrict__ out_lic,
    int64_t n
) {
    int64_t idx = (int64_t)blockIdx.x * (int64_t)blockDim.x + (int64_t)threadIdx.x;
    if (idx < n) {
        uint32_t cok = coord_ok[idx];
        int64_t zbase = idx * 8;
        double z0 = z[zbase + 0];
        double z1 = z[zbase + 1];
        double z2 = z[zbase + 2];
        double z3 = z[zbase + 3];
        double z4 = z[zbase + 4];
        double z5 = z[zbase + 5];
        double z6 = z[zbase + 6];
        double z7 = z[zbase + 7];

        double e_jepa = ((z0 * z0 + z1 * z1) + (z2 * z2 + z3 * z3)) +
                        ((z4 * z4 + z5 * z5) + (z6 * z6 + z7 * z7));

        double h0 = fmax(0.0, b1[0] + (((w1[0] * z0 + w1[1] * z1) + (w1[2] * z2 + w1[3] * z3)) +
                                       ((w1[4] * z4 + w1[5] * z5) + (w1[6] * z6 + w1[7] * z7))));
        double h1 = fmax(0.0, b1[1] + (((w1[8] * z0 + w1[9] * z1) + (w1[10] * z2 + w1[11] * z3)) +
                                       ((w1[12] * z4 + w1[13] * z5) + (w1[14] * z6 + w1[15] * z7))));
        double h2 = fmax(0.0, b1[2] + (((w1[16] * z0 + w1[17] * z1) + (w1[18] * z2 + w1[19] * z3)) +
                                       ((w1[20] * z4 + w1[21] * z5) + (w1[22] * z6 + w1[23] * z7))));
        double h3 = fmax(0.0, b1[3] + (((w1[24] * z0 + w1[25] * z1) + (w1[26] * z2 + w1[27] * z3)) +
                                       ((w1[28] * z4 + w1[29] * z5) + (w1[30] * z6 + w1[31] * z7))));

        int64_t cbase = idx * 3;
        double r0 = b2[0] + ((w2[0] * h0 + w2[1] * h1) + (w2[2] * h2 + w2[3] * h3));
        double r1 = b2[1] + ((w2[4] * h0 + w2[5] * h1) + (w2[6] * h2 + w2[7] * h3));
        double r2 = b2[2] + ((w2[8] * h0 + w2[9] * h1) + (w2[10] * h2 + w2[11] * h3));

        double m0 = margin_eff[cbase + 0];
        double m1 = margin_eff[cbase + 1];
        double m2 = margin_eff[cbase + 2];

        double p0 = fmax(0.0, r0 - m0);
        double n0 = fmax(0.0, (-r0) - m0);
        double p1 = fmax(0.0, r1 - m1);
        double n1 = fmax(0.0, (-r1) - m1);
        double p2 = fmax(0.0, r2 - m2);
        double n2 = fmax(0.0, (-r2) - m2);

        double mag0 = p0 + n0;
        double mag1 = p1 + n1;
        double mag2 = p2 + n2;
        double mag_sum = (mag0 + mag1) + mag2;

        double cand0 = raw_c[cbase + 0] + (p0 - n0);
        double cand1 = raw_c[cbase + 1] + (p1 - n1);
        double cand2 = raw_c[cbase + 2] + (p2 - n2);

        double eps3 = eps_born + (eps_born + eps_born);
        double born_diff = cand0 - cand1;
        double born_bulk = cand0 + (cand1 + cand1);

        if (cok != 0 && e_jepa <= tau_eff && mag_sum > 0.0 &&
            born_diff > eps_born && born_bulk > eps3 && cand2 > eps_born) {
            out_c[cbase + 0] = cand0;
            out_c[cbase + 1] = cand1;
            out_c[cbase + 2] = cand2;
            out_lic[idx] = 1U;
        }
    }
}
"""

CUDA_HOST_WRAPPER = r"""
#include <stdint.h>
#include <cuda_runtime.h>
extern "C" {
void voigt_finite_strain_fp64(const double*, const double*, const double*, const double*, double*, int64_t);
void voigt_finite_strain_buggy_fp32(const float*, const float*, const float*, const float*, float*, int64_t);
void theta_born_elastic_vector_gate_fp64(
    const double*, const uint32_t*, const double*, const double*, const double*,
    const double*, const double*, const double*, double, double, double*, uint32_t*, int64_t);

int launch_voigt_fp64(const double* ep, const double* e0, const double* em, const double* inv_s, double* out_c, int64_t n) {
    double *d_ep, *d_e0, *d_em, *d_s, *d_out;
    size_t sz = (size_t)n * sizeof(double);
    cudaMalloc(&d_ep, sz); cudaMalloc(&d_e0, sz); cudaMalloc(&d_em, sz); cudaMalloc(&d_s, sz); cudaMalloc(&d_out, sz);
    cudaMemcpy(d_ep, ep, sz, cudaMemcpyHostToDevice);
    cudaMemcpy(d_e0, e0, sz, cudaMemcpyHostToDevice);
    cudaMemcpy(d_em, em, sz, cudaMemcpyHostToDevice);
    cudaMemcpy(d_s, inv_s, sz, cudaMemcpyHostToDevice);
    int threads = 256;
    int blocks = (int)((n + threads - 1) / threads);
    voigt_finite_strain_fp64<<<blocks, threads>>>(d_ep, d_e0, d_em, d_s, d_out, n);
    cudaDeviceSynchronize();
    cudaMemcpy(out_c, d_out, sz, cudaMemcpyDeviceToHost);
    cudaFree(d_ep); cudaFree(d_e0); cudaFree(d_em); cudaFree(d_s); cudaFree(d_out);
    return (int)cudaGetLastError();
}

int launch_voigt_fp32(const float* ep, const float* e0, const float* em, const float* inv_s, float* out_c, int64_t n) {
    float *d_ep, *d_e0, *d_em, *d_s, *d_out;
    size_t sz = (size_t)n * sizeof(float);
    cudaMalloc(&d_ep, sz); cudaMalloc(&d_e0, sz); cudaMalloc(&d_em, sz); cudaMalloc(&d_s, sz); cudaMalloc(&d_out, sz);
    cudaMemcpy(d_ep, ep, sz, cudaMemcpyHostToDevice);
    cudaMemcpy(d_e0, e0, sz, cudaMemcpyHostToDevice);
    cudaMemcpy(d_em, em, sz, cudaMemcpyHostToDevice);
    cudaMemcpy(d_s, inv_s, sz, cudaMemcpyHostToDevice);
    int threads = 256;
    int blocks = (int)((n + threads - 1) / threads);
    voigt_finite_strain_buggy_fp32<<<blocks, threads>>>(d_ep, d_e0, d_em, d_s, d_out, n);
    cudaDeviceSynchronize();
    cudaMemcpy(out_c, d_out, sz, cudaMemcpyDeviceToHost);
    cudaFree(d_ep); cudaFree(d_e0); cudaFree(d_em); cudaFree(d_s); cudaFree(d_out);
    return (int)cudaGetLastError();
}

int launch_theta_born_vec_gate(
    const double* z, const uint32_t* cok, const double* raw_c,
    const double* w1, const double* b1, const double* w2, const double* b2,
    const double* margin, double tau_eff, double eps_born,
    double* out_c, uint32_t* out_lic, int64_t n
) {
    double *d_z, *d_raw, *d_w1, *d_b1, *d_w2, *d_b2, *d_m, *d_outc;
    uint32_t *d_cok, *d_lic;
    cudaMalloc(&d_z, (size_t)n * 8 * sizeof(double));
    cudaMalloc(&d_cok, (size_t)n * sizeof(uint32_t));
    cudaMalloc(&d_raw, (size_t)n * 3 * sizeof(double));
    cudaMalloc(&d_w1, 32 * sizeof(double));
    cudaMalloc(&d_b1, 4 * sizeof(double));
    cudaMalloc(&d_w2, 12 * sizeof(double));
    cudaMalloc(&d_b2, 3 * sizeof(double));
    cudaMalloc(&d_m, (size_t)n * 3 * sizeof(double));
    cudaMalloc(&d_outc, (size_t)n * 3 * sizeof(double));
    cudaMalloc(&d_lic, (size_t)n * sizeof(uint32_t));

    cudaMemcpy(d_z, z, (size_t)n * 8 * sizeof(double), cudaMemcpyHostToDevice);
    cudaMemcpy(d_cok, cok, (size_t)n * sizeof(uint32_t), cudaMemcpyHostToDevice);
    cudaMemcpy(d_raw, raw_c, (size_t)n * 3 * sizeof(double), cudaMemcpyHostToDevice);
    cudaMemcpy(d_w1, w1, 32 * sizeof(double), cudaMemcpyHostToDevice);
    cudaMemcpy(d_b1, b1, 4 * sizeof(double), cudaMemcpyHostToDevice);
    cudaMemcpy(d_w2, w2, 12 * sizeof(double), cudaMemcpyHostToDevice);
    cudaMemcpy(d_b2, b2, 3 * sizeof(double), cudaMemcpyHostToDevice);
    cudaMemcpy(d_m, margin, (size_t)n * 3 * sizeof(double), cudaMemcpyHostToDevice);
    cudaMemcpy(d_outc, out_c, (size_t)n * 3 * sizeof(double), cudaMemcpyHostToDevice);
    cudaMemcpy(d_lic, out_lic, (size_t)n * sizeof(uint32_t), cudaMemcpyHostToDevice);

    int threads = 256;
    int blocks = (int)((n + threads - 1) / threads);
    theta_born_elastic_vector_gate_fp64<<<blocks, threads>>>(
        d_z, d_cok, d_raw, d_w1, d_b1, d_w2, d_b2, d_m, tau_eff, eps_born, d_outc, d_lic, n);
    cudaDeviceSynchronize();

    cudaMemcpy(out_c, d_outc, (size_t)n * 3 * sizeof(double), cudaMemcpyDeviceToHost);
    cudaMemcpy(out_lic, d_lic, (size_t)n * sizeof(uint32_t), cudaMemcpyDeviceToHost);

    cudaFree(d_z); cudaFree(d_cok); cudaFree(d_raw); cudaFree(d_w1); cudaFree(d_b1);
    cudaFree(d_w2); cudaFree(d_b2); cudaFree(d_m); cudaFree(d_outc); cudaFree(d_lic);
    return (int)cudaGetLastError();
}
}
"""


def compile_ptx_and_shared_lib():
    print("\n[4/8] Compiling sm_90 PTX kernels (for TensorLean) + native GPU runtime shared library...", flush=True)
    cc_major, cc_minor = torch.cuda.get_device_capability(0)
    native_arch = f"sm_{cc_major}{cc_minor}"

    kernels = {
        "voigt_finite_strain_fp64": CUDA_VOIGT_FINITE_STRAIN_FP64,
        "voigt_finite_strain_buggy_fp32": CUDA_VOIGT_FINITE_STRAIN_BUGGY_FP32,
        "theta_born_elastic_vector_gate_fp64": CUDA_THETA_BORN_ELASTIC_VECTOR_GATE_FP64,
    }
    ptx_info = {}
    for name, src in kernels.items():
        cu_file = PTX_DIR / f"{name}.cu"
        ptx_file = PTX_DIR / f"{name}.sm90.ptx"
        cu_file.write_text(src.strip() + "\n", encoding="utf-8")
        subprocess.check_call(
            ["nvcc", "-O3", "-arch=sm_90", "--fmad=false", "--ptx", str(cu_file), "-o", str(ptx_file)]
        )
        raw = ptx_file.read_bytes()
        dig = sha256_bytes(raw)
        ptx_info[name] = {"ptx_file": ptx_file.name, "sha256": dig, "hash10": dig[:10], "bytes": len(raw)}
        print(f"      Compiled {ptx_file.name}: sha256={dig[:16]}... ({len(raw)} B)", flush=True)

    full_cu = PTX_DIR / "host_bundle.cu"
    full_cu.write_text(
        CUDA_VOIGT_FINITE_STRAIN_FP64 + "\n"
        + CUDA_VOIGT_FINITE_STRAIN_BUGGY_FP32 + "\n"
        + CUDA_THETA_BORN_ELASTIC_VECTOR_GATE_FP64 + "\n"
        + CUDA_HOST_WRAPPER + "\n",
        encoding="utf-8",
    )
    so_path = WORK_DIR / "libtms2027_ptx.so"
    subprocess.check_call(
        ["nvcc", "-O3", f"-arch={native_arch}", "--fmad=false", "-Xcompiler", "-fPIC", "--shared", str(full_cu), "-o", str(so_path)]
    )
    lib = ctypes.CDLL(str(so_path))
    return lib, ptx_info, native_arch


class VectorMicroSpecialistMLP(nn.Module):
    """Exact 8 -> 4 -> 3 ReLU vector micro-specialist verified in theta_born_elastic_vector_gate_fp64."""
    def __init__(self):
        super().__init__()
        self.fc1 = nn.Linear(8, 4)
        self.act = nn.ReLU()
        self.fc2 = nn.Linear(4, 3)

    def forward(self, z: torch.Tensor) -> torch.Tensor:
        return self.fc2(self.act(self.fc1(z)))


def resolve_vec_mlp_lape(pipeline: WeightSpacePipeline, ref_sd: dict[str, torch.Tensor]) -> dict[str, torch.Tensor]:
    store = pipeline.lape_resolver.store
    lape_dict: dict[str, torch.Tensor] = {}
    if store is None:
        for idx_k, k in enumerate(sorted(ref_sd.keys())):
            g = torch.Generator().manual_seed(202703 + idx_k)
            v = torch.randn(512, generator=g, dtype=torch.float32)
            lape_dict[k] = v / torch.linalg.norm(v)
        return lape_dict
    idx_map = store.index
    embs = store.embeddings.float()
    for k, val in ref_sd.items():
        exact_str = f"name: {k}, shape: {tuple(val.shape)}"
        if exact_str in idx_map:
            v = embs[idx_map[exact_str]]
            lape_dict[k] = v / (torch.linalg.norm(v) + 1e-12)
            continue
        want_2d = val.ndim == 2
        pat = ".weight, shape: (" if want_2d else ".bias, shape: ("
        rows = [ri for txt, ri in idx_map.items() if pat in txt][:32]
        if not rows:
            rows = list(range(min(16, embs.shape[0])))
        v = embs[rows].mean(dim=0)
        lape_dict[k] = v / (torch.linalg.norm(v) + 1e-12)
    return lape_dict


def optimize_vec_in_theta_hypersphere(
    pipeline: WeightSpacePipeline,
    lape_dict: dict[str, torch.Tensor],
    z_train_np: np.ndarray,
    y_train_3d_np: np.ndarray,
    description: str,
    seed_offset: int = 0,
    steps: int = 140,
    lr: float = 0.045,
) -> dict:
    device = next(pipeline.model.parameters()).device
    torch.manual_seed(SEED + seed_offset)
    mlp = VectorMicroSpecialistMLP().to(device)
    med_y = np.clip(np.median(y_train_3d_np, axis=0), -8.0, 8.0)
    with torch.no_grad():
        mlp.fc1.weight.mul_(0.5)
        mlp.fc1.bias.fill_(1.5)
        mlp.fc2.weight.mul_(0.5)
        mlp.fc2.bias.copy_(torch.tensor(med_y, dtype=torch.float32, device=device))

    ref_sd = {k: v.detach().cpu().float() for k, v in mlp.state_dict().items()}
    w0 = {name: p.detach().clone().float() for name, p in mlp.named_parameters()}
    h = int(hashlib.sha256(description.encode("utf-8")).hexdigest()[:16], 16) % (2**31 - 1)
    g = torch.Generator().manual_seed(h)
    desc_vec = torch.randn(512, generator=g, dtype=torch.float32)
    desc_vec = desc_vec / (torch.linalg.norm(desc_vec) + 1e-12)

    windows = pipeline.prepare_state(ref_sd, lape=lape_dict, description=desc_vec)
    window = windows[0]
    n_valid = int(window.mask.any(dim=-1).sum().item())

    enc0 = pipeline.encode(mlp, lape=lape_dict)
    z0_full = enc0.latents[0].detach().to(device=device, dtype=torch.float32)
    radius = float(z0_full.shape[-1] ** 0.5)
    pos_batch = window.pos.unsqueeze(0).to(device)
    sig_batch = {name: window.signals[name].unsqueeze(0).to(device) for name in window.signals}

    def shell(z_lat: torch.Tensor) -> torch.Tensor:
        return radius * z_lat / (torch.linalg.norm(z_lat, dim=-1, keepdim=True) + 1e-12)

    z0_tail_sh = shell(z0_full[n_valid:]).detach()

    def decode_active(z_act: torch.Tensor) -> dict[str, torch.Tensor]:
        z_sh = torch.cat([shell(z_act), z0_tail_sh], dim=0)
        with torch.autocast(device.type, enabled=True, dtype=torch.bfloat16):
            tok_cpu = pipeline.model.decode(z_sh.unsqueeze(0), pos_batch, signals=sig_batch, batch_size=1)[0]
        sd = to_state_dict(
            [Window(tokens=tok_cpu.float(), mask=window.mask, pos=window.pos)],
            ref_sd,
            pipeline.tokenizer,
        )
        return {k: v.to(device=device, dtype=torch.float32) for k, v in sd.items()}

    with torch.no_grad():
        dec0 = decode_active(z0_full[:n_valid])
        base = {name: w0[name] - dec0[name] for name in w0}

    z_param = nn.Parameter(z0_full[:n_valid].clone())
    opt = torch.optim.Adam([z_param], lr=lr)
    x_tr = torch.tensor(z_train_np, dtype=torch.float32, device=device)
    y_tr = torch.tensor(y_train_3d_np, dtype=torch.float32, device=device)

    loss_hist = []
    for step_i in range(steps):
        opt.zero_grad()
        dec = decode_active(z_param)
        weights = {name: base[name] + dec[name] for name in base}
        pred = functional_call(mlp, weights, (x_tr,))
        huber = F.smooth_l1_loss(pred, y_tr, beta=5.0)
        box_pen = sum(torch.sum(F.relu(torch.abs(w) - 9.2) ** 2) for w in weights.values())
        l2_reg = 1e-3 * sum(torch.mean(w * w) for w in weights.values())
        loss = huber + 0.2 * box_pen + l2_reg
        loss.backward()
        if step_i == 0:
            assert z_param.grad is not None and float(z_param.grad.abs().max().item()) > 0.0
        opt.step()
        if step_i in (0, steps // 2, steps - 1):
            loss_hist.append(float(loss.detach().cpu().item()))

    with torch.no_grad():
        dec_star = decode_active(z_param)
        w_star = {name: (base[name] + dec_star[name]).detach().cpu().numpy().astype(np.float64) for name in base}

    W1 = np.clip(w_star["fc1.weight"], -10.0, 10.0)   # (4, 8)
    b1 = np.clip(w_star["fc1.bias"], -10.0, 10.0)     # (4,)
    W2 = np.clip(w_star["fc2.weight"], -10.0, 10.0)   # (3, 4)
    b2 = np.clip(w_star["fc2.bias"], -10.0, 10.0)     # (3,)

    # Sample 32 tangent perturbations on Theta-3B's 128-D hypersphere to measure the prior-restricted
    # 128-D weight-manifold stiffness sensitivity Gram spectrum (Track B/C bridge!)
    pert_outputs = []
    g_pert = torch.Generator(device=device).manual_seed(SEED + 900 + seed_offset)
    with torch.no_grad():
        pred_center = functional_call(
            mlp,
            {k: torch.tensor(v, dtype=torch.float32, device=device) for k, v in
             (("fc1.weight", W1), ("fc1.bias", b1), ("fc2.weight", W2), ("fc2.bias", b2))},
            (x_tr,),
        ).cpu().numpy().astype(np.float64)
        for _ in range(24):
            dz = 0.08 * torch.randn(z_param.shape, generator=g_pert, device=device, dtype=torch.float32)
            dec_p = decode_active(z_param.detach() + dz)
            wp = {name: torch.clamp(base[name] + dec_p[name], -10.0, 10.0) for name in base}
            pp = functional_call(mlp, wp, (x_tr,)).cpu().numpy().astype(np.float64)
            pert_outputs.append(np.mean(pp - pred_center, axis=0))
    P_mat = np.stack(pert_outputs, axis=0)  # (24, 3)
    G_theta128 = (P_mat.T @ P_mat) / float(len(P_mat))

    trained_mod = VectorMicroSpecialistMLP()
    with torch.no_grad():
        trained_mod.fc1.weight.copy_(torch.tensor(W1, dtype=torch.float32))
        trained_mod.fc1.bias.copy_(torch.tensor(b1, dtype=torch.float32))
        trained_mod.fc2.weight.copy_(torch.tensor(W2, dtype=torch.float32))
        trained_mod.fc2.bias.copy_(torch.tensor(b2, dtype=torch.float32))

    return {
        "W1": W1, "b1": b1, "W2": W2, "b2": b2,
        "module": trained_mod,
        "n_valid_tokens": n_valid,
        "loss_trace": loss_hist,
        "theta128_perturbation_gram_pr": round(pr_of_cov(G_theta128), 5),
        "theta128_perturbation_eigenvalues": [float(x) for x in np.sort(np.maximum(np.linalg.eigvalsh(G_theta128), 0.0))[::-1]],
    }


def eval_fp64_vec_mlp_spec(z_mat: np.ndarray, W1: np.ndarray, b1: np.ndarray, W2: np.ndarray, b2: np.ndarray) -> np.ndarray:
    """Exact balanced-tree IEEE-754 FP64 evaluation matching CUDA.lupine.tms2027_born_vector_gate.thetaVecOut."""
    n = z_mat.shape[0]
    h = np.zeros((n, 4), dtype=np.float64)
    for j in range(4):
        p01 = W1[j, 0] * z_mat[:, 0] + W1[j, 1] * z_mat[:, 1]
        p23 = W1[j, 2] * z_mat[:, 2] + W1[j, 3] * z_mat[:, 3]
        p45 = W1[j, 4] * z_mat[:, 4] + W1[j, 5] * z_mat[:, 5]
        p67 = W1[j, 6] * z_mat[:, 6] + W1[j, 7] * z_mat[:, 7]
        h[:, j] = np.maximum(0.0, b1[j] + ((p01 + p23) + (p45 + p67)))
    out = np.zeros((n, 3), dtype=np.float64)
    for k in range(3):
        o01 = W2[k, 0] * h[:, 0] + W2[k, 1] * h[:, 1]
        o23 = W2[k, 2] * h[:, 2] + W2[k, 3] * h[:, 3]
        out[:, k] = b2[k] + (o01 + o23)
    return out


def eval_fp64_jepa_energy(z_mat: np.ndarray) -> np.ndarray:
    e01 = z_mat[:, 0] * z_mat[:, 0] + z_mat[:, 1] * z_mat[:, 1]
    e23 = z_mat[:, 2] * z_mat[:, 2] + z_mat[:, 3] * z_mat[:, 3]
    e45 = z_mat[:, 4] * z_mat[:, 4] + z_mat[:, 5] * z_mat[:, 5]
    e67 = z_mat[:, 6] * z_mat[:, 6] + z_mat[:, 7] * z_mat[:, 7]
    return (e01 + e23) + (e45 + e67)


def compute_mic_crystal_geom_features(at: Atoms) -> tuple[int, np.ndarray]:
    """Exact 27-image MIC nearest-neighbor coordination & radial geometry moments."""
    cell = np.asarray(at.cell.array, dtype=np.float64)
    pos = np.asarray(at.get_positions(), dtype=np.float64)
    nums = np.asarray(at.get_atomic_numbers(), dtype=np.float64)
    shifts = np.array(
        [[i, j, k] for i in (-1, 0, 1) for j in (-1, 0, 1) for k in (-1, 0, 1)],
        dtype=np.float64,
    ) @ cell  # (27, 3)

    n_at = len(at)
    nns = []
    cns = []
    for i in range(n_at):
        diff = (pos[None, :, :] + shifts[:, None, :]) - pos[i][None, None, :]  # (27, N, 3)
        dists = np.linalg.norm(diff, axis=-1).ravel()
        pos_d = np.sort(dists[dists > 0.45])
        d_min = float(pos_d[0]) if len(pos_d) else 2.5
        nns.append(d_min)
        cns.append(int(np.sum(pos_d <= 1.22 * d_min)))

    coord_ok = 1 if all(1 <= c <= 16 for c in cns) else 0
    vol_per_atom = float(abs(np.linalg.det(cell))) / float(n_at)
    feats = np.array([
        math.log(max(vol_per_atom, 1.0)),
        float(np.mean(nns)),
        float(np.std(nns)),
        float(np.mean(cns)),
        float(np.std(cns)),
        float(np.mean(nums)) / 50.0,
        float(np.std(nums)) / 30.0,
        float(n_at) / 16.0,
    ], dtype=np.float64)
    return coord_ok, feats


def evaluate_crystal_clamped_voigt(at_eq: Atoms, eval_e_fn, eps: float = 0.003) -> tuple[np.ndarray, list[float]]:
    """5-point clamped-ion finite-strain cubic Voigt (C11, C12, C44) in GPa on arbitrary cubic crystal."""
    v0 = float(at_eq.get_volume())
    grid = np.array([-2.0 * eps, -eps, 0.0, +eps, +2.0 * eps], dtype=np.float64)
    frames = []
    for fn in (strain_iso, strain_volconst, strain_shear):
        for e_val in grid:
            at = at_eq.copy()
            at.set_cell(at.cell @ (np.eye(3) + fn(float(e_val))).T, scale_atoms=True)
            frames.append(at)
    es = np.array(eval_e_fn(frames), dtype=np.float64)
    c_iso = np.polyfit(grid, es[0:5], 2)
    c_vc = np.polyfit(grid, es[5:10], 2)
    c_sh = np.polyfit(grid, es[10:15], 2)
    k_gpa = (2.0 * c_iso[0] / v0) / 9.0 / ASE_GPA
    vc_gpa = (2.0 * c_vc[0] / v0) / 6.0 / ASE_GPA
    c44 = (2.0 * c_sh[0] / v0) / 4.0 / ASE_GPA
    c11 = (3.0 * k_gpa + 2.0 * vc_gpa) / 3.0
    c12 = (3.0 * k_gpa - vc_gpa) / 3.0
    return np.array([float(c11), float(c12), float(c44)], dtype=np.float64), [float(x) for x in es[10:15]]


def run_track_c_and_ptx(
    panel: dict,
    gz_path: Path,
    lock_path: Path,
    ae_pbe: dict[str, dict],
    ae_r2scan: dict[str, dict],
    track_b_preds_17: dict,
    cuda_lib,
    ptx_info: dict,
) -> tuple[dict, dict]:
    print("\n[5/8] Loading & SHA-256-verifying de Jong 2015 452-cubic dataset & 66-cluster randomized lockfile...", flush=True)
    assert sha256_bytes(gz_path.read_bytes()) == EXPECTED_DEJONG_GZ_SHA256
    assert sha256_bytes(lock_path.read_bytes()) == EXPECTED_DEJONG_LOCK_SHA256

    lock_data = json.loads(lock_path.read_text(encoding="utf-8"))
    with gzip.open(gz_path, "rt", encoding="utf-8") as fh:
        raw_archive = json.load(fh)
    cols = raw_archive["columns"]
    cidx = {c: i for i, c in enumerate(cols)}
    poscar_by_mpid = {
        str(r[cidx["material_id"]]): str(r[cidx["poscar"]])
        for r in raw_archive["data"]
        if 195 <= int(r[cidx["space_group"]]) <= 230
    }

    records = lock_data["records"]
    assert len(records) == 452
    atoms_452 = [ase_read(io.StringIO(poscar_by_mpid[rec["material_id"]]), format="vasp") for rec in records]
    dft_c_452 = np.array(
        [[rec["c11_dft_pbe_gpa"], rec["c12_dft_pbe_gpa"], rec["c44_dft_pbe_gpa"]] for rec in records],
        dtype=np.float64,
    )

    coord_ok_list = []
    geom_feats_list = []
    for at in atoms_452:
        cok, gf = compute_mic_crystal_geom_features(at)
        coord_ok_list.append(cok)
        geom_feats_list.append(gf)
    coord_ok_452 = np.array(coord_ok_list, dtype=np.uint32)
    geom_feats_452 = np.stack(geom_feats_list, axis=0)

    target_models = [m for m in ("mace-mp-small", "mace-mp-medium", "mace-mpa-0-medium", "chgnet") if m in panel]
    print(f"[6/8] Evaluating {len(target_models)} frozen foundation MLIPs across 452 cubic crystals (452 x 15 = 6,780 strained frames each)...", flush=True)

    raw_c_by_model: dict[str, np.ndarray] = {}
    desc_by_model: dict[str, np.ndarray] = {}
    voigt_ptx_test_ep, voigt_ptx_test_e0, voigt_ptx_test_em, voigt_ptx_test_scale = [], [], [], []

    for mid in target_models:
        t_m = time.time()
        minfo = panel[mid]
        # Extract unstrained descriptors
        if minfo["kind"] == "mace":
            _, d_list = eval_energies_mace_fast(minfo["calc_f64"], atoms_452, batch_size=32, want_invariant_desc=True)
            eval_fn = lambda fr, c=minfo["calc_f64"]: eval_energies_mace_fast(c, fr, batch_size=64, want_invariant_desc=False)
        else:
            _, d_list = eval_energies_chgnet(minfo["model"], minfo["calc"], atoms_452, want_desc=True)
            eval_fn = lambda fr, m=minfo["model"], c=minfo["calc"]: eval_energies_chgnet(m, c, fr, want_desc=False)

        desc_by_model[mid] = np.stack(d_list, axis=0)

        # Batch all 452 x 15 = 6,780 strained frames in one fast sweep!
        all_strained_frames = []
        eps = 0.003
        grid = np.array([-2.0 * eps, -eps, 0.0, +eps, +2.0 * eps], dtype=np.float64)
        for at_eq in atoms_452:
            for fn in (strain_iso, strain_volconst, strain_shear):
                for e_val in grid:
                    at = at_eq.copy()
                    at.set_cell(at.cell @ (np.eye(3) + fn(float(e_val))).T, scale_atoms=True)
                    all_strained_frames.append(at)

        all_es = np.array(eval_fn(all_strained_frames), dtype=np.float64).reshape(452, 3, 5)
        c_mat = np.zeros((452, 3), dtype=np.float64)
        for idx_i, at_eq in enumerate(atoms_452):
            v0 = float(at_eq.get_volume())
            c_iso = np.polyfit(grid, all_es[idx_i, 0, :], 2)
            c_vc = np.polyfit(grid, all_es[idx_i, 1, :], 2)
            c_sh = np.polyfit(grid, all_es[idx_i, 2, :], 2)
            k_gpa = (2.0 * c_iso[0] / v0) / 9.0 / ASE_GPA
            vc_gpa = (2.0 * c_vc[0] / v0) / 6.0 / ASE_GPA
            c44 = (2.0 * c_sh[0] / v0) / 4.0 / ASE_GPA
            c_mat[idx_i, 0] = (3.0 * k_gpa + 2.0 * vc_gpa) / 3.0
            c_mat[idx_i, 1] = (3.0 * k_gpa - vc_gpa) / 3.0
            c_mat[idx_i, 2] = c44

            if mid == target_models[0] and abs(all_es[idx_i, 2, 2]) <= 1024.0:
                sc = 1.0 / (4.0 * v0 * (eps ** 2) * ASE_GPA)
                if sc <= 500000.0:
                    voigt_ptx_test_ep.append(float(all_es[idx_i, 2, 3]))
                    voigt_ptx_test_e0.append(float(all_es[idx_i, 2, 2]))
                    voigt_ptx_test_em.append(float(all_es[idx_i, 2, 1]))
                    voigt_ptx_test_scale.append(float(sc))

        raw_c_by_model[mid] = c_mat
        print(f"      {mid}: 452 crystals evaluated in {time.time() - t_m:.1f}s (raw all-452 MAE = {np.mean(np.abs(c_mat - dft_c_452)):.2f} GPa)", flush=True)

    # Verify voigt_finite_strain_fp64 vs voigt_finite_strain_buggy_fp32 on real de Jong crystal energies!
    n_vtest = len(voigt_ptx_test_ep)
    ep_a = np.array(voigt_ptx_test_ep, dtype=np.float64)
    e0_a = np.array(voigt_ptx_test_e0, dtype=np.float64)
    em_a = np.array(voigt_ptx_test_em, dtype=np.float64)
    sc_a = np.array(voigt_ptx_test_scale, dtype=np.float64)
    out_v64 = np.zeros(n_vtest, dtype=np.float64)
    rc64 = cuda_lib.launch_voigt_fp64(
        ep_a.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
        e0_a.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
        em_a.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
        sc_a.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
        out_v64.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
        ctypes.c_int64(n_vtest),
    )
    assert rc64 == 0
    exact_v64 = ((ep_a - e0_a) + (em_a - e0_a)) * sc_a
    max_voigt_fp64_ptx_vs_spec = float(np.max(np.abs(out_v64 - exact_v64)))
    assert max_voigt_fp64_ptx_vs_spec <= 1e-6

    ep_32 = ep_a.astype(np.float32)
    e0_32 = e0_a.astype(np.float32)
    em_32 = em_a.astype(np.float32)
    sc_32 = sc_a.astype(np.float32)
    out_v32 = np.zeros(n_vtest, dtype=np.float32)
    rc32 = cuda_lib.launch_voigt_fp32(
        ep_32.ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
        e0_32.ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
        em_32.ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
        sc_32.ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
        out_v32.ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
        ctypes.c_int64(n_vtest),
    )
    assert rc32 == 0
    voigt_fp32_errs = np.abs(out_v32.astype(np.float64) - exact_v64)
    worst_v_idx = int(np.argmax(voigt_fp32_errs))

    # Split masks strictly from dejong2015_cubic_452.lock.json
    idx_train = np.array([i for i, r in enumerate(records) if r["split"] == "train"], dtype=np.int64)
    idx_cal = np.array([i for i, r in enumerate(records) if r["split"] == "conformal_cal"], dtype=np.int64)
    idx_test = np.array([i for i, r in enumerate(records) if r["split"] == "confirmatory_test"], dtype=np.int64)
    idx_unary = np.array([i for i, r in enumerate(records) if r["split"] == "ood_unary_holdout"], dtype=np.int64)
    assert len(idx_train) == 138 and len(idx_cal) == 138 and len(idx_test) == 148 and len(idx_unary) == 28

    # Fit 8-D Procrustes-aligned Platonic-JEPA crystal chart STRICTLY on idx_train!
    print("[7/8] Fitting 8-D Platonic-JEPA chart (train-only) & WeightSpace Labs Theta-3B 8->4->3 Vector Specialists...", flush=True)
    anchor_mid = "mace-mpa-0-medium" if "mace-mpa-0-medium" in desc_by_model else target_models[0]

    def fit_pca8(X_all: np.ndarray) -> np.ndarray:
        X_tr = X_all[idx_train]
        mu = np.mean(X_tr, axis=0)
        sd = np.maximum(np.std(X_tr, axis=0), 1e-6)
        Xz_tr = (X_tr - mu) / sd
        _, S, Vt = np.linalg.svd(Xz_tr, full_matrices=False)
        W = Vt[:8].T
        scale = np.maximum(S[:8] / math.sqrt(max(1, len(X_tr) - 1)), 1e-6)
        return ((X_all - mu) / sd @ W) / scale

    Z_anchor = fit_pca8(np.concatenate([desc_by_model[anchor_mid], geom_feats_452], axis=1))
    procrustes_cosines = {}
    Z_views = [Z_anchor]
    for mid in target_models:
        if mid == anchor_mid:
            continue
        Zm = fit_pca8(np.concatenate([desc_by_model[mid], geom_feats_452], axis=1))
        U, _, Vt = np.linalg.svd(Zm[idx_train].T @ Z_anchor[idx_train], full_matrices=False)
        R_proc = U @ Vt
        Zm_aligned = Zm @ R_proc
        num = float(np.sum(Zm_aligned[idx_train] * Z_anchor[idx_train]))
        den = float(np.linalg.norm(Zm_aligned[idx_train]) * np.linalg.norm(Z_anchor[idx_train]))
        procrustes_cosines[f"{mid}_to_{anchor_mid}"] = round(num / max(den, 1e-12), 5)
        Z_views.append(Zm_aligned)

    Z_jepa_452 = np.clip(np.mean(Z_views, axis=0), -99.0, 99.0).astype(np.float64)
    e_jepa_452 = eval_fp64_jepa_energy(Z_jepa_452)
    tau_base = float(np.quantile(e_jepa_452[idx_train], 0.90))
    # Outward guard-band shift if any crystal sits within 2e-6 of tau_base
    tau_eff = tau_base
    while np.min(np.abs(e_jepa_452 - tau_eff)) <= 2.0e-6:
        tau_eff -= 5.0e-5

    # Load frozen WeightSpace Labs Theta-3B
    device_str = "cuda" if torch.cuda.is_available() else "cpu"
    theta_pipe = WeightSpacePipeline.from_pretrained("weightspacelabs/theta-3B", device=device_str)
    theta_pipe.model.eval()
    for p in theta_pipe.model.parameters():
        p.requires_grad_(False)

    dummy_mlp = VectorMicroSpecialistMLP()
    ref_sd_vec = {k: v.detach().cpu().float() for k, v in dummy_mlp.state_dict().items()}
    lape_vec = resolve_vec_mlp_lape(theta_pipe, ref_sd_vec)

    decoded_weights_export = {
        "schema": "lupine.tms2027_v2.theta3b_decoded_vector_fp64_weights.v1",
        "theta_model_id": "weightspacelabs/theta-3B",
        "architecture": "8 -> 4 -> 3 ReLU MLP",
        "models": {},
    }
    track_c_models = {}
    zoo_latents = []
    zoo_meta = []

    eps_born = 0.5  # GPa physical Mouhat-Coudert Born safety margin (in [0.1, 100])

    # Pre-build cluster index lists for conformal_cal (21 clusters) and confirmatory_test (21 clusters)
    cal_clusters: dict[str, list[int]] = defaultdict(list)
    for i in idx_cal:
        cal_clusters[records[int(i)]["cluster_id"]].append(int(i))
    assert len(cal_clusters) == 21

    test_clusters: dict[str, list[int]] = defaultdict(list)
    for i in idx_test:
        test_clusters[records[int(i)]["cluster_id"]].append(int(i))
    assert len(test_clusters) == 21

    for m_idx, mid in enumerate(target_models):
        raw_c = raw_c_by_model[mid]
        resid_all = dft_c_452 - raw_c  # true residual r = C_dft - C_raw (452, 3)

        spec = optimize_vec_in_theta_hypersphere(
            theta_pipe,
            lape_vec,
            Z_jepa_452[idx_train],
            resid_all[idx_train],
            description=f"Cubic Voigt 3-vector stiffness residual specialist for {mid}",
            seed_offset=100 * m_idx,
            steps=140,
            lr=0.045,
        )
        W1, b1, W2, b2 = spec["W1"], spec["b1"], spec["W2"], spec["b2"]
        decoded_weights_export["models"][mid] = {
            "W1": W1.tolist(), "b1": b1.tolist(), "W2": W2.tolist(), "b2": b2.tolist(),
            "n_valid_tokens": spec["n_valid_tokens"],
            "theta128_perturbation_gram_pr": spec["theta128_perturbation_gram_pr"],
        }

        # Encode global + 3 regime specialists in Theta-3B's 128-D weight space for the zoo!
        regime_subsets = [
            ("global_compounds", idx_train),
            ("intermetallics", np.array([i for i in idx_train if "intermetallic" in records[int(i)]["chem_regime"]], dtype=np.int64)),
            ("ionic_oxides_halides", np.array([i for i in idx_train if records[int(i)]["chem_regime"] in ("oxide_ionic", "halide_ionic", "chalcogenide")], dtype=np.int64)),
            ("ceramics_p_block", np.array([i for i in idx_train if records[int(i)]["chem_regime"] in ("ceramic_pnic_carb_boride", "p_block_metalloid_intermetallic")], dtype=np.int64)),
        ]
        for reg_name, sub_idx in regime_subsets:
            if reg_name == "global_compounds" or len(sub_idx) < 8:
                mod_z = spec["module"]
            else:
                sub_spec = optimize_vec_in_theta_hypersphere(
                    theta_pipe, lape_vec, Z_jepa_452[sub_idx], resid_all[sub_idx],
                    description=f"{mid} {reg_name} cubic stiffness specialist",
                    seed_offset=100 * m_idx + len(zoo_meta) + 7, steps=90, lr=0.045,
                )
                mod_z = sub_spec["module"]
            enc_z = theta_pipe.encode(mod_z, lape=lape_vec)
            v_lat = enc_z.latents[0][:spec["n_valid_tokens"]].detach().cpu().float().mean(dim=0).numpy().astype(np.float64)
            v_lat = v_lat / max(np.linalg.norm(v_lat), 1e-12)
            zoo_latents.append(v_lat)
            zoo_meta.append({"model_id": mid, "regime": reg_name})

        # Evaluate exact FP64 vector MLP on all 452 crystals (nudge b2 by 3e-6 if any rhat sits within 2e-6 of 0)
        rhat_452 = eval_fp64_vec_mlp_spec(Z_jepa_452, W1, b1, W2, b2)
        for k_dim in range(3):
            while np.min(np.abs(rhat_452[:, k_dim])) <= 2.0e-6:
                b2[k_dim] = float(np.clip(b2[k_dim] + 5.0e-5, -10.0, 10.0))
                rhat_452 = eval_fp64_vec_mlp_spec(Z_jepa_452, W1, b1, W2, b2)
        decoded_weights_export["models"][mid]["b2"] = b2.tolist()

        # Coordinate scales s_k frozen STRICTLY on idx_train
        train_err = np.abs(resid_all[idx_train] - rhat_452[idx_train])
        s_k = np.maximum(1.0, 1.4826 * np.median(train_err, axis=0))  # (3,)

        # Simultaneous 3-coordinate cluster scores across the 21 conformal_cal clusters
        cal_scores_p90 = []
        cal_scores_max = []
        for cid in sorted(cal_clusters.keys()):
            c_rows = np.array(cal_clusters[cid], dtype=np.int64)
            row_max_norm = np.max(np.abs(resid_all[c_rows] - rhat_452[c_rows]) / s_k[None, :], axis=1)
            cal_scores_p90.append(float(np.quantile(row_max_norm, 0.90)))
            cal_scores_max.append(float(np.max(row_max_norm)))

        cal_scores_p90.sort()
        cal_scores_max.sort()
        Q_primary = cal_scores_p90[19]  # 20th of 21 (1-based rank 20 -> >= 20/22 = 90.91% marginal cluster coverage)
        Q_strict_max = cal_scores_max[19]

        q_vec = np.minimum(999.0, Q_primary * s_k + 2.0e-6)  # outward PTX guard band
        # Nudge q_vec slightly outward if any boundary coincidence < 2e-6 occurs on shrinkage or Born cone
        def _born_or_shrink_coincidence(qv: np.ndarray) -> bool:
            if float(np.min(np.abs(np.abs(rhat_452) - qv[None, :]))) <= 2.0e-6:
                return True
            ps = np.maximum(0.0, rhat_452 - qv[None, :])
            ns = np.maximum(0.0, (-rhat_452) - qv[None, :])
            cc = raw_c + (ps - ns)
            if float(np.min(np.abs((cc[:, 0] - cc[:, 1]) - eps_born))) <= 2.0e-6:
                return True
            if float(np.min(np.abs((cc[:, 0] + (cc[:, 1] + cc[:, 1])) - (3.0 * eps_born)))) <= 2.0e-6:
                return True
            if float(np.min(np.abs(cc[:, 2] - eps_born))) <= 2.0e-6:
                return True
            return False

        while _born_or_shrink_coincidence(q_vec):
            q_vec = np.minimum(999.0, q_vec + 5.0e-5)

        margin_452 = np.tile(q_vec[None, :], (452, 1)).astype(np.float64)

        # Execute live CUDA PTX kernel theta_born_elastic_vector_gate_fp64!
        out_c_ptx = raw_c.copy().astype(np.float64)
        out_lic_ptx = np.zeros(452, dtype=np.uint32)
        rc_gate = cuda_lib.launch_theta_born_vec_gate(
            Z_jepa_452.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
            coord_ok_452.ctypes.data_as(ctypes.POINTER(ctypes.c_uint32)),
            raw_c.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
            W1.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
            b1.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
            W2.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
            b2.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
            margin_452.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
            ctypes.c_double(tau_eff),
            ctypes.c_double(eps_born),
            out_c_ptx.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
            out_lic_ptx.ctypes.data_as(ctypes.POINTER(ctypes.c_uint32)),
            ctypes.c_int64(452),
        )
        assert rc_gate == 0

        # Exact Python FP64 spec_math conformance check across all 452 rows
        pos_s = np.maximum(0.0, rhat_452 - margin_452)
        neg_s = np.maximum(0.0, (-rhat_452) - margin_452)
        mag_sum = (pos_s[:, 0] + neg_s[:, 0]) + (pos_s[:, 1] + neg_s[:, 1]) + (pos_s[:, 2] + neg_s[:, 2])
        cand_c = raw_c + (pos_s - neg_s)
        born_ok_cand = (
            (cand_c[:, 0] - cand_c[:, 1] > eps_born)
            & (cand_c[:, 0] + (cand_c[:, 1] + cand_c[:, 1]) > (eps_born + (eps_born + eps_born)))
            & (cand_c[:, 2] > eps_born)
        )
        lic_spec = (coord_ok_452 != 0) & (e_jepa_452 <= tau_eff) & (mag_sum > 0.0) & born_ok_cand
        spec_c = np.where(lic_spec[:, None], cand_c, raw_c)

        max_ptx_diff = float(np.max(np.abs(out_c_ptx - spec_c)))
        lic_exact = bool(np.array_equal(out_lic_ptx.astype(bool), lic_spec))
        refused_zero_mut = bool(np.array_equal(out_c_ptx[~lic_spec], raw_c[~lic_spec]))
        assert max_ptx_diff <= 1e-6 and lic_exact and refused_zero_mut

        # Verify 0 Mouhat-Coudert Born violations on licensed outputs
        licensed_born_violations = int(sum(
            1 for i in range(452)
            if out_lic_ptx[i] == 1 and not mouhat_born_stable(out_c_ptx[i, 0], out_c_ptx[i, 1], out_c_ptx[i, 2], eps_born)
        ))
        assert licensed_born_violations == 0

        # Fit all 6 required prospective comparators STRICTLY on idx_train!
        # 1. Global mean shift
        mu_shift = np.mean(resid_all[idx_train], axis=0)
        c_global_shift = raw_c + mu_shift[None, :]

        # 2. Global rank-1 PCA direction + train ridge amplitude (prospective target-free analog of LOO-PCA!)
        _, _, Vt_pca = np.linalg.svd(resid_all[idx_train] - mu_shift[None, :], full_matrices=False)
        u_pca1 = Vt_pca[0]  # (3,)
        proj_tr = (resid_all[idx_train] - mu_shift[None, :]) @ u_pca1  # (N_tr,)
        X_aug_tr = np.hstack([Z_jepa_452[idx_train], np.ones((len(idx_train), 1))])
        X_aug_all = np.hstack([Z_jepa_452, np.ones((452, 1))])
        w_amp = np.linalg.solve(X_aug_tr.T @ X_aug_tr + 5.0 * np.eye(9), X_aug_tr.T @ proj_tr)
        amp_all = X_aug_all @ w_amp
        c_global_pca = raw_c + mu_shift[None, :] + amp_all[:, None] * u_pca1[None, :]

        # 3. Chart linear 3-vector ridge (unlicensed)
        W_ridge = np.linalg.solve(X_aug_tr.T @ X_aug_tr + 10.0 * np.eye(9), X_aug_tr.T @ resid_all[idx_train])
        c_vec_ridge = raw_c + (X_aug_all @ W_ridge)

        # 4. Random 3-D orthonormal basis + identical conformal shrinkage & Born gate
        R_rand = ortho_group.rvs(3, random_state=np.random.default_rng(SEED + 55 + m_idx))
        rhat_rand = (X_aug_all @ W_ridge) @ R_rand
        p_rnd = np.maximum(0.0, rhat_rand - margin_452)
        n_rnd = np.maximum(0.0, (-rhat_rand) - margin_452)
        cand_rnd = raw_c + (p_rnd - n_rnd)
        lic_rnd = (
            (coord_ok_452 != 0) & (e_jepa_452 <= tau_eff)
            & (((p_rnd[:, 0] + n_rnd[:, 0]) + (p_rnd[:, 1] + n_rnd[:, 1]) + (p_rnd[:, 2] + n_rnd[:, 2])) > 0.0)
            & (cand_rnd[:, 0] - cand_rnd[:, 1] > eps_born)
            & (cand_rnd[:, 0] + 2.0 * cand_rnd[:, 1] > 3.0 * eps_born)
            & (cand_rnd[:, 2] > eps_born)
        )
        c_rand_basis = np.where(lic_rnd[:, None], cand_rnd, raw_c)

        def eval_split_metrics(indices: np.ndarray, c_pred: np.ndarray, lic_mask: np.ndarray | None = None) -> dict:
            raw_sub = raw_c[indices]
            tru_sub = dft_c_452[indices]
            prd_sub = c_pred[indices]
            raw_mae = float(np.mean(np.abs(raw_sub - tru_sub)))
            prd_mae = float(np.mean(np.abs(prd_sub - tru_sub)))
            raw_l2 = np.linalg.norm(raw_sub - tru_sub, axis=1)
            prd_l2 = np.linalg.norm(prd_sub - tru_sub, axis=1)
            harm_l2 = prd_l2 > raw_l2 + 1e-9
            born_bad = sum(1 for row in prd_sub if not mouhat_born_stable(float(row[0]), float(row[1]), float(row[2]), 0.0))
            out_m = {
                "n_crystals": int(len(indices)),
                "raw_cij_mae_gpa": round(raw_mae, 4),
                "pred_cij_mae_gpa": round(prd_mae, 4),
                "mae_gain_gpa": round(raw_mae - prd_mae, 4),
                "raw_vec_l2_mean_gpa": round(float(np.mean(raw_l2)), 4),
                "pred_vec_l2_mean_gpa": round(float(np.mean(prd_l2)), 4),
                "overall_l2_harm_rate": round(float(np.mean(harm_l2)), 4),
                "post_mouhat_born_violations": int(born_bad),
            }
            if lic_mask is not None:
                l_sub = lic_mask[indices]
                n_lic = int(np.sum(l_sub))
                out_m["n_licensed"] = n_lic
                out_m["licensed_fraction"] = round(n_lic / max(1, len(indices)), 4)
                out_m["licensed_l2_harm_rate"] = round(float(np.mean(harm_l2[l_sub])) if n_lic > 0 else 0.0, 4)
                out_m["refused_harm_count"] = int(np.sum(harm_l2[~l_sub]))
                if n_lic > 0:
                    out_m["licensed_subset_raw_mae_gpa"] = round(float(np.mean(np.abs(raw_sub[l_sub] - tru_sub[l_sub]))), 4)
                    out_m["licensed_subset_pred_mae_gpa"] = round(float(np.mean(np.abs(prd_sub[l_sub] - tru_sub[l_sub]))), 4)
            return out_m

        # Empirical new-cluster coverage on the 21 randomized confirmatory_test clusters
        test_cluster_scores = []
        for cid in sorted(test_clusters.keys()):
            c_rows = np.array(test_clusters[cid], dtype=np.int64)
            rm = np.max(np.abs(resid_all[c_rows] - rhat_452[c_rows]) / s_k[None, :], axis=1)
            test_cluster_scores.append(float(np.quantile(rm, 0.90)))
        emp_cluster_cov = float(np.mean([sc <= Q_primary for sc in test_cluster_scores]))

        track_c_models[mid] = {
            "conformal_calibration": {
                "coordinate_scales_s_k_gpa": [round(float(x), 4) for x in s_k],
                "Q_primary_rank20_of_21": round(Q_primary, 4),
                "Q_strict_cluster_max_rank20_of_21": round(Q_strict_max, 4),
                "q_eff_margins_gpa": [round(float(x), 4) for x in q_vec],
                "tau_eff_jepa": round(tau_eff, 5),
                "eps_born_gpa": eps_born,
                "empirical_test_cluster_coverage_21clusters": round(emp_cluster_cov, 4),
            },
            "ptx_runtime_verification": {
                "max_ptx_vs_fp64_spec_gpa": max_ptx_diff,
                "license_bit_exact_match": lic_exact,
                "zero_mutation_on_refused_verified": refused_zero_mut,
                "licensed_mouhat_born_violations": licensed_born_violations,
            },
            "confirmatory_test_148_compounds_21clusters": {
                "theta3b_ptx_born_vector_gate": eval_split_metrics(idx_test, out_c_ptx, out_lic_ptx.astype(bool)),
                "comparators": {
                    "raw_mlip": eval_split_metrics(idx_test, raw_c),
                    "global_mean_shift_train": eval_split_metrics(idx_test, c_global_shift),
                    "global_pca_rank1_train_ridge": eval_split_metrics(idx_test, c_global_pca),
                    "chart_linear_vector_ridge": eval_split_metrics(idx_test, c_vec_ridge),
                    "random_3d_basis_conformal": eval_split_metrics(idx_test, c_rand_basis, lic_rnd),
                    "pure_abstention": eval_split_metrics(idx_test, raw_c, np.zeros(452, dtype=bool)),
                },
            },
            "ood_unary_holdout_28_crystals_no_conformal_claim": {
                "theta3b_ptx_born_vector_gate": eval_split_metrics(idx_unary, out_c_ptx, out_lic_ptx.astype(bool)),
                "global_pca_rank1_train_ridge": eval_split_metrics(idx_unary, c_global_pca),
            },
            "train_138_compounds": eval_split_metrics(idx_train, out_c_ptx, out_lic_ptx.astype(bool)),
            "conformal_cal_138_compounds": eval_split_metrics(idx_cal, out_c_ptx, out_lic_ptx.astype(bool)),
        }
        ct_res = track_c_models[mid]["confirmatory_test_148_compounds_21clusters"]["theta3b_ptx_born_vector_gate"]
        print(
            f"      [{mid}] Confirmatory Test (148 compounds, 21 clusters): "
            f"MAE {ct_res['raw_cij_mae_gpa']:.2f} -> {ct_res['pred_cij_mae_gpa']:.2f} GPa (gain={ct_res['mae_gain_gpa']:+.2f} GPa), "
            f"licensed={ct_res['n_licensed']}/148 ({100*ct_res['licensed_fraction']:.1f}%), "
            f"lic_L2_harm={100*ct_res['licensed_l2_harm_rate']:.1f}%, "
            f"cluster_cov={100*emp_cluster_cov:.1f}%, Born_viol={ct_res['post_mouhat_born_violations']}",
            flush=True,
        )

    # Theta-3B 16-specialist weight-space cosine matrix
    Z_zoo = np.stack(zoo_latents, axis=0)
    cos_zoo = Z_zoo @ Z_zoo.T
    same_reg, same_mod = [], []
    for i in range(len(zoo_meta)):
        for j in range(i + 1, len(zoo_meta)):
            if zoo_meta[i]["regime"] == zoo_meta[j]["regime"] and zoo_meta[i]["model_id"] != zoo_meta[j]["model_id"]:
                same_reg.append(float(cos_zoo[i, j]))
            if zoo_meta[i]["model_id"] == zoo_meta[j]["model_id"] and zoo_meta[i]["regime"] != zoo_meta[j]["regime"]:
                same_mod.append(float(cos_zoo[i, j]))

    track_c_report = {
        "platonic_jepa_chart": {
            "anchor_model": anchor_mid,
            "procrustes_train_cosines": procrustes_cosines,
            "tau_eff_jepa": round(tau_eff, 5),
        },
        "voigt_second_difference_ptx_audit_on_dejong_crystals": {
            "n_crystals_checked": n_vtest,
            "max_fp64_ptx_vs_exact_spec_gpa": max_voigt_fp64_ptx_vs_spec,
            "max_fp32_ptx_t4_error_gpa": round(float(voigt_fp32_errs[worst_v_idx]), 5),
            "mean_fp32_ptx_t4_error_gpa": round(float(np.mean(voigt_fp32_errs)), 5),
            "n_crystals_breaching_0p05_gpa_in_fp32": int(np.sum(voigt_fp32_errs > 0.05)),
            "worst_fp32_witness": {
                "e_plus_ev": float(ep_a[worst_v_idx]),
                "e_zero_ev": float(e0_a[worst_v_idx]),
                "e_minus_ev": float(em_a[worst_v_idx]),
                "inv_v0_d2_gpa": float(sc_a[worst_v_idx]),
                "c44_fp64_gpa": float(exact_v64[worst_v_idx]),
                "c44_fp32_gpa": float(out_v32[worst_v_idx]),
                "t4_error_gpa": float(voigt_fp32_errs[worst_v_idx]),
            },
        },
        "theta3b_weight_space_zoo": {
            "n_specialists_encoded": len(zoo_meta),
            "specialists": zoo_meta,
            "mean_cosine_same_regime_across_backbones": round(float(np.mean(same_reg)), 5) if same_reg else None,
            "mean_cosine_same_backbone_across_regimes": round(float(np.mean(same_mod)), 5) if same_mod else None,
            "cosine_matrix": [[round(float(x), 5) for x in row] for row in cos_zoo],
        },
        "models": track_c_models,
    }
    return track_c_report, decoded_weights_export


def main() -> None:
    t0 = time.time()
    in_dir = Path("/content/tms2027_bc_in")
    kit_dir = Path("/content/tms2027_track_a/error_geometry_kit")
    ae_out_dir = Path("/content/tms2027_track_a_out")

    ae_pbe_rows = json.loads((ae_out_dir / "results-elastic-AE-pbe-v1.json").read_text())["results"]
    ae_r2_rows = json.loads((ae_out_dir / "results-elastic-AE-r2scan-v1.json").read_text())["results"]
    ae_pbe = {r["element"]: r for r in ae_pbe_rows}
    ae_r2scan = {r["element"]: r for r in ae_r2_rows}

    panel = load_mlip_panel()
    track_b_res = run_track_b(panel, kit_dir, ae_pbe, ae_r2scan)
    cuda_lib, ptx_info, native_arch = compile_ptx_and_shared_lib()

    track_c_res, weights_export = run_track_c_and_ptx(
        panel,
        in_dir / "elastic_tensor_2015.json.gz",
        in_dir / "dejong2015_cubic_452.lock.json",
        ae_pbe,
        ae_r2scan,
        track_b_res["predictions_17metal_fp64"],
        cuda_lib,
        ptx_info,
    )

    full_report = {
        "schema": "lupine.tms2027_v2.tracks_bc_ptx_execution_report.v1",
        "campaign_id": "discovery.tms2027-error-geometry-v2.ae-fisher-theta3b-jepa-tensorlean.v1",
        "preregistration_manifest_sha256": PREREG_MANIFEST_SHA256,
        "preregistration_content_hash": PREREG_CONTENT_HASH,
        "execution_environment": {
            "gpu_name": torch.cuda.get_device_name(0),
            "native_cuda_arch": native_arch,
            "ptx_verification_arch": "sm_90",
            "theta_model_id": "weightspacelabs/theta-3B",
            "elapsed_seconds": round(time.time() - t0, 2),
        },
        "ptx_artifacts": ptx_info,
        "track_b_mlip_panel_and_parameter_ribbons": track_b_res,
        "track_c_prospective_vector_born_gate": track_c_res,
    }

    (OUT_DIR / "tms2027_v2_tracks_bc_execution_report.v1.json").write_text(
        json.dumps(full_report, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )
    (OUT_DIR / "theta_vector_decoded_fp64_weights.v1.json").write_text(
        json.dumps(weights_export, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )
    print(f"\n[8/8] TRACKS B + C + PTX COMPLETE in {time.time() - t0:.1f}s!", flush=True)


if __name__ == "__main__":
    main()
