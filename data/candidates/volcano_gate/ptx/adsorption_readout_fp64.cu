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
