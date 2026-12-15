//! Production zero-Python pull worker for the Lupine durable session control plane.
//!
//! Claims a single authorized experiment part from Cloudflare (`glim-think`),
//! maintains lease heartbeats, verifies pinned input SHA-256 digests, executes
//! the allowlisted calculation on CPU or physical NVIDIA CUDA GPU (via direct
//! `libcuda.so.1` Driver API + explicit IEEE-754 `.rn` PTX), stages and commits
//! content-addressed `<dff` artifacts, verifies the returned receipt, and exits.

use anyhow::{anyhow, bail, Context, Result};
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use clap::{Parser, Subcommand, ValueEnum};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const MAX_ALLOWED_RUNTIME_SECONDS: u64 = 900; // Hard 15-minute ceiling per Stage 3 budget rule.
const HALIDE_TASK_BYTES_PER_ROW: usize = 16;

const HALIDE_PTX_KERNEL: &str = r#".version 6.0
.target sm_60
.address_size 64

.visible .entry halide_rounding_audit_v1(
    .param .u64 param_base,
    .param .u64 param_frame,
    .param .u64 param_out,
    .param .u32 param_n
)
{
    .reg .pred %p<2>;
    .reg .b32  %r<5>;
    .reg .b64  %rd<10>;
    .reg .f64  %fd<4>;
    .reg .f32  %f<5>;

    ld.param.u64 %rd1, [param_base];
    ld.param.u64 %rd2, [param_frame];
    ld.param.u64 %rd3, [param_out];
    ld.param.u32 %r1,  [param_n];

    mov.u32 %r2, %ctaid.x;
    mov.u32 %r3, %ntid.x;
    mov.u32 %r4, %tid.x;
    mad.lo.u32 %r2, %r2, %r3, %r4;

    setp.ge.u32 %p1, %r2, %r1;
    @%p1 bra DONE;

    cvta.to.global.u64 %rd4, %rd1;
    cvta.to.global.u64 %rd5, %rd2;
    cvta.to.global.u64 %rd6, %rd3;

    mul.wide.u32 %rd7, %r2, 8;
    add.u64 %rd8, %rd4, %rd7;
    add.u64 %rd9, %rd5, %rd7;
    ld.global.f64 %fd1, [%rd8];
    ld.global.f64 %fd2, [%rd9];

    sub.rn.f64 %fd3, %fd2, %fd1;
    cvt.rn.f32.f64 %f1, %fd1;
    cvt.rn.f32.f64 %f2, %fd2;
    sub.rn.f32 %f3, %f2, %f1;
    cvt.rn.f32.f64 %f4, %fd3;

    mul.wide.u32 %rd7, %r2, 16;
    add.u64 %rd8, %rd6, %rd7;
    st.global.f64 [%rd8], %fd3;
    st.global.f32 [%rd8+8], %f3;
    st.global.f32 [%rd8+12], %f4;

DONE:
    ret;
}
"#;

/// Zero-Python ANSI C helper that `dlopen`s `libcuda.so.1` so even a 100%
/// static `x86_64-unknown-linux-musl` worker binary can execute verified PTX
/// directly on physical NVIDIA GPUs without any glibc version coupling.
const CUDA_DRIVER_HELPER_C: &str = r#"#include <dlfcn.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

typedef int CUresult;
typedef int CUdevice;
typedef void* CUcontext;
typedef void* CUmodule;
typedef void* CUfunction;
typedef unsigned long long CUdeviceptr;

typedef CUresult (*cuInit_t)(unsigned int);
typedef CUresult (*cuDriverGetVersion_t)(int*);
typedef CUresult (*cuDeviceGetCount_t)(int*);
typedef CUresult (*cuDeviceGet_t)(CUdevice*, int);
typedef CUresult (*cuDeviceGetName_t)(char*, int, CUdevice);
typedef CUresult (*cuDeviceGetAttribute_t)(int*, int, CUdevice);
typedef CUresult (*cuDeviceTotalMem_t)(size_t*, CUdevice);
typedef CUresult (*cuDeviceGetUuid_t)(unsigned char*, CUdevice);
typedef CUresult (*cuCtxCreate_t)(CUcontext*, unsigned int, CUdevice);
typedef CUresult (*cuCtxDestroy_t)(CUcontext);
typedef CUresult (*cuCtxSynchronize_t)(void);
typedef CUresult (*cuModuleLoadData_t)(CUmodule*, const void*);
typedef CUresult (*cuModuleUnload_t)(CUmodule);
typedef CUresult (*cuModuleGetFunction_t)(CUfunction*, CUmodule, const char*);
typedef CUresult (*cuMemAlloc_t)(CUdeviceptr*, size_t);
typedef CUresult (*cuMemFree_t)(CUdeviceptr);
typedef CUresult (*cuMemcpyHtoD_t)(CUdeviceptr, const void*, size_t);
typedef CUresult (*cuMemcpyDtoH_t)(void*, CUdeviceptr, size_t);
typedef CUresult (*cuLaunchKernel_t)(
    CUfunction,
    unsigned int, unsigned int, unsigned int,
    unsigned int, unsigned int, unsigned int,
    unsigned int, void*, void**, void**
);

#define CU_DEVICE_ATTRIBUTE_COMPUTE_CAPABILITY_MAJOR 75
#define CU_DEVICE_ATTRIBUTE_COMPUTE_CAPABILITY_MINOR 76

static void die(const char* step, int code) {
    fprintf(stderr, "cuda_driver_error:%s:%d\n", step, code);
    exit(2);
}

static uint64_t monotonic_us(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (uint64_t)ts.tv_sec * 1000000ULL + (uint64_t)(ts.tv_nsec / 1000ULL);
}

int main(int argc, char** argv) {
    int probe_only = (argc >= 2 && strcmp(argv[1], "--probe") == 0);
    const char* ptx_path = NULL;
    const char* in_path = NULL;
    const char* out_path = NULL;
    uint32_t n_rows = 0;

    if (!probe_only) {
        if (argc != 5) {
            fprintf(stderr, "usage: helper --probe | helper <ptx> <in.bin> <out.bin> <n_rows>\n");
            return 2;
        }
        ptx_path = argv[1];
        in_path = argv[2];
        out_path = argv[3];
        n_rows = (uint32_t)strtoul(argv[4], NULL, 10);
    }

    void* lib = dlopen("libcuda.so.1", RTLD_LAZY);
    if (!lib) lib = dlopen("/usr/lib/x86_64-linux-gnu/libcuda.so.1", RTLD_LAZY);
    if (!lib) lib = dlopen("/usr/lib64/libcuda.so.1", RTLD_LAZY);
    if (!lib) {
        fprintf(stderr, "cuda_driver_unavailable:%s\n", dlerror());
        return 3;
    }

    cuInit_t p_cuInit = (cuInit_t)dlsym(lib, "cuInit");
    cuDriverGetVersion_t p_cuDriverGetVersion = (cuDriverGetVersion_t)dlsym(lib, "cuDriverGetVersion");
    cuDeviceGetCount_t p_cuDeviceGetCount = (cuDeviceGetCount_t)dlsym(lib, "cuDeviceGetCount");
    cuDeviceGet_t p_cuDeviceGet = (cuDeviceGet_t)dlsym(lib, "cuDeviceGet");
    cuDeviceGetName_t p_cuDeviceGetName = (cuDeviceGetName_t)dlsym(lib, "cuDeviceGetName");
    cuDeviceGetAttribute_t p_cuDeviceGetAttribute = (cuDeviceGetAttribute_t)dlsym(lib, "cuDeviceGetAttribute");
    cuDeviceTotalMem_t p_cuDeviceTotalMem = (cuDeviceTotalMem_t)dlsym(lib, "cuDeviceTotalMem_v2");
    if (!p_cuDeviceTotalMem) p_cuDeviceTotalMem = (cuDeviceTotalMem_t)dlsym(lib, "cuDeviceTotalMem");
    cuDeviceGetUuid_t p_cuDeviceGetUuid = (cuDeviceGetUuid_t)dlsym(lib, "cuDeviceGetUuid");
    cuCtxCreate_t p_cuCtxCreate = (cuCtxCreate_t)dlsym(lib, "cuCtxCreate_v2");
    cuCtxDestroy_t p_cuCtxDestroy = (cuCtxDestroy_t)dlsym(lib, "cuCtxDestroy_v2");
    cuCtxSynchronize_t p_cuCtxSynchronize = (cuCtxSynchronize_t)dlsym(lib, "cuCtxSynchronize");
    cuModuleLoadData_t p_cuModuleLoadData = (cuModuleLoadData_t)dlsym(lib, "cuModuleLoadData");
    cuModuleUnload_t p_cuModuleUnload = (cuModuleUnload_t)dlsym(lib, "cuModuleUnload");
    cuModuleGetFunction_t p_cuModuleGetFunction = (cuModuleGetFunction_t)dlsym(lib, "cuModuleGetFunction");
    cuMemAlloc_t p_cuMemAlloc = (cuMemAlloc_t)dlsym(lib, "cuMemAlloc_v2");
    cuMemFree_t p_cuMemFree = (cuMemFree_t)dlsym(lib, "cuMemFree_v2");
    cuMemcpyHtoD_t p_cuMemcpyHtoD = (cuMemcpyHtoD_t)dlsym(lib, "cuMemcpyHtoD_v2");
    cuMemcpyDtoH_t p_cuMemcpyDtoH = (cuMemcpyDtoH_t)dlsym(lib, "cuMemcpyDtoH_v2");
    cuLaunchKernel_t p_cuLaunchKernel = (cuLaunchKernel_t)dlsym(lib, "cuLaunchKernel");

    if (!p_cuInit || !p_cuDriverGetVersion || !p_cuDeviceGetCount || !p_cuDeviceGet ||
        !p_cuDeviceGetName || !p_cuDeviceGetAttribute || !p_cuDeviceTotalMem ||
        !p_cuCtxCreate || !p_cuCtxDestroy || !p_cuCtxSynchronize || !p_cuModuleLoadData ||
        !p_cuModuleUnload || !p_cuModuleGetFunction || !p_cuMemAlloc || !p_cuMemFree ||
        !p_cuMemcpyHtoD || !p_cuMemcpyDtoH || !p_cuLaunchKernel) {
        fprintf(stderr, "cuda_driver_missing_symbol\n");
        return 3;
    }

    CUresult rc = p_cuInit(0);
    if (rc != 0) die("cuInit", rc);
    int count = 0;
    rc = p_cuDeviceGetCount(&count);
    if (rc != 0 || count <= 0) die("cuDeviceGetCount", rc ? rc : -1);

    CUdevice dev = 0;
    rc = p_cuDeviceGet(&dev, 0);
    if (rc != 0) die("cuDeviceGet", rc);

    char name[128];
    memset(name, 0, sizeof(name));
    rc = p_cuDeviceGetName(name, (int)sizeof(name) - 1, dev);
    if (rc != 0) die("cuDeviceGetName", rc);

    int driver_ver = 0, cc_major = 0, cc_minor = 0;
    p_cuDriverGetVersion(&driver_ver);
    p_cuDeviceGetAttribute(&cc_major, CU_DEVICE_ATTRIBUTE_COMPUTE_CAPABILITY_MAJOR, dev);
    p_cuDeviceGetAttribute(&cc_minor, CU_DEVICE_ATTRIBUTE_COMPUTE_CAPABILITY_MINOR, dev);
    size_t total_mem = 0;
    p_cuDeviceTotalMem(&total_mem, dev);

    char uuid_hex[33];
    memset(uuid_hex, 0, sizeof(uuid_hex));
    if (p_cuDeviceGetUuid) {
        unsigned char uuid_raw[16];
        if (p_cuDeviceGetUuid(uuid_raw, dev) == 0) {
            for (int i = 0; i < 16; i++) sprintf(uuid_hex + i * 2, "%02x", uuid_raw[i]);
        }
    }
    if (uuid_hex[0] == '\0') strcpy(uuid_hex, "unavailable");

    uint64_t kernel_us = 0;

    if (!probe_only) {
        FILE* fp_ptx = fopen(ptx_path, "rb");
        if (!fp_ptx) die("fopen_ptx", -1);
        fseek(fp_ptx, 0, SEEK_END);
        long ptx_len = ftell(fp_ptx);
        fseek(fp_ptx, 0, SEEK_SET);
        char* ptx_buf = (char*)calloc((size_t)ptx_len + 1, 1);
        if (fread(ptx_buf, 1, (size_t)ptx_len, fp_ptx) != (size_t)ptx_len) die("fread_ptx", -1);
        fclose(fp_ptx);

        size_t in_vec_bytes = (size_t)n_rows * sizeof(double);
        size_t out_bytes = (size_t)n_rows * 16;
        double* h_base = (double*)malloc(in_vec_bytes);
        double* h_frame = (double*)malloc(in_vec_bytes);
        unsigned char* h_out = (unsigned char*)malloc(out_bytes);
        if (!h_base || !h_frame || !h_out) die("malloc_host", -1);

        FILE* fp_in = fopen(in_path, "rb");
        if (!fp_in) die("fopen_in", -1);
        if (fread(h_base, 1, in_vec_bytes, fp_in) != in_vec_bytes) die("fread_base", -1);
        if (fread(h_frame, 1, in_vec_bytes, fp_in) != in_vec_bytes) die("fread_frame", -1);
        fclose(fp_in);

        CUcontext ctx = NULL;
        rc = p_cuCtxCreate(&ctx, 0, dev);
        if (rc != 0) die("cuCtxCreate", rc);

        CUmodule mod = NULL;
        rc = p_cuModuleLoadData(&mod, ptx_buf);
        if (rc != 0) die("cuModuleLoadData", rc);

        CUfunction fn = NULL;
        rc = p_cuModuleGetFunction(&fn, mod, "halide_rounding_audit_v1");
        if (rc != 0) die("cuModuleGetFunction", rc);

        CUdeviceptr d_base = 0, d_frame = 0, d_out = 0;
        rc = p_cuMemAlloc(&d_base, in_vec_bytes);
        if (rc != 0) die("cuMemAlloc_base", rc);
        rc = p_cuMemAlloc(&d_frame, in_vec_bytes);
        if (rc != 0) die("cuMemAlloc_frame", rc);
        rc = p_cuMemAlloc(&d_out, out_bytes);
        if (rc != 0) die("cuMemAlloc_out", rc);

        rc = p_cuMemcpyHtoD(d_base, h_base, in_vec_bytes);
        if (rc != 0) die("cuMemcpyHtoD_base", rc);
        rc = p_cuMemcpyHtoD(d_frame, h_frame, in_vec_bytes);
        if (rc != 0) die("cuMemcpyHtoD_frame", rc);

        void* args[4] = { &d_base, &d_frame, &d_out, &n_rows };
        unsigned int block_x = 128;
        unsigned int grid_x = (n_rows + block_x - 1) / block_x;

        uint64_t t0 = monotonic_us();
        rc = p_cuLaunchKernel(fn, grid_x, 1, 1, block_x, 1, 1, 0, NULL, args, NULL);
        if (rc != 0) die("cuLaunchKernel", rc);
        rc = p_cuCtxSynchronize();
        if (rc != 0) die("cuCtxSynchronize", rc);
        kernel_us = monotonic_us() - t0;

        rc = p_cuMemcpyDtoH(h_out, d_out, out_bytes);
        if (rc != 0) die("cuMemcpyDtoH_out", rc);

        p_cuMemFree(d_base);
        p_cuMemFree(d_frame);
        p_cuMemFree(d_out);
        p_cuModuleUnload(mod);
        p_cuCtxDestroy(ctx);

        FILE* fp_out = fopen(out_path, "wb");
        if (!fp_out) die("fopen_out", -1);
        if (fwrite(h_out, 1, out_bytes, fp_out) != out_bytes) die("fwrite_out", -1);
        fclose(fp_out);

        free(ptx_buf);
        free(h_base);
        free(h_frame);
        free(h_out);
    }

    printf(
        "{\"cuda_used\":true,\"gpu_name\":\"%s\",\"gpu_uuid\":\"%s\","
        "\"compute_capability\":\"sm_%d%d\",\"cuda_driver_version\":%d,"
        "\"vram_mib\":%llu,\"kernel_elapsed_us\":%llu}\n",
        name,
        uuid_hex,
        cc_major,
        cc_minor,
        driver_ver,
        (unsigned long long)(total_mem / (1024ULL * 1024ULL)),
        (unsigned long long)kernel_us
    );
    return 0;
}
"#;

#[derive(Copy, Clone, Debug, Eq, PartialEq, ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExecutionDevice {
    Cpu,
    Cuda,
}

#[derive(Parser, Debug)]
#[command(
    name = "durable_session_worker",
    about = "Zero-Python Rust pull worker for Lupine durable Cloudflare experiment sessions"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Probe local CPU or physical NVIDIA CUDA GPU capabilities without network access.
    Probe {
        #[arg(long, value_enum, default_value_t = ExecutionDevice::Cpu)]
        device: ExecutionDevice,
    },
    /// Claim, execute, stage, and commit one authorized experiment part.
    Run {
        /// Base URL of the Cloudflare Worker (for example https://staging.example.invalid).
        #[arg(long)]
        worker_url: String,
        /// Immutable durable run identifier.
        #[arg(long)]
        run_id: String,
        /// Target part identifier (for example A or B).
        #[arg(long)]
        part_id: String,
        /// Environment variable containing the short-lived `lpsess_...` session token.
        #[arg(long, default_value = "LUPINE_SESSION_TOKEN")]
        session_token_env: String,
        /// Expected code revision bound in the run specification.
        #[arg(long)]
        runner_revision: String,
        /// Execution device (`cpu` or `cuda`). `--device cuda` fails closed without a physical NVIDIA GPU.
        #[arg(long, value_enum, default_value_t = ExecutionDevice::Cpu)]
        device: ExecutionDevice,
        /// Requested part lease duration in seconds.
        #[arg(long, default_value_t = 120)]
        lease_seconds: u64,
        /// Hard session wall-clock ceiling in seconds (capped at 900s = 15 minutes).
        #[arg(long, default_value_t = 300)]
        max_runtime_seconds: u64,
        /// Optional pause after R2 staging before D1 commit to test mid-flight runtime interruption.
        #[arg(long, default_value_t = 0)]
        hold_after_stage_seconds: u64,
        /// Deterministically exit after R2 staging before D1 commit (fault-injection rehearsal).
        #[arg(long, default_value_t = false)]
        exit_after_stage: bool,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceProvenance {
    pub runtime: &'static str,
    pub device_kind: ExecutionDevice,
    pub cuda_used: bool,
    pub gpu_name: Option<String>,
    pub gpu_uuid: Option<String>,
    pub compute_capability: Option<String>,
    pub cuda_driver_version: Option<i32>,
    pub vram_mib: Option<u64>,
    pub ptx_sha256: Option<String>,
    pub kernel_elapsed_us: Option<u64>,
    pub dtype_assertions: Vec<&'static str>,
}

#[derive(Debug, Clone)]
pub struct HalideCsvRow {
    pub frame_id: i64,
    pub base_ev: f64,
    pub frame_ev: f64,
}

#[derive(Debug, Deserialize)]
struct ClaimResponse {
    attempt: ClaimAttemptInfo,
    part: ClaimPartInfo,
    spec_sha256: String,
}

#[derive(Debug, Deserialize)]
struct ClaimAttemptInfo {
    attempt_id: String,
    generation: i64,
    lease_expires_at: String,
}

#[derive(Debug, Deserialize)]
struct ClaimPartInfo {
    part_id: String,
    start_row: usize,
    end_row: usize,
    expected_bytes: usize,
    input_sha256: String,
}

#[derive(Debug, Deserialize)]
struct InputResponse {
    input_sha256: String,
    spec_sha256: String,
    input_base64: String,
}

#[derive(Debug, Deserialize)]
struct StageResponse {
    staged_r2_key: String,
    output_sha256: String,
    bytes: usize,
}

#[derive(Debug, Deserialize, Serialize)]
struct CommitResponse {
    receipt_id: String,
    run_id: String,
    part_id: String,
    attempt_id: String,
    output_sha256: String,
    verified_r2_key: String,
    idempotent_replay: bool,
    run_status: String,
}

#[derive(Debug, Deserialize)]
struct CudaHelperMeta {
    cuda_used: bool,
    gpu_name: String,
    gpu_uuid: String,
    compute_capability: String,
    cuda_driver_version: i32,
    vram_mib: u64,
    kernel_elapsed_us: u64,
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

pub fn parse_halides_csv(bytes: &[u8]) -> Result<Vec<HalideCsvRow>> {
    let text = std::str::from_utf8(bytes).context("halides.csv is not valid UTF-8")?;
    let mut lines = text.lines().filter(|line| !line.trim().is_empty());
    let header_line = lines
        .next()
        .ok_or_else(|| anyhow!("halides.csv is empty"))?;
    let headers: Vec<&str> = header_line.split(',').map(|s| s.trim()).collect();

    let frame_id_idx = headers
        .iter()
        .position(|&h| h == "frame_id")
        .ok_or_else(|| anyhow!("missing frame_id column"))?;
    let base_ev_idx = headers
        .iter()
        .position(|&h| h == "base_ev")
        .ok_or_else(|| anyhow!("missing base_ev column"))?;
    let frame_ev_idx = headers
        .iter()
        .position(|&h| h == "frame_ev")
        .ok_or_else(|| anyhow!("missing frame_ev column"))?;

    let mut rows = Vec::new();
    for (line_idx, line) in lines.enumerate() {
        let cols: Vec<&str> = line.split(',').collect();
        if cols.len() <= frame_id_idx.max(base_ev_idx).max(frame_ev_idx) {
            bail!("malformed CSV row at data line {}", line_idx + 1);
        }
        let frame_id: i64 = cols[frame_id_idx]
            .trim()
            .parse()
            .with_context(|| format!("invalid frame_id at data line {}", line_idx + 1))?;
        let base_ev: f64 = cols[base_ev_idx]
            .trim()
            .parse()
            .with_context(|| format!("invalid base_ev at data line {}", line_idx + 1))?;
        let frame_ev: f64 = cols[frame_ev_idx]
            .trim()
            .parse()
            .with_context(|| format!("invalid frame_ev at data line {}", line_idx + 1))?;
        if !base_ev.is_finite() || !frame_ev.is_finite() {
            bail!("non-finite energy at data line {}", line_idx + 1);
        }
        rows.push(HalideCsvRow {
            frame_id,
            base_ev,
            frame_ev,
        });
    }
    Ok(rows)
}

/// Pure-Rust IEEE-754 CPU kernel for `halide-rounding-audit@v1`.
/// Packs little-endian `<dff` (16 bytes/row, no header) in original CSV order.
pub fn compute_halide_shard_cpu(rows: &[HalideCsvRow]) -> Vec<u8> {
    let mut out = Vec::with_capacity(rows.len() * HALIDE_TASK_BYTES_PER_ROW);
    for row in rows {
        let ref64: f64 = row.frame_ev - row.base_ev;
        let early32: f32 = (row.frame_ev as f32) - (row.base_ev as f32);
        let late32: f32 = ref64 as f32;
        out.extend_from_slice(&ref64.to_le_bytes());
        out.extend_from_slice(&early32.to_le_bytes());
        out.extend_from_slice(&late32.to_le_bytes());
    }
    out
}

fn ensure_cuda_helper_binary(work_dir: &Path) -> Result<PathBuf> {
    fs::create_dir_all(work_dir)?;
    let helper_hash = &sha256_hex(CUDA_DRIVER_HELPER_C.as_bytes())[..16];
    let bin_path = work_dir.join(format!("lupine_cuda_ptx_helper_{helper_hash}"));
    if bin_path.exists() {
        return Ok(bin_path);
    }
    let src_path = work_dir.join(format!("lupine_cuda_ptx_helper_{helper_hash}.c"));
    let tmp_bin = work_dir.join(format!(
        "lupine_cuda_ptx_helper_{helper_hash}.{}.tmp",
        std::process::id()
    ));
    {
        let mut f = fs::File::create(&src_path)?;
        f.write_all(CUDA_DRIVER_HELPER_C.as_bytes())?;
    }
    let compiler = ["cc", "gcc", "clang"]
        .into_iter()
        .find(|candidate| {
            Command::new(candidate)
                .arg("--version")
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map(|s| s.success())
                .unwrap_or(false)
        })
        .ok_or_else(|| anyhow!("no C compiler (cc/gcc/clang) found to link libcuda.so.1 helper"))?;

    let status = Command::new(compiler)
        .args(["-O2", "-Wall", "-Wextra"])
        .arg(&src_path)
        .arg("-o")
        .arg(&tmp_bin)
        .arg("-ldl")
        .status()
        .context("failed to invoke system C compiler for CUDA Driver helper")?;
    let _ = fs::remove_file(&src_path);
    if !status.success() {
        let _ = fs::remove_file(&tmp_bin);
        bail!("failed compiling CUDA Driver PTX helper");
    }
    fs::rename(&tmp_bin, &bin_path)?;
    Ok(bin_path)
}

fn cuda_scratch_root() -> PathBuf {
    env::var_os("LUPINE_CUDA_HELPER_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| env::temp_dir().join("lupine-durable-cuda-helper"))
}

pub fn probe_device(device: ExecutionDevice) -> Result<DeviceProvenance> {
    match device {
        ExecutionDevice::Cpu => Ok(DeviceProvenance {
            runtime: "rust-native-no-python",
            device_kind: ExecutionDevice::Cpu,
            cuda_used: false,
            gpu_name: None,
            gpu_uuid: None,
            compute_capability: None,
            cuda_driver_version: None,
            vram_mib: None,
            ptx_sha256: None,
            kernel_elapsed_us: None,
            dtype_assertions: vec!["ieee754-binary64", "ieee754-binary32-rn"],
        }),
        ExecutionDevice::Cuda => {
            let helper = ensure_cuda_helper_binary(&cuda_scratch_root())?;
            let output = Command::new(&helper)
                .arg("--probe")
                .output()
                .context("failed executing CUDA Driver probe")?;
            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr);
                bail!(
                    "--device cuda requested, but physical CUDA GPU probe failed: {}",
                    stderr.trim()
                );
            }
            let meta: CudaHelperMeta = serde_json::from_slice(&output.stdout)
                .context("malformed JSON from CUDA Driver probe")?;
            if !meta.cuda_used || meta.gpu_name.trim().is_empty() {
                bail!("CUDA probe did not confirm an active physical GPU");
            }
            Ok(DeviceProvenance {
                runtime: "rust-native-cuda-driver-ptx-no-python",
                device_kind: ExecutionDevice::Cuda,
                cuda_used: true,
                gpu_name: Some(meta.gpu_name),
                gpu_uuid: Some(meta.gpu_uuid),
                compute_capability: Some(meta.compute_capability),
                cuda_driver_version: Some(meta.cuda_driver_version),
                vram_mib: Some(meta.vram_mib),
                ptx_sha256: Some(sha256_hex(HALIDE_PTX_KERNEL.as_bytes())),
                kernel_elapsed_us: None,
                dtype_assertions: vec![
                    "ieee754-binary64-ptx-sub.rn.f64",
                    "ieee754-binary32-ptx-cvt.rn.f32.f64",
                    "ieee754-binary32-ptx-sub.rn.f32",
                ],
            })
        }
    }
}

pub fn compute_halide_shard_cuda(rows: &[HalideCsvRow]) -> Result<(Vec<u8>, DeviceProvenance)> {
    if rows.is_empty() {
        bail!("cannot execute CUDA shard on empty row slice");
    }
    let root = cuda_scratch_root();
    let helper = ensure_cuda_helper_binary(&root)?;
    let run_tag = format!("{}-{}", std::process::id(), uuid::Uuid::new_v4());
    let job_dir = root.join(format!("job-{run_tag}"));
    fs::create_dir_all(&job_dir)?;

    struct CleanupDir(PathBuf);
    impl Drop for CleanupDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let _guard = CleanupDir(job_dir.clone());

    let ptx_path = job_dir.join("halide_rounding_audit_v1.ptx");
    let in_path = job_dir.join("inputs.f64x2.bin");
    let out_path = job_dir.join("outputs.dff.bin");

    fs::write(&ptx_path, HALIDE_PTX_KERNEL.as_bytes())?;

    let mut input_blob = Vec::with_capacity(rows.len() * 16);
    for r in rows {
        input_blob.extend_from_slice(&r.base_ev.to_le_bytes());
    }
    for r in rows {
        input_blob.extend_from_slice(&r.frame_ev.to_le_bytes());
    }
    fs::write(&in_path, &input_blob)?;

    let output = Command::new(&helper)
        .arg(&ptx_path)
        .arg(&in_path)
        .arg(&out_path)
        .arg(rows.len().to_string())
        .output()
        .context("failed launching CUDA Driver PTX kernel")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("CUDA PTX execution failed: {}", stderr.trim());
    }

    let meta: CudaHelperMeta = serde_json::from_slice(&output.stdout)
        .context("malformed JSON telemetry from CUDA PTX execution")?;
    if !meta.cuda_used || meta.gpu_name.trim().is_empty() {
        bail!("CUDA PTX runner returned without confirming physical GPU execution");
    }

    let packed = fs::read(&out_path).context("missing CUDA PTX output file")?;
    let expected_len = rows.len() * HALIDE_TASK_BYTES_PER_ROW;
    if packed.len() != expected_len {
        bail!(
            "CUDA PTX output byte count mismatch: expected {expected_len}, got {}",
            packed.len()
        );
    }

    // Spot-check finite IEEE-754 invariants across all unpacked triples
    for (idx, chunk) in packed.chunks_exact(HALIDE_TASK_BYTES_PER_ROW).enumerate() {
        let ref64 = f64::from_le_bytes(chunk[0..8].try_into().unwrap());
        let early32 = f32::from_le_bytes(chunk[8..12].try_into().unwrap());
        let late32 = f32::from_le_bytes(chunk[12..16].try_into().unwrap());
        if !ref64.is_finite() || !early32.is_finite() || !late32.is_finite() {
            bail!("non-finite IEEE-754 output detected in CUDA PTX row {idx}");
        }
    }

    let provenance = DeviceProvenance {
        runtime: "rust-native-cuda-driver-ptx-no-python",
        device_kind: ExecutionDevice::Cuda,
        cuda_used: true,
        gpu_name: Some(meta.gpu_name),
        gpu_uuid: Some(meta.gpu_uuid),
        compute_capability: Some(meta.compute_capability),
        cuda_driver_version: Some(meta.cuda_driver_version),
        vram_mib: Some(meta.vram_mib),
        ptx_sha256: Some(sha256_hex(HALIDE_PTX_KERNEL.as_bytes())),
        kernel_elapsed_us: Some(meta.kernel_elapsed_us),
        dtype_assertions: vec![
            "ieee754-binary64-ptx-sub.rn.f64",
            "ieee754-binary32-ptx-cvt.rn.f32.f64",
            "ieee754-binary32-ptx-sub.rn.f32",
        ],
    };

    Ok((packed, provenance))
}

#[derive(Debug, Serialize)]
struct SessionExecutionReceipt {
    status: &'static str,
    run_id: String,
    part_id: String,
    attempt_id: String,
    attempt_generation: i64,
    lease_expires_at: String,
    spec_sha256: String,
    input_sha256: String,
    output_sha256: String,
    packed_bytes: usize,
    staged_r2_key: String,
    verified_r2_key: Option<String>,
    receipt_id: Option<String>,
    run_status: Option<String>,
    elapsed_ms: u128,
    device: DeviceProvenance,
}

#[allow(clippy::too_many_arguments)]
async fn execute_session_part(
    worker_url: String,
    run_id: String,
    part_id: String,
    session_token: String,
    runner_revision: String,
    device: ExecutionDevice,
    lease_seconds: u64,
    hold_after_stage_seconds: u64,
    exit_after_stage: bool,
) -> Result<SessionExecutionReceipt> {
    let started = Instant::now();
    // Fail closed upfront if `--device cuda` was requested and no physical GPU is available.
    let initial_probe = probe_device(device)?;

    let base_url = worker_url.trim_end_matches('/').to_string();
    let client = Client::builder()
        .timeout(Duration::from_secs(45))
        .build()
        .context("failed constructing rustls HTTP client")?;
    let auth_header = format!("Bearer {}", session_token.trim());

    // 1. Claim allowed part
    let claim_url = format!("{base_url}/research/durable-runs/{run_id}/parts/{part_id}/claim");
    let claim_resp = client
        .post(&claim_url)
        .header("Authorization", &auth_header)
        .json(&serde_json::json!({
            "lease_seconds": lease_seconds,
            "runner_revision": runner_revision,
        }))
        .send()
        .await
        .context("claim request failed")?;
    let claim_status = claim_resp.status();
    let claim_bytes = claim_resp.bytes().await?;
    if !claim_status.is_success() {
        bail!(
            "claim rejected ({}): {}",
            claim_status.as_u16(),
            String::from_utf8_lossy(&claim_bytes)
        );
    }
    let claim: ClaimResponse =
        serde_json::from_slice(&claim_bytes).context("malformed claim response")?;
    if claim.part.part_id != part_id {
        bail!(
            "claimed part_id '{}' did not match requested '{part_id}'",
            claim.part.part_id
        );
    }

    // 2. Spawn background heartbeat loop while work is active
    let stop_hb = Arc::new(AtomicBool::new(false));
    let hb_task = {
        let stop_flag = Arc::clone(&stop_hb);
        let hb_client = client.clone();
        let hb_url = format!("{base_url}/research/durable-runs/{run_id}/parts/{part_id}/heartbeat");
        let hb_auth = auth_header.clone();
        let hb_attempt = claim.attempt.attempt_id.clone();
        let interval_secs = (lease_seconds / 3).max(5);
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(interval_secs));
            ticker.tick().await; // skip immediate tick
            while !stop_flag.load(Ordering::Relaxed) {
                ticker.tick().await;
                if stop_flag.load(Ordering::Relaxed) {
                    break;
                }
                let _ = hb_client
                    .post(&hb_url)
                    .header("Authorization", &hb_auth)
                    .json(&serde_json::json!({
                        "attempt_id": hb_attempt,
                        "lease_seconds": lease_seconds,
                    }))
                    .send()
                    .await;
            }
        })
    };

    let result: Result<SessionExecutionReceipt> = async {
        // 3. Fetch pinned input bytes and verify SHA-256 + spec_sha256
        let input_url = format!("{base_url}/research/durable-runs/{run_id}/input");
        let input_resp = client
            .get(&input_url)
            .header("Authorization", &auth_header)
            .send()
            .await
            .context("input fetch failed")?;
        let input_status = input_resp.status();
        let input_body = input_resp.bytes().await?;
        if !input_status.is_success() {
            bail!(
                "input fetch rejected ({}): {}",
                input_status.as_u16(),
                String::from_utf8_lossy(&input_body)
            );
        }
        let input_payload: InputResponse =
            serde_json::from_slice(&input_body).context("malformed input response")?;
        if input_payload.spec_sha256 != claim.spec_sha256 {
            bail!("spec_sha256 mismatch between claim and input manifest");
        }
        let raw_csv = BASE64
            .decode(input_payload.input_base64.as_bytes())
            .context("invalid base64 in input payload")?;
        let actual_input_sha = sha256_hex(&raw_csv);
        if actual_input_sha != claim.part.input_sha256
            || actual_input_sha != input_payload.input_sha256
        {
            bail!(
                "input SHA-256 verification failed: expected {}, got {}",
                claim.part.input_sha256,
                actual_input_sha
            );
        }

        // 4. Parse rows and execute shard on verified target device
        let all_rows = parse_halides_csv(&raw_csv)?;
        if claim.part.end_row > all_rows.len() || claim.part.start_row >= claim.part.end_row {
            bail!(
                "part row slice [{}..{}) out of bounds for {} CSV rows",
                claim.part.start_row,
                claim.part.end_row,
                all_rows.len()
            );
        }
        let slice = &all_rows[claim.part.start_row..claim.part.end_row];
        let (packed_bytes, final_device) = match device {
            ExecutionDevice::Cpu => (compute_halide_shard_cpu(slice), initial_probe),
            ExecutionDevice::Cuda => compute_halide_shard_cuda(slice)?,
        };
        if packed_bytes.len() != claim.part.expected_bytes {
            bail!(
                "computed shard byte count {} disagrees with part expected_bytes {}",
                packed_bytes.len(),
                claim.part.expected_bytes
            );
        }
        let output_sha256 = sha256_hex(&packed_bytes);

        // 5. Stage content-addressed bytes to R2
        let stage_url = format!("{base_url}/research/durable-runs/{run_id}/parts/{part_id}/stage");
        let stage_resp = client
            .post(&stage_url)
            .header("Authorization", &auth_header)
            .json(&serde_json::json!({
                "attempt_id": claim.attempt.attempt_id,
                "output_sha256": output_sha256,
                "bytes_base64": BASE64.encode(&packed_bytes),
                "runner_revision": runner_revision,
            }))
            .send()
            .await
            .context("stage upload failed")?;
        let stage_status = stage_resp.status();
        let stage_body = stage_resp.bytes().await?;
        if !stage_status.is_success() {
            bail!(
                "stage rejected ({}): {}",
                stage_status.as_u16(),
                String::from_utf8_lossy(&stage_body)
            );
        }
        let staged: StageResponse =
            serde_json::from_slice(&stage_body).context("malformed stage response")?;
        if staged.output_sha256 != output_sha256 || staged.bytes != packed_bytes.len() {
            bail!("Worker stage acknowledgement digest mismatch");
        }

        if exit_after_stage {
            // Stop heartbeating and exit before D1 commit to simulate mid-flight compute loss.
            stop_hb.store(true, Ordering::Relaxed);
            return Ok(SessionExecutionReceipt {
                status: "staged_uncommitted_simulated_loss",
                run_id,
                part_id,
                attempt_id: claim.attempt.attempt_id,
                attempt_generation: claim.attempt.generation,
                lease_expires_at: claim.attempt.lease_expires_at,
                spec_sha256: claim.spec_sha256,
                input_sha256: actual_input_sha,
                output_sha256,
                packed_bytes: packed_bytes.len(),
                staged_r2_key: staged.staged_r2_key,
                verified_r2_key: None,
                receipt_id: None,
                run_status: None,
                elapsed_ms: started.elapsed().as_millis(),
                device: final_device,
            });
        }

        if hold_after_stage_seconds > 0 {
            // Pause heartbeating during hold window if testing live process/VM termination before commit.
            stop_hb.store(true, Ordering::Relaxed);
            tokio::time::sleep(Duration::from_secs(hold_after_stage_seconds)).await;
        }

        // 6. Commit verified result into D1 (with 1 automatic dropped-ack idempotent retry on transport timeout)
        let commit_url =
            format!("{base_url}/research/durable-runs/{run_id}/parts/{part_id}/commit");
        let commit_payload = serde_json::json!({
            "attempt_id": claim.attempt.attempt_id,
            "output_sha256": output_sha256,
            "staged_r2_key": staged.staged_r2_key,
            "runner_revision": runner_revision,
        });

        let mut last_err = None;
        let mut committed_opt: Option<CommitResponse> = None;
        for attempt_idx in 0..2 {
            match client
                .post(&commit_url)
                .header("Authorization", &auth_header)
                .json(&commit_payload)
                .send()
                .await
            {
                Ok(resp) => {
                    let status = resp.status();
                    let body = resp.bytes().await?;
                    if !status.is_success() {
                        bail!(
                            "commit rejected ({}): {}",
                            status.as_u16(),
                            String::from_utf8_lossy(&body)
                        );
                    }
                    let parsed: CommitResponse =
                        serde_json::from_slice(&body).context("malformed commit receipt")?;
                    committed_opt = Some(parsed);
                    break;
                }
                Err(err) if attempt_idx == 0 => {
                    last_err = Some(err);
                }
                Err(err) => {
                    return Err(err).context("commit failed after dropped-ack retry");
                }
            }
        }
        let committed = committed_opt
            .ok_or_else(|| anyhow!("commit did not produce receipt: {:?}", last_err))?;
        if committed.output_sha256 != output_sha256 {
            bail!("committed receipt digest disagrees with computed output_sha256");
        }

        Ok(SessionExecutionReceipt {
            status: "committed_and_verified",
            run_id,
            part_id,
            attempt_id: committed.attempt_id,
            attempt_generation: claim.attempt.generation,
            lease_expires_at: claim.attempt.lease_expires_at,
            spec_sha256: claim.spec_sha256,
            input_sha256: actual_input_sha,
            output_sha256,
            packed_bytes: packed_bytes.len(),
            staged_r2_key: staged.staged_r2_key,
            verified_r2_key: Some(committed.verified_r2_key),
            receipt_id: Some(committed.receipt_id),
            run_status: Some(committed.run_status),
            elapsed_ms: started.elapsed().as_millis(),
            device: final_device,
        })
    }
    .await;

    stop_hb.store(true, Ordering::Relaxed);
    hb_task.abort();
    result
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Commands::Probe { device } => {
            let info = probe_device(device)?;
            println!("{}", serde_json::to_string_pretty(&info)?);
            Ok(())
        }
        Commands::Run {
            worker_url,
            run_id,
            part_id,
            session_token_env,
            runner_revision,
            device,
            lease_seconds,
            max_runtime_seconds,
            hold_after_stage_seconds,
            exit_after_stage,
        } => {
            if max_runtime_seconds == 0 || max_runtime_seconds > MAX_ALLOWED_RUNTIME_SECONDS {
                bail!(
                    "max_runtime_seconds ({max_runtime_seconds}) must be within 1..={MAX_ALLOWED_RUNTIME_SECONDS} (15-minute ceiling)"
                );
            }
            let session_token = env::var(&session_token_env).with_context(|| {
                format!("missing short-lived session token in environment variable '{session_token_env}'")
            })?;
            if !session_token.trim().starts_with("lpsess_") {
                bail!("invalid session token format in '{session_token_env}'");
            }

            let rt = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .context("failed initializing Tokio runtime")?;

            let receipt = rt.block_on(async move {
                tokio::time::timeout(
                    Duration::from_secs(max_runtime_seconds),
                    execute_session_part(
                        worker_url,
                        run_id,
                        part_id,
                        session_token,
                        runner_revision,
                        device,
                        lease_seconds,
                        hold_after_stage_seconds,
                        exit_after_stage,
                    ),
                )
                .await
                .map_err(|_| anyhow!("session exceeded hard deadline of {max_runtime_seconds}s"))?
            })?;

            println!("{}", serde_json::to_string_pretty(&receipt)?);
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PINNED_SOURCE_SHA256: &str =
        "89f8483b44ee3d34fb1d0eecf53efc71ad9bceff766646ff8fa8ba68dfce953e";
    const EXPECTED_SHARD_A_SHA256: &str =
        "730b5bee4715394a98ac244e8a50e66abd06ff0dbeee7f4b76fe2087763bf2cf";
    const EXPECTED_SHARD_B_SHA256: &str =
        "eaad52b1253a65a5fceae73e9e926175f19cc0d37f5d055400ede2a9ec392e47";
    const EXPECTED_COMBINED_SHA256: &str =
        "61c30f7908af1404997063bf8bb7ef9e9b9c1f64bb76723da335d3f2a91e4fd7";

    fn fixture_path() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("glim-think/src/research/__tests__/fixtures/halides.315c17b4526d.csv")
    }

    #[test]
    fn cpu_halide_shards_match_pinned_19808_byte_answer_key() {
        let csv_bytes = fs::read(fixture_path()).expect("read pinned halides.csv");
        assert_eq!(sha256_hex(&csv_bytes), PINNED_SOURCE_SHA256);

        let rows = parse_halides_csv(&csv_bytes).expect("parse halides.csv");
        assert_eq!(rows.len(), 1238);

        let shard_a = compute_halide_shard_cpu(&rows[0..619]);
        let shard_b = compute_halide_shard_cpu(&rows[619..1238]);
        assert_eq!(shard_a.len(), 9904);
        assert_eq!(shard_b.len(), 9904);
        assert_eq!(sha256_hex(&shard_a), EXPECTED_SHARD_A_SHA256);
        assert_eq!(sha256_hex(&shard_b), EXPECTED_SHARD_B_SHA256);

        let mut combined = Vec::with_capacity(19808);
        combined.extend_from_slice(&shard_a);
        combined.extend_from_slice(&shard_b);
        assert_eq!(sha256_hex(&combined), EXPECTED_COMBINED_SHA256);
    }

    #[test]
    fn cuda_ptx_matches_answer_key_when_physical_gpu_is_present() {
        let Ok(probe) = probe_device(ExecutionDevice::Cuda) else {
            // CPU-only CI runners skip live GPU kernel launch while verifying probe fails closed.
            return;
        };
        assert!(probe.cuda_used);
        let csv_bytes = fs::read(fixture_path()).expect("read pinned halides.csv");
        let rows = parse_halides_csv(&csv_bytes).expect("parse halides.csv");

        let (cuda_a, prov_a) = compute_halide_shard_cuda(&rows[0..619]).expect("CUDA PTX shard A");
        let (cuda_b, prov_b) =
            compute_halide_shard_cuda(&rows[619..1238]).expect("CUDA PTX shard B");
        assert!(prov_a.cuda_used && prov_b.cuda_used);
        assert_eq!(sha256_hex(&cuda_a), EXPECTED_SHARD_A_SHA256);
        assert_eq!(sha256_hex(&cuda_b), EXPECTED_SHARD_B_SHA256);
    }
}
