//! Production zero-Python pull worker for the Lupine durable session control plane.
//!
//! Claims a single authorized experiment part from Cloudflare (`glim-think`),
//! maintains lease heartbeats, verifies pinned input SHA-256 digests, executes
//! the allowlisted calculation on CPU or physical NVIDIA CUDA GPU (via direct
//! `libcuda.so.1` Driver API + explicit IEEE-754 `.rn` PTX), stages and commits
//! content-addressed `<dff` artifacts, verifies the returned receipt, and exits.

#![forbid(unsafe_code)]
#![allow(unknown_lints, clippy::chunks_exact_to_as_chunks)]

use anyhow::{anyhow, bail, Context, Result};
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use clap::{Parser, Subcommand, ValueEnum};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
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
const RADIAL_SIM_BYTES_PER_ROW: usize = 32;
const MLIP_REFUSAL_BYTES_PER_ROW: usize = 32;
const ERROR_GEOMETRY_BYTES_PER_ROW: usize = 32;
const EV_PER_A3_TO_GPA: f64 = 160.2176634;

const ERROR_GEOMETRY_AUDIT_PTX_KERNEL: &str = r#".version 6.0
.target sm_60
.address_size 64

.visible .entry error_geometry_audit_v1(
    .param .u64 param_in,
    .param .u64 param_out,
    .param .u32 param_n
)
{
    .reg .pred %p<8>;
    .reg .b32  %r<6>;
    .reg .b64  %rd<8>;
    .reg .f32  %f<5>;
    .reg .f64  %fd<46>;

    ld.param.u64 %rd1, [param_in];
    ld.param.u64 %rd2, [param_out];
    ld.param.u32 %r1,  [param_n];

    mov.u32 %r2, %ctaid.x;
    mov.u32 %r3, %ntid.x;
    mov.u32 %r4, %tid.x;
    mad.lo.u32 %r2, %r2, %r3, %r4;

    setp.ge.u32 %p1, %r2, %r1;
    @%p1 bra DONE;

    cvta.to.global.u64 %rd3, %rd1;
    cvta.to.global.u64 %rd4, %rd2;

    mul.wide.u32 %rd5, %r2, 88;
    add.u64 %rd6, %rd3, %rd5;

    ld.global.f64 %fd1,  [%rd6];
    ld.global.f64 %fd2,  [%rd6+8];
    ld.global.f64 %fd3,  [%rd6+16];
    ld.global.f64 %fd4,  [%rd6+24];
    ld.global.f64 %fd5,  [%rd6+32];
    ld.global.f64 %fd6,  [%rd6+40];
    ld.global.f64 %fd7,  [%rd6+48];
    ld.global.f64 %fd8,  [%rd6+56];
    ld.global.f64 %fd9,  [%rd6+64];
    ld.global.f64 %fd10, [%rd6+72];
    ld.global.f64 %fd11, [%rd6+80];

    mul.rn.f64 %fd12, %fd3,  %fd3;
    mul.rn.f64 %fd12, %fd12, %fd3;
    mul.rn.f64 %fd13, %fd1,  %fd12;
    mul.rn.f64 %fd14, %fd2,  %fd2;
    mul.rn.f64 %fd14, %fd14, %fd2;
    mul.rn.f64 %fd14, %fd14, %fd12;
    mul.rn.f64 %fd15, %fd13, %fd4;
    mul.rn.f64 %fd16, %fd5,  %fd5;
    mul.rn.f64 %fd16, %fd14, %fd16;

    mul.rn.f64 %fd17, %fd10, 0d4000000000000000;
    add.rn.f64 %fd17, %fd9,  %fd17;
    div.rn.f64 %fd17, %fd17, 0d4008000000000000;
    sub.rn.f64 %fd18, %fd9,  %fd10;

    mul.rn.f64 %fd19, %fd7,  0d4000000000000000;
    add.rn.f64 %fd19, %fd6,  %fd19;
    div.rn.f64 %fd19, %fd19, 0d4008000000000000;
    sub.rn.f64 %fd20, %fd6,  %fd7;
    mul.rn.f64 %fd20, %fd20, 0d3FE0000000000000;

    mul.rn.f64 %fd21, %fd17, 0d4012000000000000;
    div.rn.f64 %fd21, %fd21, 0d406406F7193C1128;
    mul.rn.f64 %fd21, %fd21, %fd16;

    mul.rn.f64 %fd22, %fd18, 0d4008000000000000;
    div.rn.f64 %fd22, %fd22, 0d406406F7193C1128;
    mul.rn.f64 %fd22, %fd22, %fd16;

    mul.rn.f64 %fd23, %fd11, 0d4000000000000000;
    div.rn.f64 %fd23, %fd23, 0d406406F7193C1128;
    mul.rn.f64 %fd23, %fd23, %fd16;

    add.rn.f64 %fd21, %fd15, %fd21;
    add.rn.f64 %fd22, %fd15, %fd22;
    add.rn.f64 %fd23, %fd15, %fd23;

    mul.rn.f64 %fd24, %fd16, 0d4022000000000000;
    mul.rn.f64 %fd25, %fd16, 0d4018000000000000;
    mul.rn.f64 %fd26, %fd16, 0d4010000000000000;

    mul.rn.f64 %fd27, %fd15, 0d4000000000000000;
    sub.rn.f64 %fd28, %fd21, %fd27;
    add.rn.f64 %fd28, %fd28, %fd21;
    sub.rn.f64 %fd29, %fd22, %fd27;
    add.rn.f64 %fd29, %fd29, %fd22;
    sub.rn.f64 %fd30, %fd23, %fd27;
    add.rn.f64 %fd30, %fd30, %fd23;

    div.rn.f64 %fd28, %fd28, %fd24;
    mul.rn.f64 %fd28, %fd28, 0d406406F7193C1128;
    div.rn.f64 %fd29, %fd29, %fd25;
    mul.rn.f64 %fd29, %fd29, 0d406406F7193C1128;
    div.rn.f64 %fd30, %fd30, %fd26;
    mul.rn.f64 %fd30, %fd30, 0d406406F7193C1128;

    mul.rn.f64 %fd31, %fd28, 0d4008000000000000;
    mul.rn.f64 %fd32, %fd29, 0d4000000000000000;
    add.rn.f64 %fd32, %fd31, %fd32;
    div.rn.f64 %fd32, %fd32, 0d4008000000000000;
    sub.rn.f64 %fd33, %fd31, %fd29;
    div.rn.f64 %fd33, %fd33, 0d4008000000000000;
    mul.rn.f64 %fd34, %fd29, 0d3FE0000000000000;

    sub.rn.f64 %fd35, %fd32, %fd6;
    abs.f64    %fd35, %fd35;
    sub.rn.f64 %fd36, %fd33, %fd7;
    abs.f64    %fd36, %fd36;
    add.rn.f64 %fd35, %fd35, %fd36;
    sub.rn.f64 %fd36, %fd30, %fd8;
    abs.f64    %fd36, %fd36;
    add.rn.f64 %fd35, %fd35, %fd36;
    div.rn.f64 %fd35, %fd35, 0d4008000000000000;

    cvt.rn.f32.f64 %f1, %fd15;
    cvt.f64.f32    %fd36, %f1;
    cvt.rn.f32.f64 %f2, %fd21;
    cvt.f64.f32    %fd37, %f2;
    cvt.rn.f32.f64 %f3, %fd22;
    cvt.f64.f32    %fd38, %f3;
    cvt.rn.f32.f64 %f4, %fd23;
    cvt.f64.f32    %fd39, %f4;

    mul.rn.f64 %fd36, %fd36, 0d4000000000000000;
    sub.rn.f64 %fd40, %fd37, %fd36;
    add.rn.f64 %fd40, %fd40, %fd37;
    sub.rn.f64 %fd41, %fd38, %fd36;
    add.rn.f64 %fd41, %fd41, %fd38;
    sub.rn.f64 %fd42, %fd39, %fd36;
    add.rn.f64 %fd42, %fd42, %fd39;

    div.rn.f64 %fd40, %fd40, %fd24;
    mul.rn.f64 %fd40, %fd40, 0d406406F7193C1128;
    div.rn.f64 %fd41, %fd41, %fd25;
    mul.rn.f64 %fd41, %fd41, 0d406406F7193C1128;
    div.rn.f64 %fd42, %fd42, %fd26;
    mul.rn.f64 %fd42, %fd42, 0d406406F7193C1128;

    mul.rn.f64 %fd43, %fd40, 0d4008000000000000;
    mul.rn.f64 %fd44, %fd41, 0d4000000000000000;
    add.rn.f64 %fd44, %fd43, %fd44;
    div.rn.f64 %fd44, %fd44, 0d4008000000000000;
    sub.rn.f64 %fd45, %fd43, %fd41;
    div.rn.f64 %fd45, %fd45, 0d4008000000000000;

    sub.rn.f64 %fd43, %fd44, %fd32;
    abs.f64    %fd43, %fd43;
    sub.rn.f64 %fd44, %fd45, %fd33;
    abs.f64    %fd44, %fd44;
    sub.rn.f64 %fd45, %fd42, %fd30;
    abs.f64    %fd45, %fd45;

    setp.ge.f64 %p2, %fd43, %fd44;
    selp.f64    %fd36, %fd43, %fd44, %p2;
    setp.ge.f64 %p3, %fd36, %fd45;
    selp.f64    %fd36, %fd36, %fd45, %p3;

    setp.le.f64 %p4, %fd28, %fd34;
    selp.f64    %fd37, %fd28, %fd34, %p4;
    setp.le.f64 %p5, %fd37, %fd30;
    selp.f64    %fd37, %fd37, %fd30, %p5;

    sub.rn.f64 %fd40, %fd28, %fd19;
    mul.rn.f64 %fd40, %fd40, %fd40;
    sub.rn.f64 %fd41, %fd34, %fd20;
    mul.rn.f64 %fd41, %fd41, %fd41;
    add.rn.f64 %fd40, %fd40, %fd41;
    sub.rn.f64 %fd41, %fd30, %fd8;
    mul.rn.f64 %fd41, %fd41, %fd41;
    add.rn.f64 %fd40, %fd40, %fd41;
    sqrt.rn.f64 %fd40, %fd40;

    setp.gt.f64 %p6, %fd37, 0d0000000000000000;
    selp.f64    %fd38, %fd40, 0d0000000000000000, %p6;

    mul.wide.u32 %rd5, %r2, 32;
    add.u64 %rd7, %rd4, %rd5;
    st.global.f64 [%rd7],    %fd35;
    st.global.f64 [%rd7+8],  %fd36;
    st.global.f64 [%rd7+16], %fd37;
    st.global.f64 [%rd7+24], %fd38;

DONE:
    ret;
}
"#;
const PARTNER_MAX_SUMMARY_BYTES: usize = 262_144;
const MULTIPART_STAGE_THRESHOLD_BYTES: usize = 8 * 1024 * 1024;
const MULTIPART_CHUNK_BYTES: usize = 8 * 1024 * 1024;
const TRAJECTORY_MAX_PART_BYTES: u64 = 536_870_912;

const MLIP_REFUSAL_AUDIT_PTX_KERNEL: &str = r#".version 6.0
.target sm_60
.address_size 64

.visible .entry mlip_refusal_audit_v1(
    .param .u64 param_in,
    .param .u64 param_out,
    .param .u32 param_n
)
{
    .reg .pred %p<3>;
    .reg .b32  %r<6>;
    .reg .b64  %rd<8>;
    .reg .f32  %f<4>;
    .reg .f64  %fd<33>;

    ld.param.u64 %rd1, [param_in];
    ld.param.u64 %rd2, [param_out];
    ld.param.u32 %r1,  [param_n];

    mov.u32 %r2, %ctaid.x;
    mov.u32 %r3, %ntid.x;
    mov.u32 %r4, %tid.x;
    mad.lo.u32 %r2, %r2, %r3, %r4;

    setp.ge.u32 %p1, %r2, %r1;
    @%p1 bra DONE;

    cvta.to.global.u64 %rd3, %rd1;
    cvta.to.global.u64 %rd4, %rd2;

    mul.wide.u32 %rd5, %r2, 152;
    add.u64 %rd6, %rd3, %rd5;

    ld.global.f64 %fd1,  [%rd6];
    ld.global.f64 %fd2,  [%rd6+8];
    ld.global.f64 %fd3,  [%rd6+16];
    ld.global.f64 %fd4,  [%rd6+24];
    ld.global.f64 %fd5,  [%rd6+32];
    ld.global.f64 %fd6,  [%rd6+40];
    ld.global.f64 %fd7,  [%rd6+48];
    ld.global.f64 %fd8,  [%rd6+56];
    ld.global.f64 %fd9,  [%rd6+64];
    ld.global.f64 %fd10, [%rd6+72];
    ld.global.f64 %fd11, [%rd6+80];
    ld.global.f64 %fd12, [%rd6+88];
    ld.global.f64 %fd13, [%rd6+96];
    ld.global.f64 %fd14, [%rd6+104];
    ld.global.f64 %fd15, [%rd6+112];
    ld.global.f64 %fd16, [%rd6+120];
    ld.global.f64 %fd17, [%rd6+128];
    ld.global.f64 %fd18, [%rd6+136];
    ld.global.f64 %fd19, [%rd6+144];

    mul.rn.f64 %fd20, %fd1,  %fd2;
    add.rn.f64 %fd21, %fd20, %fd3;
    add.rn.f64 %fd22, %fd20, %fd4;
    sub.rn.f64 %fd23, %fd22, %fd21;
    mul.rn.f64 %fd24, %fd23, 0d408F400000000000;
    add.rn.f64 %fd24, %fd24, 0d0000000000000000;

    cvt.rn.f32.f64 %f1,   %fd21;
    cvt.rn.f32.f64 %f2,   %fd22;
    sub.rn.f32     %f3,   %f2, %f1;
    cvt.f64.f32    %fd25, %f3;
    mul.rn.f64     %fd25, %fd25, 0d408F400000000000;
    sub.rn.f64     %fd26, %fd25, %fd24;
    abs.f64        %fd26, %fd26;

    mul.rn.f64 %fd27, %fd9,  %fd5;
    mul.rn.f64 %fd28, %fd10, %fd6;
    add.rn.f64 %fd27, %fd27, %fd28;
    mul.rn.f64 %fd28, %fd11, %fd7;
    add.rn.f64 %fd27, %fd27, %fd28;
    mul.rn.f64 %fd28, %fd12, %fd8;
    add.rn.f64 %fd27, %fd27, %fd28;

    mul.rn.f64 %fd28, %fd13, %fd6;
    mul.rn.f64 %fd29, %fd14, %fd7;
    add.rn.f64 %fd28, %fd28, %fd29;
    mul.rn.f64 %fd29, %fd15, %fd8;
    add.rn.f64 %fd28, %fd28, %fd29;

    mul.rn.f64 %fd29, %fd16, %fd7;
    mul.rn.f64 %fd30, %fd17, %fd8;
    add.rn.f64 %fd29, %fd29, %fd30;

    mul.rn.f64 %fd30, %fd18, %fd8;

    mul.rn.f64 %fd27, %fd27, %fd27;
    mul.rn.f64 %fd28, %fd28, %fd28;
    add.rn.f64 %fd27, %fd27, %fd28;
    mul.rn.f64 %fd29, %fd29, %fd29;
    add.rn.f64 %fd27, %fd27, %fd29;
    mul.rn.f64 %fd30, %fd30, %fd30;
    add.rn.f64 %fd27, %fd27, %fd30;
    sqrt.rn.f64 %fd27, %fd27;

    setp.gt.f64 %p2, %fd27, %fd19;
    selp.f64 %fd31, 0d0000000000000000, %fd24, %p2;
    selp.f64 %fd32, 0d3FF0000000000000, 0d0000000000000000, %p2;

    mul.wide.u32 %rd5, %r2, 32;
    add.u64 %rd7, %rd4, %rd5;
    st.global.f64 [%rd7],    %fd31;
    st.global.f64 [%rd7+8],  %fd27;
    st.global.f64 [%rd7+16], %fd26;
    st.global.f64 [%rd7+24], %fd32;

DONE:
    ret;
}
"#;

const RADIAL_PAIR_PTX_KERNEL: &str = r#".version 6.0
.target sm_60
.address_size 64

.visible .entry radial_pair_dynamics_v1(
    .param .u64 param_in,
    .param .u64 param_out,
    .param .u32 param_n
)
{
    .reg .pred %p<3>;
    .reg .b32  %r<7>;
    .reg .b64  %rd<8>;
    .reg .f64  %fd<24>;

    ld.param.u64 %rd1, [param_in];
    ld.param.u64 %rd2, [param_out];
    ld.param.u32 %r1,  [param_n];

    mov.u32 %r2, %ctaid.x;
    mov.u32 %r3, %ntid.x;
    mov.u32 %r4, %tid.x;
    mad.lo.u32 %r2, %r2, %r3, %r4;

    setp.ge.u32 %p1, %r2, %r1;
    @%p1 bra DONE;

    cvta.to.global.u64 %rd3, %rd1;
    cvta.to.global.u64 %rd4, %rd2;

    mul.wide.u32 %rd5, %r2, 56;
    add.u64 %rd6, %rd3, %rd5;
    ld.global.f64 %fd1, [%rd6];
    ld.global.f64 %fd2, [%rd6+8];
    ld.global.f64 %fd3, [%rd6+16];
    ld.global.f64 %fd4, [%rd6+24];
    ld.global.f64 %fd5, [%rd6+32];
    ld.global.f64 %fd6, [%rd6+40];
    ld.global.u32 %r5,  [%rd6+48];

    mul.rn.f64 %fd7,  %fd5, 0d4010000000000000;
    mul.rn.f64 %fd8,  %fd5, 0d4038000000000000;
    mul.rn.f64 %fd9,  %fd4, 0d3FE0000000000000;
    mul.rn.f64 %fd10, %fd1, 0d3FE0000000000000;

    div.rn.f64 %fd13, %fd6, %fd2;
    mul.rn.f64 %fd14, %fd13, %fd13;
    mul.rn.f64 %fd15, %fd14, %fd14;
    mul.rn.f64 %fd16, %fd15, %fd14;
    mul.rn.f64 %fd17, %fd16, %fd16;
    sub.rn.f64 %fd18, %fd17, %fd16;
    mul.rn.f64 %fd19, %fd7, %fd18;
    mul.rn.f64 %fd20, %fd17, 0d4000000000000000;
    sub.rn.f64 %fd21, %fd20, %fd16;
    mul.rn.f64 %fd22, %fd8, %fd21;
    div.rn.f64 %fd23, %fd22, %fd2;
    div.rn.f64 %fd12, %fd23, %fd1;

    mul.rn.f64 %fd20, %fd3, %fd3;
    mul.rn.f64 %fd21, %fd10, %fd20;
    add.rn.f64 %fd11, %fd19, %fd21;

    mov.u32 %r6, 0;
LOOP_TOP:
    setp.ge.u32 %p2, %r6, %r5;
    @%p2 bra LOOP_END;

    mul.rn.f64 %fd13, %fd9, %fd12;
    add.rn.f64 %fd14, %fd3, %fd13;
    mul.rn.f64 %fd15, %fd4, %fd14;
    add.rn.f64 %fd2,  %fd2, %fd15;

    div.rn.f64 %fd16, %fd6, %fd2;
    mul.rn.f64 %fd17, %fd16, %fd16;
    mul.rn.f64 %fd18, %fd17, %fd17;
    mul.rn.f64 %fd19, %fd18, %fd17;
    mul.rn.f64 %fd20, %fd19, %fd19;
    mul.rn.f64 %fd21, %fd20, 0d4000000000000000;
    sub.rn.f64 %fd22, %fd21, %fd19;
    mul.rn.f64 %fd23, %fd8, %fd22;
    div.rn.f64 %fd23, %fd23, %fd2;
    div.rn.f64 %fd12, %fd23, %fd1;

    mul.rn.f64 %fd13, %fd9, %fd12;
    add.rn.f64 %fd3,  %fd14, %fd13;

    add.u32 %r6, %r6, 1;
    bra LOOP_TOP;

LOOP_END:
    div.rn.f64 %fd13, %fd6, %fd2;
    mul.rn.f64 %fd14, %fd13, %fd13;
    mul.rn.f64 %fd15, %fd14, %fd14;
    mul.rn.f64 %fd16, %fd15, %fd14;
    mul.rn.f64 %fd17, %fd16, %fd16;
    sub.rn.f64 %fd18, %fd17, %fd16;
    mul.rn.f64 %fd19, %fd7, %fd18;
    mul.rn.f64 %fd20, %fd3, %fd3;
    mul.rn.f64 %fd21, %fd10, %fd20;
    add.rn.f64 %fd22, %fd19, %fd21;
    sub.rn.f64 %fd23, %fd22, %fd11;

    mul.wide.u32 %rd5, %r2, 32;
    add.u64 %rd7, %rd4, %rd5;
    st.global.f64 [%rd7],    %fd2;
    st.global.f64 [%rd7+8],  %fd3;
    st.global.f64 [%rd7+16], %fd11;
    st.global.f64 [%rd7+24], %fd23;

DONE:
    ret;
}
"#;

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
    int generic_single_buf = 0;
    const char* ptx_path = NULL;
    const char* kernel_name = "halide_rounding_audit_v1";
    const char* in_path = NULL;
    const char* out_path = NULL;
    uint32_t n_rows = 0;
    size_t in_row_bytes = 0;
    size_t out_row_bytes = 0;

    if (!probe_only) {
        if (argc == 5) {
            ptx_path = argv[1];
            in_path = argv[2];
            out_path = argv[3];
            n_rows = (uint32_t)strtoul(argv[4], NULL, 10);
        } else if (argc == 8) {
            generic_single_buf = 1;
            ptx_path = argv[1];
            kernel_name = argv[2];
            in_path = argv[3];
            out_path = argv[4];
            n_rows = (uint32_t)strtoul(argv[5], NULL, 10);
            in_row_bytes = (size_t)strtoull(argv[6], NULL, 10);
            out_row_bytes = (size_t)strtoull(argv[7], NULL, 10);
        } else {
            fprintf(stderr, "usage: helper --probe | helper <ptx> <in.bin> <out.bin> <n_rows> | helper <ptx> <kernel> <in.bin> <out.bin> <n_rows> <in_row_bytes> <out_row_bytes>\n");
            return 2;
        }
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

        CUcontext ctx = NULL;
        rc = p_cuCtxCreate(&ctx, 0, dev);
        if (rc != 0) die("cuCtxCreate", rc);

        CUmodule mod = NULL;
        rc = p_cuModuleLoadData(&mod, ptx_buf);
        if (rc != 0) die("cuModuleLoadData", rc);

        CUfunction fn = NULL;
        rc = p_cuModuleGetFunction(&fn, mod, kernel_name);
        if (rc != 0) die("cuModuleGetFunction", rc);

        unsigned int block_x = 128;
        unsigned int grid_x = (n_rows + block_x - 1) / block_x;

        if (!generic_single_buf) {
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

            FILE* fp_out = fopen(out_path, "wb");
            if (!fp_out) die("fopen_out", -1);
            if (fwrite(h_out, 1, out_bytes, fp_out) != out_bytes) die("fwrite_out", -1);
            fclose(fp_out);

            free(h_base);
            free(h_frame);
            free(h_out);
        } else {
            size_t in_bytes = (size_t)n_rows * in_row_bytes;
            size_t out_bytes = (size_t)n_rows * out_row_bytes;
            unsigned char* h_in = (unsigned char*)malloc(in_bytes);
            unsigned char* h_out = (unsigned char*)malloc(out_bytes);
            if (!h_in || !h_out) die("malloc_host", -1);

            FILE* fp_in = fopen(in_path, "rb");
            if (!fp_in) die("fopen_in", -1);
            if (fread(h_in, 1, in_bytes, fp_in) != in_bytes) die("fread_in", -1);
            fclose(fp_in);

            CUdeviceptr d_in = 0, d_out = 0;
            rc = p_cuMemAlloc(&d_in, in_bytes);
            if (rc != 0) die("cuMemAlloc_in", rc);
            rc = p_cuMemAlloc(&d_out, out_bytes);
            if (rc != 0) die("cuMemAlloc_out", rc);

            rc = p_cuMemcpyHtoD(d_in, h_in, in_bytes);
            if (rc != 0) die("cuMemcpyHtoD_in", rc);

            void* args[3] = { &d_in, &d_out, &n_rows };
            uint64_t t0 = monotonic_us();
            rc = p_cuLaunchKernel(fn, grid_x, 1, 1, block_x, 1, 1, 0, NULL, args, NULL);
            if (rc != 0) die("cuLaunchKernel", rc);
            rc = p_cuCtxSynchronize();
            if (rc != 0) die("cuCtxSynchronize", rc);
            kernel_us = monotonic_us() - t0;

            rc = p_cuMemcpyDtoH(h_out, d_out, out_bytes);
            if (rc != 0) die("cuMemcpyDtoH_out", rc);

            p_cuMemFree(d_in);
            p_cuMemFree(d_out);

            FILE* fp_out = fopen(out_path, "wb");
            if (!fp_out) die("fopen_out", -1);
            if (fwrite(h_out, 1, out_bytes, fp_out) != out_bytes) die("fwrite_out", -1);
            fclose(fp_out);

            free(h_in);
            free(h_out);
        }

        p_cuModuleUnload(mod);
        p_cuCtxDestroy(ctx);
        free(ptx_buf);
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
        /// Local on-site private partner data file for `partner-summary-evaluation@v1` (never uploaded).
        #[arg(long)]
        on_site_data: Option<PathBuf>,
    },
    /// Poll tenant-scoped claimable durable runs over outbound HTTPS and execute shards automatically (ideal for Colab A100/H100/L4 GPU sessions).
    Daemon {
        /// Base URL of the Cloudflare Worker.
        #[arg(long)]
        worker_url: String,
        /// Environment variable containing the tenant bearer token (`lptenant_...`).
        #[arg(long, default_value = "LUPINE_TENANT_TOKEN")]
        tenant_token_env: String,
        /// Execution device (`cpu` or `cuda`). `--device cuda` fails closed without a physical NVIDIA GPU.
        #[arg(long, value_enum, default_value_t = ExecutionDevice::Cuda)]
        device: ExecutionDevice,
        /// Poll interval in milliseconds while waiting for claimable shards.
        #[arg(long, default_value_t = 1500)]
        poll_ms: u64,
        /// Requested part lease duration in seconds.
        #[arg(long, default_value_t = 120)]
        lease_seconds: u64,
        /// Exit cleanly after this many idle seconds without claimable work (capped at 3600s).
        #[arg(long, default_value_t = 600)]
        idle_exit_seconds: u64,
        /// Optional maximum number of shards to execute before exiting (0 = unlimited until idle timeout).
        #[arg(long, default_value_t = 0)]
        max_parts: usize,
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

#[derive(Debug, Clone)]
pub struct RadialSimCsvRow {
    pub config_id: String,
    pub mass_ev_fs2_per_ang2: f64,
    pub r0_angstrom: f64,
    pub v0_angstrom_per_fs: f64,
    pub dt_fs: f64,
    pub steps: u32,
    pub epsilon_ev: f64,
    pub sigma_angstrom: f64,
}

#[derive(Debug, Clone)]
pub struct MlipRefusalCsvRow {
    pub structure_id: String,
    pub family: String,
    pub n_atoms: u32,
    pub bulk_per_atom_ev: f64,
    pub min_local_ev: f64,
    pub saddle_local_ev: f64,
    pub d0: f64,
    pub d1: f64,
    pub d2: f64,
    pub d3: f64,
    pub w00: f64,
    pub w01: f64,
    pub w02: f64,
    pub w03: f64,
    pub w11: f64,
    pub w12: f64,
    pub w13: f64,
    pub w22: f64,
    pub w23: f64,
    pub w33: f64,
    pub tau_shifted: f64,
}

#[derive(Debug, Clone)]
pub struct ErrorGeometryCsvRow {
    pub cell_id: String,
    pub element: String,
    pub atoms_per_conv: f64,
    pub a0_angstrom: f64,
    pub supercell_k: u32,
    pub coh_ev_per_atom: f64,
    pub strain_delta: f64,
    pub ref_c11_gpa: f64,
    pub ref_c12_gpa: f64,
    pub ref_c44_gpa: f64,
    pub pred_c11_gpa: f64,
    pub pred_c12_gpa: f64,
    pub pred_c44_gpa: f64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PartnerEvalManifestRecord {
    pub record_id: String,
    pub domain: String,
    pub parent_family_id: String,
    pub raw_coordinates_sha256: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PartnerEvalManifest {
    pub schema: String,
    pub study_id: String,
    pub policy_id: String,
    pub act_threshold: f64,
    pub abstain_threshold: f64,
    pub records: Vec<PartnerEvalManifestRecord>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PartnerOnSitePrivateRecord {
    pub record_id: String,
    pub coordinates_xyz: String,
    pub adviser_score: f64,
    pub baseline_loss: f64,
    pub intervened_loss: f64,
    pub is_ambiguous: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PartnerOnSitePrivateFile {
    pub schema: String,
    pub study_id: String,
    pub records: Vec<PartnerOnSitePrivateRecord>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PartnerSummaryCounts {
    pub keep_baseline: usize,
    pub intervene: usize,
    pub abstain: usize,
    pub harmful_interventions: usize,
    pub ambiguous_resolved_or_abstained: usize,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PartnerSummaryMetrics {
    pub baseline_total_loss: f64,
    pub policy_total_loss: f64,
    pub mean_baseline_loss: f64,
    pub mean_policy_loss: f64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PartnerPartSummary {
    pub schema: String,
    pub part_id: String,
    pub start_row: usize,
    pub end_row: usize,
    pub evaluated_records: usize,
    pub raw_coordinates_retained_on_site: bool,
    pub verified_coordinates_commitment_sha256: String,
    pub counts: PartnerSummaryCounts,
    pub metrics: PartnerSummaryMetrics,
}

fn default_halide_task_id() -> String {
    "halide-rounding-audit@v1".to_string()
}

#[derive(Debug, Deserialize)]
struct ClaimResponse {
    attempt: ClaimAttemptInfo,
    part: ClaimPartInfo,
    spec_sha256: String,
    #[serde(default = "default_halide_task_id")]
    task_id: String,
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

#[derive(Debug, Deserialize)]
struct MultipartStartResponse {
    upload_id: String,
    staged_r2_key: String,
    chunk_size_bytes: usize,
}

#[derive(Debug, Deserialize)]
struct MultipartChunkResponse {
    part_number: usize,
    etag: String,
}

#[derive(Debug, Deserialize)]
struct TrajectoryArchiveArtifact {
    artifact_id: String,
    expected_bytes: u64,
    expected_sha256: String,
}

#[derive(Debug, Deserialize)]
struct TrajectoryArchiveManifest {
    schema: String,
    artifacts: Vec<TrajectoryArchiveArtifact>,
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

pub fn parse_radial_sim_csv(bytes: &[u8]) -> Result<Vec<RadialSimCsvRow>> {
    let text = std::str::from_utf8(bytes).context("simulation CSV is not valid UTF-8")?;
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let header_line = lines
        .next()
        .ok_or_else(|| anyhow!("simulation CSV is empty"))?;
    let headers: Vec<&str> = header_line.split(',').map(|s| s.trim()).collect();

    let col_idx = |name: &str| -> Result<usize> {
        headers
            .iter()
            .position(|&h| h == name)
            .ok_or_else(|| anyhow!("missing '{name}' column in simulation CSV"))
    };

    let i_id = col_idx("config_id")?;
    let i_mass = col_idx("mass_ev_fs2_per_ang2")?;
    let i_r0 = col_idx("r0_angstrom")?;
    let i_v0 = col_idx("v0_angstrom_per_fs")?;
    let i_dt = col_idx("dt_fs")?;
    let i_steps = col_idx("steps")?;
    let i_eps = col_idx("epsilon_ev")?;
    let i_sig = col_idx("sigma_angstrom")?;
    let max_idx = *[i_id, i_mass, i_r0, i_v0, i_dt, i_steps, i_eps, i_sig]
        .iter()
        .max()
        .unwrap();

    let mut rows = Vec::new();
    for (line_idx, line) in lines.enumerate() {
        let cols: Vec<&str> = line.split(',').map(|s| s.trim()).collect();
        if cols.len() <= max_idx {
            bail!("malformed simulation CSV row at data line {}", line_idx + 1);
        }
        let config_id = cols[i_id].to_string();
        let mass: f64 = cols[i_mass].parse()?;
        let r0: f64 = cols[i_r0].parse()?;
        let v0: f64 = cols[i_v0].parse()?;
        let dt: f64 = cols[i_dt].parse()?;
        let steps: u32 = cols[i_steps].parse()?;
        let eps: f64 = cols[i_eps].parse()?;
        let sig: f64 = cols[i_sig].parse()?;
        if config_id.is_empty()
            || !mass.is_finite()
            || mass <= 0.0
            || !r0.is_finite()
            || r0 <= 0.0
            || !v0.is_finite()
            || !dt.is_finite()
            || dt <= 0.0
            || steps == 0
            || steps > 100_000
            || !eps.is_finite()
            || eps <= 0.0
            || !sig.is_finite()
            || sig <= 0.0
        {
            bail!(
                "invalid physical simulation parameters at data line {}",
                line_idx + 1
            );
        }
        rows.push(RadialSimCsvRow {
            config_id,
            mass_ev_fs2_per_ang2: mass,
            r0_angstrom: r0,
            v0_angstrom_per_fs: v0,
            dt_fs: dt,
            steps,
            epsilon_ev: eps,
            sigma_angstrom: sig,
        });
    }
    Ok(rows)
}

/// Pure-Rust IEEE-754 binary64 Velocity-Verlet LJ 12-6 radial trajectory integrator.
/// Uses the exact non-FMA operation order matched in `RADIAL_PAIR_PTX_KERNEL` (`.rn.f64`).
/// Packs little-endian `<dddd` (32 bytes/row: `final_r`, `final_v`, `initial_energy`, `energy_drift`).
pub fn compute_radial_sim_shard_cpu(rows: &[RadialSimCsvRow]) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(rows.len() * RADIAL_SIM_BYTES_PER_ROW);
    for row in rows {
        let mass = row.mass_ev_fs2_per_ang2;
        let mut r = row.r0_angstrom;
        let mut v = row.v0_angstrom_per_fs;
        let dt = row.dt_fs;
        let eps = row.epsilon_ev;
        let sig = row.sigma_angstrom;

        let four_eps = eps * 4.0_f64;
        let twentyfour_eps = eps * 24.0_f64;
        let half_dt = dt * 0.5_f64;
        let half_mass = mass * 0.5_f64;

        let u0 = sig / r;
        let u2_0 = u0 * u0;
        let u4_0 = u2_0 * u2_0;
        let u6_0 = u4_0 * u2_0;
        let u12_0 = u6_0 * u6_0;
        let pot0 = four_eps * (u12_0 - u6_0);
        let force0 = (twentyfour_eps * ((u12_0 * 2.0_f64) - u6_0)) / r;
        let mut acc = force0 / mass;
        let e0 = pot0 + (half_mass * (v * v));

        for _ in 0..row.steps {
            let v_half = v + (half_dt * acc);
            r += dt * v_half;
            if !r.is_finite() || r <= 0.0 {
                bail!(
                    "non-positive radial separation encountered for '{}'",
                    row.config_id
                );
            }
            let u = sig / r;
            let u2 = u * u;
            let u4 = u2 * u2;
            let u6 = u4 * u2;
            let u12 = u6 * u6;
            let force = (twentyfour_eps * ((u12 * 2.0_f64) - u6)) / r;
            acc = force / mass;
            v = v_half + (half_dt * acc);
        }

        let uf = sig / r;
        let u2_f = uf * uf;
        let u4_f = u2_f * u2_f;
        let u6_f = u4_f * u2_f;
        let u12_f = u6_f * u6_f;
        let pot_f = four_eps * (u12_f - u6_f);
        let e_f = pot_f + (half_mass * (v * v));
        let drift = e_f - e0;

        if !r.is_finite() || !v.is_finite() || !e0.is_finite() || !drift.is_finite() {
            bail!("non-finite trajectory output for '{}'", row.config_id);
        }

        out.extend_from_slice(&r.to_le_bytes());
        out.extend_from_slice(&v.to_le_bytes());
        out.extend_from_slice(&e0.to_le_bytes());
        out.extend_from_slice(&drift.to_le_bytes());
    }
    Ok(out)
}

pub fn parse_mlip_refusal_csv(bytes: &[u8]) -> Result<Vec<MlipRefusalCsvRow>> {
    let text = std::str::from_utf8(bytes).context("MLIP refusal CSV is not valid UTF-8")?;
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let header_line = lines
        .next()
        .ok_or_else(|| anyhow!("MLIP refusal CSV is empty"))?;
    let headers: Vec<&str> = header_line.split(',').map(|s| s.trim()).collect();

    let col_idx = |name: &str| -> Result<usize> {
        headers
            .iter()
            .position(|&h| h == name)
            .ok_or_else(|| anyhow!("missing '{name}' column in MLIP refusal CSV"))
    };

    let i_id = col_idx("structure_id")?;
    let i_fam = col_idx("family")?;
    let i_n = col_idx("n_atoms")?;
    let i_bulk = col_idx("bulk_per_atom_ev")?;
    let i_min = col_idx("min_local_ev")?;
    let i_sad = col_idx("saddle_local_ev")?;
    let i_d0 = col_idx("d0")?;
    let i_d1 = col_idx("d1")?;
    let i_d2 = col_idx("d2")?;
    let i_d3 = col_idx("d3")?;
    let i_w00 = col_idx("w00")?;
    let i_w01 = col_idx("w01")?;
    let i_w02 = col_idx("w02")?;
    let i_w03 = col_idx("w03")?;
    let i_w11 = col_idx("w11")?;
    let i_w12 = col_idx("w12")?;
    let i_w13 = col_idx("w13")?;
    let i_w22 = col_idx("w22")?;
    let i_w23 = col_idx("w23")?;
    let i_w33 = col_idx("w33")?;
    let i_tau = col_idx("tau_shifted")?;

    let all_indices = [
        i_id, i_fam, i_n, i_bulk, i_min, i_sad, i_d0, i_d1, i_d2, i_d3, i_w00, i_w01, i_w02, i_w03,
        i_w11, i_w12, i_w13, i_w22, i_w23, i_w33, i_tau,
    ];
    let max_idx = *all_indices.iter().max().unwrap();

    let mut rows = Vec::new();
    for (line_idx, line) in lines.enumerate() {
        let cols: Vec<&str> = line.split(',').map(|s| s.trim()).collect();
        if cols.len() <= max_idx {
            bail!(
                "malformed MLIP refusal CSV row at data line {}",
                line_idx + 1
            );
        }
        let structure_id = cols[i_id].to_string();
        let family = cols[i_fam].to_string();
        let n_atoms: u32 = cols[i_n].parse()?;
        let bulk: f64 = cols[i_bulk].parse()?;
        let min_loc: f64 = cols[i_min].parse()?;
        let sad_loc: f64 = cols[i_sad].parse()?;
        let d0: f64 = cols[i_d0].parse()?;
        let d1: f64 = cols[i_d1].parse()?;
        let d2: f64 = cols[i_d2].parse()?;
        let d3: f64 = cols[i_d3].parse()?;
        let w00: f64 = cols[i_w00].parse()?;
        let w01: f64 = cols[i_w01].parse()?;
        let w02: f64 = cols[i_w02].parse()?;
        let w03: f64 = cols[i_w03].parse()?;
        let w11: f64 = cols[i_w11].parse()?;
        let w12: f64 = cols[i_w12].parse()?;
        let w13: f64 = cols[i_w13].parse()?;
        let w22: f64 = cols[i_w22].parse()?;
        let w23: f64 = cols[i_w23].parse()?;
        let w33: f64 = cols[i_w33].parse()?;
        let tau: f64 = cols[i_tau].parse()?;

        let floats = [
            bulk, min_loc, sad_loc, d0, d1, d2, d3, w00, w01, w02, w03, w11, w12, w13, w22, w23,
            w33, tau,
        ];
        if structure_id.is_empty()
            || family.is_empty()
            || n_atoms == 0
            || n_atoms > 1_000_000
            || floats.iter().any(|v| !v.is_finite())
            || w00 <= 0.0
            || w11 <= 0.0
            || w22 <= 0.0
            || w33 <= 0.0
            || tau <= 0.0
        {
            bail!(
                "invalid physical or whitening parameters at MLIP refusal data line {}",
                line_idx + 1
            );
        }
        rows.push(MlipRefusalCsvRow {
            structure_id,
            family,
            n_atoms,
            bulk_per_atom_ev: bulk,
            min_local_ev: min_loc,
            saddle_local_ev: sad_loc,
            d0,
            d1,
            d2,
            d3,
            w00,
            w01,
            w02,
            w03,
            w11,
            w12,
            w13,
            w22,
            w23,
            w33,
            tau_shifted: tau,
        });
    }
    if rows.is_empty() {
        bail!("MLIP refusal CSV contains zero data rows");
    }
    Ok(rows)
}

/// Pure-Rust IEEE-754 binary64/binary32 supercell barrier + prewhitened Mahalanobis
/// causal refusal evaluator matching `MLIP_REFUSAL_AUDIT_PTX_KERNEL` bit-for-bit.
pub fn compute_mlip_refusal_shard_cpu(rows: &[MlipRefusalCsvRow]) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(rows.len() * MLIP_REFUSAL_BYTES_PER_ROW);
    for row in rows {
        let e_bulk = (row.n_atoms as f64) * row.bulk_per_atom_ev;
        let e_min_tot = e_bulk + row.min_local_ev;
        let e_saddle_tot = e_bulk + row.saddle_local_ev;
        let barrier_fp64_ev = e_saddle_tot - e_min_tot;
        let barrier_fp64_mev = (barrier_fp64_ev * 1000.0_f64) + 0.0_f64;

        let e_min_f32 = e_min_tot as f32;
        let e_saddle_f32 = e_saddle_tot as f32;
        let barrier_fp32_ev = (e_saddle_f32 - e_min_f32) as f64;
        let barrier_fp32_mev = barrier_fp32_ev * 1000.0_f64;
        let fp32_readout_error_mev = (barrier_fp32_mev - barrier_fp64_mev).abs();

        let z0 =
            (((row.w00 * row.d0) + (row.w01 * row.d1)) + (row.w02 * row.d2)) + (row.w03 * row.d3);
        let z1 = ((row.w11 * row.d1) + (row.w12 * row.d2)) + (row.w13 * row.d3);
        let z2 = (row.w22 * row.d2) + (row.w23 * row.d3);
        let z3 = row.w33 * row.d3;
        let norm_sq = (((z0 * z0) + (z1 * z1)) + (z2 * z2)) + (z3 * z3);
        let mahalanobis_d = norm_sq.sqrt();

        let is_refused = mahalanobis_d > row.tau_shifted;
        let certified_barrier_mev = if is_refused {
            0.0_f64
        } else {
            barrier_fp64_mev
        };
        let refused_flag = if is_refused { 1.0_f64 } else { 0.0_f64 };

        if !certified_barrier_mev.is_finite()
            || !mahalanobis_d.is_finite()
            || !fp32_readout_error_mev.is_finite()
        {
            bail!("non-finite MLIP refusal output for '{}'", row.structure_id);
        }

        out.extend_from_slice(&certified_barrier_mev.to_le_bytes());
        out.extend_from_slice(&mahalanobis_d.to_le_bytes());
        out.extend_from_slice(&fp32_readout_error_mev.to_le_bytes());
        out.extend_from_slice(&refused_flag.to_le_bytes());
    }
    Ok(out)
}

pub fn parse_error_geometry_csv(bytes: &[u8]) -> Result<Vec<ErrorGeometryCsvRow>> {
    let text = std::str::from_utf8(bytes).context("Error geometry CSV is not valid UTF-8")?;
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let header_line = lines
        .next()
        .ok_or_else(|| anyhow!("Error geometry CSV is empty"))?;
    let headers: Vec<&str> = header_line.split(',').map(|s| s.trim()).collect();

    let col_idx = |name: &str| -> Result<usize> {
        headers
            .iter()
            .position(|&h| h == name)
            .ok_or_else(|| anyhow!("missing '{name}' column in Error geometry CSV"))
    };

    let i_id = col_idx("cell_id")?;
    let i_el = col_idx("element")?;
    let i_st = col_idx("structure")?;
    let i_mod = col_idx("model_id")?;
    let i_a0 = col_idx("a0_angstrom")?;
    let i_k = col_idx("supercell_k")?;
    let i_coh = col_idx("coh_ev_per_atom")?;
    let i_del = col_idx("strain_delta")?;
    let i_r11 = col_idx("ref_c11_gpa")?;
    let i_r12 = col_idx("ref_c12_gpa")?;
    let i_r44 = col_idx("ref_c44_gpa")?;
    let i_p11 = col_idx("pred_c11_gpa")?;
    let i_p12 = col_idx("pred_c12_gpa")?;
    let i_p44 = col_idx("pred_c44_gpa")?;

    let all_idx = [
        i_id, i_el, i_st, i_mod, i_a0, i_k, i_coh, i_del, i_r11, i_r12, i_r44, i_p11, i_p12, i_p44,
    ];
    let max_idx = *all_idx.iter().max().unwrap();

    let mut rows = Vec::new();
    for (line_idx, line) in lines.enumerate() {
        let cols: Vec<&str> = line.split(',').map(|s| s.trim()).collect();
        if cols.len() <= max_idx {
            bail!(
                "malformed Error geometry CSV row at data line {}",
                line_idx + 1
            );
        }
        let cell_id = cols[i_id].to_string();
        let element = cols[i_el].to_string();
        let struct_lc = cols[i_st].to_ascii_lowercase();
        let model_id = cols[i_mod];
        let atoms_per_conv = match struct_lc.as_str() {
            "fcc" => 4.0_f64,
            "bcc" => 2.0_f64,
            _ => bail!(
                "unsupported crystal structure '{}' at Error geometry data line {}",
                cols[i_st],
                line_idx + 1
            ),
        };
        let a0: f64 = cols[i_a0].parse()?;
        let supercell_k: u32 = cols[i_k].parse()?;
        let coh: f64 = cols[i_coh].parse()?;
        let delta: f64 = cols[i_del].parse()?;
        let r11: f64 = cols[i_r11].parse()?;
        let r12: f64 = cols[i_r12].parse()?;
        let r44: f64 = cols[i_r44].parse()?;
        let p11: f64 = cols[i_p11].parse()?;
        let p12: f64 = cols[i_p12].parse()?;
        let p44: f64 = cols[i_p44].parse()?;

        let floats = [a0, coh, delta, r11, r12, r44, p11, p12, p44];
        if cell_id.is_empty()
            || element.is_empty()
            || model_id.is_empty()
            || supercell_k == 0
            || supercell_k > 64
            || floats.iter().any(|v| !v.is_finite())
            || a0 <= 0.0
            || delta <= 0.0
            || delta > 0.1
            || r11 <= 0.0
            || r44 <= 0.0
        {
            bail!(
                "invalid physical parameters at Error geometry data line {}",
                line_idx + 1
            );
        }
        rows.push(ErrorGeometryCsvRow {
            cell_id,
            element,
            atoms_per_conv,
            a0_angstrom: a0,
            supercell_k,
            coh_ev_per_atom: coh,
            strain_delta: delta,
            ref_c11_gpa: r11,
            ref_c12_gpa: r12,
            ref_c44_gpa: r44,
            pred_c11_gpa: p11,
            pred_c12_gpa: p12,
            pred_c44_gpa: p44,
        });
    }
    if rows.is_empty() {
        bail!("Error geometry CSV contains zero data rows");
    }
    Ok(rows)
}

/// Pure-Rust IEEE-754 binary64/binary32 Voigt finite-strain T4 corruption + Born-cone
/// zero-leakage gate evaluator matching `ERROR_GEOMETRY_AUDIT_PTX_KERNEL` bit-for-bit.
pub fn compute_error_geometry_shard_cpu(rows: &[ErrorGeometryCsvRow]) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(rows.len() * ERROR_GEOMETRY_BYTES_PER_ROW);
    for row in rows {
        let k = row.supercell_k as f64;
        let k2 = k * k;
        let k3 = k2 * k;
        let n_atoms = row.atoms_per_conv * k3;
        let a2 = row.a0_angstrom * row.a0_angstrom;
        let a3 = a2 * row.a0_angstrom;
        let v0 = a3 * k3;
        let e0 = n_atoms * row.coh_ev_per_atom;
        let d2 = row.strain_delta * row.strain_delta;
        let v0_d2 = v0 * d2;

        let k_pred = (row.pred_c11_gpa + (row.pred_c12_gpa * 2.0_f64)) / 3.0_f64;
        let td_pred = row.pred_c11_gpa - row.pred_c12_gpa;
        let k_ref = (row.ref_c11_gpa + (row.ref_c12_gpa * 2.0_f64)) / 3.0_f64;
        let cp_ref = (row.ref_c11_gpa - row.ref_c12_gpa) * 0.5_f64;

        let de_iso = ((k_pred * 4.5_f64) / EV_PER_A3_TO_GPA) * v0_d2;
        let de_vc = ((td_pred * 3.0_f64) / EV_PER_A3_TO_GPA) * v0_d2;
        let de_sh = ((row.pred_c44_gpa * 2.0_f64) / EV_PER_A3_TO_GPA) * v0_d2;

        let e_iso = e0 + de_iso;
        let e_vc = e0 + de_vc;
        let e_sh = e0 + de_sh;

        let den_9 = v0_d2 * 9.0_f64;
        let den_6 = v0_d2 * 6.0_f64;
        let den_4 = v0_d2 * 4.0_f64;

        let two_e0 = e0 * 2.0_f64;
        let num_iso_64 = (e_iso - two_e0) + e_iso;
        let num_vc_64 = (e_vc - two_e0) + e_vc;
        let num_sh_64 = (e_sh - two_e0) + e_sh;

        let k_64 = (num_iso_64 / den_9) * EV_PER_A3_TO_GPA;
        let td_64 = (num_vc_64 / den_6) * EV_PER_A3_TO_GPA;
        let c44_64 = (num_sh_64 / den_4) * EV_PER_A3_TO_GPA;
        let three_k_64 = k_64 * 3.0_f64;
        let two_td_64 = td_64 * 2.0_f64;
        let c11_64 = (three_k_64 + two_td_64) / 3.0_f64;
        let c12_64 = (three_k_64 - td_64) / 3.0_f64;
        let cp_64 = td_64 * 0.5_f64;

        let out0 = (((c11_64 - row.ref_c11_gpa).abs() + (c12_64 - row.ref_c12_gpa).abs())
            + (c44_64 - row.ref_c44_gpa).abs())
            / 3.0_f64;

        let e0_q = (e0 as f32) as f64;
        let e_iso_q = (e_iso as f32) as f64;
        let e_vc_q = (e_vc as f32) as f64;
        let e_sh_q = (e_sh as f32) as f64;
        let two_e0_q = e0_q * 2.0_f64;
        let num_iso_32 = (e_iso_q - two_e0_q) + e_iso_q;
        let num_vc_32 = (e_vc_q - two_e0_q) + e_vc_q;
        let num_sh_32 = (e_sh_q - two_e0_q) + e_sh_q;
        let k_32 = (num_iso_32 / den_9) * EV_PER_A3_TO_GPA;
        let td_32 = (num_vc_32 / den_6) * EV_PER_A3_TO_GPA;
        let c44_32 = (num_sh_32 / den_4) * EV_PER_A3_TO_GPA;
        let three_k_32 = k_32 * 3.0_f64;
        let two_td_32 = td_32 * 2.0_f64;
        let c11_32 = (three_k_32 + two_td_32) / 3.0_f64;
        let c12_32 = (three_k_32 - td_32) / 3.0_f64;

        let d11 = (c11_32 - c11_64).abs();
        let d12 = (c12_32 - c12_64).abs();
        let d44 = (c44_32 - c44_64).abs();
        let m1 = if d11 >= d12 { d11 } else { d12 };
        let out1 = if m1 >= d44 { m1 } else { d44 };

        let min_k_cp = if k_64 <= cp_64 { k_64 } else { cp_64 };
        let out2 = if min_k_cp <= c44_64 { min_k_cp } else { c44_64 };

        let dk = k_64 - k_ref;
        let dcp = cp_64 - cp_ref;
        let dc44 = c44_64 - row.ref_c44_gpa;
        let sq_sum = ((dk * dk) + (dcp * dcp)) + (dc44 * dc44);
        let raw_norm = sq_sum.sqrt();
        let out3 = if out2 > 0.0_f64 { raw_norm } else { 0.0_f64 };

        if !out0.is_finite() || !out1.is_finite() || !out2.is_finite() || !out3.is_finite() {
            bail!("non-finite Error geometry output for '{}'", row.cell_id);
        }

        out.extend_from_slice(&out0.to_le_bytes());
        out.extend_from_slice(&out1.to_le_bytes());
        out.extend_from_slice(&out2.to_le_bytes());
        out.extend_from_slice(&out3.to_le_bytes());
    }
    Ok(out)
}

pub fn assert_no_raw_coordinates_in_json(value: &serde_json::Value, path: &str) -> Result<()> {
    const FORBIDDEN: &[&str] = &[
        "positions",
        "coords",
        "coordinates",
        "coordinates_xyz",
        "xyz",
        "atomic_positions",
        "cartesian",
        "frac_coords",
        "fractional_coordinates",
        "lattice",
        "cell",
        "cell_vectors",
        "species",
        "atomic_numbers",
        "trajectory",
        "poscar",
        "cif",
    ];
    match value {
        serde_json::Value::Null | serde_json::Value::Bool(_) | serde_json::Value::Number(_) => {
            Ok(())
        }
        serde_json::Value::String(s) => {
            for line in s.lines() {
                let tokens: Vec<&str> = line.split_whitespace().collect();
                if tokens.len() == 4 {
                    let elem = tokens[0];
                    let is_elem = !elem.is_empty()
                        && elem.len() <= 2
                        && elem.as_bytes()[0].is_ascii_uppercase()
                        && elem.bytes().skip(1).all(|b| b.is_ascii_lowercase());
                    if is_elem
                        && tokens[1].parse::<f64>().is_ok()
                        && tokens[2].parse::<f64>().is_ok()
                        && tokens[3].parse::<f64>().is_ok()
                    {
                        bail!("raw XYZ atomic coordinate line prohibited at '{path}'");
                    }
                }
            }
            Ok(())
        }
        serde_json::Value::Array(items) => {
            if !items.is_empty()
                && items.iter().all(|it| {
                    it.as_array().is_some_and(|arr| {
                        arr.len() == 3 && arr.iter().all(|c| c.as_f64().is_some())
                    })
                })
            {
                bail!("raw 3D coordinate matrix prohibited at '{path}'");
            }
            for (idx, item) in items.iter().enumerate() {
                assert_no_raw_coordinates_in_json(item, &format!("{path}[{idx}]"))?;
            }
            Ok(())
        }
        serde_json::Value::Object(map) => {
            for (k, v) in map {
                let norm = k.trim().to_ascii_lowercase().replace('-', "_");
                if FORBIDDEN.contains(&norm.as_str()) {
                    bail!("prohibited raw-coordinate key '{k}' at '{path}'");
                }
                assert_no_raw_coordinates_in_json(v, &format!("{path}.{k}"))?;
            }
            Ok(())
        }
    }
}

/// Evaluate `partner-summary-evaluation@v1` locally against private on-site coordinates.
/// Verifies every structure's SHA-256 against the public manifest commitment without ever
/// including raw coordinates in the outgoing summary bytes.
pub fn compute_partner_summary_cpu(
    manifest_bytes: &[u8],
    part_id: &str,
    start_row: usize,
    end_row: usize,
    on_site_path: &Path,
) -> Result<Vec<u8>> {
    let manifest_val: serde_json::Value =
        serde_json::from_slice(manifest_bytes).context("invalid partner manifest JSON")?;
    assert_no_raw_coordinates_in_json(&manifest_val, "$")?;
    let manifest: PartnerEvalManifest =
        serde_json::from_value(manifest_val).context("malformed partner manifest schema")?;
    if manifest.schema != "dev.lupine.partner-eval-manifest/v1" {
        bail!("unexpected partner manifest schema '{}'", manifest.schema);
    }
    if start_row >= end_row || end_row > manifest.records.len() {
        bail!(
            "part row slice [{}..{}) out of bounds for {} partner manifest records",
            start_row,
            end_row,
            manifest.records.len()
        );
    }

    let private_raw = fs::read(on_site_path).with_context(|| {
        format!(
            "failed reading local on-site private data '{}'",
            on_site_path.display()
        )
    })?;
    let private_file: PartnerOnSitePrivateFile =
        serde_json::from_slice(&private_raw).context("malformed on-site private JSON file")?;
    if private_file.schema != "dev.lupine.partner-onsite-private/v1" {
        bail!(
            "unexpected on-site private data schema '{}'",
            private_file.schema
        );
    }
    if private_file.study_id != manifest.study_id {
        bail!(
            "on-site study_id '{}' disagrees with manifest study_id '{}'",
            private_file.study_id,
            manifest.study_id
        );
    }

    let mut private_by_id: HashMap<&str, &PartnerOnSitePrivateRecord> = HashMap::new();
    let mut seen = HashSet::new();
    for rec in &private_file.records {
        if !seen.insert(rec.record_id.as_str()) {
            bail!("duplicate record_id '{}' in on-site data", rec.record_id);
        }
        private_by_id.insert(rec.record_id.as_str(), rec);
    }

    let mut keep_baseline = 0_usize;
    let mut intervene = 0_usize;
    let mut abstain = 0_usize;
    let mut harmful_interventions = 0_usize;
    let mut ambiguous_resolved_or_abstained = 0_usize;
    let mut baseline_total_loss = 0.0_f64;
    let mut policy_total_loss = 0.0_f64;
    let mut verified_shas = Vec::with_capacity(end_row - start_row);

    for manifest_rec in &manifest.records[start_row..end_row] {
        let local_rec = private_by_id
            .get(manifest_rec.record_id.as_str())
            .copied()
            .ok_or_else(|| {
                anyhow!(
                    "on-site data missing pre-committed record '{}'",
                    manifest_rec.record_id
                )
            })?;
        let actual_coord_sha = sha256_hex(local_rec.coordinates_xyz.as_bytes());
        if actual_coord_sha != manifest_rec.raw_coordinates_sha256 {
            bail!(
                "on-site coordinate SHA-256 mismatch for '{}': expected {}, got {}",
                manifest_rec.record_id,
                manifest_rec.raw_coordinates_sha256,
                actual_coord_sha
            );
        }
        if !local_rec.adviser_score.is_finite()
            || !local_rec.baseline_loss.is_finite()
            || local_rec.baseline_loss < 0.0
            || !local_rec.intervened_loss.is_finite()
            || local_rec.intervened_loss < 0.0
        {
            bail!(
                "non-finite or negative loss in on-site record '{}'",
                local_rec.record_id
            );
        }

        verified_shas.push(actual_coord_sha);
        baseline_total_loss += local_rec.baseline_loss;

        if local_rec.adviser_score >= manifest.abstain_threshold {
            abstain += 1;
            if local_rec.is_ambiguous {
                ambiguous_resolved_or_abstained += 1;
            }
        } else if local_rec.adviser_score >= manifest.act_threshold {
            intervene += 1;
            policy_total_loss += local_rec.intervened_loss;
            if local_rec.intervened_loss > local_rec.baseline_loss + 1e-12 {
                harmful_interventions += 1;
            }
            if local_rec.is_ambiguous && local_rec.intervened_loss <= local_rec.baseline_loss {
                ambiguous_resolved_or_abstained += 1;
            }
        } else {
            keep_baseline += 1;
            policy_total_loss += local_rec.baseline_loss;
        }
    }

    let n = end_row - start_row;
    let commitment = sha256_hex(verified_shas.join("\n").as_bytes());
    let summary = PartnerPartSummary {
        schema: "dev.lupine.partner-part-summary/v1".to_string(),
        part_id: part_id.to_string(),
        start_row,
        end_row,
        evaluated_records: n,
        raw_coordinates_retained_on_site: true,
        verified_coordinates_commitment_sha256: commitment,
        counts: PartnerSummaryCounts {
            keep_baseline,
            intervene,
            abstain,
            harmful_interventions,
            ambiguous_resolved_or_abstained,
        },
        metrics: PartnerSummaryMetrics {
            baseline_total_loss,
            policy_total_loss,
            mean_baseline_loss: baseline_total_loss / (n as f64),
            mean_policy_loss: policy_total_loss / (n as f64),
        },
    };

    let summary_val = serde_json::to_value(&summary)?;
    assert_no_raw_coordinates_in_json(&summary_val, "$")?;
    let mut out = serde_json::to_vec(&summary)?;
    out.push(b'\n');
    Ok(out)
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

pub fn compute_radial_sim_shard_cuda(
    rows: &[RadialSimCsvRow],
) -> Result<(Vec<u8>, DeviceProvenance)> {
    if rows.is_empty() {
        bail!("cannot execute CUDA simulation shard on empty row slice");
    }
    let root = cuda_scratch_root();
    let helper = ensure_cuda_helper_binary(&root)?;
    let run_tag = format!("{}-{}", std::process::id(), uuid::Uuid::new_v4());
    let job_dir = root.join(format!("job-sim-{run_tag}"));
    fs::create_dir_all(&job_dir)?;

    struct CleanupDir(PathBuf);
    impl Drop for CleanupDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let _guard = CleanupDir(job_dir.clone());

    let ptx_path = job_dir.join("radial_pair_dynamics_v1.ptx");
    let in_path = job_dir.join("inputs.sim56.bin");
    let out_path = job_dir.join("outputs.dddd.bin");

    fs::write(&ptx_path, RADIAL_PAIR_PTX_KERNEL.as_bytes())?;

    let mut input_blob = Vec::with_capacity(rows.len() * 56);
    for r in rows {
        input_blob.extend_from_slice(&r.mass_ev_fs2_per_ang2.to_le_bytes());
        input_blob.extend_from_slice(&r.r0_angstrom.to_le_bytes());
        input_blob.extend_from_slice(&r.v0_angstrom_per_fs.to_le_bytes());
        input_blob.extend_from_slice(&r.dt_fs.to_le_bytes());
        input_blob.extend_from_slice(&r.epsilon_ev.to_le_bytes());
        input_blob.extend_from_slice(&r.sigma_angstrom.to_le_bytes());
        input_blob.extend_from_slice(&r.steps.to_le_bytes());
        input_blob.extend_from_slice(&0_u32.to_le_bytes());
    }
    fs::write(&in_path, &input_blob)?;

    let output = Command::new(&helper)
        .arg(&ptx_path)
        .arg("radial_pair_dynamics_v1")
        .arg(&in_path)
        .arg(&out_path)
        .arg(rows.len().to_string())
        .arg("56")
        .arg("32")
        .output()
        .context("failed launching CUDA Driver PTX radial simulation kernel")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("CUDA PTX simulation execution failed: {}", stderr.trim());
    }

    let meta: CudaHelperMeta = serde_json::from_slice(&output.stdout)
        .context("malformed JSON telemetry from CUDA PTX simulation execution")?;
    if !meta.cuda_used || meta.gpu_name.trim().is_empty() {
        bail!("CUDA PTX runner returned without confirming physical GPU execution");
    }

    let packed = fs::read(&out_path).context("missing CUDA PTX simulation output file")?;
    let expected_len = rows.len() * RADIAL_SIM_BYTES_PER_ROW;
    if packed.len() != expected_len {
        bail!(
            "CUDA PTX simulation output byte count mismatch: expected {expected_len}, got {}",
            packed.len()
        );
    }

    for (idx, chunk) in packed.chunks_exact(RADIAL_SIM_BYTES_PER_ROW).enumerate() {
        let r = f64::from_le_bytes(chunk[0..8].try_into().unwrap());
        let v = f64::from_le_bytes(chunk[8..16].try_into().unwrap());
        let e0 = f64::from_le_bytes(chunk[16..24].try_into().unwrap());
        let drift = f64::from_le_bytes(chunk[24..32].try_into().unwrap());
        if !r.is_finite() || r <= 0.0 || !v.is_finite() || !e0.is_finite() || !drift.is_finite() {
            bail!("non-finite or non-positive radial trajectory detected in CUDA PTX row {idx}");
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
        ptx_sha256: Some(sha256_hex(RADIAL_PAIR_PTX_KERNEL.as_bytes())),
        kernel_elapsed_us: Some(meta.kernel_elapsed_us),
        dtype_assertions: vec![
            "ieee754-binary64-ptx-add.rn.f64",
            "ieee754-binary64-ptx-sub.rn.f64",
            "ieee754-binary64-ptx-mul.rn.f64",
            "ieee754-binary64-ptx-div.rn.f64",
        ],
    };

    Ok((packed, provenance))
}

pub fn compute_mlip_refusal_shard_cuda(
    rows: &[MlipRefusalCsvRow],
) -> Result<(Vec<u8>, DeviceProvenance)> {
    if rows.is_empty() {
        bail!("cannot execute CUDA MLIP refusal shard on empty row slice");
    }
    let root = cuda_scratch_root();
    let helper = ensure_cuda_helper_binary(&root)?;
    let run_tag = format!("{}-{}", std::process::id(), uuid::Uuid::new_v4());
    let job_dir = root.join(format!("job-mlip-refusal-{run_tag}"));
    fs::create_dir_all(&job_dir)?;

    struct CleanupDir(PathBuf);
    impl Drop for CleanupDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let _guard = CleanupDir(job_dir.clone());

    let ptx_path = job_dir.join("mlip_refusal_audit_v1.ptx");
    let in_path = job_dir.join("inputs.mlip152.bin");
    let out_path = job_dir.join("outputs.dddd.bin");

    fs::write(&ptx_path, MLIP_REFUSAL_AUDIT_PTX_KERNEL.as_bytes())?;

    let mut input_blob = Vec::with_capacity(rows.len() * 152);
    for r in rows {
        input_blob.extend_from_slice(&(r.n_atoms as f64).to_le_bytes());
        input_blob.extend_from_slice(&r.bulk_per_atom_ev.to_le_bytes());
        input_blob.extend_from_slice(&r.min_local_ev.to_le_bytes());
        input_blob.extend_from_slice(&r.saddle_local_ev.to_le_bytes());
        input_blob.extend_from_slice(&r.d0.to_le_bytes());
        input_blob.extend_from_slice(&r.d1.to_le_bytes());
        input_blob.extend_from_slice(&r.d2.to_le_bytes());
        input_blob.extend_from_slice(&r.d3.to_le_bytes());
        input_blob.extend_from_slice(&r.w00.to_le_bytes());
        input_blob.extend_from_slice(&r.w01.to_le_bytes());
        input_blob.extend_from_slice(&r.w02.to_le_bytes());
        input_blob.extend_from_slice(&r.w03.to_le_bytes());
        input_blob.extend_from_slice(&r.w11.to_le_bytes());
        input_blob.extend_from_slice(&r.w12.to_le_bytes());
        input_blob.extend_from_slice(&r.w13.to_le_bytes());
        input_blob.extend_from_slice(&r.w22.to_le_bytes());
        input_blob.extend_from_slice(&r.w23.to_le_bytes());
        input_blob.extend_from_slice(&r.w33.to_le_bytes());
        input_blob.extend_from_slice(&r.tau_shifted.to_le_bytes());
    }
    fs::write(&in_path, &input_blob)?;

    let output = Command::new(&helper)
        .arg(&ptx_path)
        .arg("mlip_refusal_audit_v1")
        .arg(&in_path)
        .arg(&out_path)
        .arg(rows.len().to_string())
        .arg("152")
        .arg("32")
        .output()
        .context("failed launching CUDA Driver PTX MLIP refusal kernel")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("CUDA PTX MLIP refusal execution failed: {}", stderr.trim());
    }

    let meta: CudaHelperMeta = serde_json::from_slice(&output.stdout)
        .context("malformed JSON telemetry from CUDA PTX MLIP refusal execution")?;
    if !meta.cuda_used || meta.gpu_name.trim().is_empty() {
        bail!("CUDA PTX runner returned without confirming physical GPU execution");
    }

    let packed = fs::read(&out_path).context("missing CUDA PTX MLIP refusal output file")?;
    let expected_len = rows.len() * MLIP_REFUSAL_BYTES_PER_ROW;
    if packed.len() != expected_len {
        bail!(
            "CUDA PTX MLIP refusal output byte count mismatch: expected {expected_len}, got {}",
            packed.len()
        );
    }

    for (idx, chunk) in packed.chunks_exact(MLIP_REFUSAL_BYTES_PER_ROW).enumerate() {
        let cert_bar = f64::from_le_bytes(chunk[0..8].try_into().unwrap());
        let maha_d = f64::from_le_bytes(chunk[8..16].try_into().unwrap());
        let fp32_err = f64::from_le_bytes(chunk[16..24].try_into().unwrap());
        let ref_flag = f64::from_le_bytes(chunk[24..32].try_into().unwrap());
        if !cert_bar.is_finite()
            || !maha_d.is_finite()
            || maha_d < 0.0
            || !fp32_err.is_finite()
            || fp32_err < 0.0
            || (ref_flag != 0.0 && ref_flag != 1.0)
            || (ref_flag == 1.0 && cert_bar.to_bits() != 0)
        {
            bail!("invalid or leaked MLIP refusal value detected in CUDA PTX row {idx}");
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
        ptx_sha256: Some(sha256_hex(MLIP_REFUSAL_AUDIT_PTX_KERNEL.as_bytes())),
        kernel_elapsed_us: Some(meta.kernel_elapsed_us),
        dtype_assertions: vec![
            "ieee754-binary64-ptx-add.rn.f64",
            "ieee754-binary64-ptx-sub.rn.f64",
            "ieee754-binary64-ptx-mul.rn.f64",
            "ieee754-binary64-ptx-sqrt.rn.f64",
            "ieee754-binary32-ptx-cvt.rn.f32.f64",
            "ieee754-binary64-ptx-selp.f64-zero-leak",
        ],
    };

    Ok((packed, provenance))
}

pub fn compute_error_geometry_shard_cuda(
    rows: &[ErrorGeometryCsvRow],
) -> Result<(Vec<u8>, DeviceProvenance)> {
    if rows.is_empty() {
        bail!("cannot execute CUDA Error geometry shard on empty row slice");
    }
    let root = cuda_scratch_root();
    let helper = ensure_cuda_helper_binary(&root)?;
    let run_tag = format!("{}-{}", std::process::id(), uuid::Uuid::new_v4());
    let job_dir = root.join(format!("job-error-geom-{run_tag}"));
    fs::create_dir_all(&job_dir)?;

    struct CleanupDir(PathBuf);
    impl Drop for CleanupDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let _guard = CleanupDir(job_dir.clone());

    let ptx_path = job_dir.join("error_geometry_audit_v1.ptx");
    let in_path = job_dir.join("inputs.errgeom88.bin");
    let out_path = job_dir.join("outputs.dddd.bin");

    fs::write(&ptx_path, ERROR_GEOMETRY_AUDIT_PTX_KERNEL.as_bytes())?;

    let mut input_blob = Vec::with_capacity(rows.len() * 88);
    for r in rows {
        input_blob.extend_from_slice(&r.atoms_per_conv.to_le_bytes());
        input_blob.extend_from_slice(&r.a0_angstrom.to_le_bytes());
        input_blob.extend_from_slice(&(r.supercell_k as f64).to_le_bytes());
        input_blob.extend_from_slice(&r.coh_ev_per_atom.to_le_bytes());
        input_blob.extend_from_slice(&r.strain_delta.to_le_bytes());
        input_blob.extend_from_slice(&r.ref_c11_gpa.to_le_bytes());
        input_blob.extend_from_slice(&r.ref_c12_gpa.to_le_bytes());
        input_blob.extend_from_slice(&r.ref_c44_gpa.to_le_bytes());
        input_blob.extend_from_slice(&r.pred_c11_gpa.to_le_bytes());
        input_blob.extend_from_slice(&r.pred_c12_gpa.to_le_bytes());
        input_blob.extend_from_slice(&r.pred_c44_gpa.to_le_bytes());
    }
    fs::write(&in_path, &input_blob)?;

    let output = Command::new(&helper)
        .arg(&ptx_path)
        .arg("error_geometry_audit_v1")
        .arg(&in_path)
        .arg(&out_path)
        .arg(rows.len().to_string())
        .arg("88")
        .arg("32")
        .output()
        .context("failed launching CUDA Driver PTX Error geometry kernel")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!(
            "CUDA PTX Error geometry execution failed: {}",
            stderr.trim()
        );
    }

    let meta: CudaHelperMeta = serde_json::from_slice(&output.stdout)
        .context("malformed JSON telemetry from CUDA PTX Error geometry execution")?;
    if !meta.cuda_used || meta.gpu_name.trim().is_empty() {
        bail!("CUDA PTX runner returned without confirming physical GPU execution");
    }

    let packed = fs::read(&out_path).context("missing CUDA PTX Error geometry output file")?;
    let expected_len = rows.len() * ERROR_GEOMETRY_BYTES_PER_ROW;
    if packed.len() != expected_len {
        bail!(
            "CUDA PTX Error geometry output byte count mismatch: expected {expected_len}, got {}",
            packed.len()
        );
    }

    for (idx, chunk) in packed
        .chunks_exact(ERROR_GEOMETRY_BYTES_PER_ROW)
        .enumerate()
    {
        let fp64_mae = f64::from_le_bytes(chunk[0..8].try_into().unwrap());
        let fp32_t4 = f64::from_le_bytes(chunk[8..16].try_into().unwrap());
        let born_min = f64::from_le_bytes(chunk[16..24].try_into().unwrap());
        let gated_norm = f64::from_le_bytes(chunk[24..32].try_into().unwrap());
        if !fp64_mae.is_finite()
            || fp64_mae < 0.0
            || !fp32_t4.is_finite()
            || fp32_t4 < 0.0
            || !born_min.is_finite()
            || !gated_norm.is_finite()
            || gated_norm < 0.0
            || (born_min <= 0.0 && gated_norm.to_bits() != 0)
        {
            bail!("invalid or leaked Born-cone value detected in CUDA PTX row {idx}");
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
        ptx_sha256: Some(sha256_hex(ERROR_GEOMETRY_AUDIT_PTX_KERNEL.as_bytes())),
        kernel_elapsed_us: Some(meta.kernel_elapsed_us),
        dtype_assertions: vec![
            "ieee754-binary64-ptx-add.rn.f64",
            "ieee754-binary64-ptx-sub.rn.f64",
            "ieee754-binary64-ptx-mul.rn.f64",
            "ieee754-binary64-ptx-div.rn.f64",
            "ieee754-binary64-ptx-sqrt.rn.f64",
            "ieee754-binary32-ptx-cvt.rn.f32.f64",
            "ieee754-binary64-ptx-selp.f64-born-zero-leak",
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
    on_site_data: Option<PathBuf>,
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

        // 4. Dispatch allowlisted task on verified target device
        let (packed_bytes, final_device) = match claim.task_id.as_str() {
            "halide-rounding-audit@v1" => {
                let all_rows = parse_halides_csv(&raw_csv)?;
                if claim.part.end_row > all_rows.len() || claim.part.start_row >= claim.part.end_row
                {
                    bail!(
                        "part row slice [{}..{}) out of bounds for {} CSV rows",
                        claim.part.start_row,
                        claim.part.end_row,
                        all_rows.len()
                    );
                }
                let slice = &all_rows[claim.part.start_row..claim.part.end_row];
                let res = match device {
                    ExecutionDevice::Cpu => (compute_halide_shard_cpu(slice), initial_probe),
                    ExecutionDevice::Cuda => compute_halide_shard_cuda(slice)?,
                };
                if res.0.len() != claim.part.expected_bytes {
                    bail!(
                        "computed shard byte count {} disagrees with part expected_bytes {}",
                        res.0.len(),
                        claim.part.expected_bytes
                    );
                }
                res
            }
            "bounded-simulation-batch@v1" => {
                let all_rows = parse_radial_sim_csv(&raw_csv)?;
                if claim.part.end_row > all_rows.len() || claim.part.start_row >= claim.part.end_row
                {
                    bail!(
                        "part row slice [{}..{}) out of bounds for {} simulation rows",
                        claim.part.start_row,
                        claim.part.end_row,
                        all_rows.len()
                    );
                }
                let slice = &all_rows[claim.part.start_row..claim.part.end_row];
                let res = match device {
                    ExecutionDevice::Cpu => (compute_radial_sim_shard_cpu(slice)?, initial_probe),
                    ExecutionDevice::Cuda => compute_radial_sim_shard_cuda(slice)?,
                };
                if res.0.len() != claim.part.expected_bytes {
                    bail!(
                        "computed simulation shard byte count {} disagrees with part expected_bytes {}",
                        res.0.len(),
                        claim.part.expected_bytes
                    );
                }
                res
            }
            "mlip-refusal-audit@v1" => {
                let all_rows = parse_mlip_refusal_csv(&raw_csv)?;
                if claim.part.end_row > all_rows.len() || claim.part.start_row >= claim.part.end_row
                {
                    bail!(
                        "part row slice [{}..{}) out of bounds for {} MLIP refusal rows",
                        claim.part.start_row,
                        claim.part.end_row,
                        all_rows.len()
                    );
                }
                let slice = &all_rows[claim.part.start_row..claim.part.end_row];
                let res = match device {
                    ExecutionDevice::Cpu => (compute_mlip_refusal_shard_cpu(slice)?, initial_probe),
                    ExecutionDevice::Cuda => compute_mlip_refusal_shard_cuda(slice)?,
                };
                if res.0.len() != claim.part.expected_bytes {
                    bail!(
                        "computed MLIP refusal shard byte count {} disagrees with part expected_bytes {}",
                        res.0.len(),
                        claim.part.expected_bytes
                    );
                }
                res
            }
            "error-geometry-audit@v1" => {
                let all_rows = parse_error_geometry_csv(&raw_csv)?;
                if claim.part.end_row > all_rows.len() || claim.part.start_row >= claim.part.end_row
                {
                    bail!(
                        "part row slice [{}..{}) out of bounds for {} Error geometry rows",
                        claim.part.start_row,
                        claim.part.end_row,
                        all_rows.len()
                    );
                }
                let slice = &all_rows[claim.part.start_row..claim.part.end_row];
                let res = match device {
                    ExecutionDevice::Cpu => {
                        (compute_error_geometry_shard_cpu(slice)?, initial_probe)
                    }
                    ExecutionDevice::Cuda => compute_error_geometry_shard_cuda(slice)?,
                };
                if res.0.len() != claim.part.expected_bytes {
                    bail!(
                        "computed Error geometry shard byte count {} disagrees with part expected_bytes {}",
                        res.0.len(),
                        claim.part.expected_bytes
                    );
                }
                res
            }
            "partner-summary-evaluation@v1" => {
                if device != ExecutionDevice::Cpu {
                    bail!("partner-summary-evaluation@v1 requires --device cpu on-site execution");
                }
                let local_path = on_site_data.as_deref().ok_or_else(|| {
                    anyhow!(
                        "--on-site-data <LOCAL_PATH> is required for partner-summary-evaluation@v1"
                    )
                })?;
                let summary_bytes = compute_partner_summary_cpu(
                    &raw_csv,
                    &claim.part.part_id,
                    claim.part.start_row,
                    claim.part.end_row,
                    local_path,
                )?;
                if summary_bytes.is_empty() || summary_bytes.len() > PARTNER_MAX_SUMMARY_BYTES {
                    bail!(
                        "partner summary byte length {} outside allowed 1..={PARTNER_MAX_SUMMARY_BYTES}",
                        summary_bytes.len()
                    );
                }
                (summary_bytes, initial_probe)
            }
            "trajectory-archive-stage@v1" => {
                let manifest: TrajectoryArchiveManifest = serde_json::from_slice(&raw_csv)
                    .context("invalid trajectory-archive-stage@v1 manifest JSON")?;
                if manifest.schema != "dev.lupine.trajectory-stage-manifest/v1" {
                    bail!("unexpected trajectory manifest schema '{}'", manifest.schema);
                }
                if claim.part.end_row - claim.part.start_row != 1
                    || claim.part.start_row >= manifest.artifacts.len()
                {
                    bail!(
                        "trajectory part slice [{}..{}) must select 1 artifact in 0..{}",
                        claim.part.start_row,
                        claim.part.end_row,
                        manifest.artifacts.len()
                    );
                }
                let spec = &manifest.artifacts[claim.part.start_row];
                if spec.expected_bytes == 0 || spec.expected_bytes > TRAJECTORY_MAX_PART_BYTES {
                    bail!("trajectory expected_bytes out of bounds");
                }
                let local_root = on_site_data.as_deref().ok_or_else(|| {
                    anyhow!("--on-site-data <FILE_OR_DIR> is required for trajectory-archive-stage@v1")
                })?;
                let file_path = if local_root.is_dir() {
                    let candidate = local_root.join(format!("{}.bin", spec.artifact_id));
                    if candidate.is_file() {
                        candidate
                    } else {
                        local_root.join(&spec.artifact_id)
                    }
                } else {
                    local_root.to_path_buf()
                };
                let bytes = fs::read(&file_path).with_context(|| {
                    format!(
                        "failed reading local trajectory artifact '{}'",
                        file_path.display()
                    )
                })?;
                if bytes.len() as u64 != spec.expected_bytes {
                    bail!(
                        "local trajectory '{}' byte length {} disagrees with manifest expected_bytes {}",
                        spec.artifact_id,
                        bytes.len(),
                        spec.expected_bytes
                    );
                }
                let actual_sha = sha256_hex(&bytes);
                if actual_sha != spec.expected_sha256 {
                    bail!(
                        "local trajectory '{}' SHA-256 {} disagrees with manifest expected_sha256 {}",
                        spec.artifact_id,
                        actual_sha,
                        spec.expected_sha256
                    );
                }
                (bytes, initial_probe)
            }
            other => bail!("unsupported durable task_id '{other}'"),
        };
        let output_sha256 = sha256_hex(&packed_bytes);

        // 5. Stage content-addressed bytes to R2 (single-shot <= 8 MiB; attempt-scoped R2 multipart > 8 MiB)
        let staged: StageResponse = if packed_bytes.len() <= MULTIPART_STAGE_THRESHOLD_BYTES {
            let stage_url =
                format!("{base_url}/research/durable-runs/{run_id}/parts/{part_id}/stage");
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
            serde_json::from_slice(&stage_body).context("malformed stage response")?
        } else {
            let start_url = format!(
                "{base_url}/research/durable-runs/{run_id}/parts/{part_id}/stage/multipart/start"
            );
            let start_resp = client
                .post(&start_url)
                .header("Authorization", &auth_header)
                .json(&serde_json::json!({
                    "attempt_id": claim.attempt.attempt_id,
                    "output_sha256": output_sha256,
                    "total_bytes": packed_bytes.len(),
                    "chunk_size_bytes": MULTIPART_CHUNK_BYTES,
                    "runner_revision": runner_revision,
                }))
                .send()
                .await
                .context("multipart start failed")?;
            let start_status = start_resp.status();
            let start_body = start_resp.bytes().await?;
            if !start_status.is_success() {
                bail!(
                    "multipart start rejected ({}): {}",
                    start_status.as_u16(),
                    String::from_utf8_lossy(&start_body)
                );
            }
            let mp_start: MultipartStartResponse = serde_json::from_slice(&start_body)
                .context("malformed multipart start response")?;
            let chunk_sz = mp_start.chunk_size_bytes.max(5 * 1024 * 1024);
            let mut completed_parts = Vec::new();
            for (idx, chunk) in packed_bytes.chunks(chunk_sz).enumerate() {
                let part_num = idx + 1;
                let chunk_url = format!(
                    "{base_url}/research/durable-runs/{run_id}/parts/{part_id}/stage/multipart/chunk?attempt_id={}&upload_id={}&part_number={part_num}&output_sha256={}&runner_revision={}",
                    urlencoding::encode(&claim.attempt.attempt_id),
                    urlencoding::encode(&mp_start.upload_id),
                    urlencoding::encode(&output_sha256),
                    urlencoding::encode(&runner_revision),
                );
                let chunk_resp = client
                    .put(&chunk_url)
                    .header("Authorization", &auth_header)
                    .header("Content-Type", "application/octet-stream")
                    .body(chunk.to_vec())
                    .send()
                    .await
                    .with_context(|| format!("multipart chunk {part_num} upload failed"))?;
                let chunk_status = chunk_resp.status();
                let chunk_body = chunk_resp.bytes().await?;
                if !chunk_status.is_success() {
                    bail!(
                        "multipart chunk {part_num} rejected ({}): {}",
                        chunk_status.as_u16(),
                        String::from_utf8_lossy(&chunk_body)
                    );
                }
                let ack: MultipartChunkResponse = serde_json::from_slice(&chunk_body)
                    .context("malformed multipart chunk response")?;
                completed_parts.push(serde_json::json!({
                    "part_number": ack.part_number,
                    "etag": ack.etag,
                }));
            }
            let complete_url = format!(
                "{base_url}/research/durable-runs/{run_id}/parts/{part_id}/stage/multipart/complete"
            );
            let comp_resp = client
                .post(&complete_url)
                .header("Authorization", &auth_header)
                .json(&serde_json::json!({
                    "attempt_id": claim.attempt.attempt_id,
                    "upload_id": mp_start.upload_id,
                    "output_sha256": output_sha256,
                    "total_bytes": packed_bytes.len(),
                    "parts": completed_parts,
                    "runner_revision": runner_revision,
                }))
                .send()
                .await
                .context("multipart complete failed")?;
            let comp_status = comp_resp.status();
            let comp_body = comp_resp.bytes().await?;
            if !comp_status.is_success() {
                bail!(
                    "multipart complete rejected ({}): {}",
                    comp_status.as_u16(),
                    String::from_utf8_lossy(&comp_body)
                );
            }
            let ack: StageResponse =
                serde_json::from_slice(&comp_body).context("malformed multipart complete response")?;
            if ack.staged_r2_key != mp_start.staged_r2_key {
                bail!("multipart staged_r2_key mismatch");
            }
            ack
        };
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
            on_site_data,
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
                        on_site_data,
                    ),
                )
                .await
                .map_err(|_| anyhow!("session exceeded hard deadline of {max_runtime_seconds}s"))?
            })?;

            println!("{}", serde_json::to_string_pretty(&receipt)?);
            Ok(())
        }
        Commands::Daemon {
            worker_url,
            tenant_token_env,
            device,
            poll_ms,
            lease_seconds,
            idle_exit_seconds,
            max_parts,
        } => {
            if idle_exit_seconds == 0 || idle_exit_seconds > 3600 {
                bail!("--idle-exit-seconds must be between 1 and 3600");
            }
            let tenant_token = env::var(&tenant_token_env).with_context(|| {
                format!("missing tenant token in environment variable '{tenant_token_env}'")
            })?;
            let tenant_token = tenant_token.trim().to_string();
            if !tenant_token.starts_with("lptenant_") {
                bail!("tenant token in '{tenant_token_env}' must start with 'lptenant_'");
            }
            let initial_probe = probe_device(device)?;
            let rt = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .context("failed initializing Tokio runtime")?;

            rt.block_on(async move {
                let base_url = worker_url.trim_end_matches('/').to_string();
                let auth_header = format!("Bearer {tenant_token}");
                let client = reqwest::Client::builder()
                    .timeout(Duration::from_secs(45))
                    .build()
                    .context("failed building HTTPS client")?;

                #[derive(Deserialize)]
                struct ClaimableRunItem {
                    run_id: String,
                    task_id: String,
                    expected_runner_revision: String,
                    claimable_part_ids: Vec<String>,
                }
                #[derive(Deserialize)]
                struct ClaimableRunsList {
                    runs: Vec<ClaimableRunItem>,
                }
                #[derive(Deserialize)]
                struct IssuedGrant {
                    session_token: String,
                }

                let env_digest = sha256_hex(
                    format!(
                        "{}:{}:{}",
                        initial_probe.runtime,
                        initial_probe.gpu_name.as_deref().unwrap_or("cpu"),
                        initial_probe
                            .compute_capability
                            .as_deref()
                            .unwrap_or("ieee754")
                    )
                    .as_bytes(),
                );
                let mut completed_parts = 0_usize;
                let mut last_work_at = Instant::now();
                eprintln!(
                    "{}",
                    serde_json::json!({
                        "event": "daemon_ready",
                        "device": initial_probe,
                        "poll_ms": poll_ms,
                        "idle_exit_seconds": idle_exit_seconds,
                    })
                );

                loop {
                    if last_work_at.elapsed() >= Duration::from_secs(idle_exit_seconds) {
                        println!(
                            "{}",
                            serde_json::json!({
                                "event": "daemon_idle_exit",
                                "completed_parts": completed_parts,
                            })
                        );
                        break;
                    }

                    let list_url = format!("{base_url}/research/durable-runs?claimable=1&limit=10");
                    let mut did_work = false;
                    let parsed_runs = if let Ok(resp) = client
                        .get(&list_url)
                        .header("Authorization", &auth_header)
                        .send()
                        .await
                    {
                        if resp.status().is_success() {
                            if let Ok(body) = resp.bytes().await {
                                serde_json::from_slice::<ClaimableRunsList>(&body).ok()
                            } else {
                                None
                            }
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    if let Some(parsed) = parsed_runs {
                        for run in parsed.runs {
                            if !matches!(
                                run.task_id.as_str(),
                                "halide-rounding-audit@v1"
                                    | "bounded-simulation-batch@v1"
                                    | "mlip-refusal-audit@v1"
                                    | "error-geometry-audit@v1"
                            ) {
                                continue;
                            }
                            for part_id in run.claimable_part_ids {
                                let grant_url = format!(
                                    "{base_url}/research/durable-runs/{}/grants",
                                    run.run_id
                                );
                                let session_id = format!(
                                    "gpu-daemon-{}-{}-{}",
                                    run.run_id,
                                    part_id,
                                    uuid::Uuid::new_v4().simple()
                                );
                                let grant_resp = client
                                    .post(&grant_url)
                                    .header("Authorization", &auth_header)
                                    .json(&serde_json::json!({
                                        "session_id": session_id,
                                        "runner_revision": run.expected_runner_revision,
                                        "environment_digest": env_digest,
                                        "device": {
                                            "issued_by": "durable_session_worker_daemon",
                                            "gpu_name": initial_probe.gpu_name,
                                            "compute_capability": initial_probe.compute_capability,
                                        },
                                        "ttl_seconds": lease_seconds.max(120),
                                    }))
                                    .send()
                                    .await;
                                let Ok(g_resp) = grant_resp else { continue };
                                if !g_resp.status().is_success() {
                                    continue;
                                }
                                let Ok(g_bytes) = g_resp.bytes().await else {
                                    continue;
                                };
                                let Ok(issued) = serde_json::from_slice::<IssuedGrant>(&g_bytes)
                                else {
                                    continue;
                                };

                                match execute_session_part(
                                    base_url.clone(),
                                    run.run_id.clone(),
                                    part_id.clone(),
                                    issued.session_token,
                                    run.expected_runner_revision.clone(),
                                    device,
                                    lease_seconds,
                                    0,
                                    false,
                                    None,
                                )
                                .await
                                {
                                    Ok(receipt) => {
                                        did_work = true;
                                        last_work_at = Instant::now();
                                        completed_parts += 1;
                                        println!("{}", serde_json::to_string(&receipt)?);
                                        if max_parts > 0 && completed_parts >= max_parts {
                                            return Ok::<(), anyhow::Error>(());
                                        }
                                    }
                                    Err(err) => {
                                        eprintln!(
                                            "{}",
                                            serde_json::json!({
                                                "event": "part_skipped_or_failed",
                                                "run_id": run.run_id,
                                                "part_id": part_id,
                                                "error": err.to_string(),
                                            })
                                        );
                                    }
                                }
                            }
                        }
                    }

                    if !did_work {
                        tokio::time::sleep(Duration::from_millis(poll_ms.max(250))).await;
                    }
                }
                Ok(())
            })?;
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

    #[test]
    fn radial_simulation_batch_conserves_energy_and_matches_cuda_ptx_when_present() {
        let csv = "\
config_id,mass_ev_fs2_per_ang2,r0_angstrom,v0_angstrom_per_fs,dt_fs,steps,epsilon_ev,sigma_angstrom
ar-1,103.64269,3.82,0.0005,0.5,250,0.0103,3.405
kr-1,217.12,4.05,-0.0003,0.5,300,0.0140,3.633
xe-1,340.10,4.42,0.0002,0.5,300,0.0198,3.975
";
        let rows = parse_radial_sim_csv(csv.as_bytes()).expect("parse radial sim CSV");
        assert_eq!(rows.len(), 3);
        let cpu_bytes = compute_radial_sim_shard_cpu(&rows).expect("CPU radial sim");
        assert_eq!(cpu_bytes.len(), 3 * 32);

        for chunk in cpu_bytes.chunks_exact(32) {
            let final_r = f64::from_le_bytes(chunk[0..8].try_into().unwrap());
            let drift = f64::from_le_bytes(chunk[24..32].try_into().unwrap());
            assert!(final_r > 3.0 && final_r < 5.0);
            assert!(
                drift.abs() < 1e-6,
                "Velocity-Verlet energy drift too large: {drift}"
            );
        }

        if probe_device(ExecutionDevice::Cuda).is_ok() {
            let (cuda_bytes, prov) =
                compute_radial_sim_shard_cuda(&rows).expect("CUDA PTX radial sim");
            assert!(prov.cuda_used);
            assert_eq!(
                cpu_bytes, cuda_bytes,
                "CUDA .rn.f64 PTX must match CPU IEEE-754 binary64 bit-for-bit"
            );
        }
    }

    #[test]
    fn partner_summary_keeps_coordinates_on_site_and_rejects_commitment_tampering() {
        let coord1 = "Fe 0.0000 0.0000 0.0000\nO 1.9800 0.0000 0.0000\n";
        let coord2 = "Ni 0.0000 0.0000 0.0000\nO 2.0850 0.0000 0.0000\n";
        let h1 = sha256_hex(coord1.as_bytes());
        let h2 = sha256_hex(coord2.as_bytes());

        let manifest = serde_json::json!({
            "schema": "dev.lupine.partner-eval-manifest/v1",
            "study_id": "partner-unit-test",
            "policy_id": "selective_v1",
            "act_threshold": 0.45,
            "abstain_threshold": 0.75,
            "records": [
                {"record_id": "r1", "domain": "electronic_state", "parent_family_id": "f1", "raw_coordinates_sha256": h1},
                {"record_id": "r2", "domain": "magnetic_order", "parent_family_id": "f2", "raw_coordinates_sha256": h2}
            ]
        });
        let manifest_bytes = serde_json::to_vec(&manifest).unwrap();

        let dir = env::temp_dir().join(format!("lupine-partner-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let onsite_path = dir.join("private_onsite.json");
        let onsite = serde_json::json!({
            "schema": "dev.lupine.partner-onsite-private/v1",
            "study_id": "partner-unit-test",
            "records": [
                {"record_id": "r1", "coordinates_xyz": coord1, "adviser_score": 0.55, "baseline_loss": 0.80, "intervened_loss": 0.12, "is_ambiguous": true},
                {"record_id": "r2", "coordinates_xyz": coord2, "adviser_score": 0.82, "baseline_loss": 1.10, "intervened_loss": 0.90, "is_ambiguous": true}
            ]
        });
        fs::write(&onsite_path, serde_json::to_vec(&onsite).unwrap()).unwrap();

        let summary_bytes =
            compute_partner_summary_cpu(&manifest_bytes, "A", 0, 2, &onsite_path).unwrap();
        let summary_text = std::str::from_utf8(&summary_bytes).unwrap();
        assert!(!summary_text.contains("1.9800"));
        assert!(!summary_text.contains("2.0850"));
        let parsed: PartnerPartSummary = serde_json::from_slice(&summary_bytes).unwrap();
        assert!(parsed.raw_coordinates_retained_on_site);
        assert_eq!(parsed.counts.intervene, 1);
        assert_eq!(parsed.counts.abstain, 1);
        assert_eq!(parsed.counts.harmful_interventions, 0);

        // Tampering with local coordinates must fail the pre-committed SHA-256 check!
        let tampered_onsite = serde_json::json!({
            "schema": "dev.lupine.partner-onsite-private/v1",
            "study_id": "partner-unit-test",
            "records": [
                {"record_id": "r1", "coordinates_xyz": "Fe 0.0 0.0 0.0\nO 2.5000 0.0 0.0\n", "adviser_score": 0.55, "baseline_loss": 0.80, "intervened_loss": 0.12, "is_ambiguous": true},
                {"record_id": "r2", "coordinates_xyz": coord2, "adviser_score": 0.82, "baseline_loss": 1.10, "intervened_loss": 0.90, "is_ambiguous": true}
            ]
        });
        fs::write(&onsite_path, serde_json::to_vec(&tampered_onsite).unwrap()).unwrap();
        let err =
            compute_partner_summary_cpu(&manifest_bytes, "A", 0, 2, &onsite_path).unwrap_err();
        assert!(err.to_string().contains("SHA-256 mismatch"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn mlip_refusal_audit_eliminates_fp32_supercell_cancellation_and_matches_cuda_ptx() {
        // Row 1: 100,000-atom argyrodite Li6PS5Cl supercell (-5.5 eV/atom => -550,000 eV total).
        // True barrier = 38.0 meV (0.038 eV), within chi2 threshold tau_shifted = 4.501.
        // At -550,000 eV, binary32 ULP = 2^-4 = 62.5 meV => FP32 rounds 38 meV barrier to 62.5 meV (24.5 meV error)!
        // Row 2: 100,000-atom structure with 25.0 meV barrier => FP32 erases the barrier completely to 0.0 meV!
        // Row 3: Sloppy hyper-ribbon kappa(L) = 4e8 OOD cascade shock (d3 = 2.5e-8 * 4e8 = 10.0 sigma > 4.501) => REFUSED with exact +0.0 barrier!
        let csv = "\
structure_id,family,n_atoms,bulk_per_atom_ev,min_local_ev,saddle_local_ev,d0,d1,d2,d3,w00,w01,w02,w03,w11,w12,w13,w22,w23,w33,tau_shifted
argy-100k-a,argyrodite-sulfide,100000,-5.5,0.0,0.038,0.8,-0.012,1.2e-4,3.0e-9,1.0,0.2,10.0,100.0,100.0,500.0,1000.0,10000.0,50000.0,400000000.0,4.501
halide-100k-b,halide-spinel,100000,-5.5,0.0,0.025,0.5,0.01,-0.5e-4,1.0e-9,1.0,0.0,0.0,0.0,100.0,0.0,0.0,10000.0,0.0,400000000.0,4.501
cascade-ood-c,ood-cascade-shock,64000,-6.25,0.0,1.850,1.2,0.03,2.0e-4,2.5e-8,1.0,0.1,5.0,50.0,100.0,200.0,500.0,10000.0,20000.0,400000000.0,4.501
";
        let rows = parse_mlip_refusal_csv(csv.as_bytes()).expect("parse MLIP refusal CSV");
        assert_eq!(rows.len(), 3);
        let cpu_bytes = compute_mlip_refusal_shard_cpu(&rows).expect("CPU MLIP refusal");
        assert_eq!(cpu_bytes.len(), 3 * 32);

        // Check row 0 (accepted, 38.0 meV certified FP64 barrier, ~24.5 meV prevented FP32 drift)
        let b0 = f64::from_le_bytes(cpu_bytes[0..8].try_into().unwrap());
        let d0 = f64::from_le_bytes(cpu_bytes[8..16].try_into().unwrap());
        let err0 = f64::from_le_bytes(cpu_bytes[16..24].try_into().unwrap());
        let ref0 = f64::from_le_bytes(cpu_bytes[24..32].try_into().unwrap());
        assert!(
            (b0 - 38.0).abs() < 1e-4,
            "expected 38.0 meV FP64 barrier, got {b0}"
        );
        assert!(d0 < 4.501);
        assert!(
            err0 > 20.0,
            "expected >20 meV FP32 supercell ULP drift, got {err0}"
        );
        assert_eq!(ref0, 0.0);

        // Check row 1 (accepted, 25.0 meV barrier completely erased in FP32 -> 25.0 meV prevented error)
        let b1 = f64::from_le_bytes(cpu_bytes[32..40].try_into().unwrap());
        let err1 = f64::from_le_bytes(cpu_bytes[48..56].try_into().unwrap());
        let ref1 = f64::from_le_bytes(cpu_bytes[56..64].try_into().unwrap());
        assert!((b1 - 25.0).abs() < 1e-4);
        assert!(
            (err1 - 25.0).abs() < 1e-4,
            "expected 25 meV erased-barrier FP32 error, got {err1}"
        );
        assert_eq!(ref1, 0.0);

        // Check row 2 (refused OOD at kappa=4e8 -> exact +0.0 bits, zero leakage)
        let b2_bits = u64::from_le_bytes(cpu_bytes[64..72].try_into().unwrap());
        let d2 = f64::from_le_bytes(cpu_bytes[72..80].try_into().unwrap());
        let ref2 = f64::from_le_bytes(cpu_bytes[88..96].try_into().unwrap());
        assert_eq!(b2_bits, 0, "refused OOD row must emit exact IEEE +0.0 bits");
        assert!(d2 > 10.0);
        assert_eq!(ref2, 1.0);

        if probe_device(ExecutionDevice::Cuda).is_ok() {
            let (cuda_bytes, prov) =
                compute_mlip_refusal_shard_cuda(&rows).expect("CUDA PTX MLIP refusal");
            assert!(prov.cuda_used);
            assert_eq!(
                cpu_bytes, cuda_bytes,
                "CUDA .rn.f64 PTX mlip_refusal_audit_v1 must match CPU IEEE-754 bit-for-bit"
            );
        }
    }

    #[test]
    fn error_geometry_audit_verifies_165_cells_born_gate_and_matches_cuda_ptx() {
        let csv_bytes = include_bytes!("../../../desktop/research/error_geometry_165.csv");
        let rows = parse_error_geometry_csv(csv_bytes).expect("parse 165-cell error geometry CSV");
        assert_eq!(rows.len(), 165);
        let cpu_bytes =
            compute_error_geometry_shard_cpu(&rows).expect("CPU error geometry 165 cells");
        assert_eq!(cpu_bytes.len(), 165 * 32);

        let mut born_refused = 0_usize;
        let mut max_t4_err = 0.0_f64;
        for chunk in cpu_bytes.chunks_exact(32) {
            let fp64_mae = f64::from_le_bytes(chunk[0..8].try_into().unwrap());
            let fp32_t4 = f64::from_le_bytes(chunk[8..16].try_into().unwrap());
            let born_min = f64::from_le_bytes(chunk[16..24].try_into().unwrap());
            let gated_bits = u64::from_le_bytes(chunk[24..32].try_into().unwrap());
            assert!(fp64_mae.is_finite() && fp64_mae >= 0.0);
            assert!(fp32_t4.is_finite() && fp32_t4 >= 0.0);
            if fp32_t4 > max_t4_err {
                max_t4_err = fp32_t4;
            }
            if born_min <= 0.0 {
                born_refused += 1;
                assert_eq!(
                    gated_bits, 0,
                    "Born-unstable cell must emit exact +0.0 zero-leakage residual"
                );
            }
        }
        assert_eq!(
            born_refused, 11,
            "expected exact 11 Born-unstable cells out of 165"
        );
        assert!(
            max_t4_err > 0.5,
            "expected >0.5 GPa T4 finite-strain rounding corruption, got {max_t4_err}"
        );

        if probe_device(ExecutionDevice::Cuda).is_ok() {
            let (cuda_bytes, prov) =
                compute_error_geometry_shard_cuda(&rows).expect("CUDA PTX error geometry");
            assert!(prov.cuda_used);
            assert_eq!(
                cpu_bytes, cuda_bytes,
                "CUDA .rn.f64 PTX error_geometry_audit_v1 must match CPU IEEE-754 bit-for-bit across all 165 cells!"
            );
        }
    }
}
