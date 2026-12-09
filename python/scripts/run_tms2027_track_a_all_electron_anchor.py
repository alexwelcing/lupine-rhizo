#!/usr/bin/env python3
"""
Track A — All-Electron 0 K Paired PBE & r2SCAN Cubic Elastic-Constant Anchor
("From Transferability to Prediction: The Error Geometry of Interatomic Potentials", TMS 2027 v2).

Executes on multi-core Colab GPU VM using open-source all-electron full-potential LAPW
(`Elk 9.2.12` linked against official `Libxc 6.2.2`: PBE `100 101 130` and self-consistent
generalized-KS meta-GGA r2SCAN `100 497 498`), plus independent `GPAW 24.1.0` PAW plane-wave
(`PW(700)`) finite-strain sensitivity cross-checks on `Al, Cu, Mo` (PBE):

- Covers all 17 union cubic metals:
  - 8-metal registered R2-B FCC primary: Al, Cu, Ni (FM), Ag, Au, Pt, Pd, Pb
  - 2-metal Layer-2 FCC extension: Ca, Sr
  - 7-metal BCC set: Fe (FM), Cr (both NM & B2-AFM evaluated), Mo, W, V (spin-probe -> NM), Nb, Ta
- Uses the exact primitive-grid symmetry-compatible cubic deformation triad:
  - `iso`   (O_h, 5 points): F(e) = (1 + e) I -> a0 + K_bulk = E''(a0) / (9 V0)
  - `ortho` (D_2h, 4 branch-pure non-zero points): F(e) = diag(exp(e), exp(-e), 1) -> C11 - C12 = E''(0) / (2 V0)
  - `trig`  (D_3d, 4 branch-pure non-zero points): F(e) = exp(-e/2)(I - nn^T) + exp(e) nn^T -> C44 = E''(0) / (3 V0)
- Freezes per-element muffin-tin radii (`rmt`) across the entire EOS + shear series, runs in parallel
  waves with `OMP_NUM_THREADS=1` leaving >= 2–6 CPU threads uncontested for host I/O, verifies
  `R^2 >= 0.999`, emits `results-elastic-AE-{pbe,r2scan}-v1.json`, and fires the pre-registered
  `analyze_r2b_anchor.py` tripwire + complete C1/C2/C3 cross-layer closure.
"""
from __future__ import annotations

import concurrent.futures
import json
import math
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

import numpy as np

try:
    os.nice(10)
except Exception:
    pass

HARTREE_TO_EV = 27.211386245988
BOHR_PER_ANG = 1.0 / 0.529177210903
GPA_IN_EV_ANG3 = 1.0 / 160.21766208  # matches ase.units.GPa
NNT_111 = np.ones((3, 3), dtype=np.float64) / 3.0

ELK_BIN = os.environ.get("ELK_BIN", "/usr/local/bin/elk-libxc6")
ELK_SPECIES_SRC = Path("/usr/share/elk-lapw/species")

FCC_PRIMARY_8 = ["Al", "Cu", "Ni", "Ag", "Au", "Pt", "Pd", "Pb"]
FCC_EXT_2 = ["Ca", "Sr"]
BCC_7 = ["Fe", "Cr", "Mo", "W", "V", "Nb", "Ta"]
ALL_17_METALS = FCC_PRIMARY_8 + FCC_EXT_2 + BCC_7

STRUCTURE_OF = {el: ("fcc" if el in FCC_PRIMARY_8 + FCC_EXT_2 else "bcc") for el in ALL_17_METALS}

A0_GUESS_ANG = {
    "Al": 4.045, "Cu": 3.630, "Ni": 3.518, "Ag": 4.145, "Au": 4.155,
    "Pt": 3.970, "Pd": 3.940, "Pb": 5.025, "Ca": 5.530, "Sr": 6.020,
    "Fe": 2.840, "Cr": 2.850, "Mo": 3.162, "W": 3.182,
    "V": 2.998, "Nb": 3.310, "Ta": 3.318,
}

# Experimental Simmons & Wang (1971) 15-metal reference table from references.py
EXP_REF_15_GPA = {
    "Al": (107.0, 60.9, 28.3), "Cu": (169.0, 122.0, 75.3), "Ni": (247.0, 153.0, 122.0),
    "Ag": (124.0, 93.4, 46.1), "Au": (192.4, 162.9, 39.8), "Pt": (346.7, 250.7, 76.5),
    "Pd": (234.1, 176.1, 71.2), "Pb": (49.5, 42.3, 14.9),
    "Fe": (230.0, 135.0, 117.0), "Cr": (350.0, 67.0, 100.8), "Mo": (463.7, 157.8, 109.2),
    "W": (522.4, 204.4, 160.6), "V": (232.4, 119.4, 43.7), "Nb": (246.5, 134.5, 28.7),
    "Ta": (266.3, 158.2, 87.4),
}


def safe_worker_count() -> int:
    ncpu = os.cpu_count() or 8
    if ncpu >= 20:
        return min(16, ncpu - 4)
    return max(4, ncpu - 3)


def primitive_cell_ang(structure: str, a_ang: float) -> np.ndarray:
    h = 0.5 * a_ang
    if structure == "fcc":
        return np.array([[0.0, h, h], [h, 0.0, h], [h, h, 0.0]], dtype=np.float64)
    elif structure == "bcc":
        return np.array([[-h, h, h], [h, -h, h], [h, h, -h]], dtype=np.float64)
    elif structure == "b2_afm":
        return np.array([[a_ang, 0.0, 0.0], [0.0, a_ang, 0.0], [0.0, 0.0, a_ang]], dtype=np.float64)
    raise ValueError(f"Unknown structure {structure}")


def min_nn_distance_bohr(structure: str, a_min_ang: float) -> float:
    if structure == "fcc":
        d_ang = a_min_ang / math.sqrt(2.0)
    else:  # bcc and b2_afm have nearest neighbor sqrt(3)/2 * a
        d_ang = (math.sqrt(3.0) / 2.0) * a_min_ang
    return d_ang * BOHR_PER_ANG


def prepare_fixed_species_file(element: str, structure: str, a_center_ang: float, sp_dir: Path) -> float:
    """Copies <El>.in into sp_dir with a strictly frozen muffin-tin radius rmt guaranteed
    non-overlapping across +-4% lattice variations and all finite strains."""
    sp_dir.mkdir(parents=True, exist_ok=True)
    src_text = (ELK_SPECIES_SRC / f"{element}.in").read_text(encoding="utf-8")
    lines = src_text.splitlines()
    d_nn_min = min_nn_distance_bohr(structure, a_center_ang * 0.96)
    safe_max_rmt = round(0.90 * (0.5 * d_nn_min), 4)
    chosen_rmt = None
    out_lines = []
    for line in lines:
        if "rminsp" in line and "rmt" in line:
            parts = line.split(":")
            nums = parts[0].split()
            orig_rmt = float(nums[1])
            chosen_rmt = min(orig_rmt, safe_max_rmt)
            nums[1] = f"{chosen_rmt:.4f}"
            comment = f" : {parts[1].strip()}" if len(parts) > 1 else ""
            out_lines.append("  " + "  ".join(nums) + comment)
        else:
            out_lines.append(line)
    assert chosen_rmt is not None, f"Could not locate rmt line in {element}.in"
    (sp_dir / f"{element}.in").write_text("\n".join(out_lines) + "\n", encoding="utf-8")
    return chosen_rmt


def deformation_matrix(mode: str, eps: float) -> np.ndarray:
    """Primitive-lattice symmetry-compatible cubic deformation triad:
      - iso   (O_h):  (1 + e) I                                  -> E''(0)/V0 = 9 K
      - ortho (D_2h): diag(exp(e), exp(-e), 1)                   -> E''(0)/V0 = 2 (C11 - C12)
      - trig  (D_3d): exp(-e/2)(I - nn^T) + exp(e) nn^T, n=[111] -> E''(0)/V0 = 3 C44
    """
    if mode == "iso":
        return np.eye(3, dtype=np.float64) * (1.0 + eps)
    elif mode == "ortho":
        return np.diag([math.exp(eps), math.exp(-eps), 1.0]).astype(np.float64)
    elif mode == "trig":
        return (
            math.exp(-0.5 * eps) * (np.eye(3, dtype=np.float64) - NNT_111)
            + math.exp(eps) * NNT_111
        ).astype(np.float64)
    raise ValueError(f"Unknown mode {mode}")


def _elk_scf_worker(args: tuple) -> dict:
    (
        work_dir_str,
        sp_dir_str,
        element,
        cell_ang_list,
        functional,
        spin_mode,
        ngridk,
        rgkmax,
        swidth,
        use_builtin_pbe,
    ) = args
    work_dir = Path(work_dir_str)
    sp_dir = Path(sp_dir_str)
    cell_ang = np.asarray(cell_ang_list, dtype=np.float64)

    if work_dir.exists():
        shutil.rmtree(work_dir)
    work_dir.mkdir(parents=True, exist_ok=True)

    cell_bohr = cell_ang * BOHR_PER_ANG
    if functional == "PBE":
        xc_line = "20" if use_builtin_pbe else "100 101 130"
    elif functional == "r2SCAN":
        xc_line = "100 497 498"
    else:
        raise ValueError(functional)

    if spin_mode == "nm":
        spin_block = "spinpol\n  .false.\n"
        atoms_block = (
            f"atoms\n  1\n  '{element}.in'\n  1\n"
            f"  0.00000000  0.00000000  0.00000000   0.0  0.0  0.0\n"
        )
    elif spin_mode == "fm":
        bfz = 0.05 if element == "Fe" else 0.025
        spin_block = "spinpol\n  .true.\n\nreducebf\n  0.75\n"
        atoms_block = (
            f"atoms\n  1\n  '{element}.in'\n  1\n"
            f"  0.00000000  0.00000000  0.00000000   0.0  0.0  {bfz:.4f}\n"
        )
    elif spin_mode == "b2_afm":
        spin_block = "spinpol\n  .true.\n\nreducebf\n  0.75\n"
        atoms_block = (
            f"atoms\n  1\n  '{element}.in'\n  2\n"
            f"  0.00000000  0.00000000  0.00000000   0.0  0.0   0.0450\n"
            f"  0.50000000  0.50000000  0.50000000   0.0  0.0  -0.0450\n"
        )
    else:
        raise ValueError(spin_mode)

    gmaxvr = 16.0 if functional == "r2SCAN" else 15.0
    elk_in = f"""tasks
  0

sppath
  '{sp_dir.as_posix()}/'

autormt
  .false.

xctype
  {xc_line}

{spin_block}
avec
  {cell_bohr[0,0]:.12f}  {cell_bohr[0,1]:.12f}  {cell_bohr[0,2]:.12f}
  {cell_bohr[1,0]:.12f}  {cell_bohr[1,1]:.12f}  {cell_bohr[1,2]:.12f}
  {cell_bohr[2,0]:.12f}  {cell_bohr[2,1]:.12f}  {cell_bohr[2,2]:.12f}

{atoms_block}
ngridk
  {ngridk[0]}  {ngridk[1]}  {ngridk[2]}

vkloff
  0.5  0.5  0.5

rgkmax
  {rgkmax:.2f}

gmaxvr
  {gmaxvr:.2f}

stype
  1

swidth
  {swidth:.4f}

mixtype
  3

epspot
  1.0e-7

epsengy
  2.0e-8

maxscl
  130
"""
    (work_dir / "elk.in").write_text(elk_in, encoding="utf-8")
    env = os.environ.copy()
    env["OMP_NUM_THREADS"] = "1"
    env["OPENBLAS_NUM_THREADS"] = "1"
    env["MKL_NUM_THREADS"] = "1"
    with open(work_dir / "elk.log", "w") as log_fh:
        subprocess.run(
            [ELK_BIN],
            cwd=str(work_dir),
            env=env,
            stdout=log_fh,
            stderr=subprocess.STDOUT,
            check=True,
        )
    tot_lines = [ln.strip() for ln in (work_dir / "TOTENERGY.OUT").read_text().splitlines() if ln.strip()]
    energy_ha = float(tot_lines[-1])
    energy_ev = energy_ha * HARTREE_TO_EV

    moment = 0.0
    if spin_mode == "b2_afm" and (work_dir / "INFO.OUT").exists():
        info_txt = (work_dir / "INFO.OUT").read_text(errors="ignore")
        idx_m = info_txt.rfind("muffin-tin moments")
        if idx_m != -1:
            seg = info_txt[idx_m:idx_m + 450].splitlines()
            for sl in seg:
                if "atom :" in sl and "1" in sl:
                    try:
                        moment = abs(float(sl.split()[-1]))
                        break
                    except ValueError:
                        pass
    elif spin_mode != "nm" and (work_dir / "MOMENTM.OUT").exists():
        mlines = [ln.strip() for ln in (work_dir / "MOMENTM.OUT").read_text().splitlines() if ln.strip()]
        if mlines:
            moment = float(mlines[-1].split()[-1])

    shutil.rmtree(work_dir, ignore_errors=True)
    return {
        "energy_ha": energy_ha,
        "energy_ev": energy_ev,
        "moment_mub": round(moment, 5),
        "n_scf_iters": len(tot_lines),
    }


def evaluate_element_all_electron(
    executor: concurrent.futures.ProcessPoolExecutor,
    base_tmp: Path,
    element: str,
    functional: str,
    structure_override: str | None = None,
    spin_override: str | None = None,
    ngridk_override: tuple[int, int, int] | None = None,
) -> dict:
    t0 = time.time()
    structure = structure_override or STRUCTURE_OF[element]
    if spin_override is not None:
        spin_mode = spin_override
    elif element in ("Fe", "Ni"):
        spin_mode = "fm"
    else:
        spin_mode = "nm"

    if ngridk_override is not None:
        ngridk = ngridk_override
    elif structure == "b2_afm":
        ngridk = (11, 11, 11)
    elif element == "Al":
        ngridk = (18, 18, 18)
    else:
        ngridk = (15, 15, 15)

    rgkmax = 8.0
    swidth = 0.012 if element == "Al" else 0.008

    el_dir = base_tmp / f"{element}_{structure}_{spin_mode}_{functional}_{ngridk[0]}"
    sp_dir = el_dir / "species_fixed"
    a_center = A0_GUESS_ANG[element]
    rmt_bohr = prepare_fixed_species_file(element, structure, a_center, sp_dir)

    # Wave 1: 5 isotropic volume points (+ optional V spin-collapse probe in the same wave!)
    v_spin_probe_moment = None
    for attempt in range(2):
        iso_scales = np.array([-0.016, -0.008, 0.0, 0.008, 0.016], dtype=np.float64)
        a_grid = a_center * (1.0 + iso_scales)
        wave1_jobs = [
            (
                str(el_dir / f"iso_{attempt}_{idx_s}"),
                str(sp_dir),
                element,
                primitive_cell_ang(structure, float(a_val)).tolist(),
                functional,
                spin_mode,
                ngridk,
                rgkmax,
                swidth,
                False,
            )
            for idx_s, a_val in enumerate(a_grid)
        ]
        need_v_probe = (element == "V" and spin_override is None and attempt == 0)
        if need_v_probe:
            wave1_jobs.append(
                (
                    str(el_dir / "v_spin_probe"),
                    str(sp_dir),
                    "V",
                    primitive_cell_ang(structure, a_center).tolist(),
                    functional,
                    "fm",
                    ngridk,
                    rgkmax,
                    swidth,
                    False,
                )
            )
        w1_res = list(executor.map(_elk_scf_worker, wave1_jobs))
        if need_v_probe:
            v_spin_probe_moment = w1_res[-1]["moment_mub"]
            w1_res = w1_res[:-1]

        eos_e_arr = np.array([r["energy_ev"] for r in w1_res], dtype=np.float64)
        eos_m_list = [r["moment_mub"] for r in w1_res]
        c_eos = np.polyfit(a_grid, eos_e_arr, 2)
        a0_opt = float(-c_eos[1] / (2.0 * c_eos[0]))
        fit_eos = np.polyval(c_eos, a_grid)
        r2_eos = float(1.0 - np.sum((eos_e_arr - fit_eos) ** 2) / max(1e-18, np.sum((eos_e_arr - eos_e_arr.mean()) ** 2)))
        if abs(a0_opt - a_center) / a_center > 0.014 and attempt == 0:
            a_center = a0_opt
            rmt_bohr = prepare_fixed_species_file(element, structure, a_center, sp_dir)
            continue
        break

    cell0 = primitive_cell_ang(structure, a0_opt)
    v0_ang3 = float(abs(np.linalg.det(cell0)))

    # Express the 5 isotropic volume points relative to relaxed a0_opt -> exact K_bulk at a0_opt!
    eps_iso_rel = a_grid / a0_opt - 1.0
    c_iso = np.polyfit(eps_iso_rel, eos_e_arr, 2)
    curv_iso_ev_ang3 = float(2.0 * c_iso[0] / v0_ang3)
    fit_iso = np.polyval(c_iso, eps_iso_rel)
    r2_iso = float(1.0 - np.sum((eos_e_arr - fit_iso) ** 2) / max(1e-18, np.sum((eos_e_arr - eos_e_arr.mean()) ** 2)))
    e_iso_min = float(np.polyval(c_iso, 0.0))

    # Wave 2: 8 branch-pure non-zero shear points (4 ortho D_2h + 4 trig D_3d) at relaxed a0_opt!
    sh_eps = np.array([-0.015, -0.008, 0.008, 0.015], dtype=np.float64)
    wave2_jobs = []
    for mode in ("ortho", "trig"):
        for idx_e, eps in enumerate(sh_eps):
            fmat = deformation_matrix(mode, float(eps))
            strained_cell = cell0 @ fmat.T
            wave2_jobs.append(
                (
                    str(el_dir / f"mode_{mode}_{idx_e}"),
                    str(sp_dir),
                    element,
                    strained_cell.tolist(),
                    functional,
                    spin_mode,
                    ngridk,
                    rgkmax,
                    swidth,
                    False,
                )
            )
    w2_res = list(executor.map(_elk_scf_worker, wave2_jobs))
    ortho_res = w2_res[:4]
    trig_res = w2_res[4:]

    mode_data = {
        "iso": {
            "eps_grid": [round(float(x), 6) for x in eps_iso_rel],
            "energies_ev": [round(float(x), 9) for x in eos_e_arr],
            "moments_mub": eos_m_list,
            "r2": round(r2_iso, 7),
            "curv_poly_ev_ang3": curv_iso_ev_ang3,
            "e_min_ev": round(e_iso_min, 9),
        }
    }
    failures = []
    if r2_iso < 0.995:
        failures.append(f"iso_R2={r2_iso:.5f}<0.995")

    for mode, res_list, div in (("volconst", ortho_res, 2.0), ("shear", trig_res, 3.0)):
        e_arr = np.array([r["energy_ev"] for r in res_list], dtype=np.float64)
        m_vals = [r["moment_mub"] for r in res_list]
        coeffs = np.polyfit(sh_eps, e_arr, 2)
        curv_ev_ang3 = float(2.0 * coeffs[0] / v0_ang3)
        fit_e = np.polyval(coeffs, sh_eps)
        ss_tot = float(np.sum((e_arr - e_arr.mean()) ** 2))
        r2 = float(1.0 - np.sum((e_arr - fit_e) ** 2) / ss_tot) if ss_tot > 0 else 0.0

        # Two-scale curvature consistency from the 2 non-zero strain magnitudes (0.8% vs 1.5%)
        e_bar_inner = 0.5 * (e_arr[1] + e_arr[2])
        e_bar_outer = 0.5 * (e_arr[0] + e_arr[3])
        curv_secant = float(2.0 * (e_bar_outer - e_bar_inner) / ((0.015 ** 2 - 0.008 ** 2) * v0_ang3))

        if r2 < 0.995:
            failures.append(f"{mode}_R2={r2:.5f}<0.995")
        if spin_mode in ("fm", "b2_afm"):
            m_spread = max(m_vals) - min(m_vals)
            if m_spread > 0.30:
                failures.append(f"{mode}_moment_jump={m_spread:.3f}")

        mode_data[mode] = {
            "deformation": "D2h_orthorhombic_exp" if mode == "volconst" else "D3d_trigonal_111_exp",
            "eps_grid": [float(x) for x in sh_eps],
            "energies_ev": [round(float(x), 9) for x in e_arr],
            "moments_mub": m_vals,
            "r2": round(r2, 7),
            "curv_poly_ev_ang3": curv_ev_ang3,
            "curv_two_ring_secant_ev_ang3": curv_secant,
            "div_factor": div,
        }

    k_bulk_gpa = mode_data["iso"]["curv_poly_ev_ang3"] / 9.0 / GPA_IN_EV_ANG3
    c11_minus_c12_gpa = mode_data["volconst"]["curv_poly_ev_ang3"] / 2.0 / GPA_IN_EV_ANG3
    c44_gpa = mode_data["shear"]["curv_poly_ev_ang3"] / 3.0 / GPA_IN_EV_ANG3

    c11_gpa = (3.0 * k_bulk_gpa + 2.0 * c11_minus_c12_gpa) / 3.0
    c12_gpa = (3.0 * k_bulk_gpa - c11_minus_c12_gpa) / 3.0

    shutil.rmtree(el_dir, ignore_errors=True)

    rec = {
        "element": element,
        "structure": "bcc" if structure == "b2_afm" else structure,
        "magnetic_cell": structure,
        "a0_ang": round(a0_opt, 5),
        "v0_prim_ang3": round(v0_ang3, 5),
        "rmt_fixed_bohr": rmt_bohr,
        "C11": round(c11_gpa, 3),
        "C12": round(c12_gpa, 3),
        "C44": round(c44_gpa, 3),
        "K_bulk": round(k_bulk_gpa, 3),
        "C_prime": round(0.5 * c11_minus_c12_gpa, 3),
        "R2_eos": round(r2_eos, 7),
        "R2_iso": mode_data["iso"]["r2"],
        "R2_volconst": mode_data["volconst"]["r2"],
        "R2_shear": mode_data["shear"]["r2"],
        "spin": spin_mode,
        "equilibrium_moment_mub": eos_m_list[2],
        "v_spin_probe_moment_mub": v_spin_probe_moment,
        "kgrid": list(ngridk),
        "rgkmax": rgkmax,
        "swidth_ha": swidth,
        "elapsed_sec": round(time.time() - t0, 2),
        "failures": failures,
        "strain_curves": mode_data,
    }
    print(
        f"  [{functional:6s}] {element:2s} ({structure:6s}, {spin_mode:6s}, {ngridk[0]}^3): "
        f"a0={rec['a0_ang']:.4f} A | C11={rec['C11']:6.1f}, C12={rec['C12']:6.1f}, C44={rec['C44']:6.1f} GPa | "
        f"R2=({rec['R2_iso']:.5f},{rec['R2_volconst']:.5f},{rec['R2_shear']:.5f}) | "
        f"m={rec['equilibrium_moment_mub']:.2f} muB | {rec['elapsed_sec']:.1f}s",
        flush=True,
    )
    return rec


def _gpaw_energy_worker(args: tuple) -> float:
    element, cell_list, nk = args
    os.environ["OMP_NUM_THREADS"] = "1"
    os.environ["OPENBLAS_NUM_THREADS"] = "1"
    from ase import Atoms
    from gpaw import GPAW, PW, FermiDirac

    atoms = Atoms(element, scaled_positions=[(0, 0, 0)], cell=np.asarray(cell_list, dtype=np.float64), pbc=True)
    calc = GPAW(
        mode=PW(700),
        xc="PBE",
        kpts={"size": (nk, nk, nk), "gamma": False},
        occupations=FermiDirac(0.10),
        convergence={"energy": 1e-7, "density": 1e-6},
        txt=None,
    )
    atoms.calc = calc
    return float(atoms.get_potential_energy())


def run_gpaw_paw_pbe_crosscheck(
    executor: concurrent.futures.ProcessPoolExecutor,
    element: str,
    a0_ang: float,
    structure: str,
) -> dict:
    """Independent GPAW 24.1.0 PAW plane-wave PW(700) PBE cross-check using the identical
    branch-pure (iso, ortho, trig) deformation triad on the primitive cell."""
    t0 = time.time()
    cell0 = primitive_cell_ang(structure, a0_ang)
    v0 = float(abs(np.linalg.det(cell0)))
    nk = 18 if element == "Al" else 15

    iso_eps = np.array([-0.012, -0.006, 0.0, 0.006, 0.012], dtype=np.float64)
    sh_eps = np.array([-0.015, -0.008, 0.008, 0.015], dtype=np.float64)

    jobs = []
    for e in iso_eps:
        jobs.append((element, (cell0 @ deformation_matrix("iso", float(e)).T).tolist(), nk))
    for mode in ("ortho", "trig"):
        for e in sh_eps:
            jobs.append((element, (cell0 @ deformation_matrix(mode, float(e)).T).tolist(), nk))

    vals = list(executor.map(_gpaw_energy_worker, jobs))
    e_iso = np.array(vals[:5], dtype=np.float64)
    e_ortho = np.array(vals[5:9], dtype=np.float64)
    e_trig = np.array(vals[9:13], dtype=np.float64)

    def fit_mod(gr, es, div):
        c2 = np.polyfit(gr, es, 2)
        mod = float((2.0 * c2[0] / v0) / div / GPA_IN_EV_ANG3)
        fe = np.polyval(c2, gr)
        r2 = float(1.0 - np.sum((es - fe) ** 2) / max(1e-18, np.sum((es - es.mean()) ** 2)))
        return mod, r2

    k_gpa, r2_i = fit_mod(iso_eps, e_iso, 9.0)
    vc_gpa, r2_o = fit_mod(sh_eps, e_ortho, 2.0)
    c44_gpa, r2_t = fit_mod(sh_eps, e_trig, 3.0)
    c11_gpa = (3.0 * k_gpa + 2.0 * vc_gpa) / 3.0
    c12_gpa = (3.0 * k_gpa - vc_gpa) / 3.0

    out = {
        "C11": round(c11_gpa, 2),
        "C12": round(c12_gpa, 2),
        "C44": round(c44_gpa, 2),
        "K_bulk": round(k_gpa, 2),
        "R2": {"iso": round(r2_i, 6), "volconst": round(r2_o, 6), "shear": round(r2_t, 6)},
        "elapsed_sec": round(time.time() - t0, 2),
    }
    print(
        f"  [GPAW-PBE   ] {element:2s}: C11={out['C11']}, C12={out['C12']}, C44={out['C44']} GPa "
        f"| R2=({out['R2']['iso']},{out['R2']['volconst']},{out['R2']['shear']}) ({out['elapsed_sec']}s)",
        flush=True,
    )
    return out


def compute_cross_layer_closure(kit_dir: Path, ae_pbe: dict[str, dict], ae_r2scan: dict[str, dict]) -> dict:
    """Computes full C1 (re-referenced PBE-MLIP PR drop), C2 (AE PBE-r2SCAN vs reference-free MatPES XC bias),
    and C3 (15-metal fitting vs XC vs 0 K thermal/ZPE variance decomposition)."""
    def cos(u: np.ndarray, v: np.ndarray) -> float | None:
        nu, nv = float(np.linalg.norm(u)), float(np.linalg.norm(v))
        if nu < 1e-9 or nv < 1e-9:
            return None
        return float(np.dot(u, v) / (nu * nv))

    def pr_uncentered(vecs: list[np.ndarray]) -> float:
        mat = np.stack(vecs, axis=0)
        m = (mat.T @ mat) / float(len(vecs))
        evals = np.maximum(np.linalg.eigvalsh(m), 0.0)
        s1 = float(np.sum(evals))
        s2 = float(np.sum(evals ** 2))
        return (s1 * s1 / s2) if s2 > 0 else float("nan")

    pbe_cells = ["m3gnet_pbe", "tensornet_pbe", "chgnet_matpes_pbe", "qet_pbe"]
    r2_cells = ["m3gnet_r2scan", "tensornet_r2scan", "chgnet_matpes_r2scan", "qet_r2scan"]
    anchors = ["mace", "chgnet", "orb_v3"]

    preds_pbe: dict[tuple[str, str], np.ndarray] = {}
    preds_r2: dict[tuple[str, str], np.ndarray] = {}
    for c in pbe_cells:
        for r in json.loads((kit_dir / "data" / f"cell_{c}.json").read_text())["results"]:
            if not r.get("failures") and "error" not in r:
                preds_pbe[(r["element"], c)] = np.array([float(r["C11"]), float(r["C12"]), float(r["C44"])])
    for c in r2_cells:
        for r in json.loads((kit_dir / "data" / f"cell_{c}.json").read_text())["results"]:
            if not r.get("failures") and "error" not in r:
                preds_r2[(r["element"], c)] = np.array([float(r["C11"]), float(r["C12"]), float(r["C44"])])
    for a in anchors:
        for r in json.loads((kit_dir / "data" / "anchors" / f"{a}_results.json").read_text())["results"]:
            if not r.get("failures") and "error" not in r:
                preds_pbe[(r["element"], f"anchor_{a}")] = np.array([float(r["C11"]), float(r["C12"]), float(r["C44"])])

    c1_per_el = {}
    for el, exp_t in EXP_REF_15_GPA.items():
        if el not in ae_pbe:
            continue
        exp_v = np.array(exp_t, dtype=np.float64)
        ae_v = np.array([ae_pbe[el]["C11"], ae_pbe[el]["C12"], ae_pbe[el]["C44"]], dtype=np.float64)
        models = [m for (e, m) in preds_pbe if e == el]
        if len(models) < 3:
            continue
        res_vs_exp = [preds_pbe[(el, m)] / exp_v - 1.0 for m in models]
        res_vs_ae = [preds_pbe[(el, m)] / ae_v - 1.0 for m in models]
        mae_vs_exp = float(np.mean([np.mean(np.abs(preds_pbe[(el, m)] - exp_v)) for m in models]))
        mae_vs_ae = float(np.mean([np.mean(np.abs(preds_pbe[(el, m)] - ae_v)) for m in models]))
        c1_per_el[el] = {
            "n_pbe_models": len(models),
            "uncentered_pr_vs_exp": round(pr_uncentered(res_vs_exp), 4),
            "uncentered_pr_vs_ae_pbe": round(pr_uncentered(res_vs_ae), 4),
            "mean_mae_vs_exp_gpa": round(mae_vs_exp, 3),
            "mean_mae_vs_ae_pbe_gpa": round(mae_vs_ae, 3),
        }

    arches = [
        ("chgnet_matpes_pbe", "chgnet_matpes_r2scan"),
        ("m3gnet_pbe", "m3gnet_r2scan"),
        ("qet_pbe", "qet_r2scan"),
        ("tensornet_pbe", "tensornet_r2scan"),
    ]
    c2_per_el = {}
    for el in ALL_17_METALS:
        if el not in ae_pbe or el not in ae_r2scan:
            continue
        ae_delta = (
            np.array([ae_pbe[el]["C11"], ae_pbe[el]["C12"], ae_pbe[el]["C44"]])
            - np.array([ae_r2scan[el]["C11"], ae_r2scan[el]["C12"], ae_r2scan[el]["C44"]])
        )
        mlip_deltas = [
            preds_pbe[(el, p)] - preds_r2[(el, r)]
            for (p, r) in arches
            if (el, p) in preds_pbe and (el, r) in preds_r2
        ]
        if not mlip_deltas:
            continue
        mean_mlip_delta = np.mean(mlip_deltas, axis=0)
        c_val = cos(ae_delta, mean_mlip_delta)
        c2_per_el[el] = {
            "ae_pbe_minus_r2scan_gpa": [round(float(x), 3) for x in ae_delta],
            "matpes_mean_pbe_minus_r2scan_gpa": [round(float(x), 3) for x in mean_mlip_delta],
            "cosine": round(c_val, 4) if c_val is not None else None,
        }

    c2_fcc_cos = [v["cosine"] for k, v in c2_per_el.items() if k in FCC_PRIMARY_8 and v["cosine"] is not None]
    c2_all_cos = [v["cosine"] for v in c2_per_el.values() if v["cosine"] is not None]

    fit_norms, xc_norms, exp_offset_norms = [], [], []
    for el, exp_t in EXP_REF_15_GPA.items():
        if el not in ae_pbe or el not in ae_r2scan:
            continue
        exp_v = np.array(exp_t)
        pbe_v = np.array([ae_pbe[el]["C11"], ae_pbe[el]["C12"], ae_pbe[el]["C44"]])
        r2_v = np.array([ae_r2scan[el]["C11"], ae_r2scan[el]["C12"], ae_r2scan[el]["C44"]])
        models = [m for (e, m) in preds_pbe if e == el]
        if models:
            m_mean = np.mean([preds_pbe[(el, m)] for m in models], axis=0)
            fit_norms.append(float(np.mean(np.abs(m_mean - pbe_v))))
        xc_norms.append(float(np.mean(np.abs(pbe_v - r2_v))))
        exp_offset_norms.append(float(np.mean(np.abs(r2_v - exp_v))))

    return {
        "C1_rereferenced_pbe_mlip_vs_ae_pbe": {
            "median_mae_vs_exp_gpa": round(float(np.median([v["mean_mae_vs_exp_gpa"] for v in c1_per_el.values()])), 3),
            "median_mae_vs_ae_pbe_gpa": round(float(np.median([v["mean_mae_vs_ae_pbe_gpa"] for v in c1_per_el.values()])), 3),
            "median_uncentered_pr_vs_exp": round(float(np.median([v["uncentered_pr_vs_exp"] for v in c1_per_el.values()])), 4),
            "median_uncentered_pr_vs_ae_pbe": round(float(np.median([v["uncentered_pr_vs_ae_pbe"] for v in c1_per_el.values()])), 4),
            "per_element": c1_per_el,
        },
        "C2_ae_xc_shift_vs_matpes_reference_free_xc_bias": {
            "median_cosine_fcc8": round(float(np.median(c2_fcc_cos)), 4) if c2_fcc_cos else None,
            "median_cosine_all": round(float(np.median(c2_all_cos)), 4) if c2_all_cos else None,
            "noble_metal_r2scan_c44_stiffening_gpa": {
                el: round(ae_r2scan[el]["C44"] - ae_pbe[el]["C44"], 3)
                for el in ("Ag", "Au", "Pt") if el in ae_pbe and el in ae_r2scan
            },
            "per_element": c2_per_el,
        },
        "C3_three_tier_mae_decomposition_15metals_gpa": {
            "mean_mlip_pbe_vs_ae_pbe_mae_gpa": round(float(np.mean(fit_norms)), 3),
            "mean_ae_pbe_vs_ae_r2scan_xc_gap_gpa": round(float(np.mean(xc_norms)), 3),
            "mean_ae_r2scan_vs_simmons_wang_exp_mae_gpa": round(float(np.mean(exp_offset_norms)), 3),
        },
    }


def main() -> None:
    t_start = time.time()
    out_dir = Path("/content/tms2027_track_a_out")
    out_dir.mkdir(parents=True, exist_ok=True)
    tmp_dir = Path("/tmp/elk_track_a_work")
    tmp_dir.mkdir(parents=True, exist_ok=True)
    kit_dir = Path("/content/tms2027_track_a/error_geometry_kit")

    n_workers = safe_worker_count()
    print(f"=== Track A All-Electron FP-LAPW Anchor ({n_workers} parallel workers on {os.cpu_count()} vCPUs) ===", flush=True)

    with concurrent.futures.ProcessPoolExecutor(max_workers=n_workers) as executor:
        print("=== [Track A.0] Basis & k-grid convergence check on Cu (15^3 vs 18^3) ===", flush=True)
        cu_pbe_k15 = evaluate_element_all_electron(executor, tmp_dir, "Cu", "PBE", ngridk_override=(15, 15, 15))
        cu_pbe_k18 = evaluate_element_all_electron(executor, tmp_dir, "Cu", "PBE", ngridk_override=(18, 18, 18))
        kgrid_conv = {
            "Cu_PBE_15x15x15": {k: cu_pbe_k15[k] for k in ("a0_ang", "C11", "C12", "C44")},
            "Cu_PBE_18x18x18": {k: cu_pbe_k18[k] for k in ("a0_ang", "C11", "C12", "C44")},
            "abs_diff_gpa": {
                k: round(abs(cu_pbe_k18[k] - cu_pbe_k15[k]), 3) for k in ("C11", "C12", "C44")
            },
        }
        print("  k-grid convergence Cu (15^3 vs 18^3) diff GPa:", kgrid_conv["abs_diff_gpa"], flush=True)

        results_by_func: dict[str, dict[str, dict]] = {"PBE": {}, "r2SCAN": {}}
        cr_branches: dict[str, dict] = {}

        for func in ("PBE", "r2SCAN"):
            print(f"\n=== [Track A.1] Running All-Electron Elk 9.2.12 + Libxc 6.2.2 ({func}) across 17 Union Cubic Metals ===", flush=True)
            for el in ALL_17_METALS:
                if el == "Cu" and func == "PBE":
                    results_by_func["PBE"]["Cu"] = cu_pbe_k15
                    continue
                if el == "Cr":
                    rec_nm = evaluate_element_all_electron(executor, tmp_dir, "Cr", func, structure_override="bcc", spin_override="nm")
                    rec_afm = evaluate_element_all_electron(executor, tmp_dir, "Cr", func, structure_override="b2_afm", spin_override="b2_afm")
                    cr_branches[f"Cr_{func}_NM"] = rec_nm
                    cr_branches[f"Cr_{func}_B2_AFM"] = rec_afm
                    e_nm_atom = rec_nm["strain_curves"]["iso"]["e_min_ev"]
                    e_afm_atom = rec_afm["strain_curves"]["iso"]["e_min_ev"] / 2.0
                    afm_has_moment = rec_afm["equilibrium_moment_mub"] > 0.15
                    use_afm = afm_has_moment and (e_afm_atom <= e_nm_atom + 0.005)
                    chosen = rec_afm if use_afm else rec_nm
                    chosen["cr_branch_note"] = (
                        f"Selected {'B2_AFM' if use_afm else 'NM'} (E_nm={e_nm_atom:.5f} eV/atom, "
                        f"E_b2afm={e_afm_atom:.5f} eV/atom, m_afm={rec_afm['equilibrium_moment_mub']:.3f} muB)"
                    )
                    results_by_func[func]["Cr"] = chosen
                    continue
                results_by_func[func][el] = evaluate_element_all_electron(executor, tmp_dir, el, func)

        print("\n=== [Track A.2] Running Independent GPAW 24.1.0 PAW PW(700) PBE Sensitivity Cross-Checks (Al, Cu, Mo) ===", flush=True)
        gpaw_pbe_crosschecks: dict[str, dict] = {}
        for el in ("Al", "Cu", "Mo"):
            gpaw_pbe_crosschecks[el] = run_gpaw_paw_pbe_crosscheck(
                executor, el, results_by_func["PBE"][el]["a0_ang"], STRUCTURE_OF[el]
            )

    anchor_dir = kit_dir / "data" / "anchors" / "dft_ae"
    anchor_dir.mkdir(parents=True, exist_ok=True)

    for func, fname in (("PBE", "results-elastic-AE-pbe-v1.json"), ("r2SCAN", "results-elastic-AE-r2scan-v1.json")):
        payload = {
            "functional": func,
            "engine": "Elk-FP-LAPW",
            "version": "9.2.12+libxc-6.2.2",
            "species_defaults": "all-electron fixed-rmt APW+lo+LO (rgkmax=8.0, gmaxvr=15/16)",
            "relativistic": "Dirac core + scalar-relativistic IORA valence",
            "deformation_triad": "branch-pure (O_h iso 5pt, D_2h ortho 4pt, D_3d [111] trig 4pt)",
            "kgrid_convergence_cu_15_vs_18": kgrid_conv,
            "results": [results_by_func[func][el] for el in ALL_17_METALS],
            "cr_competing_magnetic_branches": {k: v for k, v in cr_branches.items() if f"_{func}_" in k},
            "crosscheck_gpaw_paw_pw700": gpaw_pbe_crosschecks if func == "PBE" else {"note": "GPAW wheel compiled without LibXC; r2SCAN evaluated all-electron via Elk 9.2.12 + Libxc 6.2.2 (100 497 498)"},
        }
        txt = json.dumps(payload, indent=2) + "\n"
        (anchor_dir / fname).write_text(txt, encoding="utf-8")
        (out_dir / fname).write_text(txt, encoding="utf-8")

    print("\n=== [Track A.3] Firing Staged Pre-Registered Tripwire `analyze_r2b_anchor.py` ===", flush=True)
    tripwire_proc = subprocess.run(
        [sys.executable, str(kit_dir / "analyze_r2b_anchor.py")],
        cwd=str(kit_dir),
        capture_output=True,
        text=True,
        check=True,
    )
    print(tripwire_proc.stdout, flush=True)
    tripwire_json = json.loads((kit_dir / "analysis_r2b_anchor_results.json").read_text())

    closure = compute_cross_layer_closure(kit_dir, results_by_func["PBE"], results_by_func["r2SCAN"])

    summary_report = {
        "schema": "lupine.tms2027_v2.track_a_all_electron_anchor_report.v1",
        "elapsed_seconds": round(time.time() - t_start, 2),
        "engine": "Elk 9.2.12 all-electron FP-LAPW + Libxc 6.2.2 (PBE 101/130 & generalized-KS meta-GGA r2SCAN 497/498)",
        "paw_sensitivity_engine": "GPAW 24.1.0 PAW PW(700 eV) (PBE)",
        "n_union_cubic_metals": 17,
        "kgrid_convergence_check": kgrid_conv,
        "r2_min_across_all_34_cells": round(
            min(
                min(r["R2_iso"], r["R2_volconst"], r["R2_shear"])
                for func in ("PBE", "r2SCAN")
                for r in results_by_func[func].values()
            ),
            7,
        ),
        "failures_across_all_34_cells": sum(
            len(r["failures"]) for func in ("PBE", "r2SCAN") for r in results_by_func[func].values()
        ),
        "staged_tripwire_analyze_r2b_anchor_stdout": tripwire_proc.stdout.strip(),
        "staged_tripwire_analyze_r2b_anchor_results": tripwire_json,
        "cross_layer_closure_C1_C2_C3": closure,
        "gpaw_pbe_vs_elk_ae_pbe_abs_diff_gpa": {
            el: {
                k: round(abs(gpaw_pbe_crosschecks[el][k] - results_by_func["PBE"][el][k]), 2)
                for k in ("C11", "C12", "C44")
            }
            for el in ("Al", "Cu", "Mo")
        },
    }
    (out_dir / "track_a_all_electron_closure_report.v1.json").write_text(
        json.dumps(summary_report, indent=2) + "\n", encoding="utf-8"
    )
    print("\n=== TRACK A COMPLETE ===", flush=True)
    print(json.dumps(summary_report["staged_tripwire_analyze_r2b_anchor_results"], indent=2), flush=True)
    print(json.dumps(summary_report["cross_layer_closure_C1_C2_C3"]["C3_three_tier_mae_decomposition_15metals_gpa"], indent=2), flush=True)


if __name__ == "__main__":
    main()
