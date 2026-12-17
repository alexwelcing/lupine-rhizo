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
