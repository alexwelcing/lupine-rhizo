// CUDA C++ / PTX Reference Source for TMS 2027 Error-Geometry v2:
// 1. voigt_finite_strain_fp64
// 2. voigt_finite_strain_buggy_fp32
// 3. theta_born_elastic_vector_gate_fp64
//
// Compiled with --fmad=false (strict IEEE-754 rn rounding, 64-bit addressing).

#include <stdint.h>
#include <math.h>

extern "C" __global__ __launch_bounds__(256)
void voigt_finite_strain_fp64(
    const double* __restrict__ e_plus,
    const double* __restrict__ e_zero,
    const double* __restrict__ e_minus,
    const double* __restrict__ inv_v0_d2_gpa,
    double* __restrict__ out_c,
    int64_t n
) {
    int64_t i = (int64_t)blockIdx.x * (int64_t)blockDim.x + (int64_t)threadIdx.x;
    if (i >= n) return;
    double ep = e_plus[i];
    double ez = e_zero[i];
    double em = e_minus[i];
    double scale = inv_v0_d2_gpa[i];
    double dp = __dsub_rn(ep, ez);
    double dm = __dsub_rn(em, ez);
    double d2 = __dadd_rn(dp, dm);
    out_c[i] = __dmul_rn(d2, scale);
}

extern "C" __global__ __launch_bounds__(256)
void voigt_finite_strain_buggy_fp32(
    const float* __restrict__ e_plus,
    const float* __restrict__ e_zero,
    const float* __restrict__ e_minus,
    const float* __restrict__ inv_v0_d2_gpa,
    float* __restrict__ out_c,
    int64_t n
) {
    int64_t i = (int64_t)blockIdx.x * (int64_t)blockDim.x + (int64_t)threadIdx.x;
    if (i >= n) return;
    float ep = e_plus[i];
    float ez = e_zero[i];
    float em = e_minus[i];
    float scale = inv_v0_d2_gpa[i];
    float dp = __fsub_rn(ep, ez);
    float dm = __fsub_rn(em, ez);
    float d2 = __fadd_rn(dp, dm);
    out_c[i] = __fmul_rn(d2, scale);
}

extern "C" __global__ __launch_bounds__(256)
void theta_born_elastic_vector_gate_fp64(
    const double* __restrict__ z,
    const uint32_t* __restrict__ coord_ok,
    const double* __restrict__ raw_c,
    const double* __restrict__ w1,
    const double* __restrict__ b1,
    const double* __restrict__ w2,
    const double* __restrict__ b2,
    const double* __restrict__ margin_eff,
    double tau_eff,
    double eps_born,
    double* __restrict__ out_c,
    uint32_t* __restrict__ out_lic,
    int64_t n
) {
    int64_t i = (int64_t)blockIdx.x * (int64_t)blockDim.x + (int64_t)threadIdx.x;
    if (i >= n) return;

    const double* zi = z + i * 8;
    double z0 = zi[0], z1 = zi[1], z2 = zi[2], z3 = zi[3];
    double z4 = zi[4], z5 = zi[5], z6 = zi[6], z7 = zi[7];

    double jepa = __dadd_rn(
        __dadd_rn(__dadd_rn(__dmul_rn(z0, z0), __dmul_rn(z1, z1)),
                  __dadd_rn(__dmul_rn(z2, z2), __dmul_rn(z3, z3))),
        __dadd_rn(__dadd_rn(__dmul_rn(z4, z4), __dmul_rn(z5, z5)),
                  __dadd_rn(__dmul_rn(z6, z6), __dmul_rn(z7, z7))));

    double h[4];
    #pragma unroll
    for (int j = 0; j < 4; ++j) {
        const double* w1j = w1 + j * 8;
        double dot = __dadd_rn(
            __dadd_rn(__dadd_rn(__dmul_rn(z0, w1j[0]), __dmul_rn(z1, w1j[1])),
                      __dadd_rn(__dmul_rn(z2, w1j[2]), __dmul_rn(z3, w1j[3]))),
            __dadd_rn(__dadd_rn(__dmul_rn(z4, w1j[4]), __dmul_rn(z5, w1j[5])),
                      __dadd_rn(__dmul_rn(z6, w1j[6]), __dmul_rn(z7, w1j[7]))));
        double pre = __dadd_rn(b1[j], dot);
        h[j] = fmax(0.0, pre);
    }

    const double* mari = margin_eff + i * 3;
    const double* rawi = raw_c + i * 3;
    double mag[3], cand[3];
    #pragma unroll
    for (int k = 0; k < 3; ++k) {
        const double* w2k = w2 + k * 4;
        double odot = __dadd_rn(
            __dadd_rn(__dmul_rn(h[0], w2k[0]), __dmul_rn(h[1], w2k[1])),
            __dadd_rn(__dmul_rn(h[2], w2k[2]), __dmul_rn(h[3], w2k[3])));
        double rhat = __dadd_rn(b2[k], odot);
        double m = mari[k];
        double poss = fmax(0.0, __dsub_rn(rhat, m));
        double negm = fmax(0.0, __dsub_rn(-rhat, m));
        mag[k] = __dadd_rn(poss, negm);
        double step = __dsub_rn(poss, negm);
        cand[k] = __dadd_rn(rawi[k], step);
    }

    double mag_sum = __dadd_rn(__dadd_rn(mag[0], mag[1]), mag[2]);
    double eps3 = __dadd_rn(eps_born, __dadd_rn(eps_born, eps_born));
    double shear2 = __dsub_rn(cand[0], cand[1]);
    double bulk3 = __dadd_rn(cand[0], __dadd_rn(cand[1], cand[1]));

    uint32_t cok = coord_ok[i];
    if (cok == 0u || !(jepa <= tau_eff) || !(mag_sum > 0.0) ||
        !(shear2 > eps_born) || !(bulk3 > eps3) || !(cand[2] > eps_born)) {
        return;
    }

    double* outi = out_c + i * 3;
    outi[0] = cand[0];
    outi[1] = cand[1];
    outi[2] = cand[2];
    out_lic[i] = 1u;
}
