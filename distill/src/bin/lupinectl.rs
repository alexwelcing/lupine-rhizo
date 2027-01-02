//! `lupinectl` — zero-Python pure-Rust operator control CLI for Lupine durable
//! Cloudflare experiment sessions, bounded Colab GPU bursts, multi-tenant token
//! provisioning, grant revocation, offline export, and disaster-recovery restore.

#![forbid(unsafe_code)]

use anyhow::{anyhow, bail, Context, Result};
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use clap::{Args, Parser, Subcommand, ValueEnum};
use reqwest::{Client, Method, RequestBuilder};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

#[path = "../byo_trajectory.rs"]
mod byo_trajectory;
#[path = "../ipi_driver.rs"]
mod ipi_driver;
#[path = "../lammps_plugin.rs"]
mod lammps_plugin;

const MAX_COLAB_BURST_MINUTES: u64 = 15;

#[derive(Copy, Clone, Debug, Eq, PartialEq, ValueEnum)]
pub enum ExecDevice {
    Cpu,
    Cuda,
}

impl ExecDevice {
    fn as_str(self) -> &'static str {
        match self {
            Self::Cpu => "cpu",
            Self::Cuda => "cuda",
        }
    }
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, ValueEnum)]
pub enum ColabGpuType {
    T4,
    L4,
    A100,
}

impl ColabGpuType {
    fn as_str(self) -> &'static str {
        match self {
            Self::T4 => "t4",
            Self::L4 => "l4",
            Self::A100 => "a100",
        }
    }
}

#[derive(Args, Debug, Clone)]
struct AuthArgs {
    /// Cloudflare Worker base URL (or env `LUPINE_WORKER_URL`).
    #[arg(long)]
    worker_url: Option<String>,
    /// Environment variable containing a scoped per-lab `lptenant_...` token.
    #[arg(long, default_value = "LUPINE_TENANT_TOKEN")]
    tenant_token_env: String,
    /// Environment variable containing an internal admin token (`X-Internal-Token`), used only when tenant token is unset.
    #[arg(long, default_value = "LUPINE_INTERNAL_TOKEN")]
    internal_token_env: String,
    /// Explicit operator ID sent via `X-Lupine-Operator-Id` when authenticating with `LUPINE_INTERNAL_TOKEN`.
    #[arg(long)]
    operator_id: Option<String>,
}

#[derive(Parser, Debug)]
#[command(
    name = "lupinectl",
    about = "Zero-Python pure-Rust operator CLI for Lupine durable Cloudflare experiment runs"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
#[allow(clippy::large_enum_variant)]
enum Commands {
    /// Generate 0600-permissioned `lptenant_...` tokens and SHA-256 Worker secret JSON.
    GenTenantConfig {
        /// One or more tenant owner identifiers (for example `--tenant lab-alpha --tenant lab-beta`).
        #[arg(long = "tenant", required = true)]
        tenants: Vec<String>,
        /// Output directory (created with 0700 permissions on Unix).
        #[arg(long)]
        out_dir: PathBuf,
    },
    /// Register an immutable multi-part durable experiment run.
    Submit {
        #[command(flatten)]
        auth: AuthArgs,
        #[arg(long)]
        run_id: String,
        #[arg(long, default_value = "halide-rounding-audit@v1")]
        task_id: String,
        #[arg(long)]
        input_file: PathBuf,
        /// Part layout: either part count (`2`) or explicit slices (`A:0..619,B:619..1238`).
        #[arg(long, default_value = "2")]
        parts: String,
        #[arg(long)]
        runner_revision: String,
        #[arg(long, default_value = "lupine-fixture-v1")]
        fixture_id: String,
        #[arg(long, default_value = "0000000000000000000000000000000000000000")]
        source_commit: String,
        #[arg(
            long,
            default_value = "0000000000000000000000000000000000000000000000000000000000000001"
        )]
        dependency_lock_sha256: String,
        #[arg(long, default_value_t = 0)]
        seed: i64,
        #[arg(long, default_value_t = 1)]
        max_concurrent_claims: usize,
    },
    /// Inspect authoritative D1 + R2 rebuilt run status.
    Status {
        #[command(flatten)]
        auth: AuthArgs,
        #[arg(long)]
        run_id: String,
    },
    /// Issue a short-lived `lpsess_...` session grant for one compute session.
    Grant {
        #[command(flatten)]
        auth: AuthArgs,
        #[arg(long)]
        run_id: String,
        #[arg(long)]
        session_id: String,
        #[arg(long)]
        runner_revision: String,
        #[arg(long, default_value = "sha256:rust-native")]
        environment_digest: String,
        #[arg(long, default_value_t = 900)]
        ttl_seconds: u64,
        /// Write the raw `lpsess_...` token to a 0600 file and redact it from stdout.
        #[arg(long)]
        write_token_file: Option<PathBuf>,
    },
    /// Issue a short-lived grant (unless `--token-file` is passed) and execute one part locally via `durable_session_worker`.
    RunLocal {
        #[command(flatten)]
        auth: AuthArgs,
        #[arg(long)]
        run_id: String,
        #[arg(long)]
        part_id: String,
        #[arg(long)]
        runner_revision: String,
        #[arg(long, default_value = "local-rust-session")]
        session_id: String,
        #[arg(long, value_enum, default_value_t = ExecDevice::Cpu)]
        device: ExecDevice,
        #[arg(long, default_value_t = 120)]
        lease_seconds: u64,
        #[arg(long, default_value_t = 300)]
        max_runtime_seconds: u64,
        #[arg(long, default_value_t = false)]
        exit_after_stage: bool,
        /// Optional path to local private coordinates for `partner-summary-evaluation@v1`.
        #[arg(long)]
        on_site_data: Option<PathBuf>,
        /// Optional pre-issued session token file (skips issuing a new grant).
        #[arg(long)]
        token_file: Option<PathBuf>,
        /// Optional path to `durable_session_worker` binary (defaults to sibling executable).
        #[arg(long)]
        worker_bin: Option<PathBuf>,
    },
    /// Execute one bounded GPU part on Google Colab with pre-flight 0-runtime check and guaranteed `Drop` teardown.
    ColabBurst {
        #[command(flatten)]
        auth: AuthArgs,
        #[arg(long)]
        run_id: String,
        #[arg(long)]
        part_id: String,
        #[arg(long)]
        runner_revision: String,
        /// Static Linux worker binary to push to the ephemeral Colab VM.
        #[arg(long)]
        worker_linux_bin: PathBuf,
        #[arg(long, value_enum, default_value_t = ColabGpuType::T4)]
        gpu: ColabGpuType,
        #[arg(long, default_value_t = 10)]
        max_minutes: u64,
        #[arg(long, default_value_t = 10.0)]
        min_ccu_balance: f64,
        #[arg(long, default_value = "colab-gpu")]
        colab_bin: String,
    },
    /// Explicitly authorize one replacement generation for a part in `on_hold`.
    AuthorizeReplacement {
        #[command(flatten)]
        auth: AuthArgs,
        #[arg(long)]
        run_id: String,
        #[arg(long)]
        part_id: String,
        #[arg(long)]
        reason: Option<String>,
    },
    /// Revoke active session grants on a run (closing uncommitted in-flight attempts into `on_hold`).
    RevokeGrants {
        #[command(flatten)]
        auth: AuthArgs,
        #[arg(long)]
        run_id: String,
        #[arg(long)]
        session_id: Option<String>,
        #[arg(long)]
        grant_id: Option<String>,
        #[arg(long)]
        reason: Option<String>,
    },
    /// Reconcile expired part leases into explicit `on_hold` states.
    Reconcile {
        #[command(flatten)]
        auth: AuthArgs,
        #[arg(long)]
        run_id: String,
    },
    /// Trigger an operator rollback (revoking grants, closing active attempts, preserving verified parts).
    Rollback {
        #[command(flatten)]
        auth: AuthArgs,
        #[arg(long)]
        run_id: String,
        #[arg(long)]
        reason: Option<String>,
    },
    /// Cancel an unfinished durable experiment run.
    Cancel {
        #[command(flatten)]
        auth: AuthArgs,
        #[arg(long)]
        run_id: String,
        #[arg(long)]
        reason: Option<String>,
    },
    /// Download and SHA-256-verify an accepted part's raw bytes.
    DownloadPart {
        #[command(flatten)]
        auth: AuthArgs,
        #[arg(long)]
        run_id: String,
        #[arg(long)]
        part_id: String,
        #[arg(long)]
        output: PathBuf,
    },
    /// Export an offline-verifiable `dev.lupine.durable-run/v1` bundle.
    Export {
        #[command(flatten)]
        auth: AuthArgs,
        #[arg(long)]
        run_id: String,
        #[arg(long)]
        output: PathBuf,
    },
    /// Cryptographically verify and restore an exported `dev.lupine.durable-run/v1` bundle into Cloudflare.
    Restore {
        #[command(flatten)]
        auth: AuthArgs,
        #[arg(long)]
        bundle_file: PathBuf,
        #[arg(long)]
        target_run_id: Option<String>,
        #[arg(long)]
        input_file: Option<PathBuf>,
        #[arg(long)]
        reason: Option<String>,
    },
    /// List built-in published-literature LAMMPS simulator benchmark presets.
    ListLammpsPresets,
    /// Attach the pure-Rust Lupine simulator plugin to a LAMMPS input script in `passive` or `active` mode.
    AttachLammps {
        /// Optional path to `lmp` executable (discovers `lmp` on PATH by default).
        #[arg(long)]
        lammps_bin: Option<PathBuf>,
        /// Optional LAMMPS input script (`in.lammps`); uses `--preset` when omitted.
        #[arg(long)]
        input: Option<PathBuf>,
        #[arg(long, value_enum, default_value_t = lammps_plugin::LammpsBenchmarkPreset::CuRecoilCascadeNve)]
        preset: lammps_plugin::LammpsBenchmarkPreset,
        #[arg(long, value_enum, default_value_t = lammps_plugin::LammpsPluginMode::Active)]
        mode: lammps_plugin::LammpsPluginMode,
        #[arg(long, value_enum, default_value_t = lammps_plugin::LammpsProblemProfile::Auto)]
        profile: lammps_plugin::LammpsProblemProfile,
        /// Optional output JSON file path.
        #[arg(long)]
        output: Option<PathBuf>,
        /// Soft-halt `CALM` Mahalanobis extrapolation threshold `γ` for `pair_style grace/runtime` runs.
        #[arg(long, default_value_t = lammps_plugin::DEFAULT_CALM_GAMMA_HALT_LIMIT)]
        calm_gamma_limit: f64,
        /// Enable Kokkos GPU flags (`-k on g 1 -sf kk -pk kokkos newton on neigh half`) for `grace/runtime/kk`.
        #[arg(long, default_value_t = false)]
        kokkos_cuda: bool,
        /// Optional whitespace-separated extra LAMMPS CLI arguments (e.g. `"-var model /path/to/kokkos.npz"`).
        #[arg(long, allow_hyphen_values = true)]
        lammps_args: Option<String>,
        /// Optional local `0600` path for binary `LPT2` `.lptraj` on-site 3D trajectory output (zero cloud upload).
        #[arg(long)]
        on_site_traj: Option<PathBuf>,
        /// Optional loopback-only (`127.0.0.1:PORT` or `[::1]:PORT`) RFC-6455 WebSocket address for capability-gated `LPT2` streaming.
        #[arg(long)]
        on_site_ws: Option<String>,
        /// Wait for one authenticated loopback WebSocket client to receive the final `LPT2` binary frame before exiting.
        #[arg(long, default_value_t = false)]
        on_site_ws_once: bool,
    },
    /// Execute a side-by-side `Passive` (unassisted) vs `Active` (With-Lupine) LAMMPS comparison (`dev.lupine.simulator-comparison/v1`).
    CompareLammps {
        #[command(flatten)]
        auth: AuthArgs,
        /// Optional path to `lmp` executable (discovers `lmp` on PATH by default).
        #[arg(long)]
        lammps_bin: Option<PathBuf>,
        /// Optional LAMMPS input script (`in.lammps`); uses `--preset` when omitted.
        #[arg(long)]
        input: Option<PathBuf>,
        #[arg(long, value_enum, default_value_t = lammps_plugin::LammpsBenchmarkPreset::CuRecoilCascadeNve)]
        preset: lammps_plugin::LammpsBenchmarkPreset,
        #[arg(long, value_enum, default_value_t = lammps_plugin::LammpsProblemProfile::Auto)]
        profile: lammps_plugin::LammpsProblemProfile,
        #[arg(long)]
        comparison_id: Option<String>,
        /// Optional output path for `dev.lupine.simulator-comparison/v1` JSON.
        #[arg(long)]
        output: Option<PathBuf>,
        /// Optional durable Cloudflare `run_id` (or prefix with `--stream-live`) to register, claim, and commit (`simulator-comparison-audit@v1`).
        #[arg(long)]
        push_run_id: Option<String>,
        /// Stream incremental step-by-step live checkpoints (`-s0001-init`, `-sXXXX`, `-final`) to Cloudflare Durable Runs.
        #[arg(long, default_value_t = false)]
        stream_live: bool,
        /// Step interval between live Cloudflare checkpoints when `--stream-live` is active.
        #[arg(long, default_value_t = 10)]
        stream_every_steps: usize,
        /// Optional pacing delay in milliseconds between live streamed checkpoints for interactive browser observation.
        #[arg(long, default_value_t = 0)]
        step_delay_ms: u64,
        /// Soft-halt `CALM` Mahalanobis extrapolation threshold `γ` for native C++/Kokkos `pair_style grace/runtime` runs.
        #[arg(long, default_value_t = lammps_plugin::DEFAULT_CALM_GAMMA_HALT_LIMIT)]
        calm_gamma_limit: f64,
        /// Enable Kokkos GPU flags (`-k on g 1 -sf kk -pk kokkos newton on neigh half`) for `grace/runtime/kk`.
        #[arg(long, default_value_t = false)]
        kokkos_cuda: bool,
        /// Optional whitespace-separated extra LAMMPS CLI arguments (e.g. `"-var model /path/to/kokkos.npz"`).
        #[arg(long, allow_hyphen_values = true)]
        lammps_args: Option<String>,
        /// Optional local `0600` path for binary `LPT2` `.lptraj` on-site 3D trajectory output (zero cloud upload).
        #[arg(long)]
        on_site_traj: Option<PathBuf>,
        /// Optional loopback-only (`127.0.0.1:PORT` or `[::1]:PORT`) RFC-6455 WebSocket address for capability-gated `LPT2` streaming.
        #[arg(long)]
        on_site_ws: Option<String>,
        /// Wait for one authenticated loopback WebSocket client to receive the final `LPT2` binary frame before exiting.
        #[arg(long, default_value_t = false)]
        on_site_ws_once: bool,
    },
    /// Fit a pure-Rust FP64 prewhitened Cholesky `.calm.json` (`dev.lupine.calm-calibration/v1`) OOD sidecar from reference equilibrium/DFT frames.
    FitCalm {
        /// Path to reference equilibrium/DFT structure or trajectory file (`.extxyz`, `.xyz`, `.lammpstrj`, VASP `OUTCAR`/`POSCAR`/`XDATCAR`).
        #[arg(long)]
        input: PathBuf,
        /// Optional LAMMPS `log.lammps` file for `type -> Z` species resolution when fitting from `.lammpstrj`.
        #[arg(long)]
        thermo: Option<PathBuf>,
        /// Output `0600` UTF-8 JSON path for the fitted `.calm.json` sidecar model.
        #[arg(long)]
        output: PathBuf,
        /// Radial neighbor cutoff radius in Å (`> 0.8`).
        #[arg(long, default_value_t = 5.0)]
        rcut_a: f64,
        /// Number of radial Gaussian shell basis functions (`1..=256`).
        #[arg(long, default_value_t = 8)]
        n_basis: usize,
        /// SPD covariance ridge regularization parameter (`> 0.0`).
        #[arg(long, default_value_t = 1e-6)]
        alpha_ridge: f64,
    },
    /// Qualify any offline trajectory (`.extxyz`/`.xyz`, `.lammpstrj`/`.dump` + optional `log.lammps`, or VASP `OUTCAR`/`POSCAR`/`CONTCAR`/`XDATCAR`) into a privacy-preserving `dev.lupine.simulator-comparison/v1` receipt and optional `LPT2` `.lptraj`.
    Qualify {
        #[command(flatten)]
        auth: AuthArgs,
        /// Path to offline trajectory or structure file.
        #[arg(long)]
        input: PathBuf,
        /// Optional LAMMPS `log.lammps` thermo file to merge `PotEng`/`TotEng`, pressure tensor, and `CALM γ`.
        #[arg(long)]
        thermo: Option<PathBuf>,
        /// Optional `.calm.json` (`dev.lupine.calm-calibration/v1`) prewhitened Cholesky FP64 OOD sidecar model.
        #[arg(long)]
        calm_model: Option<PathBuf>,
        #[arg(long, value_enum, default_value_t = byo_trajectory::ByoProblemProfile::Auto)]
        profile: byo_trajectory::ByoProblemProfile,
        /// Optional simulator label override (e.g. `vasp`, `cp2k`, `quantum-espresso`, `torchsim`, `mace`, `grace`).
        #[arg(long)]
        simulator_label: Option<String>,
        /// Optional force-field / DFT / MLIP model label override.
        #[arg(long)]
        model_label: Option<String>,
        /// Optional explicit `comparison_id` override.
        #[arg(long)]
        comparison_id: Option<String>,
        /// Fail-closed `CALM` / OOD extrapolation threshold `γ`.
        #[arg(long, default_value_t = lammps_plugin::DEFAULT_CALM_GAMMA_HALT_LIMIT)]
        calm_gamma_limit: f64,
        /// Minimum allowed interatomic distance `r_min` (Å) before core-overlap intervention.
        #[arg(long, default_value_t = byo_trajectory::DEFAULT_MIN_PAIR_DISTANCE_A)]
        min_distance_a: f64,
        /// Optional output path for `dev.lupine.simulator-comparison/v1` JSON receipt.
        #[arg(long)]
        output: Option<PathBuf>,
        /// Optional local `0600` path for binary `LPT2` `.lptraj` on-site 3D trajectory output.
        #[arg(long)]
        on_site_traj: Option<PathBuf>,
        /// Optional loopback-only (`127.0.0.1:PORT` or `[::1]:PORT`) WebSocket address for `LPT2` streaming.
        #[arg(long)]
        on_site_ws: Option<String>,
        /// Wait for one authenticated loopback WebSocket client to receive the final `LPT2` binary frame before exiting.
        #[arg(long, default_value_t = false)]
        on_site_ws_once: bool,
        /// Optional durable Cloudflare `run_id` to register, claim, and commit (`simulator-comparison-audit@v1`).
        #[arg(long)]
        push_run_id: Option<String>,
    },
    /// Live pure-Rust `O(N)`/frame sidecar tailing a growing `.extxyz`/`.xyz`/`.lammpstrj`/VASP trajectory file with partial-frame protection and live `LPT2` streaming.
    Watch {
        #[command(flatten)]
        auth: AuthArgs,
        /// Path to growing trajectory file being written by an external simulator.
        #[arg(long)]
        input: PathBuf,
        /// Optional LAMMPS `log.lammps` thermo file to merge dynamically as steps flush.
        #[arg(long)]
        thermo: Option<PathBuf>,
        /// Optional `.calm.json` (`dev.lupine.calm-calibration/v1`) prewhitened Cholesky FP64 OOD sidecar model.
        #[arg(long)]
        calm_model: Option<PathBuf>,
        #[arg(long, value_enum, default_value_t = byo_trajectory::ByoProblemProfile::Auto)]
        profile: byo_trajectory::ByoProblemProfile,
        /// Optional simulator label override.
        #[arg(long)]
        simulator_label: Option<String>,
        /// Optional force-field / DFT / MLIP model label override.
        #[arg(long)]
        model_label: Option<String>,
        /// Optional explicit `comparison_id` override.
        #[arg(long)]
        comparison_id: Option<String>,
        /// Polling interval in milliseconds while tailing `--input`.
        #[arg(long, default_value_t = 150)]
        poll_ms: u64,
        /// Stop watching cleanly when no new bytes arrive for this duration (ms) after `>= 1` complete frames.
        #[arg(long, default_value_t = 8000)]
        idle_timeout_ms: u64,
        /// Optional maximum number of complete frames to ingest before stopping cleanly.
        #[arg(long)]
        max_frames: Option<usize>,
        /// Fail-closed `CALM` / OOD extrapolation threshold `γ`.
        #[arg(long, default_value_t = lammps_plugin::DEFAULT_CALM_GAMMA_HALT_LIMIT)]
        calm_gamma_limit: f64,
        /// Minimum allowed interatomic distance `r_min` (Å) before core-overlap halt trigger.
        #[arg(long, default_value_t = byo_trajectory::DEFAULT_MIN_PAIR_DISTANCE_A)]
        min_distance_a: f64,
        /// Optional atomic JSON halt-receipt path written immediately upon physical or OOD breach.
        #[arg(long)]
        halt_file: Option<PathBuf>,
        /// Optional output path for final `dev.lupine.simulator-comparison/v1` JSON receipt.
        #[arg(long)]
        output: Option<PathBuf>,
        /// Optional local `0600` path updated atomically with live binary `LPT2` `.lptraj` frames.
        #[arg(long)]
        on_site_traj: Option<PathBuf>,
        /// Optional loopback-only (`127.0.0.1:PORT` or `[::1]:PORT`) WebSocket address for live `LPT2` streaming.
        #[arg(long)]
        on_site_ws: Option<String>,
        /// Wait for one authenticated loopback WebSocket client to receive the final `LPT2` binary frame before exiting.
        #[arg(long, default_value_t = false)]
        on_site_ws_once: bool,
        /// Optional durable Cloudflare `run_id` (or base prefix with `--stream-live`).
        #[arg(long)]
        push_run_id: Option<String>,
        /// Stream incremental live checkpoints to Cloudflare Durable Runs as frames arrive.
        #[arg(long, default_value_t = false)]
        stream_live: bool,
        /// Frame interval between live Cloudflare checkpoints when `--stream-live` is active.
        #[arg(long, default_value_t = 5)]
        stream_every_steps: usize,
    },
    /// Active fail-closed pure-Rust `O(N)`/frame child-process supervisor for any simulator executable (`-- <COMMAND> [ARGS...]`).
    Exec {
        #[command(flatten)]
        auth: AuthArgs,
        /// Growing trajectory file written by the supervised child simulator process.
        #[arg(long)]
        watch: PathBuf,
        /// Optional LAMMPS `log.lammps` thermo file to merge dynamically during supervision.
        #[arg(long)]
        thermo: Option<PathBuf>,
        /// Optional `.calm.json` (`dev.lupine.calm-calibration/v1`) prewhitened Cholesky FP64 OOD sidecar model.
        #[arg(long)]
        calm_model: Option<PathBuf>,
        #[arg(long, value_enum, default_value_t = byo_trajectory::ByoProblemProfile::Auto)]
        profile: byo_trajectory::ByoProblemProfile,
        /// Optional simulator label override.
        #[arg(long)]
        simulator_label: Option<String>,
        /// Optional force-field / DFT / MLIP model label override.
        #[arg(long)]
        model_label: Option<String>,
        /// Optional explicit `comparison_id` override.
        #[arg(long)]
        comparison_id: Option<String>,
        /// Polling interval in milliseconds while supervising the child process.
        #[arg(long, default_value_t = 100)]
        poll_ms: u64,
        /// Fail-closed `CALM` / OOD extrapolation threshold `γ`.
        #[arg(long, default_value_t = lammps_plugin::DEFAULT_CALM_GAMMA_HALT_LIMIT)]
        calm_gamma_limit: f64,
        /// Minimum allowed interatomic distance `r_min` (Å) before core-overlap intervention.
        #[arg(long, default_value_t = byo_trajectory::DEFAULT_MIN_PAIR_DISTANCE_A)]
        min_distance_a: f64,
        /// Do not terminate the child process on breach (record breach and `--halt-file` only).
        #[arg(long, default_value_t = false)]
        no_kill_on_breach: bool,
        /// Optional atomic JSON halt-receipt path written immediately upon physical or OOD breach.
        #[arg(long)]
        halt_file: Option<PathBuf>,
        /// Optional output path for final `dev.lupine.simulator-comparison/v1` JSON receipt.
        #[arg(long)]
        output: Option<PathBuf>,
        /// Optional local `0600` path updated atomically with live binary `LPT2` `.lptraj` frames.
        #[arg(long)]
        on_site_traj: Option<PathBuf>,
        /// Optional loopback-only (`127.0.0.1:PORT` or `[::1]:PORT`) WebSocket address for live `LPT2` streaming.
        #[arg(long)]
        on_site_ws: Option<String>,
        /// Wait for one authenticated loopback WebSocket client to receive the final `LPT2` binary frame before exiting.
        #[arg(long, default_value_t = false)]
        on_site_ws_once: bool,
        /// Optional durable Cloudflare `run_id` (or base prefix with `--stream-live`).
        #[arg(long)]
        push_run_id: Option<String>,
        /// Stream incremental live checkpoints to Cloudflare Durable Runs as frames arrive.
        #[arg(long, default_value_t = false)]
        stream_live: bool,
        /// Frame interval between live Cloudflare checkpoints when `--stream-live` is active.
        #[arg(long, default_value_t = 5)]
        stream_every_steps: usize,
        /// Grace period in seconds between `SIGTERM` and `SIGKILL` across the `-pgid` child process group.
        #[arg(long, default_value_t = ipi_driver::DEFAULT_KILL_GRACE_SECONDS)]
        kill_grace_seconds: u64,
        /// Child simulator executable and arguments (pass after `--`).
        #[arg(required = true, num_args = 1.., trailing_var_arg = true, allow_hyphen_values = true)]
        command: Vec<String>,
    },
    /// Pre-commit `i-PI` proxy: an `i-PI` client toward the integrator (i-PI, ASE `SocketIOCalculator`)
    /// and an `i-PI` server toward force engines (LAMMPS `fix ipi`, CP2K `&DRIVER`, QE `--ipi`,
    /// ASE `SocketClient`). Every `POSDATA` is checked (MIC `r_min`, CALM γ) before an engine is chosen.
    /// With no engine flags it is a plain `i-PI` client driver using the built-in `LJ+ZBL`/`Morse+ZBL`.
    ///
    /// UNIX socket arguments follow i-PI/ASE/LAMMPS naming: a bare `NAME` means `/tmp/ipi_NAME`
    /// (LAMMPS `fix 1 all ipi NAME 31415 unix` dials exactly that); a value containing `/` is a path.
    ServeIpi {
        #[command(flatten)]
        auth: AuthArgs,
        /// Integrator's `i-PI` UNIX socket to connect to: `NAME` (-> `/tmp/ipi_NAME`, as in i-PI
        /// `<ffsocket mode="unix"><address>NAME</address>` or ASE `SocketIOCalculator(unixsocket="NAME")`) or a path.
        #[arg(long, value_name = "NAME|PATH")]
        integrator_unix: Option<String>,
        /// Integrator's `i-PI` TCP address to connect to (`HOST:PORT`).
        #[arg(long, value_name = "HOST:PORT")]
        integrator_tcp: Option<String>,
        /// Seconds to keep retrying the integrator connection (start i-PI / ASE first).
        #[arg(long, default_value_t = ipi_driver::DEFAULT_INTEGRATOR_WAIT_SECONDS)]
        integrator_wait_seconds: u64,
        /// Seconds to wait for an engine to connect the first time a frame is routed to it.
        #[arg(long, default_value_t = ipi_driver::DEFAULT_ENGINE_ACCEPT_SECONDS)]
        engine_accept_seconds: u64,
        /// Removed: serve-ipi now connects to the integrator. Use --integrator-unix / --fast-unix.
        #[arg(long, hide = true)]
        unix: Option<String>,
        /// Removed: serve-ipi now connects to the integrator. Use --integrator-tcp / --fast-tcp.
        #[arg(long, hide = true)]
        tcp: Option<String>,
        /// Optional comma- or whitespace-separated chemical species list (e.g. `Cu,Zr` or `Cu`).
        #[arg(long)]
        species: Option<String>,
        /// Optional template structure file (`extxyz`, `POSCAR`, `lammpstrj`, or `lammps-data`) for `Z` resolution.
        #[arg(long)]
        template: Option<PathBuf>,
        /// Optional `.calm.json` (`dev.lupine.calm-calibration/v1`) prewhitened Cholesky FP64 OOD sidecar model.
        #[arg(long)]
        calm_model: Option<PathBuf>,
        /// Pre-commit `CALM γ` OOD refusal threshold `τ_refuse` triggering `certified_fp64` escalation.
        #[arg(
            long,
            visible_alias = "tau-refuse",
            default_value_t = lammps_plugin::DEFAULT_CALM_GAMMA_HALT_LIMIT
        )]
        calm_gamma_limit: f64,
        /// Pre-commit interatomic distance floor `r_ZBL` (Å) triggering `zbl_shield` core-overlap escalation.
        #[arg(
            long,
            visible_alias = "r-zbl-a",
            default_value_t = byo_trajectory::DEFAULT_MIN_PAIR_DISTANCE_A
        )]
        min_distance_a: f64,
        /// Listen here for the fast force engine (`NAME` -> `/tmp/ipi_NAME`, or a path); serve-ipi is its i-PI server.
        #[arg(long, value_name = "NAME|PATH")]
        fast_unix: Option<String>,
        /// Listen here (`HOST:PORT`) for the fast force engine over TCP.
        #[arg(long, value_name = "HOST:PORT")]
        fast_tcp: Option<String>,
        /// Listen here for the certified engine (DFT / FP64) that receives OOD and core-overlap frames.
        #[arg(long, value_name = "NAME|PATH")]
        certified_unix: Option<String>,
        /// Listen here (`HOST:PORT`) for the certified engine over TCP.
        #[arg(long, value_name = "HOST:PORT")]
        certified_tcp: Option<String>,
        /// Built-in pure-Rust potential (`lj-zbl` or `morse-zbl`) used for any lane without an engine.
        #[arg(
            long,
            value_enum,
            default_value_t = ipi_driver::BuiltinIpiPotential::MorseZbl
        )]
        builtin_potential: ipi_driver::BuiltinIpiPotential,
        /// Rigid-ion model file for an ionic crystal or melt, used instead of `--builtin-potential`.
        /// Examples: `distill/crates/lupine-atomistic/models/`.
        #[arg(long, value_name = "FILE", conflicts_with = "builtin_potential")]
        rigid_ion_model: Option<PathBuf>,
        /// Optional directory for auto-written `0600` `.extxyz` DFT relabel snapshots on pre-commit escalation.
        #[arg(long)]
        relabel_dir: Option<PathBuf>,
        /// Optional maximum number of `POSDATA -> FORCEREADY` steps to serve before exiting cleanly.
        #[arg(long)]
        max_steps: Option<usize>,
        /// Start in paused cockpit mode until a loopback WebSocket `resume` or `step_once` command arrives.
        #[arg(long, default_value_t = false)]
        start_paused: bool,
        #[arg(long, value_enum, default_value_t = byo_trajectory::ByoProblemProfile::Auto)]
        profile: byo_trajectory::ByoProblemProfile,
        /// Optional simulator label override.
        #[arg(long)]
        simulator_label: Option<String>,
        /// Optional force-field / MLIP model label override.
        #[arg(long)]
        model_label: Option<String>,
        /// Optional explicit `comparison_id` override.
        #[arg(long)]
        comparison_id: Option<String>,
        /// Optional output path for coordinate-free `dev.lupine.simulator-comparison/v1` JSON receipt.
        #[arg(long)]
        output: Option<PathBuf>,
        /// Optional local `0600` path updated atomically with live binary `LPT2` `.lptraj` frames.
        #[arg(long)]
        on_site_traj: Option<PathBuf>,
        /// Optional loopback-only (`127.0.0.1:PORT` or `[::1]:PORT`) bidirectional WebSocket address for live `LPT2` + `ipi_control`/`ipi_telemetry`.
        #[arg(long)]
        on_site_ws: Option<String>,
        /// Wait for one authenticated loopback WebSocket client to receive the final `LPT2` binary frame before exiting.
        #[arg(long, default_value_t = false)]
        on_site_ws_once: bool,
        /// Optional durable Cloudflare `run_id` (or base prefix with `--stream-live`).
        #[arg(long)]
        push_run_id: Option<String>,
        /// Stream incremental live checkpoints to Cloudflare Durable Runs as steps commit.
        #[arg(long, default_value_t = false)]
        stream_live: bool,
        /// Step interval between live Cloudflare checkpoints when `--stream-live` is active.
        #[arg(long, default_value_t = 5)]
        stream_every_steps: usize,
        /// Spawn a supervised `-pgid` process group (`-- <CMD...>`, e.g. the engine) after the engine sockets are bound
        /// and before connecting to the integrator. The child sees `LUPINE_IPI_FAST_NAME` / `_UNIX` / `_TCP_PORT` etc.
        #[arg(long, default_value_t = false)]
        spawn: bool,
        /// Grace period in seconds between `SIGTERM` and `SIGKILL` across the `-pgid` child process group.
        #[arg(long, default_value_t = ipi_driver::DEFAULT_KILL_GRACE_SECONDS)]
        kill_grace_seconds: u64,
        /// Optional child simulator command and arguments (pass after `--` with `--spawn`).
        #[arg(num_args = 0.., trailing_var_arg = true, allow_hyphen_values = true)]
        command: Vec<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartDef {
    pub part_id: String,
    pub part_index: usize,
    pub start_row: usize,
    pub end_row: usize,
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

fn write_secret_file_0600(path: &Path, contents: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .mode(0o600)
            .open(path)
            .with_context(|| format!("failed opening secret file '{}'", path.display()))?;
        f.write_all(contents)?;
    }
    #[cfg(not(unix))]
    {
        fs::write(path, contents)?;
    }
    Ok(())
}

pub fn count_task_input_rows(task_id: &str, input_bytes: &[u8]) -> Result<usize> {
    match task_id {
        "halide-rounding-audit@v1"
        | "bounded-simulation-batch@v1"
        | "mlip-refusal-audit@v1"
        | "error-geometry-audit@v1" => {
            let text = std::str::from_utf8(input_bytes).context("CSV input is not valid UTF-8")?;
            let non_empty = text.lines().filter(|l| !l.trim().is_empty()).count();
            if non_empty < 2 {
                bail!("CSV input requires a header and at least one data row");
            }
            Ok(non_empty - 1)
        }
        "partner-summary-evaluation@v1" | "simulator-comparison-audit@v1" => {
            let doc: Value =
                serde_json::from_slice(input_bytes).context("manifest is not valid JSON")?;
            let recs = doc
                .get("records")
                .and_then(Value::as_array)
                .ok_or_else(|| anyhow!("manifest missing 'records' array"))?;
            if recs.is_empty() {
                bail!("manifest contains zero records");
            }
            Ok(recs.len())
        }
        "trajectory-archive-stage@v1" => {
            let doc: Value = serde_json::from_slice(input_bytes)
                .context("trajectory manifest is not valid JSON")?;
            let arts = doc
                .get("artifacts")
                .and_then(Value::as_array)
                .ok_or_else(|| anyhow!("trajectory manifest missing 'artifacts' array"))?;
            if arts.is_empty() {
                bail!("trajectory manifest contains zero artifacts");
            }
            Ok(arts.len())
        }
        other => bail!("unallowlisted durable task_id '{other}'"),
    }
}

pub fn parse_part_definitions(spec: &str, total_rows: usize) -> Result<Vec<PartDef>> {
    if total_rows == 0 {
        bail!("total_rows must be >= 1");
    }
    let trimmed = spec.trim();
    if let Ok(count) = trimmed.parse::<usize>() {
        if count == 0 || count > total_rows || count > 26 {
            bail!("auto-split part count {count} must be within 1..=min(26, {total_rows})");
        }
        let mut out = Vec::with_capacity(count);
        for idx in 0..count {
            let start = (idx * total_rows) / count;
            let end = ((idx + 1) * total_rows) / count;
            let part_id = ((b'A' + (idx as u8)) as char).to_string();
            out.push(PartDef {
                part_id,
                part_index: idx,
                start_row: start,
                end_row: end,
            });
        }
        return Ok(out);
    }

    let mut out = Vec::new();
    let mut cursor = 0_usize;
    for (idx, item) in trimmed.split(',').enumerate() {
        let (name, span) = item
            .trim()
            .split_once(':')
            .ok_or_else(|| anyhow!("malformed part spec '{item}'; expected NAME:START..END"))?;
        let (s_str, e_str) = span
            .split_once("..")
            .ok_or_else(|| anyhow!("malformed row range '{span}'; expected START..END"))?;
        let start: usize = s_str.trim().parse()?;
        let end: usize = e_str.trim().parse()?;
        if name.trim().is_empty() || start != cursor || start >= end || end > total_rows {
            bail!(
                "part '{}' range {}..{} must contiguously partition 0..{}",
                name.trim(),
                start,
                end,
                total_rows
            );
        }
        cursor = end;
        out.push(PartDef {
            part_id: name.trim().to_string(),
            part_index: idx,
            start_row: start,
            end_row: end,
        });
    }
    if cursor != total_rows {
        bail!("part definitions cover 0..{cursor} instead of all {total_rows} rows");
    }
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
pub fn build_task_spec_json(
    task_id: &str,
    fixture_id: &str,
    source_commit: &str,
    input_sha256: &str,
    runner_revision: &str,
    dependency_lock_sha256: &str,
    seed: i64,
    parts: &[PartDef],
) -> Result<Value> {
    let (entrypoint, transformation, packing, units, precision) = match task_id {
        "halide-rounding-audit@v1" => (
            "lupine.pipeline_checks.halide_rounding_audit_v1",
            "frame_ev_minus_base_ev_f64_f32early_f32late",
            "little endian <dff in eV per cell, no header, original CSV order",
            "eV_per_cell",
            "ieee754-binary64-and-binary32",
        ),
        "bounded-simulation-batch@v1" => (
            "lupine.batches.radial_pair_dynamics_v1",
            "velocity_verlet_lj12_6_radial_f64",
            "little endian <dddd (final_r_angstrom, final_v_angstrom_per_fs, initial_energy_ev, energy_drift_ev), no header, CSV order",
            "angstrom_fs_eV",
            "ieee754-binary64-rn",
        ),
        "mlip-refusal-audit@v1" => (
            "lupine.mlip.refusal_audit_v1",
            "fp64_supercell_barrier_and_prewhitened_mahalanobis_refusal_v1",
            "little endian <dddd (certified_barrier_mev, mahalanobis_distance, fp32_readout_error_mev, refused_flag), no header, CSV order",
            "meV_and_whitened_sigma",
            "ieee754-binary64-rn",
        ),
        "error-geometry-audit@v1" => (
            "lupine.mlip.error_geometry_audit_v1",
            "fp64_voigt_finite_strain_t4_corruption_and_born_cone_gate_v1",
            "little endian <dddd (fp64_mae_gpa, fp32_t4_corruption_gpa, born_min_eigen_gpa, gated_eigen_err_norm_gpa), no header, CSV order",
            "GPa",
            "ieee754-binary64-rn",
        ),
        "partner-summary-evaluation@v1" => (
            "lupine.partner.on_site_summary_v1",
            "on_site_selective_policy_summary_v1",
            "utf8 json dev.lupine.partner-part-summary/v1 (approved aggregate metrics only; raw coordinates prohibited)",
            "loss_and_counts",
            "ieee754-binary64",
        ),
        "trajectory-archive-stage@v1" => (
            "lupine.trajectories.content_addressed_archive_v1",
            "streaming_content_addressed_trajectory_archive_v1",
            "raw binary content-addressed trajectory/checkpoint slab verified via streaming SHA-256 against manifest expected_sha256 & expected_bytes",
            "bytes",
            "binary-sha256",
        ),
        "simulator-comparison-audit@v1" => (
            "lupine.simulator.side_by_side_comparison_v1",
            "simulator_plugin_passive_vs_active_side_by_side_v1",
            "utf8 json dev.lupine.simulator-comparison/v1 (raw coordinates retained on site)",
            "problem_adaptive_metric",
            "fp64_subtract_first_vs_baseline",
        ),
        other => bail!("unallowlisted task_id '{other}'"),
    };
    let split_desc = format!("{}-parts", parts.len());
    Ok(json!({
        "task_id": task_id,
        "entrypoint": entrypoint,
        "fixture_id": fixture_id,
        "source_commit": source_commit,
        "input_sha256": input_sha256,
        "transformation": transformation,
        "packing": packing,
        "units": units,
        "code_version": runner_revision,
        "dependency_lock_sha256": dependency_lock_sha256,
        "precision": precision,
        "split": split_desc,
        "seed": seed,
        "parts": parts,
    }))
}

fn resolve_worker_url(auth: &AuthArgs) -> Result<String> {
    let raw = match &auth.worker_url {
        Some(u) => u.clone(),
        None => env::var("LUPINE_WORKER_URL")
            .context("pass --worker-url <URL> or set LUPINE_WORKER_URL")?,
    };
    let trimmed = raw.trim().trim_end_matches('/').to_string();
    if trimmed.is_empty() {
        bail!("worker_url must be non-empty");
    }
    Ok(trimmed)
}

fn apply_operator_auth(req: RequestBuilder, auth: &AuthArgs) -> Result<RequestBuilder> {
    if let Ok(tenant_tok) = env::var(&auth.tenant_token_env) {
        let tok = tenant_tok.trim();
        if !tok.is_empty() {
            if !tok.starts_with("lptenant_") {
                bail!(
                    "tenant token in '{}' must start with 'lptenant_'",
                    auth.tenant_token_env
                );
            }
            return Ok(req.header("Authorization", format!("Bearer {tok}")));
        }
    }
    if let Ok(internal_tok) = env::var(&auth.internal_token_env) {
        let tok = internal_tok.trim();
        if !tok.is_empty() {
            let mut r = req.header("X-Internal-Token", tok);
            if let Some(op) = &auth.operator_id {
                if !op.trim().is_empty() {
                    r = r.header("X-Lupine-Operator-Id", op.trim());
                }
            }
            return Ok(r);
        }
    }
    bail!(
        "missing operator credentials: set '{}' (scoped lptenant_ token) or '{}' (internal admin token)",
        auth.tenant_token_env,
        auth.internal_token_env
    )
}

async fn send_operator_json(
    client: &Client,
    method: Method,
    url: &str,
    auth: &AuthArgs,
    body: Option<&Value>,
) -> Result<Value> {
    let mut req = client.request(method, url);
    req = apply_operator_auth(req, auth)?;
    if let Some(b) = body {
        req = req.json(b);
    }
    let resp = req
        .send()
        .await
        .with_context(|| format!("request failed: {url}"))?;
    let status = resp.status();
    let bytes = resp.bytes().await?;
    if !status.is_success() {
        bail!(
            "HTTP {}: {}",
            status.as_u16(),
            String::from_utf8_lossy(&bytes).trim()
        );
    }
    serde_json::from_slice(&bytes).context("malformed JSON response from Worker")
}

fn resolve_sibling_worker_bin(override_path: Option<PathBuf>) -> Result<PathBuf> {
    if let Some(p) = override_path {
        if !p.is_file() {
            bail!("durable_session_worker not found at '{}'", p.display());
        }
        return Ok(p);
    }
    let exe = env::current_exe().context("cannot locate current lupinectl binary")?;
    let sibling = exe
        .parent()
        .ok_or_else(|| anyhow!("invalid executable directory"))?
        .join(if cfg!(windows) {
            "durable_session_worker.exe"
        } else {
            "durable_session_worker"
        });
    if !sibling.is_file() {
        bail!(
            "sibling durable_session_worker binary not found at '{}'; build it or pass --worker-bin",
            sibling.display()
        );
    }
    Ok(sibling)
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedColabStatus {
    pub active_runtimes: usize,
    pub consumption_rate_hourly: f64,
    pub available_ccu: f64,
}

pub fn parse_colab_status_bytes(stdout: &[u8]) -> Result<ParsedColabStatus> {
    let doc: Value =
        serde_json::from_slice(stdout).context("malformed JSON from colab-gpu status --json")?;
    let runtimes_len = doc
        .get("runtimes")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);

    if let Some(ccu) = doc.get("ccu").and_then(Value::as_object) {
        let assignments = ccu
            .get("assignmentsCount")
            .and_then(Value::as_u64)
            .ok_or_else(|| anyhow!("colab-gpu status missing ccu.assignmentsCount"))?
            as usize;
        let burn = ccu
            .get("consumptionRateHourly")
            .and_then(Value::as_f64)
            .ok_or_else(|| anyhow!("colab-gpu status missing ccu.consumptionRateHourly"))?;
        let paid = ccu
            .get("paidComputeUnitsBalance")
            .or_else(|| ccu.get("paidBalance"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let free = ccu
            .get("freeComputeUnitsBalance")
            .or_else(|| ccu.get("freeBalance"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        return Ok(ParsedColabStatus {
            active_runtimes: assignments.max(runtimes_len),
            consumption_rate_hourly: burn,
            available_ccu: paid + free,
        });
    }

    let assignments =
        doc.get("assignmentsCount")
            .and_then(Value::as_u64)
            .ok_or_else(|| anyhow!("colab-gpu status JSON missing 'ccu' object"))? as usize;
    let burn = doc
        .get("consumptionRateHourly")
        .and_then(Value::as_f64)
        .ok_or_else(|| anyhow!("colab-gpu status JSON missing consumptionRateHourly"))?;
    let paid = doc
        .get("paidComputeUnitsBalance")
        .or_else(|| doc.get("paidBalance"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let free = doc
        .get("freeComputeUnitsBalance")
        .or_else(|| doc.get("freeBalance"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    Ok(ParsedColabStatus {
        active_runtimes: assignments.max(runtimes_len),
        consumption_rate_hourly: burn,
        available_ccu: paid + free,
    })
}

fn query_colab_status(colab_bin: &str) -> Result<ParsedColabStatus> {
    let out = Command::new(colab_bin)
        .args(["status", "--json"])
        .output()
        .with_context(|| format!("failed invoking '{colab_bin} status --json'"))?;
    if !out.status.success() {
        bail!(
            "colab-gpu status failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    parse_colab_status_bytes(&out.stdout)
}

pub fn generate_tenant_config(tenants: &[String], out_dir: &Path) -> Result<Value> {
    if tenants.is_empty() {
        bail!("at least one --tenant is required");
    }
    fs::create_dir_all(out_dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(out_dir, fs::Permissions::from_mode(0o700))?;
    }

    let mut worker_secret_map: BTreeMap<String, String> = BTreeMap::new();
    let mut created_files: BTreeMap<String, String> = BTreeMap::new();

    for raw_t in tenants {
        let tenant = raw_t.trim();
        if tenant.is_empty()
            || !tenant
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            bail!("invalid tenant identifier '{tenant}' (use ASCII alphanumeric, '-', '_')");
        }
        let entropy = format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        );
        let token = format!("lptenant_{entropy}");
        let token_sha = sha256_hex(token.as_bytes());
        let token_path = out_dir.join(format!("{tenant}.token"));
        write_secret_file_0600(&token_path, format!("{token}\n").as_bytes())?;
        worker_secret_map.insert(format!("sha256:{token_sha}"), tenant.to_string());
        created_files.insert(tenant.to_string(), token_path.display().to_string());
    }

    let secret_json_path = out_dir.join("durable_tenant_tokens.worker_secret.json");
    let secret_bytes = serde_json::to_vec(&worker_secret_map)?;
    write_secret_file_0600(&secret_json_path, &secret_bytes)?;

    Ok(json!({
        "status": "ok",
        "tenants_provisioned": tenants.len(),
        "worker_secret_json_path": secret_json_path.display().to_string(),
        "token_files_0600": created_files,
    }))
}

async fn run_async(cli: Cli) -> Result<()> {
    let client = Client::builder()
        .timeout(Duration::from_secs(60))
        .build()
        .context("failed building rustls HTTP client")?;

    match cli.command {
        Commands::GenTenantConfig { tenants, out_dir } => {
            let summary = generate_tenant_config(&tenants, &out_dir)?;
            println!("{}", serde_json::to_string_pretty(&summary)?);
        }
        Commands::Submit {
            auth,
            run_id,
            task_id,
            input_file,
            parts,
            runner_revision,
            fixture_id,
            source_commit,
            dependency_lock_sha256,
            seed,
            max_concurrent_claims,
        } => {
            let base = resolve_worker_url(&auth)?;
            let input_bytes = fs::read(&input_file)
                .with_context(|| format!("failed reading '{}'", input_file.display()))?;
            let total_rows = count_task_input_rows(&task_id, &input_bytes)?;
            let part_defs = parse_part_definitions(&parts, total_rows)?;
            let input_sha = sha256_hex(&input_bytes);
            let spec = build_task_spec_json(
                &task_id,
                &fixture_id,
                &source_commit,
                &input_sha,
                &runner_revision,
                &dependency_lock_sha256,
                seed,
                &part_defs,
            )?;
            let payload = json!({
                "run_id": run_id,
                "max_concurrent_claims": max_concurrent_claims,
                "spec": spec,
                "input_base64": BASE64.encode(&input_bytes),
            });
            let res = send_operator_json(
                &client,
                Method::POST,
                &format!("{base}/research/durable-runs"),
                &auth,
                Some(&payload),
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&res)?);
        }
        Commands::Status { auth, run_id } => {
            let base = resolve_worker_url(&auth)?;
            let res = send_operator_json(
                &client,
                Method::GET,
                &format!("{base}/research/durable-runs/{run_id}"),
                &auth,
                None,
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&res)?);
        }
        Commands::Grant {
            auth,
            run_id,
            session_id,
            runner_revision,
            environment_digest,
            ttl_seconds,
            write_token_file,
        } => {
            let base = resolve_worker_url(&auth)?;
            let payload = json!({
                "session_id": session_id,
                "runner_revision": runner_revision,
                "environment_digest": environment_digest,
                "device": {"issued_by": "lupinectl"},
                "ttl_seconds": ttl_seconds,
            });
            let mut res = send_operator_json(
                &client,
                Method::POST,
                &format!("{base}/research/durable-runs/{run_id}/grants"),
                &auth,
                Some(&payload),
            )
            .await?;
            if let Some(tok_path) = write_token_file {
                let tok = res
                    .get("session_token")
                    .and_then(Value::as_str)
                    .ok_or_else(|| anyhow!("Worker grant response missing session_token"))?;
                write_secret_file_0600(&tok_path, format!("{tok}\n").as_bytes())?;
                if let Some(obj) = res.as_object_mut() {
                    obj.insert(
                        "session_token".to_string(),
                        Value::String("[redacted-written-to-0600-file]".to_string()),
                    );
                    obj.insert(
                        "token_file".to_string(),
                        Value::String(tok_path.display().to_string()),
                    );
                }
            }
            println!("{}", serde_json::to_string_pretty(&res)?);
        }
        Commands::RunLocal {
            auth,
            run_id,
            part_id,
            runner_revision,
            session_id,
            device,
            lease_seconds,
            max_runtime_seconds,
            exit_after_stage,
            on_site_data,
            token_file,
            worker_bin,
        } => {
            let base = resolve_worker_url(&auth)?;
            let worker_exe = resolve_sibling_worker_bin(worker_bin)?;
            let session_token = if let Some(tf) = token_file {
                fs::read_to_string(&tf)
                    .with_context(|| format!("failed reading token file '{}'", tf.display()))?
                    .trim()
                    .to_string()
            } else {
                let grant_res = send_operator_json(
                    &client,
                    Method::POST,
                    &format!("{base}/research/durable-runs/{run_id}/grants"),
                    &auth,
                    Some(&json!({
                        "session_id": session_id,
                        "runner_revision": runner_revision,
                        "environment_digest": "sha256:lupinectl-local",
                        "device": {"runtime": "rust-native-no-python", "device_kind": device.as_str()},
                        "ttl_seconds": max_runtime_seconds.max(lease_seconds).clamp(60, 3600),
                    })),
                )
                .await?;
                grant_res
                    .get("session_token")
                    .and_then(Value::as_str)
                    .ok_or_else(|| anyhow!("missing session_token in grant response"))?
                    .to_string()
            };

            let mut cmd = Command::new(&worker_exe);
            cmd.arg("run")
                .arg("--worker-url")
                .arg(&base)
                .arg("--run-id")
                .arg(&run_id)
                .arg("--part-id")
                .arg(&part_id)
                .arg("--runner-revision")
                .arg(&runner_revision)
                .arg("--device")
                .arg(device.as_str())
                .arg("--lease-seconds")
                .arg(lease_seconds.to_string())
                .arg("--max-runtime-seconds")
                .arg(max_runtime_seconds.to_string())
                .env("LUPINE_SESSION_TOKEN", &session_token);
            if exit_after_stage {
                cmd.arg("--exit-after-stage");
            }
            if let Some(onsite) = &on_site_data {
                cmd.arg("--on-site-data").arg(onsite);
            }
            let out = cmd
                .output()
                .with_context(|| format!("failed spawning '{}'", worker_exe.display()))?;
            if !out.status.success() {
                bail!(
                    "durable_session_worker exited {}: {}",
                    out.status,
                    String::from_utf8_lossy(&out.stderr).trim()
                );
            }
            print!("{}", String::from_utf8_lossy(&out.stdout));
        }
        Commands::ColabBurst {
            auth,
            run_id,
            part_id,
            runner_revision,
            worker_linux_bin,
            gpu,
            max_minutes,
            min_ccu_balance,
            colab_bin,
        } => {
            if max_minutes == 0 || max_minutes > MAX_COLAB_BURST_MINUTES {
                bail!(
                    "max_minutes ({max_minutes}) must be within 1..={MAX_COLAB_BURST_MINUTES} (15-minute ceiling)"
                );
            }
            if !worker_linux_bin.is_file() {
                bail!(
                    "worker_linux_bin not found at '{}'",
                    worker_linux_bin.display()
                );
            }
            let base = resolve_worker_url(&auth)?;

            // 1. Pre-flight 0-active-runtime & CCU balance gate (never collides with or tears down sibling runtimes)
            let pre = query_colab_status(&colab_bin)?;
            if pre.active_runtimes != 0 || pre.consumption_rate_hourly > 0.0 {
                bail!(
                    "pre-flight colab-gpu gate refused launch because another runtime is active: active_runtimes={}, burnRate={:.2} CCU/hr",
                    pre.active_runtimes,
                    pre.consumption_rate_hourly
                );
            }
            if pre.available_ccu < min_ccu_balance {
                bail!(
                    "insufficient Colab CCU balance: {:.2} < required {:.2}",
                    pre.available_ccu,
                    min_ccu_balance
                );
            }

            // 2. Issue short-lived grant before allocating any paid GPU
            let ttl_secs = max_minutes * 60;
            let session_id = format!("colab-{}-{}", gpu.as_str(), uuid::Uuid::new_v4().simple());
            let grant_res = send_operator_json(
                &client,
                Method::POST,
                &format!("{base}/research/durable-runs/{run_id}/grants"),
                &auth,
                Some(&json!({
                    "session_id": session_id,
                    "runner_revision": runner_revision,
                    "environment_digest": "sha256:colab-rust-cuda-ptx",
                    "device": {"runtime": "colab-gpu", "requested_gpu": gpu.as_str()},
                    "ttl_seconds": ttl_secs,
                })),
            )
            .await?;
            let session_token = grant_res
                .get("session_token")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("missing session_token in grant response"))?
                .to_string();

            // 3. Allocate Colab GPU with infallible Drop teardown guard
            struct ColabTeardownGuard {
                colab_bin: String,
                armed: bool,
            }
            impl Drop for ColabTeardownGuard {
                fn drop(&mut self) {
                    if self.armed {
                        let _ = Command::new(&self.colab_bin).arg("down").output();
                    }
                }
            }

            let mut guard = ColabTeardownGuard {
                colab_bin: colab_bin.clone(),
                armed: true,
            };
            let up_out = Command::new(&colab_bin)
                .args(["up", "--gpu", gpu.as_str()])
                .output()
                .context("failed launching colab-gpu up")?;
            if !up_out.status.success() {
                bail!(
                    "colab-gpu up failed: {}",
                    String::from_utf8_lossy(&up_out.stderr).trim()
                );
            }

            let remote_bin = "/tmp/lupine_durable_session_worker";
            let push_out = Command::new(&colab_bin)
                .arg("push")
                .arg(&worker_linux_bin)
                .arg(remote_bin)
                .output()
                .context("failed pushing worker binary to Colab")?;
            if !push_out.status.success() {
                bail!(
                    "colab-gpu push failed: {}",
                    String::from_utf8_lossy(&push_out.stderr).trim()
                );
            }

            let max_secs = ttl_secs.min(900);
            let remote_cmd = format!(
                "chmod 700 {remote_bin} && LUPINE_SESSION_TOKEN='{session_token}' {remote_bin} run --worker-url '{base}' --run-id '{run_id}' --part-id '{part_id}' --runner-revision '{runner_revision}' --device cuda --lease-seconds 120 --max-runtime-seconds {max_secs}; rc=$?; rm -f {remote_bin}; exit $rc"
            );
            let exec_out = Command::new(&colab_bin)
                .args(["exec", &remote_cmd])
                .output()
                .context("failed executing remote worker on Colab")?;

            // Explicit teardown + Drop disarm + mandatory 0-runtime verification
            let _ = Command::new(&colab_bin).arg("down").output();
            guard.armed = false;
            let post = query_colab_status(&colab_bin)?;
            if post.active_runtimes != 0 || post.consumption_rate_hourly > 0.0 {
                bail!(
                    "CRITICAL: post-teardown Colab check reported active_runtimes={}, burnRate={:.2} CCU/hr!",
                    post.active_runtimes,
                    post.consumption_rate_hourly
                );
            }

            if !exec_out.status.success() {
                bail!(
                    "remote Colab worker failed (runtime verified torn down to 0.00 CCU/hr): {}",
                    String::from_utf8_lossy(&exec_out.stderr).trim()
                );
            }
            print!("{}", String::from_utf8_lossy(&exec_out.stdout));
        }
        Commands::AuthorizeReplacement {
            auth,
            run_id,
            part_id,
            reason,
        } => {
            let base = resolve_worker_url(&auth)?;
            let res = send_operator_json(
                &client,
                Method::POST,
                &format!(
                    "{base}/research/durable-runs/{run_id}/parts/{part_id}/authorize-replacement"
                ),
                &auth,
                Some(&json!({ "reason": reason })),
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&res)?);
        }
        Commands::RevokeGrants {
            auth,
            run_id,
            session_id,
            grant_id,
            reason,
        } => {
            let base = resolve_worker_url(&auth)?;
            let res = send_operator_json(
                &client,
                Method::POST,
                &format!("{base}/research/durable-runs/{run_id}/revoke-grants"),
                &auth,
                Some(&json!({
                    "session_id": session_id,
                    "grant_id": grant_id,
                    "reason": reason,
                })),
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&res)?);
        }
        Commands::Reconcile { auth, run_id } => {
            let base = resolve_worker_url(&auth)?;
            let res = send_operator_json(
                &client,
                Method::POST,
                &format!("{base}/research/durable-runs/{run_id}/reconcile"),
                &auth,
                Some(&json!({})),
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&res)?);
        }
        Commands::Rollback {
            auth,
            run_id,
            reason,
        } => {
            let base = resolve_worker_url(&auth)?;
            let res = send_operator_json(
                &client,
                Method::POST,
                &format!("{base}/research/durable-runs/{run_id}/rollback"),
                &auth,
                Some(&json!({ "reason": reason })),
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&res)?);
        }
        Commands::Cancel {
            auth,
            run_id,
            reason,
        } => {
            let base = resolve_worker_url(&auth)?;
            let res = send_operator_json(
                &client,
                Method::POST,
                &format!("{base}/research/durable-runs/{run_id}/cancel"),
                &auth,
                Some(&json!({ "reason": reason })),
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&res)?);
        }
        Commands::DownloadPart {
            auth,
            run_id,
            part_id,
            output,
        } => {
            let base = resolve_worker_url(&auth)?;
            let url = format!("{base}/research/durable-runs/{run_id}/parts/{part_id}/bytes");
            let req = apply_operator_auth(client.get(&url), &auth)?;
            let mut resp = req.send().await?;
            let status = resp.status();
            if !status.is_success() {
                let err_bytes = resp.bytes().await?;
                bail!(
                    "HTTP {}: {}",
                    status.as_u16(),
                    String::from_utf8_lossy(&err_bytes).trim()
                );
            }
            let expected_sha = resp
                .headers()
                .get("X-Output-Sha256")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_string();
            if let Some(parent) = output.parent() {
                fs::create_dir_all(parent)?;
            }
            let tmp_path = output.with_extension("part.downloading");
            let mut out_file = fs::File::create(&tmp_path)
                .with_context(|| format!("failed creating '{}'", tmp_path.display()))?;
            let mut hasher = Sha256::new();
            let mut total_bytes: u64 = 0;
            while let Some(chunk) = resp.chunk().await? {
                use std::io::Write as _;
                out_file.write_all(&chunk)?;
                hasher.update(&chunk);
                total_bytes += chunk.len() as u64;
            }
            let actual_sha = format!("{:x}", hasher.finalize());
            if !expected_sha.is_empty() && actual_sha != expected_sha {
                let _ = fs::remove_file(&tmp_path);
                bail!(
                    "downloaded part SHA-256 mismatch: header={expected_sha}, actual={actual_sha}"
                );
            }
            fs::rename(&tmp_path, &output)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "run_id": run_id,
                    "part_id": part_id,
                    "bytes": total_bytes,
                    "output_sha256": actual_sha,
                    "saved_to": output.display().to_string(),
                }))?
            );
        }
        Commands::Export {
            auth,
            run_id,
            output,
        } => {
            let base = resolve_worker_url(&auth)?;
            let bundle = send_operator_json(
                &client,
                Method::GET,
                &format!("{base}/research/durable-runs/{run_id}/export"),
                &auth,
                None,
            )
            .await?;
            if bundle.get("format").and_then(Value::as_str) != Some("dev.lupine.durable-run/v1") {
                bail!("unexpected export bundle format");
            }
            if let Some(parent) = output.parent() {
                fs::create_dir_all(parent)?;
            }
            let encoded = serde_json::to_vec_pretty(&bundle)?;
            fs::write(&output, &encoded)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "run_id": run_id,
                    "format": "dev.lupine.durable-run/v1",
                    "bytes": encoded.len(),
                    "bundle_sha256": sha256_hex(&encoded),
                    "saved_to": output.display().to_string(),
                }))?
            );
        }
        Commands::Restore {
            auth,
            bundle_file,
            target_run_id,
            input_file,
            reason,
        } => {
            let base = resolve_worker_url(&auth)?;
            let raw_bundle = fs::read(&bundle_file)
                .with_context(|| format!("failed reading '{}'", bundle_file.display()))?;
            let bundle_val: Value =
                serde_json::from_slice(&raw_bundle).context("invalid bundle JSON")?;
            let input_b64 = match input_file {
                Some(p) => Some(BASE64.encode(fs::read(&p)?)),
                None => None,
            };
            let res = send_operator_json(
                &client,
                Method::POST,
                &format!("{base}/research/durable-runs/restore"),
                &auth,
                Some(&json!({
                    "bundle": bundle_val,
                    "target_run_id": target_run_id,
                    "input_base64": input_b64,
                    "reason": reason,
                })),
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&res)?);
        }
        Commands::ListLammpsPresets => {
            println!(
                "{}",
                serde_json::to_string_pretty(&lammps_plugin::list_lammps_literature_presets())?
            );
        }
        Commands::AttachLammps {
            lammps_bin,
            input,
            preset,
            mode,
            profile,
            output,
            calm_gamma_limit,
            kokkos_cuda,
            lammps_args,
            on_site_traj,
            on_site_ws,
            on_site_ws_once,
        } => {
            let mut ws_server = match on_site_ws.as_deref() {
                Some(addr) => {
                    let srv = lammps_plugin::OnSiteLoopbackWsServer::bind(addr, None)?;
                    eprintln!("{}", srv.fragment());
                    Some(srv)
                }
                None => None,
            };
            let capture_on_site = on_site_traj.is_some() || ws_server.is_some();
            let launch_cfg = lammps_plugin::LammpsLaunchConfig::from_env_and_cli(
                kokkos_cuda,
                lammps_args.as_deref(),
                calm_gamma_limit,
            );
            let (receipt, lpt1_opt) = lammps_plugin::run_lammps_single_attach_with_on_site(
                lammps_bin.as_deref(),
                input.as_deref(),
                preset,
                mode,
                profile,
                &launch_cfg,
                capture_on_site,
            )?;
            lammps_plugin::assert_no_raw_coordinates_json(&receipt)?;
            if let Some(lpt1_bytes) = lpt1_opt {
                if let Some(ref traj_path) = on_site_traj {
                    lammps_plugin::write_lptraj_atomic_0600(traj_path, &lpt1_bytes)?;
                }
                if let Some(ref ws) = ws_server {
                    ws.publish(lpt1_bytes, true);
                }
            }
            let pretty = serde_json::to_string_pretty(&receipt)?;
            if let Some(out_path) = output {
                if let Some(parent) = out_path.parent() {
                    if !parent.as_os_str().is_empty() {
                        fs::create_dir_all(parent)?;
                    }
                }
                fs::write(&out_path, &pretty)?;
            }
            println!("{pretty}");
            if let Some(ref mut ws) = ws_server {
                if on_site_ws_once {
                    ws.wait_for_final_delivery(Duration::from_secs(30))?;
                }
                ws.shutdown();
            }
        }
        Commands::CompareLammps {
            auth,
            lammps_bin,
            input,
            preset,
            profile,
            comparison_id,
            output,
            push_run_id,
            stream_live,
            stream_every_steps,
            step_delay_ms,
            calm_gamma_limit,
            kokkos_cuda,
            lammps_args,
            on_site_traj,
            on_site_ws,
            on_site_ws_once,
        } => {
            let mut ws_server = match on_site_ws.as_deref() {
                Some(addr) => {
                    let srv = lammps_plugin::OnSiteLoopbackWsServer::bind(addr, None)?;
                    eprintln!("{}", srv.fragment());
                    Some(srv)
                }
                None => None,
            };
            let capture_on_site = on_site_traj.is_some() || ws_server.is_some();
            let launch_cfg = lammps_plugin::LammpsLaunchConfig::from_env_and_cli(
                kokkos_cuda,
                lammps_args.as_deref(),
                calm_gamma_limit,
            );
            let push_one_bundle = |run_id: String, snap: Value, rev: &'static str| {
                let client = client.clone();
                let auth_ref = auth.clone();
                async move {
                    lammps_plugin::assert_no_raw_coordinates_json(&snap)?;
                    let base = resolve_worker_url(&auth_ref)?;
                    let manifest_bytes = lammps_plugin::build_simulator_comparison_manifest(&snap)?;
                    let input_sha = sha256_hex(&manifest_bytes);
                    let parts = parse_part_definitions("1", 1)?;
                    let fixture_id = snap
                        .get("comparison_id")
                        .and_then(Value::as_str)
                        .unwrap_or("lammps-side-by-side");
                    let spec = build_task_spec_json(
                        "simulator-comparison-audit@v1",
                        fixture_id,
                        "0000000000000000000000000000000000000000",
                        &input_sha,
                        rev,
                        &input_sha,
                        0,
                        &parts,
                    )?;
                    let _ = send_operator_json(
                        &client,
                        Method::POST,
                        &format!("{base}/research/durable-runs"),
                        &auth_ref,
                        Some(&json!({
                            "run_id": run_id,
                            "max_concurrent_claims": 1,
                            "input_base64": BASE64.encode(&manifest_bytes),
                            "spec": spec,
                        })),
                    )
                    .await?;
                    let dev_json = json!({
                        "runtime": "lammps-rust-plugin",
                        "device_kind": "cpu",
                        "cuda_used": false,
                        "gpu_name": snap.get("hardware_label").and_then(Value::as_str).unwrap_or("CPU"),
                        "compute_capability": null,
                        "cuda_driver_version": null,
                        "vram_mib": null,
                        "ptx_sha256": null,
                        "kernel_elapsed_us": null,
                        "dtype_assertions": ["lammps_fp64_thermo_17g", "fix_dt_reset_xmax_0.015A", "grace_calm_soft_halt"],
                    });
                    let grant = send_operator_json(
                        &client,
                        Method::POST,
                        &format!("{base}/research/durable-runs/{run_id}/grants"),
                        &auth_ref,
                        Some(&json!({
                            "session_id": "lammps-rust-plugin-session",
                            "runner_revision": rev,
                            "environment_digest": format!("sha256:{input_sha}"),
                            "ttl_seconds": 900,
                            "device": dev_json,
                        })),
                    )
                    .await?;
                    let session_tok = grant
                        .get("session_token")
                        .and_then(Value::as_str)
                        .ok_or_else(|| anyhow!("missing session_token from grant"))?;
                    let claim_res = client
                        .post(format!(
                            "{base}/research/durable-runs/{run_id}/parts/A/claim"
                        ))
                        .bearer_auth(session_tok)
                        .json(&json!({
                            "lease_seconds": 300,
                            "runner_revision": rev,
                            "device": dev_json,
                        }))
                        .send()
                        .await?;
                    if !claim_res.status().is_success() {
                        bail!("claim failed: {}", claim_res.text().await?);
                    }
                    let claim_val: Value = claim_res.json().await?;
                    let attempt_id = claim_val
                        .get("attempt")
                        .and_then(|a| a.get("attempt_id"))
                        .and_then(Value::as_str)
                        .ok_or_else(|| anyhow!("missing attempt_id from claim"))?;
                    let payload_bytes = serde_json::to_vec(&snap)?;
                    let out_sha = sha256_hex(&payload_bytes);
                    let sub_res = client
                        .post(format!(
                            "{base}/research/durable-runs/{run_id}/parts/A/submit"
                        ))
                        .bearer_auth(session_tok)
                        .json(&json!({
                            "attempt_id": attempt_id,
                            "output_sha256": out_sha,
                            "bytes_base64": BASE64.encode(&payload_bytes),
                            "runner_revision": rev,
                            "device": dev_json,
                        }))
                        .send()
                        .await?;
                    if !sub_res.status().is_success() {
                        bail!("submit failed: {}", sub_res.text().await?);
                    }
                    let sub_val: Value = sub_res.json().await?;
                    Ok::<Value, anyhow::Error>(json!({
                        "pushed_run_id": run_id,
                        "task_id": "simulator-comparison-audit@v1",
                        "output_sha256": out_sha,
                        "run_status": sub_val.get("run_status"),
                    }))
                }
            };

            if stream_live {
                if push_run_id.is_none() && !capture_on_site {
                    bail!("--push-run-id <BASE_ID> is required when --stream-live is set without --on-site-ws/--on-site-traj");
                }
                let mut staged_checkpoints: Vec<(usize, String, Value, Option<Vec<u8>>)> =
                    Vec::new();
                let comparison = lammps_plugin::stream_lammps_side_by_side_comparison_with_on_site(
                    lammps_bin.as_deref(),
                    input.as_deref(),
                    preset,
                    profile,
                    comparison_id.as_deref(),
                    &launch_cfg,
                    stream_every_steps,
                    capture_on_site,
                    |step_no, suffix, snap, lpt1_opt| {
                        staged_checkpoints.push((
                            step_no,
                            suffix.to_string(),
                            snap.clone(),
                            lpt1_opt,
                        ));
                        Ok(())
                    },
                )?;
                lammps_plugin::assert_no_raw_coordinates_json(&comparison)?;
                let pretty = serde_json::to_string_pretty(&comparison)?;
                if let Some(out_path) = &output {
                    if let Some(parent) = out_path.parent() {
                        if !parent.as_os_str().is_empty() {
                            fs::create_dir_all(parent)?;
                        }
                    }
                    fs::write(out_path, &pretty)?;
                }
                let mut receipts = Vec::with_capacity(staged_checkpoints.len());
                for (idx, (step_no, suffix, snap, lpt1_opt)) in
                    staged_checkpoints.into_iter().enumerate()
                {
                    let is_final = suffix == "final";
                    if let Some(lpt1_bytes) = lpt1_opt {
                        if let Some(ref traj_path) = on_site_traj {
                            lammps_plugin::write_lptraj_atomic_0600(traj_path, &lpt1_bytes)?;
                        }
                        if let Some(ref ws) = ws_server {
                            ws.publish(lpt1_bytes, is_final);
                        }
                    }
                    if let Some(ref base_rid) = push_run_id {
                        let tag = if suffix.is_empty() {
                            String::new()
                        } else {
                            format!("-{suffix}")
                        };
                        let rid = format!("{base_rid}-s{step_no:04}{tag}");
                        let rcpt =
                            push_one_bundle(rid, snap, "lupine-rust-lammps-live-stream-v0.6.0")
                                .await?;
                        receipts.push(rcpt);
                    }
                    if step_delay_ms > 0 && !is_final && idx < 32 {
                        tokio::time::sleep(std::time::Duration::from_millis(step_delay_ms)).await;
                    }
                }
                if let Some(base_rid) = push_run_id {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&json!({
                            "stream_base_run_id": base_rid,
                            "checkpoints_pushed": receipts.len(),
                            "final_receipt": receipts.last(),
                            "summary": comparison.get("summary"),
                        }))?
                    );
                } else {
                    println!("{pretty}");
                }
            } else {
                let mut final_lpt1: Option<Vec<u8>> = None;
                let comparison = lammps_plugin::stream_lammps_side_by_side_comparison_with_on_site(
                    lammps_bin.as_deref(),
                    input.as_deref(),
                    preset,
                    profile,
                    comparison_id.as_deref(),
                    &launch_cfg,
                    usize::MAX / 2,
                    capture_on_site,
                    |_step_no, suffix, _snap, lpt1_opt| {
                        if suffix == "final" {
                            final_lpt1 = lpt1_opt;
                        }
                        Ok(())
                    },
                )?;
                lammps_plugin::assert_no_raw_coordinates_json(&comparison)?;
                if let Some(lpt1_bytes) = final_lpt1 {
                    if let Some(ref traj_path) = on_site_traj {
                        lammps_plugin::write_lptraj_atomic_0600(traj_path, &lpt1_bytes)?;
                    }
                    if let Some(ref ws) = ws_server {
                        ws.publish(lpt1_bytes, true);
                    }
                }
                let pretty = serde_json::to_string_pretty(&comparison)?;
                if let Some(out_path) = &output {
                    if let Some(parent) = out_path.parent() {
                        if !parent.as_os_str().is_empty() {
                            fs::create_dir_all(parent)?;
                        }
                    }
                    fs::write(out_path, &pretty)?;
                }
                if let Some(run_id) = push_run_id {
                    let rcpt = push_one_bundle(
                        run_id,
                        comparison.clone(),
                        "lupine-rust-lammps-plugin-v0.6.0",
                    )
                    .await?;
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&json!({
                            "pushed_run_id": rcpt.get("pushed_run_id"),
                            "task_id": rcpt.get("task_id"),
                            "output_sha256": rcpt.get("output_sha256"),
                            "run_status": rcpt.get("run_status"),
                            "summary": comparison.get("summary"),
                        }))?
                    );
                } else {
                    println!("{pretty}");
                }
            }
            if let Some(ref mut ws) = ws_server {
                if on_site_ws_once {
                    ws.wait_for_final_delivery(Duration::from_secs(30))?;
                }
                ws.shutdown();
            }
        }
        Commands::FitCalm {
            input,
            thermo,
            output,
            rcut_a,
            n_basis,
            alpha_ridge,
        } => {
            let receipt = fit_and_write_calm_sidecar(
                &input,
                thermo.as_deref(),
                &output,
                rcut_a,
                n_basis,
                alpha_ridge,
            )?;
            println!("{}", serde_json::to_string_pretty(&receipt)?);
        }
        Commands::Qualify {
            auth,
            input,
            thermo,
            calm_model,
            profile,
            simulator_label,
            model_label,
            comparison_id,
            calm_gamma_limit,
            min_distance_a,
            output,
            on_site_traj,
            on_site_ws,
            on_site_ws_once,
            push_run_id,
        } => {
            let calm_sidecar = calm_model
                .as_deref()
                .map(byo_trajectory::load_calm_sidecar_file)
                .transpose()?;
            let mut ws_server = match on_site_ws.as_deref() {
                Some(addr) => {
                    let srv = lammps_plugin::OnSiteLoopbackWsServer::bind(addr, None)?;
                    eprintln!("{}", srv.fragment());
                    Some(srv)
                }
                None => None,
            };
            let capture_on_site = on_site_traj.is_some() || ws_server.is_some();
            let cfg = byo_trajectory::ByoQualifyConfig {
                profile,
                simulator_label,
                model_label,
                comparison_id,
                calm_gamma_limit,
                min_distance_a,
                calm_sidecar,
                wall_ms: 0.0,
                is_final: true,
                actively_halted_child: false,
            };
            let qualified = byo_trajectory::qualify_trajectory_file(
                &input,
                thermo.as_deref(),
                &cfg,
                capture_on_site,
            )?;
            byo_trajectory::assert_valid_simulator_comparison_doc(&qualified.comparison_doc)?;
            if let Some(lptraj_bytes) = qualified.lptraj_bytes {
                if let Some(ref traj_path) = on_site_traj {
                    lammps_plugin::write_lptraj_atomic_0600(traj_path, &lptraj_bytes)?;
                }
                if let Some(ref ws) = ws_server {
                    ws.publish(lptraj_bytes, true);
                }
            }
            let pretty = serde_json::to_string_pretty(&qualified.comparison_doc)?;
            write_pretty_json_output(output.as_deref(), &pretty)?;

            if let Some(run_id) = push_run_id {
                let rcpt = push_simulator_comparison_bundle(
                    &client,
                    &auth,
                    run_id,
                    qualified.comparison_doc.clone(),
                    "lupine-rust-byo-qualify-v0.9.0",
                )
                .await?;
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "pushed_run_id": rcpt.get("pushed_run_id"),
                        "task_id": rcpt.get("task_id"),
                        "output_sha256": rcpt.get("output_sha256"),
                        "run_status": rcpt.get("run_status"),
                        "summary": qualified.comparison_doc.get("summary"),
                    }))?
                );
            } else {
                println!("{pretty}");
            }

            if let Some(ref mut ws) = ws_server {
                if on_site_ws_once {
                    ws.wait_for_final_delivery(Duration::from_secs(30))?;
                }
                ws.shutdown();
            }
        }
        Commands::Watch {
            auth,
            input,
            thermo,
            calm_model,
            profile,
            simulator_label,
            model_label,
            comparison_id,
            poll_ms,
            idle_timeout_ms,
            max_frames,
            calm_gamma_limit,
            min_distance_a,
            halt_file,
            output,
            on_site_traj,
            on_site_ws,
            on_site_ws_once,
            push_run_id,
            stream_live,
            stream_every_steps,
        } => {
            if max_frames == Some(0) {
                bail!("--max-frames must be >= 1 when specified");
            }
            let calm_sidecar = calm_model
                .as_deref()
                .map(byo_trajectory::load_calm_sidecar_file)
                .transpose()?;
            let has_calm_sidecar = calm_sidecar.is_some();
            let mut ws_server = match on_site_ws.as_deref() {
                Some(addr) => {
                    let srv = lammps_plugin::OnSiteLoopbackWsServer::bind(addr, None)?;
                    eprintln!("{}", srv.fragment());
                    Some(srv)
                }
                None => None,
            };
            let capture_on_site = on_site_traj.is_some() || ws_server.is_some();
            if stream_live && push_run_id.is_none() && !capture_on_site {
                bail!(
                    "--push-run-id <BASE_ID> is required when --stream-live is set without --on-site-ws/--on-site-traj"
                );
            }

            let t0 = std::time::Instant::now();
            let mut last_byte_activity = std::time::Instant::now();
            let filename = input
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("trajectory")
                .to_owned();
            let mut reader =
                lupine_atomistic::IncrementalTrajectoryReader::new(input.clone(), thermo.clone());
            let mut qualifier =
                lupine_atomistic::IncrementalQualifier::new(lupine_atomistic::QualifierConfig {
                    filename,
                    format: lupine_atomistic::AtomisticFormat::ExtendedXyz,
                    profile: profile.to_problem_profile(),
                    simulator_label,
                    model_label,
                    comparison_id,
                    calm_gamma_limit,
                    min_distance_a,
                    neighbor_cutoff_a: 5.0,
                    calm_sidecar,
                    capture_on_site_frames: capture_on_site,
                    actively_halted_child: false,
                });
            let mut halt_written = false;
            let mut live_receipts: Vec<Value> = Vec::new();
            let mut pushed_init = false;
            let mut latest_step_no = 1_usize;
            let stride = stream_every_steps.max(1);

            loop {
                let (new_bytes, new_frames) = reader.poll_file(true).map_err(|e| anyhow!("{e}"))?;
                if new_bytes {
                    last_byte_activity = std::time::Instant::now();
                }
                if let Some(fmt) = reader.format() {
                    qualifier.set_format(fmt);
                }

                let mut pushed_this_tick = 0_usize;
                let mut just_breached = false;
                for mut frame in new_frames {
                    if max_frames.is_some_and(|m| qualifier.frame_count() >= m) {
                        break;
                    }
                    if has_calm_sidecar {
                        frame.explicit_calm_gamma = None;
                    }
                    let audit = qualifier.push_frame(frame).map_err(|e| anyhow!("{e}"))?;
                    pushed_this_tick += 1;
                    latest_step_no = (audit.step as usize).max(1);
                    if let Some(ref breach) = audit.newly_triggered_breach {
                        if !halt_written {
                            halt_written = true;
                            just_breached = true;
                            if let Some(ref hpath) = halt_file {
                                byo_trajectory::write_halt_receipt_atomic(hpath, breach, &input)?;
                            }
                        }
                    }
                    if halt_written && halt_file.is_some() {
                        break;
                    }
                }

                if pushed_this_tick > 0 {
                    let need_cloud_snap = stream_live
                        && push_run_id.is_some()
                        && (!pushed_init
                            || just_breached
                            || qualifier.frame_count().is_multiple_of(stride));
                    if capture_on_site || need_cloud_snap {
                        let wall_ms = t0.elapsed().as_secs_f64() * 1000.0;
                        let snap_report = qualifier
                            .build_report(false, wall_ms)
                            .map_err(|e| anyhow!("{e}"))?;
                        let snap = byo_trajectory::finalize_qualification_report(
                            snap_report,
                            capture_on_site,
                        )?;
                        if let Some(lptraj_bytes) = snap.lptraj_bytes {
                            if let Some(ref traj_path) = on_site_traj {
                                lammps_plugin::write_lptraj_atomic_0600(traj_path, &lptraj_bytes)?;
                            }
                            if let Some(ref ws) = ws_server {
                                ws.publish(lptraj_bytes, false);
                            }
                        }
                        if need_cloud_snap {
                            if let Some(ref base_rid) = push_run_id {
                                let suffix = if just_breached {
                                    "-iv"
                                } else if !pushed_init {
                                    "-init"
                                } else {
                                    ""
                                };
                                pushed_init = true;
                                let rid = format!("{base_rid}-s{latest_step_no:04}{suffix}");
                                let rcpt = push_simulator_comparison_bundle(
                                    &client,
                                    &auth,
                                    rid,
                                    snap.comparison_doc,
                                    "lupine-rust-byo-watch-stream-v0.9.0",
                                )
                                .await?;
                                live_receipts.push(rcpt);
                            }
                        }
                    }

                    if (halt_written && halt_file.is_some())
                        || max_frames.is_some_and(|m| qualifier.frame_count() >= m)
                    {
                        break;
                    }
                }

                let idle_ms = last_byte_activity.elapsed().as_millis() as u64;
                if qualifier.frame_count() > 0 && idle_ms >= idle_timeout_ms {
                    break;
                }
                if qualifier.frame_count() == 0 && idle_ms >= idle_timeout_ms.max(1000) {
                    bail!(
                        "watch timed out after {} ms waiting for first complete frame in '{}'",
                        idle_timeout_ms,
                        input.display()
                    );
                }

                tokio::time::sleep(Duration::from_millis(poll_ms.max(10))).await;
            }

            if !(halt_written && halt_file.is_some())
                && max_frames.is_none_or(|m| qualifier.frame_count() < m)
            {
                let (_, eof_frames) = reader.poll_file(false).map_err(|e| anyhow!("{e}"))?;
                if let Some(fmt) = reader.format() {
                    qualifier.set_format(fmt);
                }
                for mut frame in eof_frames {
                    if max_frames.is_some_and(|m| qualifier.frame_count() >= m) {
                        break;
                    }
                    if has_calm_sidecar {
                        frame.explicit_calm_gamma = None;
                    }
                    let audit = qualifier.push_frame(frame).map_err(|e| anyhow!("{e}"))?;
                    latest_step_no = (audit.step as usize).max(1);
                    if let Some(ref breach) = audit.newly_triggered_breach {
                        if !halt_written {
                            halt_written = true;
                            if let Some(ref hpath) = halt_file {
                                byo_trajectory::write_halt_receipt_atomic(hpath, breach, &input)?;
                            }
                        }
                    }
                    if halt_written && halt_file.is_some() {
                        break;
                    }
                }
            }

            let final_report = qualifier
                .build_report(true, t0.elapsed().as_secs_f64() * 1000.0)
                .map_err(|e| anyhow!("{e}"))?;
            let final_out =
                byo_trajectory::finalize_qualification_report(final_report, capture_on_site)?;
            byo_trajectory::assert_valid_simulator_comparison_doc(&final_out.comparison_doc)?;
            if let Some(lptraj_bytes) = final_out.lptraj_bytes {
                if let Some(ref traj_path) = on_site_traj {
                    lammps_plugin::write_lptraj_atomic_0600(traj_path, &lptraj_bytes)?;
                }
                if let Some(ref ws) = ws_server {
                    ws.publish(lptraj_bytes, true);
                }
            }
            let pretty = serde_json::to_string_pretty(&final_out.comparison_doc)?;
            write_pretty_json_output(output.as_deref(), &pretty)?;

            if let Some(base_rid) = push_run_id {
                if stream_live {
                    let rid = format!("{base_rid}-s{latest_step_no:04}-final");
                    let rcpt = push_simulator_comparison_bundle(
                        &client,
                        &auth,
                        rid,
                        final_out.comparison_doc.clone(),
                        "lupine-rust-byo-watch-stream-v0.9.0",
                    )
                    .await?;
                    live_receipts.push(rcpt);
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&json!({
                            "stream_base_run_id": base_rid,
                            "checkpoints_pushed": live_receipts.len(),
                            "final_receipt": live_receipts.last(),
                            "summary": final_out.comparison_doc.get("summary"),
                        }))?
                    );
                } else {
                    let rcpt = push_simulator_comparison_bundle(
                        &client,
                        &auth,
                        base_rid,
                        final_out.comparison_doc.clone(),
                        "lupine-rust-byo-watch-v0.9.0",
                    )
                    .await?;
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&json!({
                            "pushed_run_id": rcpt.get("pushed_run_id"),
                            "task_id": rcpt.get("task_id"),
                            "output_sha256": rcpt.get("output_sha256"),
                            "run_status": rcpt.get("run_status"),
                            "summary": final_out.comparison_doc.get("summary"),
                        }))?
                    );
                }
            } else {
                println!("{pretty}");
            }

            if let Some(ref mut ws) = ws_server {
                if on_site_ws_once {
                    ws.wait_for_final_delivery(Duration::from_secs(30))?;
                }
                ws.shutdown();
            }
        }
        Commands::Exec {
            auth,
            watch,
            thermo,
            calm_model,
            profile,
            simulator_label,
            model_label,
            comparison_id,
            poll_ms,
            calm_gamma_limit,
            min_distance_a,
            no_kill_on_breach,
            halt_file,
            output,
            on_site_traj,
            on_site_ws,
            on_site_ws_once,
            push_run_id,
            stream_live,
            stream_every_steps,
            kill_grace_seconds,
            command,
        } => {
            if command.is_empty() {
                bail!("lupinectl exec requires a child command after `--`");
            }
            let calm_sidecar = calm_model
                .as_deref()
                .map(byo_trajectory::load_calm_sidecar_file)
                .transpose()?;
            let has_calm_sidecar = calm_sidecar.is_some();
            let mut ws_server = match on_site_ws.as_deref() {
                Some(addr) => {
                    let srv = lammps_plugin::OnSiteLoopbackWsServer::bind(addr, None)?;
                    eprintln!("{}", srv.fragment());
                    Some(srv)
                }
                None => None,
            };
            let capture_on_site = on_site_traj.is_some() || ws_server.is_some();
            if stream_live && push_run_id.is_none() && !capture_on_site {
                bail!(
                    "--push-run-id <BASE_ID> is required when --stream-live is set without --on-site-ws/--on-site-traj"
                );
            }

            let exec_scratch = ExecLogScratch::create()?;
            let stdout_file = fs::File::create(&exec_scratch.log_path)?;
            let stderr_file = stdout_file.try_clone()?;

            let t0 = std::time::Instant::now();
            let mut supervised_child = ipi_driver::SupervisedProcessGroup::spawn(
                &command,
                stdout_file,
                stderr_file,
                &[],
                kill_grace_seconds,
            )?;

            let filename = watch
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("trajectory")
                .to_owned();
            let mut reader =
                lupine_atomistic::IncrementalTrajectoryReader::new(watch.clone(), thermo.clone());
            let mut qualifier =
                lupine_atomistic::IncrementalQualifier::new(lupine_atomistic::QualifierConfig {
                    filename,
                    format: lupine_atomistic::AtomisticFormat::ExtendedXyz,
                    profile: profile.to_problem_profile(),
                    simulator_label,
                    model_label,
                    comparison_id,
                    calm_gamma_limit,
                    min_distance_a,
                    neighbor_cutoff_a: 5.0,
                    calm_sidecar,
                    capture_on_site_frames: capture_on_site,
                    actively_halted_child: !no_kill_on_breach,
                });
            let mut breach_handled = false;
            let mut actively_killed = false;
            let mut child_exit_status: Option<std::process::ExitStatus> = None;
            let mut live_receipts: Vec<Value> = Vec::new();
            let mut pushed_init = false;
            let mut latest_step_no = 1_usize;
            let stride = stream_every_steps.max(1);

            loop {
                let (_, new_frames) = reader.poll_file(true).map_err(|e| anyhow!("{e}"))?;
                if let Some(fmt) = reader.format() {
                    qualifier.set_format(fmt);
                }

                let mut pushed_this_tick = 0_usize;
                let mut just_breached = false;
                for mut frame in new_frames {
                    if has_calm_sidecar {
                        frame.explicit_calm_gamma = None;
                    }
                    let audit = qualifier.push_frame(frame).map_err(|e| anyhow!("{e}"))?;
                    pushed_this_tick += 1;
                    latest_step_no = (audit.step as usize).max(1);
                    if let Some(ref breach) = audit.newly_triggered_breach {
                        if !breach_handled {
                            breach_handled = true;
                            just_breached = true;
                            if let Some(ref hpath) = halt_file {
                                byo_trajectory::write_halt_receipt_atomic(hpath, breach, &watch)?;
                            }
                            if !no_kill_on_breach {
                                child_exit_status = supervised_child.terminate_group();
                                actively_killed = true;
                                break;
                            }
                        }
                    }
                }

                if pushed_this_tick > 0 {
                    let need_cloud_snap = stream_live
                        && push_run_id.is_some()
                        && (!pushed_init
                            || just_breached
                            || qualifier.frame_count().is_multiple_of(stride));
                    if capture_on_site || need_cloud_snap {
                        let wall_ms = t0.elapsed().as_secs_f64() * 1000.0;
                        let snap_report = qualifier
                            .build_report(false, wall_ms)
                            .map_err(|e| anyhow!("{e}"))?;
                        let snap = byo_trajectory::finalize_qualification_report(
                            snap_report,
                            capture_on_site,
                        )?;
                        if let Some(lptraj_bytes) = snap.lptraj_bytes {
                            if let Some(ref traj_path) = on_site_traj {
                                lammps_plugin::write_lptraj_atomic_0600(traj_path, &lptraj_bytes)?;
                            }
                            if let Some(ref ws) = ws_server {
                                ws.publish(lptraj_bytes, false);
                            }
                        }
                        if need_cloud_snap {
                            if let Some(ref base_rid) = push_run_id {
                                let suffix = if just_breached {
                                    "-iv"
                                } else if !pushed_init {
                                    "-init"
                                } else {
                                    ""
                                };
                                pushed_init = true;
                                let rid = format!("{base_rid}-s{latest_step_no:04}{suffix}");
                                let rcpt = push_simulator_comparison_bundle(
                                    &client,
                                    &auth,
                                    rid,
                                    snap.comparison_doc,
                                    "lupine-rust-byo-exec-stream-v0.9.0",
                                )
                                .await?;
                                live_receipts.push(rcpt);
                            }
                        }
                    }

                    if actively_killed {
                        break;
                    }
                }

                if let Some(status) = supervised_child.try_wait()? {
                    child_exit_status = Some(status);
                    break;
                }

                tokio::time::sleep(Duration::from_millis(poll_ms.max(10))).await;
            }

            // Harvest any final complete frames flushed before normal child exit (when actively killed
            // on breach, discard any mid-flush or post-breach trailing bytes).
            if !actively_killed {
                let (_, trailing_frames) = reader.poll_file(false).map_err(|e| anyhow!("{e}"))?;
                if let Some(fmt) = reader.format() {
                    qualifier.set_format(fmt);
                }
                for mut frame in trailing_frames {
                    if has_calm_sidecar {
                        frame.explicit_calm_gamma = None;
                    }
                    let audit = qualifier.push_frame(frame).map_err(|e| anyhow!("{e}"))?;
                    latest_step_no = (audit.step as usize).max(1);
                    if let Some(ref breach) = audit.newly_triggered_breach {
                        if !breach_handled {
                            breach_handled = true;
                            if let Some(ref hpath) = halt_file {
                                byo_trajectory::write_halt_receipt_atomic(hpath, breach, &watch)?;
                            }
                        }
                    }
                }
            }

            if qualifier.frame_count() == 0 {
                let log_tail = exec_scratch.read_tail(2048);
                let status_desc = child_exit_status
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "terminated".to_string());
                bail!(
                    "supervised child command '{}' exited ({status_desc}) with 0 complete trajectory frames in '{}'{}",
                    command[0],
                    watch.display(),
                    if log_tail.is_empty() {
                        String::new()
                    } else {
                        format!(": {log_tail}")
                    }
                );
            }

            let final_report = qualifier
                .build_report(true, t0.elapsed().as_secs_f64() * 1000.0)
                .map_err(|e| anyhow!("{e}"))?;
            let final_out =
                byo_trajectory::finalize_qualification_report(final_report, capture_on_site)?;
            byo_trajectory::assert_valid_simulator_comparison_doc(&final_out.comparison_doc)?;

            if let Some(lptraj_bytes) = final_out.lptraj_bytes {
                if let Some(ref traj_path) = on_site_traj {
                    lammps_plugin::write_lptraj_atomic_0600(traj_path, &lptraj_bytes)?;
                }
                if let Some(ref ws) = ws_server {
                    ws.publish(lptraj_bytes, true);
                }
            }
            let pretty = serde_json::to_string_pretty(&final_out.comparison_doc)?;
            write_pretty_json_output(output.as_deref(), &pretty)?;

            if let Some(base_rid) = push_run_id {
                if stream_live {
                    let rid = format!("{base_rid}-s{latest_step_no:04}-final");
                    let rcpt = push_simulator_comparison_bundle(
                        &client,
                        &auth,
                        rid,
                        final_out.comparison_doc.clone(),
                        "lupine-rust-byo-exec-stream-v0.9.0",
                    )
                    .await?;
                    live_receipts.push(rcpt);
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&json!({
                            "stream_base_run_id": base_rid,
                            "checkpoints_pushed": live_receipts.len(),
                            "final_receipt": live_receipts.last(),
                            "summary": final_out.comparison_doc.get("summary"),
                        }))?
                    );
                } else {
                    let rcpt = push_simulator_comparison_bundle(
                        &client,
                        &auth,
                        base_rid,
                        final_out.comparison_doc.clone(),
                        "lupine-rust-byo-exec-v0.9.0",
                    )
                    .await?;
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&json!({
                            "pushed_run_id": rcpt.get("pushed_run_id"),
                            "task_id": rcpt.get("task_id"),
                            "output_sha256": rcpt.get("output_sha256"),
                            "run_status": rcpt.get("run_status"),
                            "summary": final_out.comparison_doc.get("summary"),
                        }))?
                    );
                }
            } else {
                println!("{pretty}");
            }

            if let Some(ref mut ws) = ws_server {
                if on_site_ws_once {
                    ws.wait_for_final_delivery(Duration::from_secs(30))?;
                }
                ws.shutdown();
            }
        }
        Commands::ServeIpi {
            auth,
            integrator_unix,
            integrator_tcp,
            integrator_wait_seconds,
            engine_accept_seconds,
            unix,
            tcp,
            species,
            template,
            calm_model,
            calm_gamma_limit,
            min_distance_a,
            fast_unix,
            fast_tcp,
            certified_unix,
            certified_tcp,
            builtin_potential,
            rigid_ion_model,
            relabel_dir,
            max_steps,
            start_paused,
            profile,
            simulator_label,
            model_label,
            comparison_id,
            output,
            on_site_traj,
            on_site_ws,
            on_site_ws_once,
            push_run_id,
            stream_live,
            stream_every_steps,
            spawn,
            kill_grace_seconds,
            command,
        } => {
            if unix.is_some() || tcp.is_some() {
                bail!(
                    "serve-ipi no longer listens for a simulator on --unix/--tcp. In i-PI the integrator \
                     (i-PI, ASE SocketIOCalculator) is the server: point serve-ipi at it with \
                     --integrator-unix NAME or --integrator-tcp HOST:PORT, and let engines such as \
                     LAMMPS `fix 1 all ipi lupine 31415 unix` connect to --fast-unix lupine"
                );
            }
            if spawn && command.is_empty() {
                bail!("--spawn requires a child command after `--`");
            }
            if !spawn && !command.is_empty() {
                bail!("a trailing command was given without --spawn");
            }
            let integrator = ipi_driver::IpiEndpointSpec::from_flag_pair(
                "integrator",
                integrator_unix.as_deref(),
                integrator_tcp.as_deref(),
            )?;
            if integrator.is_none() {
                bail!(
                    "serve-ipi needs --integrator-unix NAME|PATH or --integrator-tcp HOST:PORT \
                     (the i-PI server run by i-PI or ASE SocketIOCalculator)"
                );
            }
            let fast_endpoint = ipi_driver::IpiEndpointSpec::from_flag_pair(
                "fast",
                fast_unix.as_deref(),
                fast_tcp.as_deref(),
            )?;
            let certified_endpoint = ipi_driver::IpiEndpointSpec::from_flag_pair(
                "certified",
                certified_unix.as_deref(),
                certified_tcp.as_deref(),
            )?;

            let mut ws_server = match on_site_ws.as_deref() {
                Some(addr) => {
                    let srv = ipi_driver::BidirectionalIpiWsServer::bind(addr, None)?;
                    eprintln!("{}", srv.fragment());
                    Some(srv)
                }
                None => None,
            };
            let capture_on_site = on_site_traj.is_some() || ws_server.is_some();
            if stream_live && push_run_id.is_none() && !capture_on_site {
                bail!(
                    "--push-run-id <BASE_ID> is required when --stream-live is set without --on-site-ws/--on-site-traj"
                );
            }

            let serve_cfg = ipi_driver::ServeIpiConfig {
                integrator,
                integrator_wait_seconds,
                engine_accept_seconds,
                species_spec: species,
                template_path: template,
                calm_model_path: calm_model,
                tau_refuse: calm_gamma_limit,
                min_distance_a,
                fast_endpoint,
                certified_endpoint,
                builtin_potential,
                rigid_ion_model_path: rigid_ion_model,
                relabel_dir,
                max_steps,
                start_paused,
                profile,
                simulator_label,
                model_label,
                comparison_id,
                spawn_command: command,
                kill_grace_seconds,
            };

            let stride = stream_every_steps.max(1);
            let mut staged_live_snaps: Vec<(usize, Value)> = Vec::new();
            let session_out = ipi_driver::run_serve_ipi_session(
                &serve_cfg,
                ws_server.as_ref(),
                on_site_traj.as_deref(),
                capture_on_site,
                |step_count, snap_doc, _lpt2_opt| {
                    if stream_live
                        && push_run_id.is_some()
                        && (step_count == 1 || step_count.is_multiple_of(stride))
                    {
                        staged_live_snaps.push((step_count, snap_doc.clone()));
                    }
                    Ok(())
                },
            )?;

            byo_trajectory::assert_valid_simulator_comparison_doc(&session_out.comparison_doc)?;
            let mut pretty = serde_json::to_string_pretty(&session_out.comparison_doc)?;
            pretty.push('\n');
            if let Some(ref out_path) = output {
                byo_trajectory::write_utf8_atomic_0600(out_path, &pretty)?;
            }

            if let Some(base_rid) = push_run_id {
                if stream_live {
                    let mut receipts = Vec::with_capacity(staged_live_snaps.len() + 1);
                    for (idx, (step_no, snap)) in staged_live_snaps.into_iter().enumerate() {
                        let suffix = if idx == 0 { "-init" } else { "" };
                        let rid = format!("{base_rid}-s{step_no:04}{suffix}");
                        let rcpt = push_simulator_comparison_bundle(
                            &client,
                            &auth,
                            rid,
                            snap,
                            "lupine-rust-ipi-guard-stream-v1.0.0",
                        )
                        .await?;
                        receipts.push(rcpt);
                    }
                    let final_rid =
                        format!("{base_rid}-s{:04}-final", session_out.steps_executed.max(1));
                    let final_rcpt = push_simulator_comparison_bundle(
                        &client,
                        &auth,
                        final_rid,
                        session_out.comparison_doc.clone(),
                        "lupine-rust-ipi-guard-stream-v1.0.0",
                    )
                    .await?;
                    receipts.push(final_rcpt);
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&json!({
                            "stream_base_run_id": base_rid,
                            "checkpoints_pushed": receipts.len(),
                            "final_receipt": receipts.last(),
                            "relabel_snapshots_saved": session_out.relabel_snapshots_saved,
                            "summary": session_out.comparison_doc.get("summary"),
                        }))?
                    );
                } else {
                    let rcpt = push_simulator_comparison_bundle(
                        &client,
                        &auth,
                        base_rid,
                        session_out.comparison_doc.clone(),
                        "lupine-rust-ipi-guard-v1.0.0",
                    )
                    .await?;
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&json!({
                            "pushed_run_id": rcpt.get("pushed_run_id"),
                            "task_id": rcpt.get("task_id"),
                            "output_sha256": rcpt.get("output_sha256"),
                            "run_status": rcpt.get("run_status"),
                            "relabel_snapshots_saved": session_out.relabel_snapshots_saved,
                            "summary": session_out.comparison_doc.get("summary"),
                        }))?
                    );
                }
            } else {
                print!("{pretty}");
            }

            if let Some(ref mut ws) = ws_server {
                if on_site_ws_once {
                    ws.wait_for_final_delivery(Duration::from_secs(30))?;
                }
                ws.shutdown();
            }
        }
    }
    Ok(())
}

struct ExecLogScratch {
    dir: PathBuf,
    log_path: PathBuf,
}

impl ExecLogScratch {
    fn create() -> Result<Self> {
        let base = env::temp_dir();
        let dir = base.join(format!("lupinectl-exec-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir)?;
        let log_path = dir.join("child.log");
        Ok(Self { dir, log_path })
    }

    fn read_tail(&self, max_bytes: usize) -> String {
        let Ok(bytes) = fs::read(&self.log_path) else {
            return String::new();
        };
        let start = bytes.len().saturating_sub(max_bytes);
        String::from_utf8_lossy(&bytes[start..]).trim().to_string()
    }
}

impl Drop for ExecLogScratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn fit_and_write_calm_sidecar(
    input: &Path,
    thermo: Option<&Path>,
    output: &Path,
    rcut_a: f64,
    n_basis: usize,
    alpha_ridge: f64,
) -> Result<Value> {
    let (model, n_frames, _fmt) =
        byo_trajectory::fit_calm_sidecar_file(input, thermo, rcut_a, n_basis, alpha_ridge)?;
    let mut pretty = model.to_json_pretty().map_err(|e| anyhow!("{e}"))?;
    pretty.push('\n');
    byo_trajectory::write_utf8_atomic_0600(output, &pretty)?;
    Ok(json!({
        "schema": model.schema,
        "output": output.display().to_string(),
        "n_frames": n_frames,
        "n_basis": n_basis,
        "rcut_a": model.rcut_a,
        "tau_shifted": model.tau_shifted,
    }))
}

fn write_pretty_json_output(out_path: Option<&Path>, pretty: &str) -> Result<()> {
    if let Some(path) = out_path {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        fs::write(path, pretty)?;
    }
    Ok(())
}

async fn push_simulator_comparison_bundle(
    client: &Client,
    auth_ref: &AuthArgs,
    run_id: String,
    snap: Value,
    rev: &'static str,
) -> Result<Value> {
    byo_trajectory::assert_valid_simulator_comparison_doc(&snap)?;
    let base = resolve_worker_url(auth_ref)?;
    let manifest_bytes = lammps_plugin::build_simulator_comparison_manifest(&snap)?;
    let input_sha = sha256_hex(&manifest_bytes);
    let parts = parse_part_definitions("1", 1)?;
    let fixture_id = snap
        .get("comparison_id")
        .and_then(Value::as_str)
        .unwrap_or("byo-trajectory-qualification");
    let spec = build_task_spec_json(
        "simulator-comparison-audit@v1",
        fixture_id,
        "0000000000000000000000000000000000000000",
        &input_sha,
        rev,
        &input_sha,
        0,
        &parts,
    )?;
    let _ = send_operator_json(
        client,
        Method::POST,
        &format!("{base}/research/durable-runs"),
        auth_ref,
        Some(&json!({
            "run_id": run_id,
            "max_concurrent_claims": 1,
            "input_base64": BASE64.encode(&manifest_bytes),
            "spec": spec,
        })),
    )
    .await?;
    let dev_json = json!({
        "runtime": "lupinectl-byo-rust-guard",
        "device_kind": "cpu",
        "cuda_used": false,
        "gpu_name": snap.get("hardware_label").and_then(Value::as_str).unwrap_or("CPU"),
        "compute_capability": null,
        "cuda_driver_version": null,
        "vram_mib": null,
        "ptx_sha256": null,
        "kernel_elapsed_us": null,
        "dtype_assertions": ["fp64_subtract_first_energy", "mic_trapezoid_work_audit", "fail_closed_rmin_calm_guard"],
    });
    let grant = send_operator_json(
        client,
        Method::POST,
        &format!("{base}/research/durable-runs/{run_id}/grants"),
        auth_ref,
        Some(&json!({
            "session_id": "lupinectl-byo-rust-session",
            "runner_revision": rev,
            "environment_digest": format!("sha256:{input_sha}"),
            "ttl_seconds": 900,
            "device": dev_json,
        })),
    )
    .await?;
    let session_tok = grant
        .get("session_token")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("missing session_token from grant"))?;
    let claim_res = client
        .post(format!(
            "{base}/research/durable-runs/{run_id}/parts/A/claim"
        ))
        .bearer_auth(session_tok)
        .json(&json!({
            "lease_seconds": 300,
            "runner_revision": rev,
            "device": dev_json,
        }))
        .send()
        .await?;
    if !claim_res.status().is_success() {
        bail!("claim failed: {}", claim_res.text().await?);
    }
    let claim_val: Value = claim_res.json().await?;
    let attempt_id = claim_val
        .get("attempt")
        .and_then(|a| a.get("attempt_id"))
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("missing attempt_id from claim"))?;
    let payload_bytes = serde_json::to_vec(&snap)?;
    let out_sha = sha256_hex(&payload_bytes);
    let sub_res = client
        .post(format!(
            "{base}/research/durable-runs/{run_id}/parts/A/submit"
        ))
        .bearer_auth(session_tok)
        .json(&json!({
            "attempt_id": attempt_id,
            "output_sha256": out_sha,
            "bytes_base64": BASE64.encode(&payload_bytes),
            "runner_revision": rev,
            "device": dev_json,
        }))
        .send()
        .await?;
    if !sub_res.status().is_success() {
        bail!("submit failed: {}", sub_res.text().await?);
    }
    let sub_val: Value = sub_res.json().await?;
    Ok(json!({
        "pushed_run_id": run_id,
        "task_id": "simulator-comparison-audit@v1",
        "output_sha256": out_sha,
        "run_status": sub_val.get("run_status"),
    }))
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("failed starting Tokio runtime")?;
    rt.block_on(run_async(cli))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn part_definitions_auto_split_and_explicit_ranges_enforce_contiguous_partition() {
        let auto = parse_part_definitions("2", 1238).unwrap();
        assert_eq!(
            auto,
            vec![
                PartDef {
                    part_id: "A".into(),
                    part_index: 0,
                    start_row: 0,
                    end_row: 619
                },
                PartDef {
                    part_id: "B".into(),
                    part_index: 1,
                    start_row: 619,
                    end_row: 1238
                },
            ]
        );

        let explicit = parse_part_definitions("P0:0..2,P1:2..5", 5).unwrap();
        assert_eq!(explicit.len(), 2);
        assert_eq!(explicit[1].part_id, "P1");

        // Gap or incomplete coverage must fail closed
        assert!(parse_part_definitions("A:0..2,B:3..5", 5).is_err());
        assert!(parse_part_definitions("A:0..4", 5).is_err());
    }

    #[test]
    fn tenant_config_generator_writes_0600_tokens_and_hashed_worker_secret() {
        let dir = env::temp_dir().join(format!("lupinectl-tenant-test-{}", uuid::Uuid::new_v4()));
        let res = generate_tenant_config(&["lab-alpha".into(), "lab-beta".into()], &dir).unwrap();
        assert_eq!(res["tenants_provisioned"], 2);

        let alpha_tok = fs::read_to_string(dir.join("lab-alpha.token")).unwrap();
        let alpha_tok = alpha_tok.trim();
        assert!(alpha_tok.starts_with("lptenant_") && alpha_tok.len() > 40);

        let secret_raw =
            fs::read_to_string(dir.join("durable_tenant_tokens.worker_secret.json")).unwrap();
        assert!(
            !secret_raw.contains(alpha_tok),
            "worker secret must store only SHA-256 digests"
        );
        let secret_map: BTreeMap<String, String> = serde_json::from_str(&secret_raw).unwrap();
        let expected_key = format!("sha256:{}", sha256_hex(alpha_tok.as_bytes()));
        assert_eq!(
            secret_map.get(&expected_key).map(String::as_str),
            Some("lab-alpha")
        );

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(dir.join("lab-alpha.token"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn count_input_rows_and_spec_builder_cover_all_three_allowlisted_workloads() {
        let csv = b"h1,h2\n1,2\n3,4\n5,6\n";
        assert_eq!(
            count_task_input_rows("bounded-simulation-batch@v1", csv).unwrap(),
            3
        );

        let partner = serde_json::to_vec(&json!({
            "schema": "dev.lupine.partner-eval-manifest/v1",
            "records": [{"record_id": "a"}, {"record_id": "b"}]
        }))
        .unwrap();
        assert_eq!(
            count_task_input_rows("partner-summary-evaluation@v1", &partner).unwrap(),
            2
        );

        let parts = parse_part_definitions("2", 2).unwrap();
        let spec = build_task_spec_json(
            "partner-summary-evaluation@v1",
            "fix-1",
            "315c17b4526dd5cd29d1c1e70524d8cbfb68152e",
            &"a".repeat(64),
            "rev-1",
            &"b".repeat(64),
            0,
            &parts,
        )
        .unwrap();
        assert_eq!(spec["entrypoint"], "lupine.partner.on_site_summary_v1");
    }

    #[test]
    fn colab_status_parser_reads_nested_ccu_and_runtimes_fail_closed() {
        let busy = br#"{
          "ccu": {
            "paidComputeUnitsBalance": 5096.49,
            "consumptionRateHourly": 12.32,
            "assignmentsCount": 2
          },
          "runtimes": [{"name": "runtimes/r-1"}, {"name": "runtimes/r-2"}],
          "session": null
        }"#;
        let parsed = parse_colab_status_bytes(busy).unwrap();
        assert_eq!(parsed.active_runtimes, 2);
        assert!((parsed.consumption_rate_hourly - 12.32).abs() < 1e-9);
        assert!((parsed.available_ccu - 5096.49).abs() < 1e-6);

        let idle = br#"{
          "ccu": {
            "paidComputeUnitsBalance": 5096.0,
            "consumptionRateHourly": 0.0,
            "assignmentsCount": 0
          },
          "runtimes": []
        }"#;
        let parsed_idle = parse_colab_status_bytes(idle).unwrap();
        assert_eq!(parsed_idle.active_runtimes, 0);
        assert_eq!(parsed_idle.consumption_rate_hourly, 0.0);

        // Missing ccu must fail closed rather than silently defaulting to 0 active runtimes!
        assert!(parse_colab_status_bytes(b"{}").is_err());
    }

    #[test]
    fn simulator_comparison_spec_and_lammps_profile_detection_work() {
        let parts = parse_part_definitions("1", 1).unwrap();
        let spec = build_task_spec_json(
            "simulator-comparison-audit@v1",
            "lammps-cu-pka-cascade-nve",
            "ebf3c1b",
            &"a".repeat(64),
            "rev-1",
            &"a".repeat(64),
            0,
            &parts,
        )
        .unwrap();
        assert_eq!(
            spec["entrypoint"],
            "lupine.simulator.side_by_side_comparison_v1"
        );

        let (prof_min, key_min, _, _, _) = lammps_plugin::resolve_lammps_profile(
            lammps_plugin::LammpsProblemProfile::Auto,
            "units metal\nminimize 1e-4 1e-3 50 200\n",
        );
        assert_eq!((prof_min, key_min), ("relaxation", "f_max_ev_per_a"));

        let (prof_nve, key_nve, _, _, _) = lammps_plugin::resolve_lammps_profile(
            lammps_plugin::LammpsProblemProfile::Auto,
            "units metal\nfix 1 all nve\nrun 20\n",
        );
        assert_eq!(
            (prof_nve, key_nve),
            ("md_nve", "abs_energy_drift_mev_per_atom")
        );
    }

    #[test]
    fn compare_lammps_cli_accepts_hyphenated_lammps_args() {
        let cli = Cli::try_parse_from([
            "lupinectl",
            "compare-lammps",
            "--lammps-bin",
            "/content/lammps-grace/bin/lmp",
            "--kokkos-cuda",
            "--lammps-args",
            "-var model /root/.cache/grace/GRACE-2L-OMAT-medium-ft-E/kokkos.npz",
            "--input",
            "/content/in.cantor_grace_kokkos.lmp",
            "--calm-gamma-limit",
            "2.5",
        ])
        .expect("hyphenated --lammps-args must parse cleanly");
        match cli.command {
            Commands::CompareLammps {
                kokkos_cuda,
                lammps_args,
                ..
            } => {
                assert!(kokkos_cuda);
                assert_eq!(
                    lammps_args.as_deref(),
                    Some("-var model /root/.cache/grace/GRACE-2L-OMAT-medium-ft-E/kokkos.npz")
                );
            }
            other => panic!("unexpected command variant: {other:?}"),
        }

        let cli_onsite = Cli::try_parse_from([
            "lupinectl",
            "compare-lammps",
            "--on-site-traj",
            "/tmp/cu_recoil.lptraj",
            "--on-site-ws",
            "127.0.0.1:7491",
            "--on-site-ws-once",
        ])
        .expect("--on-site-traj / --on-site-ws / --on-site-ws-once must parse cleanly");
        match cli_onsite.command {
            Commands::CompareLammps {
                on_site_traj,
                on_site_ws,
                on_site_ws_once,
                ..
            } => {
                assert_eq!(
                    on_site_traj.as_deref(),
                    Some(Path::new("/tmp/cu_recoil.lptraj"))
                );
                assert_eq!(on_site_ws.as_deref(), Some("127.0.0.1:7491"));
                assert!(on_site_ws_once);
            }
            other => panic!("unexpected command variant: {other:?}"),
        }
    }

    struct TestScratchDir {
        path: PathBuf,
    }

    impl TestScratchDir {
        fn new(prefix: &str) -> Self {
            let base = env::temp_dir();
            let path = base.join(format!("{prefix}-{}", uuid::Uuid::new_v4()));
            fs::create_dir_all(&path).unwrap();
            Self { path }
        }
    }

    impl Drop for TestScratchDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn byo_qualify_watch_and_exec_cli_subcommands_parse_cleanly() {
        let q = Cli::try_parse_from([
            "lupinectl",
            "qualify",
            "--input",
            "/tmp/OUTCAR",
            "--profile",
            "neb-barrier",
            "--simulator-label",
            "vasp",
            "--model-label",
            "PBE+U",
            "--calm-gamma-limit",
            "2.25",
            "--min-distance-a",
            "1.50",
            "--output",
            "/tmp/out.lupine.json",
            "--on-site-traj",
            "/tmp/out.lptraj",
        ])
        .expect("qualify CLI should parse");
        match q.command {
            Commands::Qualify {
                profile,
                calm_gamma_limit,
                min_distance_a,
                ..
            } => {
                assert_eq!(profile, byo_trajectory::ByoProblemProfile::NebBarrier);
                assert!((calm_gamma_limit - 2.25).abs() < 1e-9);
                assert!((min_distance_a - 1.50).abs() < 1e-9);
            }
            other => panic!("expected Qualify, got {other:?}"),
        }

        let ex = Cli::try_parse_from([
            "lupinectl",
            "exec",
            "--watch",
            "/tmp/growing.extxyz",
            "--poll-ms",
            "50",
            "--min-distance-a",
            "1.45",
            "--halt-file",
            "/tmp/halt.json",
            "--",
            "/bin/sh",
            "-c",
            "echo running",
        ])
        .expect("exec CLI with `-- /bin/sh -c ...` should parse");
        match ex.command {
            Commands::Exec {
                poll_ms, command, ..
            } => {
                assert_eq!(poll_ms, 50);
                assert_eq!(command, vec!["/bin/sh", "-c", "echo running"]);
            }
            other => panic!("expected Exec, got {other:?}"),
        }
    }

    #[test]
    fn watch_command_tails_partial_frames_and_emits_receipt_and_0600_lptraj() {
        let scratch = TestScratchDir::new("lupinectl-watch-e2e");
        let traj_path = scratch.path.join("stream.extxyz");
        let out_json = scratch.path.join("watch_out.lupine.json");
        let out_lptraj = scratch.path.join("watch_out.lptraj");

        // Start with frame 1 complete and frame 2 half-written (no trailing newline on atom 1, missing atom 2)
        let initial = concat!(
            "2\n",
            "Lattice=\"6.0 0.0 0.0 0.0 6.0 0.0 0.0 0.0 6.0\" Properties=species:S:1:pos:R:3:forces:R:3 energy=-10.250000\n",
            "Cu 0.00 0.00 0.00  0.15 0.00 0.00\n",
            "Cu 2.55 0.00 0.00 -0.15 0.00 0.00\n",
            "2\n",
            "Lattice=\"6.0 0.0 0.0 0.0 6.0 0.0 0.0 0.0 6.0\" Properties=species:S:1:pos:R:3:forces:R:3 energy=-10.265000\n",
            "Cu 0.02 0.00"
        );
        fs::write(&traj_path, initial).unwrap();

        let traj_writer = traj_path.clone();
        let writer_handle = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(120));
            use std::io::Write as _;
            let mut f = fs::OpenOptions::new()
                .append(true)
                .open(&traj_writer)
                .unwrap();
            // Finish frame 2 and write complete frame 3
            f.write_all(
                concat!(
                    " 0.00  0.04 0.00 0.00\n",
                    "Cu 2.53 0.00 0.00 -0.04 0.00 0.00\n",
                    "2\n",
                    "Lattice=\"6.0 0.0 0.0 0.0 6.0 0.0 0.0 0.0 6.0\" Properties=species:S:1:pos:R:3:forces:R:3 energy=-10.270000\n",
                    "Cu 0.025 0.00 0.00  0.005 0.00 0.00\n",
                    "Cu 2.525 0.00 0.00 -0.005 0.00 0.00\n",
                )
                .as_bytes(),
            )
            .unwrap();
            f.flush().unwrap();
        });

        let cli = Cli::try_parse_from([
            "lupinectl",
            "watch",
            "--input",
            traj_path.to_str().unwrap(),
            "--poll-ms",
            "25",
            "--idle-timeout-ms",
            "350",
            "--max-frames",
            "3",
            "--output",
            out_json.to_str().unwrap(),
            "--on-site-traj",
            out_lptraj.to_str().unwrap(),
        ])
        .unwrap();

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(run_async(cli)).unwrap();
        writer_handle.join().unwrap();

        let doc: Value = serde_json::from_slice(&fs::read(&out_json).unwrap()).unwrap();
        byo_trajectory::assert_valid_simulator_comparison_doc(&doc).unwrap();
        assert_eq!(doc["passive_run"]["frames"].as_array().unwrap().len(), 3);

        let lpt_bytes = fs::read(&out_lptraj).unwrap();
        assert_eq!(&lpt_bytes[0..4], b"LPT2");
        assert!(lpt_bytes.len().is_multiple_of(4));
        let arch = lupine_protocol::UnifiedLptrajArchive::from_bytes(&lpt_bytes).unwrap();
        assert_eq!(arch.header.n_passive_frames, 3);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&out_lptraj).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
    }

    #[cfg(unix)]
    #[test]
    fn exec_actively_halts_child_on_core_overlap_and_emits_receipt_and_0600_lptraj() {
        let scratch = TestScratchDir::new("lupinectl-exec-e2e");
        let traj_path = scratch.path.join("child_md.extxyz");
        let halt_path = scratch.path.join("halt_receipt.json");
        let out_json = scratch.path.join("exec_out.lupine.json");
        let out_lptraj = scratch.path.join("exec_out.lptraj");
        let late_marker = scratch.path.join("should_never_exist_frame4.marker");

        // Child writes frames 1 & 2 safely (r_min ~ 2.50 A), then frame 3 with r_min = 0.85 A core overlap,
        // then sleeps 3s before attempting to write frame 4 + marker file.
        let sh_script = format!(
            concat!(
                "cat <<'EOF' > '{traj}'\n",
                "2\n",
                "Lattice=\"8.0 0.0 0.0 0.0 8.0 0.0 0.0 0.0 8.0\" Properties=species:S:1:pos:R:3:forces:R:3 energy=-8.420000\n",
                "Cu 0.00 0.00 0.00  0.20 0.00 0.00\n",
                "Cu 2.52 0.00 0.00 -0.20 0.00 0.00\n",
                "2\n",
                "Lattice=\"8.0 0.0 0.0 0.0 8.0 0.0 0.0 0.0 8.0\" Properties=species:S:1:pos:R:3:forces:R:3 energy=-8.435000\n",
                "Cu 0.03 0.00 0.00  0.10 0.00 0.00\n",
                "Cu 2.49 0.00 0.00 -0.10 0.00 0.00\n",
                "2\n",
                "Lattice=\"8.0 0.0 0.0 0.0 8.0 0.0 0.0 0.0 8.0\" Properties=species:S:1:pos:R:3:forces:R:3 energy=19.850000\n",
                "Cu 1.00 0.00 0.00 -42.0 0.00 0.00\n",
                "Cu 1.85 0.00 0.00  42.0 0.00 0.00\n",
                "EOF\n",
                "sleep 3\n",
                "echo late > '{marker}'\n",
                "cat <<'EOF' >> '{traj}'\n",
                "2\n",
                "Lattice=\"8.0 0.0 0.0 0.0 8.0 0.0 0.0 0.0 8.0\" Properties=species:S:1:pos:R:3:forces:R:3 energy=95.000000\n",
                "Cu 1.40 0.00 0.00 -99.0 0.00 0.00\n",
                "Cu 1.45 0.00 0.00  99.0 0.00 0.00\n",
                "EOF\n"
            ),
            traj = traj_path.display(),
            marker = late_marker.display(),
        );

        let t0 = std::time::Instant::now();
        let cli = Cli::try_parse_from([
            "lupinectl",
            "exec",
            "--watch",
            traj_path.to_str().unwrap(),
            "--poll-ms",
            "25",
            "--min-distance-a",
            "1.45",
            "--halt-file",
            halt_path.to_str().unwrap(),
            "--output",
            out_json.to_str().unwrap(),
            "--on-site-traj",
            out_lptraj.to_str().unwrap(),
            "--",
            "/bin/sh",
            "-c",
            &sh_script,
        ])
        .unwrap();

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(run_async(cli))
            .expect("exec must return Ok(()) when actively guarded and receipt emitted");
        let elapsed = t0.elapsed();

        assert!(
            elapsed < Duration::from_millis(2200),
            "exec should kill runaway child well before 3s sleep finishes (took {elapsed:?})"
        );
        assert!(
            !late_marker.exists(),
            "child must be halted before reaching post-sleep frame 4"
        );

        // Verify atomic halt receipt
        let halt_doc: Value = serde_json::from_slice(&fs::read(&halt_path).unwrap()).unwrap();
        assert_eq!(halt_doc["halted"], true);
        assert_eq!(halt_doc["frame_index"], 2);
        assert!((halt_doc["r_min_a"].as_f64().unwrap() - 0.85).abs() < 1e-4);

        // Verify qualification JSON receipt
        let doc: Value = serde_json::from_slice(&fs::read(&out_json).unwrap()).unwrap();
        lammps_plugin::assert_no_raw_coordinates_json(&doc).unwrap();
        byo_trajectory::assert_valid_simulator_comparison_doc(&doc).unwrap();
        assert_eq!(doc["passive_run"]["frames"].as_array().unwrap().len(), 3);
        assert!((doc["passive_run"]["min_pair_distance_a"].as_f64().unwrap() - 0.85).abs() < 1e-4);
        assert!(doc["active_run"]["min_pair_distance_a"].as_f64().unwrap() >= 1.45);
        assert_eq!(
            doc["active_run"]["termination_reason"],
            "active_guard_halted_before_core_overlap"
        );
        assert!(doc["summary"]["interventions_count"].as_u64().unwrap() >= 2);

        // Verify 0600 LPT2 .lptraj binary file
        let lpt_bytes = fs::read(&out_lptraj).unwrap();
        assert_eq!(&lpt_bytes[0..4], b"LPT2");
        assert!(lpt_bytes.len().is_multiple_of(4));
        let arch = lupine_protocol::UnifiedLptrajArchive::from_bytes(&lpt_bytes).unwrap();
        assert_eq!(arch.header.n_passive_frames, 3);
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&out_lptraj).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }

        // Verify crashing child with 0 trajectory frames fails closed with non-zero error
        let empty_traj = scratch.path.join("never_written.extxyz");
        let crash_cli = Cli::try_parse_from([
            "lupinectl",
            "exec",
            "--watch",
            empty_traj.to_str().unwrap(),
            "--poll-ms",
            "20",
            "--",
            "/bin/sh",
            "-c",
            "echo fatal_segfault >&2; exit 2",
        ])
        .unwrap();
        assert!(rt.block_on(run_async(crash_cli)).is_err());
    }

    #[test]
    fn fit_calm_subcommand_and_calm_model_qualify_watch_and_lpt2_high_step_roundtrip() {
        use std::fmt::Write as _;

        let scratch = TestScratchDir::new("lupinectl-calm-e2e");
        let ref_traj = scratch.path.join("cu32_ref_eq.extxyz");
        let calm_json = scratch.path.join("cu32.calm.json");
        let eval_traj = scratch.path.join("cu32_eval_high_step.extxyz");
        let qual_json = scratch.path.join("qual_calm.lupine.json");
        let qual_lptraj = scratch.path.join("qual_calm.lptraj");
        let watch_json = scratch.path.join("watch_calm.lupine.json");
        let watch_lptraj = scratch.path.join("watch_calm.lptraj");

        // Build 12 equilibrium thermal 32-atom FCC Cu frames (`a = 3.615 A`, `L = 7.23 A`)
        let a = 3.615_f64;
        let l = 2.0 * a;
        let basis = [
            [0.0_f64, 0.0, 0.0],
            [0.0, 0.5, 0.5],
            [0.5, 0.0, 0.5],
            [0.5, 0.5, 0.0],
        ];
        let mut ideal_pos = Vec::with_capacity(32);
        for ix in 0..2 {
            for iy in 0..2 {
                for iz in 0..2 {
                    for b in &basis {
                        ideal_pos.push([
                            (ix as f64 + b[0]) * a,
                            (iy as f64 + b[1]) * a,
                            (iz as f64 + b[2]) * a,
                        ]);
                    }
                }
            }
        }

        let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
        let mut rand_signed = || -> f64 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let u = ((seed >> 11) as f64) / ((1_u64 << 53) as f64);
            2.0 * u - 1.0
        };

        let mut ref_buf = String::new();
        for step in 0..12_u64 {
            let _ = writeln!(ref_buf, "32");
            let _ = writeln!(
                ref_buf,
                "Lattice=\"{l} 0.0 0.0 0.0 {l} 0.0 0.0 0.0 {l}\" Properties=species:S:1:pos:R:3 step={step} energy={:.6} pbc=\"T T T\"",
                -112.0 + 0.002 * (step as f64)
            );
            for p in &ideal_pos {
                let _ = writeln!(
                    ref_buf,
                    "Cu {:.6} {:.6} {:.6}",
                    p[0] + 0.02 * rand_signed(),
                    p[1] + 0.02 * rand_signed(),
                    p[2] + 0.02 * rand_signed()
                );
            }
        }
        fs::write(&ref_traj, &ref_buf).unwrap();

        // 1. Verify `lupinectl fit-calm` CLI parsing, fitting, atomic 0600 `.calm.json` write, and receipt schema
        let fit_cli = Cli::try_parse_from([
            "lupinectl",
            "fit-calm",
            "--input",
            ref_traj.to_str().unwrap(),
            "--output",
            calm_json.to_str().unwrap(),
            "--rcut-a",
            "3.5",
            "--n-basis",
            "8",
            "--alpha-ridge",
            "1e-4",
        ])
        .expect("fit-calm CLI must parse cleanly");
        match &fit_cli.command {
            Commands::FitCalm {
                rcut_a,
                n_basis,
                alpha_ridge,
                ..
            } => {
                assert!((*rcut_a - 3.5).abs() < 1e-12);
                assert_eq!(*n_basis, 8);
                assert!((*alpha_ridge - 1e-4).abs() < 1e-16);
            }
            other => panic!("expected FitCalm, got {other:?}"),
        }

        let fit_rcpt = fit_and_write_calm_sidecar(&ref_traj, None, &calm_json, 3.5, 8, 1e-4)
            .expect("fit_and_write_calm_sidecar must succeed");
        assert_eq!(fit_rcpt["schema"], "dev.lupine.calm-calibration/v1");
        assert_eq!(fit_rcpt["n_frames"], 12);
        assert_eq!(fit_rcpt["n_basis"], 8);
        assert!((fit_rcpt["rcut_a"].as_f64().unwrap() - 3.5).abs() < 1e-12);
        assert!(fit_rcpt["tau_shifted"].as_f64().unwrap() >= 1.0);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&calm_json).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, ".calm.json sidecar must be 0600");
        }
        let reloaded = byo_trajectory::load_calm_sidecar_file(&calm_json).unwrap();
        assert_eq!(reloaded.schema, "dev.lupine.calm-calibration/v1");

        // 2. Build evaluation trajectory with steps > 65,535 (`70_000`, `80_000`, `90_000`),
        // where step `90_000` introduces a rattled OOD interstitial defect (`r_min` still >= 1.45 A
        // so ONLY the prewhitened Cholesky `.calm.json` sidecar detects the OOD excursion!).
        let mut eval_buf = String::new();
        for (idx, &step_no) in [70_000_u64, 80_000, 90_000].iter().enumerate() {
            let _ = writeln!(eval_buf, "32");
            let _ = writeln!(
                eval_buf,
                "Lattice=\"{l} 0.0 0.0 0.0 {l} 0.0 0.0 0.0 {l}\" Properties=species:S:1:pos:R:3 step={step_no} time_fs={:.1} energy={:.6} pbc=\"T T T\"",
                step_no as f64,
                -112.0 + (idx as f64) * 1.25
            );
            for (atom_i, p) in ideal_pos.iter().enumerate() {
                let (dx, dy) = if idx == 2 && atom_i == 0 {
                    (0.92, 0.84)
                } else {
                    (0.015 * rand_signed(), 0.015 * rand_signed())
                };
                let _ = writeln!(
                    eval_buf,
                    "Cu {:.6} {:.6} {:.6}",
                    p[0] + dx,
                    p[1] + dy,
                    p[2] + 0.015 * rand_signed()
                );
            }
        }
        fs::write(&eval_traj, &eval_buf).unwrap();

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();

        // 3. `lupinectl qualify --calm-model` sets `ood_source = "prewhitened_calm_sidecar"` and encodes u64 LPT2 steps
        let qual_cli = Cli::try_parse_from([
            "lupinectl",
            "qualify",
            "--input",
            eval_traj.to_str().unwrap(),
            "--calm-model",
            calm_json.to_str().unwrap(),
            "--min-distance-a",
            "1.00",
            "--output",
            qual_json.to_str().unwrap(),
            "--on-site-traj",
            qual_lptraj.to_str().unwrap(),
        ])
        .unwrap();
        rt.block_on(run_async(qual_cli)).unwrap();

        let qdoc: Value = serde_json::from_slice(&fs::read(&qual_json).unwrap()).unwrap();
        byo_trajectory::assert_valid_simulator_comparison_doc(&qdoc).unwrap();
        assert_eq!(qdoc["ood_source"], "prewhitened_calm_sidecar");
        assert_eq!(
            qdoc["active_run"]["termination_reason"],
            "active_guard_halted_on_calm_ood_boundary"
        );
        let p_frames = qdoc["passive_run"]["frames"].as_array().unwrap();
        assert_eq!(p_frames[0]["step"], 70_000);
        assert_eq!(p_frames[2]["step"], 90_000);
        assert!(p_frames[0]["ood_score"].as_f64().unwrap() < 1.25);
        assert!(p_frames[2]["ood_score"].as_f64().unwrap() >= 2.5);

        let qlpt = fs::read(&qual_lptraj).unwrap();
        assert_eq!(&qlpt[0..4], b"LPT2");
        let qarch = lupine_protocol::UnifiedLptrajArchive::from_bytes(&qlpt).unwrap();
        assert_eq!(qarch.passive_frames[0].step, 70_000);
        assert_eq!(qarch.passive_frames[2].step, 90_000);

        // 4. `lupinectl watch --calm-model` tails incremental frames in O(F*N) without re-qualifying
        let watch_cli = Cli::try_parse_from([
            "lupinectl",
            "watch",
            "--input",
            ref_traj.to_str().unwrap(),
            "--calm-model",
            calm_json.to_str().unwrap(),
            "--poll-ms",
            "15",
            "--idle-timeout-ms",
            "120",
            "--max-frames",
            "12",
            "--output",
            watch_json.to_str().unwrap(),
            "--on-site-traj",
            watch_lptraj.to_str().unwrap(),
        ])
        .unwrap();
        rt.block_on(run_async(watch_cli)).unwrap();

        let wdoc: Value = serde_json::from_slice(&fs::read(&watch_json).unwrap()).unwrap();
        byo_trajectory::assert_valid_simulator_comparison_doc(&wdoc).unwrap();
        assert_eq!(wdoc["ood_source"], "prewhitened_calm_sidecar");
        assert_eq!(wdoc["passive_run"]["frames"].as_array().unwrap().len(), 12);
        let wlpt = fs::read(&watch_lptraj).unwrap();
        assert_eq!(&wlpt[0..4], b"LPT2");
        let warch = lupine_protocol::UnifiedLptrajArchive::from_bytes(&wlpt).unwrap();
        assert_eq!(warch.header.n_passive_frames, 12);
    }

    #[cfg(unix)]
    #[test]
    fn serve_ipi_cli_and_spawn_pgid_supervision_run_end_to_end_with_zero_orphans() {
        let cli_parsed = Cli::try_parse_from([
            "lupinectl",
            "serve-ipi",
            "--integrator-unix",
            "ipi_md",
            "--fast-unix",
            "lupine",
            "--species",
            "Cu,Zr",
            "--tau-refuse",
            "2.35",
            "--min-distance-a",
            "1.45",
            "--builtin-potential",
            "lj-zbl",
            "--relabel-dir",
            "/tmp/relabels",
            "--on-site-ws",
            "127.0.0.1:7491",
            "--kill-grace-seconds",
            "4",
            "--spawn",
            "--",
            "mpirun",
            "-np",
            "4",
            "lmp",
            "-in",
            "in.ipi",
        ])
        .expect("serve-ipi CLI flags must parse cleanly");
        match cli_parsed.command {
            Commands::ServeIpi {
                integrator_unix,
                fast_unix,
                calm_gamma_limit,
                builtin_potential,
                kill_grace_seconds,
                spawn,
                command,
                ..
            } => {
                assert_eq!(integrator_unix.as_deref(), Some("ipi_md"));
                assert_eq!(fast_unix.as_deref(), Some("lupine"));
                assert!((calm_gamma_limit - 2.35).abs() < 1e-9);
                assert_eq!(builtin_potential, ipi_driver::BuiltinIpiPotential::LjZbl);
                assert_eq!(kill_grace_seconds, 4);
                assert!(spawn);
                assert_eq!(command, vec!["mpirun", "-np", "4", "lmp", "-in", "in.ipi"]);
            }
            other => panic!("expected ServeIpi, got {other:?}"),
        }

        // Legacy role-inverted `--unix` flag must fail closed with clear topology guidance.
        let legacy_cli = Cli::try_parse_from([
            "lupinectl",
            "serve-ipi",
            "--unix",
            "/tmp/lupine_ipi.sock",
            "--species",
            "Cu",
        ])
        .unwrap();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let legacy_err = rt.block_on(run_async(legacy_cli)).unwrap_err().to_string();
        assert!(
            legacy_err.contains("--integrator-unix") && legacy_err.contains("--fast-unix"),
            "unexpected legacy error: {legacy_err}"
        );

        // End-to-end `serve-ipi`:
        // - Integrator i-PI SERVER listens on `integrator_sock` and drives 2 steps (Step 0 safe
        //   `fast`, Step 1 core-overlap `zbl_shield` bypassing the fast engine).
        // - `--fast-unix <bare_name>` binds `/tmp/ipi_<bare_name>` BEFORE `--spawn` starts; the
        //   spawned shell verifies `test -S "$LUPINE_IPI_FAST_UNIX"` immediately without sleeping,
        //   records `$LUPINE_IPI_FAST_NAME`, and spawns a `sleep 30` grandchild rank.
        // - A stock-role engine CLIENT connects to `/tmp/ipi_<bare_name>`, reads `STATUS`, and
        //   serves Step 0 `FORCEREADY`.
        let scratch = TestScratchDir::new("lupinectl-serve-ipi-e2e");
        let integrator_sock = scratch.path.join("integrator_e2e.sock");
        let bare_fast = format!(
            "lupine_cli_{}",
            &uuid::Uuid::new_v4().simple().to_string()[..10]
        );
        let fast_sock_path = PathBuf::from(format!("/tmp/ipi_{bare_fast}"));
        let _ = fs::remove_file(&fast_sock_path);
        let relabel_dir = scratch.path.join("relabels_e2e");
        let out_json = scratch.path.join("ipi_e2e.lupine.json");
        let out_lptraj = scratch.path.join("ipi_e2e.lptraj");
        let bg_pid_path = scratch.path.join("bg_rank.pid");
        let env_name_path = scratch.path.join("fast_name.txt");

        let integrator_listener = std::os::unix::net::UnixListener::bind(&integrator_sock).unwrap();
        let integrator_thr = std::thread::spawn(move || {
            use std::io::Write as _;
            let (mut conn, _) = integrator_listener.accept().unwrap();
            let cell = [7.2_f64, 0.0, 0.0, 0.0, 7.2, 0.0, 0.0, 0.0, 7.2];

            let drive_step = |s: &mut std::os::unix::net::UnixStream, pts: &[[f64; 3]]| -> String {
                lupine_protocol::IpiHeader::Status.write_to(s).unwrap();
                s.flush().unwrap();
                let st = lupine_protocol::IpiHeader::read_from(s).unwrap().unwrap();
                if st == lupine_protocol::IpiHeader::NeedInit {
                    lupine_protocol::IpiInitPacket::from_utf8(0, r#"{"species":["Cu","Zr"]}"#)
                        .write_message(s)
                        .unwrap();
                    s.flush().unwrap();
                    lupine_protocol::IpiHeader::Status.write_to(s).unwrap();
                    s.flush().unwrap();
                    assert_eq!(
                        lupine_protocol::IpiHeader::read_from(s).unwrap(),
                        Some(lupine_protocol::IpiHeader::Ready)
                    );
                } else {
                    assert_eq!(st, lupine_protocol::IpiHeader::Ready);
                }
                lupine_protocol::IpiPosData::from_row_major_angstrom(&cell, pts)
                    .write_message(s)
                    .unwrap();
                s.flush().unwrap();
                lupine_protocol::IpiHeader::Status.write_to(s).unwrap();
                s.flush().unwrap();
                assert_eq!(
                    lupine_protocol::IpiHeader::read_from(s).unwrap(),
                    Some(lupine_protocol::IpiHeader::HaveData)
                );
                lupine_protocol::IpiHeader::GetForce.write_to(s).unwrap();
                s.flush().unwrap();
                let fr = match lupine_protocol::IpiMessage::read_from(s).unwrap().unwrap() {
                    lupine_protocol::IpiMessage::ForceReady(f) => f,
                    other => panic!("unexpected {other:?}"),
                };
                fr.extra_json().unwrap()["routed_backend"]
                    .as_str()
                    .unwrap()
                    .to_string()
            };

            assert_eq!(
                drive_step(&mut conn, &[[0.0, 0.0, 0.0], [2.60, 0.0, 0.0]]),
                "fast"
            );
            assert_eq!(
                drive_step(&mut conn, &[[0.0, 0.0, 0.0], [1.05, 0.0, 0.0]]),
                "zbl_shield"
            );
            let _ = lupine_protocol::IpiHeader::Exit.write_to(&mut conn);
            let _ = conn.flush();
        });

        let fast_sock_for_engine = fast_sock_path.clone();
        let engine_thr = std::thread::spawn(move || {
            use std::io::Write as _;
            let deadline = std::time::Instant::now() + Duration::from_secs(5);
            let mut s = loop {
                if let Ok(conn) = std::os::unix::net::UnixStream::connect(&fast_sock_for_engine) {
                    break conn;
                }
                assert!(std::time::Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(10));
            };
            let mut inited = false;
            let mut have_data = false;
            let mut nat = 0_usize;
            while let Ok(Some(msg)) = lupine_protocol::IpiMessage::read_from(&mut s) {
                match msg {
                    lupine_protocol::IpiMessage::Status => {
                        let rep = if have_data {
                            lupine_protocol::IpiHeader::HaveData
                        } else if !inited {
                            lupine_protocol::IpiHeader::NeedInit
                        } else {
                            lupine_protocol::IpiHeader::Ready
                        };
                        rep.write_to(&mut s).unwrap();
                        s.flush().unwrap();
                    }
                    lupine_protocol::IpiMessage::Init(_) => {
                        inited = true;
                    }
                    lupine_protocol::IpiMessage::PosData(p) => {
                        inited = true;
                        nat = p.natoms();
                        have_data = true;
                    }
                    lupine_protocol::IpiMessage::GetForce => {
                        have_data = false;
                        let forces = vec![[0.1, 0.0, 0.0]; nat];
                        let vir = [0.0; 9];
                        lupine_protocol::IpiForceReady::from_ev_and_angstrom(
                            -12.5, &forces, &vir, None,
                        )
                        .unwrap()
                        .write_message(&mut s)
                        .unwrap();
                        s.flush().unwrap();
                    }
                    lupine_protocol::IpiMessage::Exit => break,
                    other => panic!("unexpected engine msg {other:?}"),
                }
            }
        });

        let spawn_script = format!(
            "test -S \"$LUPINE_IPI_FAST_UNIX\" || exit 42; printf '%s' \"$LUPINE_IPI_FAST_NAME\" > '{}'; sleep 30 & echo $! > '{}'; wait",
            env_name_path.display(),
            bg_pid_path.display()
        );
        let run_cli = Cli::try_parse_from([
            "lupinectl",
            "serve-ipi",
            "--integrator-unix",
            integrator_sock.to_str().unwrap(),
            "--fast-unix",
            &bare_fast,
            "--species",
            "Cu,Zr",
            "--min-distance-a",
            "1.45",
            "--builtin-potential",
            "lj-zbl",
            "--max-steps",
            "2",
            "--relabel-dir",
            relabel_dir.to_str().unwrap(),
            "--output",
            out_json.to_str().unwrap(),
            "--on-site-traj",
            out_lptraj.to_str().unwrap(),
            "--kill-grace-seconds",
            "1",
            "--spawn",
            "--",
            "/bin/sh",
            "-c",
            &spawn_script,
        ])
        .unwrap();

        rt.block_on(run_async(run_cli)).unwrap();
        integrator_thr.join().unwrap();
        engine_thr.join().unwrap();

        assert_eq!(fs::read_to_string(&env_name_path).unwrap(), bare_fast);
        assert!(!fast_sock_path.exists());

        // Verify spawned background rank process was killed with zero orphans
        let bg_pid: u32 = fs::read_to_string(&bg_pid_path)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        let bg_still_alive = Command::new("/bin/kill")
            .args(["-0", &bg_pid.to_string()])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        assert!(
            !bg_still_alive,
            "spawned rank grandchild {bg_pid} must be reaped cleanly"
        );

        let doc: Value = serde_json::from_slice(&fs::read(&out_json).unwrap()).unwrap();
        lupine_protocol::assert_no_raw_coordinates(&doc, "$").unwrap();
        byo_trajectory::assert_valid_simulator_comparison_doc(&doc).unwrap();
        assert_eq!(doc["active_arm_provenance"], "live_coupled_simulator");
        assert_eq!(doc["system_formula"], "CuZr");
        assert!(relabel_dir.join("step_000001_zbl_shield.extxyz").is_file());
    }
}
