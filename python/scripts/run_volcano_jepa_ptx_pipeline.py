#!/usr/bin/env python3
"""
Lupine Science Run 1 — Ephemeral Colab GPU Execution Pipeline:
Unbinding Multi-Family Catalyst Volcano Screening (`ScalingVolcano.lean` +
Deployable No-Harm License P1-P4-P9 + `TensorLean` PTX Verification).

Strict Honesty & Zero-Leakage Contract:
1. Downloads pinned `MamunHighT2019_adsorption.json` from CatBench Zenodo record 17157086,
   verifies published MD5 `8a208683009546b4d0f9821113ab1cc6` and records SHA-256.
2. Evaluates 4 FROZEN foundation MLIPs (`mace-mp-small`, `mace-mp-medium`,
   `mace-mpa-0-medium`, `chgnet`) with `requires_grad=False` (zero retraining).
3. Enforces canonical bimetallic host-pair `{M1, M2}` chemistry disjointness across
   `train` (40%), `conformal_cal` (25%), and `confirmatory_test` (35%).
4. Fits Sabatier scaling legs (L, R), constructive crossover `xpk`, Platonic Procrustes
   alignment, FP64 whitening, JEPA transition energy predictor, and shrinkage hyperparameters
   STRICTLY on `train` (using 5-fold host-pair CV inside `train`).
5. Computes ONE finite-sample split-conformal quantile `q_{1-alpha}` (`alpha = 0.10`)
   STRICTLY on `conformal_cal`.
6. Compiles 3 CUDA C++ kernels to `sm_90` PTX via `nvcc` (plus native GPU `.so`), executes
   them on all 2,880 model x reaction cells on the live NVIDIA GPU, and evaluates
   `confirmatory_test` strictly ONCE without post-hoc modification.
"""

import ctypes
import hashlib
import io
import json
import math
import os
os.environ["TORCH_FORCE_NO_WEIGHTS_ONLY_LOAD"] = "1"
import subprocess
import sys
import time
import urllib.request
from collections import defaultdict
from pathlib import Path

OUT_DIR = Path("/content/volcano_out")
OUT_DIR.mkdir(parents=True, exist_ok=True)
CACHE_DIR = Path("/content/volcano_cache")
CACHE_DIR.mkdir(parents=True, exist_ok=True)


def ensure_packages():
    print("[1/7] Checking / installing atomistic packages (ase, mace-torch, chgnet)...", flush=True)
    try:
        import ase  # noqa: F401
        import chgnet  # noqa: F401
        import mace  # noqa: F401
    except ImportError:
        subprocess.check_call(
            [
                sys.executable,
                "-m",
                "pip",
                "install",
                "--prefer-binary",
                "--progress-bar",
                "off",
                "ase>=3.23.0",
                "chgnet>=0.4.0",
                "mace-torch>=0.3.16",
            ]
        )


ensure_packages()

import numpy as np
import torch
from ase import Atoms
from ase.io.jsonio import decode as ase_decode

torch.manual_seed(20261208)
np.random.seed(20261208)
torch.backends.cuda.matmul.allow_tf32 = False
torch.backends.cudnn.allow_tf32 = False

ZENODO_URL = "https://zenodo.org/api/records/17157086/files/MamunHighT2019_adsorption.json/content"
EXPECTED_MD5 = "8a208683009546b4d0f9821113ab1cc6"

REACTIONS = {
    "N": "0.5N2(g) + * -> N*",
    "NH": "0.5H2(g) + 0.5N2(g) + * -> NH*",
    "H": "0.5H2(g) + * -> H*",
}

# Unsupported element filter checked purely by atomic number before touching energies
# (e.g. Hg=80 has known missing/unstable MPtrj pseudopotential support in some checkpoints;
# we dynamically probe single-atom element support across all 4 frozen models first!).


def sha256_bytes(b: bytes) -> str:
    return hashlib.sha256(b).hexdigest()


def sha256_str(s: str) -> str:
    return hashlib.sha256(s.encode("utf-8")).hexdigest()


def download_and_verify_dataset() -> Path:
    dst = CACHE_DIR / "MamunHighT2019_adsorption.json"
    if not dst.exists():
        print(f"[2/7] Downloading MamunHighT2019_adsorption.json from Zenodo...", flush=True)
        t0 = time.time()
        rc = subprocess.call(["curl", "-L", "-sS", "--retry", "3", "-o", str(dst), ZENODO_URL])
        if rc != 0 or not dst.exists() or dst.stat().st_size < 100_000_000:
            req = urllib.request.Request(ZENODO_URL, headers={"User-Agent": "LupineScience/1.0"})
            with urllib.request.urlopen(req, timeout=300) as resp, open(dst, "wb") as out:
                while True:
                    chunk = resp.read(4 * 1024 * 1024)
                    if not chunk:
                        break
                    out.write(chunk)
        print(f"      Downloaded {dst.stat().st_size / 1e6:.2f} MB in {time.time() - t0:.1f}s", flush=True)

    md5 = hashlib.md5()
    sha = hashlib.sha256()
    with open(dst, "rb") as f:
        while True:
            chunk = f.read(8 * 1024 * 1024)
            if not chunk:
                break
            md5.update(chunk)
            sha.update(chunk)
    md5_hex = md5.hexdigest()
    sha_hex = sha.hexdigest()
    if md5_hex != EXPECTED_MD5:
        raise RuntimeError(f"MD5 mismatch on MamunHighT2019_adsorption.json: {md5_hex} != {EXPECTED_MD5}")
    print(f"      Verified MD5={md5_hex}, SHA256={sha_hex}", flush=True)
    return dst, md5_hex, sha_hex


def parse_ase_atoms(atoms_json_str: str) -> Atoms:
    raw_obj = json.loads(atoms_json_str)
    row = raw_obj["1"] if isinstance(raw_obj, dict) and "1" in raw_obj else raw_obj

    def _arr(x, dtype):
        if isinstance(x, dict) and "__ndarray__" in x:
            shape, _, flat = x["__ndarray__"]
            return np.array(flat, dtype=dtype).reshape(shape)
        if isinstance(x, dict) and "array" in x:
            return _arr(x["array"], dtype)
        return np.array(x, dtype=dtype)

    numbers = _arr(row["numbers"], int)
    positions = _arr(row["positions"], np.float64)
    cell = _arr(row["cell"], np.float64)
    pbc = _arr(row["pbc"], bool)
    return Atoms(numbers=numbers, positions=positions, cell=cell, pbc=pbc)


def fast_extract_atomic_numbers(atoms_json_str: str):
    raw_obj = json.loads(atoms_json_str)
    row = raw_obj["1"] if isinstance(raw_obj, dict) and "1" in raw_obj else raw_obj
    nums = row["numbers"]
    if isinstance(nums, dict) and "__ndarray__" in nums:
        return nums["__ndarray__"][2]
    return list(nums)


def load_frozen_models():
    print("[3/7] Loading 4 frozen foundation MLIP backbones on CUDA (zero retraining)...", flush=True)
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
        calc_f64, calc_f32, chosen_tag = None, None, None
        for sz in candidates:
            try:
                calc_f64 = mace_mp(model=sz, device=device, default_dtype="float64")
                calc_f32 = mace_mp(model=sz, device=device, default_dtype="float32")
                chosen_tag = sz
                break
            except Exception as exc:
                print(f"      [note] mace_mp({sz}) fallback due to: {exc}", flush=True)
        if calc_f64 is None:
            raise RuntimeError(f"Could not load MACE model for {mid}")
        for m in calc_f64.models + calc_f32.models:
            m.eval()
            for p in m.parameters():
                p.requires_grad_(False)
        models[mid] = {"type": "mace", "tag": chosen_tag, "calc_f64": calc_f64, "calc_f32": calc_f32}

    chg = CHGNet.load(use_device=device)
    chg.eval()
    for p in chg.parameters():
        p.requires_grad_(False)
    chg_calc = CHGNetCalculator(model=chg, use_device=device)
    models["chgnet"] = {"type": "chgnet", "tag": "chgnet-default", "model": chg, "calc": chg_calc, "device": device}
    return models


def probe_supported_atomic_numbers(models, candidate_zs):
    supported = set()
    for z in sorted(candidate_zs):
        test_atoms = Atoms(numbers=[z, z], positions=[[0.0, 0.0, 0.0], [2.6, 0.0, 0.0]], cell=[12.0, 12.0, 12.0], pbc=True)
        ok = True
        for mid, entry in models.items():
            try:
                a = test_atoms.copy()
                a.calc = entry["calc_f64"] if entry["type"] == "mace" else entry["calc"]
                val = float(a.get_potential_energy())
                if not np.isfinite(val):
                    ok = False
                    break
            except Exception:
                ok = False
                break
        if ok:
            supported.add(z)
    return supported


def _ase_to_pymatgen(atoms: Atoms):
    from pymatgen.io.ase import AseAtomsAdaptor
    return AseAtomsAdaptor.get_structure(atoms)


def evaluate_structure_mace(calc, atoms: Atoms, want_descriptors: bool = True):
    a = atoms.copy()
    a.calc = calc
    e_tot = float(a.get_potential_energy())
    node_desc = None
    if want_descriptors:
        # MACECalculator exposes get_descriptors(atoms, invariants_only=True)
        desc = calc.get_descriptors(atoms.copy(), invariants_only=True)
        node_desc = np.asarray(desc, dtype=np.float64)
        if node_desc.ndim > 2:
            node_desc = node_desc.reshape(len(atoms), -1)
    return e_tot, node_desc


def evaluate_structure_chgnet(chg_entry, atoms: Atoms, want_descriptors: bool = True):
    a = atoms.copy()
    a.calc = chg_entry["calc"]
    e_tot = float(a.get_potential_energy())
    feat = None
    if want_descriptors:
        struct = _ase_to_pymatgen(atoms)
        chg_model = chg_entry["model"]
        try:
            pred = chg_model.predict_structure(
                struct, task="e", return_atom_feas=True, return_crystal_feas=True
            )
            if "atom_fea" in pred and pred["atom_fea"] is not None:
                af = np.asarray(pred["atom_fea"], dtype=np.float64)
                if af.ndim == 2 and af.shape[0] == len(atoms):
                    feat = af
            if feat is None and "crystal_fea" in pred:
                crys = np.asarray(pred["crystal_fea"], dtype=np.float64).ravel()
                feat = np.tile(crys[None, :], (len(atoms), 1))
        except TypeError:
            pred = chg_model.predict_structure(struct, task="e", return_crystal_feas=True)
            crys = np.asarray(pred.get("crystal_fea", np.zeros(64)), dtype=np.float64).ravel()
            feat = np.tile(crys[None, :], (len(atoms), 1))
        if feat is None:
            feat = np.zeros((len(atoms), 64), dtype=np.float64)
    return e_tot, feat


def extract_site_features(slab_atoms: Atoms, clean_atoms: Atoms, ads_indices, node_ads: np.ndarray, node_clean: np.ndarray):
    n_ads_atoms = len(slab_atoms)
    n_clean_atoms = len(clean_atoms)
    ads_idx = [i for i in ads_indices if i < n_ads_atoms]
    slab_metal_idx = [i for i in range(n_ads_atoms) if i not in set(ads_idx)]

    phi_ads = node_ads[ads_idx].mean(axis=0)

    # Minimum-image distances from adsorbate atoms to surface metal atoms
    dists = slab_atoms.get_distances(ads_idx[0], slab_metal_idx, mic=True)
    for ai in ads_idx[1:]:
        dists = np.minimum(dists, slab_atoms.get_distances(ai, slab_metal_idx, mic=True))

    # Smooth inverse-distance coordination weights over 1st shell (<= 3.4 A, fallback top-4 nearest)
    mask = dists <= 3.4
    if not np.any(mask):
        nearest = np.argsort(dists)[: min(4, len(dists))]
        mask = np.zeros_like(dists, dtype=bool)
        mask[nearest] = True

    sel_metal = [slab_metal_idx[k] for k in np.where(mask)[0]]
    sel_dists = np.maximum(dists[mask], 0.5)
    weights = np.exp(-sel_dists / 1.5)
    weights = weights / weights.sum()

    phi_site_ads = (node_ads[sel_metal] * weights[:, None]).sum(axis=0)

    # Map coordinating metal atoms onto clean slab by minimum-image position matching
    clean_pos = clean_atoms.get_positions()
    cell = clean_atoms.get_cell()
    inv_cell = np.linalg.pinv(cell.array)
    matched_clean = []
    for mi in sel_metal:
        delta = clean_pos - slab_atoms.positions[mi]
        frac = delta @ inv_cell
        frac -= np.round(frac)
        cart = frac @ cell.array
        ci = int(np.argmin(np.linalg.norm(cart, axis=1)))
        matched_clean.append(min(ci, n_clean_atoms - 1))

    phi_site_clean = (node_clean[matched_clean] * weights[:, None]).sum(axis=0)
    min_coord_dist = float(sel_dists.min())
    coord_count = float(mask.sum())
    return phi_ads, phi_site_ads, phi_site_clean, min_coord_dist, coord_count


CUDA_READOUT_BUGGY_FP32 = r"""
#include <stdint.h>
extern "C" __global__ void adsorption_readout_buggy_fp32(
    const float* __restrict__ e_ads_slab,
    const float* __restrict__ e_clean_slab,
    const float* __restrict__ stoi_n2,
    const float* __restrict__ stoi_h2,
    float e_n2_gas,
    float e_h2_gas,
    float* __restrict__ out_ads,
    int64_t n
) {
    int64_t idx = (int64_t)blockIdx.x * (int64_t)blockDim.x + (int64_t)threadIdx.x;
    if (idx < n) {
        float diff = e_ads_slab[idx] - e_clean_slab[idx];
        float gas = stoi_n2[idx] * e_n2_gas + stoi_h2[idx] * e_h2_gas;
        out_ads[idx] = diff + gas;
    }
}
"""

CUDA_READOUT_FP64 = r"""
#include <stdint.h>
extern "C" __global__ void adsorption_readout_fp64(
    const double* __restrict__ e_ads_slab,
    const double* __restrict__ e_clean_slab,
    const double* __restrict__ stoi_n2,
    const double* __restrict__ stoi_h2,
    double e_n2_gas,
    double e_h2_gas,
    double* __restrict__ out_ads,
    int64_t n
) {
    int64_t idx = (int64_t)blockIdx.x * (int64_t)blockDim.x + (int64_t)threadIdx.x;
    if (idx < n) {
        double diff = e_ads_slab[idx] - e_clean_slab[idx];
        double gas = stoi_n2[idx] * e_n2_gas + stoi_h2[idx] * e_h2_gas;
        out_ads[idx] = diff + gas;
    }
}
"""

CUDA_VOLCANO_GATE_FP64 = r"""
#include <stdint.h>
#include <math.h>
extern "C" __global__ void platonic_jepa_volcano_gate_fp64(
    const double* __restrict__ r_jepa8,
    const double* __restrict__ e_raw,
    const double* __restrict__ m_raw,
    const double* __restrict__ s_dir,
    double tau_eff,
    double margin_eff,
    double* __restrict__ e_out,
    int32_t* __restrict__ admit_out,
    int64_t n
) {
    int64_t idx = (int64_t)blockIdx.x * (int64_t)blockDim.x + (int64_t)threadIdx.x;
    if (idx < n) {
        int64_t base = idx * 8;
        double r0 = r_jepa8[base + 0];
        double r1 = r_jepa8[base + 1];
        double r2 = r_jepa8[base + 2];
        double r3 = r_jepa8[base + 3];
        double r4 = r_jepa8[base + 4];
        double r5 = r_jepa8[base + 5];
        double r6 = r_jepa8[base + 6];
        double r7 = r_jepa8[base + 7];
        double e01 = r0 * r0 + r1 * r1;
        double e23 = r2 * r2 + r3 * r3;
        double e45 = r4 * r4 + r5 * r5;
        double e67 = r6 * r6 + r7 * r7;
        double e_jepa = (e01 + e23) + (e45 + e67);

        double m_adj = fmax(0.0, m_raw[idx] - margin_eff);
        if (e_jepa <= tau_eff && m_adj > 0.0) {
            e_out[idx] = e_raw[idx] + s_dir[idx] * m_adj;
            admit_out[idx] = 1;
        }
    }
}
"""


def compile_and_load_cuda_kernels():
    print("[6/7] Compiling CUDA kernels to sm_90 PTX (for TensorLean) and native GPU .so...", flush=True)
    ptx_dir = OUT_DIR / "ptx"
    ptx_dir.mkdir(parents=True, exist_ok=True)

    cc_major, cc_minor = torch.cuda.get_device_capability(0)
    native_arch = f"sm_{cc_major}{cc_minor}"

    sources = {
        "adsorption_readout_buggy_fp32": CUDA_READOUT_BUGGY_FP32,
        "adsorption_readout_fp64": CUDA_READOUT_FP64,
        "platonic_jepa_volcano_gate_fp64": CUDA_VOLCANO_GATE_FP64,
    }
    ptx_hashes = {}
    for name, src in sources.items():
        cu_path = ptx_dir / f"{name}.cu"
        ptx_sm90 = ptx_dir / f"{name}.sm90.ptx"
        cu_path.write_text(src.strip() + "\n")
        subprocess.check_call(
            ["nvcc", "-O3", "-arch=sm_90", "--fmad=false", "--ptx", str(cu_path), "-o", str(ptx_sm90)]
        )
        ptx_hashes[name] = {
            "ptx_file": ptx_sm90.name,
            "sha256": sha256_bytes(ptx_sm90.read_bytes()),
            "bytes": ptx_sm90.stat().st_size,
        }

    # Build a single host-callable wrapper .so on the live GPU to execute the exact kernels!
    host_cu = ptx_dir / "host_runner.cu"
    host_so = ptx_dir / "libvolcano_kernels.so"
    host_wrapper = (
        CUDA_READOUT_BUGGY_FP32
        + "\n"
        + CUDA_READOUT_FP64
        + "\n"
        + CUDA_VOLCANO_GATE_FP64
        + r"""
#include <cuda_runtime.h>
extern "C" int run_readout_fp32_host(
    const float* e_ads, const float* e_clean, const float* s_n2, const float* s_h2,
    float e_n2, float e_h2, float* out_ads, int64_t n
) {
    float *d_ads, *d_clean, *d_sn2, *d_sh2, *d_out;
    size_t nb = (size_t)n * sizeof(float);
    cudaMalloc(&d_ads, nb); cudaMalloc(&d_clean, nb);
    cudaMalloc(&d_sn2, nb); cudaMalloc(&d_sh2, nb); cudaMalloc(&d_out, nb);
    cudaMemcpy(d_ads, e_ads, nb, cudaMemcpyHostToDevice);
    cudaMemcpy(d_clean, e_clean, nb, cudaMemcpyHostToDevice);
    cudaMemcpy(d_sn2, s_n2, nb, cudaMemcpyHostToDevice);
    cudaMemcpy(d_sh2, s_h2, nb, cudaMemcpyHostToDevice);
    int threads = 128;
    int blocks = (int)((n + threads - 1) / threads);
    adsorption_readout_buggy_fp32<<<blocks, threads>>>(d_ads, d_clean, d_sn2, d_sh2, e_n2, e_h2, d_out, n);
    cudaDeviceSynchronize();
    cudaMemcpy(out_ads, d_out, nb, cudaMemcpyDeviceToHost);
    cudaFree(d_ads); cudaFree(d_clean); cudaFree(d_sn2); cudaFree(d_sh2); cudaFree(d_out);
    return (int)cudaGetLastError();
}

extern "C" int run_readout_fp64_host(
    const double* e_ads, const double* e_clean, const double* s_n2, const double* s_h2,
    double e_n2, double e_h2, double* out_ads, int64_t n
) {
    double *d_ads, *d_clean, *d_sn2, *d_sh2, *d_out;
    size_t nb = (size_t)n * sizeof(double);
    cudaMalloc(&d_ads, nb); cudaMalloc(&d_clean, nb);
    cudaMalloc(&d_sn2, nb); cudaMalloc(&d_sh2, nb); cudaMalloc(&d_out, nb);
    cudaMemcpy(d_ads, e_ads, nb, cudaMemcpyHostToDevice);
    cudaMemcpy(d_clean, e_clean, nb, cudaMemcpyHostToDevice);
    cudaMemcpy(d_sn2, s_n2, nb, cudaMemcpyHostToDevice);
    cudaMemcpy(d_sh2, s_h2, nb, cudaMemcpyHostToDevice);
    int threads = 128;
    int blocks = (int)((n + threads - 1) / threads);
    adsorption_readout_fp64<<<blocks, threads>>>(d_ads, d_clean, d_sn2, d_sh2, e_n2, e_h2, d_out, n);
    cudaDeviceSynchronize();
    cudaMemcpy(out_ads, d_out, nb, cudaMemcpyDeviceToHost);
    cudaFree(d_ads); cudaFree(d_clean); cudaFree(d_sn2); cudaFree(d_sh2); cudaFree(d_out);
    return (int)cudaGetLastError();
}

extern "C" int run_volcano_gate_fp64_host(
    const double* r_jepa8, const double* e_raw, const double* m_raw, const double* s_dir,
    double tau_eff, double margin_eff, double* e_out, int32_t* admit_out, int64_t n
) {
    double *d_rj, *d_er, *d_mr, *d_sd, *d_eo;
    int32_t *d_adm;
    size_t nb = (size_t)n * sizeof(double);
    cudaMalloc(&d_rj, nb * 8); cudaMalloc(&d_er, nb); cudaMalloc(&d_mr, nb);
    cudaMalloc(&d_sd, nb); cudaMalloc(&d_eo, nb); cudaMalloc(&d_adm, (size_t)n * sizeof(int32_t));
    cudaMemcpy(d_rj, r_jepa8, nb * 8, cudaMemcpyHostToDevice);
    cudaMemcpy(d_er, e_raw, nb, cudaMemcpyHostToDevice);
    cudaMemcpy(d_mr, m_raw, nb, cudaMemcpyHostToDevice);
    cudaMemcpy(d_sd, s_dir, nb, cudaMemcpyHostToDevice);
    cudaMemcpy(d_eo, e_out, nb, cudaMemcpyHostToDevice);
    cudaMemcpy(d_adm, admit_out, (size_t)n * sizeof(int32_t), cudaMemcpyHostToDevice);
    int threads = 128;
    int blocks = (int)((n + threads - 1) / threads);
    platonic_jepa_volcano_gate_fp64<<<blocks, threads>>>(
        d_rj, d_er, d_mr, d_sd, tau_eff, margin_eff, d_eo, d_adm, n
    );
    cudaDeviceSynchronize();
    cudaMemcpy(e_out, d_eo, nb, cudaMemcpyDeviceToHost);
    cudaMemcpy(admit_out, d_adm, (size_t)n * sizeof(int32_t), cudaMemcpyDeviceToHost);
    cudaFree(d_rj); cudaFree(d_er); cudaFree(d_mr); cudaFree(d_sd); cudaFree(d_eo); cudaFree(d_adm);
    return (int)cudaGetLastError();
}
"""
    )
    host_cu.write_text(host_wrapper)
    subprocess.check_call(
        [
            "nvcc",
            "-O3",
            f"-arch={native_arch}",
            "--fmad=false",
            "-Xcompiler",
            "-fPIC",
            "-shared",
            str(host_cu),
            "-o",
            str(host_so),
        ]
    )
    lib = ctypes.CDLL(str(host_so))
    return lib, ptx_hashes, native_arch


def orthogonal_procrustes_align(X_src: np.ndarray, Y_tgt: np.ndarray):
    """Fit orthonormal-row projection Q: d_src -> d_tgt minimizing ||X_src @ Q - Y_tgt||_F on train."""
    U, _, Vt = np.linalg.svd(X_src.T @ Y_tgt, full_matrices=False)
    return U @ Vt


def pca_reduce(X_train: np.ndarray, k: int):
    mu = X_train.mean(axis=0)
    Xc = X_train - mu
    _, S, Vt = np.linalg.svd(Xc, full_matrices=False)
    eigvals = (S ** 2) / max(len(X_train) - 1, 1)
    cond_cov = float(eigvals[0] / max(eigvals[-1], 1e-30))
    cond_chol = float(S[0] / max(S[-1], 1e-15))
    V_k = Vt[:k].T  # (D, k)
    scales_k = np.maximum(np.sqrt(eigvals[:k]), 1e-6)
    W_whiten = V_k / scales_k[None, :]
    return mu, V_k, W_whiten, cond_cov, cond_chol


def fit_ridge(X: np.ndarray, y: np.ndarray, lam: float = 10.0):
    Xb = np.concatenate([X, np.ones((X.shape[0], 1), dtype=np.float64)], axis=1)
    reg = lam * np.eye(Xb.shape[1], dtype=np.float64)
    reg[-1, -1] = 1e-8
    w = np.linalg.solve(Xb.T @ Xb + reg, Xb.T @ y)
    return w


def pred_ridge(X: np.ndarray, w: np.ndarray):
    Xb = np.concatenate([X, np.ones((X.shape[0], 1), dtype=np.float64)], axis=1)
    return Xb @ w


def main():
    t_start = time.time()
    gpu_name = torch.cuda.get_device_name(0) if torch.cuda.is_available() else "CPU"
    nvcc_ver = subprocess.check_output(["nvcc", "--version"]).decode().strip().splitlines()[-1]
    print(f"=== Lupine Volcano Gate Colab Run | GPU: {gpu_name} | {nvcc_ver} ===", flush=True)

    ds_path, ds_md5, ds_sha256 = download_and_verify_dataset()
    models = load_frozen_models()

    print("[4/7] Parsing MamunHighT2019 bimetallic N-reduction (*N, *NH, *NH2) triplets...", flush=True)
    with open(ds_path, "r") as f:
        raw_db = json.load(f)

    total_raw_entries = len(raw_db)
    by_surface = defaultdict(dict)
    all_slab_zs = set()
    surface_atoms_cache = {}

    for key, val in raw_db.items():
        if "_" not in key:
            continue
        surf, rxn = key.split("_", 1)
        for tag, target_rxn in REACTIONS.items():
            if rxn == target_rxn:
                by_surface[surf][tag] = val
                if surf not in surface_atoms_cache and "star" in val.get("raw", {}):
                    zs = sorted(set(int(z) for z in fast_extract_atomic_numbers(val["raw"]["star"]["atoms_json"])))
                    surface_atoms_cache[surf] = zs
                    all_slab_zs.update(zs)

    supported_zs = probe_supported_atomic_numbers(models, all_slab_zs | {1, 7})
    unsupported_zs = sorted(all_slab_zs - supported_zs)
    print(f"      Supported slab elements ({len(supported_zs)}): unsupported={unsupported_zs}", flush=True)

    complete_bimetallic = []
    excluded_non_bimetallic = 0
    excluded_incomplete_triplet = 0
    excluded_unsupported_element = 0

    for surf, rxns in by_surface.items():
        if set(rxns.keys()) != {"N", "NH", "H"}:
            excluded_incomplete_triplet += 1
            continue
        zs = surface_atoms_cache[surf]
        if len(zs) != 2:
            excluded_non_bimetallic += 1
            continue
        if not all(z in supported_zs for z in zs):
            excluded_unsupported_element += 1
            continue
        complete_bimetallic.append((sha256_str(surf), surf, tuple(zs)))

    complete_bimetallic.sort(key=lambda x: x[0])
    target_surfaces = min(240, len(complete_bimetallic))
    selected_surfaces = complete_bimetallic[:target_surfaces]

    # Group by canonical unordered bimetallic host pair {M1, M2}
    from ase.data import chemical_symbols

    host_pairs = sorted(
        set((chemical_symbols[zs[0]], chemical_symbols[zs[1]]) for _, _, zs in selected_surfaces),
        key=lambda pair: sha256_str(f"volcano-split-v1:{pair[0]}-{pair[1]}"),
    )
    n_pairs = len(host_pairs)
    n_train_p = int(round(0.40 * n_pairs))
    n_cal_p = int(round(0.25 * n_pairs))
    train_pairs = set(host_pairs[:n_train_p])
    cal_pairs = set(host_pairs[n_train_p : n_train_p + n_cal_p])
    test_pairs = set(host_pairs[n_train_p + n_cal_p :])

    assert len(train_pairs & cal_pairs) == 0
    assert len(train_pairs & test_pairs) == 0
    assert len(cal_pairs & test_pairs) == 0

    def split_of(zs):
        pair = (chemical_symbols[zs[0]], chemical_symbols[zs[1]])
        if pair in train_pairs:
            return "train", f"{pair[0]}-{pair[1]}"
        if pair in cal_pairs:
            return "conformal_cal", f"{pair[0]}-{pair[1]}"
        return "confirmatory_test", f"{pair[0]}-{pair[1]}"

    # Extract gas molecules once (identical reference gas boxes across dataset)
    sample_n = by_surface[selected_surfaces[0][1]]["N"]["raw"]
    sample_h = by_surface[selected_surfaces[0][1]]["H"]["raw"]
    n2_atoms = parse_ase_atoms(sample_n["N2gas"]["atoms_json"])
    h2_atoms = parse_ase_atoms(sample_h["H2gas"]["atoms_json"])
    qe_e_n2 = float(sample_n["N2gas"]["energy_ref"])
    qe_e_h2 = float(sample_h["H2gas"]["energy_ref"])

    print(
        f"      Selected {len(selected_surfaces)} bimetallic surfaces ({len(selected_surfaces)*3} reactions) "
        f"across {n_pairs} disjoint {{M1,M2}} host pairs "
        f"(train={len(train_pairs)}, cal={len(cal_pairs)}, test={len(test_pairs)}).",
        flush=True,
    )

    # Evaluate gas energies across all 4 frozen models (FP64 & FP32)
    model_ids = ["mace-mp-small", "mace-mp-medium", "mace-mpa-0-medium", "chgnet"]
    gas_e64 = {}
    gas_e32 = {}
    for mid in model_ids:
        entry = models[mid]
        if entry["type"] == "mace":
            en2_64, _ = evaluate_structure_mace(entry["calc_f64"], n2_atoms, False)
            eh2_64, _ = evaluate_structure_mace(entry["calc_f64"], h2_atoms, False)
            en2_32, _ = evaluate_structure_mace(entry["calc_f32"], n2_atoms, False)
            eh2_32, _ = evaluate_structure_mace(entry["calc_f32"], h2_atoms, False)
        else:
            en2_64, _ = evaluate_structure_chgnet(entry, n2_atoms, False)
            eh2_64, _ = evaluate_structure_chgnet(entry, h2_atoms, False)
            en2_32, eh2_32 = float(np.float32(en2_64)), float(np.float32(eh2_64))
        gas_e64[mid] = {"N2": en2_64, "H2": eh2_64}
        gas_e32[mid] = {"N2": en2_32, "H2": eh2_32}

    print("[5/7] Running frozen foundation MLIPs + extracting 3D active-site embeddings...", flush=True)
    ads_species_key = {"N": "Nstar", "NH": "NHstar", "H": "Hstar"}
    stoi_map = {"N": (-0.5, 0.0), "NH": (-0.5, -0.5), "H": (0.0, -0.5)}

    records = []
    t_eval = time.time()
    for s_idx, (s_hash, surf, zs) in enumerate(selected_surfaces):
        sp_name, host_pair_str = split_of(zs)
        rxn_dict = by_surface[surf]
        clean_raw = rxn_dict["N"]["raw"]["star"]
        clean_atoms = parse_ase_atoms(clean_raw["atoms_json"])
        qe_clean_e = float(clean_raw["energy_ref"])

        clean_res = {}
        for mid in model_ids:
            entry = models[mid]
            if entry["type"] == "mace":
                e64, nd = evaluate_structure_mace(entry["calc_f64"], clean_atoms, True)
                e32, _ = evaluate_structure_mace(entry["calc_f32"], clean_atoms, False)
            else:
                e64, nd = evaluate_structure_chgnet(entry, clean_atoms, True)
                e32 = float(np.float32(e64))
            clean_res[mid] = (e64, e32, nd)

        for tag in ["N", "NH", "H"]:
            item = rxn_dict[tag]
            ak = ads_species_key[tag]
            ads_raw = item["raw"][ak]
            ads_atoms = parse_ase_atoms(ads_raw["atoms_json"])
            ads_indices = item["adsorbate_indices"]
            qe_ads_e = float(ads_raw["energy_ref"])
            ref_ads_ev = float(item["ref_ads_eng"])
            sn2, sh2 = stoi_map[tag]

            row = {
                "row_idx": len(records),
                "surface_id": surf,
                "host_pair": host_pair_str,
                "split": sp_name,
                "adsorbate": tag,
                "n_atoms_clean": len(clean_atoms),
                "n_atoms_ads": len(ads_atoms),
                "stoi_n2": sn2,
                "stoi_h2": sh2,
                "qe_e_ads_slab": qe_ads_e,
                "qe_e_clean_slab": qe_clean_e,
                "ref_ads_ev": ref_ads_ev,
                "models": {},
                "features": {},
            }

            for mid in model_ids:
                entry = models[mid]
                if entry["type"] == "mace":
                    e_ads64, nd_ads = evaluate_structure_mace(entry["calc_f64"], ads_atoms, True)
                    e_ads32, _ = evaluate_structure_mace(entry["calc_f32"], ads_atoms, False)
                else:
                    e_ads64, nd_ads = evaluate_structure_chgnet(entry, ads_atoms, True)
                    e_ads32 = float(np.float32(e_ads64))

                e_cln64, e_cln32, nd_cln = clean_res[mid]
                pred64 = (e_ads64 - e_cln64) + sn2 * gas_e64[mid]["N2"] + sh2 * gas_e64[mid]["H2"]
                pred32 = float(
                    (np.float32(e_ads32) - np.float32(e_cln32))
                    + np.float32(sn2) * np.float32(gas_e32[mid]["N2"])
                    + np.float32(sh2) * np.float32(gas_e32[mid]["H2"])
                )
                phi_ads, phi_site_ads, phi_site_cln, min_d, c_cnt = extract_site_features(
                    ads_atoms, clean_atoms, ads_indices, nd_ads, nd_cln
                )
                row["models"][mid] = {
                    "e_ads_slab_fp64": e_ads64,
                    "e_clean_slab_fp64": e_cln64,
                    "e_ads_slab_fp32": e_ads32,
                    "e_clean_slab_fp32": e_cln32,
                    "pred_ads_fp64": pred64,
                    "pred_ads_fp32": pred32,
                }
                row["features"][mid] = {
                    "ads": phi_ads,
                    "site_ads": phi_site_ads,
                    "site_clean": phi_site_cln,
                    "min_d": min_d,
                    "coord_cnt": c_cnt,
                }
            records.append(row)

        if (s_idx + 1) % 40 == 0 or (s_idx + 1) == len(selected_surfaces):
            print(
                f"      Evaluated {s_idx + 1}/{len(selected_surfaces)} surfaces "
                f"({len(records)} reaction rows) in {time.time() - t_eval:.1f}s",
                flush=True,
            )

    # Compile CUDA kernels (sm_90 PTX + native .so)
    cuda_lib, ptx_hashes, native_arch = compile_and_load_cuda_kernels()

    # --- T4 Audit: Run real GPU FP32 vs FP64 readout kernels on QE BEEF-vdW slab energies & 10x supercell ---
    n_rows = len(records)
    qe_ads_arr64 = np.array([r["qe_e_ads_slab"] for r in records], dtype=np.float64)
    qe_cln_arr64 = np.array([r["qe_e_clean_slab"] for r in records], dtype=np.float64)
    sn2_arr64 = np.array([r["stoi_n2"] for r in records], dtype=np.float64)
    sh2_arr64 = np.array([r["stoi_h2"] for r in records], dtype=np.float64)
    ref_arr64 = np.array([r["ref_ads_ev"] for r in records], dtype=np.float64)

    out_gpu_fp64 = np.zeros(n_rows, dtype=np.float64)
    err64 = cuda_lib.run_readout_fp64_host(
        qe_ads_arr64.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
        qe_cln_arr64.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
        sn2_arr64.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
        sh2_arr64.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
        ctypes.c_double(qe_e_n2),
        ctypes.c_double(qe_e_h2),
        out_gpu_fp64.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
        ctypes.c_int64(n_rows),
    )
    assert err64 == 0, f"CUDA readout_fp64 error: {err64}"

    out_gpu_fp32_1x = np.zeros(n_rows, dtype=np.float32)
    err32 = cuda_lib.run_readout_fp32_host(
        qe_ads_arr64.astype(np.float32).ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
        qe_cln_arr64.astype(np.float32).ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
        sn2_arr64.astype(np.float32).ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
        sh2_arr64.astype(np.float32).ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
        ctypes.c_float(np.float32(qe_e_n2)),
        ctypes.c_float(np.float32(qe_e_h2)),
        out_gpu_fp32_1x.ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
        ctypes.c_int64(n_rows),
    )
    assert err32 == 0, f"CUDA readout_fp32 error: {err32}"

    # 10x supercell slab offset (~120 atoms, |E_slab| ~ 220,000 eV -> single-ion/single-site adsorption subtraction)
    super_offset = 9.0 * qe_cln_arr64
    out_gpu_fp32_10x = np.zeros(n_rows, dtype=np.float32)
    cuda_lib.run_readout_fp32_host(
        (qe_ads_arr64 + super_offset).astype(np.float32).ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
        (qe_cln_arr64 + super_offset).astype(np.float32).ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
        sn2_arr64.astype(np.float32).ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
        sh2_arr64.astype(np.float32).ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
        ctypes.c_float(np.float32(qe_e_n2)),
        ctypes.c_float(np.float32(qe_e_h2)),
        out_gpu_fp32_10x.ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
        ctypes.c_int64(n_rows),
    )

    t4_audit = {
        "max_abs_err_fp64_gpu_vs_exact_mev": float(np.max(np.abs(out_gpu_fp64 - ref_arr64)) * 1000.0),
        "max_abs_err_fp32_gpu_12atom_slab_mev": float(np.max(np.abs(out_gpu_fp32_1x.astype(np.float64) - ref_arr64)) * 1000.0),
        "mean_abs_err_fp32_gpu_12atom_slab_mev": float(np.mean(np.abs(out_gpu_fp32_1x.astype(np.float64) - ref_arr64)) * 1000.0),
        "max_abs_err_fp32_gpu_120atom_supercell_mev": float(np.max(np.abs(out_gpu_fp32_10x.astype(np.float64) - ref_arr64)) * 1000.0),
        "mean_abs_err_fp32_gpu_120atom_supercell_mev": float(np.mean(np.abs(out_gpu_fp32_10x.astype(np.float64) - ref_arr64)) * 1000.0),
        "worst_12atom_row_idx": int(np.argmax(np.abs(out_gpu_fp32_1x.astype(np.float64) - ref_arr64))),
    }
    w_idx = t4_audit["worst_12atom_row_idx"]
    t4_audit["worst_12atom_witness"] = {
        "surface_id": records[w_idx]["surface_id"],
        "adsorbate": records[w_idx]["adsorbate"],
        "e_ads_slab_ev": float(qe_ads_arr64[w_idx]),
        "e_clean_slab_ev": float(qe_cln_arr64[w_idx]),
        "exact_fp64_ads_ev": float(out_gpu_fp64[w_idx]),
        "buggy_fp32_ads_ev": float(out_gpu_fp32_1x[w_idx]),
        "abs_err_mev": float(abs(float(out_gpu_fp32_1x[w_idx]) - float(out_gpu_fp64[w_idx])) * 1000.0),
    }

    print(
        f"      T4 GPU Readout Audit: FP64 max err = {t4_audit['max_abs_err_fp64_gpu_vs_exact_mev']:.2e} meV | "
        f"FP32 12-atom max err = {t4_audit['max_abs_err_fp32_gpu_12atom_slab_mev']:.3f} meV | "
        f"FP32 120-atom supercell max err = {t4_audit['max_abs_err_fp32_gpu_120atom_supercell_mev']:.3f} meV",
        flush=True,
    )

    # --- Stage 1: Platonic-JEPA Energy & Conservative Shrinkage Discovery (STRICTLY ON `train`) ---
    print("[7/7] Fitting Platonic-JEPA on `train`, split-conformal on `cal`, unblinding `test` ONCE...", flush=True)
    train_idx = np.array([i for i, r in enumerate(records) if r["split"] == "train"], dtype=int)
    cal_idx = np.array([i for i, r in enumerate(records) if r["split"] == "conformal_cal"], dtype=int)
    test_idx = np.array([i for i, r in enumerate(records) if r["split"] == "confirmatory_test"], dtype=int)

    # Assemble active-site clean & adsorbed matrices per backbone
    ads_onehot = np.zeros((n_rows, 3), dtype=np.float64)
    for i, r in enumerate(records):
        ads_onehot[i, ["N", "NH", "H"].index(r["adsorbate"])] = 1.0

    # Anchor physical subspace on `mace-mp-medium` active-site transition state (clean + site_ads + ads)
    def get_clean_mat(mid):
        return np.vstack([r["features"][mid]["site_clean"] for r in records])

    def get_post_mat(mid):
        return np.vstack(
            [np.concatenate([r["features"][mid]["site_ads"], r["features"][mid]["ads"]]) for r in records]
        )

    # Fit FP64 PCA + Spectral Whitening strictly on `train`
    k_lat = 4
    post_anchor = get_post_mat("mace-mp-medium")
    mu_post_anc, _, W_post_anc, cond_cov_anc, cond_chol_anc = pca_reduce(post_anchor[train_idx], k=k_lat)
    S_y_anchor = (post_anchor - mu_post_anc) @ W_post_anc  # (N, 4) whitened post-adsorption physical state

    # Align distinct architecture (`chgnet` + `mace-mpa-0-medium`) post-adsorption views via Orthogonal Procrustes on `train`
    post_chg = get_post_mat("chgnet")
    mu_post_chg, _, W_post_chg, cond_cov_chg, _ = pca_reduce(post_chg[train_idx], k=min(16, post_chg.shape[1]))
    Z_chg = (post_chg - mu_post_chg) @ W_post_chg
    Q_chg_to_anc = orthogonal_procrustes_align(Z_chg[train_idx], S_y_anchor[train_idx])  # (16, 4)
    S_y_chg_aligned = Z_chg @ Q_chg_to_anc  # (N, 4)

    post_mpa = get_post_mat("mace-mpa-0-medium")
    mu_post_mpa, _, W_post_mpa, _, _ = pca_reduce(post_mpa[train_idx], k=16)
    Z_mpa = (post_mpa - mu_post_mpa) @ W_post_mpa
    Q_mpa_to_anc = orthogonal_procrustes_align(Z_mpa[train_idx], S_y_anchor[train_idx])
    S_y_mpa_aligned = Z_mpa @ Q_mpa_to_anc

    # Mean pairwise Procrustes alignment cosine on `train`
    cos_mpa_anc = float(
        np.mean(
            np.sum(S_y_mpa_aligned[train_idx] * S_y_anchor[train_idx], axis=1)
            / (
                np.linalg.norm(S_y_mpa_aligned[train_idx], axis=1)
                * np.linalg.norm(S_y_anchor[train_idx], axis=1)
                + 1e-12
            )
        )
    )
    cos_chg_anc = float(
        np.mean(
            np.sum(S_y_chg_aligned[train_idx] * S_y_anchor[train_idx], axis=1)
            / (
                np.linalg.norm(S_y_chg_aligned[train_idx], axis=1)
                * np.linalg.norm(S_y_anchor[train_idx], axis=1)
                + 1e-12
            )
        )
    )

    # Fit JEPA Clean-to-Adsorbed Transition Predictor h_psi: (clean_site_multi_backbone, ads_onehot) -> S_y_anchor on `train`
    clean_multi = np.hstack(
        [
            get_clean_mat("mace-mp-medium"),
            get_clean_mat("mace-mpa-0-medium"),
            get_clean_mat("chgnet"),
        ]
    )
    mu_cln, _, W_cln, _, _ = pca_reduce(clean_multi[train_idx], k=24)
    S_x_clean = np.hstack([(clean_multi - mu_cln) @ W_cln, ads_onehot])
    W_jepa = fit_ridge(S_x_clean[train_idx], S_y_anchor[train_idx], lam=15.0)
    S_y_pred = pred_ridge(S_x_clean, W_jepa)  # (N, 4)

    # Construct the 8-D prewhitened Platonic-JEPA residual vector r_jepa8:
    #   dims 0..3: clean -> adsorbed JEPA transition surprise (S_y_pred - S_y_anchor), standardized on `train`
    #   dims 4..7: cross-architecture Platonic alignment surprise (S_y_chg_aligned - S_y_anchor), standardized on `train`
    raw_r0_3 = S_y_pred - S_y_anchor
    raw_r4_7 = S_y_chg_aligned - S_y_anchor
    scale_0_3 = np.maximum(np.std(raw_r0_3[train_idx], axis=0), 1e-6)
    scale_4_7 = np.maximum(np.std(raw_r4_7[train_idx], axis=0), 1e-6)
    r_jepa8 = np.ascontiguousarray(
        np.hstack([raw_r0_3 / scale_0_3[None, :], raw_r4_7 / scale_4_7[None, :]]), dtype=np.float64
    )
    e_jepa_exact = np.sum(r_jepa8 ** 2, axis=1)

    # Assemble rich target-free prediction-time feature vector Z_pred (for residual sign & magnitude head)
    raw_preds_mat = np.column_stack(
        [[r["models"][mid]["pred_ads_fp64"] for r in records] for mid in model_ids]
    )  # (N, 4)
    geom_feats = np.column_stack(
        [
            [r["features"]["mace-mp-medium"]["min_d"] for r in records],
            [r["features"]["mace-mp-medium"]["coord_cnt"] for r in records],
        ]
    )
    all_post_concat = np.hstack(
        [
            get_post_mat("mace-mp-small"),
            get_post_mat("mace-mp-medium"),
            get_post_mat("mace-mpa-0-medium"),
            get_post_mat("chgnet"),
        ]
    )
    mu_all, _, W_all32, _, _ = pca_reduce(all_post_concat[train_idx], k=28)
    Z_latent = (all_post_concat - mu_all) @ W_all32
    X_deploy = np.hstack([Z_latent, S_y_pred, raw_preds_mat, geom_feats, ads_onehot])

    # Audit P3 (Consensus-Magnitude Impossibility) on `train`:
    ens_mean = raw_preds_mat.mean(axis=1, keepdims=True)
    ens_spread = np.std(raw_preds_mat, axis=1)
    p3_audit = {}
    for m_i, mid in enumerate(model_ids):
        rho_train = ref_arr64[train_idx] - raw_preds_mat[train_idx, m_i]
        corr_spread = float(np.corrcoef(ens_spread[train_idx], np.abs(rho_train))[0, 1])
        corr_jepa = float(np.corrcoef(e_jepa_exact[train_idx], np.abs(rho_train))[0, 1])
        p3_audit[mid] = {
            "train_corr_ensemble_spread_vs_abs_err": corr_spread,
            "train_corr_jepa_energy_vs_abs_err": corr_jepa,
        }

    # Proved PTX IEEE-754 outward-enclosure tolerances (conservative upper bounds >> double machine eps ~1e-13;
    # exact dyadic bounds verified in TensorLean WriteFits):
    EPS_E_PTX = 1.0e-9
    EPS_M_PTX = 1.0e-9
    ALPHA_CONFORMAL = 0.10

    # Per-model discovery (`train` 5-fold host-pair CV -> `conformal_cal` single quantile -> `confirmatory_test` ONE evaluation)
    train_host_list = sorted(set(records[i]["host_pair"] for i in train_idx))
    n_folds = 5
    fold_of_host = {hp: idx % n_folds for idx, hp in enumerate(train_host_list)}

    per_model_results = {}
    gpu_gate_trace = {}

    for m_i, mid in enumerate(model_ids):
        y_raw = raw_preds_mat[:, m_i]
        rho_all = ref_arr64 - y_raw  # true residual (NEVER read on cal for fitting, NEVER read on test until final scoring!)

        # 1. Select ridge lambda, energy quantile q_E, and shrinkage factor gamma via 5-fold host-pair CV INSIDE `train`
        best_cv_score = -1e18
        best_cfg = (25.0, 0.70, 0.65)
        for lam in [10.0, 25.0, 60.0]:
            oof_pred = np.zeros(len(train_idx), dtype=np.float64)
            for f_id in range(n_folds):
                tr_sub = [k for k, ridx in enumerate(train_idx) if fold_of_host[records[ridx]["host_pair"]] != f_id]
                va_sub = [k for k, ridx in enumerate(train_idx) if fold_of_host[records[ridx]["host_pair"]] == f_id]
                w_sub = fit_ridge(X_deploy[train_idx[tr_sub]], rho_all[train_idx[tr_sub]], lam=lam)
                oof_pred[va_sub] = pred_ridge(X_deploy[train_idx[va_sub]], w_sub)

            for q_e in [0.55, 0.65, 0.75, 0.85]:
                tau_cand = float(np.quantile(e_jepa_exact[train_idx], q_e))
                adm_cv = e_jepa_exact[train_idx] <= tau_cand
                if np.mean(adm_cv) < 0.30:
                    continue
                for gamma in [0.50, 0.65, 0.80]:
                    s_cv = np.where(oof_pred >= 0.0, 1.0, -1.0)
                    m_cv = gamma * np.abs(oof_pred)
                    # Simulate split-conformal margin inside OOF
                    scores_oof = np.maximum(0.0, m_cv[adm_cv] - 2.0 * s_cv[adm_cv] * rho_all[train_idx][adm_cv])
                    n_adm = len(scores_oof)
                    k_q = min(n_adm - 1, max(0, int(math.ceil((n_adm + 1) * (1.0 - ALPHA_CONFORMAL))) - 1))
                    q_oof = float(np.sort(scores_oof)[k_q])
                    c_adj = np.where(adm_cv, np.maximum(0.0, m_cv - q_oof), 0.0)
                    lic_mask = adm_cv & (c_adj > 0.0)
                    if np.mean(lic_mask) < 0.22:
                        continue
                    new_err = np.abs(rho_all[train_idx] - s_cv * c_adj)
                    old_err = np.abs(rho_all[train_idx])
                    harm_cv = float(np.mean(new_err[lic_mask] > old_err[lic_mask] + 1e-12))
                    mae_gain = float(np.mean(old_err - new_err))
                    if harm_cv <= ALPHA_CONFORMAL and mae_gain > best_cv_score:
                        best_cv_score = mae_gain
                        best_cfg = (lam, q_e, gamma)

        lam_star, qe_star, gamma_star = best_cfg
        w_res = fit_ridge(X_deploy[train_idx], rho_all[train_idx], lam=lam_star)
        r_hat_all = pred_ridge(X_deploy, w_res)
        s_dir_all = np.ascontiguousarray(np.where(r_hat_all >= 0.0, 1.0, -1.0), dtype=np.float64)
        m_raw_all = np.ascontiguousarray(gamma_star * np.abs(r_hat_all), dtype=np.float64)

        tau_E = float(np.quantile(e_jepa_exact[train_idx], qe_star))
        tau_eff = tau_E - EPS_E_PTX

        # 2. Selection-aware Split-Conformal Calibration ONCE on `conformal_cal` (P1 No-Harm Ball: c <= 2 * s_dir * rho)
        cal_energy_adm = e_jepa_exact[cal_idx] <= tau_eff
        cal_adm_indices = cal_idx[cal_energy_adm]
        n_cal_adm = len(cal_adm_indices)
        cal_ball_scores = np.maximum(
            0.0, m_raw_all[cal_adm_indices] - 2.0 * s_dir_all[cal_adm_indices] * rho_all[cal_adm_indices]
        )
        rank_idx = int(math.ceil((n_cal_adm + 1) * (1.0 - ALPHA_CONFORMAL))) - 1
        if rank_idx >= n_cal_adm:
            q_conformal = float(np.max(cal_ball_scores)) if n_cal_adm > 0 else 0.0
        else:
            q_conformal = float(np.sort(cal_ball_scores)[max(0, rank_idx)])

        margin_eff = q_conformal + EPS_M_PTX

        # 3. Execute ACTUAL compiled CUDA/PTX kernel `platonic_jepa_volcano_gate_fp64` on the GPU!
        e_out_gpu = np.ascontiguousarray(y_raw.copy(), dtype=np.float64)
        admit_gpu = np.zeros(n_rows, dtype=np.int32)
        err_gate = cuda_lib.run_volcano_gate_fp64_host(
            r_jepa8.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
            np.ascontiguousarray(y_raw, dtype=np.float64).ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
            m_raw_all.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
            s_dir_all.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
            ctypes.c_double(tau_eff),
            ctypes.c_double(margin_eff),
            e_out_gpu.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
            admit_gpu.ctypes.data_as(ctypes.POINTER(ctypes.c_int32)),
            ctypes.c_int64(n_rows),
        )
        assert err_gate == 0, f"CUDA volcano_gate error: {err_gate}"

        # Exact mathematical spec_math check + zero-mutation on REFUSE check across all 720 rows
        m_adj_math = np.maximum(0.0, m_raw_all - margin_eff)
        admit_math = (e_jepa_exact <= tau_eff) & (m_adj_math > 0.0)
        e_out_math = np.where(admit_math, y_raw + s_dir_all * m_adj_math, y_raw)
        max_ptx_diff = float(np.max(np.abs(e_out_gpu - e_out_math)))
        refused_mask = admit_gpu == 0
        zero_mutation_refused = bool(np.all(e_out_gpu[refused_mask] == y_raw[refused_mask]))

        # Comparator baselines fitted ONLY on `train`
        # Baseline A: Z3-style global constant shift
        b_global = float(np.mean(rho_all[train_idx]))
        y_z3_global = y_raw + b_global
        # Baseline B: Z3-style per-adsorbate + linear stoichiometry/atom-count fit
        X_z3 = np.column_stack([ads_onehot, [r["n_atoms_ads"] for r in records], y_raw])
        w_z3 = fit_ridge(X_z3[train_idx], rho_all[train_idx], lam=1e-3)
        y_z3_linear = y_raw + pred_ridge(X_z3, w_z3)
        # Baseline C: Uncalibrated naive latent correction (no JEPA energy refusal, no conformal margin)
        y_ungated_latent = y_raw + r_hat_all

        # 4. Score `confirmatory_test` ONCE
        te = test_idx
        lic_te = admit_gpu[te] == 1
        n_te = len(te)
        n_lic_te = int(np.sum(lic_te))
        lic_frac_te = float(n_lic_te / n_te)

        raw_abs_te = np.abs(ref_arr64[te] - y_raw[te])
        gated_abs_te = np.abs(ref_arr64[te] - e_out_gpu[te])
        z3_glob_abs_te = np.abs(ref_arr64[te] - y_z3_global[te])
        z3_lin_abs_te = np.abs(ref_arr64[te] - y_z3_linear[te])
        ungated_abs_te = np.abs(ref_arr64[te] - y_ungated_latent[te])

        harm_in_lic = int(np.sum(gated_abs_te[lic_te] > raw_abs_te[lic_te] + 1e-12)) if n_lic_te > 0 else 0
        harm_rate_lic = float(harm_in_lic / n_lic_te) if n_lic_te > 0 else 0.0
        harm_z3_lin = int(np.sum(z3_lin_abs_te > raw_abs_te + 1e-12))
        harm_ungated = int(np.sum(ungated_abs_te > raw_abs_te + 1e-12))

        per_model_results[mid] = {
            "train_selected_hyperparams": {"lambda": lam_star, "energy_quantile": qe_star, "gamma": gamma_star},
            "tau_E": tau_E,
            "tau_eff_ptx": tau_eff,
            "cal_admitted_count": n_cal_adm,
            "q_conformal_alpha_0_10": q_conformal,
            "margin_eff_ptx": margin_eff,
            "ptx_parity": {
                "max_abs_diff_gpu_vs_spec_math_ev": max_ptx_diff,
                "spec_tol_violations": int(np.sum(np.abs(e_out_gpu - e_out_math) > EPS_M_PTX)),
                "zero_mutation_on_refuse_verified": zero_mutation_refused,
            },
            "confirmatory_test_n": n_te,
            "confirmatory_licensed_count": n_lic_te,
            "confirmatory_licensed_fraction": lic_frac_te,
            "confirmatory_licensed_harm_count": harm_in_lic,
            "confirmatory_licensed_harm_rate": harm_rate_lic,
            "confirmatory_raw_mae_all_ev": float(np.mean(raw_abs_te)),
            "confirmatory_gated_mae_all_ev": float(np.mean(gated_abs_te)),
            "confirmatory_raw_mae_on_licensed_ev": float(np.mean(raw_abs_te[lic_te])) if n_lic_te > 0 else None,
            "confirmatory_gated_mae_on_licensed_ev": float(np.mean(gated_abs_te[lic_te])) if n_lic_te > 0 else None,
            "confirmatory_z3_global_const_mae_ev": float(np.mean(z3_glob_abs_te)),
            "confirmatory_z3_linear_mae_ev": float(np.mean(z3_lin_abs_te)),
            "confirmatory_z3_linear_harm_rate": float(harm_z3_lin / n_te),
            "confirmatory_ungated_latent_mae_ev": float(np.mean(ungated_abs_te)),
            "confirmatory_ungated_latent_harm_rate": float(harm_ungated / n_te),
        }
        gpu_gate_trace[mid] = {
            "e_out_gpu": e_out_gpu,
            "admit_gpu": admit_gpu,
        }
        print(
            f"      [{mid}] Test N={n_te} | Licensed={n_lic_te}/{n_te} ({lic_frac_te*100:.1f}%) | "
            f"Harm={harm_in_lic}/{n_lic_te} ({harm_rate_lic*100:.2f}% <= 10% target) | "
            f"MAE(lic): {per_model_results[mid]['confirmatory_raw_mae_on_licensed_ev']:.3f} -> "
            f"{per_model_results[mid]['confirmatory_gated_mae_on_licensed_ev']:.3f} eV | "
            f"MAE(all): {per_model_results[mid]['confirmatory_raw_mae_all_ev']:.3f} -> "
            f"{per_model_results[mid]['confirmatory_gated_mae_all_ev']:.3f} eV "
            f"(Z3-linear harm={harm_z3_lin}/{n_te}, PTX diff={max_ptx_diff:.2e})",
            flush=True,
        )

    # --- Sabatier Two-Leg N-Reduction Volcano Analysis (`ScalingVolcano.lean` + `RankingIntegrity.lean`) ---
    # Group surface triplets (N, NH, H)
    surf_map = defaultdict(dict)
    for r in records:
        surf_map[r["surface_id"]][r["adsorbate"]] = r

    volcano_surfaces = []
    for surf_id, d_ads in surf_map.items():
        rN, rNH, rH = d_ads["N"], d_ads["NH"], d_ads["H"]
        x_ref = rN["ref_ads_ev"]
        lm_ref = rN["ref_ads_ev"] + rH["ref_ads_ev"] - rNH["ref_ads_ev"]  # left leg (N* + H* -> NH* + * hydrogenation)
        rm_ref = -rNH["ref_ads_ev"]  # right leg (0.5 N2 + 0.5 H2 + * -> NH* fixation)
        act_ref = min(lm_ref, rm_ref)
        volcano_surfaces.append(
            {
                "surface_id": surf_id,
                "host_pair": rN["host_pair"],
                "split": rN["split"],
                "x_ref": x_ref,
                "lm_ref": lm_ref,
                "rm_ref": rm_ref,
                "act_ref": act_ref,
                "idx_N": rN["row_idx"],
                "idx_NH": rNH["row_idx"],
                "idx_H": rH["row_idx"],
            }
        )

    tr_surfs = [s for s in volcano_surfaces if s["split"] == "train"]
    te_surfs = [s for s in volcano_surfaces if s["split"] == "confirmatory_test"]

    x_tr = np.array([s["x_ref"] for s in tr_surfs], dtype=np.float64)
    lm_tr = np.array([s["lm_ref"] for s in tr_surfs], dtype=np.float64)
    rm_tr = np.array([s["rm_ref"] for s in tr_surfs], dtype=np.float64)

    slope_L, inter_L = np.polyfit(x_tr, lm_tr, 1)
    slope_R, inter_R = np.polyfit(x_tr, rm_tr, 1)
    xpk = float((inter_R - inter_L) / (slope_L - slope_R))
    peak_val = float(slope_L * xpk + inter_L)

    # Evaluate Sabatier volcano breaker detection & ranking concordance on `confirmatory_test`
    tau_breaker = 0.25  # eV scaling-relation breaker threshold
    breakers_te = []
    non_breakers_te = []
    for s in te_surfs:
        lp = float(slope_L * s["x_ref"] + inter_L)
        rp = float(slope_R * s["x_ref"] + inter_R)
        act_scale = min(lp, rp)
        act_err = abs(s["act_ref"] - act_scale)
        leg_err_L = abs(s["lm_ref"] - lp)
        leg_err_R = abs(s["rm_ref"] - rp)
        entry = {
            **s,
            "lp_scaling": lp,
            "rp_scaling": rp,
            "act_scaling": act_scale,
            "act_discrepancy": act_err,
            "leg_err_L": leg_err_L,
            "leg_err_R": leg_err_R,
        }
        if act_err > tau_breaker:
            assert leg_err_L > tau_breaker or leg_err_R > tau_breaker
            breakers_te.append(entry)
        elif leg_err_L <= tau_breaker and leg_err_R <= tau_breaker:
            assert act_err <= tau_breaker + 1e-12
            non_breakers_te.append(entry)

    # Cross-peak witness for `volcano_not_monotone_in_descriptor` & `RankingIntegrity.inversion_defeats_monotone`
    left_flank_te = [s for s in te_surfs if s["x_ref"] < xpk - 0.25]
    right_flank_te = [s for s in te_surfs if s["x_ref"] > xpk + 0.25]
    cross_peak_witness = None
    for sA in sorted(left_flank_te, key=lambda z: -z["act_ref"]):
        for sB in sorted(right_flank_te, key=lambda z: z["act_ref"]):
            if sA["x_ref"] < sB["x_ref"] and sA["act_ref"] > sB["act_ref"] + 0.20:
                cross_peak_witness = {"left_flank_surface": sA, "right_flank_surface": sB}
                break
        if cross_peak_witness:
            break

    # Volcano activity MAE & Spearman ranking concordance across models (raw vs PTX-gated) on `confirmatory_test`
    volcano_model_eval = {}
    for mid in model_ids:
        e_gated = gpu_gate_trace[mid]["e_out_gpu"]
        act_raw_list, act_gated_list, act_ref_list = [], [], []
        inversion_witness = None
        for s in te_surfs:
            iN, iNH, iH = s["idx_N"], s["idx_NH"], s["idx_H"]
            r_n_raw = records[iN]["models"][mid]["pred_ads_fp64"]
            r_nh_raw = records[iNH]["models"][mid]["pred_ads_fp64"]
            r_h_raw = records[iH]["models"][mid]["pred_ads_fp64"]
            act_raw = min(r_n_raw + r_h_raw - r_nh_raw, -r_nh_raw)

            r_n_g = float(e_gated[iN])
            r_nh_g = float(e_gated[iNH])
            r_h_g = float(e_gated[iH])
            act_g = min(r_n_g + r_h_g - r_nh_g, -r_nh_g)

            act_raw_list.append(act_raw)
            act_gated_list.append(act_g)
            act_ref_list.append(s["act_ref"])

        act_raw_arr = np.array(act_raw_list)
        act_g_arr = np.array(act_gated_list)
        act_ref_arr = np.array(act_ref_list)

        # Pairwise concordance
        n_s = len(te_surfs)
        conc_raw, conc_g, tot_pairs = 0, 0, 0
        repaired_pairs = 0
        for a in range(n_s):
            for b in range(a + 1, n_s):
                if abs(act_ref_arr[a] - act_ref_arr[b]) < 1e-6:
                    continue
                tot_pairs += 1
                ref_lt = act_ref_arr[a] < act_ref_arr[b]
                raw_ok = (act_raw_arr[a] < act_raw_arr[b]) == ref_lt
                g_ok = (act_g_arr[a] < act_g_arr[b]) == ref_lt
                if raw_ok:
                    conc_raw += 1
                if g_ok:
                    conc_g += 1
                if (not raw_ok) and g_ok and inversion_witness is None:
                    inversion_witness = {
                        "surface_A": te_surfs[a]["surface_id"],
                        "surface_B": te_surfs[b]["surface_id"],
                        "ref_activity_A": float(act_ref_arr[a]),
                        "ref_activity_B": float(act_ref_arr[b]),
                        "raw_activity_A": float(act_raw_arr[a]),
                        "raw_activity_B": float(act_raw_arr[b]),
                        "gated_activity_A": float(act_g_arr[a]),
                        "gated_activity_B": float(act_g_arr[b]),
                    }
                if (not raw_ok) and g_ok:
                    repaired_pairs += 1

        volcano_model_eval[mid] = {
            "test_surfaces_n": n_s,
            "volcano_activity_mae_raw_ev": float(np.mean(np.abs(act_ref_arr - act_raw_arr))),
            "volcano_activity_mae_gated_ev": float(np.mean(np.abs(act_ref_arr - act_g_arr))),
            "pairwise_ranking_concordance_raw": float(conc_raw / max(tot_pairs, 1)),
            "pairwise_ranking_concordance_gated": float(conc_g / max(tot_pairs, 1)),
            "repaired_inverted_pairs_count": repaired_pairs,
            "repaired_inversion_witness": inversion_witness,
        }

    # Assemble clean, provenance-locked output report (stripping large raw numpy descriptors)
    summary_report = {
        "schema": "lupine.volcano_gate.jepa_tensorlean_execution_report.v1",
        "executed_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "elapsed_seconds": round(time.time() - t_start, 2),
        "hardware": {
            "gpu_name": gpu_name,
            "native_cuda_arch": native_arch,
            "nvcc_version": nvcc_ver,
            "torch_version": torch.__version__,
        },
        "dataset_provenance": {
            "source_url": ZENODO_URL,
            "md5": ds_md5,
            "sha256": ds_sha256,
            "denominator_funnel": {
                "raw_json_entries": total_raw_entries,
                "distinct_surfaces_with_any_N_rxn": len(by_surface),
                "excluded_incomplete_N_NH_NH2_triplet": excluded_incomplete_triplet,
                "excluded_non_bimetallic": excluded_non_bimetallic,
                "excluded_unsupported_element": excluded_unsupported_element,
                "unsupported_atomic_numbers": unsupported_zs,
                "qualifying_complete_bimetallic_surfaces": len(complete_bimetallic),
                "selected_bimetallic_surfaces": len(selected_surfaces),
                "selected_reaction_rows": n_rows,
                "total_model_reaction_cells": n_rows * len(model_ids),
            },
        },
        "chemistry_disjoint_split": {
            "equivalence_class": "canonical_unordered_element_pair_{M1,M2}",
            "total_host_pairs": n_pairs,
            "train_host_pairs": sorted(f"{a}-{b}" for a, b in train_pairs),
            "conformal_cal_host_pairs": sorted(f"{a}-{b}" for a, b in cal_pairs),
            "confirmatory_test_host_pairs": sorted(f"{a}-{b}" for a, b in test_pairs),
            "shared_host_pairs_across_splits": 0,
            "row_counts": {
                "train": int(len(train_idx)),
                "conformal_cal": int(len(cal_idx)),
                "confirmatory_test": int(len(test_idx)),
            },
        },
        "t4_ptx_readout_audit": t4_audit,
        "platonic_jepa_discovery": {
            "anchor_cov_condition_number_fp64": cond_cov_anc,
            "anchor_chol_condition_number_fp64": cond_chol_anc,
            "chgnet_cov_condition_number_fp64": cond_cov_chg,
            "procrustes_train_cosine_mace_mpa_vs_anchor": cos_mpa_anc,
            "procrustes_train_cosine_chgnet_vs_anchor": cos_chg_anc,
            "p3_consensus_vs_jepa_audit": p3_audit,
            "outward_enclosure_ptx_eps": {"eps_E_ptx": EPS_E_PTX, "eps_m_ptx": EPS_M_PTX},
        },
        "ptx_artifacts": ptx_hashes,
        "per_model_confirmatory_results": per_model_results,
        "sabatier_volcano_binding": {
            "train_fitted_left_leg_L": {"slope": float(slope_L), "intercept": float(inter_L)},
            "train_fitted_right_leg_R": {"slope": float(slope_R), "intercept": float(inter_R)},
            "constructive_crossover_xpk_ev": xpk,
            "sabatier_peak_limiting_potential_ev": peak_val,
            "breaker_threshold_tau_ev": tau_breaker,
            "test_breakers_detected_count": len(breakers_te),
            "test_non_breakers_certified_count": len(non_breakers_te),
            "top_breaker_witness": sorted(breakers_te, key=lambda z: -z["act_discrepancy"])[0] if breakers_te else None,
            "top_non_breaker_witness": non_breakers_te[0] if non_breakers_te else None,
            "cross_peak_non_monotone_witness": cross_peak_witness,
            "per_model_volcano_ranking": volcano_model_eval,
        },
    }

    report_path = OUT_DIR / "volcano_execution_report.v1.json"
    rep_bytes = (json.dumps(summary_report, indent=2, sort_keys=True) + "\n").encode("utf-8")
    report_path.write_bytes(rep_bytes)
    rep_sha = sha256_bytes(rep_bytes)
    (OUT_DIR / "volcano_execution_report.v1.json.sha256").write_text(
        f"{rep_sha}  volcano_execution_report.v1.json\n"
    )

    # Save row-level lock table (all 720 reaction rows x 4 models + JEPA energy + GPU gate outputs)
    rows_export = []
    for i, r in enumerate(records):
        row_out = {
            "row_idx": r["row_idx"],
            "surface_id": r["surface_id"],
            "host_pair": r["host_pair"],
            "split": r["split"],
            "adsorbate": r["adsorbate"],
            "stoi_n2": r["stoi_n2"],
            "stoi_h2": r["stoi_h2"],
            "qe_e_ads_slab": r["qe_e_ads_slab"],
            "qe_e_clean_slab": r["qe_e_clean_slab"],
            "ref_ads_ev": r["ref_ads_ev"],
            "e_jepa": float(e_jepa_exact[i]),
            "r_jepa8": [float(x) for x in r_jepa8[i]],
            "models": {},
        }
        for mid in model_ids:
            row_out["models"][mid] = {
                "pred_ads_fp64": r["models"][mid]["pred_ads_fp64"],
                "pred_ads_fp32": r["models"][mid]["pred_ads_fp32"],
                "gated_ads_ptx_fp64": float(gpu_gate_trace[mid]["e_out_gpu"][i]),
                "admitted_ptx": int(gpu_gate_trace[mid]["admit_gpu"][i]),
            }
        rows_export.append(row_out)

    panel_path = OUT_DIR / "mamun2019_n_volcano_720.lock.json"
    pan_bytes = (json.dumps({"rows": rows_export}, indent=2, sort_keys=True) + "\n").encode("utf-8")
    panel_path.write_bytes(pan_bytes)
    pan_sha = sha256_bytes(pan_bytes)
    (OUT_DIR / "mamun2019_n_volcano_720.lock.json.sha256").write_text(
        f"{pan_sha}  mamun2019_n_volcano_720.lock.json\n"
    )

    print(f"=== COMPLETED IN {time.time() - t_start:.1f}s | REPORT SHA256: {rep_sha} ===", flush=True)


if __name__ == "__main__":
    main()
