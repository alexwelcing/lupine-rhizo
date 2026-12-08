#include <stdint.h>
#include <math.h>
extern "C" __global__ void platonic_jepa_volcano_gate_fp64(
    const double* __restrict__ r_jepa8,
    const double* __restrict__ e_raw,
    const double* __restrict__ m_raw,
    const double* __restrict__ s_dir,
    double tau_eff,
    double margin_eff,
    double* __restrict__ e_out,
    int32_t* __restrict__ admit_out,
    int64_t n
) {
    int64_t idx = (int64_t)blockIdx.x * (int64_t)blockDim.x + (int64_t)threadIdx.x;
    if (idx < n) {
        int64_t base = idx * 8;
        double r0 = r_jepa8[base + 0];
        double r1 = r_jepa8[base + 1];
        double r2 = r_jepa8[base + 2];
        double r3 = r_jepa8[base + 3];
        double r4 = r_jepa8[base + 4];
        double r5 = r_jepa8[base + 5];
        double r6 = r_jepa8[base + 6];
        double r7 = r_jepa8[base + 7];
        double e01 = r0 * r0 + r1 * r1;
        double e23 = r2 * r2 + r3 * r3;
        double e45 = r4 * r4 + r5 * r5;
        double e67 = r6 * r6 + r7 * r7;
        double e_jepa = (e01 + e23) + (e45 + e67);

        double m_adj = fmax(0.0, m_raw[idx] - margin_eff);
        if (e_jepa <= tau_eff && m_adj > 0.0) {
            e_out[idx] = e_raw[idx] + s_dir[idx] * m_adj;
            admit_out[idx] = 1;
        }
    }
}
