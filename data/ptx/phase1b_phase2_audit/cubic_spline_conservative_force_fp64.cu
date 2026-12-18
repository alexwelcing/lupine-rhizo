extern "C" __global__ void cubic_spline_conservative_force_fp64(
    const double* __restrict__ t_norm,
    const double* __restrict__ coeff,
    double inv_dr,
    double* __restrict__ out_energy,
    double* __restrict__ out_force,
    long long n
) {
    long long idx = (long long)blockIdx.x * 256LL + (long long)threadIdx.x;
    if (idx >= n) return;

    double t = t_norm[idx];
    const double* c = coeff + (idx << 2);
    double c0 = c[0];
    double c1 = c[1];
    double c2 = c[2];
    double c3 = c[3];

    double t2 = t * t;
    double t3 = t2 * t;
    double e = (c0 + c1 * t) + (c2 * t2 + c3 * t3);
    double df_dt = (c1 + 2.0 * (c2 * t)) + 3.0 * (c3 * t2);
    double f = (-df_dt) * inv_dr;

    out_energy[idx] = e;
    out_force[idx] = f;
}
