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
