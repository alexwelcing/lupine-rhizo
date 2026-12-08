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
