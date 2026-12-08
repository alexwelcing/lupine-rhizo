
#include <stdint.h>
extern "C" __global__ void adsorption_readout_buggy_fp32(
    const float* __restrict__ e_ads_slab,
    const float* __restrict__ e_clean_slab,
    const float* __restrict__ stoi_n2,
    const float* __restrict__ stoi_h2,
    float e_n2_gas,
    float e_h2_gas,
    float* __restrict__ out_ads,
    int64_t n
) {
    int64_t idx = (int64_t)blockIdx.x * (int64_t)blockDim.x + (int64_t)threadIdx.x;
    if (idx < n) {
        float diff = e_ads_slab[idx] - e_clean_slab[idx];
        float gas = stoi_n2[idx] * e_n2_gas + stoi_h2[idx] * e_h2_gas;
        out_ads[idx] = diff + gas;
    }
}


#include <stdint.h>
extern "C" __global__ void adsorption_readout_fp64(
    const double* __restrict__ e_ads_slab,
    const double* __restrict__ e_clean_slab,
    const double* __restrict__ stoi_n2,
    const double* __restrict__ stoi_h2,
    double e_n2_gas,
    double e_h2_gas,
    double* __restrict__ out_ads,
    int64_t n
) {
    int64_t idx = (int64_t)blockIdx.x * (int64_t)blockDim.x + (int64_t)threadIdx.x;
    if (idx < n) {
        double diff = e_ads_slab[idx] - e_clean_slab[idx];
        double gas = stoi_n2[idx] * e_n2_gas + stoi_h2[idx] * e_h2_gas;
        out_ads[idx] = diff + gas;
    }
}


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

#include <cuda_runtime.h>
extern "C" int run_readout_fp32_host(
    const float* e_ads, const float* e_clean, const float* s_n2, const float* s_h2,
    float e_n2, float e_h2, float* out_ads, int64_t n
) {
    float *d_ads, *d_clean, *d_sn2, *d_sh2, *d_out;
    size_t nb = (size_t)n * sizeof(float);
    cudaMalloc(&d_ads, nb); cudaMalloc(&d_clean, nb);
    cudaMalloc(&d_sn2, nb); cudaMalloc(&d_sh2, nb); cudaMalloc(&d_out, nb);
    cudaMemcpy(d_ads, e_ads, nb, cudaMemcpyHostToDevice);
    cudaMemcpy(d_clean, e_clean, nb, cudaMemcpyHostToDevice);
    cudaMemcpy(d_sn2, s_n2, nb, cudaMemcpyHostToDevice);
    cudaMemcpy(d_sh2, s_h2, nb, cudaMemcpyHostToDevice);
    int threads = 128;
    int blocks = (int)((n + threads - 1) / threads);
    adsorption_readout_buggy_fp32<<<blocks, threads>>>(d_ads, d_clean, d_sn2, d_sh2, e_n2, e_h2, d_out, n);
    cudaDeviceSynchronize();
    cudaMemcpy(out_ads, d_out, nb, cudaMemcpyDeviceToHost);
    cudaFree(d_ads); cudaFree(d_clean); cudaFree(d_sn2); cudaFree(d_sh2); cudaFree(d_out);
    return (int)cudaGetLastError();
}

extern "C" int run_readout_fp64_host(
    const double* e_ads, const double* e_clean, const double* s_n2, const double* s_h2,
    double e_n2, double e_h2, double* out_ads, int64_t n
) {
    double *d_ads, *d_clean, *d_sn2, *d_sh2, *d_out;
    size_t nb = (size_t)n * sizeof(double);
    cudaMalloc(&d_ads, nb); cudaMalloc(&d_clean, nb);
    cudaMalloc(&d_sn2, nb); cudaMalloc(&d_sh2, nb); cudaMalloc(&d_out, nb);
    cudaMemcpy(d_ads, e_ads, nb, cudaMemcpyHostToDevice);
    cudaMemcpy(d_clean, e_clean, nb, cudaMemcpyHostToDevice);
    cudaMemcpy(d_sn2, s_n2, nb, cudaMemcpyHostToDevice);
    cudaMemcpy(d_sh2, s_h2, nb, cudaMemcpyHostToDevice);
    int threads = 128;
    int blocks = (int)((n + threads - 1) / threads);
    adsorption_readout_fp64<<<blocks, threads>>>(d_ads, d_clean, d_sn2, d_sh2, e_n2, e_h2, d_out, n);
    cudaDeviceSynchronize();
    cudaMemcpy(out_ads, d_out, nb, cudaMemcpyDeviceToHost);
    cudaFree(d_ads); cudaFree(d_clean); cudaFree(d_sn2); cudaFree(d_sh2); cudaFree(d_out);
    return (int)cudaGetLastError();
}

extern "C" int run_volcano_gate_fp64_host(
    const double* r_jepa8, const double* e_raw, const double* m_raw, const double* s_dir,
    double tau_eff, double margin_eff, double* e_out, int32_t* admit_out, int64_t n
) {
    double *d_rj, *d_er, *d_mr, *d_sd, *d_eo;
    int32_t *d_adm;
    size_t nb = (size_t)n * sizeof(double);
    cudaMalloc(&d_rj, nb * 8); cudaMalloc(&d_er, nb); cudaMalloc(&d_mr, nb);
    cudaMalloc(&d_sd, nb); cudaMalloc(&d_eo, nb); cudaMalloc(&d_adm, (size_t)n * sizeof(int32_t));
    cudaMemcpy(d_rj, r_jepa8, nb * 8, cudaMemcpyHostToDevice);
    cudaMemcpy(d_er, e_raw, nb, cudaMemcpyHostToDevice);
    cudaMemcpy(d_mr, m_raw, nb, cudaMemcpyHostToDevice);
    cudaMemcpy(d_sd, s_dir, nb, cudaMemcpyHostToDevice);
    cudaMemcpy(d_eo, e_out, nb, cudaMemcpyHostToDevice);
    cudaMemcpy(d_adm, admit_out, (size_t)n * sizeof(int32_t), cudaMemcpyHostToDevice);
    int threads = 128;
    int blocks = (int)((n + threads - 1) / threads);
    platonic_jepa_volcano_gate_fp64<<<blocks, threads>>>(
        d_rj, d_er, d_mr, d_sd, tau_eff, margin_eff, d_eo, d_adm, n
    );
    cudaDeviceSynchronize();
    cudaMemcpy(e_out, d_eo, nb, cudaMemcpyDeviceToHost);
    cudaMemcpy(admit_out, d_adm, (size_t)n * sizeof(int32_t), cudaMemcpyDeviceToHost);
    cudaFree(d_rj); cudaFree(d_er); cudaFree(d_mr); cudaFree(d_sd); cudaFree(d_eo); cudaFree(d_adm);
    return (int)cudaGetLastError();
}
