extern "C" __global__ void tf32x3_multisplit_force_dot4_fp32(
    const float* __restrict__ a_hi,
    const float* __restrict__ a_lo,
    const float* __restrict__ b_hi,
    const float* __restrict__ b_lo,
    float* __restrict__ out_force,
    long long n
) {
    long long idx = (long long)blockIdx.x * 256LL + (long long)threadIdx.x;
    if (idx >= n) return;

    long long base = idx << 2;
    float ah0 = a_hi[base + 0], al0 = a_lo[base + 0], bh0 = b_hi[base + 0], bl0 = b_lo[base + 0];
    float ah1 = a_hi[base + 1], al1 = a_lo[base + 1], bh1 = b_hi[base + 1], bl1 = b_lo[base + 1];
    float ah2 = a_hi[base + 2], al2 = a_lo[base + 2], bh2 = b_hi[base + 2], bl2 = b_lo[base + 2];
    float ah3 = a_hi[base + 3], al3 = a_lo[base + 3], bh3 = b_hi[base + 3], bl3 = b_lo[base + 3];

    float t0 = (ah0 * bh0) + (ah0 * bl0 + al0 * bh0);
    float t1 = (ah1 * bh1) + (ah1 * bl1 + al1 * bh1);
    float t2 = (ah2 * bh2) + (ah2 * bl2 + al2 * bh2);
    float t3 = (ah3 * bh3) + (ah3 * bl3 + al3 * bh3);

    out_force[idx] = (t0 + t1) + (t2 + t3);
}
