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
