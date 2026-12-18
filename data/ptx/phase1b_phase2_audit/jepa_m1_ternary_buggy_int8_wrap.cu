extern "C" __global__ void jepa_m1_ternary_buggy_int8_wrap(
    const long long* __restrict__ q_ctx,
    const long long* __restrict__ w_tern,
    const long long* __restrict__ s_target,
    long long tau_energy,
    long long* __restrict__ out_energy,
    unsigned int* __restrict__ out_keep,
    long long n
) {
    long long idx = (long long)blockIdx.x * 256LL + (long long)threadIdx.x;
    if (idx >= n) return;

    const long long* q = q_ctx + (idx << 2);
    const long long* s = s_target + (idx << 2);
    long long q0 = q[0], q1 = q[1], q2 = q[2], q3 = q[3];

    long long p0 = (q0 * w_tern[0] + q1 * w_tern[1]) + (q2 * w_tern[2] + q3 * w_tern[3]);
    long long p1 = (q0 * w_tern[4] + q1 * w_tern[5]) + (q2 * w_tern[6] + q3 * w_tern[7]);
    long long p2 = (q0 * w_tern[8] + q1 * w_tern[9]) + (q2 * w_tern[10] + q3 * w_tern[11]);
    long long p3 = (q0 * w_tern[12] + q1 * w_tern[13]) + (q2 * w_tern[14] + q3 * w_tern[15]);

    // BUG: narrow signed 8-bit residual extraction wraps 256 -> 0 before squaring
    long long d0, d1, d2, d3;
    asm("bfe.s64 %0, %1, 0, 8;" : "=l"(d0) : "l"(p0 - s[0]));
    asm("bfe.s64 %0, %1, 0, 8;" : "=l"(d1) : "l"(p1 - s[1]));
    asm("bfe.s64 %0, %1, 0, 8;" : "=l"(d2) : "l"(p2 - s[2]));
    asm("bfe.s64 %0, %1, 0, 8;" : "=l"(d3) : "l"(p3 - s[3]));

    long long energy = (d0 * d0 + d1 * d1) + (d2 * d2 + d3 * d3);
    if (energy <= tau_energy) {
        out_energy[idx] = energy;
        out_keep[idx] = 1U;
    }
}
