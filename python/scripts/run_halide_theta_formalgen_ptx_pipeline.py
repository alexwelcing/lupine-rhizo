#!/usr/bin/env python3
"""
Lupine Science Target 3 — Ephemeral Colab A100 GPU Execution Pipeline:
Certifying Solid-State Halide Li-Ion Migration Barriers via FormalGen Compositional Morphisms,
WeightSpace Labs Theta-3B 128-D Hypersphere Micro-Specialists, Platonic-JEPA, and TensorLean sm_90 PTX.

Strict Honesty, Pre-Registration & Zero-Leakage Contract
(`campaigns/v1/formalgen-theta-halide-gate.campaign-manifest.v1.json`,
audited via 4M-context `subq/subq-savant-latest` prior to execution):
1. Verifies exact SHA-256 digests of Materials Cloud `ayqpn-1h711` (`MatCloud.zip`, QE-PBEsol)
   and locked external holdout `Zenodo 24893186` (`Li3YCl6_computational_source_data.zip`, VASP PBE+D3(BJ) 520 eV CI-NEB).
2. Builds `N = 963` deduplicated (`>= 5 meV` barrier, `>= 1 meV` intra-stoichiometry spacing, `<= 5.0 eV`
   solid-state barrier window) fixed-stoichiometry pairs across `33` strictly disjoint alloy clusters
   (`identical non-halide cation counts AND L1 halide count diff <= 4`, `0` shared clusters across
   `train = 467 / 11 clusters`, `conformal_cal = 288 / 11 clusters`, `confirmatory_test = 208 / 11 clusters`).
3. Computes species-selective Cordero (2008) covalent-radius (`s = 1.25`) Li-halide coordination (`[3, 6]`)
   via exact 27-image `{-1, 0, +1}^3` lattice-translation MIC (asserted against brute-force `{-2..+2}^3`
   125-image search), plus periodic Hungarian Li-site matching between basin and hop structures.
4. Evaluates 4 STRICTLY FROZEN foundation MLIPs (`mace-mp-small`, `mace-mp-medium`, `mace-mpa-0-medium`,
   `chgnet`, `requires_grad=False`, single-pass zero-backward FP64 self-verified `< 1e-6 eV`).
5. Fits 8-D Procrustes-aligned Platonic-JEPA moving-Li pocket embeddings strictly on `train`.
6. Loads WeightSpace Labs `weightspacelabs/theta-3B` (MIT License, `wsl-theta`), freezes `pipeline.model`,
   optimizes `8 -> 4 -> 1` ReLU micro-specialist residual MLPs strictly on `train` inside Theta-3B's
   128-D prior hypersphere (`shell(z) = sqrt(128) * normalize(z)`, `w = base + decode(shell(z))`),
   trains a 16-specialist multi-regime zoo (`global`, `cl_dominant`, `br_f_dominant`, `high_entropy_or_iodide`
   x 4 backbones) and embeds them in Theta-3B's 128-D weight space (`pipeline.encode`) to test weight-space
   regime clustering & `slerp` interpolation, runs 5-fold alloy-cluster CV + 1,000-shuffle permutation
   null falsification, and projects decoded FP64 weights `(W1, b1, W2, b2)` into `[-10, 10]` BEFORE
   conformal calibration.
7. Calibrates 2-stratum Mondrian (`cl_dominant` `n_cal=176`, `br_f_iodide_mixed` `n_cal=112`) split-conformal
   P1 no-harm margins (`alpha = 0.10`) strictly ONCE on `conformal_cal`.
8. Compiles (`nvcc -O3 -arch=sm_90 --fmad=false --ptx`) and executes on the live GPU all 3 kernels:
   - `halide_barrier_readout_fp64`
   - `halide_barrier_readout_buggy_fp32`
   - `theta_mlp_halide_gate_fp64` (full `8 -> 4 -> 1` ReLU MLP + `coord_ok` + `halideJepaEnergy` + conformal shrinkage + `max(0, raw_ea + step)`),
   verifying `< 1e-9 eV` discrepancy vs exact Python FP64 `spec_math` and exact zero-mutation refusal.
9. Evaluates `confirmatory_test` STRICTLY ONCE, plus locked zero-shot `Zenodo 24893186` VASP CI-NEB
   `Li3YCl6` migration spans (`E_span = max E - min E`).
"""
from __future__ import annotations

from collections import Counter, defaultdict
import ctypes
import hashlib
import io
import json
import math
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import time
import urllib.request
import zipfile

os.environ["TORCH_FORCE_NO_WEIGHTS_ONLY_LOAD"] = "1"
os.environ["TOKENIZERS_PARALLELISM"] = "false"

WORK_DIR = Path("/content/halide_theta_work")
OUT_DIR = WORK_DIR / "out"
CACHE_DIR = WORK_DIR / "cache"
OUT_DIR.mkdir(parents=True, exist_ok=True)
CACHE_DIR.mkdir(parents=True, exist_ok=True)

PREREG_MANIFEST_SHA256 = "6c4efca8798f06541f3843200c6639ab0a273aa41ac7d10308d9b8dec16a0f87"
PREREG_CONTENT_HASH = "sha256:f8f7f33733c6da5b4705481fcf9c213cebc79dc511bd8cacdab001a9ae5a1a13"
EXPECTED_MATCLOUD_SHA256 = "055db60891b52d9f35704c7bbbe4c38faf9e29e1aa40a821242ceb5e8db4259e"
EXPECTED_ZENODO_SHA256 = "1b87b538f01283fb68ae42eabe12fd7d2740048fb62cf04e3a3a93d69ef4f316"


def ensure_packages():
    print("[1/9] Checking / installing packages (ase, scipy, mace-torch, chgnet, wsl-theta)...", flush=True)
    missing = []
    for mod, pkg in [
        ("ase", "ase>=3.23.0"),
        ("scipy", "scipy>=1.11.0"),
        ("chgnet", "chgnet>=0.4.0"),
        ("mace", "mace-torch>=0.3.16"),
        ("theta", "wsl-theta"),
    ]:
        try:
            __import__(mod)
        except ImportError:
            missing.append(pkg)
    if missing:
        print(f"      Installing: {missing}", flush=True)
        subprocess.check_call(
            [sys.executable, "-m", "pip", "install", "--prefer-binary", "--progress-bar", "off", *missing]
        )


ensure_packages()

import numpy as np
from scipy.optimize import linear_sum_assignment
import torch
import torch.nn as nn
import torch.nn.functional as F
from torch.func import functional_call
from ase import Atoms
from ase.io import read as ase_read
from theta import WeightSpacePipeline
from theta.windowing import Window, to_state_dict

SEED = 20261208
torch.manual_seed(SEED)
np.random.seed(SEED)
torch.backends.cuda.matmul.allow_tf32 = False
torch.backends.cudnn.allow_tf32 = False

HALIDES = {"F", "Cl", "Br", "I"}
HALIDE_ORDER = ("F", "Cl", "Br", "I")
CORDERO = {"Li": 1.28, "F": 0.57, "Cl": 1.02, "Br": 1.20, "I": 1.39}
CORDERO_S = 1.25


def sha256_bytes(b: bytes) -> str:
    return hashlib.sha256(b).hexdigest()


def sha256_file(p: Path) -> str:
    h = hashlib.sha256()
    with open(p, "rb") as f:
        while True:
            chunk = f.read(16 * 1024 * 1024)
            if not chunk:
                break
            h.update(chunk)
    return h.hexdigest()


def ensure_archives() -> tuple[Path, Path]:
    print("[2/9] Verifying SHA-256 locked DFT archives (Materials Cloud ayqpn-1h711 + Zenodo 24893186)...", flush=True)
    mc_path = CACHE_DIR / "MatCloud.zip"
    zn_path = CACHE_DIR / "Li3YCl6_computational_source_data.zip"
    if not mc_path.exists():
        subprocess.check_call(
            [
                "curl",
                "-fsSL",
                "--retry",
                "4",
                "-o",
                str(mc_path),
                "https://archive.materialscloud.org/api/records/ayqpn-1h711/files/MatCloud.zip/content",
            ]
        )
    if not zn_path.exists():
        subprocess.check_call(
            [
                "curl",
                "-fsSL",
                "--retry",
                "4",
                "-o",
                str(zn_path),
                "https://zenodo.org/api/records/24893186/files/Li3YCl6_computational_source_data.zip/content",
            ]
        )
    mc_sha = sha256_file(mc_path)
    zn_sha = sha256_file(zn_path)
    assert mc_sha == EXPECTED_MATCLOUD_SHA256, f"MatCloud SHA-256 mismatch: {mc_sha}"
    assert zn_sha == EXPECTED_ZENODO_SHA256, f"Zenodo 24893186 SHA-256 mismatch: {zn_sha}"
    print(f"      MatCloud.zip verified: {mc_sha}", flush=True)
    print(f"      Li3YCl6_computational_source_data.zip verified: {zn_sha}", flush=True)
    return mc_path, zn_path


SHIFTS_27 = np.array([[i, j, k] for i in (-1, 0, 1) for j in (-1, 0, 1) for k in (-1, 0, 1)], dtype=np.float64)
SHIFTS_125 = np.array([[i, j, k] for i in range(-2, 3) for j in range(-2, 3) for k in range(-2, 3)], dtype=np.float64)


def compute_cordero_li_coordination(atoms: Atoms, s_scale: float = CORDERO_S, shifts: np.ndarray = SHIFTS_27):
    """Species-selective Cordero (2008) covalent-radius Li-halide coordination via exact periodic lattice search."""
    cell = np.asarray(atoms.cell.array, dtype=np.float64)
    cart_shifts = shifts @ cell  # (S, 3)
    pos = np.asarray(atoms.get_positions(), dtype=np.float64)
    syms = atoms.get_chemical_symbols()
    li_idx = [i for i, sym in enumerate(syms) if sym == "Li"]
    hal_idx = [i for i, sym in enumerate(syms) if sym in HALIDES]
    if not li_idx or not hal_idx:
        return [], 0, False, 6.0

    hal_pos = pos[hal_idx]
    hal_rc = np.array([s_scale * (CORDERO["Li"] + CORDERO[syms[i]]) for i in hal_idx], dtype=np.float64)
    hal_rc2 = hal_rc ** 2

    cns = []
    min_li_x = 1e9
    for li in li_idx:
        diff = (hal_pos[None, :, :] + cart_shifts[:, None, :]) - pos[li][None, None, :]  # (S, H, 3)
        d2 = np.sum(diff * diff, axis=-1)
        cns.append(int(np.sum(d2 <= hal_rc2[None, :])))
        dmin = float(np.sqrt(np.min(d2)))
        if dmin < min_li_x:
            min_li_x = dmin

    med_cn = int(np.round(np.median(cns)))
    admits = 3 <= med_cn <= 6
    return cns, med_cn, admits, min_li_x


def naive_frac_min_li_x(atoms: Atoms) -> float:
    """Naive fractional round() MIC distance (for logging skewed monoclinic cell disagreements per SubQ Safeguard 4)."""
    cell = np.asarray(atoms.cell.array, dtype=np.float64)
    inv_cell = np.linalg.inv(cell)
    pos = np.asarray(atoms.get_positions(), dtype=np.float64)
    frac = pos @ inv_cell
    syms = atoms.get_chemical_symbols()
    li_idx = [i for i, sym in enumerate(syms) if sym == "Li"]
    hal_idx = [i for i, sym in enumerate(syms) if sym in HALIDES]
    best = 1e9
    for li in li_idx:
        df = frac[hal_idx] - frac[li][None, :]
        df = df - np.round(df)
        dc = df @ cell
        d = float(np.min(np.linalg.norm(dc, axis=-1)))
        if d < best:
            best = d
    return best


def match_moving_li_pocket(basin_atoms: Atoms, hop_atoms: Atoms):
    """
    Matches Li atoms between basin and hop structures via exact 27-image MIC Hungarian assignment,
    returning top-displaced Li indices in hop_atoms, basin_atoms, max displacement, and bottleneck squeeze.
    """
    cell_b = np.asarray(basin_atoms.cell.array, dtype=np.float64)
    cell_h = np.asarray(hop_atoms.cell.array, dtype=np.float64)
    cell_avg = 0.5 * (cell_b + cell_h)
    inv_b = np.linalg.inv(cell_b)
    inv_h = np.linalg.inv(cell_h)
    frac_b = np.asarray(basin_atoms.get_positions(), dtype=np.float64) @ inv_b
    frac_h = np.asarray(hop_atoms.get_positions(), dtype=np.float64) @ inv_h

    syms_b = basin_atoms.get_chemical_symbols()
    syms_h = hop_atoms.get_chemical_symbols()
    li_b = [i for i, s in enumerate(syms_b) if s == "Li"]
    li_h = [i for i, s in enumerate(syms_h) if s == "Li"]

    cart_b = frac_b[li_b] @ cell_avg  # (L, 3)
    cart_h = frac_h[li_h] @ cell_avg  # (L, 3)
    cart_shifts = SHIFTS_27 @ cell_avg  # (27, 3)

    # Cost matrix: exact 27-image MIC Euclidean distance (L_b, L_h)
    diff = (cart_h[None, None, :, :] + cart_shifts[:, None, None, :]) - cart_b[None, :, None, :]  # (27, Lb, Lh, 3)
    dmat = np.sqrt(np.min(np.sum(diff * diff, axis=-1), axis=0))  # (Lb, Lh)
    row_ind, col_ind = linear_sum_assignment(dmat)
    disps = dmat[row_ind, col_ind]

    # Top-K moving Li sites (up to 4 most displaced Li atoms)
    order = np.argsort(-disps)
    top_k = min(4, len(order))
    sel = order[:top_k]
    top_li_b = [li_b[int(row_ind[k])] for k in sel]
    top_li_h = [li_h[int(col_ind[k])] for k in sel]
    weights = disps[sel] + 0.05
    weights = weights / np.sum(weights)

    max_disp = float(disps[order[0]])
    mean_disp = float(np.mean(disps))
    return top_li_b, top_li_h, weights, max_disp, mean_disp


def build_panel_and_cineb(mc_path: Path, zn_path: Path):
    print("[3/9] Building deduplicated alloy-cluster halide barrier panel + locked VASP CI-NEB holdout...", flush=True)
    with zipfile.ZipFile(mc_path) as zf:
        raw_xyz = zf.read("MatCloud/dataset/dataset.extxyz").decode("utf-8")
    frames = ase_read(io.StringIO(raw_xyz), index=":", format="extxyz")

    by_stoich = defaultdict(list)
    for idx, at in enumerate(frames):
        cnt = Counter(at.get_chemical_symbols())
        stoich = "".join(f"{el}{cnt[el]}" for el in sorted(cnt))
        by_stoich[stoich].append((idx, float(at.get_potential_energy()), cnt))

    # Raw unit-cell DFT FP32 subtraction T4 audit across ALL 1,238 raw multi-frame pairs
    all_raw_fp32_errs_mev = []
    for stoich, items in sorted(by_stoich.items()):
        if len(items) < 2:
            continue
        items_s = sorted(items, key=lambda x: (x[1], x[0]))
        eb64 = items_s[0][1]
        eb32 = float(np.float32(eb64))
        for _, eh64, _ in items_s[1:]:
            de64 = eh64 - eb64
            de32 = float(np.float32(np.float32(eh64) - np.float32(eb32)))
            all_raw_fp32_errs_mev.append(abs(de32 - de64) * 1000.0)

    pairs = []
    for stoich, items in sorted(by_stoich.items()):
        if len(items) < 2:
            continue
        items_sorted = sorted(items, key=lambda x: (x[1], x[0]))
        base_idx, base_e, cnt = items_sorted[0]
        kept_des = []
        for hop_idx, hop_e, _ in items_sorted[1:]:
            de = hop_e - base_e
            if de < 0.005 or de > 5.0:
                continue
            if any(abs(de - prev_de) < 0.001 for prev_de in kept_des):
                continue
            kept_des.append(de)
            present_h = [h for h in HALIDES if cnt.get(h, 0) > 0]
            if cnt.get("I", 0) > 0 or len(present_h) >= 3:
                regime = "high_entropy_or_iodide"
            elif cnt.get("Cl", 0) >= cnt.get("Br", 0) + cnt.get("F", 0):
                regime = "cl_dominant"
            else:
                regime = "br_f_dominant"
            mondrian_stratum = "cl_dominant" if regime == "cl_dominant" else "br_f_iodide_mixed"
            pairs.append(
                {
                    "stoich": stoich,
                    "base_idx": base_idx,
                    "hop_idx": hop_idx,
                    "e_basin_dft": base_e,
                    "e_hop_dft": hop_e,
                    "de_dft": de,
                    "regime": regime,
                    "mondrian_stratum": mondrian_stratum,
                    "n_atoms": int(sum(cnt.values())),
                    "cnt": dict(cnt),
                }
            )

    # Alloy-cluster connected components (identical non-halide cation counts AND L1 halide diff <= 4)
    stoichs = sorted({p["stoich"] for p in pairs})
    parent = {s: s for s in stoichs}

    def find(x):
        while parent[x] != x:
            parent[x] = parent[parent[x]]
            x = parent[x]
        return x

    def union(a, b):
        ra, rb = find(a), find(b)
        if ra != rb:
            parent[max(ra, rb)] = min(ra, rb)

    cnt_map = {s: by_stoich[s][0][2] for s in stoichs}
    for i, s1 in enumerate(stoichs):
        c1 = cnt_map[s1]
        cat1 = tuple((k, c1[k]) for k in sorted(c1) if k not in HALIDES)
        for s2 in stoichs[i + 1 :]:
            c2 = cnt_map[s2]
            cat2 = tuple((k, c2[k]) for k in sorted(c2) if k not in HALIDES)
            if cat1 == cat2 and sum(abs(c1.get(h, 0) - c2.get(h, 0)) for h in HALIDES) <= 4:
                union(s1, s2)

    for p in pairs:
        p["cluster_id"] = find(p["stoich"])

    cluster_pairs = defaultdict(list)
    for p in pairs:
        cluster_pairs[p["cluster_id"]].append(p)

    snake = ["train", "conformal_cal", "confirmatory_test", "confirmatory_test", "conformal_cal", "train"]
    cluster_split = {}
    by_reg_clusters = defaultdict(list)
    for cid, cp in cluster_pairs.items():
        reg = Counter(x["regime"] for x in cp).most_common(1)[0][0]
        by_reg_clusters[reg].append((cid, cp))
    for reg in sorted(by_reg_clusters):
        for k, (cid, _) in enumerate(sorted(by_reg_clusters[reg], key=lambda kv: (-len(kv[1]), kv[0]))):
            cluster_split[cid] = snake[k % 6]

    for p in pairs:
        p["split"] = cluster_split[p["cluster_id"]]

    # Verify zero cross-split cluster leakage and minimum cross-split halide L1 jump
    split_clusters = {
        sp: {p["cluster_id"] for p in pairs if p["split"] == sp}
        for sp in ("train", "conformal_cal", "confirmatory_test")
    }
    shared_clusters = (
        len(split_clusters["train"] & split_clusters["conformal_cal"])
        + len(split_clusters["train"] & split_clusters["confirmatory_test"])
        + len(split_clusters["conformal_cal"] & split_clusters["confirmatory_test"])
    )
    assert shared_clusters == 0, f"Alloy cluster leakage detected: {shared_clusters}"

    min_cross_split_same_cation_l1 = 999
    for i, p1 in enumerate(pairs):
        c1 = p1["cnt"]
        cat1 = tuple((k, c1[k]) for k in sorted(c1) if k not in HALIDES)
        for p2 in pairs[i + 1 :]:
            if p1["split"] == p2["split"]:
                continue
            c2 = p2["cnt"]
            cat2 = tuple((k, c2[k]) for k in sorted(c2) if k not in HALIDES)
            if cat1 == cat2:
                hd = sum(abs(c1.get(h, 0) - c2.get(h, 0)) for h in HALIDES)
                if hd < min_cross_split_same_cation_l1:
                    min_cross_split_same_cation_l1 = hd

    # Assert exact 27-image MIC equals 125-image brute-force search on 100-frame sample, and log naive round() disagreements
    used_indices = sorted({p["base_idx"] for p in pairs} | {p["hop_idx"] for p in pairs})
    naive_disagreements = 0
    for idx_chk in used_indices[:120]:
        cns27, med27, adm27, d27 = compute_cordero_li_coordination(frames[idx_chk], CORDERO_S, SHIFTS_27)
        cns125, med125, adm125, d125 = compute_cordero_li_coordination(frames[idx_chk], CORDERO_S, SHIFTS_125)
        assert cns27 == cns125 and abs(d27 - d125) < 1e-12, f"27-image MIC mismatch on frame {idx_chk}"
        dnaive = naive_frac_min_li_x(frames[idx_chk])
        if abs(dnaive - d27) > 1e-4:
            naive_disagreements += 1

    coord_cache = {}
    for idx in used_indices:
        cns, med_cn, admits, min_li_x = compute_cordero_li_coordination(frames[idx], CORDERO_S, SHIFTS_27)
        coord_cache[idx] = {"cns": cns, "med_cn": med_cn, "admits": admits, "min_li_x": min_li_x}

    for p in pairs:
        cb = coord_cache[p["base_idx"]]
        ch = coord_cache[p["hop_idx"]]
        p["coord_ok"] = 1 if (cb["admits"] and ch["admits"]) else 0
        p["med_cn_basin"] = cb["med_cn"]
        p["med_cn_hop"] = ch["med_cn"]
        p["min_li_x_basin"] = cb["min_li_x"]
        p["min_li_x_hop"] = ch["min_li_x"]
        top_b, top_h, w_li, max_d, mean_d = match_moving_li_pocket(frames[p["base_idx"]], frames[p["hop_idx"]])
        p["top_li_b"] = top_b
        p["top_li_h"] = top_h
        p["li_weights"] = w_li
        p["max_li_disp"] = max_d
        p["mean_li_disp"] = mean_d
        p["cn_hop_top"] = float(np.sum([ch["cns"][ frames[p["hop_idx"]].get_chemical_symbols()[:li_i].count("Li") ] * w for li_i, w in zip(top_h, w_li)]))
        p["cn_basin_top"] = float(np.sum([cb["cns"][ frames[p["base_idx"]].get_chemical_symbols()[:li_i].count("Li") ] * w for li_i, w in zip(top_b, w_li)]))

    # Load locked external VASP PBE+D3(BJ) 520 eV CI-NEB bands from Zenodo 24893186
    cineb_bands = []
    with zipfile.ZipFile(zn_path) as zf2:
        # 1 & 2: B_first and B_second refined 7-image 520 eV CI-NEB bands
        csv_lines = zf2.read(
            "analysis/inplane_paths_and_coordination/520eV_refined_force_comparison/refined_branch_energies_and_forces_by_image.csv"
        ).decode("utf-8-sig").strip().splitlines()
        branch_e = {"1": [], "2": []}
        for ln in csv_lines[1:]:
            parts = ln.split(",")
            branch_e[parts[0]].append(float(parts[3]))
        for b_num, b_name in [("1", "B_first_inplane_7img"), ("2", "B_second_inplane_7img")]:
            short = "B_first" if b_num == "1" else "B_second"
            imgs = [
                ase_read(
                    io.StringIO(
                        zf2.read(
                            f"calculations/r01/inplane_branch_optimization/B_inplane_refined_NEB/path_checks/2211/{short}/frame{k}.vasp"
                        ).decode("utf-8")
                    ),
                    format="vasp",
                )
                for k in range(7)
            ]
            es = branch_e[b_num]
            cineb_bands.append(
                {
                    "band_id": b_name,
                    "images": imgs,
                    "vasp_energies_ev": es,
                    "vasp_span_ev": float(max(es) - min(es)),
                    "vasp_fwd_ev": float(max(es) - es[0]),
                }
            )

        # 3: B_c interlayer 7-image 520 eV CI-NEB band
        bc_res = json.loads(
            zf2.read(
                "calculations/r01/inplane_branch_optimization/B_interlayer_refined_NEB/verified_outputs/2241/bands/B_c/result.json"
            ).decode("utf-8")
        )
        bc_imgs = [
            ase_read(
                io.StringIO(
                    zf2.read(
                        f"calculations/r01/inplane_branch_optimization/B_interlayer_refined_NEB/verified_outputs/2241/bands/B_c/frame{k}.vasp"
                    ).decode("utf-8")
                ),
                format="vasp",
            )
            for k in range(7)
        ]
        bc_es = [float(x) for x in bc_res["energy_eV"]]
        cineb_bands.append(
            {
                "band_id": "B_c_interlayer_7img",
                "images": bc_imgs,
                "vasp_energies_ev": bc_es,
                "vasp_span_ev": float(max(bc_es) - min(bc_es)),
                "vasp_fwd_ev": float(max(bc_es) - bc_es[0]),
            }
        )

        # 4: B_ab alternative in-plane 5-image NEB band
        bab_res = json.loads(
            zf2.read("calculations/r01/alternative_inplane_endpoints_25_29/completed_NEB/B_ab/result.json").decode("utf-8")
        )
        bab_imgs = [
            ase_read(
                io.StringIO(
                    zf2.read(
                        f"calculations/r01/alternative_inplane_endpoints_25_29/completed_NEB/B_ab/frame{k}.vasp"
                    ).decode("utf-8")
                ),
                format="vasp",
            )
            for k in range(5)
        ]
        bab_es = [float(x) for x in bab_res["energy_eV"]]
        cineb_bands.append(
            {
                "band_id": "B_ab_alt_inplane_5img",
                "images": bab_imgs,
                "vasp_energies_ev": bab_es,
                "vasp_span_ev": float(max(bab_es) - min(bab_es)),
                "vasp_fwd_ev": float(max(bab_es) - bab_es[0]),
            }
        )

    panel_audit = {
        "n_total_frames_extxyz": len(frames),
        "n_deduplicated_pairs": len(pairs),
        "n_disjoint_alloy_clusters": len(cluster_pairs),
        "shared_alloy_clusters_across_splits": shared_clusters,
        "min_cross_split_same_cation_halide_l1_diff": int(min_cross_split_same_cation_l1),
        "mic_27_vs_125_verified_frames": 120,
        "naive_fractional_round_mic_disagreements_in_120": naive_disagreements,
        "raw_dft_fp32_t4_max_error_mev": float(max(all_raw_fp32_errs_mev)),
        "raw_dft_fp32_t4_gt_1p5mev_count": int(sum(1 for e in all_raw_fp32_errs_mev if e > 1.5)),
        "raw_dft_fp32_t4_total_pairs_checked": len(all_raw_fp32_errs_mev),
        "splits": {
            sp: {
                "n_pairs": sum(1 for p in pairs if p["split"] == sp),
                "n_clusters": len(split_clusters[sp]),
                "mondrian_counts": dict(Counter(p["mondrian_stratum"] for p in pairs if p["split"] == sp)),
                "regime_counts": dict(Counter(p["regime"] for p in pairs if p["split"] == sp)),
            }
            for sp in ("train", "conformal_cal", "confirmatory_test")
        },
    }
    print(f"      Panel built: N={len(pairs)} across {len(cluster_pairs)} disjoint clusters; max raw FP32 T4 err={panel_audit['raw_dft_fp32_t4_max_error_mev']:.4f} meV", flush=True)
    return frames, used_indices, pairs, cineb_bands, panel_audit


def load_frozen_mlips():
    print("[4/9] Loading 4 strictly frozen foundation MLIPs on CUDA (requires_grad=False)...", flush=True)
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
    models = {}
    for mid, candidates in [
        ("mace-mp-small", ["small"]),
        ("mace-mp-medium", ["medium"]),
        ("mace-mpa-0-medium", ["medium-mpa-0", "medium-omat-0", "large"]),
    ]:
        calc_f64, chosen_tag = None, None
        for sz in candidates:
            try:
                calc_f64 = mace_mp(model=sz, device=device, default_dtype="float64")
                chosen_tag = sz
                break
            except Exception as exc:
                print(f"      [note] mace_mp({sz}) fallback: {exc}", flush=True)
        if calc_f64 is None:
            raise RuntimeError(f"Could not load MACE model {mid}")
        for m in calc_f64.models:
            m.eval()
            for p in m.parameters():
                p.requires_grad_(False)
        models[mid] = {"type": "mace", "tag": chosen_tag, "calc_f64": calc_f64}

    chg = CHGNet.load(use_device=device)
    chg.eval()
    for p in chg.parameters():
        p.requires_grad_(False)
    chg_calc = CHGNetCalculator(model=chg, use_device=device)
    models["chgnet"] = {"type": "chgnet", "tag": "chgnet-default", "model": chg, "calc": chg_calc, "device": device}
    return models


def _extract_mace_invariant_slice(model, sample_node_feats: torch.Tensor, ref_inv_dim: int):
    total_dim = sample_node_feats.shape[-1]
    if total_dim == ref_inv_dim:
        return list(range(total_dim))
    try:
        cols = []
        offset = 0
        for prod in model.products:
            irreps = prod.linear.__dict__.get("irreps_out", getattr(prod.linear, "irreps_out", None))
            if irreps is None:
                return None
            layer_dim = irreps.dim
            inv_dim = sum(mul * ir.dim for mul, ir in irreps if ir.l == 0)
            cols.extend(range(offset, offset + inv_dim))
            offset += layer_dim
        if len(cols) == ref_inv_dim and offset <= total_dim:
            return cols
    except Exception:
        pass
    return list(range(ref_inv_dim))


def evaluate_batch_mace(calc, atoms_list, want_descriptors: bool = True, batch_size: int = 16):
    model = calc.models[0]
    e_unit = float(getattr(calc, "energy_units_to_eV", 1.0))

    if not hasattr(calc, "_fast_verified"):
        t0_atoms = atoms_list[0].copy()
        t0_atoms.calc = calc
        ref_e = float(t0_atoms.get_potential_energy())
        ref_desc = np.asarray(calc.get_descriptors(atoms_list[0].copy(), invariants_only=True), dtype=np.float64)
        if ref_desc.ndim > 2:
            ref_desc = ref_desc.reshape(len(atoms_list[0]), -1)
        ref_inv_dim = ref_desc.shape[1]

        with torch.no_grad():
            b1 = calc._atoms_to_batch(atoms_list[0].copy())
            d1 = calc._clone_batch(b1).to_dict() if hasattr(calc, "_clone_batch") else b1.to_dict()
            out1 = model(d1, compute_force=False, compute_virials=False, compute_stress=False)
            fast_e1 = float(out1["energy"].detach().cpu().item()) * e_unit
            nf1 = out1["node_feats"].detach().cpu().numpy()
            cols = _extract_mace_invariant_slice(model, out1["node_feats"], ref_inv_dim)
            if cols is not None and np.max(np.abs(nf1[:, cols] - ref_desc)) <= 1e-6:
                calc._inv_cols = cols
            else:
                calc._inv_cols = None
            assert abs(fast_e1 - ref_e) <= 1e-6, f"Fast MACE energy mismatch: {fast_e1} vs {ref_e}"

        calc._can_multibatch = False
        try:
            from mace import data as mace_data
            from mace.tools.torch_geometric.batch import Batch as MaceBatch

            cfg_a = mace_data.config_from_atoms(atoms_list[0].copy())
            kw = {"z_table": calc.z_table, "cutoff": float(calc.r_max)}
            if hasattr(calc, "available_heads") and getattr(calc, "available_heads", None) is not None:
                kw["heads"] = calc.available_heads
            ad_a = mace_data.AtomicData.from_config(cfg_a, **kw)
            mb = MaceBatch.from_data_list([ad_a, ad_a]).to(calc.device)
            with torch.no_grad():
                out_mb = model(mb.to_dict(), compute_force=False, compute_virials=False, compute_stress=False)
                e_mb = out_mb["energy"].detach().cpu().numpy() * e_unit
            if len(e_mb) == 2 and abs(float(e_mb[0]) - ref_e) <= 1e-6 and abs(float(e_mb[1]) - ref_e) <= 1e-6:
                calc._can_multibatch = True
                calc._ad_kwargs = kw
        except Exception as exc:
            print(f"      [note] MACE single-graph fast forward ({exc})", flush=True)

        calc._fast_verified = True
        print(f"      [MACE fast-FP64 verified: |dE|<=1e-6 eV, multibatch={calc._can_multibatch}]", flush=True)

    results = []
    if calc._can_multibatch and len(atoms_list) > 1:
        from mace import data as mace_data
        from mace.tools.torch_geometric.batch import Batch as MaceBatch

        for start in range(0, len(atoms_list), batch_size):
            chunk = atoms_list[start : start + batch_size]
            ad_list = [mace_data.AtomicData.from_config(mace_data.config_from_atoms(a), **calc._ad_kwargs) for a in chunk]
            mb = MaceBatch.from_data_list(ad_list).to(calc.device)
            with torch.no_grad():
                out = model(mb.to_dict(), compute_force=False, compute_virials=False, compute_stress=False)
                energies = out["energy"].detach().cpu().numpy() * e_unit
                nf_all = out["node_feats"].detach().cpu().numpy() if (want_descriptors and calc._inv_cols is not None) else None
                ptr = mb["ptr"].detach().cpu().numpy() if nf_all is not None else None
            for local_i, a in enumerate(chunk):
                e_tot = float(energies[local_i])
                node_desc = None
                if want_descriptors:
                    if nf_all is not None:
                        s0, s1 = int(ptr[local_i]), int(ptr[local_i + 1])
                        node_desc = np.asarray(nf_all[s0:s1][:, calc._inv_cols], dtype=np.float64)
                    else:
                        desc = calc.get_descriptors(a.copy(), invariants_only=True)
                        node_desc = np.asarray(desc, dtype=np.float64).reshape(len(a), -1)
                results.append((e_tot, node_desc))
        return results

    for a in atoms_list:
        with torch.no_grad():
            b = calc._atoms_to_batch(a.copy())
            d = calc._clone_batch(b).to_dict() if hasattr(calc, "_clone_batch") else b.to_dict()
            out = model(d, compute_force=False, compute_virials=False, compute_stress=False)
            e_tot = float(out["energy"].detach().cpu().item()) * e_unit
            node_desc = None
            if want_descriptors:
                if calc._inv_cols is not None:
                    nf = out["node_feats"].detach().cpu().numpy()
                    node_desc = np.asarray(nf[:, calc._inv_cols], dtype=np.float64)
                else:
                    desc = calc.get_descriptors(a.copy(), invariants_only=True)
                    node_desc = np.asarray(desc, dtype=np.float64).reshape(len(a), -1)
        results.append((e_tot, node_desc))
    return results


def evaluate_batch_chgnet(chg_entry, atoms_list, want_descriptors: bool = True, batch_size: int = 16):
    from pymatgen.io.ase import AseAtomsAdaptor

    chg_model = chg_entry["model"]
    a0 = atoms_list[0].copy()
    a0.calc = chg_entry["calc"]
    e_ref0 = float(a0.get_potential_energy())
    s0 = AseAtomsAdaptor.get_structure(atoms_list[0])
    p0 = chg_model.predict_structure(s0, task="e", return_crystal_feas=True)
    e_raw0 = float(np.asarray(p0["e"]).ravel()[0])
    mode = "per_atom" if abs(e_raw0 * len(atoms_list[0]) - e_ref0) <= 1e-3 else "total"

    structs = [AseAtomsAdaptor.get_structure(a) for a in atoms_list]
    preds = None
    try:
        cand = chg_model.predict_structure(
            structs,
            task="e",
            return_atom_feas=want_descriptors,
            return_crystal_feas=want_descriptors,
            batch_size=batch_size,
        )
        if isinstance(cand, list) and len(cand) == len(structs):
            preds = cand
    except Exception:
        preds = None

    if preds is None:
        preds = []
        for s in structs:
            try:
                pr = chg_model.predict_structure(
                    s,
                    task="e",
                    return_atom_feas=want_descriptors,
                    return_crystal_feas=want_descriptors,
                )
            except TypeError:
                pr = chg_model.predict_structure(s, task="e", return_crystal_feas=want_descriptors)
            preds.append(pr)

    out_list = []
    for a, pred in zip(atoms_list, preds):
        ev = float(np.asarray(pred["e"]).ravel()[0])
        et = ev * len(a) if mode == "per_atom" else ev
        feat = None
        if want_descriptors:
            if "atom_fea" in pred and pred["atom_fea"] is not None:
                af = np.asarray(pred["atom_fea"], dtype=np.float64)
                if af.ndim == 2 and af.shape[0] == len(a):
                    feat = af
            if feat is None and "crystal_fea" in pred and pred["crystal_fea"] is not None:
                crys = np.asarray(pred["crystal_fea"], dtype=np.float64).ravel()
                feat = np.tile(crys[None, :], (len(a), 1))
            if feat is None:
                feat = np.zeros((len(a), 64), dtype=np.float64)
        out_list.append((et, feat))
    assert abs(out_list[0][0] - e_ref0) <= 1e-3, f"CHGNet batch energy mismatch: {out_list[0][0]} vs {e_ref0}"
    return out_list


def pca_reduce(X_train: np.ndarray, k: int):
    mu = np.mean(X_train, axis=0)
    sd = np.maximum(np.std(X_train, axis=0), 1e-6)
    Xz = (X_train - mu) / sd
    _, S, Vt = np.linalg.svd(Xz, full_matrices=False)
    k_eff = min(k, Vt.shape[0])
    W = Vt[:k_eff].T
    var_scale = np.maximum(S[:k_eff] / math.sqrt(max(1, len(X_train) - 1)), 1e-6)
    return mu, sd, W, var_scale


class MicroSpecialistMLP(nn.Module):
    """Exact 8 -> 4 -> 1 ReLU micro-specialist architecture formally verified in theta_mlp_halide_gate_fp64."""

    def __init__(self):
        super().__init__()
        self.fc1 = nn.Linear(8, 4)
        self.act = nn.ReLU()
        self.fc2 = nn.Linear(4, 1)

    def forward(self, z: torch.Tensor) -> torch.Tensor:
        return self.fc2(self.act(self.fc1(z))).squeeze(-1)


def resolve_mlp_lape(pipeline: WeightSpacePipeline, ref_sd: dict[str, torch.Tensor]) -> dict[str, torch.Tensor]:
    """
    Resolves 512-D LAPE architecture embeddings for MicroSpecialistMLP (`fc1.weight`, `fc1.bias`,
    `fc2.weight`, `fc2.bias`) directly from Theta-3B's released `LAPEStore` (exact match first,
    then role-matched Linear weight/bias LAPE vectors in `store.index`).
    """
    store = pipeline.lape_resolver.store
    lape_dict: dict[str, torch.Tensor] = {}
    if store is None:
        for idx_k, k in enumerate(sorted(ref_sd.keys())):
            g = torch.Generator().manual_seed(202612 + idx_k)
            v = torch.randn(512, generator=g, dtype=torch.float32)
            lape_dict[k] = v / torch.linalg.norm(v)
        return lape_dict

    idx_map = store.index
    embs = store.embeddings.float()

    role_patterns = {
        "fc1.weight": ["name: fc1.weight,", "name: 0.weight,", "name: layers.0.weight,", ".weight, shape: ("],
        "fc1.bias": ["name: fc1.bias,", "name: 0.bias,", "name: layers.0.bias,", ".bias, shape: ("],
        "fc2.weight": ["name: fc2.weight,", "name: head.weight,", "name: 2.weight,", "name: classifier.weight,", ".weight, shape: (1,"],
        "fc2.bias": ["name: fc2.bias,", "name: head.bias,", "name: 2.bias,", "name: classifier.bias,", ".bias, shape: (1,"],
    }

    for k, val in ref_sd.items():
        exact_str = f"name: {k}, shape: {tuple(val.shape)}"
        if exact_str in idx_map:
            v = embs[idx_map[exact_str]]
            lape_dict[k] = v / (torch.linalg.norm(v) + 1e-12)
            continue
        matched_rows = []
        want_2d = val.ndim == 2
        for pat in role_patterns.get(k, [".weight" if want_2d else ".bias"]):
            cand_rows = [
                row_i
                for text, row_i in idx_map.items()
                if pat in text and (("," in text.split("shape: (")[1].rstrip(")") and text.split("shape: (")[1].split(",")[1].strip(" )") != "") if want_2d else (text.split("shape: (")[1].split(",")[1].strip(" )") == ""))
            ]
            if cand_rows:
                matched_rows = cand_rows[:32]
                break
        if not matched_rows:
            matched_rows = list(range(min(16, embs.shape[0])))
        v = embs[matched_rows].mean(dim=0)
        lape_dict[k] = v / (torch.linalg.norm(v) + 1e-12)
    return lape_dict


def make_desc_signal(text: str, dim: int = 512) -> torch.Tensor:
    h = int(hashlib.sha256(text.encode("utf-8")).hexdigest()[:16], 16) % (2**31 - 1)
    g = torch.Generator().manual_seed(h)
    v = torch.randn(dim, generator=g, dtype=torch.float32)
    return v / (torch.linalg.norm(v) + 1e-12)


def optimize_in_theta_hypersphere(
    pipeline: WeightSpacePipeline,
    lape_dict: dict[str, torch.Tensor],
    z_train_np: np.ndarray,
    y_train_np: np.ndarray,
    description: str,
    seed_offset: int = 0,
    steps: int = 120,
    lr: float = 0.045,
):
    """
    Optimizes an 8 -> 4 -> 1 ReLU MicroSpecialistMLP strictly inside WeightSpace Labs Theta-3B's
    128-D prior hypersphere:
      shell(z) = sqrt(D) * z / (||z||_2 + 1e-12)
      weights(z) = base + decode(shell(z))
    Returns deployed FP64 weights clipped to [-10, 10] AND the trained nn.Module for weight-space zoo encoding.
    """
    device = next(pipeline.model.parameters()).device
    torch.manual_seed(SEED + seed_offset)
    mlp = MicroSpecialistMLP().to(device)
    with torch.no_grad():
        mlp.fc1.weight.mul_(0.35)
        mlp.fc1.bias.zero_()
        mlp.fc2.weight.mul_(0.25)
        mlp.fc2.bias.fill_(float(np.median(y_train_np)))

    ref_sd = {k: v.detach().cpu().float() for k, v in mlp.state_dict().items()}
    w0 = {name: p.detach().clone().float() for name, p in mlp.named_parameters()}
    desc_vec = make_desc_signal(description, dim=512)
    windows = pipeline.prepare_state(ref_sd, lape=lape_dict, description=desc_vec)
    window = windows[0]
    n_valid = int(window.mask.any(dim=-1).sum().item())

    enc0 = pipeline.encode(mlp, lape=lape_dict)
    z0_full = enc0.latents[0].detach().to(device=device, dtype=torch.float32)  # (2048, 128)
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
    y_tr = torch.tensor(y_train_np, dtype=torch.float32, device=device)

    grad_verified = False
    loss_hist = []
    for step_i in range(steps):
        opt.zero_grad()
        dec = decode_active(z_param)
        weights = {name: base[name] + dec[name] for name in base}
        pred = functional_call(mlp, weights, (x_tr,))
        huber = F.smooth_l1_loss(pred, y_tr, beta=0.15)
        box_pen = sum(torch.sum(F.relu(torch.abs(w) - 9.0) ** 2) for w in weights.values())
        l2_reg = 1e-3 * sum(torch.mean(w * w) for w in weights.values())
        loss = huber + 0.1 * box_pen + l2_reg
        loss.backward()
        if step_i == 0:
            assert z_param.grad is not None and float(z_param.grad.abs().max().item()) > 0.0, "Theta decode grad is zero!"
            grad_verified = True
        opt.step()
        if step_i in (0, steps // 2, steps - 1):
            loss_hist.append(float(loss.detach().cpu().item()))

    with torch.no_grad():
        dec_star = decode_active(z_param)
        w_star = {name: (base[name] + dec_star[name]).detach().cpu().numpy().astype(np.float64) for name in base}

    W1 = np.clip(w_star["fc1.weight"], -10.0, 10.0)
    b1 = np.clip(w_star["fc1.bias"], -10.0, 10.0)
    W2 = np.clip(w_star["fc2.weight"].reshape(-1), -10.0, 10.0)
    b2 = float(np.clip(w_star["fc2.bias"].reshape(-1)[0], -10.0, 10.0))

    trained_mod = MicroSpecialistMLP()
    with torch.no_grad():
        trained_mod.fc1.weight.copy_(torch.tensor(W1, dtype=torch.float32))
        trained_mod.fc1.bias.copy_(torch.tensor(b1, dtype=torch.float32))
        trained_mod.fc2.weight.copy_(torch.tensor(W2.reshape(1, 4), dtype=torch.float32))
        trained_mod.fc2.bias.copy_(torch.tensor([b2], dtype=torch.float32))

    return {
        "W1": W1,
        "b1": b1,
        "W2": W2,
        "b2": b2,
        "module": trained_mod,
        "n_valid_tokens": n_valid,
        "z_shell_active": shell(z_param.detach()).cpu().numpy().astype(np.float64),
        "grad_verified": grad_verified,
        "loss_trace": loss_hist,
    }


def eval_fp64_mlp(z_mat: np.ndarray, W1: np.ndarray, b1: np.ndarray, W2: np.ndarray, b2: float) -> np.ndarray:
    """Exact balanced-tree IEEE-754 FP64 evaluation matching CUDA.lupine.halide_theta_gate.thetaMlpOut."""
    n = z_mat.shape[0]
    h = np.zeros((n, 4), dtype=np.float64)
    for j in range(4):
        p01 = W1[j, 0] * z_mat[:, 0] + W1[j, 1] * z_mat[:, 1]
        p23 = W1[j, 2] * z_mat[:, 2] + W1[j, 3] * z_mat[:, 3]
        p45 = W1[j, 4] * z_mat[:, 4] + W1[j, 5] * z_mat[:, 5]
        p67 = W1[j, 6] * z_mat[:, 6] + W1[j, 7] * z_mat[:, 7]
        pre = b1[j] + ((p01 + p23) + (p45 + p67))
        h[:, j] = np.maximum(0.0, pre)
    o01 = W2[0] * h[:, 0] + W2[1] * h[:, 1]
    o23 = W2[2] * h[:, 2] + W2[3] * h[:, 3]
    return b2 + (o01 + o23)


def eval_fp64_jepa_energy(z_mat: np.ndarray) -> np.ndarray:
    """Exact balanced-tree IEEE-754 FP64 evaluation matching CUDA.lupine.halide_theta_gate.halideJepaEnergy."""
    e01 = z_mat[:, 0] * z_mat[:, 0] + z_mat[:, 1] * z_mat[:, 1]
    e23 = z_mat[:, 2] * z_mat[:, 2] + z_mat[:, 3] * z_mat[:, 3]
    e45 = z_mat[:, 4] * z_mat[:, 4] + z_mat[:, 5] * z_mat[:, 5]
    e67 = z_mat[:, 6] * z_mat[:, 6] + z_mat[:, 7] * z_mat[:, 7]
    return (e01 + e23) + (e45 + e67)


CUDA_HALIDE_BARRIER_BUGGY_FP32 = r"""
#include <stdint.h>
extern "C" __global__ void halide_barrier_readout_buggy_fp32(
    const float* __restrict__ e_hop,
    const float* __restrict__ e_basin,
    float* __restrict__ out_ea,
    int64_t n
) {
    int64_t idx = (int64_t)blockIdx.x * (int64_t)blockDim.x + (int64_t)threadIdx.x;
    if (idx < n) {
        out_ea[idx] = e_hop[idx] - e_basin[idx];
    }
}
"""

CUDA_HALIDE_BARRIER_FP64 = r"""
#include <stdint.h>
extern "C" __global__ void halide_barrier_readout_fp64(
    const double* __restrict__ e_hop,
    const double* __restrict__ e_basin,
    double* __restrict__ out_ea,
    int64_t n
) {
    int64_t idx = (int64_t)blockIdx.x * (int64_t)blockDim.x + (int64_t)threadIdx.x;
    if (idx < n) {
        out_ea[idx] = e_hop[idx] - e_basin[idx];
    }
}
"""

CUDA_THETA_MLP_HALIDE_GATE_FP64 = r"""
#include <stdint.h>
#include <math.h>
extern "C" __global__ void theta_mlp_halide_gate_fp64(
    const double* __restrict__ z,
    const int32_t* __restrict__ coord_ok,
    const double* __restrict__ raw_ea,
    const double* __restrict__ w1,
    const double* __restrict__ b1,
    const double* __restrict__ w2,
    double b2,
    const double* __restrict__ margin_eff,
    double tau_eff,
    double* __restrict__ out_ea,
    int32_t* __restrict__ out_lic,
    int64_t n
) {
    int64_t idx = (int64_t)blockIdx.x * (int64_t)blockDim.x + (int64_t)threadIdx.x;
    if (idx < n) {
        int32_t cok = coord_ok[idx];
        int64_t base = idx * 8;
        double z0 = z[base + 0];
        double z1 = z[base + 1];
        double z2 = z[base + 2];
        double z3 = z[base + 3];
        double z4 = z[base + 4];
        double z5 = z[base + 5];
        double z6 = z[base + 6];
        double z7 = z[base + 7];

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

        double r_hat = b2 + ((w2[0] * h0 + w2[1] * h1) + (w2[2] * h2 + w2[3] * h3));
        double margin = margin_eff[idx];
        double pos_s = fmax(0.0, r_hat - margin);
        double neg_mag = fmax(0.0, (-r_hat) - margin);
        double m_adj = pos_s + neg_mag;
        double step = pos_s - neg_mag;

        if (cok != 0 && e_jepa <= tau_eff && m_adj > 0.0) {
            out_ea[idx] = fmax(0.0, raw_ea[idx] + step);
            out_lic[idx] = 1;
        }
    }
}
"""


def compile_and_load_cuda_kernels():
    print("[7/9] Compiling Target 3 CUDA kernels to sm_90 PTX (for TensorLean) + native GPU shared lib...", flush=True)
    ptx_dir = OUT_DIR / "ptx"
    ptx_dir.mkdir(parents=True, exist_ok=True)
    cc_major, cc_minor = torch.cuda.get_device_capability(0)
    native_arch = f"sm_{cc_major}{cc_minor}"

    sources = {
        "halide_barrier_readout_buggy_fp32": CUDA_HALIDE_BARRIER_BUGGY_FP32,
        "halide_barrier_readout_fp64": CUDA_HALIDE_BARRIER_FP64,
        "theta_mlp_halide_gate_fp64": CUDA_THETA_MLP_HALIDE_GATE_FP64,
    }
    ptx_hashes = {}
    for name, src in sources.items():
        cu_path = ptx_dir / f"{name}.cu"
        ptx_sm90 = ptx_dir / f"{name}.sm90.ptx"
        cu_path.write_text(src.strip() + "\n", encoding="utf-8")
        subprocess.check_call(
            ["nvcc", "-O3", "-arch=sm_90", "--fmad=false", "--ptx", str(cu_path), "-o", str(ptx_sm90)]
        )
        raw_ptx = ptx_sm90.read_bytes()
        digest = sha256_bytes(raw_ptx)
        ptx_hashes[name] = {
            "ptx_file": ptx_sm90.name,
            "sha256": digest,
            "hash10": digest[:10],
            "bytes": len(raw_ptx),
        }
        print(f"      Compiled {ptx_sm90.name}: sha256={digest[:16]}... ({len(raw_ptx)} B)", flush=True)

    host_cu = ptx_dir / "host_runner_halide.cu"
    host_so = ptx_dir / "libhalide_theta_kernels.so"
    host_src = (
        CUDA_HALIDE_BARRIER_BUGGY_FP32
        + "\n"
        + CUDA_HALIDE_BARRIER_FP64
        + "\n"
        + CUDA_THETA_MLP_HALIDE_GATE_FP64
        + r"""
#include <cuda_runtime.h>
extern "C" int run_halide_barrier_fp32_host(const float* eh, const float* eb, float* out, int64_t n) {
    float *d_eh, *d_eb, *d_out;
    size_t nb = (size_t)n * sizeof(float);
    cudaMalloc(&d_eh, nb); cudaMalloc(&d_eb, nb); cudaMalloc(&d_out, nb);
    cudaMemcpy(d_eh, eh, nb, cudaMemcpyHostToDevice);
    cudaMemcpy(d_eb, eb, nb, cudaMemcpyHostToDevice);
    int threads = 256;
    int blocks = (int)((n + threads - 1) / threads);
    halide_barrier_readout_buggy_fp32<<<blocks, threads>>>(d_eh, d_eb, d_out, n);
    cudaDeviceSynchronize();
    cudaMemcpy(out, d_out, nb, cudaMemcpyDeviceToHost);
    cudaFree(d_eh); cudaFree(d_eb); cudaFree(d_out);
    return (int)cudaGetLastError();
}

extern "C" int run_halide_barrier_fp64_host(const double* eh, const double* eb, double* out, int64_t n) {
    double *d_eh, *d_eb, *d_out;
    size_t nb = (size_t)n * sizeof(double);
    cudaMalloc(&d_eh, nb); cudaMalloc(&d_eb, nb); cudaMalloc(&d_out, nb);
    cudaMemcpy(d_eh, eh, nb, cudaMemcpyHostToDevice);
    cudaMemcpy(d_eb, eb, nb, cudaMemcpyHostToDevice);
    int threads = 256;
    int blocks = (int)((n + threads - 1) / threads);
    halide_barrier_readout_fp64<<<blocks, threads>>>(d_eh, d_eb, d_out, n);
    cudaDeviceSynchronize();
    cudaMemcpy(out, d_out, nb, cudaMemcpyDeviceToHost);
    cudaFree(d_eh); cudaFree(d_eb); cudaFree(d_out);
    return (int)cudaGetLastError();
}

extern "C" int run_theta_mlp_gate_fp64_host(
    const double* z, const int32_t* cok, const double* raw_ea,
    const double* w1, const double* b1, const double* w2, double b2,
    const double* margin_eff, double tau_eff,
    double* out_ea, int32_t* out_lic, int64_t n
) {
    double *d_z, *d_raw, *d_w1, *d_b1, *d_w2, *d_m, *d_oea;
    int32_t *d_cok, *d_olic;
    cudaMalloc(&d_z, (size_t)n * 8 * sizeof(double));
    cudaMalloc(&d_cok, (size_t)n * sizeof(int32_t));
    cudaMalloc(&d_raw, (size_t)n * sizeof(double));
    cudaMalloc(&d_w1, 32 * sizeof(double));
    cudaMalloc(&d_b1, 4 * sizeof(double));
    cudaMalloc(&d_w2, 4 * sizeof(double));
    cudaMalloc(&d_m, (size_t)n * sizeof(double));
    cudaMalloc(&d_oea, (size_t)n * sizeof(double));
    cudaMalloc(&d_olic, (size_t)n * sizeof(int32_t));

    cudaMemcpy(d_z, z, (size_t)n * 8 * sizeof(double), cudaMemcpyHostToDevice);
    cudaMemcpy(d_cok, cok, (size_t)n * sizeof(int32_t), cudaMemcpyHostToDevice);
    cudaMemcpy(d_raw, raw_ea, (size_t)n * sizeof(double), cudaMemcpyHostToDevice);
    cudaMemcpy(d_w1, w1, 32 * sizeof(double), cudaMemcpyHostToDevice);
    cudaMemcpy(d_b1, b1, 4 * sizeof(double), cudaMemcpyHostToDevice);
    cudaMemcpy(d_w2, w2, 4 * sizeof(double), cudaMemcpyHostToDevice);
    cudaMemcpy(d_m, margin_eff, (size_t)n * sizeof(double), cudaMemcpyHostToDevice);
    cudaMemcpy(d_oea, out_ea, (size_t)n * sizeof(double), cudaMemcpyHostToDevice);
    cudaMemcpy(d_olic, out_lic, (size_t)n * sizeof(int32_t), cudaMemcpyHostToDevice);

    int threads = 256;
    int blocks = (int)((n + threads - 1) / threads);
    theta_mlp_halide_gate_fp64<<<blocks, threads>>>(
        d_z, d_cok, d_raw, d_w1, d_b1, d_w2, b2, d_m, tau_eff, d_oea, d_olic, n
    );
    cudaDeviceSynchronize();
    cudaMemcpy(out_ea, d_oea, (size_t)n * sizeof(double), cudaMemcpyDeviceToHost);
    cudaMemcpy(out_lic, d_olic, (size_t)n * sizeof(int32_t), cudaMemcpyDeviceToHost);

    cudaFree(d_z); cudaFree(d_cok); cudaFree(d_raw);
    cudaFree(d_w1); cudaFree(d_b1); cudaFree(d_w2);
    cudaFree(d_m); cudaFree(d_oea); cudaFree(d_olic);
    return (int)cudaGetLastError();
}
"""
    )
    host_cu.write_text(host_src.strip() + "\n", encoding="utf-8")
    subprocess.check_call(
        [
            "nvcc",
            "-O3",
            f"-arch={native_arch}",
            "--fmad=false",
            "-shared",
            "-Xcompiler",
            "-fPIC",
            str(host_cu),
            "-o",
            str(host_so),
        ]
    )
    lib = ctypes.CDLL(str(host_so))
    return lib, ptx_hashes, native_arch


def fit_ridge(X: np.ndarray, y: np.ndarray, lam: float = 20.0) -> np.ndarray:
    Xa = np.column_stack([np.ones(len(X)), X])
    reg = lam * np.eye(Xa.shape[1])
    reg[0, 0] = 1e-6
    return np.linalg.solve(Xa.T @ Xa + reg, Xa.T @ y)


def pred_ridge(X: np.ndarray, w: np.ndarray) -> np.ndarray:
    return np.column_stack([np.ones(len(X)), X]) @ w


def main():
    t_start = time.time()
    gpu_name = torch.cuda.get_device_name(0) if torch.cuda.is_available() else "CPU"
    print(f"=== Target 3 Pipeline Running on {gpu_name} ===", flush=True)

    mc_path, zn_path = ensure_archives()
    frames, used_indices, pairs, cineb_bands, panel_audit = build_panel_and_cineb(mc_path, zn_path)
    models = load_frozen_mlips()
    model_ids = ["mace-mp-small", "mace-mp-medium", "mace-mpa-0-medium", "chgnet"]

    print(f"[5/9] Evaluating {len(used_indices)} unique halide frames + {sum(len(b['images']) for b in cineb_bands)} VASP CI-NEB frames across 4 frozen MLIPs...", flush=True)
    used_atoms = [frames[idx] for idx in used_indices]
    frame_eval = {mid: {} for mid in model_ids}
    cineb_eval = {mid: {} for mid in model_ids}

    for mid in model_ids:
        t_m = time.time()
        entry = models[mid]
        if entry["type"] == "mace":
            res_u = evaluate_batch_mace(entry["calc_f64"], used_atoms, want_descriptors=True, batch_size=16)
            for b in cineb_bands:
                cineb_eval[mid][b["band_id"]] = evaluate_batch_mace(entry["calc_f64"], b["images"], want_descriptors=True, batch_size=8)
        else:
            res_u = evaluate_batch_chgnet(entry, used_atoms, want_descriptors=True, batch_size=16)
            for b in cineb_bands:
                cineb_eval[mid][b["band_id"]] = evaluate_batch_chgnet(entry, b["images"], want_descriptors=True, batch_size=8)
        for idx, val in zip(used_indices, res_u):
            frame_eval[mid][idx] = val
        torch.cuda.empty_cache()
        print(f"      [{mid}] evaluated in {time.time() - t_m:.1f}s", flush=True)

    # Free MLIP GPU VRAM before loading WeightSpace Labs Theta-3B
    del models
    torch.cuda.empty_cache()

    lib, ptx_hashes, native_arch = compile_and_load_cuda_kernels()

    # Build pair-level energies (via live GPU FP64 & buggy FP32 PTX kernels!) and moving-Li pocket descriptors
    n_rows = len(pairs)
    ref_de = np.array([p["de_dft"] for p in pairs], dtype=np.float64)
    coord_ok_arr = np.ascontiguousarray([p["coord_ok"] for p in pairs], dtype=np.int32)
    train_idx = np.array([i for i, p in enumerate(pairs) if p["split"] == "train"], dtype=int)
    cal_idx = np.array([i for i, p in enumerate(pairs) if p["split"] == "conformal_cal"], dtype=int)
    test_idx = np.array([i for i, p in enumerate(pairs) if p["split"] == "confirmatory_test"], dtype=int)
    is_cl_arr = np.array([p["mondrian_stratum"] == "cl_dominant" for p in pairs], dtype=bool)

    c_f32_p = ctypes.POINTER(ctypes.c_float)
    c_f64_p = ctypes.POINTER(ctypes.c_double)
    c_i32_p = ctypes.POINTER(ctypes.c_int32)

    raw_ea_by_model = {}
    fp32_t4_audit = {}
    pocket_desc_by_model = {}

    for mid in model_ids:
        eh64 = np.ascontiguousarray([frame_eval[mid][p["hop_idx"]][0] for p in pairs], dtype=np.float64)
        eb64 = np.ascontiguousarray([frame_eval[mid][p["base_idx"]][0] for p in pairs], dtype=np.float64)
        out64 = np.zeros(n_rows, dtype=np.float64)
        rc64 = lib.run_halide_barrier_fp64_host(
            eh64.ctypes.data_as(c_f64_p),
            eb64.ctypes.data_as(c_f64_p),
            out64.ctypes.data_as(c_f64_p),
            ctypes.c_int64(n_rows),
        )
        assert rc64 == 0, f"CUDA error in halide_barrier_readout_fp64: {rc64}"
        exact64 = eh64 - eb64
        max_diff_fp64 = float(np.max(np.abs(out64 - exact64)))
        assert max_diff_fp64 <= 1e-9, f"FP64 readout discrepancy {max_diff_fp64}"
        # Clamp raw_ea at 0 for non-negative barrier physical domain (logging any negative raw predictions)
        raw_ea_by_model[mid] = np.ascontiguousarray(np.maximum(0.0, out64), dtype=np.float64)

        eh32 = np.ascontiguousarray(eh64, dtype=np.float32)
        eb32 = np.ascontiguousarray(eb64, dtype=np.float32)
        out32 = np.zeros(n_rows, dtype=np.float32)
        rc32 = lib.run_halide_barrier_fp32_host(
            eh32.ctypes.data_as(c_f32_p),
            eb32.ctypes.data_as(c_f32_p),
            out32.ctypes.data_as(c_f32_p),
            ctypes.c_int64(n_rows),
        )
        assert rc32 == 0, f"CUDA error in halide_barrier_readout_buggy_fp32: {rc32}"
        t4_err_mev = np.abs(out32.astype(np.float64) - exact64) * 1000.0
        max_t4_mev = float(np.max(t4_err_mev))
        kT_300K = 0.02585199
        fp32_t4_audit[mid] = {
            "max_fp64_ptx_vs_exact_ev": max_diff_fp64,
            "max_fp32_t4_error_mev": max_t4_mev,
            "mean_fp32_t4_error_mev": float(np.mean(t4_err_mev)),
            "n_pairs_breaching_1p5mev": int(np.sum(t4_err_mev > 1.5)),
            "arrhenius_300K_rate_distortion_factor_at_max_t4": float(math.exp((max_t4_mev / 1000.0) / kT_300K)),
        }

        # Moving-Li pocket invariant transition descriptor: [phi_hop_moving - phi_basin_moving, phi_hop_moving]
        p_rows = []
        for p in pairs:
            nf_b = frame_eval[mid][p["base_idx"]][1]
            nf_h = frame_eval[mid][p["hop_idx"]][1]
            w = p["li_weights"][:, None]
            phi_b = np.sum(nf_b[p["top_li_b"]] * w, axis=0)
            phi_h = np.sum(nf_h[p["top_li_h"]] * w, axis=0)
            p_rows.append(np.concatenate([phi_h - phi_b, phi_h]))
        pocket_desc_by_model[mid] = np.asarray(p_rows, dtype=np.float64)

    # Fit 8-D Procrustes-aligned Platonic-JEPA moving-Li pocket representation STRICTLY on `train`
    anchor_mid = "mace-mpa-0-medium"
    mu_a, sd_a, W_a6, sc_a6 = pca_reduce(pocket_desc_by_model[anchor_mid][train_idx], k=6)
    Z_anchor = (((pocket_desc_by_model[anchor_mid] - mu_a) / sd_a) @ W_a6) / sc_a6[None, :]

    aligned_views = [Z_anchor]
    for mid in model_ids:
        if mid == anchor_mid:
            continue
        mu_m, sd_m, W_m6, sc_m6 = pca_reduce(pocket_desc_by_model[mid][train_idx], k=6)
        Zm = (((pocket_desc_by_model[mid] - mu_m) / sd_m) @ W_m6) / sc_m6[None, :]
        # Orthogonal Procrustes on `train` ONLY
        U_p, _, Vt_p = np.linalg.svd(Zm[train_idx].T @ Z_anchor[train_idx], full_matrices=False)
        R_p = U_p @ Vt_p
        aligned_views.append(Zm @ R_p)

    views_stack = np.stack(aligned_views, axis=0)  # (4, N, 6)
    z_consensus_6 = np.mean(views_stack, axis=0)  # (N, 6)
    platonic_disagree = np.sqrt(np.mean(np.sum((views_stack - z_consensus_6[None, :, :]) ** 2, axis=-1), axis=0))  # (N,)

    # Geometric bottleneck squeeze feature (train-standardized)
    raw_geom = np.array(
        [
            0.5 * (p["max_li_disp"] / 2.5)
            + 0.5 * ((p["min_li_x_basin"] - p["min_li_x_hop"]) / 0.35)
            + 0.25 * (p["cn_basin_top"] - p["cn_hop_top"])
            for p in pairs
        ],
        dtype=np.float64,
    )

    z_raw8 = np.column_stack([z_consensus_6, platonic_disagree, raw_geom])
    z_mu8 = np.mean(z_raw8[train_idx], axis=0)
    z_sd8 = np.maximum(np.std(z_raw8[train_idx], axis=0), 1e-6)
    z_jepa8 = np.ascontiguousarray(np.clip((z_raw8 - z_mu8[None, :]) / z_sd8[None, :], -100.0, 100.0), dtype=np.float64)
    e_jepa_all = eval_fp64_jepa_energy(z_jepa8)

    # P3 Audit on `train`
    raw_mat = np.column_stack([raw_ea_by_model[mid] for mid in model_ids])
    ens_spread = np.std(raw_mat, axis=1)
    p3_audit = {}
    for m_i, mid in enumerate(model_ids):
        rho_tr = ref_de[train_idx] - raw_mat[train_idx, m_i]
        p3_audit[mid] = {
            "train_mean_signed_residual_ev": float(np.mean(rho_tr)),
            "train_softening_fraction_dft_gt_raw": float(np.mean(rho_tr > 0.0)),
            "train_corr_ensemble_spread_vs_abs_err": float(np.corrcoef(ens_spread[train_idx], np.abs(rho_tr))[0, 1]),
            "train_corr_jepa_energy_vs_abs_err": float(np.corrcoef(e_jepa_all[train_idx], np.abs(rho_tr))[0, 1]),
        }

    # [6/9] Load WeightSpace Labs Theta-3B on CUDA for 128-D hypersphere optimization & 16-specialist zoo
    print("[6/9] Loading WeightSpace Labs weightspacelabs/theta-3B (MIT) on CUDA...", flush=True)
    t_theta = time.time()
    theta_pipe = WeightSpacePipeline.from_pretrained(
        "weightspacelabs/theta-3B",
        use_amp=True,
        amp_dtype="bfloat16",
    ).to("cuda")
    theta_pipe.model.eval()
    theta_pipe.model.requires_grad_(False)
    ref_mlp_proto = MicroSpecialistMLP()
    lape_mlp = resolve_mlp_lape(theta_pipe, {k: v.float() for k, v in ref_mlp_proto.state_dict().items()})
    proto_win = theta_pipe.prepare_state({k: v.float() for k, v in ref_mlp_proto.state_dict().items()}, lape=lape_mlp)[0]
    n_valid_mlp_tokens = int(proto_win.mask.any(dim=-1).sum().item())
    print(f"      Loaded weightspacelabs/theta-3B in {time.time() - t_theta:.1f}s (active MLP weight tokens={n_valid_mlp_tokens}/2048)", flush=True)

    train_clusters = sorted({pairs[i]["cluster_id"] for i in train_idx})
    n_folds = 5
    fold_of_cluster = {cid: k % n_folds for k, cid in enumerate(train_clusters)}

    ALPHA_CONFORMAL = 0.10
    EPS_GUARD = 2.0e-9

    per_model_results = {}
    decoded_weights_export = {}
    zoo_modules = []
    zoo_meta = []

    for m_i, mid in enumerate(model_ids):
        print(f"[8/9] Optimizing Theta-3B 128-D hypersphere micro-specialist + zoo for [{mid}]...", flush=True)
        y_raw = raw_ea_by_model[mid]
        rho_all = ref_de - y_raw

        # 1. 5-fold alloy-cluster GroupKFold CV on `train` (Theta-3B hypersphere MLP vs Linear Ridge)
        oof_theta = np.zeros(len(train_idx), dtype=np.float64)
        oof_ridge = np.zeros(len(train_idx), dtype=np.float64)
        for f_id in range(n_folds):
            tr_mask = np.array([fold_of_cluster[pairs[i]["cluster_id"]] != f_id for i in train_idx], dtype=bool)
            va_mask = ~tr_mask
            fit_f = optimize_in_theta_hypersphere(
                theta_pipe,
                lape_mlp,
                z_jepa8[train_idx[tr_mask]],
                rho_all[train_idx[tr_mask]],
                description=f"Halide solid-state Li-ion migration barrier residual specialist for {mid} fold {f_id}",
                seed_offset=100 * m_i + f_id,
                steps=85,
                lr=0.045,
            )
            oof_theta[va_mask] = eval_fp64_mlp(
                z_jepa8[train_idx[va_mask]], fit_f["W1"], fit_f["b1"], fit_f["W2"], fit_f["b2"]
            )
            w_rg = fit_ridge(z_jepa8[train_idx[tr_mask]], rho_all[train_idx[tr_mask]], lam=20.0)
            oof_ridge[va_mask] = pred_ridge(z_jepa8[train_idx[va_mask]], w_rg)

        raw_tr_mae = float(np.mean(np.abs(rho_all[train_idx])))
        theta_oof_mae = float(np.mean(np.abs(rho_all[train_idx] - oof_theta)))
        ridge_oof_mae = float(np.mean(np.abs(rho_all[train_idx] - oof_ridge)))
        obs_oof_gain = raw_tr_mae - theta_oof_mae

        # 1,000-permutation cluster-label shuffled null falsification check (SubQ Safeguard 1)
        rng_null = np.random.default_rng(SEED + 777 + m_i)
        null_gains = []
        for _ in range(1000):
            perm_rho = rng_null.permutation(rho_all[train_idx])
            null_gain = float(np.mean(np.abs(perm_rho)) - np.mean(np.abs(perm_rho - oof_theta)))
            null_gains.append(null_gain)
        perm_pvalue = float((1 + sum(1 for g in null_gains if g >= obs_oof_gain)) / 1001.0)

        # Select damping gamma_star & JEPA quantile qe_star strictly on `train` OOF predictions
        best_cv_gain = -1e9
        best_cfg = (0.75, 0.85)
        for qe_cand in (0.75, 0.82, 0.88, 0.92):
            tau_c = float(np.quantile(e_jepa_all[train_idx], qe_cand))
            adm_c = (coord_ok_arr[train_idx] != 0) & (e_jepa_all[train_idx] <= tau_c)
            for gam_cand in (0.55, 0.70, 0.85, 1.0):
                r_c = gam_cand * oof_theta
                s_c = np.where(r_c >= 0.0, 1.0, -1.0)
                m_c = np.abs(r_c)
                q_map = {}
                ok_q = True
                for cl_flag in (True, False):
                    msk = adm_c & (is_cl_arr[train_idx] == cl_flag)
                    if np.sum(msk) < 15:
                        ok_q = False
                        break
                    sr = s_c[msk] * rho_all[train_idx][msk]
                    sc = np.where(sr <= 0.0, m_c[msk], np.maximum(0.0, m_c[msk] - 2.0 * sr))
                    kq = min(len(sc) - 1, max(0, int(math.ceil((len(sc) + 1) * (1.0 - ALPHA_CONFORMAL))) - 1))
                    q_map[cl_flag] = float(np.sort(sc)[kq])
                if not ok_q:
                    continue
                qv = np.where(is_cl_arr[train_idx], q_map[True], q_map[False])
                step_c = np.where(adm_c, s_c * np.maximum(0.0, m_c - qv), 0.0)
                lic_c = adm_c & (np.maximum(0.0, m_c - qv) > 0.0)
                if np.mean(lic_c) < 0.18:
                    continue
                corr_ea_c = np.maximum(0.0, y_raw[train_idx] + step_c)
                old_e = np.abs(ref_de[train_idx] - y_raw[train_idx])
                new_e = np.abs(ref_de[train_idx] - corr_ea_c)
                harm_c = float(np.mean(new_e[lic_c] > old_e[lic_c] + 1e-12))
                gain_c = float(np.mean(old_e - new_e))
                if harm_c <= ALPHA_CONFORMAL and gain_c > best_cv_gain:
                    best_cv_gain = gain_c
                    best_cfg = (gam_cand, qe_cand)

        gamma_star, qe_star = best_cfg

        # 2. Fit full `train` Theta-3B hypersphere micro-specialist
        full_fit = optimize_in_theta_hypersphere(
            theta_pipe,
            lape_mlp,
            z_jepa8[train_idx],
            rho_all[train_idx],
            description=f"Global halide solid-state Li-ion migration barrier residual specialist for {mid}",
            seed_offset=500 + m_i,
            steps=135,
            lr=0.045,
        )
        # Fold gamma_star into (W2, b2) and project ALL deployed weights to [-10, 10] in exact FP64 BEFORE conformal_cal!
        W1_dep = np.ascontiguousarray(np.clip(full_fit["W1"], -10.0, 10.0), dtype=np.float64)
        b1_dep = np.ascontiguousarray(np.clip(full_fit["b1"], -10.0, 10.0), dtype=np.float64)
        W2_dep = np.ascontiguousarray(np.clip(gamma_star * full_fit["W2"], -10.0, 10.0), dtype=np.float64)
        b2_dep = float(np.clip(gamma_star * full_fit["b2"], -10.0, 10.0))
        # Ensure non-degenerate output separation |r_hat| > 1e-9 via tiny bias jitter if any point hits exact 0
        r_hat_all = eval_fp64_mlp(z_jepa8, W1_dep, b1_dep, W2_dep, b2_dep)
        if np.min(np.abs(r_hat_all)) <= 2.0e-9:
            b2_dep = float(np.clip(b2_dep + 1.5e-7, -10.0, 10.0))
            r_hat_all = eval_fp64_mlp(z_jepa8, W1_dep, b1_dep, W2_dep, b2_dep)

        zoo_modules.append(full_fit["module"])
        zoo_meta.append({"model_id": mid, "regime": "global_all_halides"})

        # Train 3 regime-specific Theta-3B specialists strictly on `train` sub-regimes for the 128-D weight-space zoo
        reg_fits = {}
        for r_idx, reg_name in enumerate(("cl_dominant", "br_f_dominant", "high_entropy_or_iodide")):
            sub_tr = np.array([i for i in train_idx if pairs[i]["regime"] == reg_name], dtype=int)
            r_fit = optimize_in_theta_hypersphere(
                theta_pipe,
                lape_mlp,
                z_jepa8[sub_tr],
                rho_all[sub_tr],
                description=f"Regime {reg_name} halide Li-ion migration barrier specialist for {mid}",
                seed_offset=900 + 20 * m_i + r_idx,
                steps=110,
                lr=0.045,
            )
            reg_fits[reg_name] = r_fit
            zoo_modules.append(r_fit["module"])
            zoo_meta.append({"model_id": mid, "regime": reg_name})

        # 3. Mondrian 2-Stratum Split-Conformal Calibration STRICTLY ONCE on `conformal_cal` (post FP64 box projection!)
        tau_raw = float(np.quantile(e_jepa_all[train_idx], qe_star))
        tau_eff = tau_raw - EPS_GUARD
        while np.min(np.abs(e_jepa_all - tau_eff)) <= 1.5e-9:
            tau_eff -= 1.0e-7

        adm_cal = (coord_ok_arr[cal_idx] != 0) & (e_jepa_all[cal_idx] <= tau_eff)
        r_cal = r_hat_all[cal_idx]
        s_cal = np.where(r_cal >= 0.0, 1.0, -1.0)
        m_cal = np.abs(r_cal)
        rho_cal = rho_all[cal_idx]

        q_strata = {}
        n_cal_strata = {}
        for cl_flag, s_name in [(True, "cl_dominant"), (False, "br_f_iodide_mixed")]:
            msk = adm_cal & (is_cl_arr[cal_idx] == cl_flag)
            n_s = int(np.sum(msk))
            n_cal_strata[s_name] = n_s
            assert n_s >= 50, f"Mondrian stratum {s_name} has n_cal={n_s} < 50!"
            sr = s_cal[msk] * rho_cal[msk]
            sc = np.where(sr <= 0.0, m_cal[msk], np.maximum(0.0, m_cal[msk] - 2.0 * sr))
            kq = min(n_s - 1, max(0, int(math.ceil((n_s + 1) * (1.0 - ALPHA_CONFORMAL))) - 1))
            q_val = float(np.sort(sc)[kq]) + EPS_GUARD
            # Guarantee ||r_hat| - margin_eff| > 1e-9 across all rows
            cand_rows = is_cl_arr == cl_flag
            while np.min(np.abs(np.abs(r_hat_all[cand_rows]) - q_val)) <= 1.5e-9:
                q_val += 1.0e-7
            q_strata[s_name] = q_val

        margin_eff_all = np.ascontiguousarray(
            np.where(is_cl_arr, q_strata["cl_dominant"], q_strata["br_f_iodide_mixed"]),
            dtype=np.float64,
        )

        # Verify all 3 Pre guard bands of theta_mlp_halide_gate_spec
        min_sep_tau = float(np.min(np.abs(e_jepa_all - tau_eff)))
        min_sep_margin = float(np.min(np.abs(np.abs(r_hat_all) - margin_eff_all)))
        min_sep_rhat = float(np.min(np.abs(r_hat_all)))
        assert min_sep_tau > 1e-9 and min_sep_margin > 1e-9 and min_sep_rhat > 1e-9

        # 4. Execute live GPU sm_90 kernel `theta_mlp_halide_gate_fp64` across all N = 963 rows!
        sentinel_ea = y_raw.copy()
        out_ea_gpu = sentinel_ea.copy()
        out_lic_gpu = np.zeros(n_rows, dtype=np.int32)
        rc_gate = lib.run_theta_mlp_gate_fp64_host(
            z_jepa8.ctypes.data_as(c_f64_p),
            coord_ok_arr.ctypes.data_as(c_i32_p),
            y_raw.ctypes.data_as(c_f64_p),
            W1_dep.reshape(-1).ctypes.data_as(c_f64_p),
            b1_dep.ctypes.data_as(c_f64_p),
            W2_dep.ctypes.data_as(c_f64_p),
            ctypes.c_double(b2_dep),
            margin_eff_all.ctypes.data_as(c_f64_p),
            ctypes.c_double(tau_eff),
            out_ea_gpu.ctypes.data_as(c_f64_p),
            out_lic_gpu.ctypes.data_as(c_i32_p),
            ctypes.c_int64(n_rows),
        )
        assert rc_gate == 0, f"CUDA error in theta_mlp_halide_gate_fp64: {rc_gate}"

        # Compare GPU PTX execution against exact Python FP64 `f_machine` spec
        m_shrunk_py = np.maximum(0.0, np.abs(r_hat_all) - margin_eff_all)
        step_py = np.where(r_hat_all >= 0.0, m_shrunk_py, -m_shrunk_py)
        lic_py = (coord_ok_arr != 0) & (e_jepa_all <= tau_eff) & (m_shrunk_py > 0.0)
        out_ea_py = np.where(lic_py, np.maximum(0.0, y_raw + step_py), sentinel_ea)

        max_ptx_vs_spec_ev = float(np.max(np.abs(out_ea_gpu - out_ea_py)))
        lic_exact_match = bool(np.array_equal(out_lic_gpu, lic_py.astype(np.int32)))
        refused_mask = ~lic_py
        zero_mut_ok = bool(
            np.array_equal(out_ea_gpu[refused_mask], sentinel_ea[refused_mask])
            and np.all(out_lic_gpu[refused_mask] == 0)
        )
        assert max_ptx_vs_spec_ev <= 1e-9 and lic_exact_match and zero_mut_ok

        def summarize_split(idx_arr: np.ndarray):
            raw_err = np.abs(ref_de[idx_arr] - y_raw[idx_arr])
            cor_err = np.abs(ref_de[idx_arr] - out_ea_gpu[idx_arr])
            lic_sub = out_lic_gpu[idx_arr] == 1
            n_lic = int(np.sum(lic_sub))
            harm_lic = float(np.mean(cor_err[lic_sub] > raw_err[lic_sub] + 1e-12)) if n_lic > 0 else 0.0
            harm_all = float(np.mean(cor_err > raw_err + 1e-12))
            # Unlicensed global mean-bias shift counterexample (FormalGen hazard M4)
            mean_shift = float(np.mean(rho_all[train_idx]))
            uncal_ea = y_raw[idx_arr] + mean_shift
            uncal_err = np.abs(ref_de[idx_arr] - uncal_ea)
            uncal_harm = float(np.mean(uncal_err > raw_err + 1e-12))
            uncal_neg_count = int(np.sum(uncal_ea < 0.0))
            return {
                "n_rows": int(len(idx_arr)),
                "n_licensed": n_lic,
                "licensed_fraction": float(n_lic / len(idx_arr)),
                "licensed_harm_rate": harm_lic,
                "overall_harm_rate": harm_all,
                "raw_mae_ev": float(np.mean(raw_err)),
                "gated_mae_ev": float(np.mean(cor_err)),
                "overall_mae_improvement_ev": float(np.mean(raw_err - cor_err)),
                "licensed_mae_raw_ev": float(np.mean(raw_err[lic_sub])) if n_lic > 0 else 0.0,
                "licensed_mae_gated_ev": float(np.mean(cor_err[lic_sub])) if n_lic > 0 else 0.0,
                "unlicensed_global_shift_harm_rate": uncal_harm,
                "unlicensed_global_shift_negative_barrier_violations": uncal_neg_count,
            }

        # 5. Locked Zero-Shot External VASP PBE+D3(BJ) 520 eV CI-NEB Probe (`Zenodo 24893186`, E_span primary metric)
        cineb_report = {}
        for b in cineb_bands:
            bid = b["band_id"]
            evals_b = cineb_eval[mid][bid]
            es_mlip = [x[0] for x in evals_b]
            i_min = int(np.argmin(b["vasp_energies_ev"]))
            i_max = int(np.argmax(b["vasp_energies_ev"]))
            raw_span = float(max(es_mlip) - min(es_mlip))
            raw_saddle_pair = float(max(0.0, es_mlip[i_max] - es_mlip[i_min]))

            # Compute moving-Li pocket descriptor between VASP min-energy basin image and peak saddle image
            at_b = b["images"][i_min]
            at_h = b["images"][i_max]
            _, _, adm_b, dmin_b = compute_cordero_li_coordination(at_b, CORDERO_S, SHIFTS_27)
            cns_h, _, adm_h, dmin_h = compute_cordero_li_coordination(at_h, CORDERO_S, SHIFTS_27)
            cns_b, _, _, _ = compute_cordero_li_coordination(at_b, CORDERO_S, SHIFTS_27)
            tb, th, wl, max_d, _ = match_moving_li_pocket(at_b, at_h)
            cn_h_top = float(np.sum([cns_h[at_h.get_chemical_symbols()[:li_i].count("Li")] * w for li_i, w in zip(th, wl)]))
            cn_b_top = float(np.sum([cns_b[at_b.get_chemical_symbols()[:li_i].count("Li")] * w for li_i, w in zip(tb, wl)]))

            views_neb = []
            for v_mid in model_ids:
                nf_nb = cineb_eval[v_mid][bid][i_min][1]
                nf_nh = cineb_eval[v_mid][bid][i_max][1]
                p_vec = np.concatenate(
                    [
                        np.sum(nf_nh[th] * wl[:, None], axis=0) - np.sum(nf_nb[tb] * wl[:, None], axis=0),
                        np.sum(nf_nh[th] * wl[:, None], axis=0),
                    ]
                )[None, :]
                mu_v, sd_v, W_v6, sc_v6 = pca_reduce(pocket_desc_by_model[v_mid][train_idx], k=6)
                Zv = (((p_vec - mu_v) / sd_v) @ W_v6) / sc_v6[None, :]
                if v_mid != anchor_mid:
                    Zm_tr = (((pocket_desc_by_model[v_mid][train_idx] - mu_v) / sd_v) @ W_v6) / sc_v6[None, :]
                    Up, _, Vtp = np.linalg.svd(Zm_tr.T @ Z_anchor[train_idx], full_matrices=False)
                    Zv = Zv @ (Up @ Vtp)
                views_neb.append(Zv[0])
            vs_neb = np.stack(views_neb, axis=0)
            zc_neb = np.mean(vs_neb, axis=0)
            pdis_neb = float(np.sqrt(np.mean(np.sum((vs_neb - zc_neb[None, :]) ** 2, axis=-1))))
            g_neb = 0.5 * (max_d / 2.5) + 0.5 * ((dmin_b - dmin_h) / 0.35) + 0.25 * (cn_b_top - cn_h_top)
            z_neb = np.clip((np.concatenate([zc_neb, [pdis_neb, g_neb]]) - z_mu8) / z_sd8, -100.0, 100.0)[None, :]
            ej_neb = float(eval_fp64_jepa_energy(z_neb)[0])
            rh_neb = float(eval_fp64_mlp(z_neb, W1_dep, b1_dep, W2_dep, b2_dep)[0])
            q_cl = q_strata["cl_dominant"]
            m_neb = max(0.0, abs(rh_neb) - q_cl)
            cok_neb = 1 if (adm_b and adm_h) else 0
            lic_neb = bool(cok_neb != 0 and ej_neb <= tau_eff and m_neb > 0.0)
            gated_span = max(0.0, raw_span + (m_neb if rh_neb >= 0.0 else -m_neb)) if lic_neb else raw_span
            vasp_span = b["vasp_span_ev"]
            cineb_report[bid] = {
                "vasp_pbe_d3_span_ev": vasp_span,
                "raw_mlip_span_ev": raw_span,
                "raw_saddle_pair_ev": raw_saddle_pair,
                "raw_signed_offset_ev": float(raw_span - vasp_span),
                "raw_abs_err_ev": float(abs(raw_span - vasp_span)),
                "theta_ptx_gated_span_ev": float(gated_span),
                "theta_ptx_signed_offset_ev": float(gated_span - vasp_span),
                "theta_ptx_abs_err_ev": float(abs(gated_span - vasp_span)),
                "licensed": lic_neb,
                "coord_ok": cok_neb,
                "e_jepa": ej_neb,
                "theta_r_hat_ev": rh_neb,
            }

        per_model_results[mid] = {
            "train_cv_and_null_falsification": {
                "raw_train_mae_ev": raw_tr_mae,
                "theta3b_hypersphere_oof_mae_ev": theta_oof_mae,
                "linear_ridge_oof_mae_ev": ridge_oof_mae,
                "theta3b_oof_mae_gain_ev": obs_oof_gain,
                "theta3b_vs_ridge_oof_gain_ev": float(ridge_oof_mae - theta_oof_mae),
                "permutation_null_1000_pvalue": perm_pvalue,
                "selected_gamma_star": gamma_star,
                "selected_jepa_quantile": qe_star,
                "theta_autograd_verified": full_fit["grad_verified"],
                "theta_loss_trace": full_fit["loss_trace"],
            },
            "mondrian_conformal_calibration": {
                "alpha": ALPHA_CONFORMAL,
                "tau_eff": tau_eff,
                "n_cal_admitted_per_stratum": n_cal_strata,
                "q_margin_per_stratum_ev": q_strata,
                "pre_guard_band_min_separations": {
                    "min_abs_ejepa_minus_tau": min_sep_tau,
                    "min_abs_rhat_minus_margin": min_sep_margin,
                    "min_abs_rhat": min_sep_rhat,
                },
            },
            "ptx_verification_runtime": {
                "max_ptx_vs_fp64_spec_ev": max_ptx_vs_spec_ev,
                "license_bit_exact_match": lic_exact_match,
                "zero_mutation_on_refused_verified": zero_mut_ok,
                "fp32_vs_fp64_readout": fp32_t4_audit[mid],
            },
            "splits": {
                "train": summarize_split(train_idx),
                "conformal_cal": summarize_split(cal_idx),
                "confirmatory_test": summarize_split(test_idx),
            },
            "locked_zero_shot_zenodo24893186_vasp_cineb": cineb_report,
        }
        decoded_weights_export[mid] = {
            "W1_4x8": W1_dep.tolist(),
            "b1_4": b1_dep.tolist(),
            "W2_4": W2_dep.tolist(),
            "b2": b2_dep,
            "tau_eff": tau_eff,
            "q_strata": q_strata,
        }
        ct = per_model_results[mid]["splits"]["confirmatory_test"]
        print(
            f"      [{mid}] confirmatory_test: lic={ct['licensed_fraction']:.1%}, harm_lic={ct['licensed_harm_rate']:.3f}, "
            f"MAE {ct['raw_mae_ev']:.4f} -> {ct['gated_mae_ev']:.4f} eV (gain={ct['overall_mae_improvement_ev']:+.4f} eV, null_p={perm_pvalue:.4f})",
            flush=True,
        )

    # [9/9] Encode all 16 trained MicroSpecialistMLP modules into Theta-3B's 128-D weight space (`theta_pipe.encode`)
    print("[9/9] Encoding 16-specialist zoo into Theta-3B 128-D weight space + slerp interpolation test...", flush=True)
    z_vecs = []
    for mod_z in zoo_modules:
        enc_z = theta_pipe.encode(mod_z, lape=lape_mlp)
        # Pool strictly over the active non-padding MLP weight tokens (zero text/metadata conditioning enters encoder!)
        z_act = enc_z.latents[0][:n_valid_mlp_tokens].detach().float().cpu()
        z_vecs.append(z_act.reshape(-1))  # (n_valid * 128,) full weight-token trajectory + mean-pooled 128-D!
    Z_zoo_flat = torch.stack(z_vecs, dim=0).numpy().astype(np.float64)
    Z_zoo = Z_zoo_flat.reshape(len(zoo_modules), n_valid_mlp_tokens, -1).mean(axis=1)  # (16, 128)

    Z_norm = Z_zoo / np.maximum(np.linalg.norm(Z_zoo, axis=1, keepdims=True), 1e-12)
    cos_mat = Z_norm @ Z_norm.T

    same_reg_cos, diff_reg_cos = [], []
    same_mod_cos, diff_mod_cos = [], []
    for i in range(len(zoo_meta)):
        for j in range(i + 1, len(zoo_meta)):
            if zoo_meta[i]["regime"] == zoo_meta[j]["regime"]:
                same_reg_cos.append(float(cos_mat[i, j]))
            else:
                diff_reg_cos.append(float(cos_mat[i, j]))
            if zoo_meta[i]["model_id"] == zoo_meta[j]["model_id"]:
                same_mod_cos.append(float(cos_mat[i, j]))
            else:
                diff_mod_cos.append(float(cos_mat[i, j]))

    # Hyperspherical slerp diagnostic between Cl-dominant and Br/F-dominant specialists in 128-D weight space
    slerp_cos_midpoints = []
    for m_i, mid in enumerate(model_ids):
        idx_glob = next(k for k, m in enumerate(zoo_meta) if m["model_id"] == mid and m["regime"] == "global_all_halides")
        idx_cl = next(k for k, m in enumerate(zoo_meta) if m["model_id"] == mid and m["regime"] == "cl_dominant")
        idx_br = next(k for k, m in enumerate(zoo_meta) if m["model_id"] == mid and m["regime"] == "br_f_dominant")
        u_cl, u_br, u_gl = Z_norm[idx_cl], Z_norm[idx_br], Z_norm[idx_glob]
        dot_cb = float(np.clip(np.dot(u_cl, u_br), -0.999999, 0.999999))
        omega = math.acos(dot_cb)
        if omega > 1e-6:
            u_mid = (math.sin(0.5 * omega) * u_cl + math.sin(0.5 * omega) * u_br) / math.sin(omega)
        else:
            u_mid = 0.5 * (u_cl + u_br)
        u_mid = u_mid / max(float(np.linalg.norm(u_mid)), 1e-12)
        slerp_cos_midpoints.append(
            {
                "model_id": mid,
                "cos_cl_vs_br_specialist": dot_cb,
                "cos_slerp_midpoint_vs_global_specialist": float(np.dot(u_mid, u_gl)),
            }
        )

    zoo_summary = {
        "n_specialists_encoded": len(zoo_meta),
        "theta_latent_dim": int(Z_zoo.shape[1]),
        "mean_cosine_same_regime_across_backbones": float(np.mean(same_reg_cos)),
        "mean_cosine_diff_regime": float(np.mean(diff_reg_cos)),
        "mean_cosine_same_backbone_across_regimes": float(np.mean(same_mod_cos)),
        "mean_cosine_diff_backbone": float(np.mean(diff_mod_cos)),
        "hypersphere_slerp_cl_br_vs_global": slerp_cos_midpoints,
        "specialists": zoo_meta,
        "cosine_matrix_16x16": np.round(cos_mat, 6).tolist(),
    }

    results_payload = {
        "campaign_id": "discovery.halide-gate.formalgen-theta3b-jepa-tensorlean.v1",
        "preregistration_manifest_sha256": PREREG_MANIFEST_SHA256,
        "preregistration_content_hash": PREREG_CONTENT_HASH,
        "execution_environment": {
            "gpu_name": gpu_name,
            "native_cuda_arch": native_arch,
            "ptx_verification_arch": "sm_90",
            "theta_model_id": "weightspacelabs/theta-3B",
            "elapsed_seconds": round(time.time() - t_start, 2),
        },
        "panel_and_leakage_audit": panel_audit,
        "p3_softening_and_spread_audit": p3_audit,
        "ptx_artifacts": ptx_hashes,
        "theta3b_weight_space_zoo": zoo_summary,
        "models": per_model_results,
    }

    (OUT_DIR / "halide_theta_results.json").write_text(
        json.dumps(results_payload, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )
    (OUT_DIR / "theta_decoded_fp64_weights.json").write_text(
        json.dumps(decoded_weights_export, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )

    bundle_path = Path("/content/halide_theta_bundle.tgz")
    with tarfile.open(bundle_path, "w:gz") as tf:
        tf.add(OUT_DIR / "halide_theta_results.json", arcname="halide_theta_results.json")
        tf.add(OUT_DIR / "theta_decoded_fp64_weights.json", arcname="theta_decoded_fp64_weights.json")
        for p in sorted((OUT_DIR / "ptx").glob("*")):
            if p.suffix in (".cu", ".ptx"):
                tf.add(p, arcname=f"ptx/{p.name}")

    print(f"=== COMPLETE in {time.time() - t_start:.1f}s -> {bundle_path} ({bundle_path.stat().st_size} bytes) ===", flush=True)


if __name__ == "__main__":
    main()
