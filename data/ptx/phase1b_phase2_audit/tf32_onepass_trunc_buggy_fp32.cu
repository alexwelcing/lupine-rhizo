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
