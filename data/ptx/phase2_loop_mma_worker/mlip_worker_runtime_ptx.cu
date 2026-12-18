// CUDA C++ / PTX Reference Source for Runtime `durable_session_worker` Verified Kernels (`sm_80`):
// 1. worker_halide_rounding_audit_v2_fp64
// 2. worker_mlip_refusal_audit_v2_fp64
// 3. worker_error_geometry_audit_v2_fp64
//
// Upgrades unverified 32-bit `sm_60` (`mad.lo.u32`) unconditional-write runtime kernels to
// `.version 8.0` / `.target sm_80` / `.address_size 64` (JIT-valid on A100/L4/H100/B200 via
// `cuModuleLoadData`) with 64-bit `mul.wide.u32` addressing and predicated `@!%p_refuse st.global`
// hardware zero-mutation refusal.

#include <stdint.h>
#include <math.h>

extern "C" __global__ __launch_bounds__(256)
void worker_halide_rounding_audit_v2_fp64(
    const double* __restrict__ base_ev,
    const double* __restrict__ frame_ev,
    const uint32_t* __restrict__ coord_ok,
    double max_barrier_ev,
    double* __restrict__ out_barrier_ev,
    double* __restrict__ out_late_fp32_ev,
    uint32_t* __restrict__ out_lic,
    int64_t n
) {
    int64_t i = (int64_t)blockIdx.x * (int64_t)blockDim.x + (int64_t)threadIdx.x;
    if (i >= n) return;
    double b = base_ev[i];
    double f = frame_ev[i];
    uint32_t cok = coord_ok[i];
    double ea = __dsub_rn(f, b);
    double late = (double)__double2float_rn(ea);
    bool refuse = (cok == 0u) || !(ea >= 0.0) || !(ea <= max_barrier_ev);
    if (!refuse) {
        out_barrier_ev[i] = ea;
        out_late_fp32_ev[i] = late;
        out_lic[i] = 1u;
    }
}

extern "C" __global__ __launch_bounds__(256)
void worker_mlip_refusal_audit_v2_fp64(
    const double* __restrict__ n_atoms,
    const double* __restrict__ coh_ev,
    const double* __restrict__ min_local_ev,
    const double* __restrict__ saddle_local_ev,
    const double* __restrict__ u,
    const double* __restrict__ r_chol,
    double tau_sq,
    double* __restrict__ out_barrier_mev,
    double* __restrict__ out_mahal_sq,
    uint32_t* __restrict__ out_lic,
    int64_t n
) {
    int64_t i = (int64_t)blockIdx.x * (int64_t)blockDim.x + (int64_t)threadIdx.x;
    if (i >= n) return;
    double e_bulk = __dmul_rn(n_atoms[i], coh_ev[i]);
    double e_sad = __dadd_rn(e_bulk, saddle_local_ev[i]);
    double e_min = __dadd_rn(e_bulk, min_local_ev[i]);
    double bar_mev = __dmul_rn(__dsub_rn(e_sad, e_min), 1000.0);

    const double* ui = u + i * 4;
    double u0 = ui[0], u1 = ui[1], u2 = ui[2], u3 = ui[3];
    double z0 = __dadd_rn(
        __dadd_rn(__dmul_rn(r_chol[0], u0), __dmul_rn(r_chol[1], u1)),
        __dadd_rn(__dmul_rn(r_chol[2], u2), __dmul_rn(r_chol[3], u3)));
    double z1 = __dadd_rn(
        __dadd_rn(__dmul_rn(r_chol[4], u1), __dmul_rn(r_chol[5], u2)),
        __dmul_rn(r_chol[6], u3));
    double z2 = __dadd_rn(__dmul_rn(r_chol[7], u2), __dmul_rn(r_chol[8], u3));
    double z3 = __dmul_rn(r_chol[9], u3);
    double d_sq = __dadd_rn(
        __dadd_rn(__dmul_rn(z0, z0), __dmul_rn(z1, z1)),
        __dadd_rn(__dmul_rn(z2, z2), __dmul_rn(z3, z3)));

    bool refuse = !(d_sq <= tau_sq);
    if (!refuse) {
        out_barrier_mev[i] = bar_mev;
        out_mahal_sq[i] = d_sq;
        out_lic[i] = 1u;
    }
}

extern "C" __global__ __launch_bounds__(256)
void worker_error_geometry_audit_v2_fp64(
    const double* __restrict__ e_plus,
    const double* __restrict__ e_zero,
    const double* __restrict__ e_minus,
    const double* __restrict__ scale_gpa,
    const double* __restrict__ ref_c,
    double eps_born,
    double* __restrict__ out_c,
    double* __restrict__ out_l1_err,
    uint32_t* __restrict__ out_lic,
    int64_t n
) {
    int64_t i = (int64_t)blockIdx.x * (int64_t)blockDim.x + (int64_t)threadIdx.x;
    if (i >= n) return;
    double ez = e_zero[i];
    const double* ep = e_plus + i * 3;
    const double* em = e_minus + i * 3;
    const double* sc = scale_gpa + i * 3;
    const double* rc = ref_c + i * 3;

    double c0 = __dmul_rn(__dadd_rn(__dsub_rn(ep[0], ez), __dsub_rn(em[0], ez)), sc[0]);
    double c1 = __dmul_rn(__dadd_rn(__dsub_rn(ep[1], ez), __dsub_rn(em[1], ez)), sc[1]);
    double c2 = __dmul_rn(__dadd_rn(__dsub_rn(ep[2], ez), __dsub_rn(em[2], ez)), sc[2]);

    double l1 = __dadd_rn(
        __dadd_rn(fabs(__dsub_rn(c0, rc[0])), fabs(__dsub_rn(c1, rc[1]))),
        fabs(__dsub_rn(c2, rc[2])));

    double eps3 = __dadd_rn(eps_born, __dadd_rn(eps_born, eps_born));
    double shear2 = __dsub_rn(c0, c1);
    double bulk3 = __dadd_rn(c0, __dadd_rn(c1, c1));

    bool refuse = !(shear2 > eps_born) || !(bulk3 > eps3) || !(c2 > eps_born);
    if (!refuse) {
        double* oc = out_c + i * 3;
        oc[0] = c0;
        oc[1] = c1;
        oc[2] = c2;
        out_l1_err[i] = l1;
        out_lic[i] = 1u;
    }
}
