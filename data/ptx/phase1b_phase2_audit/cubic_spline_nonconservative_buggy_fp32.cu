extern "C" __global__ void cubic_spline_nonconservative_buggy_fp32(
    const float* __restrict__ t_norm,
    const float* __restrict__ coeff,
    float inv_dr,
    float* __restrict__ out_energy,
    float* __restrict__ out_force,
    long long n
) {
    long long idx = (long long)blockIdx.x * 256LL + (long long)threadIdx.x;
    if (idx >= n) return;

    float t = t_norm[idx];
    const float* c = coeff + (idx << 2);
    float c0 = c[0];
    float c1 = c[1];
    float c2 = c[2];
    float c3 = c[3];

    float t2 = t * t;
    float t3 = t2 * t;
    float e = (c0 + c1 * t) + (c2 * t2 + c3 * t3);
    // BUG: hand-fused backward derivative drops factor 3 on d(t^3)/dt (uses 2.0f instead of 3.0f)
    float df_dt_bug = (c1 + 2.0f * (c2 * t)) + 2.0f * (c3 * t2);
    float f = (-df_dt_bug) * inv_dr;

    out_energy[idx] = e;
    out_force[idx] = f;
}
