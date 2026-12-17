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
