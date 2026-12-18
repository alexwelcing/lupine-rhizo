extern "C" __global__ void jet_hermite_int32_stride_buggy_fp64(
    const double* __restrict__ h_coeff,
    const double* __restrict__ t_edge,
    const double* __restrict__ msg_edge,
    long long edge_stride,
    double* __restrict__ out_node,
    long long n
) {
    long long idx = (long long)blockIdx.x * 256LL + (long long)threadIdx.x;
    if (idx >= n) return;

    const double* c = h_coeff + (idx << 2);
    const double* t = t_edge + (idx << 2);
    // BUG: signed 32-bit flat offset wraps negative once idx * edge_stride >= 2^31
    int off32 = ((int)idx) * ((int)edge_stride);
    const double* m = msg_edge + (long long)off32;

    double c0 = c[0], c1 = c[1], c2 = c[2], c3 = c[3];
    double t0 = t[0], t1 = t[1], t2 = t[2], t3 = t[3];

    double w0 = ((c0 + c1 * t0) + (c2 * (t0 * t0) + c3 * ((t0 * t0) * t0))) * m[0];
    double w1 = ((c0 + c1 * t1) + (c2 * (t1 * t1) + c3 * ((t1 * t1) * t1))) * m[1];
    double w2 = ((c0 + c1 * t2) + (c2 * (t2 * t2) + c3 * ((t2 * t2) * t2))) * m[2];
    double w3 = ((c0 + c1 * t3) + (c2 * (t3 * t3) + c3 * ((t3 * t3) * t3))) * m[3];

    out_node[idx] = (w0 + w1) + (w2 + w3);
}
