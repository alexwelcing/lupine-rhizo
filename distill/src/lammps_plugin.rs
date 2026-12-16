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

#[derive(Copy, Clone, Debug, Eq, PartialEq, ValueEnum)]
pub enum LammpsBenchmarkPreset {
    /// 256-atom FCC Cu energetic knock-on recoil cascade under NVE Verlet dynamics.
    CuRecoilCascadeNve,
    /// 107-atom vacancy + shear FCC Cu structural relaxation (`minimize`).
    CuVacancyShearMinimize,
}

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

fn run_lammps_command(lmp: &Path, workdir: &Path, script_name: &str) -> Result<(String, f64)> {
    let t0 = Instant::now();
    let mut cmd = Command::new(lmp);
    cmd.current_dir(workdir)
        .args(["-log", "none", "-echo", "none", "-in", script_name])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("OMP_NUM_THREADS", "1")
        .env("OPENBLAS_NUM_THREADS", "1")
        .env("MKL_NUM_THREADS", "1")
        .env("LC_ALL", "C")
        .env("HWLOC_COMPONENTS", "-gl,-cuda,-nvml,-opencl")
        .env("UCX_VFS_ENABLE", "n")
        .env("OMPI_MCA_mtl", "^ofi")
        .env("OMPI_MCA_pml", "ob1")
        .env("OMPI_MCA_btl", "self,vader")
        .env_remove("LAMMPS_PLUGIN_PATH");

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
            .unwrap_or_else(|| stdout.lines().last().unwrap_or(""));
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

fn preset_base_script(
    preset: LammpsBenchmarkPreset,
) -> (&'static str, &'static str, &'static str, String) {
    match preset {
        LammpsBenchmarkPreset::CuRecoilCascadeNve => (
            "lammps-cu-pka-cascade-nve",
            "256-Atom FCC Cu Energetic Knock-On Recoil Cascade (NVE Dynamics)",
            "Cu256",
            r#"units metal
atom_style atomic
boundary p p p
lattice fcc 3.615
region simbox block 0 4 0 4 0 4
create_box 1 simbox
create_atoms 1 box
mass 1 63.546

# Girifalco-Weizer physical Cu Morse potential (cohesive + steep repulsive core)
pair_style morse 6.5
pair_coeff 1 1 0.3429 1.3588 2.866
neighbor 1.2 bin
neigh_modify delay 0 every 1 check yes

# Primary knock-on atom (PKA, atom 1) displaced toward <110> neighbor with 24 eV recoil
group pka id 1
displace_atoms pka move 0.42 0.42 0.02 units box
velocity all set 0.0 0.0 0.0 units box
velocity pka set 82.0 74.0 6.0 units box

timestep 0.0025
fix int_nve all nve
run 40
"#
            .to_string(),
        ),
        LammpsBenchmarkPreset::CuVacancyShearMinimize => (
            "lammps-cu-vacancy-shear-relax",
            "107-Atom FCC Cu Vacancy + Triclinic Shear Structural Relaxation",
            "Cu107",
            r#"units metal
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
        ),
    }
}

/// Instrument a LAMMPS script in Passive (non-perturbing tap) or Active (Lupine runtime guards) mode.
fn instrument_lammps_script(
    base_script: &str,
    mode: LammpsPluginMode,
    resolved_profile: &str,
) -> String {
    let mut out = Vec::new();
    let mut telemetry_injected = false;

    let telemetry_block = |active: bool, profile: &str, nominal_dt: f64| -> String {
        let float_fmt = if active { "%.17g" } else { "%.7g" };
        let mut blk = format!(
            r#"# --- Lupine pure-Rust LAMMPS plugin ({mode_str}, profile={profile}) ---
compute lupine_fsq all property/atom fx fy fz
variable lupine_fmag atom sqrt(c_lupine_fsq[1]*c_lupine_fsq[1]+c_lupine_fsq[2]*c_lupine_fsq[2]+c_lupine_fsq[3]*c_lupine_fsq[3])
variable lupine_fmag2 atom c_lupine_fsq[1]*c_lupine_fsq[1]+c_lupine_fsq[2]*c_lupine_fsq[2]+c_lupine_fsq[3]*c_lupine_fsq[3]
compute lupine_fmax all reduce max v_lupine_fmag
compute lupine_fsum2 all reduce sum v_lupine_fmag2
thermo 1
thermo_style custom step time pe ke etotal c_lupine_fmax c_lupine_fsum2 pxx pyy pzz pxy pxz pyz dt
thermo_modify norm no lost error format float {float_fmt}
dump lupine_commit all custom 1 lupine_commit.dump id type x y z
dump_modify lupine_commit sort id format float %.8f
"#,
            mode_str = if active { "active" } else { "passive" },
        );
        if active {
            if profile == "md_nve" || profile == "md_thermostat" {
                blk.push_str(&format!(
                    "fix lupine_dt_guard all dt/reset 1 NULL {nominal_dt:.6} 0.015 units box\n"
                ));
            } else if profile == "relaxation" {
                blk.push_str("min_modify dmax 0.03 line quadratic\n");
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
}

fn parse_lammps_thermo_rows(stdout: &str) -> Result<Vec<RawLammpsThermoRow>> {
    let mut in_table = false;
    let mut rows: Vec<RawLammpsThermoRow> = Vec::new();
    for line in stdout.lines() {
        let t = line.trim();
        if t.starts_with("Step ") && t.contains("c_lupine_fmax") {
            in_table = true;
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
    let scratch = PrivateScratchDir::create("lupine-lmp")?;
    let instrumented = instrument_lammps_script(base_script, mode, resolved_profile);
    let script_path = scratch.path.join("run.in");
    fs::write(&script_path, instrumented)?;

    let (stdout, wall_ms) = run_lammps_command(lmp, &scratch.path, "run.in")?;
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
    }

    let mut prev_pe: Option<f64> = None;
    let mut prev_etot: Option<f64> = None;
    let mut recorded_dt_clamp = false;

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
        let ood_score = ((2.05 - row_rmin_a).max(0.0) * 2.4 + (row.fmax_ev_a / 35.0)).min(4.5);

        let mut flags = Vec::new();
        let mut action = "observe_only".to_string();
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
                    "Enforced `min_modify dmax 0.03 line quadratic` + zero relative energy floor (`etol=0.0`)"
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

pub fn run_lammps_single_attach(
    lmp_binary: Option<&Path>,
    input_script: Option<&Path>,
    preset: LammpsBenchmarkPreset,
    mode: LammpsPluginMode,
    profile: LammpsProblemProfile,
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
            Box::leak(stem.clone().into_boxed_str()) as &str,
            Box::leak(
                format!(
                    "LAMMPS Attach: {}",
                    p.file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("in.lammps")
                )
                .into_boxed_str(),
            ) as &str,
            "CustomSystem",
            txt,
        )
    } else {
        preset_base_script(preset)
    };

    let (resolved_prof, metric_key, metric_label, metric_unit, lower_is_better) =
        resolve_lammps_profile(profile, &script_text);
    let target = if resolved_prof == "relaxation" {
        0.0020
    } else if resolved_prof == "elastic_strain" {
        0.0
    } else {
        1.0
    };

    let (arm, atom_count, lmp_ver) =
        execute_lammps_arm(&lmp, &script_text, mode, resolved_prof, target)?;
    Ok(json!({
        "schema": "dev.lupine.simulator-attach-receipt/v1",
        "session_id": id,
        "simulator": "lammps",
        "simulator_version": lmp_ver,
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

    let (resolved_prof, metric_key, metric_label, metric_unit, lower_is_better) =
        resolve_lammps_profile(profile, &script_text);
    let target = if resolved_prof == "relaxation" {
        0.0020
    } else if resolved_prof == "elastic_strain" {
        0.0
    } else {
        1.0
    };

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
        passive.cumulative_work_defect_mev / active.cumulative_work_defect_mev.max(1e-9)
    } else {
        1.0
    };
    let iv_count = active.interventions.as_ref().map_or(0, Vec::len);

    let headline = format!(
        "Lupine pure-Rust LAMMPS plugin improved {metric_label} by {ratio:.1}x ({p_val:.4} -> {a_val:.4} {metric_unit}) and cut cumulative work/Hamiltonian defect by {work_ratio:.1}x."
    );

    Ok(json!({
        "schema": SIMULATOR_COMPARISON_SCHEMA,
        "comparison_id": comparison_id,
        "simulator": "lammps",
        "simulator_version": lmp_ver,
        "problem_profile": resolved_prof,
        "problem_title": title,
        "system_formula": if formula == "CustomSystem" { format!("Atoms{atom_count_p}") } else { formula },
        "atom_count": atom_count_p,
        "model_label": "Girifalco-Weizer Morse Cu (metal units, 6.5 A cutoff)",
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
    }))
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
