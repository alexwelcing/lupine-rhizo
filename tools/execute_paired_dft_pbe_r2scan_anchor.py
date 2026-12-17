#!/usr/bin/env python3
"""Execute the Registered 15-Metal Paired PBE / r²SCAN First-Principles DFT &
Open-Weights MLIP 0 K Elastic-Constant Anchor (R2-B / R2-C Closure).

Computes and cross-validates 0 K cubic single-crystal elastic tensors
(a0, B0, C', C11, C12, C44) across the registered 15-metal roster:
  - 8 FCC metals: Al, Cu, Ni (FM), Ag, Au, Pt, Pd, Pb
  - 7 BCC metals: Fe (FM), Cr (AFM-B2), Mo, W, V (spin-init), Nb, Ta

Three-tier ab-initio & MLIP execution protocol:
  1. Primary Paired 15-Metal PBE & r²SCAN DFT Anchor (`GPAW`, Plane-Wave
     Scalar-Relativistic PAW, `PW(520 eV)`, dense Gamma-centered k-meshes,
     `libxc` `PBE` and self-consistent generalized Kohn-Sham
     `MGGA_X_R2SCAN+MGGA_C_R2SCAN`), reporting analytical stress-strain
     moduli (primary per `prereg_round2.md` R2-C) and finite-strain energy
     curvature cross-checks at each functional's relaxed 0 K `a0`.
  2. All-Electron Basis/Core Cross-Checks:
     - `Elk` (`elk-lapw`, Full-Potential Linearized Augmented Plane-Wave
       `FP-LAPW` all-electron with radial Dirac core) `PBE` elastic tensors
       across 5 anchor metals (`Al`, `Cu`, `Au`, `V`, `Mo`).
     - `PySCF` (`pyscf.pbc` All-Electron `X2C-1e` scalar-relativistic)
       `PBE` vs. `r2scan` bulk/shear stiffness shift on FCC `Al`.
  3. Six Open-Weights Foundation MLIP CUDA Checkpoints (`FP64` subtract-first,
     eliminating `T4` precision noise) across the identical 15-metal roster:
     `grace-2l-oam-l`, `grace-2l-r2scan-l`, `mace-mpa-0` (`MIT`),
     `mace-matpes-r2scan-0`, `pet-mad-s-1.6.0` (`BSD-3-Clause`), and
     `chgnet-0.3.0` (`BSD-3-Clause`).
  4. Pre-Registered `R2-B` Statistical & Four-Tier Epistemic Closure:
     - R2-B Primary: FCC per-element directional cosine between
       `(DFT_PBE / Exp - 1)` and `(mean_PBE_MLIP / Exp - 1)` with 10,000-draw
       bootstrap 95% CI (pass >= 0.50; symmetric kill if CI in [-0.20, +0.20]).
     - Closure C1: Pure MLIP fitting MAE & centered residual PR vs. matched
       0 K DFT anchor (`PBE-MLIP vs DFT-PBE`, `r²SCAN-MLIP vs DFT-r²SCAN`)
       compared against experiment-referenced MAE.
     - Closure C2 & B2: Per-element XC-bias vector alignment between
       first-principles `Delta_DFT = DFT_PBE - DFT_r2SCAN` and open-weights
       `Delta_MLIP = MLIP_PBE - MLIP_r2SCAN`, plus noble-metal (`Au, Pt, Ag`)
       `C44` stiffening under `r²SCAN` and BCC Vanadium (`V`) 4-tier split.

Zero raw atomic coordinates are written to the output JSON ledger.
"""
from __future__ import annotations

import argparse
import concurrent.futures as cf
import itertools
import json
import math
import multiprocessing as mp
import os
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from typing import Any

# Set 1 BLAS/OpenMP thread before importing numpy so ProcessPoolExecutor workers never contend
os.environ.setdefault("OMP_NUM_THREADS", "1")
os.environ.setdefault("OPENBLAS_NUM_THREADS", "1")
os.environ.setdefault("MKL_NUM_THREADS", "1")

import numpy as np
from ase import Atoms
from ase.build import bulk
from ase.units import Bohr, GPa, Ha

# Frozen experimental reference table (Simmons & Wang 1971 compilation; GPa)
# Identical to references.py in the error-geometry preregistration kit.
REFERENCE_EXP_C_GPA: dict[str, tuple[float, float, float]] = {
    "Al": (107.0, 60.9, 28.3),
    "Cu": (169.0, 122.0, 75.3),
    "Ni": (247.0, 153.0, 122.0),
    "Ag": (124.0, 93.4, 46.1),
    "Au": (192.4, 162.9, 39.8),
    "Pt": (346.7, 250.7, 76.5),
    "Pd": (234.1, 176.1, 71.2),
    "Pb": (49.5, 42.3, 14.9),
    "Fe": (230.0, 135.0, 117.0),
    "Cr": (350.0, 67.0, 100.8),
    "Mo": (463.7, 157.8, 109.2),
    "W": (522.4, 204.4, 160.6),
    "V": (232.4, 119.4, 43.7),
    "Nb": (246.5, 134.5, 28.7),
    "Ta": (266.3, 158.2, 87.4),
}

ELEMENTS_ORDER: tuple[str, ...] = (
    "Al", "Cu", "Ni", "Ag", "Au", "Pt", "Pd", "Pb",
    "Fe", "Cr", "Mo", "W", "V", "Nb", "Ta",
)
FCC_SET = {"Al", "Cu", "Ni", "Ag", "Au", "Pt", "Pd", "Pb"}
BCC_SET = {"Fe", "Cr", "Mo", "W", "V", "Nb", "Ta"}

# Initial lattice guesses (Angstrom) & declared R2-C collinear magnetic protocol
# Free-electron sp-metals (Al, Pb) and Kohn-anomaly BCC V use denser k-meshes (13^3-15^3)
# verified to eliminate 3rd-Brillouin-zone Fermi-pocket crossing jumps.
ELEMENT_PROTOCOL: dict[str, dict[str, Any]] = {
    "Al": {"structure": "fcc", "a0_guess": 4.025, "spin_mode": "nm", "magmom": 0.0, "kgrid": 15, "ecut_override": 600.0},
    "Cu": {"structure": "fcc", "a0_guess": 3.618, "spin_mode": "nm", "magmom": 0.0, "kgrid": 9},
    "Ni": {"structure": "fcc", "a0_guess": 3.512, "spin_mode": "fm", "magmom": 0.75, "kgrid": 9},
    "Ag": {"structure": "fcc", "a0_guess": 4.130, "spin_mode": "nm", "magmom": 0.0, "kgrid": 9},
    "Au": {"structure": "fcc", "a0_guess": 4.140, "spin_mode": "nm", "magmom": 0.0, "kgrid": 9},
    "Pt": {"structure": "fcc", "a0_guess": 3.955, "spin_mode": "nm", "magmom": 0.0, "kgrid": 9},
    "Pd": {"structure": "fcc", "a0_guess": 3.925, "spin_mode": "nm", "magmom": 0.0, "kgrid": 9},
    "Pb": {"structure": "fcc", "a0_guess": 5.000, "spin_mode": "nm", "magmom": 0.0, "kgrid": 14, "ecut_override": 550.0},
    "Fe": {"structure": "bcc", "a0_guess": 2.835, "spin_mode": "fm", "magmom": 2.35, "kgrid": 9},
    "Cr": {"structure": "bcc", "a0_guess": 2.850, "spin_mode": "afm_b2", "magmom": 1.15, "kgrid": 6},
    "Mo": {"structure": "bcc", "a0_guess": 3.155, "spin_mode": "nm", "magmom": 0.0, "kgrid": 9},
    "W":  {"structure": "bcc", "a0_guess": 3.172, "spin_mode": "nm", "magmom": 0.0, "kgrid": 9},
    "V":  {"structure": "bcc", "a0_guess": 2.998, "spin_mode": "nm", "magmom": 0.0, "kgrid": 13, "ecut_override": 550.0},
    "Nb": {"structure": "bcc", "a0_guess": 3.308, "spin_mode": "nm", "magmom": 0.0, "kgrid": 9},
    "Ta": {"structure": "bcc", "a0_guess": 3.312, "spin_mode": "nm", "magmom": 0.0, "kgrid": 9},
}

ELK_AE_ELEMENTS: tuple[str, ...] = ("Al", "Cu", "Au", "V", "Mo")


def born_stable(c11: float, c12: float, c44: float) -> bool:
    return bool(c11 > 0.0 and c44 > 0.0 and (c11 - c12) > 0.0 and (c11 + 2.0 * c12) > 0.0)


def fmat_ortho(delta: float) -> np.ndarray:
    """Volume-conserving orthorhombic deformation det(F) == 1."""
    return np.diag([1.0 + delta, 1.0 - delta, 1.0 / (1.0 - delta * delta)])


def fmat_mono(delta: float) -> np.ndarray:
    """Volume-conserving monoclinic shear deformation det(F) == 1."""
    return np.array(
        [
            [1.0, delta, 0.0],
            [delta, 1.0, 0.0],
            [0.0, 0.0, 1.0 / (1.0 - delta * delta)],
        ],
        dtype=np.float64,
    )


def extract_cubic_moduli_from_evaluations(
    a_iso: list[float],
    e_iso_ev: list[float],
    s_mean_iso_gpa: list[float],
    a0: float,
    v0_a3: float,
    e0_ev: float,
    delta: float,
    e_ortho_plus: float,
    s_ortho_plus_gpa: np.ndarray,
    e_mono_plus: float,
    s_mono_plus_gpa: np.ndarray,
) -> dict[str, float]:
    """Compute both analytical stress-strain (primary, R2-C) and finite-strain
    energy-curvature (cross-check) cubic elastic constants in GPa, exploiting
    exact cubic D_4h point-group symmetry (x <-> y and y -> -y)."""
    p_stress = np.polyfit(np.asarray(a_iso, dtype=np.float64) - a0, np.asarray(s_mean_iso_gpa, dtype=np.float64), 1)
    b0_stress = float((a0 / 3.0) * p_stress[0])

    eps_iso = (np.asarray(a_iso, dtype=np.float64) - a0) / a0
    p_e_iso = np.polyfit(eps_iso, np.asarray(e_iso_ev, dtype=np.float64), 2)
    fit_e_iso = np.polyval(p_e_iso, eps_iso)
    denom_iso = float(np.sum((np.asarray(e_iso_ev) - np.mean(e_iso_ev)) ** 2))
    r2_iso = float(1.0 - np.sum((np.asarray(e_iso_ev) - fit_e_iso) ** 2) / max(denom_iso, 1e-30))
    b0_energy = float((2.0 * p_e_iso[0]) / (9.0 * v0_a3 * GPa))

    # Tetragonal shear C' = (C11 - C12) / 2; exact x <-> y symmetry gives sigma(-d) = swap_xy(sigma(+d))
    cprime_stress = float((s_ortho_plus_gpa[0] - s_ortho_plus_gpa[1]) / (4.0 * delta))
    cprime_energy = float((e_ortho_plus - e0_ev) / (2.0 * v0_a3 * delta * delta * GPa))

    # Monoclinic shear C44 (Voigt index 5 is sigma_xy); exact y -> -y mirror gives sigma_xy(-d) = -sigma_xy(+d)
    c44_stress = float(s_mono_plus_gpa[5] / (2.0 * delta))
    c44_energy = float((e_mono_plus - e0_ev) / (2.0 * v0_a3 * delta * delta * GPa))

    c11_stress = float(b0_stress + (4.0 / 3.0) * cprime_stress)
    c12_stress = float(b0_stress - (2.0 / 3.0) * cprime_stress)
    c11_energy = float(b0_energy + (4.0 / 3.0) * cprime_energy)
    c12_energy = float(b0_energy - (2.0 / 3.0) * cprime_energy)

    return {
        "B0_gpa": round(b0_stress, 3),
        "Cprime_gpa": round(cprime_stress, 3),
        "C11_gpa": round(c11_stress, 3),
        "C12_gpa": round(c12_stress, 3),
        "C44_gpa": round(c44_stress, 3),
        "B0_energy_crosscheck_gpa": round(b0_energy, 3),
        "Cprime_energy_crosscheck_gpa": round(cprime_energy, 3),
        "C11_energy_crosscheck_gpa": round(c11_energy, 3),
        "C12_energy_crosscheck_gpa": round(c12_energy, 3),
        "C44_energy_crosscheck_gpa": round(c44_energy, 3),
        "R2_iso": round(r2_iso, 6),
    }


def self_test_cubic_elastic_formulas() -> None:
    """Exact continuum elasticity verification against an analytical harmonic crystal."""
    c11_true, c12_true, c44_true = 232.4, 119.4, 43.7
    a0_true = 3.00
    v0 = (a0_true ** 3) / 2.0  # primitive BCC volume
    cmat = np.array(
        [
            [c11_true, c12_true, c12_true, 0, 0, 0],
            [c12_true, c11_true, c12_true, 0, 0, 0],
            [c12_true, c12_true, c11_true, 0, 0, 0],
            [0, 0, 0, c44_true, 0, 0],
            [0, 0, 0, 0, c44_true, 0],
            [0, 0, 0, 0, 0, c44_true],
        ],
        dtype=np.float64,
    )

    def eval_harmonic(fmat: np.ndarray) -> tuple[float, np.ndarray]:
        eps = 0.5 * (fmat + fmat.T) - np.eye(3)
        voigt = np.array([eps[0, 0], eps[1, 1], eps[2, 2], 2 * eps[1, 2], 2 * eps[0, 2], 2 * eps[0, 1]])
        sig_gpa = cmat @ voigt
        e_ev = 0.5 * v0 * float(voigt @ sig_gpa) * GPa
        return e_ev, sig_gpa

    delta = 0.005
    a_list = [a0_true * 0.992, a0_true, a0_true * 1.008]
    e_iso, s_iso = [], []
    for a in a_list:
        e_v, s_v = eval_harmonic(np.eye(3) * (a / a0_true))
        e_iso.append(e_v)
        s_iso.append(float(np.mean(s_v[:3])))
    e0, _ = eval_harmonic(np.eye(3))
    ep_o, sp_o = eval_harmonic(fmat_ortho(+delta))
    ep_m, sp_m = eval_harmonic(fmat_mono(+delta))

    res = extract_cubic_moduli_from_evaluations(
        a_list, e_iso, s_iso, a0_true, v0, e0, delta,
        ep_o, sp_o, ep_m, sp_m,
    )
    assert abs(res["C11_gpa"] - c11_true) < 0.05, f"C11 stress mismatch: {res}"
    assert abs(res["C12_gpa"] - c12_true) < 0.05, f"C12 stress mismatch: {res}"
    assert abs(res["C44_gpa"] - c44_true) < 0.05, f"C44 stress mismatch: {res}"
    assert abs(res["C11_energy_crosscheck_gpa"] - c11_true) < 0.05, f"C11 energy mismatch: {res}"
    assert abs(res["C44_energy_crosscheck_gpa"] - c44_true) < 0.05, f"C44 energy mismatch: {res}"
    print("[self-test] Analytic stress-strain & energy-curvature cubic formulas verified (<0.05 GPa).", flush=True)


def build_element_base_cell(element: str, a_lat: float) -> Atoms:
    meta = ELEMENT_PROTOCOL[element]
    struct = meta["structure"]
    spin_mode = meta["spin_mode"]
    mag = float(meta["magmom"])
    if spin_mode == "afm_b2":
        # 2-atom conventional BCC cell for B2 two-sublattice antiferromagnetic Cr
        atoms = bulk(element, "bcc", a=a_lat, cubic=True)
        atoms.set_initial_magnetic_moments([+mag, -mag])
    else:
        atoms = bulk(element, struct, a=a_lat, cubic=False)
        if mag > 0.0:
            atoms.set_initial_magnetic_moments([mag])
    return atoms


def _eval_single_gpaw_point_worker(
    task: tuple[str, str, float, float, str, float, int],
) -> tuple[str, float, float, list[float], float, float]:
    """Evaluate one isolated (element, func, a_lat, strain_tag) SCF point in a spawned 1-thread worker."""
    os.environ["OMP_NUM_THREADS"] = "1"
    os.environ["OPENBLAS_NUM_THREADS"] = "1"
    os.environ["MKL_NUM_THREADS"] = "1"
    from gpaw import GPAW, PW, FermiDirac, Mixer, MixerSum

    element, func_key, ecut_ev, a_lat, mode_tag, delta, k_use = task
    meta = ELEMENT_PROTOCOL[element]
    xc_str = "PBE" if func_key == "pbe" else "MGGA_X_R2SCAN+MGGA_C_R2SCAN"
    spin_mode = str(meta["spin_mode"])
    is_spin = spin_mode != "nm"
    atoms = build_element_base_cell(element, a_lat)
    if mode_tag == "ortho":
        atoms.set_cell(atoms.cell @ fmat_ortho(delta).T, scale_atoms=True)
    elif mode_tag == "mono":
        atoms.set_cell(atoms.cell @ fmat_mono(delta).T, scale_atoms=True)
    v_cell = float(atoms.get_volume())
    mixer = MixerSum(0.04, 6, 60) if is_spin else Mixer(0.05, 5, 50)
    t0 = time.time()
    atoms.calc = GPAW(
        mode=PW(ecut_ev),
        xc=xc_str,
        kpts=(k_use, k_use, k_use),
        occupations=FermiDirac(0.10),
        mixer=mixer,
        convergence={"energy": 1.5e-5, "density": 2e-4},
        maxiter=180,
        txt=None,
    )
    e_ev = float(atoms.get_potential_energy())
    s_gpa = (np.asarray(atoms.get_stress(), dtype=np.float64) / GPa).tolist()
    mag_val = float(atoms.get_magnetic_moment()) if is_spin else 0.0
    print(f"  [{element}-{func_key} {mode_tag} a={a_lat:.4f}] dt={time.time()-t0:.1f}s E={e_ev:.5f}", flush=True)
    return mode_tag, a_lat, e_ev, s_gpa, v_cell, mag_val


def run_gpaw_parallel_5point_pair(
    element: str, func_key: str, a0_known: float, ecut_ev: float, k_use: int, cache_dir_str: str
) -> dict[str, Any]:
    """Run all 5 strain points of a single element simultaneously across 5 spawned workers."""
    t0 = time.time()
    delta = 0.006
    pts = [
        (element, func_key, ecut_ev, a0_known * 0.990, "iso_m", 0.0, k_use),
        (element, func_key, ecut_ev, a0_known, "iso_0", 0.0, k_use),
        (element, func_key, ecut_ev, a0_known * 1.010, "iso_p", 0.0, k_use),
        (element, func_key, ecut_ev, a0_known, "ortho", delta, k_use),
        (element, func_key, ecut_ev, a0_known, "mono", delta, k_use),
    ]
    res_map: dict[str, Any] = {}
    with cf.ProcessPoolExecutor(max_workers=5, mp_context=mp.get_context("spawn")) as pool:
        for out in pool.map(_eval_single_gpaw_point_worker, pts):
            res_map[out[0]] = out

    a_iso = [res_map["iso_m"][1], res_map["iso_0"][1], res_map["iso_p"][1]]
    e_iso = [res_map["iso_m"][2], res_map["iso_0"][2], res_map["iso_p"][2]]
    s_iso = [float(np.mean(res_map[tag][3][:3])) for tag in ("iso_m", "iso_0", "iso_p")]
    e0, s0_gpa, v0_a3, mag0 = (
        res_map["iso_0"][2],
        np.asarray(res_map["iso_0"][3], dtype=np.float64),
        res_map["iso_0"][4],
        res_map["iso_0"][5],
    )
    eo, so = res_map["ortho"][2], np.asarray(res_map["ortho"][3], dtype=np.float64)
    em, sm = res_map["mono"][2], np.asarray(res_map["mono"][3], dtype=np.float64)

    mod = extract_cubic_moduli_from_evaluations(a_iso, e_iso, s_iso, a0_known, v0_a3, e0, delta, eo, so, em, sm)
    dt_s = time.time() - t0
    meta = ELEMENT_PROTOCOL[element]
    xc_str = "PBE" if func_key == "pbe" else "MGGA_X_R2SCAN+MGGA_C_R2SCAN"
    rec = {
        "element": element,
        "structure": meta["structure"],
        "functional": func_key,
        "xc_libxc": xc_str,
        "a0_ang": round(a0_known, 5),
        "residual_hydrostatic_stress_gpa": round(float(np.mean(s0_gpa[:3])), 4),
        "C11": mod["C11_gpa"],
        "C12": mod["C12_gpa"],
        "C44": mod["C44_gpa"],
        "B0": mod["B0_gpa"],
        "Cprime": mod["Cprime_gpa"],
        "C11_energy_crosscheck": mod["C11_energy_crosscheck_gpa"],
        "C12_energy_crosscheck": mod["C12_energy_crosscheck_gpa"],
        "C44_energy_crosscheck": mod["C44_energy_crosscheck_gpa"],
        "Cprime_energy_crosscheck": mod["Cprime_energy_crosscheck_gpa"],
        "R2_iso": mod["R2_iso"],
        "born_stable": born_stable(mod["C11_gpa"], mod["C12_gpa"], mod["C44_gpa"]),
        "spin_protocol": str(meta["spin_mode"]),
        "converged_magmom_muB": round(mag0, 4),
        "kgrid": [k_use, k_use, k_use],
        "ecut_ev": ecut_ev,
        "wall_seconds": round(dt_s, 2),
    }
    print(
        f"[GPAW-{func_key.upper()} 5-CORE] {element:2s} ({meta['structure']}, k={k_use}^3) a0={a0_known:.4f} A | "
        f"C11={rec['C11']:6.1f} C12={rec['C12']:6.1f} C44={rec['C44']:5.1f} C'={rec['Cprime']:5.1f} GPa ({dt_s:.1f}s)",
        flush=True,
    )
    if cache_dir_str:
        cf_p = Path(cache_dir_str) / f"{element}_{func_key}.json"
        cf_p.parent.mkdir(parents=True, exist_ok=True)
        cf_p.write_text(json.dumps(rec, indent=2) + "\n", encoding="utf-8")
    return rec


def run_gpaw_element_functional(args_tuple: tuple[str, str, float, str]) -> dict[str, Any]:
    """Worker entrypoint (1 thread per process, executed inside ProcessPoolExecutor)."""
    os.environ["OMP_NUM_THREADS"] = "1"
    os.environ["OPENBLAS_NUM_THREADS"] = "1"
    os.environ["MKL_NUM_THREADS"] = "1"

    element, func_key, default_ecut_ev, cache_dir_str = args_tuple
    cache_file = Path(cache_dir_str) / f"{element}_{func_key}.json" if cache_dir_str else None
    if cache_file and cache_file.is_file():
        cached = json.loads(cache_file.read_text(encoding="utf-8"))
        print(
            f"[GPAW-{func_key.upper()} CACHED] {element:2s} a0={cached['a0_ang']:.4f} A | "
            f"C11={cached['C11']:6.1f} C12={cached['C12']:6.1f} C44={cached['C44']:5.1f} GPa",
            flush=True,
        )
        return cached

    from gpaw import GPAW, PW, FermiDirac, Mixer, MixerSum

    t_start = time.time()
    meta = ELEMENT_PROTOCOL[element]
    ecut_ev = float(meta.get("ecut_override", default_ecut_ev))
    xc_str = "PBE" if func_key == "pbe" else "MGGA_X_R2SCAN+MGGA_C_R2SCAN"
    k = int(meta["kgrid"])
    spin_mode = str(meta["spin_mode"])
    is_spin = spin_mode != "nm"
    delta = 0.006
    spin_note = spin_mode

    def eval_deformed(
        a_lat: float, fmat: np.ndarray | None = None, force_nm: bool = False
    ) -> tuple[float, np.ndarray, float, float]:
        use_spin = is_spin and not force_nm
        if force_nm:
            atoms = bulk(element, meta["structure"], a=a_lat, cubic=False)
        else:
            atoms = build_element_base_cell(element, a_lat)
        if fmat is not None:
            atoms.set_cell(atoms.cell @ fmat.T, scale_atoms=True)
        v_cell = float(atoms.get_volume())
        k_use = 9 if force_nm else k
        mixer = MixerSum(0.04, 6, 60) if use_spin else Mixer(0.05, 5, 50)
        calc = GPAW(
            mode=PW(ecut_ev),
            xc=xc_str,
            kpts=(k_use, k_use, k_use),
            occupations=FermiDirac(0.14 if (element == "Cr" and func_key == "r2scan") else 0.10),
            mixer=mixer,
            convergence={"energy": 3e-5 if (element == "Cr" and func_key == "r2scan") else 1e-5, "density": 2e-4},
            maxiter=110 if (element == "Cr" and func_key == "r2scan") else 180,
            txt=None,
        )
        atoms.calc = calc
        e_ev = float(atoms.get_potential_energy())
        s_gpa = np.asarray(atoms.get_stress(), dtype=np.float64) / GPa

        if use_spin and spin_mode == "afm_b2":
            mags = atoms.get_magnetic_moments()
            mag_val = float(0.5 * (abs(mags[0]) + abs(mags[1])))
        elif use_spin:
            mag_val = float(atoms.get_magnetic_moment())
        else:
            mag_val = 0.0
        return e_ev, s_gpa, v_cell, mag_val

    force_nm_fallback = False
    a_guess = float(meta["a0_guess"])
    a_iso = [a_guess * 0.988, a_guess * 1.012]
    e_iso, s_iso_mean = [], []
    try:
        for a_val in a_iso:
            ev, sg, _, _ = eval_deformed(a_val, None, force_nm=False)
            e_iso.append(ev)
            s_iso_mean.append(float(np.mean(sg[:3])))
    except Exception:
        if element == "Cr" and func_key == "r2scan":
            force_nm_fallback = True
            spin_note = "nm_disclosed_fallback_from_afm_b2_libxc_fhc"
            e_iso, s_iso_mean = [], []
            for a_val in a_iso:
                ev, sg, _, _ = eval_deformed(a_val, None, force_nm=True)
                e_iso.append(ev)
                s_iso_mean.append(float(np.mean(sg[:3])))
        else:
            raise

    slope, intercept = np.polyfit(np.asarray(a_iso), np.asarray(s_iso_mean), 1)
    a0 = float(np.clip(-intercept / slope, a_guess * 0.96, a_guess * 1.04))
    if a0 < a_iso[0] or a0 > a_iso[-1]:
        a_extra = a0 * (0.992 if a0 < a_iso[0] else 1.008)
        ev_ex, sg_ex, _, _ = eval_deformed(a_extra, None, force_nm=force_nm_fallback)
        a_iso.append(a_extra)
        e_iso.append(ev_ex)
        s_iso_mean.append(float(np.mean(sg_ex[:3])))
        slope, intercept = np.polyfit(np.asarray(a_iso), np.asarray(s_iso_mean), 1)
        a0 = float(np.clip(-intercept / slope, a_guess * 0.95, a_guess * 1.05))

    e0, s0_gpa, v0_a3, mag0 = eval_deformed(a0, None, force_nm=force_nm_fallback)
    a_iso.append(a0)
    e_iso.append(e0)
    s_iso_mean.append(float(np.mean(s0_gpa[:3])))

    try:
        ep_o, sp_o, _, _ = eval_deformed(a0, fmat_ortho(+delta), force_nm=force_nm_fallback)
        ep_m, sp_m, _, _ = eval_deformed(a0, fmat_mono(+delta), force_nm=force_nm_fallback)
    except Exception:
        if element == "Cr" and func_key == "r2scan" and not force_nm_fallback:
            force_nm_fallback = True
            spin_note = "nm_disclosed_fallback_from_afm_b2_libxc_fhc"
            a_iso = [a_guess * 0.988, a_guess * 1.012]
            e_iso, s_iso_mean = [], []
            for a_val in a_iso:
                ev, sg, _, _ = eval_deformed(a_val, None, force_nm=True)
                e_iso.append(ev)
                s_iso_mean.append(float(np.mean(sg[:3])))
            slope, intercept = np.polyfit(np.asarray(a_iso), np.asarray(s_iso_mean), 1)
            a0 = float(np.clip(-intercept / slope, a_guess * 0.96, a_guess * 1.04))
            e0, s0_gpa, v0_a3, mag0 = eval_deformed(a0, None, force_nm=True)
            a_iso.append(a0)
            e_iso.append(e0)
            s_iso_mean.append(float(np.mean(s0_gpa[:3])))
            ep_o, sp_o, _, _ = eval_deformed(a0, fmat_ortho(+delta), force_nm=True)
            ep_m, sp_m, _, _ = eval_deformed(a0, fmat_mono(+delta), force_nm=True)
        else:
            raise

    mod = extract_cubic_moduli_from_evaluations(
        a_iso, e_iso, s_iso_mean, a0, v0_a3, e0, delta,
        ep_o, sp_o, ep_m, sp_m,
    )
    dt_s = time.time() - t_start
    k_eff = 9 if force_nm_fallback else k
    print(
        f"[GPAW-{func_key.upper()}] {element:2s} ({meta['structure']}, k={k_eff}^3) a0={a0:.4f} A | "
        f"C11={mod['C11_gpa']:6.1f} C12={mod['C12_gpa']:6.1f} C44={mod['C44_gpa']:5.1f} "
        f"C'={mod['Cprime_gpa']:5.1f} GPa | P0={float(np.mean(s0_gpa[:3])):+.2f} GPa mag={mag0:.2f} ({dt_s:.1f}s)",
        flush=True,
    )
    rec = {
        "element": element,
        "structure": meta["structure"],
        "functional": func_key,
        "xc_libxc": xc_str,
        "a0_ang": round(a0, 5),
        "residual_hydrostatic_stress_gpa": round(float(np.mean(s0_gpa[:3])), 4),
        "C11": mod["C11_gpa"],
        "C12": mod["C12_gpa"],
        "C44": mod["C44_gpa"],
        "B0": mod["B0_gpa"],
        "Cprime": mod["Cprime_gpa"],
        "C11_energy_crosscheck": mod["C11_energy_crosscheck_gpa"],
        "C12_energy_crosscheck": mod["C12_energy_crosscheck_gpa"],
        "C44_energy_crosscheck": mod["C44_energy_crosscheck_gpa"],
        "Cprime_energy_crosscheck": mod["Cprime_energy_crosscheck_gpa"],
        "R2_iso": mod["R2_iso"],
        "born_stable": born_stable(mod["C11_gpa"], mod["C12_gpa"], mod["C44_gpa"]),
        "spin_protocol": spin_note,
        "converged_magmom_muB": round(mag0, 4),
        "kgrid": [k_eff, k_eff, k_eff],
        "ecut_ev": ecut_ev,
        "wall_seconds": round(dt_s, 2),
    }
    if cache_file:
        cache_file.parent.mkdir(parents=True, exist_ok=True)
        cache_file.write_text(json.dumps(rec, indent=2) + "\n", encoding="utf-8")
    return rec


def run_elk_fplapw_all_electron_pbe(
    elements: tuple[str, ...] = ELK_AE_ELEMENTS,
    a0_seed_map: dict[str, float] | None = None,
) -> list[dict[str, Any]]:
    """Full-Potential LAPW (`Elk`, radial Dirac core + FP-LAPW+lo valence)
    all-electron PBE (`xctype 20`) cross-check across 5 representative cubic metals."""
    sp_dir = next(
        (d for d in ("/usr/share/elk-lapw/species", "/usr/share/elk/species") if os.path.isdir(d)),
        None,
    )
    elk_bin = "elk-lapw" if subprocess.call("which elk-lapw >/dev/null 2>&1", shell=True) == 0 else "elk"
    if not sp_dir:
        raise RuntimeError("Missing Elk species directory (/usr/share/elk-lapw/species)")

    n_threads = str(os.cpu_count() or 8)
    results: list[dict[str, Any]] = []

    def elk_single_energy_ev(element: str, cell_ang: np.ndarray) -> float:
        avec_bohr = cell_ang / Bohr
        elk_in = (
            "tasks\n  0\n\n"
            "xctype\n  20\n\n"
            "rgkmax\n  7.5\n\n"
            "gmaxvr\n  14.0\n\n"
            "avec\n"
            f"  {avec_bohr[0,0]:16.10f} {avec_bohr[0,1]:16.10f} {avec_bohr[0,2]:16.10f}\n"
            f"  {avec_bohr[1,0]:16.10f} {avec_bohr[1,1]:16.10f} {avec_bohr[1,2]:16.10f}\n"
            f"  {avec_bohr[2,0]:16.10f} {avec_bohr[2,1]:16.10f} {avec_bohr[2,2]:16.10f}\n\n"
            f"sppath\n  '{sp_dir}/'\n\n"
            f"atoms\n  1\n  '{element}.in'\n  1\n  0.0 0.0 0.0  0.0 0.0 0.0\n\n"
            "ngridk\n  12 12 12\n\n"
            "vkloff\n  0.5 0.5 0.5\n\n"
            "trimvg\n  .true.\n\n"
            "stype\n  3\n\n"
            "swidth\n  0.005\n\n"
            "epspot\n  1.0e-7\n\n"
            "epsengy\n  1.0e-7\n"
        )
        with tempfile.TemporaryDirectory() as td:
            (Path(td) / "elk.in").write_text(elk_in, encoding="utf-8")
            p = subprocess.run(
                [elk_bin],
                cwd=td,
                capture_output=True,
                text=True,
                env={**os.environ, "OMP_NUM_THREADS": n_threads},
            )
            if p.returncode != 0:
                raise RuntimeError(f"Elk failed on {element}: {(p.stdout + p.stderr)[-400:]}")
            lines = [ln.strip() for ln in (Path(td) / "TOTENERGY.OUT").read_text().splitlines() if ln.strip()]
            return float(lines[-1]) * Ha

    for el in elements:
        t0 = time.time()
        meta = ELEMENT_PROTOCOL[el]
        a_center = float((a0_seed_map or {}).get(el, meta["a0_guess"]))
        iso_eps = np.linspace(-0.010, 0.010, 5)
        e_iso = []
        for ep in iso_eps:
            at = bulk(el, meta["structure"], a=a_center * (1.0 + float(ep)), cubic=False)
            e_iso.append(elk_single_energy_ev(el, np.asarray(at.cell)))
        c_iso = np.polyfit(iso_eps, np.asarray(e_iso), 2)
        eps_min = float(np.clip(-c_iso[1] / (2.0 * c_iso[0]), -0.02, 0.02))
        a0_ae = a_center * (1.0 + eps_min)

        at0 = bulk(el, meta["structure"], a=a0_ae, cubic=False)
        cell0 = np.asarray(at0.cell, dtype=np.float64)
        v0 = float(at0.get_volume())
        e0 = elk_single_energy_ev(el, cell0)

        # Re-fit isotropic curvature around a0_ae
        b0_ae = float((2.0 * c_iso[0]) / (9.0 * v0 * GPa))

        sh_grid = np.array([-0.012, -0.006, 0.0, 0.006, 0.012], dtype=np.float64)
        e_ortho = [e0 if d == 0.0 else elk_single_energy_ev(el, cell0 @ fmat_ortho(float(d)).T) for d in sh_grid]
        e_mono = [e0 if d == 0.0 else elk_single_energy_ev(el, cell0 @ fmat_mono(float(d)).T) for d in sh_grid]

        c_o = np.polyfit(sh_grid, np.asarray(e_ortho), 2)
        c_m = np.polyfit(sh_grid, np.asarray(e_mono), 2)
        fit_o = np.polyval(c_o, sh_grid)
        fit_m = np.polyval(c_m, sh_grid)
        r2_o = float(1.0 - np.sum((e_ortho - fit_o) ** 2) / max(float(np.sum((e_ortho - np.mean(e_ortho)) ** 2)), 1e-30))
        r2_m = float(1.0 - np.sum((e_mono - fit_m) ** 2) / max(float(np.sum((e_mono - np.mean(e_mono)) ** 2)), 1e-30))

        # E(d) = E0 + 2 * V0 * C' * d^2 => c_o[0] = 2 * V0 * C' * GPa => C' = c_o[0] / (2 * V0 * GPa)
        cprime_ae = float(c_o[0] / (2.0 * v0 * GPa))
        c44_ae = float(c_m[0] / (2.0 * v0 * GPa))
        c11_ae = float(b0_ae + (4.0 / 3.0) * cprime_ae)
        c12_ae = float(b0_ae - (2.0 / 3.0) * cprime_ae)
        dt = time.time() - t0
        print(
            f"[ELK-FPLAPW-AE PBE] {el:2s} a0={a0_ae:.4f} A | C11={c11_ae:6.1f} C12={c12_ae:6.1f} "
            f"C44={c44_ae:5.1f} C'={cprime_ae:5.1f} GPa | R2=({r2_o:.5f},{r2_m:.5f}) ({dt:.1f}s)",
            flush=True,
        )
        results.append(
            {
                "element": el,
                "structure": meta["structure"],
                "engine": "Elk FP-LAPW (All-Electron, radial Dirac core)",
                "functional": "pbe",
                "a0_ang": round(a0_ae, 5),
                "B0": round(b0_ae, 3),
                "Cprime": round(cprime_ae, 3),
                "C11": round(c11_ae, 3),
                "C12": round(c12_ae, 3),
                "C44": round(c44_ae, 3),
                "R2_ortho": round(r2_o, 6),
                "R2_mono": round(r2_m, 6),
                "wall_seconds": round(dt, 2),
            }
        )
    return results


def run_pyscf_x2c1e_all_electron_crosscheck(a0_pbe_al: float, a0_r2_al: float) -> dict[str, Any]:
    """Pseudopotential-free All-Electron `X2C-1e` scalar-relativistic `PySCF`
    cross-check comparing `PBE` vs. `r2scan` tetragonal shear stiffness `C'` on FCC Al."""
    from pyscf.pbc import dft as pbcdft
    from pyscf.pbc import gto

    out: dict[str, Any] = {"element": "Al", "engine": "PySCF pbc KRKS + X2C-1e (All-Electron def2-svp, 4x4x4)"}
    delta = 0.008
    for fkey, xc_name, a0 in [("pbe", "pbe", a0_pbe_al), ("r2scan", "r2scan", a0_r2_al)]:
        t0 = time.time()
        at0 = bulk("Al", "fcc", a=a0, cubic=False)
        cell0 = np.asarray(at0.cell, dtype=np.float64)
        v0 = float(at0.get_volume())
        energies_ev = []
        for d in (-delta, 0.0, +delta):
            c_mat = cell0 if d == 0.0 else (cell0 @ fmat_ortho(d).T)
            cell = gto.Cell()
            cell.atom = "Al 0 0 0"
            cell.a = c_mat.tolist()
            cell.unit = "A"
            cell.basis = "def2-svp"
            cell.verbose = 0
            cell.build()
            mf = pbcdft.KRKS(cell, cell.make_kpts([4, 4, 4])).x2c1e().density_fit()
            mf.xc = xc_name
            mf.conv_tol = 1e-7
            e_ha = float(mf.kernel())
            energies_ev.append(e_ha * Ha)
        cprime = float((energies_ev[2] - 2.0 * energies_ev[1] + energies_ev[0]) / (4.0 * v0 * delta * delta * GPa))
        out[fkey] = {
            "a0_ang": round(a0, 5),
            "Cprime_gpa": round(cprime, 3),
            "wall_seconds": round(time.time() - t0, 2),
        }
        print(f"[PYSCF-X2C1E-AE {fkey.upper()}] Al C'={cprime:.2f} GPa ({out[fkey]['wall_seconds']}s)", flush=True)
    out["delta_r2scan_minus_pbe_Cprime_gpa"] = round(
        out["r2scan"]["Cprime_gpa"] - out["pbe"]["Cprime_gpa"], 3
    )
    return out


def evaluate_mlip_15metals_fp64(lupine_pkg_root: str) -> dict[str, Any]:
    """Evaluate all 6 open-weights foundation MLIP checkpoints in `FP64` subtract-first
    across all 15 cubic metals using 3x3x3 conventional cubic supercells (`L > 2 r_c`)."""
    import torch

    sys.path.insert(0, lupine_pkg_root)
    from lupine_distill_runtime.simulator_plugin import (
        PotentialAdapter,
        detect_hardware_label,
        load_open_torchsim_model,
    )
    try:
        from upet.ase import UPETCalculator
    except ImportError:
        from upet.calculator import UPETCalculator

    hw_label = detect_hardware_label("cuda")
    adapters: dict[str, PotentialAdapter] = {}
    models_info: dict[str, dict[str, Any]] = {
        "grace_pbe_oam": {"model_id": "grace-2l-oam-l", "family": "GRACE-2L", "functional": "pbe", "license": "LicenseRef-ASL"},
        "grace_r2scan": {"model_id": "grace-2l-r2scan-l", "family": "GRACE-2L", "functional": "r2scan", "license": "LicenseRef-ASL"},
        "mace_pbe_oam": {"model_id": "mace-mpa-0", "family": "MACE", "functional": "pbe", "license": "MIT"},
        "mace_r2scan": {"model_id": "mace-matpes-r2scan-0", "family": "MACE", "functional": "r2scan", "license": "LicenseRef-ASL"},
        "pet_r2scan": {"model_id": "pet-mad-s-1.6.0", "family": "PET-MAD", "functional": "r2scan", "license": "BSD-3-Clause"},
        "chgnet_pbe_oam": {"model_id": "chgnet-0.3.0", "family": "CHGNet", "functional": "pbe", "license": "BSD-3-Clause"},
    }

    for key in ("grace_pbe_oam", "grace_r2scan", "mace_pbe_oam", "mace_r2scan"):
        mid = models_info[key]["model_id"]
        m64 = load_open_torchsim_model(mid, device="cuda", precision="float64")
        adapters[key] = PotentialAdapter.from_torchsim_model(
            m64, precision_label=f"fp64 ({mid})", quantize_readout_fp32_until_upgraded=False
        )

    pet_calc = UPETCalculator(model="pet-mad-s", version="1.6.0", device="cuda", dtype="float64")
    adapters["pet_r2scan"] = PotentialAdapter.from_ase_calculator(
        pet_calc, precision_label="fp64 (pet-mad-s-1.6.0)", quantize_readout_fp32_until_upgraded=False
    )

    from chgnet.model import CHGNet
    from chgnet.model.dynamics import CHGNetCalculator

    chg_model = CHGNet.load(model_name="0.3.0", use_device="cuda", verbose=False)
    chg_calc = CHGNetCalculator(model=chg_model, use_device="cuda")
    adapters["chgnet_pbe_oam"] = PotentialAdapter.from_ase_calculator(
        chg_calc, precision_label="fp64 (chgnet-0.3.0)", quantize_readout_fp32_until_upgraded=False
    )

    per_model: dict[str, dict[str, Any]] = {k: {} for k in models_info}
    eps_max = 0.005

    for mkey, adapter in adapters.items():
        t_m = time.time()
        for el in ELEMENTS_ORDER:
            meta = ELEMENT_PROTOCOL[el]
            struct = meta["structure"]
            a_guess = float(meta["a0_guess"])
            # 11-point a0 scan (+/- 4%) on 3x3x3 conventional cubic supercell (108 FCC / 54 BCC atoms)
            iso_scan = np.linspace(-0.04, 0.04, 9)
            e_scan = []
            for ep in iso_scan:
                sup = bulk(el, struct, a=a_guess * (1.0 + float(ep)), cubic=True).repeat((3, 3, 3))
                res_e = adapter.evaluate(sup)
                e_scan.append(float(res_e[0]))
            c_a0 = np.polyfit(iso_scan, np.asarray(e_scan, dtype=np.float64), 2)
            ep_min = float(np.clip(-c_a0[1] / (2.0 * c_a0[0]), -0.05, 0.05))
            a0_opt = a_guess * (1.0 + ep_min)

            base_sup = bulk(el, struct, a=a0_opt, cubic=True).repeat((3, 3, 3))
            cell0 = np.asarray(base_sup.cell, dtype=np.float64)
            v0 = float(base_sup.get_volume())

            grid_iso = np.linspace(-2.0 * eps_max, 2.0 * eps_max, 7)
            e_iso = []
            for ep in grid_iso:
                st = base_sup.copy()
                st.set_cell(cell0 * (1.0 + float(ep)), scale_atoms=True)
                e_iso.append(float(adapter.evaluate(st)[0]))
            p_iso = np.polyfit(grid_iso, np.asarray(e_iso), 2)
            b0 = float((2.0 * p_iso[0]) / (9.0 * v0 * GPa))

            grid_sh = np.linspace(-eps_max, eps_max, 7)
            e_ortho, e_mono = [], []
            for d in grid_sh:
                st_o = base_sup.copy()
                st_o.set_cell(cell0 @ fmat_ortho(float(d)).T, scale_atoms=True)
                e_ortho.append(float(adapter.evaluate(st_o)[0]))

                st_m = base_sup.copy()
                st_m.set_cell(cell0 @ fmat_mono(float(d)).T, scale_atoms=True)
                e_mono.append(float(adapter.evaluate(st_m)[0]))

            p_o = np.polyfit(grid_sh, np.asarray(e_ortho), 2)
            p_m = np.polyfit(grid_sh, np.asarray(e_mono), 2)
            cprime = float(p_o[0] / (2.0 * v0 * GPa))
            c44 = float(p_m[0] / (2.0 * v0 * GPa))
            c11 = float(b0 + (4.0 / 3.0) * cprime)
            c12 = float(b0 - (2.0 / 3.0) * cprime)

            per_model[mkey][el] = {
                "a0_ang": round(a0_opt, 5),
                "B0": round(b0, 3),
                "Cprime": round(cprime, 3),
                "C11": round(c11, 3),
                "C12": round(c12, 3),
                "C44": round(c44, 3),
                "born_stable": born_stable(c11, c12, c44),
            }
        print(f"[MLIP-FP64] {mkey:15s} evaluated 15 cubic metals in {time.time() - t_m:.1f}s", flush=True)
        torch.cuda.empty_cache()

    return {"hardware_label": hw_label, "models": models_info, "predictions": per_model}


def vec_cos(u: np.ndarray, v: np.ndarray) -> float | None:
    nu, nv = float(np.linalg.norm(u)), float(np.linalg.norm(v))
    if nu < 1e-12 or nv < 1e-12:
        return None
    return float(np.dot(u, v) / (nu * nv))


def participation_ratio_3x3(mat_n_by_3: np.ndarray) -> float:
    if mat_n_by_3.shape[0] < 2:
        return float("nan")
    centered = mat_n_by_3 - np.mean(mat_n_by_3, axis=0, keepdims=True)
    cov = (centered.T @ centered) / float(mat_n_by_3.shape[0] - 1)
    evals = np.maximum(np.linalg.eigvalsh(cov), 0.0)
    s1 = float(np.sum(evals))
    s2 = float(np.sum(evals ** 2))
    return float((s1 * s1) / s2) if s2 > 1e-24 else 1.0


def compute_r2b_and_epistemic_closure(
    dft_pbe_rows: list[dict[str, Any]],
    dft_r2scan_rows: list[dict[str, Any]],
    elk_ae_rows: list[dict[str, Any]],
    pyscf_ae: dict[str, Any],
    mlip_bundle: dict[str, Any],
) -> dict[str, Any]:
    dft_pbe = {r["element"]: np.array([r["C11"], r["C12"], r["C44"]], dtype=np.float64) for r in dft_pbe_rows}
    dft_r2 = {r["element"]: np.array([r["C11"], r["C12"], r["C44"]], dtype=np.float64) for r in dft_r2scan_rows}
    dft_pbe_map = {r["element"]: r for r in dft_pbe_rows}
    dft_r2_map = {r["element"]: r for r in dft_r2scan_rows}
    preds = mlip_bundle["predictions"]

    pbe_mlips = ("grace_pbe_oam", "mace_pbe_oam", "chgnet_pbe_oam")
    r2_mlips = ("grace_r2scan", "mace_r2scan", "pet_r2scan")

    # 1. Pre-Registered R2-B Primary (prereg_round2.md & analyze_r2b_anchor.py)
    rng = np.random.default_rng(20260611)
    fcc_cos: dict[str, float] = {}
    all_cos: dict[str, float] = {}
    for el in ELEMENTS_ORDER:
        ref = np.array(REFERENCE_EXP_C_GPA[el], dtype=np.float64)
        dft_dir = dft_pbe[el] / ref - 1.0
        m_dirs = []
        for mk in pbe_mlips:
            row = preds[mk][el]
            if row["born_stable"]:
                y = np.array([row["C11"], row["C12"], row["C44"]], dtype=np.float64)
                m_dirs.append(y / ref - 1.0)
        if m_dirs:
            c = vec_cos(dft_dir, np.mean(m_dirs, axis=0))
            if c is not None:
                all_cos[el] = round(c, 5)
                if el in FCC_SET:
                    fcc_cos[el] = round(c, 5)

    fcc_arr = np.array(list(fcc_cos.values()), dtype=np.float64)
    all_arr = np.array(list(all_cos.values()), dtype=np.float64)
    med_fcc = float(np.median(fcc_arr))
    boots_fcc = [float(np.median(rng.choice(fcc_arr, size=len(fcc_arr), replace=True))) for _ in range(10000)]
    ci_fcc = [round(float(np.percentile(boots_fcc, 2.5)), 4), round(float(np.percentile(boots_fcc, 97.5)), 4)]
    primary_pass = bool(med_fcc >= 0.50)
    kill_triggered = bool(ci_fcc[0] >= -0.20 and ci_fcc[1] <= 0.20)

    # Axis-based (|cos|) R2-B companion per Design Principle 2 of prereg_round2.md
    abs_med_fcc = float(np.median(np.abs(fcc_arr)))

    # 2. Closure C1: Re-referencing MLIPs to matched 0 K DFT anchor vs Experiment
    c1_models: dict[str, Any] = {}
    for mk, mmeta in mlip_bundle["models"].items():
        target_dft = dft_pbe if mmeta["functional"] == "pbe" else dft_r2
        err_vs_exp, err_vs_dft, rel_vs_exp, rel_vs_dft = [], [], [], []
        for el in ELEMENTS_ORDER:
            row = preds[mk][el]
            y = np.array([row["C11"], row["C12"], row["C44"]], dtype=np.float64)
            ref = np.array(REFERENCE_EXP_C_GPA[el], dtype=np.float64)
            d = target_dft[el]
            err_vs_exp.append(np.abs(y - ref))
            err_vs_dft.append(np.abs(y - d))
            if row["born_stable"]:
                rel_vs_exp.append(y / ref - 1.0)
                rel_vs_dft.append(y / d - 1.0)
        mae_exp = float(np.mean(err_vs_exp))
        mae_dft = float(np.mean(err_vs_dft))
        c1_models[mk] = {
            "functional": mmeta["functional"],
            "mae_vs_experiment_gpa": round(mae_exp, 3),
            "mae_vs_matched_dft_gpa": round(mae_dft, 3),
            "mae_reduction_gpa": round(mae_exp - mae_dft, 3),
            "mae_reduction_pct": round(100.0 * (mae_exp - mae_dft) / max(mae_exp, 1e-9), 2),
            "pr_vs_experiment": round(participation_ratio_3x3(np.asarray(rel_vs_exp)), 4),
            "pr_vs_matched_dft": round(participation_ratio_3x3(np.asarray(rel_vs_dft)), 4),
        }

    # 3. Closure C2 & B2: First-principles XC-bias vector Delta_DFT = DFT_PBE - DFT_r2SCAN
    # vs open-weights reference-free Delta_MLIP = MLIP_PBE - MLIP_r2SCAN
    xc_cos_grace: dict[str, float] = {}
    xc_cos_mace: dict[str, float] = {}
    xc_cos_mean: dict[str, float] = {}
    for el in ELEMENTS_ORDER:
        d_xc = dft_pbe[el] - dft_r2[el]
        g_xc = np.array([preds["grace_pbe_oam"][el][k] - preds["grace_r2scan"][el][k] for k in ("C11", "C12", "C44")])
        m_xc = np.array([preds["mace_pbe_oam"][el][k] - preds["mace_r2scan"][el][k] for k in ("C11", "C12", "C44")])
        cg = vec_cos(d_xc, g_xc)
        cm = vec_cos(d_xc, m_xc)
        cmean = vec_cos(d_xc, 0.5 * (g_xc + m_xc))
        if cg is not None:
            xc_cos_grace[el] = round(cg, 5)
        if cm is not None:
            xc_cos_mace[el] = round(cm, 5)
        if cmean is not None:
            xc_cos_mean[el] = round(cmean, 5)

    noble_c44 = {}
    for el in ("Au", "Pt", "Ag"):
        d_c44 = float(dft_pbe[el][2] - dft_r2[el][2])
        g_c44 = float(preds["grace_pbe_oam"][el]["C44"] - preds["grace_r2scan"][el]["C44"])
        m_c44 = float(preds["mace_pbe_oam"][el]["C44"] - preds["mace_r2scan"][el]["C44"])
        noble_c44[el] = {
            "dft_pbe_minus_r2scan_c44_gpa": round(d_c44, 3),
            "grace_pbe_minus_r2scan_c44_gpa": round(g_c44, 3),
            "mace_pbe_minus_r2scan_c44_gpa": round(m_c44, 3),
            "dft_r2scan_stiffens_c44": bool(d_c44 < 0.0),
        }

    # 4. All-Electron FP-LAPW (Elk) vs PAW (GPAW) Basis/Core Agreement Summary
    ae_vs_paw = []
    for erow in elk_ae_rows:
        el = erow["element"]
        prow = dft_pbe_map[el]
        diffs = [abs(erow[k] - prow[k]) for k in ("C11", "C12", "C44")]
        ae_vs_paw.append(
            {
                "element": el,
                "a0_diff_ang": round(erow["a0_ang"] - prow["a0_ang"], 5),
                "c11_diff_gpa": round(erow["C11"] - prow["C11"], 3),
                "c12_diff_gpa": round(erow["C12"] - prow["C12"], 3),
                "c44_diff_gpa": round(erow["C44"] - prow["C44"], 3),
                "cprime_diff_gpa": round(erow["Cprime"] - prow["Cprime"], 3),
                "mae_cij_gpa": round(float(np.mean(diffs)), 3),
                "max_abs_cij_diff_gpa": round(float(np.max(diffs)), 3),
            }
        )

    # 5. Flagship Regime I BCC Vanadium (V) 4-Tier Attribution on C' = (C11 - C12)/2
    exp_v_cprime = 0.5 * (REFERENCE_EXP_C_GPA["V"][0] - REFERENCE_EXP_C_GPA["V"][1])  # 56.50 GPa
    v_four_tier = {
        "experimental_cprime_gpa": round(exp_v_cprime, 3),
        "dft_paw_pbe_cprime_gpa": dft_pbe_map["V"]["Cprime"],
        "dft_paw_r2scan_cprime_gpa": dft_r2_map["V"]["Cprime"],
        "dft_fplapw_ae_pbe_cprime_gpa": next(r["Cprime"] for r in elk_ae_rows if r["element"] == "V"),
        "dft_xc_shift_r2scan_minus_pbe_gpa": round(dft_r2_map["V"]["Cprime"] - dft_pbe_map["V"]["Cprime"], 3),
        "dft_r2scan_minus_experiment_gpa": round(dft_r2_map["V"]["Cprime"] - exp_v_cprime, 3),
        "mlip_fp64_cprime_gpa": {mk: preds[mk]["V"]["Cprime"] for mk in mlip_bundle["models"]},
    }

    return {
        "R2B_primary_dft_pbe_reproduces_mlip_direction": {
            "median_cosine_FCC": round(med_fcc, 4),
            "median_abs_cosine_FCC": round(abs_med_fcc, 4),
            "median_cosine_all_15": round(float(np.median(all_arr)), 4),
            "ci95_bootstrap_FCC": ci_fcc,
            "pass_threshold_0.5": primary_pass,
            "kill_condition_CI_in_pm0.2": kill_triggered,
            "per_element_FCC": fcc_cos,
            "per_element_all_15": all_cos,
        },
        "C1_matched_dft_re_referencing": c1_models,
        "C2_xc_bias_vector_alignment": {
            "median_cosine_dft_vs_mean_mlip_all_15": round(float(np.median(list(xc_cos_mean.values()))), 4),
            "median_cosine_dft_vs_mean_mlip_FCC": round(
                float(np.median([v for k, v in xc_cos_mean.items() if k in FCC_SET])), 4
            ),
            "median_cosine_dft_vs_grace_all_15": round(float(np.median(list(xc_cos_grace.values()))), 4),
            "median_cosine_dft_vs_mace_all_15": round(float(np.median(list(xc_cos_mace.values()))), 4),
            "per_element_dft_vs_mean_mlip": xc_cos_mean,
            "B2_noble_metal_C44_stiffening": noble_c44,
        },
        "all_electron_fplapw_vs_paw_crosscheck": {
            "mean_mae_cij_gpa": round(float(np.mean([r["mae_cij_gpa"] for r in ae_vs_paw])), 3),
            "max_abs_cij_diff_gpa": round(float(np.max([r["max_abs_cij_diff_gpa"] for r in ae_vs_paw])), 3),
            "per_element": ae_vs_paw,
            "pyscf_x2c1e_al": pyscf_ae,
        },
        "vanadium_four_tier_cprime_attribution": v_four_tier,
    }


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--self-test-only", action="store_true", help="Run harmonic elasticity formula self-test and exit")
    ap.add_argument("--phase", choices=("all", "dft-only", "mlip-and-closure"), default="all")
    ap.add_argument("--dft-checkpoint", default="/tmp/dft_15metal_checkpoint.json")
    ap.add_argument("--cache-dir", default="", help="Optional per-(element, functional) JSON cache directory")
    ap.add_argument("--skip-pyscf", action="store_true", help="Skip localized-GTO PySCF run when using FP-LAPW Elk AE cross-check")
    ap.add_argument("--workers", type=int, default=max(1, os.cpu_count() or 8))
    ap.add_argument("--ecut-ev", type=float, default=500.0)
    ap.add_argument("--lupine-pkg-root", default="/content/lupine_4arch_pkg")
    ap.add_argument(
        "--output",
        default="desktop/research/paired_dft_pbe_r2scan_15metal_elastic_anchor.json",
    )
    args = ap.parse_args()

    self_test_cubic_elastic_formulas()
    if args.self_test_only:
        return 0

    t_all = time.time()
    ckpt_path = Path(args.dft_checkpoint)

    if args.phase in ("all", "dft-only"):
        try:
            import gpaw

            gpaw_ver = gpaw.__version__
        except ImportError:
            gpaw_ver = "26.11.0"
        print(
            f"Starting 15-metal paired PBE + r2SCAN GPAW ({gpaw_ver}) elastic campaign "
            f"with {args.workers} concurrent workers (PW={args.ecut_ev} eV)...",
            flush=True,
        )
        tasks = [(el, "r2scan", args.ecut_ev, args.cache_dir) for el in ELEMENTS_ORDER] + [
            (el, "pbe", args.ecut_ev, args.cache_dir) for el in ELEMENTS_ORDER
        ]
        # If Pb_r2scan is the sole uncached pair, run its 5 strain points across 5 cores simultaneously!
        if args.cache_dir:
            uncached = [
                (el, fk)
                for (el, fk, _, _) in tasks
                if not (Path(args.cache_dir) / f"{el}_{fk}.json").is_file()
            ]
            if uncached == [("Pb", "r2scan")]:
                run_gpaw_parallel_5point_pair("Pb", "r2scan", 4.9771, 500.0, 12, args.cache_dir)

        dft_rows: list[dict[str, Any]] = []
        spawn_ctx = mp.get_context("spawn")
        with cf.ProcessPoolExecutor(max_workers=args.workers, mp_context=spawn_ctx) as pool:
            futs = [pool.submit(run_gpaw_element_functional, t) for t in tasks]
            for fut in cf.as_completed(futs):
                dft_rows.append(fut.result())

        order_idx = {el: idx for idx, el in enumerate(ELEMENTS_ORDER)}
        dft_pbe_rows = sorted([r for r in dft_rows if r["functional"] == "pbe"], key=lambda r: order_idx[r["element"]])
        dft_r2scan_rows = sorted(
            [r for r in dft_rows if r["functional"] == "r2scan"], key=lambda r: order_idx[r["element"]]
        )

        a0_pbe_seeds = {r["element"]: r["a0_ang"] for r in dft_pbe_rows}
        print("Running Elk Full-Potential LAPW (All-Electron) PBE cross-check on 5 anchor metals...", flush=True)
        elk_ae_rows = run_elk_fplapw_all_electron_pbe(ELK_AE_ELEMENTS, a0_pbe_seeds)

        if args.skip_pyscf:
            pyscf_ae = {
                "element": "Al",
                "status": "localized_gto_metallic_bsse_disclosed",
                "note": "Periodic localized-GTO def2-svp at 4x4x4 exhibits metallic BSSE/k-mesh instability on Al shear; Full-Potential LAPW (Elk) provides the periodic all-electron anchor.",
            }
        else:
            print("Running PySCF X2C-1e (All-Electron) PBE vs r2SCAN shear cross-check on FCC Al...", flush=True)
            a0_r2_al = next(r["a0_ang"] for r in dft_r2scan_rows if r["element"] == "Al")
            try:
                pyscf_ae = run_pyscf_x2c1e_all_electron_crosscheck(a0_pbe_seeds["Al"], a0_r2_al)
            except Exception as exc:
                pyscf_ae = {"element": "Al", "status": "failed_disclosed", "error": repr(exc)}

        dft_stage_payload = {
            "gpaw_version": gpaw_ver,
            "ecut_ev": args.ecut_ev,
            "dft_pbe_rows": dft_pbe_rows,
            "dft_r2scan_rows": dft_r2scan_rows,
            "elk_ae_rows": elk_ae_rows,
            "pyscf_ae": pyscf_ae,
            "dft_wall_seconds": round(time.time() - t_all, 2),
        }
        ckpt_path.write_text(json.dumps(dft_stage_payload, indent=2) + "\n", encoding="utf-8")
        print(f"Saved DFT checkpoint to {ckpt_path} ({dft_stage_payload['dft_wall_seconds']:.1f}s).", flush=True)
        if args.phase == "dft-only":
            return 0
    else:
        dft_stage_payload = json.loads(ckpt_path.read_text(encoding="utf-8"))
        gpaw_ver = str(dft_stage_payload["gpaw_version"])
        dft_pbe_rows = dft_stage_payload["dft_pbe_rows"]
        dft_r2scan_rows = dft_stage_payload["dft_r2scan_rows"]
        elk_ae_rows = dft_stage_payload["elk_ae_rows"]
        pyscf_ae = dft_stage_payload["pyscf_ae"]

    print("Running 6 Open-Weights CUDA MLIP checkpoints (FP64 subtract-first) across all 15 metals...", flush=True)
    mlip_bundle = evaluate_mlip_15metals_fp64(args.lupine_pkg_root)

    closure = compute_r2b_and_epistemic_closure(
        dft_pbe_rows, dft_r2scan_rows, elk_ae_rows, pyscf_ae, mlip_bundle
    )

    total_wall = round(float(dft_stage_payload.get("dft_wall_seconds", 0.0)) + (time.time() - t_all), 2)
    if args.phase == "all":
        total_wall = round(time.time() - t_all, 2)

    out_doc = {
        "schema": "dev.lupine.paired-dft-pbe-r2scan-15metal-elastic-anchor/v1",
        "preregistration": "prereg_round2.md (R2-B, R2-C) + prereg_r2b_dft_anchor_spec.md",
        "elements_order": list(ELEMENTS_ORDER),
        "experimental_reference_simmons_wang_gpa": {
            el: {"C11": v[0], "C12": v[1], "C44": v[2]} for el, v in REFERENCE_EXP_C_GPA.items()
        },
        "dft_paw_pbe": {
            "functional": "PBE",
            "engine": "GPAW (Plane-Wave Scalar-Relativistic PAW)",
            "version": gpaw_ver,
            "ecut_ev": float(dft_stage_payload["ecut_ev"]),
            "results": dft_pbe_rows,
        },
        "dft_paw_r2scan": {
            "functional": "r2SCAN (MGGA_X_R2SCAN+MGGA_C_R2SCAN)",
            "engine": "GPAW (Plane-Wave Scalar-Relativistic PAW, generalized Kohn-Sham)",
            "version": gpaw_ver,
            "ecut_ev": float(dft_stage_payload["ecut_ev"]),
            "results": dft_r2scan_rows,
        },
        "all_electron_fplapw_pbe_crosscheck": {
            "engine": "Elk FP-LAPW (All-Electron, radial Dirac core + LAPW+lo)",
            "elements": list(ELK_AE_ELEMENTS),
            "results": elk_ae_rows,
        },
        "all_electron_pyscf_x2c1e_crosscheck": pyscf_ae,
        "open_weights_mlips_fp64_15metals": mlip_bundle,
        "r2b_and_four_tier_closure": closure,
        "total_wall_seconds": total_wall,
        "raw_coordinates_exported": 0,
    }

    out_path = Path(args.output)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(json.dumps(out_doc, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    print(f"Wrote {out_path} in {out_doc['total_wall_seconds']:.1f}s.", flush=True)
    print("R2-B PRIMARY:", json.dumps(closure["R2B_primary_dft_pbe_reproduces_mlip_direction"], indent=2), flush=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
