// Phase 2 CUDA/PTX Kernels for Lupine Science (TMS 2027 Error-Geometry v2)
// Target: NVIDIA Hopper sm_90 (.version 8.5 / .target sm_90 / .address_size 64)
// 1. csr_neighbor_gather_loop_int64_fp64        (ntid = 256, 64-bit CSR backward-branch loop)
// 2. shared_tree_reduce_barsync_fp64            (ntid = 64,  CTA shared-memory + bar.sync 0 tree reduce)
// 3. tensorcore_bf16_multisplit_m16n8k16_fp32   (ntid = 32,  warp mma.sync.aligned.m16n8k16 BF16 2-split)

#include <cuda_bf16.h>
#include <cuda_runtime.h>
#include <stdint.h>

extern "C" __global__ __launch_bounds__(256)
void csr_neighbor_gather_loop_int64_fp64(
    const uint64_t* __restrict__ row_start,
    const uint32_t* __restrict__ deg,
    const double*   __restrict__ edge_val,
    double*         __restrict__ out_e,
    uint32_t n,
    uint64_t num_edges)
{
    (void)num_edges;
    uint32_t idx = blockIdx.x * 256u + threadIdx.x;
    if (idx >= n) return;

    uint64_t start = row_start[idx];
    uint32_t count = deg[idx];
    double acc = 0.0;
    for (uint32_t k = 0; k < count; ++k) {
        acc += edge_val[start + static_cast<uint64_t>(k)];
    }
    out_e[idx] = acc;
}

extern "C" __global__ __launch_bounds__(64)
void shared_tree_reduce_barsync_fp64(
    const double* __restrict__ atom_e,
    double*       __restrict__ tile_out,
    uint32_t num_tiles)
{
    __shared__ double smem[64];
    uint32_t tile = blockIdx.x;
    if (tile >= num_tiles) return;

    uint32_t tid = threadIdx.x;
    uint64_t in_idx = static_cast<uint64_t>(tile) * 64ull + static_cast<uint64_t>(tid);
    smem[tid] = atom_e[in_idx];
    __syncthreads();

    if (tid < 16u) {
        double v0 = smem[tid];
        double v1 = smem[tid + 16u];
        double v2 = smem[tid + 32u];
        double v3 = smem[tid + 48u];
        uint64_t out_idx = static_cast<uint64_t>(tile) * 16ull + static_cast<uint64_t>(tid);
        tile_out[out_idx] = (v0 + v1) + (v2 + v3);
    }
}

extern "C" __global__ __launch_bounds__(32)
void tensorcore_bf16_multisplit_m16n8k16_fp32(
    const __nv_bfloat16* __restrict__ a_hi,
    const __nv_bfloat16* __restrict__ a_lo,
    const __nv_bfloat16* __restrict__ bt,
    const float*         __restrict__ c,
    float*               __restrict__ d,
    uint32_t num_tiles)
{
    uint32_t tile = blockIdx.x;
    if (tile >= num_tiles) return;

    uint32_t lane = threadIdx.x;
    uint32_t gid  = lane >> 2;
    uint32_t tgrp = lane & 3u;

    const uint32_t* a_hi_w = reinterpret_cast<const uint32_t*>(a_hi + static_cast<uint64_t>(tile) * 256ull);
    const uint32_t* a_lo_w = reinterpret_cast<const uint32_t*>(a_lo + static_cast<uint64_t>(tile) * 256ull);
    const uint32_t* bt_w   = reinterpret_cast<const uint32_t*>(bt   + static_cast<uint64_t>(tile) * 128ull);
    const float*    c_t    = c + static_cast<uint64_t>(tile) * 128ull;
    float*          d_t    = d + static_cast<uint64_t>(tile) * 128ull;

    uint32_t ahi0 = a_hi_w[gid * 8u + tgrp];
    uint32_t ahi1 = a_hi_w[(gid + 8u) * 8u + tgrp];
    uint32_t ahi2 = a_hi_w[gid * 8u + 4u + tgrp];
    uint32_t ahi3 = a_hi_w[(gid + 8u) * 8u + 4u + tgrp];

    uint32_t alo0 = a_lo_w[gid * 8u + tgrp];
    uint32_t alo1 = a_lo_w[(gid + 8u) * 8u + tgrp];
    uint32_t alo2 = a_lo_w[gid * 8u + 4u + tgrp];
    uint32_t alo3 = a_lo_w[(gid + 8u) * 8u + 4u + tgrp];

    uint32_t b0 = bt_w[gid * 8u + tgrp];
    uint32_t b1 = bt_w[gid * 8u + 4u + tgrp];

    float c0 = c_t[gid * 8u + tgrp * 2u];
    float c1 = c_t[gid * 8u + tgrp * 2u + 1u];
    float c2 = c_t[(gid + 8u) * 8u + tgrp * 2u];
    float c3 = c_t[(gid + 8u) * 8u + tgrp * 2u + 1u];

    float m0, m1, m2, m3;
    float d0, d1, d2, d3;
    asm volatile(
        "mma.sync.aligned.m16n8k16.row.col.f32.bf16.bf16.f32 "
        "{%0, %1, %2, %3}, {%4, %5, %6, %7}, {%8, %9}, {%10, %11, %12, %13};\n"
        : "=f"(m0), "=f"(m1), "=f"(m2), "=f"(m3)
        : "r"(ahi0), "r"(ahi1), "r"(ahi2), "r"(ahi3),
          "r"(b0), "r"(b1),
          "f"(c0), "f"(c1), "f"(c2), "f"(c3));
    asm volatile(
        "mma.sync.aligned.m16n8k16.row.col.f32.bf16.bf16.f32 "
        "{%0, %1, %2, %3}, {%4, %5, %6, %7}, {%8, %9}, {%10, %11, %12, %13};\n"
        : "=f"(d0), "=f"(d1), "=f"(d2), "=f"(d3)
        : "r"(alo0), "r"(alo1), "r"(alo2), "r"(alo3),
          "r"(b0), "r"(b1),
          "f"(m0), "f"(m1), "f"(m2), "f"(m3));

    d_t[gid * 8u + tgrp * 2u]        = d0;
    d_t[gid * 8u + tgrp * 2u + 1u]   = d1;
    d_t[(gid + 8u) * 8u + tgrp * 2u] = d2;
    d_t[(gid + 8u) * 8u + tgrp * 2u + 1u] = d3;
}
