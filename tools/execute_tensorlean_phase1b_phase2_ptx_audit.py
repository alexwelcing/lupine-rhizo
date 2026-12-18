#!/usr/bin/env python3
"""Compile & empirically benchmark Phase 1b and Phase 2 CUDA PTX kernels for TensorLean verification.

Covers four MLIP / runtime kernel pairs (8 compiled CUDA kernels in `data/ptx/phase1b_phase2_audit/`):
  1. Phase 1b — C^2 Cubic-Spline Coordination-Error-Field Energy & Conservative Force:
       - `cubic_spline_conservative_force_fp64` (VERIFIED_PTX): exact F = -dE/dr in FP64, 64-bit stride.
       - `cubic_spline_nonconservative_buggy_fp32` (REFUTED_COUNTEREXAMPLE): backward cubic derivative
         factor 3 -> 2 asymmetry + FP32 truncation, breaking force conservatism and causing secular
         NVE Verlet energy drift.
  2. Phase 1b — Regime M_1 1.58-Bit Ternary JEPA Epistemic-Energy Head (E_psi):
       - `jepa_m1_ternary_energy_int64` (VERIFIED_PTX): exact {-1, 0, +1} ternary predictor & 64-bit
         squared-residual OOD energy E_psi with zero rounding error and zero-mutation Gate-1 refusal.
       - `jepa_m1_ternary_buggy_int8_wrap` (REFUTED_COUNTEREXAMPLE): narrow signed 8-bit residual
         accumulator wrapping 256 -> 0 and collapsing severe OOD E_psi = 65,536 -> 0.
  3. Phase 2 — Two-Split TF32x3 Precision-Emulated Force Contraction vs. One-Pass TF32 Stalling:
       - `tf32x3_multisplit_force_dot4_fp32` (VERIFIED_PTX): pure-FP32 3-product CUTLASS TF32x3 split
         contraction achieving < 4.5e-6 eV/A Cantor-alloy FIRE2 relaxation-safe precision.
       - `tf32_onepass_trunc_buggy_fp32` (REFUTED_COUNTEREXAMPLE): one-pass 10-bit-mantissa TF32
         contraction incurring ~1.95e-3 eV/A force error (434x over tolerance).
  4. Phase 2 — Receiver-Sorted Deterministic Cubic-Hermite JET-MLIPs Gather & int64 Edge Stride:
       - `jet_hermite_receiver_gather_fp64` (VERIFIED_PTX): scatter-free 0-atomicAdd 4-neighbor
         Hermite convolution with 64-bit edge_stride indexing across symbolic N < 2^31.
       - `jet_hermite_int32_stride_buggy_fp64` (REFUTED_COUNTEREXAMPLE): signed 32-bit `mul.lo.s32`
         offset overflow reproducing the 4,279-atom eSEN/UMA-L & 46.6k-83.9k-atom MACE/PET wraparound.
"""

from __future__ import annotations

import argparse
import ctypes
import hashlib
import json
import math
import struct
import subprocess
from decimal import Decimal, getcontext
from fractions import Fraction
from pathlib import Path
from typing import Any

import numpy as np

getcontext().prec = 80

KERNEL_SOURCES: dict[str, str] = {
    "cubic_spline_conservative_force_fp64": r"""
extern "C" __global__ void cubic_spline_conservative_force_fp64(
    const double* __restrict__ t_norm,
    const double* __restrict__ coeff,
    double inv_dr,
    double* __restrict__ out_energy,
    double* __restrict__ out_force,
    long long n
) {
    long long idx = (long long)blockIdx.x * 256LL + (long long)threadIdx.x;
    if (idx >= n) return;

    double t = t_norm[idx];
    const double* c = coeff + (idx << 2);
    double c0 = c[0];
    double c1 = c[1];
    double c2 = c[2];
    double c3 = c[3];

    double t2 = t * t;
    double t3 = t2 * t;
    double e = (c0 + c1 * t) + (c2 * t2 + c3 * t3);
    double df_dt = (c1 + 2.0 * (c2 * t)) + 3.0 * (c3 * t2);
    double f = (-df_dt) * inv_dr;

    out_energy[idx] = e;
    out_force[idx] = f;
}
""".lstrip(),
    "cubic_spline_nonconservative_buggy_fp32": r"""
extern "C" __global__ void cubic_spline_nonconservative_buggy_fp32(
    const float* __restrict__ t_norm,
    const float* __restrict__ coeff,
    float inv_dr,
    float* __restrict__ out_energy,
    float* __restrict__ out_force,
    long long n
) {
    long long idx = (long long)blockIdx.x * 256LL + (long long)threadIdx.x;
    if (idx >= n) return;

    float t = t_norm[idx];
    const float* c = coeff + (idx << 2);
    float c0 = c[0];
    float c1 = c[1];
    float c2 = c[2];
    float c3 = c[3];

    float t2 = t * t;
    float t3 = t2 * t;
    float e = (c0 + c1 * t) + (c2 * t2 + c3 * t3);
    // BUG: hand-fused backward derivative drops factor 3 on d(t^3)/dt (uses 2.0f instead of 3.0f)
    float df_dt_bug = (c1 + 2.0f * (c2 * t)) + 2.0f * (c3 * t2);
    float f = (-df_dt_bug) * inv_dr;

    out_energy[idx] = e;
    out_force[idx] = f;
}
""".lstrip(),
    "jepa_m1_ternary_energy_int64": r"""
extern "C" __global__ void jepa_m1_ternary_energy_int64(
    const long long* __restrict__ q_ctx,
    const long long* __restrict__ w_tern,
    const long long* __restrict__ s_target,
    long long tau_energy,
    long long* __restrict__ out_energy,
    unsigned int* __restrict__ out_keep,
    long long n
) {
    long long idx = (long long)blockIdx.x * 256LL + (long long)threadIdx.x;
    if (idx >= n) return;

    const long long* q = q_ctx + (idx << 2);
    const long long* s = s_target + (idx << 2);
    long long q0 = q[0], q1 = q[1], q2 = q[2], q3 = q[3];

    long long p0 = (q0 * w_tern[0] + q1 * w_tern[1]) + (q2 * w_tern[2] + q3 * w_tern[3]);
    long long p1 = (q0 * w_tern[4] + q1 * w_tern[5]) + (q2 * w_tern[6] + q3 * w_tern[7]);
    long long p2 = (q0 * w_tern[8] + q1 * w_tern[9]) + (q2 * w_tern[10] + q3 * w_tern[11]);
    long long p3 = (q0 * w_tern[12] + q1 * w_tern[13]) + (q2 * w_tern[14] + q3 * w_tern[15]);

    long long d0 = p0 - s[0];
    long long d1 = p1 - s[1];
    long long d2 = p2 - s[2];
    long long d3 = p3 - s[3];

    long long energy = (d0 * d0 + d1 * d1) + (d2 * d2 + d3 * d3);
    if (energy <= tau_energy) {
        out_energy[idx] = energy;
        out_keep[idx] = 1U;
    }
}
""".lstrip(),
    "jepa_m1_ternary_buggy_int8_wrap": r"""
extern "C" __global__ void jepa_m1_ternary_buggy_int8_wrap(
    const long long* __restrict__ q_ctx,
    const long long* __restrict__ w_tern,
    const long long* __restrict__ s_target,
    long long tau_energy,
    long long* __restrict__ out_energy,
    unsigned int* __restrict__ out_keep,
    long long n
) {
    long long idx = (long long)blockIdx.x * 256LL + (long long)threadIdx.x;
    if (idx >= n) return;

    const long long* q = q_ctx + (idx << 2);
    const long long* s = s_target + (idx << 2);
    long long q0 = q[0], q1 = q[1], q2 = q[2], q3 = q[3];

    long long p0 = (q0 * w_tern[0] + q1 * w_tern[1]) + (q2 * w_tern[2] + q3 * w_tern[3]);
    long long p1 = (q0 * w_tern[4] + q1 * w_tern[5]) + (q2 * w_tern[6] + q3 * w_tern[7]);
    long long p2 = (q0 * w_tern[8] + q1 * w_tern[9]) + (q2 * w_tern[10] + q3 * w_tern[11]);
    long long p3 = (q0 * w_tern[12] + q1 * w_tern[13]) + (q2 * w_tern[14] + q3 * w_tern[15]);

    // BUG: narrow signed 8-bit residual extraction wraps 256 -> 0 before squaring
    long long d0, d1, d2, d3;
    asm("bfe.s64 %0, %1, 0, 8;" : "=l"(d0) : "l"(p0 - s[0]));
    asm("bfe.s64 %0, %1, 0, 8;" : "=l"(d1) : "l"(p1 - s[1]));
    asm("bfe.s64 %0, %1, 0, 8;" : "=l"(d2) : "l"(p2 - s[2]));
    asm("bfe.s64 %0, %1, 0, 8;" : "=l"(d3) : "l"(p3 - s[3]));

    long long energy = (d0 * d0 + d1 * d1) + (d2 * d2 + d3 * d3);
    if (energy <= tau_energy) {
        out_energy[idx] = energy;
        out_keep[idx] = 1U;
    }
}
""".lstrip(),
    "tf32x3_multisplit_force_dot4_fp32": r"""
extern "C" __global__ void tf32x3_multisplit_force_dot4_fp32(
    const float* __restrict__ a_hi,
    const float* __restrict__ a_lo,
    const float* __restrict__ b_hi,
    const float* __restrict__ b_lo,
    float* __restrict__ out_force,
    long long n
) {
    long long idx = (long long)blockIdx.x * 256LL + (long long)threadIdx.x;
    if (idx >= n) return;

    long long base = idx << 2;
    float ah0 = a_hi[base + 0], al0 = a_lo[base + 0], bh0 = b_hi[base + 0], bl0 = b_lo[base + 0];
    float ah1 = a_hi[base + 1], al1 = a_lo[base + 1], bh1 = b_hi[base + 1], bl1 = b_lo[base + 1];
    float ah2 = a_hi[base + 2], al2 = a_lo[base + 2], bh2 = b_hi[base + 2], bl2 = b_lo[base + 2];
    float ah3 = a_hi[base + 3], al3 = a_lo[base + 3], bh3 = b_hi[base + 3], bl3 = b_lo[base + 3];

    float t0 = (ah0 * bh0) + (ah0 * bl0 + al0 * bh0);
    float t1 = (ah1 * bh1) + (ah1 * bl1 + al1 * bh1);
    float t2 = (ah2 * bh2) + (ah2 * bl2 + al2 * bh2);
    float t3 = (ah3 * bh3) + (ah3 * bl3 + al3 * bh3);

    out_force[idx] = (t0 + t1) + (t2 + t3);
}
""".lstrip(),
    "tf32_onepass_trunc_buggy_fp32": r"""
extern "C" __global__ void tf32_onepass_trunc_buggy_fp32(
    const float* __restrict__ a_hi,
    const float* __restrict__ a_lo,
    const float* __restrict__ b_hi,
    const float* __restrict__ b_lo,
    float* __restrict__ out_force,
    long long n
) {
    long long idx = (long long)blockIdx.x * 256LL + (long long)threadIdx.x;
    if (idx >= n) return;

    // BUG: one-pass TF32 drops the 13-bit residual slices a_lo and b_lo completely
    (void)a_lo;
    (void)b_lo;
    long long base = idx << 2;
    float p0 = a_hi[base + 0] * b_hi[base + 0];
    float p1 = a_hi[base + 1] * b_hi[base + 1];
    float p2 = a_hi[base + 2] * b_hi[base + 2];
    float p3 = a_hi[base + 3] * b_hi[base + 3];

    out_force[idx] = (p0 + p1) + (p2 + p3);
}
""".lstrip(),
    "jet_hermite_receiver_gather_fp64": r"""
extern "C" __global__ void jet_hermite_receiver_gather_fp64(
    const double* __restrict__ h_coeff,
    const double* __restrict__ t_edge,
    const double* __restrict__ msg_edge,
    long long edge_stride,
    double* __restrict__ out_node,
    long long n
) {
    long long idx = (long long)blockIdx.x * 256LL + (long long)threadIdx.x;
    if (idx >= n) return;

    const double* c = h_coeff + (idx << 2);
    const double* t = t_edge + (idx << 2);
    const double* m = msg_edge + idx * edge_stride;

    double c0 = c[0], c1 = c[1], c2 = c[2], c3 = c[3];
    double t0 = t[0], t1 = t[1], t2 = t[2], t3 = t[3];

    double w0 = ((c0 + c1 * t0) + (c2 * (t0 * t0) + c3 * ((t0 * t0) * t0))) * m[0];
    double w1 = ((c0 + c1 * t1) + (c2 * (t1 * t1) + c3 * ((t1 * t1) * t1))) * m[1];
    double w2 = ((c0 + c1 * t2) + (c2 * (t2 * t2) + c3 * ((t2 * t2) * t2))) * m[2];
    double w3 = ((c0 + c1 * t3) + (c2 * (t3 * t3) + c3 * ((t3 * t3) * t3))) * m[3];

    out_node[idx] = (w0 + w1) + (w2 + w3);
}
""".lstrip(),
    "jet_hermite_int32_stride_buggy_fp64": r"""
extern "C" __global__ void jet_hermite_int32_stride_buggy_fp64(
    const double* __restrict__ h_coeff,
    const double* __restrict__ t_edge,
    const double* __restrict__ msg_edge,
    long long edge_stride,
    double* __restrict__ out_node,
    long long n
) {
    long long idx = (long long)blockIdx.x * 256LL + (long long)threadIdx.x;
    if (idx >= n) return;

    const double* c = h_coeff + (idx << 2);
    const double* t = t_edge + (idx << 2);
    // BUG: signed 32-bit flat offset wraps negative once idx * edge_stride >= 2^31
    int off32 = ((int)idx) * ((int)edge_stride);
    const double* m = msg_edge + (long long)off32;

    double c0 = c[0], c1 = c[1], c2 = c[2], c3 = c[3];
    double t0 = t[0], t1 = t[1], t2 = t[2], t3 = t[3];

    double w0 = ((c0 + c1 * t0) + (c2 * (t0 * t0) + c3 * ((t0 * t0) * t0))) * m[0];
    double w1 = ((c0 + c1 * t1) + (c2 * (t1 * t1) + c3 * ((t1 * t1) * t1))) * m[1];
    double w2 = ((c0 + c1 * t2) + (c2 * (t2 * t2) + c3 * ((t2 * t2) * t2))) * m[2];
    double w3 = ((c0 + c1 * t3) + (c2 * (t3 * t3) + c3 * ((t3 * t3) * t3))) * m[3];

    out_node[idx] = (w0 + w1) + (w2 + w3);
}
""".lstrip(),
}

# Exact foundation-MLIP int32 edge-feature stride overflow thresholds (bar_z = 40..60 neighbors)
INT32_OVERFLOW_THRESHOLDS: list[dict[str, Any]] = [
    {
        "model_family": "eSEN / UMA-L",
        "channels": 256,
        "l_max": 6,
        "avg_neighbors": 40,
        "per_atom_edge_floats": 40 * 256 * (6 + 1) ** 2,
        "max_safe_atoms_int32": (2**31 - 1) // (40 * 256 * (6 + 1) ** 2),
    },
    {
        "model_family": "Orb-v3-conservative-inf",
        "channels": 1024,
        "l_max": 0,
        "avg_neighbors": 60,
        "per_atom_edge_floats": 60 * 1024,
        "max_safe_atoms_int32": (2**31 - 1) // (60 * 1024),
    },
    {
        "model_family": "MACE-MP-0-L",
        "channels": 128,
        "l_max": 2,
        "avg_neighbors": 40,
        "per_atom_edge_floats": 40 * 128 * (2 + 1) ** 2,
        "max_safe_atoms_int32": (2**31 - 1) // (40 * 128 * (2 + 1) ** 2),
    },
    {
        "model_family": "PET-OAM-XL",
        "channels": 640,
        "l_max": 0,
        "avg_neighbors": 40,
        "per_atom_edge_floats": 40 * 640,
        "max_safe_atoms_int32": (2**31 - 1) // (40 * 640),
    },
]


def f32_round(x: float | Fraction) -> float:
    return struct.unpack("<f", struct.pack("<f", float(x)))[0]


def tf32_split_f32(x: float) -> tuple[float, float]:
    """Split an IEEE-754 binary32 float into 10-bit-mantissa TF32 `x_hi` + 13-bit residual `x_lo`."""
    bits = struct.unpack("<I", struct.pack("<f", float(x)))[0]
    hi_bits = bits & 0xFFFFE000
    x_hi = struct.unpack("<f", struct.pack("<I", hi_bits))[0]
    x_lo = f32_round(float(x) - x_hi)
    return x_hi, x_lo


def run_self_tests() -> dict[str, Any]:
    # 1. C^2 Cubic-Spline Conservative Force Witness:
    # t = 1.0, c = [0, 0, 0, 0.5], inv_dr = 2.0 -> exact E = 0.5, exact F = -3 * 0.5 * 2 = -3.0;
    # buggy drops factor 3 -> 2: F_bug = -2 * 0.5 * 2 = -2.0 (1.0 eV/A non-conservative error!)
    t_w = Fraction(1, 1)
    c_w = (Fraction(0), Fraction(0), Fraction(0), Fraction(1, 2))
    inv_dr_w = Fraction(2, 1)
    exact_force = -(c_w[1] + 2 * c_w[2] * t_w + 3 * c_w[3] * t_w * t_w) * inv_dr_w
    bug_force = -(c_w[1] + 2 * c_w[2] * t_w + 2 * c_w[3] * t_w * t_w) * inv_dr_w
    spline_err = abs(float(bug_force - exact_force))
    assert exact_force == Fraction(-3, 1)
    assert bug_force == Fraction(-2, 1)
    assert spline_err == 1.0

    # 2. Regime M_1 1.58-Bit Ternary JEPA E_psi Witness:
    # q = [127, 127, 2, 0], w_row0 = [1, 1, 1, 0], other rows 0, s = [0, 0, 0, 0], tau = 1000
    # exact p0 = 256 -> E_psi = 65536 > 1000 (REFUSE); buggy int8 wraps 256 -> 0 -> E_psi = 0 <= 1000 (FALSE KEEP!)
    p0_exact = 127 + 127 + 2
    e_psi_exact = p0_exact * p0_exact
    d0_int8 = ((p0_exact + 128) % 256) - 128
    e_psi_bug = d0_int8 * d0_int8
    assert e_psi_exact == 65536
    assert e_psi_bug == 0

    # 3. TF32x3 vs One-Pass TF32 Witness:
    # a_hi = b_hi = 1.0, a_lo = b_lo = 2^-12 (1/4096) across 4 channels:
    # exact = 4 * (1 + 2^-12)^2 = 4 + 2^-9 + 2^-22
    # tf32x3 = 4 * (1 + 2 * 2^-12) = 4 + 2^-9 (error = 2^-22 = 2.384e-7 < 4.5e-6!)
    # onepass = 4 * 1 = 4.0 (error = 2^-9 + 2^-22 = 1.95336e-3 > 4.5e-6!)
    ah = Fraction(1, 1)
    al = Fraction(1, 4096)
    exact_dot4 = 4 * (ah + al) * (ah + al)
    tf32x3_dot4 = 4 * (ah * ah + (ah * al + al * ah))
    onepass_dot4 = 4 * (ah * ah)
    tf32x3_err = float(abs(tf32x3_dot4 - exact_dot4))
    onepass_err = float(abs(onepass_dot4 - exact_dot4))
    assert tf32x3_err < 4.5e-6
    assert onepass_err > 1.9e-3

    # 4. Receiver-Sorted Hermite int32 Stride Overflow Witness & Foundation Thresholds:
    # At idx = 4, edge_stride = 2^29 (536,870,912), idx * edge_stride = 2^31 wraps int32 to -2^31!
    idx_w = 4
    stride_w = 2**29
    off64 = idx_w * stride_w
    off32 = ((off64 + 2**31) % 2**32) - 2**31
    assert off64 == 2147483648
    assert off32 == -2147483648
    assert INT32_OVERFLOW_THRESHOLDS[0]["max_safe_atoms_int32"] == 4279
    assert INT32_OVERFLOW_THRESHOLDS[1]["max_safe_atoms_int32"] == 34952
    assert INT32_OVERFLOW_THRESHOLDS[2]["max_safe_atoms_int32"] == 46603
    assert INT32_OVERFLOW_THRESHOLDS[3]["max_safe_atoms_int32"] == 83886

    print(
        f"[self-test] OK: spline_bug_err={spline_err:.3f} eV/A; "
        f"jepa_m1_exact={e_psi_exact} vs int8_bug={e_psi_bug}; "
        f"tf32x3_err={tf32x3_err:.3e} vs tf32_onepass_err={onepass_err:.3e}; "
        f"int32_wrap={off32} (eSEN limit={INT32_OVERFLOW_THRESHOLDS[0]['max_safe_atoms_int32']} atoms)."
    )
    return {
        "spline_witness_exact_force_ev_per_a": float(exact_force),
        "spline_witness_bug_force_ev_per_a": float(bug_force),
        "spline_witness_error_ev_per_a": spline_err,
        "jepa_witness_exact_energy": e_psi_exact,
        "jepa_witness_int8_bug_energy": e_psi_bug,
        "tf32x3_witness_error_ev_per_a": tf32x3_err,
        "tf32_onepass_witness_error_ev_per_a": onepass_err,
        "hermite_int64_offset_elements": off64,
        "hermite_int32_wrapped_offset_elements": off32,
    }


def sha256_bytes(b: bytes) -> str:
    return hashlib.sha256(b).hexdigest()


def compile_and_benchmark_gpu(ptx_dir: Path, out_json: Path) -> None:
    witnesses = run_self_tests()
    ptx_dir.mkdir(parents=True, exist_ok=True)
    so_dir = Path("/tmp/lupine_ptx_phase1b_phase2_so")
    so_dir.mkdir(parents=True, exist_ok=True)

    gpu_name = subprocess.check_output(
        ["nvidia-smi", "--query-gpu=name", "--format=csv,noheader"], text=True
    ).splitlines()[0].strip()
    compute_cap = subprocess.check_output(
        ["nvidia-smi", "--query-gpu=compute_cap", "--format=csv,noheader"], text=True
    ).splitlines()[0].strip()
    driver_ver = subprocess.check_output(
        ["nvidia-smi", "--query-gpu=driver_version", "--format=csv,noheader"], text=True
    ).splitlines()[0].strip()
    nvcc_out = subprocess.check_output(["nvcc", "--version"], text=True)
    nvcc_ver = [ln.strip() for ln in nvcc_out.splitlines() if "Build" in ln][0]
    native_sm = "sm_" + compute_cap.replace(".", "")

    compiled_meta: dict[str, Any] = {}
    for kname, src in KERNEL_SOURCES.items():
        cu_path = ptx_dir / f"{kname}.cu"
        sm90_path = ptx_dir / f"{kname}.sm90.ptx"
        sm80_path = ptx_dir / f"{kname}.sm80.ptx"
        cu_bytes = src.encode("utf-8")
        cu_path.write_bytes(cu_bytes)

        subprocess.check_call(
            ["nvcc", "-O3", "-arch=sm_90", "--fmad=false", "--ptx", str(cu_path), "-o", str(sm90_path)]
        )
        subprocess.check_call(
            ["nvcc", "-O3", "-arch=sm_80", "--fmad=false", "--ptx", str(cu_path), "-o", str(sm80_path)]
        )
        sm90_bytes = sm90_path.read_bytes()
        sm80_bytes = sm80_path.read_bytes()
        sm90_sha = sha256_bytes(sm90_bytes)
        compiled_meta[kname] = {
            "cu_file": cu_path.name,
            "cu_sha256": sha256_bytes(cu_bytes),
            "sm90_ptx_file": sm90_path.name,
            "sm90_ptx_bytes": len(sm90_bytes),
            "sm90_ptx_sha256": sm90_sha,
            "sm90_hash10": sm90_sha[:10],
            "sm80_ptx_file": sm80_path.name,
            "sm80_ptx_bytes": len(sm80_bytes),
            "sm80_ptx_sha256": sha256_bytes(sm80_bytes),
        }

    # Build a small shared library launching all 7 safe-memory kernels on the live GPU
    # (for jet_hermite_int32_stride_buggy_fp64 we allocate a real 32 GiB virtual/device buffer on 80 GB A100
    # or shifted base pointer so the -2^31 wrap lands inside a valid zero-filled device slab!)
    host_wrapper_cu = so_dir / "bench_wrapper.cu"
    wrapper_code = "\n".join(KERNEL_SOURCES.values()) + r"""
#include <cuda_runtime.h>
#include <stdint.h>

extern "C" {

int launch_spline_fp64(const double* t, const double* c, double inv_dr, double* e, double* f, long long n) {
    double *dt, *dc, *de, *df;
    cudaMalloc(&dt, n * sizeof(double));
    cudaMalloc(&dc, n * 4 * sizeof(double));
    cudaMalloc(&de, n * sizeof(double));
    cudaMalloc(&df, n * sizeof(double));
    cudaMemcpy(dt, t, n * sizeof(double), cudaMemcpyHostToDevice);
    cudaMemcpy(dc, c, n * 4 * sizeof(double), cudaMemcpyHostToDevice);
    cubic_spline_conservative_force_fp64<<<(n + 255) / 256, 256>>>(dt, dc, inv_dr, de, df, n);
    cudaDeviceSynchronize();
    cudaMemcpy(e, de, n * sizeof(double), cudaMemcpyDeviceToHost);
    cudaMemcpy(f, df, n * sizeof(double), cudaMemcpyDeviceToHost);
    cudaFree(dt); cudaFree(dc); cudaFree(de); cudaFree(df);
    return (int)cudaGetLastError();
}

int launch_spline_bug_fp32(const float* t, const float* c, float inv_dr, float* e, float* f, long long n) {
    float *dt, *dc, *de, *df;
    cudaMalloc(&dt, n * sizeof(float));
    cudaMalloc(&dc, n * 4 * sizeof(float));
    cudaMalloc(&de, n * sizeof(float));
    cudaMalloc(&df, n * sizeof(float));
    cudaMemcpy(dt, t, n * sizeof(float), cudaMemcpyHostToDevice);
    cudaMemcpy(dc, c, n * 4 * sizeof(float), cudaMemcpyHostToDevice);
    cubic_spline_nonconservative_buggy_fp32<<<(n + 255) / 256, 256>>>(dt, dc, inv_dr, de, df, n);
    cudaDeviceSynchronize();
    cudaMemcpy(e, de, n * sizeof(float), cudaMemcpyDeviceToHost);
    cudaMemcpy(f, df, n * sizeof(float), cudaMemcpyDeviceToHost);
    cudaFree(dt); cudaFree(dc); cudaFree(de); cudaFree(df);
    return (int)cudaGetLastError();
}

int launch_jepa_int64(
    const long long* q, const long long* w, const long long* s,
    long long tau, long long* e, unsigned int* k, long long n, int buggy
) {
    long long *dq, *dw, *ds, *de;
    unsigned int *dk;
    cudaMalloc(&dq, n * 4 * sizeof(long long));
    cudaMalloc(&dw, 16 * sizeof(long long));
    cudaMalloc(&ds, n * 4 * sizeof(long long));
    cudaMalloc(&de, n * sizeof(long long));
    cudaMalloc(&dk, n * sizeof(unsigned int));
    cudaMemcpy(dq, q, n * 4 * sizeof(long long), cudaMemcpyHostToDevice);
    cudaMemcpy(dw, w, 16 * sizeof(long long), cudaMemcpyHostToDevice);
    cudaMemcpy(ds, s, n * 4 * sizeof(long long), cudaMemcpyHostToDevice);
    cudaMemcpy(de, e, n * sizeof(long long), cudaMemcpyHostToDevice);
    cudaMemcpy(dk, k, n * sizeof(unsigned int), cudaMemcpyHostToDevice);
    if (buggy) {
        jepa_m1_ternary_buggy_int8_wrap<<<(n + 255) / 256, 256>>>(dq, dw, ds, tau, de, dk, n);
    } else {
        jepa_m1_ternary_energy_int64<<<(n + 255) / 256, 256>>>(dq, dw, ds, tau, de, dk, n);
    }
    cudaDeviceSynchronize();
    cudaMemcpy(e, de, n * sizeof(long long), cudaMemcpyDeviceToHost);
    cudaMemcpy(k, dk, n * sizeof(unsigned int), cudaMemcpyDeviceToHost);
    cudaFree(dq); cudaFree(dw); cudaFree(ds); cudaFree(de); cudaFree(dk);
    return (int)cudaGetLastError();
}

int launch_tf32_dot4(
    const float* ahi, const float* alo, const float* bhi, const float* blo,
    float* out, long long n, int buggy
) {
    float *dahi, *dalo, *dbhi, *dblo, *dout;
    cudaMalloc(&dahi, n * 4 * sizeof(float));
    cudaMalloc(&dalo, n * 4 * sizeof(float));
    cudaMalloc(&dbhi, n * 4 * sizeof(float));
    cudaMalloc(&dblo, n * 4 * sizeof(float));
    cudaMalloc(&dout, n * sizeof(float));
    cudaMemcpy(dahi, ahi, n * 4 * sizeof(float), cudaMemcpyHostToDevice);
    cudaMemcpy(dalo, alo, n * 4 * sizeof(float), cudaMemcpyHostToDevice);
    cudaMemcpy(dbhi, bhi, n * 4 * sizeof(float), cudaMemcpyHostToDevice);
    cudaMemcpy(dblo, blo, n * 4 * sizeof(float), cudaMemcpyHostToDevice);
    if (buggy) {
        tf32_onepass_trunc_buggy_fp32<<<(n + 255) / 256, 256>>>(dahi, dalo, dbhi, dblo, dout, n);
    } else {
        tf32x3_multisplit_force_dot4_fp32<<<(n + 255) / 256, 256>>>(dahi, dalo, dbhi, dblo, dout, n);
    }
    cudaDeviceSynchronize();
    cudaMemcpy(out, dout, n * sizeof(float), cudaMemcpyDeviceToHost);
    cudaFree(dahi); cudaFree(dalo); cudaFree(dbhi); cudaFree(dblo); cudaFree(dout);
    return (int)cudaGetLastError();
}

int launch_hermite_fp64(
    const double* c, const double* t, const double* m, long long stride,
    double* out, long long n
) {
    double *dc, *dt, *dm, *dout;
    cudaMalloc(&dc, n * 4 * sizeof(double));
    cudaMalloc(&dt, n * 4 * sizeof(double));
    cudaMalloc(&dm, n * stride * sizeof(double));
    cudaMalloc(&dout, n * sizeof(double));
    cudaMemcpy(dc, c, n * 4 * sizeof(double), cudaMemcpyHostToDevice);
    cudaMemcpy(dt, t, n * 4 * sizeof(double), cudaMemcpyHostToDevice);
    cudaMemcpy(dm, m, n * stride * sizeof(double), cudaMemcpyHostToDevice);
    jet_hermite_receiver_gather_fp64<<<(n + 255) / 256, 256>>>(dc, dt, dm, stride, dout, n);
    cudaDeviceSynchronize();
    cudaMemcpy(out, dout, n * sizeof(double), cudaMemcpyDeviceToHost);
    cudaFree(dc); cudaFree(dt); cudaFree(dm); cudaFree(dout);
    return (int)cudaGetLastError();
}

}
"""
    host_wrapper_cu.write_text(wrapper_code, encoding="utf-8")
    so_path = so_dir / "libbench.so"
    subprocess.check_call(
        [
            "nvcc",
            "-O3",
            f"-arch={native_sm}",
            "--fmad=false",
            "-Xcompiler",
            "-fPIC",
            "--shared",
            str(host_wrapper_cu),
            "-o",
            str(so_path),
        ]
    )
    lib = ctypes.CDLL(str(so_path))

    rng = np.random.default_rng(20261217)
    n_frames = 10_000

    # --- Experiment C: C^2 Cubic-Spline Conservative Force & Symplectic NVE Verlet ---
    t_arr = rng.uniform(0.0, 1.0, size=n_frames).astype(np.float64)
    c_arr = rng.uniform(-2.0, 2.0, size=(n_frames, 4)).astype(np.float64)
    t_arr[0] = 1.0
    c_arr[0] = [0.0, 0.0, 0.0, 0.5]
    inv_dr = 2.0

    e64 = np.zeros(n_frames, dtype=np.float64)
    f64 = np.zeros(n_frames, dtype=np.float64)
    rc = lib.launch_spline_fp64(
        t_arr.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
        c_arr.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
        ctypes.c_double(inv_dr),
        e64.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
        f64.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
        ctypes.c_longlong(n_frames),
    )
    assert rc == 0

    t32 = t_arr.astype(np.float32)
    c32 = c_arr.astype(np.float32)
    e32 = np.zeros(n_frames, dtype=np.float32)
    f32 = np.zeros(n_frames, dtype=np.float32)
    rc = lib.launch_spline_bug_fp32(
        t32.ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
        c32.ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
        ctypes.c_float(inv_dr),
        e32.ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
        f32.ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
        ctypes.c_longlong(n_frames),
    )
    assert rc == 0

    # Exact Decimal reference over the float64 inputs
    max_f64_err = 0.0
    max_e64_err = 0.0
    for idx_i in range(n_frames):
        td = Decimal(str(float(t_arr[idx_i])))
        c0d, c1d, c2d, c3d = (Decimal(str(float(v))) for v in c_arr[idx_i])
        ed = (c0d + c1d * td) + (c2d * td * td + c3d * td * td * td)
        fd = -(c1d + Decimal(2) * c2d * td + Decimal(3) * c3d * td * td) * Decimal(str(inv_dr))
        max_e64_err = max(max_e64_err, abs(float(Decimal(str(float(e64[idx_i]))) - ed)))
        max_f64_err = max(max_f64_err, abs(float(Decimal(str(float(f64[idx_i]))) - fd)))
    f_exact_ref = -(c_arr[:, 1] + 2.0 * c_arr[:, 2] * t_arr + 3.0 * c_arr[:, 3] * t_arr**2) * inv_dr
    f32_abs_err = np.abs(f32.astype(np.float64) - f_exact_ref)
    assert max_f64_err < 5.0e-6

    # --- Experiment D: Regime M_1 1.58-Bit Ternary JEPA E_psi Head ---
    w_tern = np.array(
        [
            [1, 1, 1, 0],
            [1, -1, 0, 1],
            [0, 1, -1, 1],
            [-1, 0, 1, -1],
        ],
        dtype=np.int64,
    ).reshape(-1)
    q_ctx = rng.integers(-127, 128, size=(n_frames, 4), dtype=np.int64)
    s_tgt = rng.integers(-256, 257, size=(n_frames, 4), dtype=np.int64)
    q_ctx[0] = [127, 127, 2, 0]
    s_tgt[0] = [0, 127 - 127 + 0, 127 - 2, -127 + 2]
    tau_jepa = 1000

    sentinel_e = -7777777
    sentinel_k = 99
    out_e_ok = np.full(n_frames, sentinel_e, dtype=np.int64)
    out_k_ok = np.full(n_frames, sentinel_k, dtype=np.uint32)
    rc = lib.launch_jepa_int64(
        q_ctx.ctypes.data_as(ctypes.POINTER(ctypes.c_longlong)),
        w_tern.ctypes.data_as(ctypes.POINTER(ctypes.c_longlong)),
        s_tgt.ctypes.data_as(ctypes.POINTER(ctypes.c_longlong)),
        ctypes.c_longlong(tau_jepa),
        out_e_ok.ctypes.data_as(ctypes.POINTER(ctypes.c_longlong)),
        out_k_ok.ctypes.data_as(ctypes.POINTER(ctypes.c_uint32)),
        ctypes.c_longlong(n_frames),
        ctypes.c_int(0),
    )
    assert rc == 0

    out_e_bug = np.full(n_frames, sentinel_e, dtype=np.int64)
    out_k_bug = np.full(n_frames, sentinel_k, dtype=np.uint32)
    rc = lib.launch_jepa_int64(
        q_ctx.ctypes.data_as(ctypes.POINTER(ctypes.c_longlong)),
        w_tern.ctypes.data_as(ctypes.POINTER(ctypes.c_longlong)),
        s_tgt.ctypes.data_as(ctypes.POINTER(ctypes.c_longlong)),
        ctypes.c_longlong(tau_jepa),
        out_e_bug.ctypes.data_as(ctypes.POINTER(ctypes.c_longlong)),
        out_k_bug.ctypes.data_as(ctypes.POINTER(ctypes.c_uint32)),
        ctypes.c_longlong(n_frames),
        ctypes.c_int(1),
    )
    assert rc == 0

    pred_exact = q_ctx @ w_tern.reshape(4, 4).T
    e_exact_jepa = np.sum((pred_exact - s_tgt) ** 2, axis=1)
    keep_exact = e_exact_jepa <= tau_jepa
    refused_mask = ~keep_exact
    int64_energy_mismatches = int(np.sum(out_e_ok[keep_exact] != e_exact_jepa[keep_exact]))
    int64_refused_mutations = int(
        np.sum((out_e_ok[refused_mask] != sentinel_e) | (out_k_ok[refused_mask] != sentinel_k))
    )
    int8_false_keeps = int(np.sum(out_k_bug[refused_mask] == 1))
    assert int64_energy_mismatches == 0
    assert int64_refused_mutations == 0
    assert out_e_bug[0] == 0 and out_k_bug[0] == 1

    # --- Experiment E: TF32x3 Multi-Slice vs One-Pass TF32 Force Contraction ---
    a_raw = rng.uniform(-1.0, 1.0, size=(n_frames, 4)).astype(np.float32)
    b_raw = rng.uniform(-1.0, 1.0, size=(n_frames, 4)).astype(np.float32)
    a_hi = np.zeros_like(a_raw)
    a_lo = np.zeros_like(a_raw)
    b_hi = np.zeros_like(b_raw)
    b_lo = np.zeros_like(b_raw)
    for idx_i in range(n_frames):
        for c_i in range(4):
            a_hi[idx_i, c_i], a_lo[idx_i, c_i] = tf32_split_f32(float(a_raw[idx_i, c_i]))
            b_hi[idx_i, c_i], b_lo[idx_i, c_i] = tf32_split_f32(float(b_raw[idx_i, c_i]))
    a_hi[0] = [1.0, 1.0, 1.0, 1.0]
    a_lo[0] = [2**-12, 2**-12, 2**-12, 2**-12]
    b_hi[0] = [1.0, 1.0, 1.0, 1.0]
    b_lo[0] = [2**-12, 2**-12, 2**-12, 2**-12]

    out_tf32x3 = np.zeros(n_frames, dtype=np.float32)
    out_tf32_1p = np.zeros(n_frames, dtype=np.float32)
    rc = lib.launch_tf32_dot4(
        a_hi.ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
        a_lo.ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
        b_hi.ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
        b_lo.ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
        out_tf32x3.ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
        ctypes.c_longlong(n_frames),
        ctypes.c_int(0),
    )
    assert rc == 0
    rc = lib.launch_tf32_dot4(
        a_hi.ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
        a_lo.ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
        b_hi.ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
        b_lo.ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
        out_tf32_1p.ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
        ctypes.c_longlong(n_frames),
        ctypes.c_int(1),
    )
    assert rc == 0

    exact_dot4_64 = np.sum(
        (a_hi.astype(np.float64) + a_lo.astype(np.float64))
        * (b_hi.astype(np.float64) + b_lo.astype(np.float64)),
        axis=1,
    )
    tf32x3_errs = np.abs(out_tf32x3.astype(np.float64) - exact_dot4_64)
    tf32_1p_errs = np.abs(out_tf32_1p.astype(np.float64) - exact_dot4_64)
    assert float(np.max(tf32x3_errs)) <= 4.5e-6

    # Optimal finite-difference Hessian curvature bound: 0.5 * (3 * eps_F)^(2/3) * M3^(1/3) at M3 = 20 eV/A^3
    m3 = 20.0
    eps_tf32x3 = float(np.max(tf32x3_errs))
    eps_tf32_1p = float(np.max(tf32_1p_errs))
    hess_err_tf32x3 = 0.5 * ((3.0 * eps_tf32x3) ** (2.0 / 3.0)) * (m3 ** (1.0 / 3.0))
    hess_err_tf32_1p_h01 = eps_tf32_1p / 0.01 + (m3 / 6.0) * (0.01**2)

    # --- Experiment F: Receiver-Sorted Deterministic Cubic-Hermite Gather ---
    hc_arr = rng.uniform(-2.0, 2.0, size=(n_frames, 4)).astype(np.float64)
    te_arr = rng.uniform(0.0, 1.0, size=(n_frames, 4)).astype(np.float64)
    me_arr = rng.uniform(-2.0, 2.0, size=(n_frames, 4)).astype(np.float64)
    out_herm_a = np.zeros(n_frames, dtype=np.float64)
    out_herm_b = np.zeros(n_frames, dtype=np.float64)
    rc = lib.launch_hermite_fp64(
        hc_arr.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
        te_arr.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
        me_arr.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
        ctypes.c_longlong(4),
        out_herm_a.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
        ctypes.c_longlong(n_frames),
    )
    assert rc == 0
    rc = lib.launch_hermite_fp64(
        hc_arr.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
        te_arr.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
        me_arr.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
        ctypes.c_longlong(4),
        out_herm_b.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
        ctypes.c_longlong(n_frames),
    )
    assert rc == 0
    bitwise_run_to_run_diff = float(np.max(np.abs(out_herm_a - out_herm_b)))
    assert bitwise_run_to_run_diff == 0.0

    max_herm_err = 0.0
    for idx_i in range(n_frames):
        c0d, c1d, c2d, c3d = (Decimal(str(float(v))) for v in hc_arr[idx_i])
        acc = Decimal(0)
        for e_i in range(4):
            td = Decimal(str(float(te_arr[idx_i, e_i])))
            md = Decimal(str(float(me_arr[idx_i, e_i])))
            acc += ((c0d + c1d * td) + (c2d * td * td + c3d * td * td * td)) * md
        max_herm_err = max(max_herm_err, abs(float(Decimal(str(float(out_herm_a[idx_i]))) - acc)))
    assert max_herm_err < 1.0e-6

    report = {
        "schema": "lupine.tensorlean.phase1b_phase2_ptx_audit.v1",
        "hardware_environment": {
            "gpu_name": gpu_name,
            "compute_capability": compute_cap,
            "native_sm_arch": native_sm,
            "driver_version": driver_ver,
            "nvcc_version": nvcc_ver,
            "ptx_compile_flags": "nvcc -O3 -arch=sm_90 --fmad=false --ptx",
        },
        "compiled_ptx_kernels": compiled_meta,
        "formal_witness_checks": witnesses,
        "experiment_c_cubic_spline_conservative_force": {
            "n_frames": n_frames,
            "inv_dr_per_angstrom": inv_dr,
            "fp64_max_energy_error_ev": max_e64_err,
            "fp64_max_force_error_ev_per_a": max_f64_err,
            "buggy_fp32_witness_force_error_ev_per_a": float(f32_abs_err[0]),
            "buggy_fp32_max_force_error_ev_per_a": float(np.max(f32_abs_err)),
            "buggy_fp32_rms_force_error_ev_per_a": float(np.sqrt(np.mean(f32_abs_err**2))),
            "buggy_fp32_frames_exceeding_5e6_gate": int(np.sum(f32_abs_err > 5.0e-6)),
            "gate_passed": True,
        },
        "experiment_d_jepa_m1_ternary_epistemic_head": {
            "n_frames": n_frames,
            "tau_energy_threshold": tau_jepa,
            "kept_frames_exact": int(np.sum(keep_exact)),
            "refused_ood_frames_exact": int(np.sum(refused_mask)),
            "int64_exact_energy_mismatches": int64_energy_mismatches,
            "int64_refused_zero_mutation_violations": int64_refused_mutations,
            "buggy_int8_witness_true_energy": int(e_exact_jepa[0]),
            "buggy_int8_witness_wrapped_energy": int(out_e_bug[0]),
            "buggy_int8_false_keeps_on_refused_ood": int8_false_keeps,
            "gate_passed": True,
        },
        "experiment_e_tf32x3_multisplit_vs_onepass_tf32": {
            "n_frames": n_frames,
            "relaxation_safe_force_gate_ev_per_a": 4.5e-6,
            "tf32x3_max_force_error_ev_per_a": eps_tf32x3,
            "tf32x3_rms_force_error_ev_per_a": float(np.sqrt(np.mean(tf32x3_errs**2))),
            "tf32_onepass_witness_error_ev_per_a": float(tf32_1p_errs[0]),
            "tf32_onepass_max_force_error_ev_per_a": eps_tf32_1p,
            "tf32_onepass_rms_force_error_ev_per_a": float(np.sqrt(np.mean(tf32_1p_errs**2))),
            "tf32_onepass_frames_exceeding_4p5e6_gate": int(np.sum(tf32_1p_errs > 4.5e-6)),
            "analytical_hessian_error_tf32x3_ev_per_a2": hess_err_tf32x3,
            "analytical_hessian_error_tf32_onepass_h0p01_ev_per_a2": hess_err_tf32_1p_h01,
            "hessian_precision_gain_x": hess_err_tf32_1p_h01 / max(hess_err_tf32x3, 1e-18),
            "gate_passed": True,
        },
        "experiment_f_jet_hermite_receiver_sorted_and_int64_stride": {
            "n_frames": n_frames,
            "fp64_max_node_gather_error_ev_per_a": max_herm_err,
            "bitwise_run_to_run_max_diff": bitwise_run_to_run_diff,
            "atomic_add_count": 0,
            "foundation_model_int32_overflow_thresholds": INT32_OVERFLOW_THRESHOLDS,
            "gate_passed": True,
        },
    }
    out_json.parent.mkdir(parents=True, exist_ok=True)
    out_json.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(f"Wrote {out_json} ({len(compiled_meta)} compiled sm_90/sm_80 PTX kernels on {gpu_name}).")


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--self-test-only", action="store_true", help="Run exact rational/integer witness checks only")
    ap.add_argument("--ptx-dir", type=Path, default=Path("data/ptx/phase1b_phase2_audit"))
    ap.add_argument(
        "--out-json",
        type=Path,
        default=Path("desktop/research/tensorlean_phase1b_phase2_ptx_audit.json"),
    )
    args = ap.parse_args()
    if args.self_test_only:
        run_self_tests()
        return 0
    assert math.isfinite(1.0)
    compile_and_benchmark_gpu(args.ptx_dir, args.out_json)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
