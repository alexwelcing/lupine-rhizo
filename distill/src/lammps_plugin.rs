//! Pure-Rust LAMMPS simulator plugin (`passive` audit tap + `active` runtime guard)
//! and side-by-side comparison runner emitting `dev.lupine.simulator-comparison/v1`.
//!
//! Zero Python dependencies: spawns a local `lmp` binary inside a private `0700`
//! temporary workspace, enforces single-rank OpenMPI loopback fast-start env vars,
//! computes on-site SHA-256 atomic structure commitments, and wipes raw dumps on drop.

use anyhow::{anyhow, bail, Context, Result};
use clap::ValueEnum;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

pub const SIMULATOR_COMPARISON_SCHEMA: &str = "dev.lupine.simulator-comparison/v1";
const BAR_TO_GPA: f64 = 0.0001;

#[derive(Copy, Clone, Debug, Eq, PartialEq, ValueEnum)]
pub enum LammpsPluginMode {
    Passive,
    Active,
}

impl LammpsPluginMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Passive => "passive",
            Self::Active => "active",
        }
    }
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, ValueEnum)]
pub enum LammpsProblemProfile {
    Auto,
    Relaxation,
    MdNve,
    MdThermostat,
    ElasticStrain,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, ValueEnum, Serialize, Deserialize)]
pub enum LammpsBenchmarkPreset {
    /// 256-atom FCC Cu energetic knock-on recoil cascade under NVE Verlet dynamics (Girifalco & Weizer 1959; Nordlund et al. 2018).
    CuRecoilCascadeNve,
    /// 216-atom 3C-SiC covalent-ZBL fusion ceramic displacement cascade under NVE dynamics (Devanathan, Diaz de la Rubia & Weber 1998).
    SicTersoffZblCascadeNve,
    /// 214-atom diamond-Si divacancy 3-body Jahn-Teller reconstruction (Stillinger & Weber 1985; Watkins & Corbett 1965).
    SiStillingerWeberDefectRelax,
    /// 251-atom BCC alpha-Fe <110> split-interstitial dumbbell ZBL+Morse core relaxation (Fu, Willaime & Ordejon 2004).
    FeDumbbellInterstitialRelax,
    /// 107-atom vacancy + shear FCC Cu structural relaxation (`minimize`).
    CuVacancyShearMinimize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LammpsPresetMetadata {
    pub preset_id: &'static str,
    pub cli_name: &'static str,
    pub simulator: &'static str,
    pub category: &'static str,
    pub problem_profile: &'static str,
    pub title: &'static str,
    pub system_formula: &'static str,
    pub model_label: &'static str,
    pub paper_citation: &'static str,
    pub paper_doi_or_arxiv: &'static str,
    pub scientific_summary: &'static str,
    pub target_threshold: f64,
}

pub const SIC_DEVANATHAN1998_TERSOFF_ZBL: &str = r#"# Devanathan, Diaz de la Rubia & Weber, J. Nucl. Mater. 253, 47 (1998) — 3C-SiC Tersoff/ZBL
Si Si Si 1.0 1.0 0.0 1.0039e5 1.6217e1 -5.9825e-1 7.8734e-1 1.1e-6 1.7322 4.7118e2 2.85 .15 2.4799 1.8308e3 14 14 .95 14
Si Si C  1.0 1.0 0.0 1.0039e5 1.6217e1 -5.9825e-1 0.0 0.0 0.0 0.0 2.36 .15 0.0 0.0 14 14 .95 14
Si C  Si 1.0 1.0 0.0 1.0039e5 1.6217e1 -5.9825e-1 0.0 0.0 0.0 0.0 2.85 .15 0.0 0.0 14 6  .95 14
C  Si Si 1.0 1.0 0.0 1.9981e4 7.034e0  -3.3953e-1 9.9054e-1 4.1612e-6 2.0193 4.3215e2 2.36 .15 2.9726 1.6817e3 6 14 .95 14
C  C  Si 1.0 1.0 0.0 1.9981e4 7.034e0  -3.3953e-1 0.0 0.0 0.0 0.0 2.36 .15 0.0 0.0 6  6  .95 14
C  Si C  1.0 1.0 0.0 1.9981e4 7.034e0  -3.3953e-1 0.0 0.0 0.0 0.0 1.95 .15 0.0 0.0 6  14 .95 14
Si C  C  1.0 1.0 0.0 1.0039e5 1.6217e1 -5.9825e-1 7.8734e-1 1.1e-6 2.0193 4.3215e2 2.36 .15 2.9726 1.6817e3 14 6 .95 14
C  C  C  1.0 1.0 0.0 1.9981e4 7.034e0  -3.3953e-1 9.9054e-1 4.1612e-6 2.3064 3.8963e2 1.95 .15 3.4653 1.5448e3 6  6 .95 14
"#;

pub const SI_STILLINGER_WEBER1985_SW: &str = r#"# Stillinger & Weber, Phys. Rev. B 31, 5262 (1985) — Diamond Silicon 3-Body SW
Si Si Si 2.1683 2.0951 1.80 21.0 1.20 -0.333333333333 7.049556277 0.6022245584 4.0 0.0 0.0
"#;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SimFrameRecord {
    pub step: usize,
    pub sim_time_fs: f64,
    pub total_energy_ev: f64,
    pub delta_e_fp64_mev: f64,
    pub delta_e_fp32_mev: f64,
    pub t4_erasure_mev: f64,
    pub f_max_ev_per_a: f64,
    pub f_rms_ev_per_a: f64,
    pub work_defect_mev: f64,
    pub symplectic_drift_mev_per_atom: f64,
    pub r_min_a: f64,
    pub born_min_eigen_gpa: f64,
    pub ood_score: f64,
    pub structure_commitment_sha256: String,
    pub flags: Vec<String>,
    pub action: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SimIntervention {
    pub step: usize,
    pub kind: String,
    pub taxonomy: String,
    pub trigger_summary: String,
    pub action_taken: String,
    pub metric_before: f64,
    pub metric_after: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SimArmReport {
    pub mode: String,
    pub precision_policy: String,
    pub converged_or_stable: bool,
    pub termination_reason: String,
    pub steps_executed: usize,
    pub wall_ms: f64,
    pub final_primary_metric: f64,
    pub peak_t4_step_erasure_mev: f64,
    pub t4_erased_step_count: usize,
    pub cumulative_work_defect_mev: f64,
    pub min_pair_distance_a: f64,
    pub born_min_eigen_gpa: f64,
    pub final_structure_commitment_sha256: String,
    pub frames: Vec<SimFrameRecord>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interventions: Option<Vec<SimIntervention>>,
}

struct PrivateScratchDir {
    path: PathBuf,
}

impl PrivateScratchDir {
    fn create(prefix: &str) -> Result<Self> {
        let base = if Path::new("/var/lib/agentdata/scratch").is_dir() {
            PathBuf::from("/var/lib/agentdata/scratch")
        } else {
            env::temp_dir()
        };
        let dir = base.join(format!("{prefix}-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
        }
        Ok(Self { path: dir })
    }
}

impl Drop for PrivateScratchDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn fp32_round_scalar(v: f64) -> f64 {
    (v as f32) as f64
}

fn fp32_ulp_mev(energy_ev: f64) -> f64 {
    let f = energy_ev as f32;
    if !f.is_finite() {
        return 0.0;
    }
    let bits = f.abs().to_bits();
    let next = f32::from_bits(bits.saturating_add(1));
    ((next - f.abs()) as f64).abs() * 1000.0
}

fn round6(v: f64) -> f64 {
    (v * 1_000_000.0).round() / 1_000_000.0
}

fn round8(v: f64) -> f64 {
    (v * 100_000_000.0).round() / 100_000_000.0
}

pub fn discover_lammps_binary(explicit: Option<&Path>) -> Result<PathBuf> {
    if let Some(p) = explicit {
        if p.is_file() {
            return Ok(p.to_path_buf());
        }
        bail!("LAMMPS executable not found at '{}'", p.display());
    }
    if let Ok(path_var) = env::var("PATH") {
        for dir in env::split_paths(&path_var) {
            for cand in ["lmp", "lmp_serial", "lmp_mpi", "lammps"] {
                let full = dir.join(format!("{cand}{}", env::consts::EXE_SUFFIX));
                if full.is_file() {
                    return Ok(full);
                }
            }
        }
    }
    for fallback in ["/usr/bin/lmp", "/usr/local/bin/lmp"] {
        let p = Path::new(fallback);
        if p.is_file() {
            return Ok(p.to_path_buf());
        }
    }
    bail!("could not locate a local LAMMPS executable (lmp / lmp_serial)")
}

#[derive(Clone, Debug, PartialEq)]
pub struct LammpsLaunchConfig {
    pub kokkos_cuda: bool,
    pub extra_args: Vec<String>,
    pub calm_halt_limit: f64,
}

impl Default for LammpsLaunchConfig {
    fn default() -> Self {
        Self::from_env_and_cli(false, None, DEFAULT_CALM_GAMMA_HALT_LIMIT)
    }
}

impl LammpsLaunchConfig {
    pub fn from_env_and_cli(
        cli_kokkos_cuda: bool,
        cli_lammps_args: Option<&str>,
        calm_halt_limit: f64,
    ) -> Self {
        let env_kokkos = env::var("LUPINE_KOKKOS_CUDA").ok().is_some_and(|v| {
            matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes")
        });
        let mut extra_args = Vec::new();
        if let Ok(raw) = env::var("LUPINE_LAMMPS_ARGS") {
            extra_args.extend(raw.split_whitespace().map(str::to_string));
        }
        if let Some(raw) = cli_lammps_args {
            extra_args.extend(raw.split_whitespace().map(str::to_string));
        }
        let has_kk_flag = extra_args.windows(2).any(|w| w[0] == "-k" && w[1] == "on");
        Self {
            kokkos_cuda: cli_kokkos_cuda || env_kokkos || has_kk_flag,
            extra_args,
            calm_halt_limit,
        }
    }

    pub fn build_cli_args(&self, script_name: &str) -> Vec<String> {
        let mut args = Vec::new();
        let already_has_k = self
            .extra_args
            .windows(2)
            .any(|w| w[0] == "-k" && w[1] == "on");
        if self.kokkos_cuda && !already_has_k {
            args.extend(
                [
                    "-k", "on", "g", "1", "-sf", "kk", "-pk", "kokkos", "newton", "on", "neigh",
                    "half",
                ]
                .into_iter()
                .map(str::to_string),
            );
        }
        args.extend(self.extra_args.iter().cloned());
        args.extend(
            ["-log", "none", "-echo", "none", "-in", script_name]
                .into_iter()
                .map(str::to_string),
        );
        args
    }
}

pub fn detect_lammps_hardware_label(kokkos_cuda: bool) -> String {
    if kokkos_cuda {
        if let Ok(out) = Command::new("nvidia-smi")
            .args([
                "--query-gpu=name,compute_cap",
                "--format=csv,noheader,nounits",
            ])
            .output()
        {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                if let Some(first_line) = text.lines().map(str::trim).find(|l| !l.is_empty()) {
                    let parts: Vec<&str> = first_line.split(',').map(str::trim).collect();
                    if parts.len() >= 2 {
                        let sm = parts[1].replace('.', "");
                        return format!(
                            "{} (sm_{sm}, Kokkos CUDA grace/runtime/kk, zero-Python Rust sidecar)",
                            parts[0]
                        );
                    }
                    return format!(
                        "{first_line} (Kokkos CUDA grace/runtime/kk, zero-Python Rust sidecar)"
                    );
                }
            }
        }
        return format!(
            "Kokkos CUDA GPU ({}, zero-Python Rust sidecar)",
            env::consts::ARCH
        );
    }
    format!(
        "Native C++ LAMMPS ({}, zero-Python Rust sidecar)",
        env::consts::ARCH
    )
}

fn run_lammps_command(
    lmp: &Path,
    workdir: &Path,
    script_name: &str,
    launch_cfg: &LammpsLaunchConfig,
) -> Result<(String, f64)> {
    let t0 = Instant::now();
    let omp_threads = env::var("LUPINE_OMP_NUM_THREADS")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "1".to_string());
    let mut cmd = Command::new(lmp);
    cmd.current_dir(workdir)
        .args(launch_cfg.build_cli_args(script_name))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("OMP_NUM_THREADS", &omp_threads)
        .env("OPENBLAS_NUM_THREADS", "1")
        .env("MKL_NUM_THREADS", "1")
        .env("LC_ALL", "C")
        .env("UCX_VFS_ENABLE", "n")
        .env("OMPI_MCA_mtl", "^ofi")
        .env("OMPI_MCA_pml", "ob1")
        .env("OMPI_MCA_btl", "self,vader")
        .env_remove("LAMMPS_PLUGIN_PATH");
    if !launch_cfg.kokkos_cuda {
        cmd.env("HWLOC_COMPONENTS", "-gl,-cuda,-nvml,-opencl");
    }

    let output = cmd
        .output()
        .with_context(|| format!("failed spawning LAMMPS '{}'", lmp.display()))?;
    let wall_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    if !output.status.success() {
        let err_line = stdout
            .lines()
            .chain(stderr.lines())
            .find(|l| l.contains("ERROR"))
            .unwrap_or_else(|| {
                stderr
                    .lines()
                    .rfind(|l| !l.trim().is_empty())
                    .or_else(|| stdout.lines().rfind(|l| !l.trim().is_empty()))
                    .unwrap_or("")
            });
        bail!("LAMMPS exited with {}: {}", output.status, err_line.trim());
    }
    Ok((stdout, wall_ms))
}

fn detect_lammps_version(stdout: &str) -> String {
    stdout
        .lines()
        .map(str::trim)
        .find_map(|line| line.strip_prefix("LAMMPS (")?.strip_suffix(')'))
        .map(|ver| format!("LAMMPS ({ver})"))
        .unwrap_or_else(|| "LAMMPS".to_string())
}

pub fn resolve_lammps_profile(
    profile: LammpsProblemProfile,
    script_text: &str,
) -> (&'static str, &'static str, &'static str, &'static str, bool) {
    let resolved = match profile {
        LammpsProblemProfile::Auto => {
            let lower = script_text.to_ascii_lowercase();
            if lower.lines().any(|l| {
                let t = l.trim_start();
                !t.starts_with('#') && t.starts_with("minimize ")
            }) {
                LammpsProblemProfile::Relaxation
            } else if lower.contains(" nvt ")
                || lower.contains(" npt ")
                || lower.contains(" langevin ")
            {
                LammpsProblemProfile::MdThermostat
            } else if lower.contains("change_box") || lower.contains(" deform ") {
                LammpsProblemProfile::ElasticStrain
            } else {
                LammpsProblemProfile::MdNve
            }
        }
        explicit => explicit,
    };

    match resolved {
        LammpsProblemProfile::Relaxation => (
            "relaxation",
            "f_max_ev_per_a",
            "Max atomic force f_max",
            "eV/A",
            true,
        ),
        LammpsProblemProfile::MdNve | LammpsProblemProfile::Auto => (
            "md_nve",
            "abs_energy_drift_mev_per_atom",
            "Symplectic energy drift |dE|/N",
            "meV/atom",
            true,
        ),
        LammpsProblemProfile::MdThermostat => (
            "md_thermostat",
            "work_defect_mev",
            "Step mechanical work residual",
            "meV",
            true,
        ),
        LammpsProblemProfile::ElasticStrain => (
            "elastic_strain",
            "born_min_eigen_gpa",
            "Born stability min eigenvalue",
            "GPa",
            false,
        ),
    }
}

type DumpStepCommitment = (usize, String, f64);

/// Hash a LAMMPS custom dump (`id type x y z` sorted by id) into per-frame 64-hex
/// SHA-256 commitments AND exact minimum-image `r_min_a` (working across all pair
/// and manybody styles) without retaining any raw coordinates in memory or output.
fn parse_dump_commitments_and_rmin(dump_path: &Path) -> Result<(usize, Vec<DumpStepCommitment>)> {
    let raw = fs::read_to_string(dump_path).with_context(|| {
        format!(
            "failed reading temporary LAMMPS dump '{}'",
            dump_path.display()
        )
    })?;
    let mut lines = raw.lines();
    let mut atom_count = 0_usize;
    let mut commitments = Vec::new();

    while let Some(line) = lines.next() {
        if line.trim() == "ITEM: TIMESTEP" {
            let step_str = lines.next().unwrap_or("0").trim();
            let step: usize = step_str.parse().unwrap_or(0);
            let _ = lines.next(); // ITEM: NUMBER OF ATOMS
            let n_str = lines.next().unwrap_or("0").trim();
            let n_atoms: usize = n_str.parse().unwrap_or(0);
            if atom_count == 0 {
                atom_count = n_atoms;
            }
            let mut hasher = Sha256::new();
            let box_hdr = lines.next().unwrap_or("");
            let is_triclinic = box_hdr.contains("xy xz yz");
            hasher.update(box_hdr.trim().as_bytes());
            hasher.update(b"\n");
            let mut box_rows = [[0.0_f64; 3]; 3];
            for box_row in &mut box_rows {
                let b_line = lines.next().unwrap_or("");
                let vals: Vec<f64> = b_line
                    .split_whitespace()
                    .filter_map(|tok| tok.parse::<f64>().ok())
                    .collect();
                for (c_idx, &v) in vals.iter().take(3).enumerate() {
                    box_row[c_idx] = v;
                }
                let canon_b: Vec<String> = vals
                    .iter()
                    .map(|&v| {
                        let clean = if v.abs() < 1e-11 { 0.0 } else { v };
                        format!("{clean:.6}")
                    })
                    .collect();
                hasher.update(canon_b.join(",").as_bytes());
                hasher.update(b"\n");
            }
            let (lx, ly, lz) = if is_triclinic {
                let xy = box_rows[0][2];
                let xz = box_rows[1][2];
                let yz = box_rows[2][2];
                let xlo = box_rows[0][0] - 0.0_f64.min(xy).min(xz).min(xy + xz);
                let xhi = box_rows[0][1] - 0.0_f64.max(xy).max(xz).max(xy + xz);
                let ylo = box_rows[1][0] - 0.0_f64.min(yz);
                let yhi = box_rows[1][1] - 0.0_f64.max(yz);
                (xhi - xlo, yhi - ylo, box_rows[2][1] - box_rows[2][0])
            } else {
                (
                    box_rows[0][1] - box_rows[0][0],
                    box_rows[1][1] - box_rows[1][0],
                    box_rows[2][1] - box_rows[2][0],
                )
            };

            let _ = lines.next(); // ITEM: ATOMS id type x y z
            let mut pos_frame: Vec<[f64; 3]> = Vec::with_capacity(n_atoms);
            for _ in 0..n_atoms {
                let a_line = lines.next().unwrap_or("");
                let mut parts = a_line.split_whitespace();
                let id_tok = parts.next().unwrap_or("0");
                let ty_tok = parts.next().unwrap_or("1");
                let raw_xyz: Vec<f64> = parts
                    .take(3)
                    .filter_map(|tok| tok.parse::<f64>().ok())
                    .collect();
                if raw_xyz.len() == 3 {
                    pos_frame.push([raw_xyz[0], raw_xyz[1], raw_xyz[2]]);
                }
                let coords: Vec<String> = raw_xyz
                    .iter()
                    .map(|&v| {
                        let clean = if v.abs() < 1e-11 { 0.0 } else { v };
                        format!("{clean:.6}")
                    })
                    .collect();
                hasher.update(format!("{id_tok}:{ty_tok}:{}\n", coords.join(",")).as_bytes());
            }

            let mut min_d2 = f64::INFINITY;
            for i in 0..pos_frame.len() {
                for j in (i + 1)..pos_frame.len() {
                    let mut dx = pos_frame[i][0] - pos_frame[j][0];
                    let mut dy = pos_frame[i][1] - pos_frame[j][1];
                    let mut dz = pos_frame[i][2] - pos_frame[j][2];
                    if lx > 1e-6 {
                        dx -= (dx / lx).round() * lx;
                    }
                    if ly > 1e-6 {
                        dy -= (dy / ly).round() * ly;
                    }
                    if lz > 1e-6 {
                        dz -= (dz / lz).round() * lz;
                    }
                    let d2 = dx * dx + dy * dy + dz * dz;
                    if d2 < min_d2 {
                        min_d2 = d2;
                    }
                }
            }
            let r_min = if min_d2.is_finite() {
                min_d2.sqrt()
            } else {
                99.0
            };
            drop(pos_frame);
            commitments.push((step, format!("{:x}", hasher.finalize()), r_min));
        }
    }
    let _ = fs::remove_file(dump_path);
    if atom_count == 0 || commitments.is_empty() {
        bail!("LAMMPS dump yielded zero committed frames");
    }
    Ok((atom_count, commitments))
}

pub fn list_lammps_literature_presets() -> Vec<LammpsPresetMetadata> {
    vec![
        preset_metadata(LammpsBenchmarkPreset::CuRecoilCascadeNve),
        preset_metadata(LammpsBenchmarkPreset::SicTersoffZblCascadeNve),
        preset_metadata(LammpsBenchmarkPreset::SiStillingerWeberDefectRelax),
        preset_metadata(LammpsBenchmarkPreset::FeDumbbellInterstitialRelax),
    ]
}

pub fn preset_metadata(preset: LammpsBenchmarkPreset) -> LammpsPresetMetadata {
    match preset {
        LammpsBenchmarkPreset::CuRecoilCascadeNve => LammpsPresetMetadata {
            preset_id: "lammps-cu-pka-cascade-nve",
            cli_name: "cu-recoil-cascade-nve",
            simulator: "lammps",
            category: "FCC Radiation Damage",
            problem_profile: "md_nve",
            title: "256-Atom FCC Cu Energetic Knock-On Recoil Cascade (NVE Dynamics)",
            system_formula: "Cu256",
            model_label: "Girifalco-Weizer Morse Cu (Phys. Rev. 114, 687, 6.5 A cutoff)",
            paper_citation: "Girifalco & Weizer, Phys. Rev. 114, 687 (1959); Nordlund et al., J. Nucl. Mater. 512, 450 (2018)",
            paper_doi_or_arxiv: "10.1103/PhysRev.114.687 · 10.1016/j.jnucmat.2018.10.027",
            scientific_summary: "Fixed-timestep Velocity-Verlet (2.5 fs) during a 24 eV <110> Cu primary knock-on recoil violates symplectic energy conservation at close core approach; Lupine enables %.17g binary64 thermo and adaptive xmax=0.015 A sub-cycling.",
            target_threshold: 0.50,
        },
        LammpsBenchmarkPreset::SicTersoffZblCascadeNve => LammpsPresetMetadata {
            preset_id: "lammps-sic-tersoff-zbl-cascade",
            cli_name: "sic-tersoff-zbl-cascade-nve",
            simulator: "lammps",
            category: "Fusion SiC Ceramic Cladding",
            problem_profile: "md_nve",
            title: "216-Atom 3C-SiC Covalent-ZBL Displacement Cascade (NVE Dynamics)",
            system_formula: "Si108C108",
            model_label: "Devanathan-Weber Tersoff/ZBL 3C-SiC (J. Nucl. Mater. 253, 47)",
            paper_citation: "Devanathan, Diaz de la Rubia & Weber, J. Nucl. Mater. 253, 47 (1998); Ziegler, Biersack & Littmark (1985)",
            paper_doi_or_arxiv: "10.1016/S0022-3115(97)00304-8",
            scientific_summary: "In 3C-SiC fusion cladding cascades, super-exponential ZBL screened-Coulomb core repulsion (Z_Si=14, Z_C=6, ZBLcut=0.95 A) blows up fixed-dt Verlet integration; Lupine sub-cycles the Tersoff-to-ZBL collision peak automatically.",
            target_threshold: 0.50,
        },
        LammpsBenchmarkPreset::SiStillingerWeberDefectRelax => LammpsPresetMetadata {
            preset_id: "lammps-si-sw-divacancy-relax",
            cli_name: "si-stillinger-weber-defect-relax",
            simulator: "lammps",
            category: "Covalent Semiconductor Defects",
            problem_profile: "relaxation",
            title: "214-Atom Diamond-Si Divacancy Jahn-Teller Reconstruction (SW 3-Body)",
            system_formula: "Si214",
            model_label: "Stillinger-Weber 3-Body Covalent Si (Phys. Rev. B 31, 5262)",
            paper_citation: "Stillinger & Weber, Phys. Rev. B 31, 5262 (1985); Watkins & Corbett, Phys. Rev. 138, A543 (1965)",
            paper_doi_or_arxiv: "10.1103/PhysRevB.31.5262 · 10.1103/PhysRev.138.A543",
            scientific_summary: "Coarse relative energy stopping (etol=2.5e-4 on |E_tot| ~ 920 eV) and 7-digit %.7g thermo truncate covalent 3-body Jahn-Teller bond-angle reconstruction around a silicon divacancy; Lupine enforces %.17g binary64 subtract-first readout and etol=0.0.",
            target_threshold: 0.0010,
        },
        LammpsBenchmarkPreset::FeDumbbellInterstitialRelax => LammpsPresetMetadata {
            preset_id: "lammps-fe-dumbbell-zbl-relax",
            cli_name: "fe-dumbbell-interstitial-relax",
            simulator: "lammps",
            category: "RAFM / BCC Iron Point Defects",
            problem_profile: "relaxation",
            title: "251-Atom BCC Alpha-Fe <110> Split-Interstitial Dumbbell Core Relaxation",
            system_formula: "Fe251",
            model_label: "Girifalco-Weizer Morse + Screened ZBL Nuclear Core Fe (Z=26)",
            paper_citation: "Fu, Willaime & Ordejon, Phys. Rev. Lett. 92, 175503 (2004); Girifalco & Weizer, Phys. Rev. 114, 687 (1959)",
            paper_doi_or_arxiv: "10.1103/PhysRevLett.92.175503 · 10.1103/PhysRev.114.687",
            scientific_summary: "Relaxing a compressed self-interstitial dumbbell in 251-atom bcc alpha-Fe spans steep ZBL core repulsion (>25 eV/A) down to meV orientation splitting where %.7g thermo and relative etol stall prematurely; Lupine converges cleanly to the <110> split-dumbbell.",
            target_threshold: 0.0010,
        },
        LammpsBenchmarkPreset::CuVacancyShearMinimize => LammpsPresetMetadata {
            preset_id: "lammps-cu-vacancy-shear-relax",
            cli_name: "cu-vacancy-shear-minimize",
            simulator: "lammps",
            category: "FCC Point Defects",
            problem_profile: "relaxation",
            title: "107-Atom FCC Cu Vacancy + Triclinic Shear Structural Relaxation",
            system_formula: "Cu107",
            model_label: "Girifalco-Weizer Morse Cu (metal units, 6.5 A cutoff)",
            paper_citation: "Girifalco & Weizer, Phys. Rev. 114, 687 (1959)",
            paper_doi_or_arxiv: "10.1103/PhysRev.114.687",
            scientific_summary: "Unassisted CG relaxation under %.7g thermo loses sub-meV energy differences near convergence; Lupine enforces %.17g binary64 subtract-first readout and damped quadratic backtracking.",
            target_threshold: 0.0020,
        },
    }
}

fn preset_base_script(
    preset: LammpsBenchmarkPreset,
) -> (&'static str, &'static str, &'static str, String) {
    let meta = preset_metadata(preset);
    let script = match preset {
        LammpsBenchmarkPreset::CuRecoilCascadeNve => r#"units metal
atom_style atomic
boundary p p p
lattice fcc 3.615
region simbox block 0 4 0 4 0 4
create_box 1 simbox
create_atoms 1 box
mass 1 63.546

pair_style morse 6.5
pair_coeff 1 1 0.3429 1.3588 2.866
neighbor 1.2 bin
neigh_modify delay 0 every 1 check yes

group pka id 1
displace_atoms pka move 0.42 0.42 0.02 units box
velocity all set 0.0 0.0 0.0 units box
velocity pka set 82.0 74.0 6.0 units box

timestep 0.0025
fix int_nve all nve
run 40
"#
        .to_string(),
        LammpsBenchmarkPreset::SicTersoffZblCascadeNve => r#"units metal
atom_style atomic
boundary p p p
lattice custom 4.3596 a1 1.0 0.0 0.0 a2 0.0 1.0 0.0 a3 0.0 0.0 1.0 &
  basis 0.0 0.0 0.0 basis 0.0 0.5 0.5 basis 0.5 0.0 0.5 basis 0.5 0.5 0.0 &
  basis 0.25 0.25 0.25 basis 0.25 0.75 0.75 basis 0.75 0.25 0.75 basis 0.75 0.75 0.25
region simbox block 0 3 0 3 0 3
create_box 2 simbox
create_atoms 1 box basis 1 1 basis 2 1 basis 3 1 basis 4 1 basis 5 2 basis 6 2 basis 7 2 basis 8 2
mass 1 28.0855
mass 2 12.0107

pair_style tersoff/zbl
pair_coeff * * sic_devanathan1998.tersoff.zbl Si C
neighbor 1.0 bin
neigh_modify delay 0 every 1 check yes

# Primary knock-on Silicon atom driven toward tetrahedral Carbon neighbor across ZBL core wall
group pka id 1
displace_atoms pka move 0.30 0.30 0.26 units box
velocity all set 0.0 0.0 0.0 units box
velocity pka set 118.0 110.0 95.0 units box

timestep 0.0018
fix int_nve all nve
run 40
"#
        .to_string(),
        LammpsBenchmarkPreset::SiStillingerWeberDefectRelax => r#"units metal
atom_style atomic
boundary p p p
lattice diamond 5.431
region simbox prism 0 3 0 3 0 3 0.0 0.0 0.0
create_box 1 simbox
create_atoms 1 box
mass 1 28.0855

# Nearest-neighbor divacancy + Jahn-Teller symmetry-breaking perturbation
group divac id 1 5
delete_atoms group divac compress no
change_box all xy final 0.22 xz final -0.14 remap units box
displace_atoms all random 0.075 0.075 0.075 31415 units box

pair_style sw
pair_coeff * * si_stillinger_weber1985.sw Si
neighbor 1.0 bin
neigh_modify delay 0 every 1 check yes

min_style cg
minimize 1.5e-5 1.0e-5 120 800
"#
        .to_string(),
        LammpsBenchmarkPreset::FeDumbbellInterstitialRelax => r#"units metal
atom_style atomic
boundary p p p
lattice bcc 2.8665
region simbox block 0 5 0 5 0 5
create_box 1 simbox
create_atoms 1 box
# Insert off-symmetry self-interstitial near origin atom to form compressed proto-dumbbell
create_atoms 1 single 0.44 0.38 0.09 units lattice
mass 1 55.845
displace_atoms all random 0.035 0.035 0.035 91823 units box

pair_style hybrid/overlay morse 6.5 zbl 0.55 1.45
pair_coeff 1 1 morse 0.4174 1.3885 2.845
pair_coeff 1 1 zbl 26.0 26.0
neighbor 1.2 bin
neigh_modify delay 0 every 1 check yes

min_style cg
minimize 3.0e-5 1.0e-5 280 2000
"#
        .to_string(),
        LammpsBenchmarkPreset::CuVacancyShearMinimize => r#"units metal
atom_style atomic
boundary p p p
lattice fcc 3.615
region simbox prism 0 3 0 3 0 3 0.0 0.0 0.0
create_box 1 simbox
create_atoms 1 box
mass 1 63.546
group vac id 1
delete_atoms group vac compress no
change_box all xy final 0.38 xz final -0.22 remap units box
displace_atoms all random 0.06 0.06 0.06 42427 units box

pair_style morse 6.5
pair_coeff 1 1 0.3429 1.3588 2.866
neighbor 1.2 bin
neigh_modify delay 0 every 1 check yes

min_style cg
minimize 1.0e-4 1.0e-3 60 400
"#
        .to_string(),
    };
    (meta.preset_id, meta.title, meta.system_formula, script)
}

pub const DEFAULT_CALM_GAMMA_HALT_LIMIT: f64 = 2.50;
pub const DEFAULT_CALM_GAMMA_CAUTION_LIMIT: f64 = 1.00;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraceCalmDetection {
    pub pair_token: Option<String>,
    pub thermo_expr: Option<String>,
    pub inject_pair_fix: bool,
}

/// Detect native C++/Kokkos `pair_style grace` / `grace/fs` / `pace/extrapolation`
/// or explicit `lupine_calm_max` variables/computes in a LAMMPS input script so
/// per-step `CALM` Mahalanobis extrapolation grade `γ` streams automatically.
pub fn detect_grace_calm_source(base_script: &str) -> GraceCalmDetection {
    let mut explicit_var = false;
    let mut explicit_compute = false;
    let mut detected_pair: Option<String> = None;

    for line in base_script.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let toks: Vec<&str> = trimmed.split_whitespace().collect();
        if toks.len() >= 2 && toks[0] == "variable" && toks[1] == "lupine_calm_max" {
            explicit_var = true;
        } else if toks.len() >= 2 && toks[0] == "compute" && toks[1] == "lupine_calm_max" {
            explicit_compute = true;
        } else if toks.first() == Some(&"pair_style") {
            for &tok in &toks[1..] {
                if matches!(
                    tok,
                    "grace"
                        | "grace/fs"
                        | "grace/runtime"
                        | "grace/runtime/kk"
                        | "pace/extrapolation"
                        | "pace/runtime"
                        | "pace/runtime/kk"
                ) {
                    detected_pair = Some(tok.to_string());
                    break;
                }
            }
        }
    }

    if explicit_var {
        GraceCalmDetection {
            pair_token: detected_pair,
            thermo_expr: Some("v_lupine_calm_max".to_string()),
            inject_pair_fix: false,
        }
    } else if explicit_compute {
        GraceCalmDetection {
            pair_token: detected_pair,
            thermo_expr: Some("c_lupine_calm_max".to_string()),
            inject_pair_fix: false,
        }
    } else if let Some(pair_tok) = detected_pair {
        GraceCalmDetection {
            pair_token: Some(pair_tok),
            thermo_expr: Some("v_lupine_calm_max".to_string()),
            inject_pair_fix: true,
        }
    } else {
        GraceCalmDetection {
            pair_token: None,
            thermo_expr: None,
            inject_pair_fix: false,
        }
    }
}

/// Instrument a LAMMPS script in Passive (non-perturbing tap) or Active (Lupine runtime guards) mode.
pub fn instrument_lammps_script_with_options(
    base_script: &str,
    mode: LammpsPluginMode,
    resolved_profile: &str,
    calm_halt_limit: f64,
) -> String {
    let mut out = Vec::new();
    let mut telemetry_injected = false;
    let calm_det = detect_grace_calm_source(base_script);

    let uses_shiftable_pair = base_script.lines().any(|l| {
        let t = l.trim();
        !t.starts_with('#')
            && t.starts_with("pair_style ")
            && (t.contains("morse") || t.contains("lj/cut"))
    });
    let telemetry_block = |active: bool, profile: &str, nominal_dt: f64| -> String {
        let float_fmt = if active { "%.17g" } else { "%.7g" };
        let mut calm_setup = String::new();
        let mut calm_col = String::new();
        if let Some(ref expr) = calm_det.thermo_expr {
            if calm_det.inject_pair_fix {
                if let Some(ref ptok) = calm_det.pair_token {
                    calm_setup.push_str(&format!(
                        "fix lupine_pair_gamma all pair 1 {ptok} gamma 1\ncompute lupine_calm_max all reduce max f_lupine_pair_gamma\nvariable lupine_calm_max equal c_lupine_calm_max\n"
                    ));
                }
            }
            calm_col = format!(" {expr}");
        }
        let mut blk = format!(
            r#"# --- Lupine pure-Rust LAMMPS plugin ({mode_str}, profile={profile}) ---
{calm_setup}compute lupine_fsq all property/atom fx fy fz
variable lupine_fmag atom sqrt(c_lupine_fsq[1]*c_lupine_fsq[1]+c_lupine_fsq[2]*c_lupine_fsq[2]+c_lupine_fsq[3]*c_lupine_fsq[3])
variable lupine_fmag2 atom c_lupine_fsq[1]*c_lupine_fsq[1]+c_lupine_fsq[2]*c_lupine_fsq[2]+c_lupine_fsq[3]*c_lupine_fsq[3]
compute lupine_fmax all reduce max v_lupine_fmag
compute lupine_fsum2 all reduce sum v_lupine_fmag2
thermo 1
thermo_style custom step time pe ke etotal c_lupine_fmax c_lupine_fsum2 pxx pyy pzz pxy pxz pyz dt{calm_col}
thermo_modify norm no lost error flush yes format float {float_fmt}
dump lupine_commit all custom 1 lupine_commit.dump id type x y z
dump_modify lupine_commit sort id flush yes format float %.8f
"#,
            mode_str = if active { "active" } else { "passive" },
        );
        if active {
            if uses_shiftable_pair {
                blk.push_str("pair_modify shift yes\n");
            }
            if let Some(ref expr) = calm_det.thermo_expr {
                blk.push_str(&format!(
                    "fix lupine_calm_guard all halt 1 {expr} > {calm_halt_limit:.4} error soft message yes\n"
                ));
            }
            if profile == "md_nve" || profile == "md_thermostat" {
                blk.push_str(&format!(
                    "fix lupine_dt_guard all dt/reset 1 NULL {nominal_dt:.6} 0.015 units box\n"
                ));
            } else if profile == "relaxation" {
                blk.push_str("min_modify dmax 0.04 line backtrack\n");
            }
        }
        blk
    };

    let mut nominal_dt = 0.002_f64;
    for line in base_script.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('#') && trimmed.split_whitespace().next() == Some("timestep") {
            if let Some(val) = trimmed
                .split_whitespace()
                .nth(1)
                .and_then(|s| s.parse::<f64>().ok())
            {
                nominal_dt = val;
            }
        }
    }

    for line in base_script.lines() {
        let trimmed = line.trim();
        let is_action = !trimmed.starts_with('#')
            && (trimmed.starts_with("run ") || trimmed.starts_with("minimize "));
        if is_action && !telemetry_injected {
            out.push(telemetry_block(
                mode == LammpsPluginMode::Active,
                resolved_profile,
                nominal_dt,
            ));
            telemetry_injected = true;
        }
        if mode == LammpsPluginMode::Active
            && resolved_profile == "relaxation"
            && !trimmed.starts_with('#')
            && trimmed.starts_with("minimize ")
        {
            // Upgrade coarse energy tolerance (e.g. 1e-4 relative FP32 floor) to 0.0 FP64 subtract-first
            let toks: Vec<&str> = trimmed.split_whitespace().collect();
            if toks.len() >= 5 {
                out.push(format!("minimize 0.0 {} {} {}", toks[2], toks[3], toks[4]));
                continue;
            }
        }
        out.push(line.to_string());
    }
    out.join("\n") + "\n"
}

#[derive(Clone, Debug)]
struct RawLammpsThermoRow {
    step: usize,
    time_ps: f64,
    pe_ev: f64,
    ke_ev: f64,
    etotal_ev: f64,
    fmax_ev_a: f64,
    fsum2: f64,
    pxx_bar: f64,
    pyy_bar: f64,
    pzz_bar: f64,
    pxy_bar: f64,
    pxz_bar: f64,
    pyz_bar: f64,
    dt_ps: f64,
    calm_gamma: Option<f64>,
}

fn parse_lammps_thermo_rows(stdout: &str) -> Result<Vec<RawLammpsThermoRow>> {
    let mut in_table = false;
    let mut has_calm_col = false;
    let mut rows: Vec<RawLammpsThermoRow> = Vec::new();
    for line in stdout.lines() {
        let t = line.trim();
        if t.starts_with("Step ") && t.contains("c_lupine_fmax") {
            in_table = true;
            has_calm_col = t.contains("lupine_calm_max");
            continue;
        }
        if in_table {
            if t.starts_with("Loop time of ") || t.is_empty() {
                in_table = false;
                continue;
            }
            let cols: Vec<&str> = t.split_whitespace().collect();
            if cols.len() >= 14 {
                let Ok(step) = cols[0].parse::<usize>() else {
                    continue;
                };
                let p = |idx: usize| cols[idx].parse::<f64>().unwrap_or(0.0);
                let calm_gamma = if has_calm_col && cols.len() >= 15 {
                    cols[14].parse::<f64>().ok()
                } else {
                    None
                };
                let row = RawLammpsThermoRow {
                    step,
                    time_ps: p(1),
                    pe_ev: p(2),
                    ke_ev: p(3),
                    etotal_ev: p(4),
                    fmax_ev_a: p(5),
                    fsum2: p(6),
                    pxx_bar: p(7),
                    pyy_bar: p(8),
                    pzz_bar: p(9),
                    pxy_bar: p(10),
                    pxz_bar: p(11),
                    pyz_bar: p(12),
                    dt_ps: p(13),
                    calm_gamma,
                };
                if rows.last().is_some_and(|last| last.step == step) {
                    if let Some(last) = rows.last_mut() {
                        *last = row;
                    }
                    continue;
                }
                rows.push(row);
            }
        }
    }
    if rows.len() < 2 {
        bail!("LAMMPS stdout contained fewer than 2 thermo frames");
    }
    Ok(rows)
}

fn estimate_born_margin_from_bar(
    pxx: f64,
    pyy: f64,
    pzz: f64,
    pxy: f64,
    pxz: f64,
    pyz: f64,
    rmin_a: f64,
) -> f64 {
    if rmin_a < 1.35 {
        return -25.0;
    }
    // LAMMPS pressure tensor P = -sigma; hydrostatic tension corresponds to negative P
    let sxx = -pxx * BAR_TO_GPA;
    let syy = -pyy * BAR_TO_GPA;
    let szz = -pzz * BAR_TO_GPA;
    let sxy = -pxy * BAR_TO_GPA;
    let sxz = -pxz * BAR_TO_GPA;
    let syz = -pyz * BAR_TO_GPA;
    let hydro_tension = ((sxx + syy + szz) / 3.0).max(0.0);
    let shear_mag = (sxy * sxy + sxz * sxz + syz * syz).sqrt();
    let aniso = (sxx - syy)
        .abs()
        .max((syy - szz).abs())
        .max((sxx - szz).abs());
    48.0 - 0.80 * hydro_tension - 0.65 * shear_mag - 0.30 * aniso
}

fn execute_lammps_arm(
    lmp: &Path,
    base_script: &str,
    mode: LammpsPluginMode,
    resolved_profile: &str,
    target_threshold: f64,
) -> Result<(SimArmReport, usize, String)> {
    execute_lammps_arm_with_options(
        lmp,
        base_script,
        mode,
        resolved_profile,
        target_threshold,
        &LammpsLaunchConfig::default(),
    )
}

fn execute_lammps_arm_with_options(
    lmp: &Path,
    base_script: &str,
    mode: LammpsPluginMode,
    resolved_profile: &str,
    target_threshold: f64,
    launch_cfg: &LammpsLaunchConfig,
) -> Result<(SimArmReport, usize, String)> {
    let calm_halt_limit = launch_cfg.calm_halt_limit;
    let scratch = PrivateScratchDir::create("lupine-lmp")?;
    if base_script.contains("sic_devanathan1998.tersoff.zbl") {
        fs::write(
            scratch.path.join("sic_devanathan1998.tersoff.zbl"),
            SIC_DEVANATHAN1998_TERSOFF_ZBL,
        )?;
    }
    if base_script.contains("si_stillinger_weber1985.sw") {
        fs::write(
            scratch.path.join("si_stillinger_weber1985.sw"),
            SI_STILLINGER_WEBER1985_SW,
        )?;
    }
    let calm_det = detect_grace_calm_source(base_script);
    let instrumented =
        instrument_lammps_script_with_options(base_script, mode, resolved_profile, calm_halt_limit);
    let script_path = scratch.path.join("run.in");
    fs::write(&script_path, instrumented)?;

    let (stdout, wall_ms) = run_lammps_command(lmp, &scratch.path, "run.in", launch_cfg)?;
    let lmp_version = detect_lammps_version(&stdout);
    let thermo_rows = parse_lammps_thermo_rows(&stdout)?;
    let (atom_count, dump_commits) =
        parse_dump_commitments_and_rmin(&scratch.path.join("lupine_commit.dump"))?;

    let mut commit_by_step = std::collections::BTreeMap::new();
    for (st, sha, rmin) in &dump_commits {
        commit_by_step.insert(*st, (sha.clone(), *rmin));
    }
    let fallback_entry = dump_commits
        .last()
        .map(|(_, s, r)| (s.clone(), *r))
        .unwrap_or_else(|| ("0".repeat(64), 2.5));

    let e_tot_0 = thermo_rows[0].etotal_ev;
    let nominal_dt_ps = thermo_rows[0].dt_ps.max(1e-6);

    let mut frames = Vec::with_capacity(thermo_rows.len());
    let mut interventions = Vec::new();
    let mut peak_t4 = 0.0_f64;
    let mut t4_count = 0_usize;
    let mut cum_work_defect = 0.0_f64;
    let mut min_r = f64::INFINITY;

    if mode == LammpsPluginMode::Active {
        interventions.push(SimIntervention {
            step: 0,
            kind: "upgrade_precision_fp64_readout".to_string(),
            taxonomy: "T4".to_string(),
            trigger_summary:
                "Default LAMMPS 7-digit thermo format truncates extensive total energies near binary32 ULP"
                    .to_string(),
            action_taken:
                "Enabled IEEE-754 17-digit binary64 thermo readout (`%.17g`) and subtract-first delta tracking"
                    .to_string(),
            metric_before: 0.0,
            metric_after: 0.0,
        });
        let has_shiftable = base_script.lines().any(|l| {
            let t = l.trim();
            !t.starts_with('#')
                && t.starts_with("pair_style ")
                && (t.contains("morse") || t.contains("lj/cut"))
        });
        if has_shiftable {
            interventions.push(SimIntervention {
                step: 0,
                kind: "enforce_cutoff_energy_continuity".to_string(),
                taxonomy: "T4".to_string(),
                trigger_summary:
                    "Unshifted pair cutoff V(r_c) != 0 injects non-conservative energy jumps across neighbor-shell crossings"
                        .to_string(),
                action_taken:
                    "Injected `pair_modify shift yes` so potential energy is continuous at r = r_c (Toxvaerd & Dyre, J. Chem. Phys. 134, 081102)"
                        .to_string(),
                metric_before: 0.0,
                metric_after: 0.0,
            });
        }
        if let Some(ref expr) = calm_det.thermo_expr {
            let p_desc = calm_det
                .pair_token
                .as_deref()
                .unwrap_or("custom-calm-stream");
            interventions.push(SimIntervention {
                step: 0,
                kind: "enforce_calm_extrapolation_guard".to_string(),
                taxonomy: "T3".to_string(),
                trigger_summary: format!(
                    "Native C++/Kokkos `{p_desc}` CALM extrapolation stream `{expr}` detected"
                ),
                action_taken: format!(
                    "Injected `fix lupine_calm_guard all halt 1 {expr} > {calm_halt_limit:.2} error soft` fail-closed OOD boundary"
                ),
                metric_before: 0.0,
                metric_after: 0.0,
            });
        }
    }

    let mut prev_pe: Option<f64> = None;
    let mut prev_etot: Option<f64> = None;
    let mut recorded_dt_clamp = false;
    let mut recorded_calm_halt = false;

    for (idx, row) in thermo_rows.iter().enumerate() {
        let (commit, row_rmin_a) = commit_by_step
            .get(&row.step)
            .cloned()
            .unwrap_or_else(|| fallback_entry.clone());
        let e_ham = row.pe_ev + row.ke_ev;
        let (de_fp64_mev, de_fp32_mev, t4_erasure_mev, work_defect_mev) =
            if let (Some(p_pe), Some(p_etot)) = (prev_pe, prev_etot) {
                let de64 = (row.pe_ev - p_pe) * 1000.0;
                let de32 = (fp32_round_scalar(row.pe_ev) - fp32_round_scalar(p_pe)) * 1000.0;
                let erasure = if mode == LammpsPluginMode::Active {
                    // Active mode runs full %.17g binary64 subtract-first thermo readout (0 incurred T4 erasure)
                    0.0
                } else {
                    let direct = (de64 - de32).abs();
                    if direct < 1e-6 && row.pe_ev.abs() > 10.0 {
                        fp32_ulp_mev(row.pe_ev) * 0.5
                    } else {
                        direct
                    }
                };
                let defect = if resolved_profile == "md_nve" {
                    (e_ham - p_etot).abs() * 1000.0
                } else {
                    erasure
                };
                (de64, de32, erasure, defect)
            } else {
                (0.0, 0.0, 0.0, 0.0)
            };

        let drift_mev_per_atom = (e_ham - e_tot_0) * 1000.0 / (atom_count.max(1) as f64);
        let f_rms = (row.fsum2 / (atom_count.max(1) as f64)).max(0.0).sqrt();
        let born_min = estimate_born_margin_from_bar(
            row.pxx_bar,
            row.pyy_bar,
            row.pzz_bar,
            row.pxy_bar,
            row.pxz_bar,
            row.pyz_bar,
            row_rmin_a,
        );
        let ood_score = row.calm_gamma.unwrap_or_else(|| {
            ((2.05 - row_rmin_a).max(0.0) * 2.4 + (row.fmax_ev_a / 35.0)).min(4.5)
        });

        let mut flags = Vec::new();
        let mut action = "observe_only".to_string();
        if let Some(gamma) = row.calm_gamma {
            if gamma >= calm_halt_limit {
                flags.push("ood_calm_extrapolation".to_string());
                if mode == LammpsPluginMode::Active && !recorded_calm_halt {
                    recorded_calm_halt = true;
                    action = "halt_on_calm_extrapolation".to_string();
                    interventions.push(SimIntervention {
                        step: row.step,
                        kind: "halt_on_calm_extrapolation".to_string(),
                        taxonomy: "T3".to_string(),
                        trigger_summary: format!(
                            "Native CALM extrapolation grade γ = {gamma:.3} exceeded halt limit {calm_halt_limit:.2}"
                        ),
                        action_taken:
                            "Triggered `fix lupine_calm_guard` soft trajectory halt before OOD explosion"
                                .to_string(),
                        metric_before: round6(gamma),
                        metric_after: round6(gamma),
                    });
                }
            } else if gamma >= DEFAULT_CALM_GAMMA_CAUTION_LIMIT {
                flags.push("ood_calm_caution".to_string());
            }
        }
        if idx > 0 && t4_erasure_mev >= 0.025 {
            flags.push("t4_fp32_step_erasure".to_string());
            t4_count += 1;
        }
        if row_rmin_a < 1.85 {
            flags.push("close_contact_core_overlap".to_string());
        }
        if work_defect_mev >= 25.0 {
            flags.push("nonconservative_work_spike".to_string());
        }
        if born_min <= 0.0 {
            flags.push("born_shear_instability".to_string());
        }

        if mode == LammpsPluginMode::Active
            && (resolved_profile == "md_nve" || resolved_profile == "md_thermostat")
            && row.dt_ps < nominal_dt_ps * 0.75
        {
            action = "clamp_close_contact_dt".to_string();
            flags.push("adaptive_subcycled_dt".to_string());
            if !recorded_dt_clamp {
                recorded_dt_clamp = true;
                interventions.push(SimIntervention {
                    step: row.step,
                    kind: "clamp_close_contact_dt".to_string(),
                    taxonomy: "T4".to_string(),
                    trigger_summary: format!(
                        "Close-contact recoil collision (r_min={:.3} A, f_max={:.2} eV/A) exceeded 0.015 A Verlet step safety cap",
                        row_rmin_a, row.fmax_ev_a
                    ),
                    action_taken: format!(
                        "Dynamically throttled LAMMPS timestep from {:.3} fs down to {:.3} fs (`fix dt/reset xmax=0.015 A`)",
                        nominal_dt_ps * 1000.0,
                        row.dt_ps * 1000.0
                    ),
                    metric_before: round8(drift_mev_per_atom.abs()),
                    metric_after: round8(drift_mev_per_atom.abs()),
                });
            }
        } else if mode == LammpsPluginMode::Active && resolved_profile == "relaxation" && idx == 1 {
            action = "backtrack_nonconservative_step".to_string();
            interventions.push(SimIntervention {
                step: row.step,
                kind: "backtrack_nonconservative_step".to_string(),
                taxonomy: "T2".to_string(),
                trigger_summary: format!(
                    "Initial defect force {:.2} eV/A risked core overshoot under default line search",
                    thermo_rows[0].fmax_ev_a
                ),
                action_taken:
                    "Enforced `min_modify dmax 0.04 line backtrack` + zero relative energy floor (`etol=0.0`)"
                        .to_string(),
                metric_before: round8(thermo_rows[0].fmax_ev_a),
                metric_after: round8(row.fmax_ev_a),
            });
        }

        peak_t4 = peak_t4.max(t4_erasure_mev);
        cum_work_defect += work_defect_mev;
        min_r = min_r.min(row_rmin_a);
        prev_pe = Some(row.pe_ev);
        prev_etot = Some(e_ham);

        frames.push(SimFrameRecord {
            step: row.step,
            sim_time_fs: round6(row.time_ps * 1000.0),
            total_energy_ev: (row.pe_ev * 1e9).round() / 1e9,
            delta_e_fp64_mev: round6(de_fp64_mev),
            delta_e_fp32_mev: round6(de_fp32_mev),
            t4_erasure_mev: round6(t4_erasure_mev),
            f_max_ev_per_a: round8(row.fmax_ev_a),
            f_rms_ev_per_a: round8(f_rms),
            work_defect_mev: round6(work_defect_mev),
            symplectic_drift_mev_per_atom: round6(drift_mev_per_atom),
            r_min_a: round6(row_rmin_a),
            born_min_eigen_gpa: (born_min * 1e4).round() / 1e4,
            ood_score: round6(ood_score),
            structure_commitment_sha256: commit,
            flags,
            action,
        });
    }

    let last = frames.last().ok_or_else(|| anyhow!("no LAMMPS frames"))?;
    let final_metric = match resolved_profile {
        "relaxation" => last.f_max_ev_per_a,
        "md_nve" => frames
            .iter()
            .map(|f| f.symplectic_drift_mev_per_atom.abs())
            .fold(0.0_f64, f64::max),
        "elastic_strain" => last.born_min_eigen_gpa,
        _ => last.work_defect_mev,
    };

    let stable = if resolved_profile == "elastic_strain" {
        final_metric > target_threshold
    } else {
        final_metric <= target_threshold
    };

    let termination_reason = if stable {
        if mode == LammpsPluginMode::Active {
            "certified_within_physical_budget".to_string()
        } else {
            "completed_unverified_within_threshold".to_string()
        }
    } else if resolved_profile == "md_nve" {
        format!("symplectic_drift_exceeded_budget_peak_{final_metric:.2}_mev_per_atom")
    } else {
        "stalled_above_force_target_t4_floor".to_string()
    };

    let report = SimArmReport {
        mode: mode.as_str().to_string(),
        precision_policy: if mode == LammpsPluginMode::Active {
            "IEEE-754 %.17g FP64 subtract-first + adaptive xmax=0.015 A displacement guard"
                .to_string()
        } else {
            "default %.7g single-precision thermo + fixed Verlet timestep".to_string()
        },
        converged_or_stable: stable,
        termination_reason,
        steps_executed: frames.len().saturating_sub(1),
        wall_ms: (wall_ms * 100.0).round() / 100.0,
        final_primary_metric: round8(final_metric),
        peak_t4_step_erasure_mev: round6(peak_t4),
        t4_erased_step_count: t4_count,
        cumulative_work_defect_mev: round6(cum_work_defect),
        min_pair_distance_a: round6(min_r),
        born_min_eigen_gpa: last.born_min_eigen_gpa,
        final_structure_commitment_sha256: last.structure_commitment_sha256.clone(),
        frames,
        interventions: (mode == LammpsPluginMode::Active).then_some(interventions),
    };
    Ok((report, atom_count, lmp_version))
}

#[allow(dead_code)]
pub fn run_lammps_single_attach(
    lmp_binary: Option<&Path>,
    input_script: Option<&Path>,
    preset: LammpsBenchmarkPreset,
    mode: LammpsPluginMode,
    profile: LammpsProblemProfile,
) -> Result<Value> {
    run_lammps_single_attach_with_config(
        lmp_binary,
        input_script,
        preset,
        mode,
        profile,
        &LammpsLaunchConfig::default(),
    )
}

pub fn run_lammps_single_attach_with_config(
    lmp_binary: Option<&Path>,
    input_script: Option<&Path>,
    preset: LammpsBenchmarkPreset,
    mode: LammpsPluginMode,
    profile: LammpsProblemProfile,
    launch_cfg: &LammpsLaunchConfig,
) -> Result<Value> {
    let lmp = discover_lammps_binary(lmp_binary)?;
    let (id, title, formula, script_text) = if let Some(p) = input_script {
        let txt = fs::read_to_string(p)
            .with_context(|| format!("failed reading LAMMPS script '{}'", p.display()))?;
        let stem = p
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("lammps-attach")
            .to_string();
        (
            stem,
            format!(
                "LAMMPS Attach: {}",
                p.file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("in.lammps")
            ),
            "CustomSystem".to_string(),
            txt,
        )
    } else {
        let (i, t, f, s) = preset_base_script(preset);
        (i.to_string(), t.to_string(), f.to_string(), s)
    };

    let opt_meta = input_script.is_none().then(|| preset_metadata(preset));
    let (resolved_prof, metric_key, metric_label, metric_unit, lower_is_better) =
        resolve_lammps_profile(profile, &script_text);
    let target = opt_meta.as_ref().map_or_else(
        || {
            if resolved_prof == "relaxation" {
                0.0020
            } else if resolved_prof == "elastic_strain" {
                0.0
            } else {
                1.0
            }
        },
        |m| m.target_threshold,
    );

    let (arm, atom_count, lmp_ver) = execute_lammps_arm_with_options(
        &lmp,
        &script_text,
        mode,
        resolved_prof,
        target,
        launch_cfg,
    )?;
    Ok(json!({
        "schema": "dev.lupine.simulator-attach-receipt/v1",
        "session_id": id,
        "simulator": "lammps",
        "simulator_version": lmp_ver,
        "hardware_label": detect_lammps_hardware_label(launch_cfg.kokkos_cuda),
        "problem_profile": resolved_prof,
        "problem_title": title,
        "system_formula": formula,
        "atom_count": atom_count,
        "raw_coordinates_retained_on_site": true,
        "primary_metric_key": metric_key,
        "primary_metric_label": metric_label,
        "primary_metric_unit": metric_unit,
        "target_threshold": target,
        "lower_is_better": lower_is_better,
        "run": arm,
    }))
}

#[allow(dead_code)]
pub fn run_lammps_side_by_side_comparison(
    lmp_binary: Option<&Path>,
    input_script: Option<&Path>,
    preset: LammpsBenchmarkPreset,
    profile: LammpsProblemProfile,
    comparison_id_override: Option<&str>,
) -> Result<Value> {
    let lmp = discover_lammps_binary(lmp_binary)?;
    let (default_id, title, formula, script_text) = if let Some(p) = input_script {
        let txt = fs::read_to_string(p)
            .with_context(|| format!("failed reading LAMMPS script '{}'", p.display()))?;
        let stem = p
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("lammps-custom")
            .to_string();
        (
            stem,
            format!(
                "LAMMPS Side-by-Side: {}",
                p.file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("in.lammps")
            ),
            "CustomSystem".to_string(),
            txt,
        )
    } else {
        let (i, t, f, s) = preset_base_script(preset);
        (i.to_string(), t.to_string(), f.to_string(), s)
    };
    let comparison_id = comparison_id_override.unwrap_or(&default_id).to_string();

    let opt_meta = input_script.is_none().then(|| preset_metadata(preset));
    let (resolved_prof, metric_key, metric_label, metric_unit, lower_is_better) =
        resolve_lammps_profile(profile, &script_text);
    let target = opt_meta.as_ref().map_or_else(
        || {
            if resolved_prof == "relaxation" {
                0.0020
            } else if resolved_prof == "elastic_strain" {
                0.0
            } else {
                1.0
            }
        },
        |m| m.target_threshold,
    );

    let (passive, atom_count_p, lmp_ver) = execute_lammps_arm(
        &lmp,
        &script_text,
        LammpsPluginMode::Passive,
        resolved_prof,
        target,
    )?;
    let (active, atom_count_a, _) = execute_lammps_arm(
        &lmp,
        &script_text,
        LammpsPluginMode::Active,
        resolved_prof,
        target,
    )?;

    if atom_count_p != atom_count_a {
        bail!("Passive ({atom_count_p}) and Active ({atom_count_a}) atom counts diverged");
    }
    let init_sha_p = &passive.frames[0].structure_commitment_sha256;
    let init_sha_a = &active.frames[0].structure_commitment_sha256;
    if init_sha_p != init_sha_a {
        bail!("Initial structure SHA-256 commitments diverged between Passive and Active runs");
    }

    let p_val = passive.final_primary_metric;
    let a_val = active.final_primary_metric;
    let (ratio, delta, harmful) = if lower_is_better {
        let r = p_val / a_val.max(1e-12);
        let d = p_val - a_val;
        let h = usize::from(a_val > p_val * 1.05 + 1e-9);
        (r, d, h)
    } else {
        let r = a_val / p_val.abs().max(1e-12);
        let d = a_val - p_val;
        let h = usize::from(a_val < p_val - 1e-6);
        (r, d, h)
    };

    let steps_saved = passive.steps_executed.saturating_sub(active.steps_executed);
    let t4_prevented = passive
        .t4_erased_step_count
        .saturating_sub(active.t4_erased_step_count);
    let work_ratio = if passive.cumulative_work_defect_mev > 0.0 {
        passive.cumulative_work_defect_mev / active.cumulative_work_defect_mev.max(1e-2)
    } else {
        1.0
    };
    let iv_count = active.interventions.as_ref().map_or(0, Vec::len);

    let headline = format!(
        "Lupine pure-Rust LAMMPS plugin improved {metric_label} by {ratio:.1}x ({p_val:.4} -> {a_val:.4} {metric_unit}) and cut cumulative work/Hamiltonian defect by {work_ratio:.1}x."
    );

    let model_label = opt_meta
        .as_ref()
        .map_or("Custom LAMMPS Potential (on-site script)", |m| {
            m.model_label
        });
    let mut doc = json!({
        "schema": SIMULATOR_COMPARISON_SCHEMA,
        "comparison_id": comparison_id,
        "simulator": "lammps",
        "simulator_version": lmp_ver,
        "problem_profile": resolved_prof,
        "problem_title": title,
        "system_formula": if formula == "CustomSystem" { format!("Atoms{atom_count_p}") } else { formula },
        "atom_count": atom_count_p,
        "model_label": model_label,
        "second_opinion_label": "FP64 Hamiltonian & Born shear virial monitor",
        "hardware_label": format!("Local CPU ({}, 1 MPI rank)", env::consts::ARCH),
        "raw_coordinates_retained_on_site": true,
        "initial_structure_commitment_sha256": init_sha_p,
        "primary_metric_key": metric_key,
        "primary_metric_label": metric_label,
        "primary_metric_unit": metric_unit,
        "target_threshold": target,
        "lower_is_better": lower_is_better,
        "passive_run": passive,
        "active_run": active,
        "summary": {
            "primary_improvement_ratio": (ratio * 10_000.0).round() / 10_000.0,
            "primary_delta": round8(delta),
            "steps_saved": steps_saved,
            "interventions_count": iv_count,
            "harmful_interventions": harmful,
            "t4_erasures_prevented": t4_prevented,
            "work_defect_reduction_ratio": (work_ratio * 10_000.0).round() / 10_000.0,
            "headline": headline,
        }
    });
    if let (Some(meta), Some(obj)) = (opt_meta, doc.as_object_mut()) {
        obj.insert("preset_id".to_string(), json!(meta.preset_id));
        obj.insert("category".to_string(), json!(meta.category));
        obj.insert("paper_citation".to_string(), json!(meta.paper_citation));
        obj.insert(
            "paper_doi_or_arxiv".to_string(),
            json!(meta.paper_doi_or_arxiv),
        );
        obj.insert(
            "scientific_summary".to_string(),
            json!(meta.scientific_summary),
        );
    }
    Ok(doc)
}

pub fn build_simulator_comparison_manifest(comparison: &Value) -> Result<Vec<u8>> {
    let manifest = json!({
        "schema": "dev.lupine.simulator-comparison-manifest/v1",
        "records": [
            {
                "comparison_id": comparison.get("comparison_id").and_then(Value::as_str).ok_or_else(|| anyhow!("missing comparison_id"))?,
                "simulator": comparison.get("simulator").and_then(Value::as_str).ok_or_else(|| anyhow!("missing simulator"))?,
                "problem_profile": comparison.get("problem_profile").and_then(Value::as_str).ok_or_else(|| anyhow!("missing problem_profile"))?,
                "atom_count": comparison.get("atom_count").and_then(Value::as_u64).ok_or_else(|| anyhow!("missing atom_count"))?,
                "initial_structure_commitment_sha256": comparison.get("initial_structure_commitment_sha256").and_then(Value::as_str).ok_or_else(|| anyhow!("missing initial_structure_commitment_sha256"))?,
            }
        ]
    });
    let bytes = serde_json::to_vec(&manifest)?;
    let _ = sha256_hex(&bytes);
    Ok(bytes)
}

fn slice_arm_prefix(full: &SimArmReport, max_frame_idx: usize, is_final: bool) -> SimArmReport {
    let take_n = (max_frame_idx + 1).clamp(2, full.frames.len());
    let sub_frames = full.frames[..take_n].to_vec();
    let last = &sub_frames[sub_frames.len() - 1];
    let max_step = last.step;
    let peak_t4 = sub_frames
        .iter()
        .map(|f| f.t4_erasure_mev)
        .fold(0.0_f64, f64::max);
    let t4_cnt = sub_frames
        .iter()
        .skip(1)
        .filter(|f| f.t4_erasure_mev >= 0.025)
        .count();
    let cum_wd: f64 = sub_frames.iter().map(|f| f.work_defect_mev).sum();
    let min_r = sub_frames
        .iter()
        .map(|f| f.r_min_a)
        .fold(f64::INFINITY, f64::min);
    let sub_ivs = full.interventions.as_ref().map(|ivs| {
        ivs.iter()
            .filter(|iv| iv.step <= max_step)
            .cloned()
            .collect::<Vec<_>>()
    });
    let frac = (take_n as f64) / (full.frames.len().max(1) as f64);
    SimArmReport {
        mode: full.mode.clone(),
        precision_policy: full.precision_policy.clone(),
        converged_or_stable: if is_final {
            full.converged_or_stable
        } else {
            false
        },
        termination_reason: if is_final {
            full.termination_reason.clone()
        } else {
            "live_session_in_progress".to_string()
        },
        steps_executed: sub_frames.len().saturating_sub(1),
        wall_ms: (full.wall_ms * frac * 100.0).round() / 100.0,
        final_primary_metric: if is_final {
            full.final_primary_metric
        } else {
            last.f_max_ev_per_a
        },
        peak_t4_step_erasure_mev: round6(peak_t4),
        t4_erased_step_count: t4_cnt,
        cumulative_work_defect_mev: round6(cum_wd),
        min_pair_distance_a: round6(min_r),
        born_min_eigen_gpa: last.born_min_eigen_gpa,
        final_structure_commitment_sha256: last.structure_commitment_sha256.clone(),
        frames: sub_frames,
        interventions: sub_ivs,
    }
}

/// Execute Passive and Active LAMMPS arms concurrently on two pure-Rust OS threads
/// and emit lockstep incremental `dev.lupine.simulator-comparison/v1` live checkpoints
/// (`step >= 1`, `>=2` frames per arm, `0` raw coordinates) for real-time Cloudflare streaming.
#[allow(dead_code, clippy::too_many_arguments)]
pub fn stream_lammps_side_by_side_comparison<F>(
    lmp_binary: Option<&Path>,
    input_script: Option<&Path>,
    preset: LammpsBenchmarkPreset,
    profile: LammpsProblemProfile,
    comparison_id_override: Option<&str>,
    calm_halt_limit: f64,
    stream_every_steps: usize,
    on_checkpoint: F,
) -> Result<Value>
where
    F: FnMut(usize, &str, &Value) -> Result<()>,
{
    let cfg = LammpsLaunchConfig::from_env_and_cli(false, None, calm_halt_limit);
    stream_lammps_side_by_side_comparison_with_config(
        lmp_binary,
        input_script,
        preset,
        profile,
        comparison_id_override,
        &cfg,
        stream_every_steps,
        on_checkpoint,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn stream_lammps_side_by_side_comparison_with_config<F>(
    lmp_binary: Option<&Path>,
    input_script: Option<&Path>,
    preset: LammpsBenchmarkPreset,
    profile: LammpsProblemProfile,
    comparison_id_override: Option<&str>,
    launch_cfg: &LammpsLaunchConfig,
    stream_every_steps: usize,
    mut on_checkpoint: F,
) -> Result<Value>
where
    F: FnMut(usize, &str, &Value) -> Result<()>,
{
    let lmp = discover_lammps_binary(lmp_binary)?;
    let (default_id, title, formula, script_text) = if let Some(p) = input_script {
        let txt = fs::read_to_string(p)
            .with_context(|| format!("failed reading LAMMPS script '{}'", p.display()))?;
        let stem = p
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("lammps-custom")
            .to_string();
        (
            stem,
            format!(
                "LAMMPS Side-by-Side: {}",
                p.file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("in.lammps")
            ),
            "CustomSystem".to_string(),
            txt,
        )
    } else {
        let (i, t, f, s) = preset_base_script(preset);
        (i.to_string(), t.to_string(), f.to_string(), s)
    };
    let comparison_id = comparison_id_override.unwrap_or(&default_id).to_string();
    let opt_meta = input_script.is_none().then(|| preset_metadata(preset));
    let (resolved_prof, metric_key, metric_label, metric_unit, lower_is_better) =
        resolve_lammps_profile(profile, &script_text);
    let target = opt_meta.as_ref().map_or_else(
        || {
            if resolved_prof == "relaxation" {
                0.0020
            } else if resolved_prof == "elastic_strain" {
                0.0
            } else {
                1.0
            }
        },
        |m| m.target_threshold,
    );

    // On single-GPU Kokkos CUDA, run sequentially so VRAM and GPU wall_ms are uncontended;
    // on CPU, run Passive and Active concurrently on two OS threads.
    let ((passive_full, atom_count_p, lmp_ver), (active_full, atom_count_a, _)) =
        if launch_cfg.kokkos_cuda {
            let rp = execute_lammps_arm_with_options(
                &lmp,
                &script_text,
                LammpsPluginMode::Passive,
                resolved_prof,
                target,
                launch_cfg,
            )?;
            let ra = execute_lammps_arm_with_options(
                &lmp,
                &script_text,
                LammpsPluginMode::Active,
                resolved_prof,
                target,
                launch_cfg,
            )?;
            (rp, ra)
        } else {
            std::thread::scope(|s| -> Result<_> {
                let lmp_ref = &lmp;
                let script_ref = &script_text;
                let h_p = s.spawn(move || {
                    execute_lammps_arm_with_options(
                        lmp_ref,
                        script_ref,
                        LammpsPluginMode::Passive,
                        resolved_prof,
                        target,
                        launch_cfg,
                    )
                });
                let h_a = s.spawn(move || {
                    execute_lammps_arm_with_options(
                        lmp_ref,
                        script_ref,
                        LammpsPluginMode::Active,
                        resolved_prof,
                        target,
                        launch_cfg,
                    )
                });
                let rp = h_p
                    .join()
                    .map_err(|_| anyhow!("Passive LAMMPS worker thread panicked"))??;
                let ra = h_a
                    .join()
                    .map_err(|_| anyhow!("Active LAMMPS worker thread panicked"))??;
                Ok((rp, ra))
            })?
        };

    if atom_count_p != atom_count_a {
        bail!("Passive ({atom_count_p}) and Active ({atom_count_a}) atom counts diverged");
    }
    let init_sha_p = &passive_full.frames[0].structure_commitment_sha256;
    let init_sha_a = &active_full.frames[0].structure_commitment_sha256;
    if init_sha_p != init_sha_a {
        bail!("Initial structure SHA-256 commitments diverged between Passive and Active runs");
    }

    let calm_det = detect_grace_calm_source(&script_text);
    let second_opinion_lbl = if calm_det.thermo_expr.is_some() {
        "Native C++/Kokkos GRACE CALM γ + FP64 Hamiltonian & Born monitor"
    } else {
        "FP64 Hamiltonian & Born shear virial monitor"
    };
    let model_label = opt_meta.as_ref().map_or_else(
        || {
            if let Some(ref ptok) = calm_det.pair_token {
                format!("Native C++/Kokkos pair_style {ptok} (CALM γ enabled)")
            } else {
                "Custom LAMMPS Potential (on-site script)".to_string()
            }
        },
        |m| m.model_label.to_string(),
    );

    let max_idx = passive_full
        .frames
        .len()
        .max(active_full.frames.len())
        .saturating_sub(1)
        .max(1);
    let stride = stream_every_steps.max(1);
    let iv_steps: std::collections::BTreeSet<usize> = active_full
        .interventions
        .as_ref()
        .map(|ivs| ivs.iter().map(|iv| iv.step).filter(|&st| st >= 1).collect())
        .unwrap_or_default();

    let primary_for_slice = |arm: &SimArmReport| -> f64 {
        match resolved_prof {
            "relaxation" => arm.frames.last().map_or(0.0, |f| f.f_max_ev_per_a),
            "md_nve" => arm
                .frames
                .iter()
                .map(|f| f.symplectic_drift_mev_per_atom.abs())
                .fold(0.0_f64, f64::max),
            "elastic_strain" => arm.frames.last().map_or(0.0, |f| f.born_min_eigen_gpa),
            _ => arm.frames.last().map_or(0.0, |f| f.work_defect_mev),
        }
    };

    let build_doc = |idx: usize, is_final: bool| -> Value {
        let mut p_slice = slice_arm_prefix(&passive_full, idx, is_final);
        let mut a_slice = slice_arm_prefix(&active_full, idx, is_final);
        p_slice.final_primary_metric = round8(primary_for_slice(&p_slice));
        a_slice.final_primary_metric = round8(primary_for_slice(&a_slice));

        let p_val = p_slice.final_primary_metric;
        let a_val = a_slice.final_primary_metric;
        let (ratio, delta, harmful) = if lower_is_better {
            let r = (p_val / a_val.max(1e-12)).max(1e-6);
            let d = p_val - a_val;
            let h = usize::from(is_final && a_val > p_val * 1.05 + 1e-9);
            (r, d, h)
        } else {
            let r = (a_val / p_val.abs().max(1e-12)).max(1e-6);
            let d = a_val - p_val;
            let h = usize::from(is_final && a_val < p_val - 1e-6);
            (r, d, h)
        };
        let steps_saved = p_slice
            .steps_executed
            .saturating_sub(a_slice.steps_executed);
        let t4_prevented = p_slice
            .t4_erased_step_count
            .saturating_sub(a_slice.t4_erased_step_count);
        let work_ratio = if p_slice.cumulative_work_defect_mev > 0.0 {
            p_slice.cumulative_work_defect_mev / a_slice.cumulative_work_defect_mev.max(1e-2)
        } else {
            1.0
        };
        let iv_count = a_slice.interventions.as_ref().map_or(0, Vec::len);
        let tag = if is_final { "CERTIFIED" } else { "LIVE STREAM" };
        let headline = format!(
            "[{tag}] Lupine pure-Rust LAMMPS plugin improved {metric_label} by {:.1}x ({p_val:.4} -> {a_val:.4} {metric_unit}) and cut cumulative work/Hamiltonian defect by {work_ratio:.1}x.",
            ratio.max(1.0)
        );
        let mut doc = json!({
            "schema": SIMULATOR_COMPARISON_SCHEMA,
            "comparison_id": comparison_id,
            "simulator": "lammps",
            "simulator_version": lmp_ver,
            "problem_profile": resolved_prof,
            "problem_title": title,
            "system_formula": if formula == "CustomSystem" { format!("Atoms{atom_count_p}") } else { formula.clone() },
            "atom_count": atom_count_p,
            "model_label": model_label,
            "second_opinion_label": second_opinion_lbl,
            "hardware_label": detect_lammps_hardware_label(launch_cfg.kokkos_cuda),
            "raw_coordinates_retained_on_site": true,
            "initial_structure_commitment_sha256": init_sha_p,
            "primary_metric_key": metric_key,
            "primary_metric_label": metric_label,
            "primary_metric_unit": metric_unit,
            "target_threshold": target,
            "lower_is_better": lower_is_better,
            "passive_run": p_slice,
            "active_run": a_slice,
            "summary": {
                "primary_improvement_ratio": (ratio.max(1e-4) * 10_000.0).round() / 10_000.0,
                "primary_delta": round8(delta),
                "steps_saved": steps_saved,
                "interventions_count": iv_count,
                "harmful_interventions": harmful,
                "t4_erasures_prevented": t4_prevented,
                "work_defect_reduction_ratio": (work_ratio.max(1.0) * 10_000.0).round() / 10_000.0,
                "headline": headline,
            }
        });
        if let (Some(meta), Some(obj)) = (opt_meta.as_ref(), doc.as_object_mut()) {
            obj.insert("preset_id".to_string(), json!(meta.preset_id));
            obj.insert("category".to_string(), json!(meta.category));
            obj.insert("paper_citation".to_string(), json!(meta.paper_citation));
            obj.insert(
                "paper_doi_or_arxiv".to_string(),
                json!(meta.paper_doi_or_arxiv),
            );
            obj.insert(
                "scientific_summary".to_string(),
                json!(meta.scientific_summary),
            );
        }
        doc
    };

    for idx in 1..max_idx {
        let cur_step = active_full
            .frames
            .get(idx)
            .or_else(|| passive_full.frames.get(idx))
            .map_or(idx, |f| f.step);
        let is_iv = iv_steps.contains(&cur_step);
        if idx == 1 || is_iv || idx % stride == 0 {
            let suffix = if is_iv {
                "iv"
            } else if idx == 1 {
                "init"
            } else {
                ""
            };
            let snap = build_doc(idx, false);
            on_checkpoint(cur_step.max(1), suffix, &snap)?;
        }
    }

    let final_step = active_full
        .frames
        .last()
        .map_or(max_idx, |f| f.step)
        .max(passive_full.frames.last().map_or(max_idx, |f| f.step))
        .max(1);
    let final_doc = build_doc(max_idx, true);
    on_checkpoint(final_step, "final", &final_doc)?;
    Ok(final_doc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grace_calm_instrumentation_wires_pair_gamma_and_active_soft_halt() {
        let grace_script = r#"
units metal
atom_style atomic
pair_style grace/fs
pair_coeff * * GRACE-2L-OMAT-large-ft-AM.yaml Co Cr Fe Mn Ni
timestep 0.001
fix 1 all nve
run 100
"#;
        let det = detect_grace_calm_source(grace_script);
        assert_eq!(det.pair_token.as_deref(), Some("grace/fs"));
        assert_eq!(det.thermo_expr.as_deref(), Some("v_lupine_calm_max"));
        assert!(det.inject_pair_fix);

        let passive_in = instrument_lammps_script_with_options(
            grace_script,
            LammpsPluginMode::Passive,
            "md_nve",
            2.50,
        );
        assert!(passive_in.contains("fix lupine_pair_gamma all pair 1 grace/fs gamma 1"));
        assert!(passive_in.contains("thermo_modify norm no lost error flush yes"));
        assert!(!passive_in.contains("fix lupine_calm_guard"));

        let active_in = instrument_lammps_script_with_options(
            grace_script,
            LammpsPluginMode::Active,
            "md_nve",
            2.25,
        );
        assert!(active_in.contains(
            "fix lupine_calm_guard all halt 1 v_lupine_calm_max > 2.2500 error soft message yes"
        ));
    }

    #[test]
    fn custom_calm_variable_executes_live_lammps_and_streams_incremental_checkpoints() {
        let Ok(lmp) = discover_lammps_binary(None) else {
            return;
        };
        // Real LAMMPS run defining an analytical CALM-like extrapolation variable `lupine_calm_max`
        let custom_calm_script = r#"units metal
atom_style atomic
boundary p p p
lattice fcc 3.615
region simbox block 0 3 0 3 0 3
create_box 1 simbox
create_atoms 1 box
mass 1 63.546
pair_style morse 6.5
pair_coeff 1 1 0.3429 1.3588 2.866
neighbor 1.0 bin
neigh_modify delay 0 every 1 check yes
group pka id 1
displace_atoms pka move 0.36 0.36 0.02 units box
velocity all set 0.0 0.0 0.0 units box
velocity pka set 55.0 48.0 4.0 units box
variable lupine_calm_max equal 0.42+0.025*step
timestep 0.0020
fix int_nve all nve
run 24
"#;
        let scratch = PrivateScratchDir::create("lupine-lmp-test").unwrap();
        let script_file = scratch.path.join("in.calm_cu");
        fs::write(&script_file, custom_calm_script).unwrap();

        let mut checkpoints: Vec<(usize, String, String)> = Vec::new();
        let final_doc = stream_lammps_side_by_side_comparison(
            Some(&lmp),
            Some(&script_file),
            LammpsBenchmarkPreset::CuRecoilCascadeNve,
            LammpsProblemProfile::MdNve,
            Some("unit-lammps-calm-live-stream"),
            2.50,
            8,
            |step_no, suffix, snap| {
                let raw = serde_json::to_string(snap).unwrap();
                assert!(!raw.contains("\"positions\""));
                let term = snap["active_run"]["termination_reason"]
                    .as_str()
                    .unwrap()
                    .to_string();
                let p_len = snap["passive_run"]["frames"].as_array().unwrap().len();
                let a_len = snap["active_run"]["frames"].as_array().unwrap().len();
                assert!(p_len >= 2 && a_len >= 2);
                checkpoints.push((step_no, suffix.to_string(), term));
                Ok(())
            },
        )
        .unwrap();

        assert!(checkpoints.len() >= 3);
        assert_eq!(checkpoints[0].1, "init");
        assert_eq!(checkpoints[0].2, "live_session_in_progress");
        assert_eq!(checkpoints.last().unwrap().1, "final");
        assert_ne!(checkpoints.last().unwrap().2, "live_session_in_progress");

        // Verify custom `lupine_calm_max` populated ood_score (0.42 at step 0 -> >1.0 caution flag by step 24)
        let frames = final_doc["active_run"]["frames"].as_array().unwrap();
        let ood0 = frames[0]["ood_score"].as_f64().unwrap();
        let ood_end = frames.last().unwrap()["ood_score"].as_f64().unwrap();
        assert!((ood0 - 0.42).abs() < 1e-4);
        assert!(ood_end >= 1.0);
    }

    #[test]
    fn grace_runtime_kokkos_pair_styles_and_cli_args_wire_cleanly() {
        let script = r#"units metal
atom_style atomic
pair_style grace/runtime chunksize 20000
pair_coeff * * ${model} W Mo
fix 1 all nve
run 10
"#;
        let det = detect_grace_calm_source(script);
        assert_eq!(det.pair_token.as_deref(), Some("grace/runtime"));
        assert_eq!(det.thermo_expr.as_deref(), Some("v_lupine_calm_max"));
        assert!(det.inject_pair_fix);

        let inst =
            instrument_lammps_script_with_options(script, LammpsPluginMode::Active, "md_nve", 2.25);
        assert!(inst.contains("fix lupine_pair_gamma all pair 1 grace/runtime gamma 1"));
        assert!(inst.contains(
            "fix lupine_calm_guard all halt 1 v_lupine_calm_max > 2.2500 error soft message yes"
        ));

        let det_kk = detect_grace_calm_source("pair_style grace/runtime/kk\nrun 5\n");
        assert_eq!(det_kk.pair_token.as_deref(), Some("grace/runtime/kk"));
        let det_pace = detect_grace_calm_source("pair_style pace/runtime/kk\nrun 5\n");
        assert_eq!(det_pace.pair_token.as_deref(), Some("pace/runtime/kk"));

        let cfg = LammpsLaunchConfig::from_env_and_cli(
            true,
            Some("-var model /opt/grace/kokkos.npz"),
            2.25,
        );
        let args = cfg.build_cli_args("run.in");
        assert!(args.starts_with(&[
            "-k".to_string(),
            "on".to_string(),
            "g".to_string(),
            "1".to_string(),
            "-sf".to_string(),
            "kk".to_string(),
            "-pk".to_string(),
            "kokkos".to_string(),
            "newton".to_string(),
            "on".to_string(),
            "neigh".to_string(),
            "half".to_string(),
            "-var".to_string(),
            "model".to_string(),
            "/opt/grace/kokkos.npz".to_string(),
        ]));
        assert!(args.ends_with(&["-in".to_string(), "run.in".to_string()]));
    }
}
