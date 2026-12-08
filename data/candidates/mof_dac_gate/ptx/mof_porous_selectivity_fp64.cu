#include <stdint.h>
extern "C" __global__ void mof_porous_selectivity_fp64(
    const double* __restrict__ e_mof_co2,
    const double* __restrict__ e_mof_h2o,
    const double* __restrict__ e_bare,
    double e_gas_co2,
    double e_gas_h2o,
    double* __restrict__ out_de_co2,
    double* __restrict__ out_de_h2o,
    double* __restrict__ out_dd_sel,
    int64_t n
) {
    int64_t idx = (int64_t)blockIdx.x * (int64_t)blockDim.x + (int64_t)threadIdx.x;
    if (idx < n) {
        double de_c = (e_mof_co2[idx] - e_bare[idx]) - e_gas_co2;
        double de_w = (e_mof_h2o[idx] - e_bare[idx]) - e_gas_h2o;
        out_de_co2[idx] = de_c;
        out_de_h2o[idx] = de_w;
        out_dd_sel[idx] = de_c - de_w;
    }
}
