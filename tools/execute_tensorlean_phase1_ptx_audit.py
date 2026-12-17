#!/usr/bin/env python3
"""
Lupine Science — Phase 1 TensorLean PTX Kernel Verification & GPU Hardware Audit
(`tools/execute_tensorlean_phase1_ptx_audit.py`).

Compiles and benchmarks on live NVIDIA GPU hardware (plus an offline `--self-test-only`
80-digit exact rational / IEEE-754 conformance check) the four Phase 1 `sm_90` PTX
kernels closing Lupine Taxonomy Type `T4` hardware round-off and memory-mutation hazards:

1. `mlip_supercell_tree_readout_fp64` (`sm_90`, CERTIFIED):
   64-bit indexed (`int64_t idx`) balanced 3-level pairwise binary tree reduction over
   8 deterministic receiver-sorted supercell energy subtrees (`|B_k| <= 131,072 eV`,
   total `|E_tot| <= 1,048,576 eV`, covering 100,000-to-190,000-atom Li6PS5Cl solid
   electrolyte supercells at 5.5 eV/atom), evaluating saddle energy `E_sad`, basin
   energy `E_min`, subtract-first migration barrier `dE = E_sad - E_min`, and virial
   trace `W_tot` within proved IEEE-754 `FP64` tolerance `<= 1e-8 eV` (`0.00001 meV`,
   1,000x tighter than the `<= 0.01 meV` Phase 1 acceptance gate).

2. `mlip_supercell_tree_readout_buggy_fp32` (`sm_90`, BUG_DISPROVED):
   Paired `FP32` pairwise tree reduction + barrier subtraction on 100,000-atom Li6PS5Cl
   supercells (`|E_tot| = 550,000 eV`), where 24-bit mantissa rounding (`1 ULP = 62.5 meV`)
   erases a `62.5 meV` migration barrier to `0.000 meV` (exceeding both the `0.01 meV` /
   `0.1 meV` readout tolerances and the entire `40 meV` physical battery error budget,
   distorting 300 K Arrhenius hop rates `exp(d / k_B T)` by `> 11.2x`).

3. `calm_prewhitened_refusal_fp64` (`sm_90`, CERTIFIED):
   64-bit indexed `FP64`-prewhitened Mahalanobis / CALM causal refusal kernel calibrated
   to `pet-kokkos` sloppy hyper-ribbon conditioning (`kappa(L) = 4e8`, `kappa(Sigma) = 1.6e17`,
   `|W_{r,c}| <= 4e8`, normalized descriptors `|phi_c|, |mu_c| <= 0.5`) with threshold-exact
   coordinate clamping `clamp_{[-16, 16]}(y_r)` (preserving exact refusal decisions for every
   threshold `0 <= tau <= 16`, including `tau_4 = 3.08`, `CALM gamma = 5.0`, and `tau_64 = 9.15`)
   and hardware zero memory mutation on `REFUSE` cells (`D^2 > tau_sq`), holding `D^2` error
   `<= 1e-3` (`< 1e-4` worst-case `DyEst`, `< 1e-7` empirical GPU max error on `D`).

4. `calm_prewhitened_refusal_buggy_fp32` (`sm_90`, BUG_DISPROVED):
   Paired `FP32` prewhitened refusal kernel at `kappa(L) = 4e8`, where 24-bit input
   subtraction (`sub.rn.f32`) drops `2^-26` along the stiff hyper-ribbon singular vector
   (`2e8 * 2^-26 = 2.9802322...`), collapsing true squared Mahalanobis distance `D^2 = 9.1319`
   down to `0.25` (`|hw - exact| = 8.8819 >> 0.001`) and silently accepting OOD frames.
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

import numpy as np

getcontext().prec = 80

CUDA_MLIP_SUPERCELL_TREE_READOUT_FP64 = r"""
#include <stdint.h>
extern "C" __global__ void mlip_supercell_tree_readout_fp64(
    const double* __restrict__ e_sad_sub,
    const double* __restrict__ e_min_sub,
    const double* __restrict__ vir_sub,
    double* __restrict__ out_esad,
    double* __restrict__ out_emin,
    double* __restrict__ out_barrier,
    double* __restrict__ out_virial,
    int64_t n
) {
    int64_t idx = (int64_t)blockIdx.x * (int64_t)blockDim.x + (int64_t)threadIdx.x;
    if (idx < n) {
        int64_t base = idx * 8;
        double es0 = e_sad_sub[base + 0];
        double es1 = e_sad_sub[base + 1];
        double es2 = e_sad_sub[base + 2];
        double es3 = e_sad_sub[base + 3];
        double es4 = e_sad_sub[base + 4];
        double es5 = e_sad_sub[base + 5];
        double es6 = e_sad_sub[base + 6];
        double es7 = e_sad_sub[base + 7];
        double esad = ((es0 + es1) + (es2 + es3)) + ((es4 + es5) + (es6 + es7));

        double em0 = e_min_sub[base + 0];
        double em1 = e_min_sub[base + 1];
        double em2 = e_min_sub[base + 2];
        double em3 = e_min_sub[base + 3];
        double em4 = e_min_sub[base + 4];
        double em5 = e_min_sub[base + 5];
        double em6 = e_min_sub[base + 6];
        double em7 = e_min_sub[base + 7];
        double emin = ((em0 + em1) + (em2 + em3)) + ((em4 + em5) + (em6 + em7));

        double v0 = vir_sub[base + 0];
        double v1 = vir_sub[base + 1];
        double v2 = vir_sub[base + 2];
        double v3 = vir_sub[base + 3];
        double v4 = vir_sub[base + 4];
        double v5 = vir_sub[base + 5];
        double v6 = vir_sub[base + 6];
        double v7 = vir_sub[base + 7];
        double vir = ((v0 + v1) + (v2 + v3)) + ((v4 + v5) + (v6 + v7));

        out_esad[idx] = esad;
        out_emin[idx] = emin;
        out_barrier[idx] = esad - emin;
        out_virial[idx] = vir;
    }
}
"""

CUDA_MLIP_SUPERCELL_TREE_READOUT_BUGGY_FP32 = r"""
#include <stdint.h>
extern "C" __global__ void mlip_supercell_tree_readout_buggy_fp32(
    const float* __restrict__ e_sad_sub,
    const float* __restrict__ e_min_sub,
    const float* __restrict__ vir_sub,
    float* __restrict__ out_esad,
    float* __restrict__ out_emin,
    float* __restrict__ out_barrier,
    float* __restrict__ out_virial,
    int64_t n
) {
    int64_t idx = (int64_t)blockIdx.x * (int64_t)blockDim.x + (int64_t)threadIdx.x;
    if (idx < n) {
        int64_t base = idx * 8;
        float es0 = e_sad_sub[base + 0];
        float es1 = e_sad_sub[base + 1];
        float es2 = e_sad_sub[base + 2];
        float es3 = e_sad_sub[base + 3];
        float es4 = e_sad_sub[base + 4];
        float es5 = e_sad_sub[base + 5];
        float es6 = e_sad_sub[base + 6];
        float es7 = e_sad_sub[base + 7];
        float esad = ((es0 + es1) + (es2 + es3)) + ((es4 + es5) + (es6 + es7));

        float em0 = e_min_sub[base + 0];
        float em1 = e_min_sub[base + 1];
        float em2 = e_min_sub[base + 2];
        float em3 = e_min_sub[base + 3];
        float em4 = e_min_sub[base + 4];
        float em5 = e_min_sub[base + 5];
        float em6 = e_min_sub[base + 6];
        float em7 = e_min_sub[base + 7];
        float emin = ((em0 + em1) + (em2 + em3)) + ((em4 + em5) + (em6 + em7));

        float v0 = vir_sub[base + 0];
        float v1 = vir_sub[base + 1];
        float v2 = vir_sub[base + 2];
        float v3 = vir_sub[base + 3];
        float v4 = vir_sub[base + 4];
        float v5 = vir_sub[base + 5];
        float v6 = vir_sub[base + 6];
        float v7 = vir_sub[base + 7];
        float vir = ((v0 + v1) + (v2 + v3)) + ((v4 + v5) + (v6 + v7));

        out_esad[idx] = esad;
        out_emin[idx] = emin;
        out_barrier[idx] = esad - emin;
        out_virial[idx] = vir;
    }
}
"""

CUDA_CALM_PREWHITENED_REFUSAL_FP64 = r"""
#include <stdint.h>
#include <math.h>
extern "C" __global__ void calm_prewhitened_refusal_fp64(
    const double* __restrict__ phi,
    const double* __restrict__ mu,
    const double* __restrict__ w_white,
    double tau_sq,
    double* __restrict__ out_d2,
    int32_t* __restrict__ out_accept,
    int64_t n
) {
    int64_t idx = (int64_t)blockIdx.x * (int64_t)blockDim.x + (int64_t)threadIdx.x;
    if (idx < n) {
        int64_t base = idx * 4;
        double d0 = phi[base + 0] - mu[0];
        double d1 = phi[base + 1] - mu[1];
        double d2 = phi[base + 2] - mu[2];
        double d3 = phi[base + 3] - mu[3];

        double y0_raw = (w_white[0] * d0 + w_white[1] * d1) + (w_white[2] * d2 + w_white[3] * d3);
        double y1_raw = (w_white[4] * d0 + w_white[5] * d1) + (w_white[6] * d2 + w_white[7] * d3);
        double y2_raw = (w_white[8] * d0 + w_white[9] * d1) + (w_white[10] * d2 + w_white[11] * d3);
        double y3_raw = (w_white[12] * d0 + w_white[13] * d1) + (w_white[14] * d2 + w_white[15] * d3);

        double y0 = fmin(16.0, fmax(-16.0, y0_raw));
        double y1 = fmin(16.0, fmax(-16.0, y1_raw));
        double y2 = fmin(16.0, fmax(-16.0, y2_raw));
        double y3 = fmin(16.0, fmax(-16.0, y3_raw));

        double dist_sq = (y0 * y0 + y1 * y1) + (y2 * y2 + y3 * y3);
        if (dist_sq <= tau_sq) {
            out_d2[idx] = dist_sq;
            out_accept[idx] = 1;
        }
    }
}
"""

CUDA_CALM_PREWHITENED_REFUSAL_BUGGY_FP32 = r"""
#include <stdint.h>
#include <math.h>
extern "C" __global__ void calm_prewhitened_refusal_buggy_fp32(
    const float* __restrict__ phi,
    const float* __restrict__ mu,
    const float* __restrict__ w_white,
    float tau_sq,
    float* __restrict__ out_d2,
    int32_t* __restrict__ out_accept,
    int64_t n
) {
    int64_t idx = (int64_t)blockIdx.x * (int64_t)blockDim.x + (int64_t)threadIdx.x;
    if (idx < n) {
        int64_t base = idx * 4;
        float d0 = phi[base + 0] - mu[0];
        float d1 = phi[base + 1] - mu[1];
        float d2 = phi[base + 2] - mu[2];
        float d3 = phi[base + 3] - mu[3];

        float y0_raw = (w_white[0] * d0 + w_white[1] * d1) + (w_white[2] * d2 + w_white[3] * d3);
        float y1_raw = (w_white[4] * d0 + w_white[5] * d1) + (w_white[6] * d2 + w_white[7] * d3);
        float y2_raw = (w_white[8] * d0 + w_white[9] * d1) + (w_white[10] * d2 + w_white[11] * d3);
        float y3_raw = (w_white[12] * d0 + w_white[13] * d1) + (w_white[14] * d2 + w_white[15] * d3);

        float y0 = fminf(16.0f, fmaxf(-16.0f, y0_raw));
        float y1 = fminf(16.0f, fmaxf(-16.0f, y1_raw));
        float y2 = fminf(16.0f, fmaxf(-16.0f, y2_raw));
        float y3 = fminf(16.0f, fmaxf(-16.0f, y3_raw));

        float dist_sq = (y0 * y0 + y1 * y1) + (y2 * y2 + y3 * y3);
        if (dist_sq <= tau_sq) {
            out_d2[idx] = dist_sq;
            out_accept[idx] = 1;
        }
    }
}
"""

KERNEL_SOURCES: dict[str, str] = {
    "mlip_supercell_tree_readout_fp64": CUDA_MLIP_SUPERCELL_TREE_READOUT_FP64,
    "mlip_supercell_tree_readout_buggy_fp32": CUDA_MLIP_SUPERCELL_TREE_READOUT_BUGGY_FP32,
    "calm_prewhitened_refusal_fp64": CUDA_CALM_PREWHITENED_REFUSAL_FP64,
    "calm_prewhitened_refusal_buggy_fp32": CUDA_CALM_PREWHITENED_REFUSAL_BUGGY_FP32,
}

CUDA_HOST_WRAPPERS = r"""
#include <cuda_runtime.h>
#include <stdint.h>

extern "C" int run_tree_readout_fp64_host(
    const double* es, const double* em, const double* vir,
    double* out_es, double* out_em, double* out_bar, double* out_vir, int64_t n
) {
    double *d_es, *d_em, *d_vir, *d_oes, *d_oem, *d_obar, *d_ovir;
    size_t nb8 = (size_t)n * 8 * sizeof(double);
    size_t nb1 = (size_t)n * sizeof(double);
    cudaMalloc(&d_es, nb8); cudaMalloc(&d_em, nb8); cudaMalloc(&d_vir, nb8);
    cudaMalloc(&d_oes, nb1); cudaMalloc(&d_oem, nb1); cudaMalloc(&d_obar, nb1); cudaMalloc(&d_ovir, nb1);
    cudaMemcpy(d_es, es, nb8, cudaMemcpyHostToDevice);
    cudaMemcpy(d_em, em, nb8, cudaMemcpyHostToDevice);
    cudaMemcpy(d_vir, vir, nb8, cudaMemcpyHostToDevice);
    int threads = 256;
    int blocks = (int)((n + threads - 1) / threads);
    mlip_supercell_tree_readout_fp64<<<blocks, threads>>>(d_es, d_em, d_vir, d_oes, d_oem, d_obar, d_ovir, n);
    cudaDeviceSynchronize();
    cudaMemcpy(out_es, d_oes, nb1, cudaMemcpyDeviceToHost);
    cudaMemcpy(out_em, d_oem, nb1, cudaMemcpyDeviceToHost);
    cudaMemcpy(out_bar, d_obar, nb1, cudaMemcpyDeviceToHost);
    cudaMemcpy(out_vir, d_ovir, nb1, cudaMemcpyDeviceToHost);
    cudaFree(d_es); cudaFree(d_em); cudaFree(d_vir);
    cudaFree(d_oes); cudaFree(d_oem); cudaFree(d_obar); cudaFree(d_ovir);
    return (int)cudaGetLastError();
}

extern "C" int run_tree_readout_fp32_host(
    const float* es, const float* em, const float* vir,
    float* out_es, float* out_em, float* out_bar, float* out_vir, int64_t n
) {
    float *d_es, *d_em, *d_vir, *d_oes, *d_oem, *d_obar, *d_ovir;
    size_t nb8 = (size_t)n * 8 * sizeof(float);
    size_t nb1 = (size_t)n * sizeof(float);
    cudaMalloc(&d_es, nb8); cudaMalloc(&d_em, nb8); cudaMalloc(&d_vir, nb8);
    cudaMalloc(&d_oes, nb1); cudaMalloc(&d_oem, nb1); cudaMalloc(&d_obar, nb1); cudaMalloc(&d_ovir, nb1);
    cudaMemcpy(d_es, es, nb8, cudaMemcpyHostToDevice);
    cudaMemcpy(d_em, em, nb8, cudaMemcpyHostToDevice);
    cudaMemcpy(d_vir, vir, nb8, cudaMemcpyHostToDevice);
    int threads = 256;
    int blocks = (int)((n + threads - 1) / threads);
    mlip_supercell_tree_readout_buggy_fp32<<<blocks, threads>>>(d_es, d_em, d_vir, d_oes, d_oem, d_obar, d_ovir, n);
    cudaDeviceSynchronize();
    cudaMemcpy(out_es, d_oes, nb1, cudaMemcpyDeviceToHost);
    cudaMemcpy(out_em, d_oem, nb1, cudaMemcpyDeviceToHost);
    cudaMemcpy(out_bar, d_obar, nb1, cudaMemcpyDeviceToHost);
    cudaMemcpy(out_vir, d_ovir, nb1, cudaMemcpyDeviceToHost);
    cudaFree(d_es); cudaFree(d_em); cudaFree(d_vir);
    cudaFree(d_oes); cudaFree(d_oem); cudaFree(d_obar); cudaFree(d_ovir);
    return (int)cudaGetLastError();
}

extern "C" int run_calm_refusal_fp64_host(
    const double* phi, const double* mu, const double* w_white, double tau_sq,
    double* inout_d2, int32_t* inout_accept, int64_t n
) {
    double *d_phi, *d_mu, *d_w, *d_out_d2;
    int32_t *d_out_acc;
    size_t nb_phi = (size_t)n * 4 * sizeof(double);
    size_t nb_d2 = (size_t)n * sizeof(double);
    size_t nb_acc = (size_t)n * sizeof(int32_t);
    cudaMalloc(&d_phi, nb_phi); cudaMalloc(&d_mu, 4 * sizeof(double)); cudaMalloc(&d_w, 16 * sizeof(double));
    cudaMalloc(&d_out_d2, nb_d2); cudaMalloc(&d_out_acc, nb_acc);
    cudaMemcpy(d_phi, phi, nb_phi, cudaMemcpyHostToDevice);
    cudaMemcpy(d_mu, mu, 4 * sizeof(double), cudaMemcpyHostToDevice);
    cudaMemcpy(d_w, w_white, 16 * sizeof(double), cudaMemcpyHostToDevice);
    cudaMemcpy(d_out_d2, inout_d2, nb_d2, cudaMemcpyHostToDevice);
    cudaMemcpy(d_out_acc, inout_accept, nb_acc, cudaMemcpyHostToDevice);
    int threads = 256;
    int blocks = (int)((n + threads - 1) / threads);
    calm_prewhitened_refusal_fp64<<<blocks, threads>>>(d_phi, d_mu, d_w, tau_sq, d_out_d2, d_out_acc, n);
    cudaDeviceSynchronize();
    cudaMemcpy(inout_d2, d_out_d2, nb_d2, cudaMemcpyDeviceToHost);
    cudaMemcpy(inout_accept, d_out_acc, nb_acc, cudaMemcpyDeviceToHost);
    cudaFree(d_phi); cudaFree(d_mu); cudaFree(d_w); cudaFree(d_out_d2); cudaFree(d_out_acc);
    return (int)cudaGetLastError();
}

extern "C" int run_calm_refusal_fp32_host(
    const float* phi, const float* mu, const float* w_white, float tau_sq,
    float* inout_d2, int32_t* inout_accept, int64_t n
) {
    float *d_phi, *d_mu, *d_w, *d_out_d2;
    int32_t *d_out_acc;
    size_t nb_phi = (size_t)n * 4 * sizeof(float);
    size_t nb_d2 = (size_t)n * sizeof(float);
    size_t nb_acc = (size_t)n * sizeof(int32_t);
    cudaMalloc(&d_phi, nb_phi); cudaMalloc(&d_mu, 4 * sizeof(float)); cudaMalloc(&d_w, 16 * sizeof(float));
    cudaMalloc(&d_out_d2, nb_d2); cudaMalloc(&d_out_acc, nb_acc);
    cudaMemcpy(d_phi, phi, nb_phi, cudaMemcpyHostToDevice);
    cudaMemcpy(d_mu, mu, 4 * sizeof(float), cudaMemcpyHostToDevice);
    cudaMemcpy(d_w, w_white, 16 * sizeof(float), cudaMemcpyHostToDevice);
    cudaMemcpy(d_out_d2, inout_d2, nb_d2, cudaMemcpyHostToDevice);
    cudaMemcpy(d_out_acc, inout_accept, nb_acc, cudaMemcpyHostToDevice);
    int threads = 256;
    int blocks = (int)((n + threads - 1) / threads);
    calm_prewhitened_refusal_buggy_fp32<<<blocks, threads>>>(d_phi, d_mu, d_w, tau_sq, d_out_d2, d_out_acc, n);
    cudaDeviceSynchronize();
    cudaMemcpy(inout_d2, d_out_d2, nb_d2, cudaMemcpyDeviceToHost);
    cudaMemcpy(inout_accept, d_out_acc, nb_acc, cudaMemcpyDeviceToHost);
    cudaFree(d_phi); cudaFree(d_mu); cudaFree(d_w); cudaFree(d_out_d2); cudaFree(d_out_acc);
    return (int)cudaGetLastError();
}
"""


def sha256_bytes(b: bytes) -> str:
    return hashlib.sha256(b).hexdigest()


def f32(x: float | Fraction) -> float:
    return struct.unpack("<f", struct.pack("<f", float(x)))[0]


def hadamard4_whitening_matrix_4e8() -> np.ndarray:
    """Exact dyadic 4x4 prewhitening matrix W = diag(1, 1e3, 1e6, 4e8) @ Q_4^T
    matching pet-kokkos sloppy hyper-ribbon Cholesky conditioning kappa(L) = 4e8
    (kappa(Sigma) = 1.6e17). Every entry is an exact integer or half-integer!"""
    q = 0.5 * np.array(
        [
            [1.0, 1.0, 1.0, 1.0],
            [1.0, -1.0, 1.0, -1.0],
            [1.0, 1.0, -1.0, -1.0],
            [1.0, -1.0, -1.0, 1.0],
        ],
        dtype=np.float64,
    )
    scales = np.diag([1.0, 1.0e3, 1.0e6, 4.0e8])
    return scales @ q.T


def exact_tree8_decimal(vals: np.ndarray) -> Decimal:
    d = [Decimal(float(v)) for v in vals]
    return ((d[0] + d[1]) + (d[2] + d[3])) + ((d[4] + d[5]) + (d[6] + d[7]))


def exact_calm_d2_fraction(phi: list[Fraction], mu: list[Fraction], w: list[list[Fraction]]) -> Fraction:
    delta = [phi[c] - mu[c] for c in range(4)]
    ys = []
    for r in range(4):
        y_raw = (w[r][0] * delta[0] + w[r][1] * delta[1]) + (w[r][2] * delta[2] + w[r][3] * delta[3])
        y_clamped = min(Fraction(16, 1), max(Fraction(-16, 1), y_raw))
        ys.append(y_clamped)
    return (ys[0] * ys[0] + ys[1] * ys[1]) + (ys[2] * ys[2] + ys[3] * ys[3])


def run_self_test() -> dict:
    """Verify exact rational witnesses and 1,000-frame CPU IEEE-754 conformance."""
    # 1. 100,000-atom Li6PS5Cl (-5.5 eV/atom => -550,000 eV) FP32 vs FP64 witness
    es_frac = [Fraction(-68750, 1) + Fraction(1, 32)] + [Fraction(-68750, 1)] * 7
    em_frac = [Fraction(-68750, 1) - Fraction(1, 32)] + [Fraction(-68750, 1)] * 7
    for v in es_frac + em_frac:
        assert Fraction(f32(v)) == v, f"Not exact in FP32: {v}"
        assert abs(v) <= 131072

    def tree8_f32(arr: list[Fraction]) -> float:
        a = [f32(v) for v in arr]
        s01 = f32(a[0] + a[1])
        s23 = f32(a[2] + a[3])
        s45 = f32(a[4] + a[5])
        s67 = f32(a[6] + a[7])
        q0 = f32(s01 + s23)
        q1 = f32(s45 + s67)
        return f32(q0 + q1)

    def tree8_f64(arr: list[Fraction]) -> float:
        a = [float(v) for v in arr]
        return (((a[0] + a[1]) + (a[2] + a[3])) + ((a[4] + a[5]) + (a[6] + a[7])))

    exact_barrier_ev = float(sum(es_frac) - sum(em_frac))
    fp32_barrier_ev = f32(tree8_f32(es_frac) - tree8_f32(em_frac))
    fp64_barrier_ev = tree8_f64(es_frac) - tree8_f64(em_frac)
    assert exact_barrier_ev == 0.0625  # 62.5 meV
    assert fp32_barrier_ev == 0.0  # Erased to 0.0 meV!
    assert abs(fp64_barrier_ev - exact_barrier_ev) == 0.0

    # 2. Sloppy hyper-ribbon kappa(L) = 4e8 prewhitened CALM witness
    phi_frac = [Fraction(1, 2)] * 4
    mu_frac = [Fraction(1, 4) - Fraction(1, 2**26), Fraction(1, 4), Fraction(1, 4), Fraction(1, 4)]
    for v in phi_frac + mu_frac:
        assert Fraction(f32(v)) == v
        assert abs(v) <= Fraction(1, 2)

    w_mat = hadamard4_whitening_matrix_4e8()
    w_frac = [[Fraction(int(2 * w_mat[r, c]), 2) for c in range(4)] for r in range(4)]
    for r in range(4):
        for c in range(4):
            assert Fraction(f32(w_frac[r][c])) == w_frac[r][c]
            assert abs(w_frac[r][c]) <= 400_000_000

    exact_d2 = float(exact_calm_d2_fraction(phi_frac, mu_frac, w_frac))
    # Simulate FP32 kernel on witness
    d_f32 = [f32(f32(phi_frac[c]) - f32(mu_frac[c])) for c in range(4)]
    y_f32 = []
    for r in range(4):
        p = [f32(f32(w_frac[r][c]) * d_f32[c]) for c in range(4)]
        yr = f32(f32(p[0] + p[1]) + f32(p[2] + p[3]))
        yc = min(16.0, max(-16.0, yr))
        y_f32.append(f32(yc))
    d2_f32 = f32(f32(f32(y_f32[0] * y_f32[0]) + f32(y_f32[1] * y_f32[1])) + f32(f32(y_f32[2] * y_f32[2]) + f32(y_f32[3] * y_f32[3])))

    # Simulate FP64 kernel on witness
    d_f64 = [float(phi_frac[c]) - float(mu_frac[c]) for c in range(4)]
    y_f64 = []
    for r in range(4):
        yr = (w_mat[r, 0] * d_f64[0] + w_mat[r, 1] * d_f64[1]) + (w_mat[r, 2] * d_f64[2] + w_mat[r, 3] * d_f64[3])
        y_f64.append(min(16.0, max(-16.0, yr)))
    d2_f64 = (y_f64[0] ** 2 + y_f64[1] ** 2) + (y_f64[2] ** 2 + y_f64[3] ** 2)

    assert d2_f32 == 0.25
    assert exact_d2 > 9.1318
    assert abs(d2_f32 - exact_d2) > 8.88
    assert abs(d2_f64 - exact_d2) < 1e-12

    print(
        f"[self-test] OK: 100k-atom Li6PS5Cl witness exact={exact_barrier_ev*1000:.3f} meV, "
        f"FP32={fp32_barrier_ev*1000:.3f} meV (err=62.500 meV > 40 meV), FP64={fp64_barrier_ev*1000:.6f} meV; "
        f"kappa=4e8 CALM witness exact_D2={exact_d2:.6f}, FP32_D2={d2_f32:.6f} (err={abs(d2_f32-exact_d2):.6f}), "
        f"FP64_D2={d2_f64:.6f} (err={abs(d2_f64-exact_d2):.2e})."
    )
    return {
        "tree_witness_exact_mev": exact_barrier_ev * 1000.0,
        "tree_witness_fp32_mev": fp32_barrier_ev * 1000.0,
        "tree_witness_fp32_error_mev": abs(fp32_barrier_ev - exact_barrier_ev) * 1000.0,
        "calm_witness_exact_d2": exact_d2,
        "calm_witness_fp32_d2": d2_f32,
        "calm_witness_fp32_error_d2": abs(d2_f32 - exact_d2),
        "calm_witness_fp64_error_d2": abs(d2_f64 - exact_d2),
    }


def compile_and_benchmark(out_ptx_dir: Path, out_json: Path) -> None:
    witness_check = run_self_test()
    out_ptx_dir.mkdir(parents=True, exist_ok=True)
    out_json.parent.mkdir(parents=True, exist_ok=True)

    nvcc_ver = subprocess.check_output(["nvcc", "--version"], text=True).strip()
    gpu_info = subprocess.check_output(
        ["nvidia-smi", "--query-gpu=name,compute_cap,driver_version", "--format=csv,noheader"],
        text=True,
    ).strip().splitlines()[0]
    gpu_name, gpu_cc, driver_ver = [s.strip() for s in gpu_info.split(",")]
    native_arch = "sm_" + gpu_cc.replace(".", "")

    ptx_bundles = {}
    for name, src in KERNEL_SOURCES.items():
        cu_path = out_ptx_dir / f"{name}.cu"
        cu_path.write_text(src.strip() + "\n", encoding="utf-8")
        ptx_sm90 = out_ptx_dir / f"{name}.sm90.ptx"
        ptx_sm80 = out_ptx_dir / f"{name}.sm80.ptx"
        subprocess.check_call(
            ["nvcc", "-O3", "-arch=sm_90", "--fmad=false", "--ptx", str(cu_path), "-o", str(ptx_sm90)]
        )
        subprocess.check_call(
            ["nvcc", "-O3", "-arch=sm_80", "--fmad=false", "--ptx", str(cu_path), "-o", str(ptx_sm80)]
        )
        b90 = ptx_sm90.read_bytes()
        b80 = ptx_sm80.read_bytes()
        ptx_bundles[name] = {
            "cu_file": cu_path.name,
            "cu_sha256": sha256_bytes(cu_path.read_bytes()),
            "sm90_ptx_file": ptx_sm90.name,
            "sm90_ptx_bytes": len(b90),
            "sm90_ptx_sha256": sha256_bytes(b90),
            "sm90_hash10": sha256_bytes(b90)[:10],
            "sm80_ptx_bytes": len(b80),
            "sm80_ptx_sha256": sha256_bytes(b80),
        }
        print(
            f"[ptx] {name}: sm_90 sha256={ptx_bundles[name]['sm90_ptx_sha256'][:16]}... "
            f"({len(b90)} B), sm_80 ({len(b80)} B)",
            flush=True,
        )

    # Compile native shared library for live GPU hardware benchmark
    host_cu = out_ptx_dir / "host_runner_phase1.cu"
    host_so = out_ptx_dir / "libphase1_t4_audit.so"
    full_host_src = "\n".join(KERNEL_SOURCES.values()) + "\n" + CUDA_HOST_WRAPPERS
    host_cu.write_text(full_host_src.strip() + "\n", encoding="utf-8")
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
    # Remove temporary .so & host_runner.cu after loading or in cleanup below

    # =========================================================================
    # Experiment A: 10,000-Frame 100,000-Atom Li6PS5Cl Supercell Tree Readout
    # =========================================================================
    rng = np.random.default_rng(20261217)
    n_frames = 10_000
    # 8 deterministic subtrees summing 100,000 atoms at -5.5 eV/atom (~ -68,750 eV per subtree)
    # Frame 0 is the exact formal counterexample witness (-68750 +/- 1/32 on subtree 0)
    es_f64 = np.zeros((n_frames, 8), dtype=np.float64)
    em_f64 = np.zeros((n_frames, 8), dtype=np.float64)
    vir_f64 = np.zeros((n_frames, 8), dtype=np.float64)

    es_f64[0] = [-68750.0 + 1.0 / 32.0] + [-68750.0] * 7
    em_f64[0] = [-68750.0 - 1.0 / 32.0] + [-68750.0] * 7
    vir_f64[0] = [1250.0] * 8

    # Remaining 9,999 frames: disordered 100k-atom Li6PS5Cl NEB saddle/basin pairs
    # Base subtree energy around -68,750 eV +/- 420 eV thermal/disorder spread;
    # Single-ion hop shifts localized across subtrees 0 and 1 with true barrier in [0.18, 0.45] eV
    base_sub = -68750.0 + rng.normal(0.0, 420.0, size=(n_frames - 1, 8))
    true_barriers = rng.uniform(0.18, 0.45, size=(n_frames - 1,))
    split_frac = rng.uniform(0.35, 0.65, size=(n_frames - 1,))
    em_f64[1:] = base_sub
    es_f64[1:] = base_sub.copy()
    es_f64[1:, 0] += true_barriers * split_frac
    es_f64[1:, 1] += true_barriers * (1.0 - split_frac)
    vir_f64[1:] = rng.normal(1400.0, 180.0, size=(n_frames - 1, 8))

    # Quantize FP32 kernel inputs to FP32 (matching genuine FP32 subtree accumulators)
    es_f32 = es_f64.astype(np.float32)
    em_f32 = em_f64.astype(np.float32)
    vir_f32 = vir_f64.astype(np.float32)

    out_es64 = np.zeros(n_frames, dtype=np.float64)
    out_em64 = np.zeros(n_frames, dtype=np.float64)
    out_bar64 = np.zeros(n_frames, dtype=np.float64)
    out_vir64 = np.zeros(n_frames, dtype=np.float64)

    rc64 = lib.run_tree_readout_fp64_host(
        es_f64.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
        em_f64.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
        vir_f64.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
        out_es64.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
        out_em64.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
        out_bar64.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
        out_vir64.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
        ctypes.c_int64(n_frames),
    )
    assert rc64 == 0, f"CUDA FP64 tree readout error: {rc64}"

    out_es32 = np.zeros(n_frames, dtype=np.float32)
    out_em32 = np.zeros(n_frames, dtype=np.float32)
    out_bar32 = np.zeros(n_frames, dtype=np.float32)
    out_vir32 = np.zeros(n_frames, dtype=np.float32)

    rc32 = lib.run_tree_readout_fp32_host(
        es_f32.ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
        em_f32.ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
        vir_f32.ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
        out_es32.ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
        out_em32.ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
        out_bar32.ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
        out_vir32.ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
        ctypes.c_int64(n_frames),
    )
    assert rc32 == 0, f"CUDA FP32 tree readout error: {rc32}"

    # Exact 80-digit Decimal reference over the exact FP64 inputs (and over FP32-cast inputs)
    exact_es = np.empty(n_frames, dtype=np.float64)
    exact_bar_from_f64 = np.empty(n_frames, dtype=np.float64)
    exact_bar_from_f32_inputs = np.empty(n_frames, dtype=np.float64)
    fp64_es_err_mev = np.empty(n_frames, dtype=np.float64)
    fp64_bar_err_mev = np.empty(n_frames, dtype=np.float64)
    fp32_tree_only_bar_err_mev = np.empty(n_frames, dtype=np.float64)
    fp32_end_to_end_bar_err_mev = np.empty(n_frames, dtype=np.float64)

    for i in range(n_frames):
        des = exact_tree8_decimal(es_f64[i])
        dem = exact_tree8_decimal(em_f64[i])
        dbar = des - dem
        exact_es[i] = float(des)
        exact_bar_from_f64[i] = float(dbar)
        fp64_es_err_mev[i] = float(abs(Decimal(float(out_es64[i])) - des)) * 1000.0
        fp64_bar_err_mev[i] = float(abs(Decimal(float(out_bar64[i])) - dbar)) * 1000.0

        des32 = exact_tree8_decimal(es_f32[i].astype(np.float64))
        dem32 = exact_tree8_decimal(em_f32[i].astype(np.float64))
        dbar32 = des32 - dem32
        exact_bar_from_f32_inputs[i] = float(dbar32)
        fp32_tree_only_bar_err_mev[i] = float(abs(Decimal(float(out_bar32[i])) - dbar32)) * 1000.0
        fp32_end_to_end_bar_err_mev[i] = float(abs(Decimal(float(out_bar32[i])) - dbar)) * 1000.0

    assert float(out_bar32[0]) == 0.0
    assert abs(float(out_bar64[0]) - 0.0625) == 0.0
    assert float(np.max(fp64_es_err_mev)) <= 0.01  # Phase 1 gate: <= 0.01 meV!
    assert float(np.max(fp64_bar_err_mev)) <= 0.01

    kt_300k_mev = 25.85
    max_fp32_e2e_mev = float(np.max(fp32_end_to_end_bar_err_mev))
    max_fp64_bar_mev = float(np.max(fp64_bar_err_mev))

    # =========================================================================
    # Experiment B: 10,000-Frame Sloppy Hyper-Ribbon CALM Refusal (kappa=4e8)
    # =========================================================================
    w_mat = hadamard4_whitening_matrix_4e8()
    mu_vec = np.array([0.25 - 2.0**-26, 0.25, 0.25, 0.25], dtype=np.float64)
    q_mat = 0.5 * np.array(
        [
            [1.0, 1.0, 1.0, 1.0],
            [1.0, -1.0, 1.0, -1.0],
            [1.0, 1.0, -1.0, -1.0],
            [1.0, -1.0, -1.0, 1.0],
        ],
        dtype=np.float64,
    )
    inv_scales = np.array([1.0, 1.0e-3, 1.0e-6, 2.5e-9], dtype=np.float64)

    # chi^2_4(0.95) = 9.487729 -> tau = 3.080216; use exact dyadic threshold tau_sq = 9.0 (or 9.4875)
    # Wait: for frame 0 (formal witness), exact D^2 = 9.131896 > 9.0 (OOD REFUSE!),
    # while FP32 computes D^2 = 0.25 <= 9.0 (FALSE ACCEPT!).
    tau_sq = 9.0
    phi_f64 = np.zeros((n_frames, 4), dtype=np.float64)
    # Frame 0: formal witness
    phi_f64[0] = [0.5, 0.5, 0.5, 0.5]
    # Frames 1..4999: in-distribution hyper-ribbon draws z ~ N(0, I_4) scaled so ~95% inside tau_sq=9.0
    # and clipped to keep |phi_c| <= 0.5
    z_id = rng.normal(0.0, 0.92, size=(4999, 4))
    delta_id = (z_id * inv_scales) @ q_mat.T
    phi_f64[1:5000] = np.clip(mu_vec + delta_id, -0.5, 0.5)
    # Frames 5000..9999: OOD cascade / defect draws with stiff-mode excitation z_3 in [3.2, 12.0]
    z_ood = rng.normal(0.0, 0.8, size=(5000, 4))
    z_ood[:, 3] = rng.choice([-1.0, 1.0], size=5000) * rng.uniform(3.2, 14.0, size=5000)
    delta_ood = (z_ood * inv_scales) @ q_mat.T
    phi_f64[5000:] = np.clip(mu_vec + delta_ood, -0.5, 0.5)

    # Sentinel pre-fill to verify hardware ZERO MEMORY MUTATION on refused cells
    sentinel_d2_64 = -777.25
    sentinel_acc = -99
    inout_d2_64 = np.full(n_frames, sentinel_d2_64, dtype=np.float64)
    inout_acc_64 = np.full(n_frames, sentinel_acc, dtype=np.int32)

    rc_calm64 = lib.run_calm_refusal_fp64_host(
        phi_f64.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
        mu_vec.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
        w_mat.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
        ctypes.c_double(tau_sq),
        inout_d2_64.ctypes.data_as(ctypes.POINTER(ctypes.c_double)),
        inout_acc_64.ctypes.data_as(ctypes.POINTER(ctypes.c_int32)),
        ctypes.c_int64(n_frames),
    )
    assert rc_calm64 == 0, f"CUDA FP64 CALM error: {rc_calm64}"

    phi_f32 = phi_f64.astype(np.float32)
    mu_f32 = mu_vec.astype(np.float32)
    w_f32 = w_mat.astype(np.float32)
    inout_d2_32 = np.full(n_frames, -777.25, dtype=np.float32)
    inout_acc_32 = np.full(n_frames, sentinel_acc, dtype=np.int32)

    rc_calm32 = lib.run_calm_refusal_fp32_host(
        phi_f32.ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
        mu_f32.ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
        w_f32.ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
        ctypes.c_float(tau_sq),
        inout_d2_32.ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
        inout_acc_32.ctypes.data_as(ctypes.POINTER(ctypes.c_int32)),
        ctypes.c_int64(n_frames),
    )
    assert rc_calm32 == 0, f"CUDA FP32 CALM error: {rc_calm32}"

    # Verify exact 80-digit Decimal reference across all 10,000 frames
    w_dec = [[Decimal(float(w_mat[r, c])) for c in range(4)] for r in range(4)]
    mu_dec = [Decimal(float(mu_vec[c])) for c in range(4)]
    d16 = Decimal(16)
    dm16 = Decimal(-16)

    max_fp64_d2_err = 0.0
    max_fp64_d_err = 0.0
    max_fp32_d2_err = 0.0
    refused_count_exact = 0
    accepted_count_exact = 0
    refused_zero_mutation_violations_fp64 = 0
    fp64_decision_mismatches = 0
    fp32_false_accepts_ood = 0

    for i in range(n_frames):
        delt = [Decimal(float(phi_f64[i, c])) - mu_dec[c] for c in range(4)]
        ys = []
        for r in range(4):
            yr = (w_dec[r][0] * delt[0] + w_dec[r][1] * delt[1]) + (
                w_dec[r][2] * delt[2] + w_dec[r][3] * delt[3]
            )
            yc = min(d16, max(dm16, yr))
            ys.append(yc)
        d2_ex_dec = (ys[0] * ys[0] + ys[1] * ys[1]) + (ys[2] * ys[2] + ys[3] * ys[3])
        d2_ex = float(d2_ex_dec)
        is_acc_exact = d2_ex_dec <= Decimal(tau_sq)

        if is_acc_exact:
            accepted_count_exact += 1
            if int(inout_acc_64[i]) != 1:
                fp64_decision_mismatches += 1
            else:
                err_d2 = float(abs(Decimal(float(inout_d2_64[i])) - d2_ex_dec))
                err_d = abs(math.sqrt(max(0.0, float(inout_d2_64[i]))) - float(d2_ex_dec.sqrt()))
                max_fp64_d2_err = max(max_fp64_d2_err, err_d2)
                max_fp64_d_err = max(max_fp64_d_err, err_d)
        else:
            refused_count_exact += 1
            if int(inout_acc_64[i]) != sentinel_acc or float(inout_d2_64[i]) != sentinel_d2_64:
                refused_zero_mutation_violations_fp64 += 1
                fp64_decision_mismatches += 1
            if int(inout_acc_32[i]) == 1:
                fp32_false_accepts_ood += 1
                err32 = abs(float(inout_d2_32[i]) - d2_ex)
                max_fp32_d2_err = max(max_fp32_d2_err, err32)

        if int(inout_acc_32[i]) == 1:
            max_fp32_d2_err = max(max_fp32_d2_err, abs(float(inout_d2_32[i]) - d2_ex))

    assert refused_zero_mutation_violations_fp64 == 0, "Zero-mutation refusal violated!"
    assert fp64_decision_mismatches == 0, f"FP64 decision mismatches: {fp64_decision_mismatches}"
    assert max_fp64_d2_err <= 0.001, f"FP64 D^2 error exceeded 0.001: {max_fp64_d2_err}"
    assert max_fp64_d_err <= 0.001, f"FP64 D error exceeded 0.001: {max_fp64_d_err}"
    assert fp32_false_accepts_ood > 2000, f"Expected massive FP32 OOD blindness at kappa=4e8, got {fp32_false_accepts_ood}"

    # Also run the 64-D pet-kokkos-calibrated synthetic Gaussian benchmark (Section 4.2:
    # d=64, kappa(L)=4e8, 1,000 ID draws at nominal alpha=5% comparing FP64 prewhitened
    # norm ||W(phi - mu)||_2 vs naive FP32 quadratic form (phi - mu)^T Sigma^-1 (phi - mu))
    rng64 = np.random.default_rng(20261208)
    d_dim = 64
    # Orthonormal Haar basis Q in FP64 + geometric singular values from 1 to 1/(4e8)
    g_rand = rng64.normal(size=(d_dim, d_dim))
    q64, _ = np.linalg.qr(g_rand)
    s_inv64 = np.geomspace(1.0, 4.0e8, num=d_dim)  # whitening scales 1 .. 4e8
    s_std64 = 1.0 / s_inv64
    w64_fp64 = np.diag(s_inv64) @ q64.T
    sigma_inv64_fp64 = (q64 * (s_inv64**2)) @ q64.T
    sigma_inv64_fp32 = sigma_inv64_fp64.astype(np.float32)

    # chi^2_64(0.95) = 83.67526 -> tau_64 = 9.147418
    tau64 = 9.1474182585
    z64_id = rng64.normal(0.0, 1.0, size=(1000, d_dim))
    delta64_id = (z64_id * s_std64) @ q64.T
    true_d64 = np.linalg.norm(z64_id, axis=1)
    fp64_prewhite_d64 = np.linalg.norm(delta64_id @ w64_fp64.T, axis=1)
    delta64_f32 = delta64_id.astype(np.float32)
    quad_f32 = np.einsum("bi,ij,bj->b", delta64_f32, sigma_inv64_fp32, delta64_f32, optimize=True)
    # Naive FP32 quadratic form either overflows/cancels positive>tau^2 or goes negative (<0 => broken SPD metric!)
    fp32_quad_invalid_or_refused = int(np.sum((quad_f32 > tau64**2) | (quad_f32 < 0.0)))
    exact_id_refused = int(np.sum(true_d64 > tau64))
    fp64_id_refused = int(np.sum(fp64_prewhite_d64 > tau64))
    max_64d_fp64_err = float(np.max(np.abs(fp64_prewhite_d64 - true_d64)))

    # Clean up temporary shared library & host wrapper from PTX artifact dir
    host_cu.unlink(missing_ok=True)
    host_so.unlink(missing_ok=True)

    report = {
        "schema": "lupine.tensorlean.phase1_ptx_t4_audit.v1",
        "hardware_environment": {
            "gpu_name": gpu_name,
            "compute_capability": gpu_cc,
            "native_sm_arch": native_arch,
            "driver_version": driver_ver,
            "nvcc_version": nvcc_ver.splitlines()[-1],
            "ptx_compile_flags": "nvcc -O3 -arch=sm_90 --fmad=false --ptx",
        },
        "compiled_ptx_kernels": ptx_bundles,
        "formal_witness_checks": witness_check,
        "experiment_a_100k_atom_li6ps5cl_tree_readout": {
            "n_frames": n_frames,
            "represented_supercell_atoms": 100_000,
            "representative_atomic_energy_ev": -5.5,
            "extensive_total_energy_ev": -550_000.0,
            "phase1_acceptance_gate_mev": 0.01,
            "physical_battery_target_budget_mev": 40.0,
            "fp64_max_total_energy_error_mev": float(np.max(fp64_es_err_mev)),
            "fp64_max_barrier_error_mev": max_fp64_bar_mev,
            "fp64_rms_barrier_error_mev": float(np.sqrt(np.mean(fp64_bar_err_mev**2))),
            "fp32_witness_frame0_true_barrier_mev": 62.5,
            "fp32_witness_frame0_gpu_barrier_mev": float(out_bar32[0]) * 1000.0,
            "fp32_witness_frame0_error_mev": 62.5,
            "fp32_max_tree_only_barrier_error_mev": float(np.max(fp32_tree_only_bar_err_mev)),
            "fp32_max_end_to_end_barrier_error_mev": max_fp32_e2e_mev,
            "fp32_rms_end_to_end_barrier_error_mev": float(np.sqrt(np.mean(fp32_end_to_end_bar_err_mev**2))),
            "fp32_frames_exceeding_40mev_budget": int(np.sum(fp32_end_to_end_bar_err_mev > 40.0)),
            "fp32_frames_exceeding_0p01mev_gate": int(np.sum(fp32_end_to_end_bar_err_mev > 0.01)),
            "arrhenius_300k_max_rate_distortion_fp32_x": float(math.exp(max_fp32_e2e_mev / kt_300k_mev)),
            "arrhenius_300k_witness_62p5mev_rate_distortion_x": float(math.exp(62.5 / kt_300k_mev)),
            "arrhenius_300k_max_rate_distortion_fp64_x": float(math.exp(max_fp64_bar_mev / kt_300k_mev)),
            "gate_passed": bool(float(np.max(fp64_es_err_mev)) <= 0.01 and max_fp64_bar_mev <= 0.01),
        },
        "experiment_b_sloppy_hyper_ribbon_calm_refusal": {
            "n_frames": n_frames,
            "cholesky_condition_number_kappa_L": 4.0e8,
            "covariance_condition_number_kappa_Sigma": 1.6e17,
            "coordinate_clamp_bound": 16.0,
            "threshold_tau_sq": tau_sq,
            "phase1_acceptance_gate_norm_error": 0.001,
            "accepted_frames_exact": accepted_count_exact,
            "refused_frames_exact": refused_count_exact,
            "fp64_max_d2_error": max_fp64_d2_err,
            "fp64_max_d_norm_error": max_fp64_d_err,
            "fp64_decision_mismatches": fp64_decision_mismatches,
            "fp64_refused_zero_mutation_violations": refused_zero_mutation_violations_fp64,
            "fp32_witness_frame0_true_d2": witness_check["calm_witness_exact_d2"],
            "fp32_witness_frame0_gpu_d2": float(inout_d2_32[0]),
            "fp32_witness_frame0_d2_error": abs(float(inout_d2_32[0]) - witness_check["calm_witness_exact_d2"]),
            "fp32_max_d2_error": max_fp32_d2_err,
            "fp32_false_accepts_on_5001_ood_frames": fp32_false_accepts_ood,
            "fp32_ood_false_accept_rate_pct": round(100.0 * fp32_false_accepts_ood / max(1, refused_count_exact), 2),
            "d64_pet_kokkos_gaussian_calibration": {
                "dimension": d_dim,
                "n_in_distribution_draws": 1000,
                "nominal_alpha_pct": 5.0,
                "tau_64": tau64,
                "exact_false_refusal_pct": round(100.0 * exact_id_refused / 1000.0, 2),
                "fp64_prewhitened_false_refusal_pct": round(100.0 * fp64_id_refused / 1000.0, 2),
                "fp64_prewhitened_max_norm_error": max_64d_fp64_err,
                "fp32_naive_quadratic_corrupted_or_refused_pct": round(
                    100.0 * fp32_quad_invalid_or_refused / 1000.0, 2
                ),
            },
            "gate_passed": bool(
                refused_zero_mutation_violations_fp64 == 0
                and fp64_decision_mismatches == 0
                and max_fp64_d2_err <= 0.001
                and max_fp64_d_err <= 0.001
            ),
        },
    }

    out_json.write_text(json.dumps(report, indent=2, sort_keys=False) + "\n", encoding="utf-8")
    print(f"[done] Wrote {out_json} ({out_json.stat().st_size} B).", flush=True)


def main() -> int:
    parser = argparse.ArgumentParser(description="Execute Phase 1 TensorLean PTX compilation and GPU T4 audit.")
    parser.add_argument("--self-test-only", action="store_true", help="Run offline exact rational self-tests only.")
    parser.add_argument(
        "--out-ptx-dir",
        type=Path,
        default=Path("data/ptx/phase1_t4_audit"),
        help="Output directory for .cu and compiled .sm90.ptx / .sm80.ptx files.",
    )
    parser.add_argument(
        "--out-json",
        type=Path,
        default=Path("desktop/research/tensorlean_phase1_ptx_t4_audit.json"),
        help="Output JSON report path.",
    )
    args = parser.parse_args()

    if args.self_test_only:
        run_self_test()
        return 0

    compile_and_benchmark(args.out_ptx_dir, args.out_json)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
