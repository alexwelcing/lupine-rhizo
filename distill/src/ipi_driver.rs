//! `lupinectl serve-ipi`: a pre-commit `i-PI` proxy between an integrator and force engines.
//!
//! Toward the integrator (i-PI, ASE `SocketIOCalculator`, any `i-PI` server) it is an `i-PI`
//! **client**: it connects, answers `STATUS`, receives `INIT` / `POSDATA` and returns
//! `FORCEREADY`. Toward force engines (LAMMPS `fix ipi`, CP2K `&DRIVER`, Quantum ESPRESSO
//! `--ipi`, ASE `SocketClient`) it is an `i-PI` **server**: it listens and sends `STATUS` /
//! `INIT` / `POSDATA` / `GETFORCE`. Each `POSDATA` gets an O(N) triclinic MIC `r_min` and
//! `.calm.json` FP64 γ check *before* an engine is chosen: peaceful frames go to the fast engine,
//! OOD frames to the certified engine, core overlap to the certified engine or the built-in
//! C²-switched ZBL shield. Also here: built-in `LJ+ZBL` / `Morse+ZBL` evaluators (driver mode
//! when no engine is configured), the loopback WebSocket cockpit (`LPT2` + `ipi_control` /
//! `ipi_telemetry`), `0600` `.extxyz` relabel snapshots, and the `-pgid` process-group supervisor.

#![forbid(unsafe_code)]

use anyhow::{anyhow, bail, Context, Result};
use clap::ValueEnum;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, VecDeque};
use std::env;
use std::fmt::Write as _;
use std::fs;
use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};

use lupine_atomistic::{
    atomic_number_by_symbol, atomic_number_from_mass_amu, check_split,
    compute_virial_stress_margin_gpa, cordero_covalent_radius_a, cordero_zbl_contact_ood_proxy,
    element_or_fallback, format_hill_formula, fp32_ulp_mev_at_energy_ev, parse_atomistic_file,
    zbl_energy_and_deriv, PeriodicCell, ProblemProfile, RigidIonModel,
    DEFAULT_CALM_GAMMA_HALT_LIMIT, DEFAULT_MIN_PAIR_DISTANCE_A,
};
use lupine_protocol::{
    assert_no_raw_coordinates, canonical_structure_commitment_sha256, encode_lpt2_frames,
    ha_virial_tensor_to_voigt6_gpa, validate_simulator_comparison_doc, ActiveArmProvenance,
    IpiControlAction, IpiControlMessage, IpiForceReady, IpiHeader, IpiInitPacket, IpiMessage,
    IpiPosData, IpiRoutedBackend, IpiTelemetryMessage, OodSourceKind, PtxAttestationKind,
    RawTrajectoryFrame, SimulatorArm, SimulatorComparisonDoc, SimulatorFrame,
    SimulatorIntervention, SimulatorSummary, SIMULATOR_COMPARISON_SCHEMA,
};

use crate::byo_trajectory::{
    assert_valid_simulator_comparison_doc, load_calm_sidecar_file, write_utf8_atomic_0600,
    ByoProblemProfile, DEFAULT_LPT2_REANCHOR_STRIDE,
};
use crate::lammps_plugin::{
    encode_ws_binary_frame, parse_strict_loopback_bind_addr, websocket_accept_key,
    write_lptraj_atomic_0600,
};

/// Default grace period (seconds) between `SIGTERM` and `SIGKILL` when tearing down a `-pgid` tree.
pub const DEFAULT_KILL_GRACE_SECONDS: u64 = 10;

/// Default radial neighbor cutoff (`Å`) for built-in pair potentials and `PeriodicCell` MIC perception.
const BUILTIN_POTENTIAL_RCUT_A: f64 = 6.0;

/// Largest share of the wall time spent refreshing the live trajectory view. Every refresh encodes the whole
/// run so far, so without a limit the cost of a step would grow with the length of the run.
const LIVE_VIEW_TIME_SHARE: f64 = 0.1;

/// Largest change that the electrostatic cutoffs may make to the energy of a cell (`eV`).
const ELECTROSTATIC_TOLERANCE_EV: f64 = 1e-6;

#[inline]
fn round6(v: f64) -> f64 {
    if !v.is_finite() {
        0.0
    } else {
        (v * 1_000_000.0).round() / 1_000_000.0
    }
}

#[inline]
fn round8(v: f64) -> f64 {
    if !v.is_finite() {
        0.0
    } else {
        (v * 100_000_000.0).round() / 100_000_000.0
    }
}

// ============================================================================
// 1. Multi-Rank MPI / SLURM Process-Group Supervision (`-pgid`, Zero `unsafe`)
// ============================================================================

/// SLURM and MPI scheduler step metadata inspected before spawning or terminating child trees.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlurmStepMetadata {
    pub slurm_job_id: Option<String>,
    pub slurm_step_id: Option<String>,
    pub slurm_ntasks: Option<u32>,
    pub mpi_world_size: Option<u32>,
    pub launcher_is_srun: bool,
}

impl SlurmStepMetadata {
    /// Inspect SLURM / MPI environment variables and the child launcher command.
    pub fn from_env_and_command(command: &[String]) -> Self {
        Self::from_lookup(command, |key| env::var(key).ok())
    }

    /// Deterministic metadata constructor accepting a custom env lookup closure.
    pub fn from_lookup<F>(command: &[String], lookup: F) -> Self
    where
        F: Fn(&str) -> Option<String>,
    {
        let clean_digits = |raw: Option<String>| -> Option<String> {
            let s = raw?.trim().to_owned();
            (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())).then_some(s)
        };
        let clean_step = |raw: Option<String>| -> Option<String> {
            let s = raw?.trim().to_owned();
            (!s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.'))
                .then_some(s)
        };

        let slurm_job_id =
            clean_digits(lookup("SLURM_JOB_ID")).or_else(|| clean_digits(lookup("SLURM_JOBID")));
        let slurm_step_id =
            clean_step(lookup("SLURM_STEP_ID")).or_else(|| clean_step(lookup("SLURM_STEPID")));
        let slurm_ntasks = lookup("SLURM_NTASKS")
            .or_else(|| lookup("SLURM_NPROCS"))
            .and_then(|s| s.trim().parse::<u32>().ok())
            .filter(|&n| n > 0);
        let mpi_world_size = lookup("OMPI_COMM_WORLD_SIZE")
            .or_else(|| lookup("PMI_SIZE"))
            .or_else(|| lookup("MV2_COMM_WORLD_SIZE"))
            .and_then(|s| s.trim().parse::<u32>().ok())
            .filter(|&n| n > 0);

        let launcher_is_srun = command
            .first()
            .and_then(|c| Path::new(c).file_name())
            .and_then(|s| s.to_str())
            .is_some_and(|name| name == "srun");

        Self {
            slurm_job_id,
            slurm_step_id,
            slurm_ntasks,
            mpi_world_size,
            launcher_is_srun,
        }
    }

    /// Return `<SLURM_JOB_ID>.<SLURM_STEP_ID>` when supervising a dedicated numeric `srun` step
    /// (excluding `"batch"` and `"extern"` so the outer batch shell is never self-cancelled).
    pub fn isolated_srun_step_target(&self) -> Option<String> {
        if !self.launcher_is_srun {
            return None;
        }
        let job_id = self.slurm_job_id.as_deref()?;
        let step_id = self.slurm_step_id.as_deref()?;
        if !step_id.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        Some(format!("{job_id}.{step_id}"))
    }
}

#[cfg(unix)]
fn resolve_kill_binary() -> &'static str {
    if Path::new("/bin/kill").is_file() {
        "/bin/kill"
    } else if Path::new("/usr/bin/kill").is_file() {
        "/usr/bin/kill"
    } else {
        "kill"
    }
}

#[cfg(unix)]
fn signal_unix_process_group(pgid: u32, sig_arg: &str) -> bool {
    if pgid <= 1 {
        return false;
    }
    let neg_pgid = format!("-{pgid}");
    Command::new(resolve_kill_binary())
        .args([sig_arg, "--", &neg_pgid])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|st| st.success())
}

#[cfg(unix)]
pub fn pgid_has_living_members(pgid: u32) -> bool {
    signal_unix_process_group(pgid, "-0")
}

#[cfg(unix)]
fn signal_slurm_step_best_effort(step_target: &str, sig_name: &str) {
    let sig_flag = format!("--signal={sig_name}");
    let _ = Command::new("scancel")
        .args([&sig_flag, step_target])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Safe Unix process-group (`-pgid`) child supervisor ensuring multi-rank `mpirun` / `mpiexec` / `srun`
/// simulator trees leave **zero orphaned ranks** on breach, timeout, error, or normal shutdown.
pub struct SupervisedProcessGroup {
    child: Child,
    pgid: u32,
    kill_grace_seconds: u64,
    slurm_meta: SlurmStepMetadata,
    cleaned_up: bool,
}

impl SupervisedProcessGroup {
    /// Spawn `command` inside a dedicated process group (`CommandExt::process_group(0)` on Unix).
    pub fn spawn(
        command: &[String],
        stdout_file: fs::File,
        stderr_file: fs::File,
        extra_envs: &[(&str, &str)],
        kill_grace_seconds: u64,
    ) -> Result<Self> {
        if command.is_empty() {
            bail!("supervised child command cannot be empty");
        }
        let slurm_meta = SlurmStepMetadata::from_env_and_command(command);
        let mut cmd = Command::new(&command[0]);
        cmd.args(&command[1..])
            .stdin(Stdio::null())
            .stdout(Stdio::from(stdout_file))
            .stderr(Stdio::from(stderr_file));
        for &(k, v) in extra_envs {
            cmd.env(k, v);
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt as _;
            cmd.process_group(0);
        }
        let child = cmd
            .spawn()
            .with_context(|| format!("failed spawning child process group '{}'", command[0]))?;
        let pgid = child.id();
        Ok(Self {
            child,
            pgid,
            kill_grace_seconds,
            slurm_meta,
            cleaned_up: false,
        })
    }

    #[allow(dead_code)]
    #[inline]
    pub fn pgid(&self) -> u32 {
        self.pgid
    }

    #[allow(dead_code)]
    #[inline]
    pub fn slurm_metadata(&self) -> &SlurmStepMetadata {
        &self.slurm_meta
    }

    /// Non-blocking check whether the group leader has exited; if it has exited, also sweeps any
    /// lingering background rank processes left in `-<pgid>`.
    pub fn try_wait(&mut self) -> Result<Option<ExitStatus>> {
        let status = self.child.try_wait()?;
        if status.is_some() {
            self.sweep_orphans_after_leader_exit();
        }
        Ok(status)
    }

    /// After the direct child process exits, verify `-<pgid>` is empty and clean up any stragglers.
    pub fn sweep_orphans_after_leader_exit(&mut self) {
        if self.cleaned_up {
            return;
        }
        #[cfg(unix)]
        {
            if pgid_has_living_members(self.pgid) {
                let _ = self.terminate_group();
                return;
            }
        }
        self.cleaned_up = true;
    }

    /// Terminate the entire process group (`SIGTERM` to `-<pgid>`, wait up to `kill_grace_seconds`
    /// until *every* member in `-<pgid>` exits, then escalate to `SIGKILL` on `-<pgid>`).
    pub fn terminate_group(&mut self) -> Option<ExitStatus> {
        let mut exit_status = self.child.try_wait().ok().flatten();

        #[cfg(unix)]
        {
            if !pgid_has_living_members(self.pgid) && exit_status.is_some() {
                self.cleaned_up = true;
                return exit_status;
            }

            if let Some(step_target) = self.slurm_meta.isolated_srun_step_target() {
                signal_slurm_step_best_effort(&step_target, "TERM");
            }
            let _ = signal_unix_process_group(self.pgid, "-TERM");

            let grace = Duration::from_secs(self.kill_grace_seconds);
            let deadline = Instant::now() + grace;
            loop {
                if exit_status.is_none() {
                    exit_status = self.child.try_wait().ok().flatten();
                }
                if !pgid_has_living_members(self.pgid) && exit_status.is_some() {
                    self.cleaned_up = true;
                    return exit_status;
                }
                if Instant::now() >= deadline {
                    break;
                }
                thread::sleep(Duration::from_millis(15));
            }

            if let Some(step_target) = self.slurm_meta.isolated_srun_step_target() {
                signal_slurm_step_best_effort(&step_target, "KILL");
            }
            let _ = signal_unix_process_group(self.pgid, "-KILL");
            let _ = self.child.kill();
            if exit_status.is_none() {
                exit_status = self.child.wait().ok();
            }

            let kill_reap_deadline = Instant::now() + Duration::from_millis(300);
            while pgid_has_living_members(self.pgid) && Instant::now() < kill_reap_deadline {
                thread::sleep(Duration::from_millis(10));
            }
            self.cleaned_up = true;
            exit_status
        }

        #[cfg(not(unix))]
        {
            if exit_status.is_none() {
                let _ = self.child.kill();
                exit_status = self.child.wait().ok();
            }
            self.cleaned_up = true;
            exit_status
        }
    }
}

impl Drop for SupervisedProcessGroup {
    fn drop(&mut self) {
        if !self.cleaned_up {
            let _ = self.terminate_group();
        }
    }
}

// ============================================================================
// 2. Species & Template Resolution (`--species` / `--template` / `INIT` JSON)
// ============================================================================

/// Parse a comma- or whitespace-separated species list (e.g. `"Cu,Zr"`, `"Fe Ni Cr"`, `"29,40"`).
pub fn parse_species_list(spec: &str) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    for tok in spec.split([',', ' ', '\t', ';']).filter(|s| !s.is_empty()) {
        let z = atomic_number_by_symbol(tok)
            .ok_or_else(|| anyhow!("unrecognized chemical element symbol or Z '{tok}'"))?;
        out.push(z);
    }
    if out.is_empty() {
        bail!("--species list cannot be empty");
    }
    Ok(out)
}

/// Extract species atomic numbers from an `i-PI` `INIT` payload when formatted as JSON
/// (`{"species":["Cu","Zr"]}`, `{"elements":[...]}`, `{"atomic_numbers":[29,40]}`, `["Cu","Zr"]`)
/// or a whitespace/comma-separated list of element tokens.
pub fn parse_species_from_init_bytes(init_bytes: &[u8]) -> Option<Vec<u8>> {
    let text = std::str::from_utf8(init_bytes).ok()?.trim();
    if text.is_empty() {
        return None;
    }

    if let Ok(val) = serde_json::from_str::<Value>(text) {
        let arr_opt = match &val {
            Value::Array(a) => Some(a),
            Value::Object(map) => map
                .get("species")
                .or_else(|| map.get("elements"))
                .or_else(|| map.get("symbols"))
                .or_else(|| map.get("atomic_numbers"))
                .and_then(Value::as_array),
            _ => None,
        };
        if let Some(arr) = arr_opt {
            let mut zs = Vec::with_capacity(arr.len());
            for item in arr {
                if let Some(s) = item.as_str() {
                    zs.push(atomic_number_by_symbol(s)?);
                } else {
                    let n = item.as_u64()?;
                    if (1..=118).contains(&n) {
                        zs.push(n as u8);
                    } else {
                        return None;
                    }
                }
            }
            if !zs.is_empty() {
                return Some(zs);
            }
        }
        return None;
    }

    parse_species_list(text).ok()
}

/// Pure-Rust parser for LAMMPS `read_data` (`lammps-data`) structure files, resolving
/// `Masses` (`type -> Z` via `# Symbol` comment or standard atomic weight) and `Atoms`
/// (`atomic`, `charge`, `full`, `molecular`, `bond`, `angle`) sorted by 1-based `atom_id`.
pub fn parse_lammps_data_template_bytes(bytes: &[u8]) -> Result<Vec<u8>> {
    let text =
        std::str::from_utf8(bytes).context("LAMMPS data template file is not valid UTF-8")?;

    let mut expected_atoms: Option<usize> = None;
    let mut n_atom_types: Option<u32> = None;
    let mut type_to_z: BTreeMap<u32, u8> = BTreeMap::new();
    let mut atoms_by_id: Vec<(u64, u32)> = Vec::new();

    #[derive(Copy, Clone, Eq, PartialEq)]
    enum Section {
        Header,
        Masses,
        Atoms,
        Other,
    }
    let mut section = Section::Header;
    let mut atom_style_hint = String::new();

    for raw_line in text.lines() {
        let (code_part, comment_part) = match raw_line.split_once('#') {
            Some((c, cm)) => (c.trim(), Some(cm.trim())),
            None => (raw_line.trim(), None),
        };
        if code_part.is_empty() {
            continue;
        }

        let first_word = code_part.split_whitespace().next().unwrap_or("");
        if code_part.eq_ignore_ascii_case("Masses") {
            section = Section::Masses;
            continue;
        }
        if code_part.eq_ignore_ascii_case("Atoms") {
            section = Section::Atoms;
            atom_style_hint = comment_part
                .unwrap_or("")
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            continue;
        }
        if matches!(
            first_word,
            "Velocities"
                | "Bonds"
                | "Angles"
                | "Dihedrals"
                | "Impropers"
                | "Pair"
                | "Bond"
                | "Angle"
                | "Dihedral"
                | "Improper"
                | "Ellipsoids"
                | "Lines"
                | "Triangles"
                | "Bodies"
        ) && code_part
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic())
        {
            section = Section::Other;
            continue;
        }

        match section {
            Section::Header => {
                let toks: Vec<&str> = code_part.split_whitespace().collect();
                if toks.len() == 2 && toks[1].eq_ignore_ascii_case("atoms") {
                    if let Ok(n) = toks[0].parse::<usize>() {
                        expected_atoms = Some(n);
                    }
                } else if toks.len() == 3
                    && toks[1].eq_ignore_ascii_case("atom")
                    && toks[2].eq_ignore_ascii_case("types")
                {
                    if let Ok(nt) = toks[0].parse::<u32>() {
                        n_atom_types = Some(nt);
                    }
                }
            }
            Section::Masses => {
                let mut iter = code_part.split_whitespace();
                let Some(t_str) = iter.next() else {
                    continue;
                };
                let Some(m_str) = iter.next() else {
                    continue;
                };
                let Ok(type_id) = t_str.parse::<u32>() else {
                    continue;
                };
                let Ok(mass_amu) = m_str.parse::<f64>() else {
                    continue;
                };
                let z_from_comment = comment_part
                    .and_then(|cm| cm.split_whitespace().next())
                    .and_then(atomic_number_by_symbol);
                let z = z_from_comment
                    .or_else(|| atomic_number_from_mass_amu(mass_amu, false))
                    .unwrap_or(29);
                type_to_z.insert(type_id, z);
            }
            Section::Atoms => {
                let toks: Vec<&str> = code_part.split_whitespace().collect();
                if toks.len() < 5 {
                    continue;
                }
                let Ok(atom_id) = toks[0].parse::<u64>() else {
                    continue;
                };
                let max_t = n_atom_types.unwrap_or(128).max(1);
                let type_col = match atom_style_hint.as_str() {
                    "full" | "molecular" | "bond" | "angle" => 2,
                    "atomic" | "charge" | "dipole" | "electron" | "spin" => 1,
                    _ => {
                        let c1_ok = toks[1]
                            .parse::<u32>()
                            .is_ok_and(|t| (1..=max_t).contains(&t));
                        if toks.len() == 5 || toks.len() == 8 || c1_ok {
                            1
                        } else {
                            2
                        }
                    }
                };
                let atom_type = toks
                    .get(type_col)
                    .and_then(|s| s.parse::<u32>().ok())
                    .ok_or_else(|| {
                        anyhow!("failed parsing atom_type in LAMMPS data Atoms line '{code_part}'")
                    })?;
                atoms_by_id.push((atom_id, atom_type));
            }
            Section::Other => {}
        }
    }

    if atoms_by_id.is_empty() {
        bail!("LAMMPS data template contains 0 parsed Atoms records");
    }
    if let Some(exp) = expected_atoms {
        if exp != atoms_by_id.len() {
            bail!(
                "LAMMPS data header declared {exp} atoms, but Atoms section contained {}",
                atoms_by_id.len()
            );
        }
    }
    atoms_by_id.sort_by_key(|&(id, _)| id);

    let mut out = Vec::with_capacity(atoms_by_id.len());
    for (_, t) in atoms_by_id {
        let z = type_to_z
            .get(&t)
            .copied()
            .unwrap_or_else(|| u8::try_from(t).ok().filter(|&v| v <= 118).unwrap_or(29));
        out.push(z);
    }
    Ok(out)
}

/// Load template atomic numbers from `.extxyz`, `.xyz`, `POSCAR`/`CONTCAR`, `OUTCAR`,
/// `.lammpstrj`, or LAMMPS `read_data` (`lammps-data`) file.
pub fn load_template_atomic_numbers(path: &Path) -> Result<Vec<u8>> {
    if let Ok((_, frames)) = parse_atomistic_file(path, None) {
        if let Some(first) = frames.first() {
            if !first.atomic_numbers.is_empty() {
                return Ok(first.atomic_numbers.clone());
            }
        }
    }
    let bytes = fs::read(path)
        .with_context(|| format!("failed reading template structure '{}'", path.display()))?;
    parse_lammps_data_template_bytes(&bytes).with_context(|| {
        format!(
            "template '{}' could not be parsed as extxyz, POSCAR, lammpstrj, or lammps-data",
            path.display()
        )
    })
}

fn expand_species_for_natoms(
    raw: &[u8],
    natoms: usize,
    strict_exact_count: bool,
) -> Result<Vec<u8>> {
    if raw.is_empty() {
        return Ok(vec![29_u8; natoms]);
    }
    if raw.len() == natoms {
        return Ok(raw.to_vec());
    }
    if strict_exact_count {
        bail!(
            "template structure has {} atoms, which disagrees with i-PI POSDATA natoms ({natoms})",
            raw.len()
        );
    }
    if raw.len() == 1 {
        return Ok(vec![raw[0]; natoms]);
    }
    Ok((0..natoms).map(|idx| raw[idx % raw.len()]).collect())
}

// ============================================================================
// 3. Built-In Pure-Rust Potentials (`lj-zbl` & `morse-zbl`)
// ============================================================================

/// Built-in zero-Python atomistic pair potential for standalone `lupinectl serve-ipi` runs.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, ValueEnum, Serialize, Deserialize)]
pub enum BuiltinIpiPotential {
    /// Lennard-Jones 12-6 outer potential with $C^2$-switched ZBL nuclear core-overlap shield (`fast` = `TF32`/`FP32` unshielded).
    LjZbl,
    /// Morse metallic/covalent outer potential with $C^2$-switched ZBL nuclear core-overlap shield (`fast` = `TF32`/`FP32` unshielded).
    #[default]
    MorseZbl,
}

impl BuiltinIpiPotential {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LjZbl => "lj-zbl",
            Self::MorseZbl => "morse-zbl",
        }
    }

    pub const fn model_label(self) -> &'static str {
        match self {
            Self::LjZbl => "Lupine Built-In LJ-12-6 + C2-ZBL Split Router",
            Self::MorseZbl => "Lupine Built-In Morse + C2-ZBL Split Router",
        }
    }
}

/// Energy (`eV`), Cartesian forces (`eV/Å`), and `3×3` virial (`eV`) returned by an evaluator.
#[derive(Clone, Debug)]
pub struct PotentialEvalOutput {
    pub energy_ev: f64,
    pub forces_ev_per_a: Vec<[f64; 3]>,
    pub virial_ev: [f64; 9],
}

#[inline]
fn round_tf32(val: f64) -> f64 {
    let f = val as f32;
    if !f.is_finite() {
        return 0.0;
    }
    f64::from(f32::from_bits(f.to_bits() & 0xFFFF_E000))
}

#[inline]
fn pair_outer_params(pot: BuiltinIpiPotential, z1: u8, z2: u8) -> (f64, f64, f64) {
    let r_cov_sum = f64::from(cordero_covalent_radius_a(z1) + cordero_covalent_radius_a(z2));
    match pot {
        BuiltinIpiPotential::MorseZbl => {
            if z1 == 29 && z2 == 29 {
                // Girifalco & Weizer (1959) FCC Cu Morse parameters: D_e, alpha, r_0
                (0.3429, 1.3588, 2.866)
            } else {
                (0.35, 1.38, (1.06 * r_cov_sum).max(1.10))
            }
        }
        BuiltinIpiPotential::LjZbl => {
            if z1 == 18 && z2 == 18 {
                (0.01032, 3.405, 3.405 * 1.122_462_048_309_373)
            } else {
                let r_min = (1.04 * r_cov_sum).max(1.10);
                let sigma = r_min / 1.122_462_048_309_373;
                (0.24, sigma, r_min)
            }
        }
    }
}

#[inline]
fn raw_outer_energy_and_deriv(
    pot: BuiltinIpiPotential,
    r_a: f64,
    p0: f64,
    p1: f64,
    p2: f64,
) -> (f64, f64) {
    let r = r_a.max(1e-3);
    match pot {
        BuiltinIpiPotential::MorseZbl => {
            let (d_e, alpha, r0) = (p0, p1, p2);
            let u = (-alpha * (r - r0)).exp();
            let v = d_e * (u * u - 2.0 * u);
            let dv_dr = 2.0 * d_e * alpha * (u - u * u);
            (v, dv_dr)
        }
        BuiltinIpiPotential::LjZbl => {
            let (eps, sigma, _) = (p0, p1, p2);
            let sr = sigma / r;
            let sr2 = sr * sr;
            let sr6 = sr2 * sr2 * sr2;
            let sr12 = sr6 * sr6;
            let v = 4.0 * eps * (sr12 - sr6);
            let dv_dr = 4.0 * eps * (-12.0 * sr12 + 6.0 * sr6) / r;
            (v, dv_dr)
        }
    }
}

/// Force-shifted outer pair potential (`V(rcut) = 0`, `V'(rcut) = 0`).
#[inline]
fn shifted_outer_energy_and_deriv(
    pot: BuiltinIpiPotential,
    r_a: f64,
    rcut_a: f64,
    z1: u8,
    z2: u8,
) -> (f64, f64, f64) {
    let (p0, p1, r_eq) = pair_outer_params(pot, z1, z2);
    if r_a >= rcut_a {
        return (0.0, 0.0, r_eq);
    }
    let (v, dv) = raw_outer_energy_and_deriv(pot, r_a, p0, p1, r_eq);
    let (vc, dvc) = raw_outer_energy_and_deriv(pot, rcut_a, p0, p1, r_eq);
    let v_shift = v - vc - (r_a - rcut_a) * dvc;
    let dv_shift = dv - dvc;
    (v_shift, dv_shift, r_eq)
}

/// Certified IEEE-754 `FP64` evaluator with $C^2$-quintic-switched ZBL nuclear core-overlap shield.
pub fn evaluate_builtin_certified_fp64(
    pot: BuiltinIpiPotential,
    pcell: &PeriodicCell,
    atomic_numbers: &[u8],
    positions_a_f64: &[[f64; 3]],
    _positions_a_f32: &[[f32; 3]],
    min_distance_a: f64,
) -> PotentialEvalOutput {
    let n = positions_a_f64.len();
    let mut energy_ev = -3.50 * (n as f64);
    let mut forces = vec![[0.0_f64; 3]; n];
    let mut virial = [0.0_f64; 9];

    pcell.for_each_pair_within_cutoff_f64(
        positions_a_f64,
        BUILTIN_POTENTIAL_RCUT_A,
        |i, j, r, dr, _crossed| {
            if r <= 1e-9 || r >= BUILTIN_POTENTIAL_RCUT_A {
                return;
            }
            let zi = atomic_numbers.get(i).copied().unwrap_or(29);
            let zj = atomic_numbers.get(j).copied().unwrap_or(29);
            let (v_out, dv_out, r_eq) =
                shifted_outer_energy_and_deriv(pot, r, BUILTIN_POTENTIAL_RCUT_A, zi, zj);

            let r_switch_hi = min_distance_a.max(0.68 * r_eq).min(0.88 * r_eq.max(1.6));
            let r_switch_lo = (0.62 * r_switch_hi).max(0.35);

            let (v_pair, dv_dr) = if r <= r_switch_lo {
                zbl_energy_and_deriv(r, zi, zj)
            } else if r < r_switch_hi {
                let (v_zbl, dv_zbl) = zbl_energy_and_deriv(r, zi, zj);
                let span = (r_switch_hi - r_switch_lo).max(1e-6);
                let t = ((r - r_switch_lo) / span).clamp(0.0, 1.0);
                // Quintic C^2 smoothstep S(t) = t^3 (10 - 15 t + 6 t^2), S'(t) = 30 t^2 (1 - t)^2
                let s = t * t * t * (10.0 + t * (-15.0 + 6.0 * t));
                let ds_dr = (30.0 * t * t * (1.0 - t) * (1.0 - t)) / span;
                let v = (1.0 - s) * v_zbl + s * v_out;
                let dv = (1.0 - s) * dv_zbl + s * dv_out + ds_dr * (v_out - v_zbl);
                (v, dv)
            } else {
                (v_out, dv_out)
            };

            energy_ev += v_pair;
            // dr = r_j - r_i => F_j = -(dV/dr) * (dr / r), F_i = -F_j
            let f_over_r = -dv_dr / r;
            let fj = [f_over_r * dr[0], f_over_r * dr[1], f_over_r * dr[2]];
            for (fi_c, &fj_c) in forces[i].iter_mut().zip(fj.iter()) {
                *fi_c -= fj_c;
            }
            for (fj_dst, &fj_c) in forces[j].iter_mut().zip(fj.iter()) {
                *fj_dst += fj_c;
            }
            // Pairwise Cauchy virial W_{ab} = sum_{i<j} dr_a * F_{j,b}
            for (row_idx, &dra) in dr.iter().enumerate() {
                for (col_idx, &fjb) in fj.iter().enumerate() {
                    virial[row_idx * 3 + col_idx] += dra * fjb;
                }
            }
        },
    );

    PotentialEvalOutput {
        energy_ev,
        forces_ev_per_a: forces,
        virial_ev: virial,
    }
}

/// Evaluate a rigid-ion model and describe the error of its electrostatic sum.
///
/// With `verify`, the electrostatic energy is computed twice with different splitting parameters. The exact
/// energies are equal (`lean-spec`, `EwaldSplit.energy_split_invariant`), so a difference beyond what the
/// cutoffs and rounding allow is a fault, and no forces are returned.
fn evaluate_rigid_ion(
    model: &RigidIonModel,
    pcell: &PeriodicCell,
    atomic_numbers: &[u8],
    positions_a: &[[f64; 3]],
    verify: bool,
) -> Result<(PotentialEvalOutput, Value)> {
    let sum = model.evaluate(
        pcell,
        atomic_numbers,
        positions_a,
        ELECTROSTATIC_TOLERANCE_EV,
    )?;
    let split_check = if verify {
        let charges = model.charges_for(atomic_numbers)?;
        let check = check_split(pcell, positions_a, &charges, ELECTROSTATIC_TOLERANCE_EV)?;
        if !check.passes() {
            bail!(
                "electrostatic self-check failed: two equivalent splits differ by {:.3e} eV, more than \
                 the {:.3e} eV that cutoffs and rounding allow",
                check.difference_ev,
                check.allowed_ev
            );
        }
        serde_json::to_value(check)?
    } else {
        Value::Null
    };
    let e = &sum.electrostatics;
    let audit = json!({
        "split": e.split,
        "truncation_bound_ev": e.truncation_bound_ev,
        "force_truncation_bound_ev_per_a": e.force_truncation_bound_ev_per_a,
        "rounding_estimate_ev": e.rounding_estimate_ev,
        "split_check": split_check,
    });
    Ok((
        PotentialEvalOutput {
            energy_ev: sum.energy_ev,
            forces_ev_per_a: sum.forces_ev_per_a,
            virial_ev: sum.virial_ev,
        },
        audit,
    ))
}

/// The same result with its energy stored in `FP32` and its forces and virial in `TF32`.
fn stored_in_tf32(eval: &PotentialEvalOutput) -> PotentialEvalOutput {
    PotentialEvalOutput {
        energy_ev: f64::from(eval.energy_ev as f32),
        forces_ev_per_a: eval
            .forces_ev_per_a
            .iter()
            .map(|f| f.map(round_tf32))
            .collect(),
        virial_ev: eval.virial_ev.map(round_tf32),
    }
}

/// Fast surrogate evaluator emulating GPU `TF32` (10-bit mantissa) pair force rounding,
/// `FP32` extensive total-energy readout truncation, and unshielded short-range MLIP core softening.
pub fn evaluate_builtin_fast_tf32(
    pot: BuiltinIpiPotential,
    pcell: &PeriodicCell,
    atomic_numbers: &[u8],
    positions_a_f64: &[[f64; 3]],
    _positions_a_f32: &[[f32; 3]],
) -> PotentialEvalOutput {
    let n = positions_a_f64.len();
    let base_offset_f32 = (-3.50 * (n as f64)) as f32;
    let mut energy_acc_f32 = base_offset_f32;
    let mut forces = vec![[0.0_f64; 3]; n];
    let mut virial = [0.0_f64; 9];

    pcell.for_each_pair_within_cutoff_f64(
        positions_a_f64,
        BUILTIN_POTENTIAL_RCUT_A,
        |i, j, r, dr, _crossed| {
            if r <= 1e-9 || r >= BUILTIN_POTENTIAL_RCUT_A {
                return;
            }
            let zi = atomic_numbers.get(i).copied().unwrap_or(29);
            let zj = atomic_numbers.get(j).copied().unwrap_or(29);
            // Unshielded MLIP surrogate clamps effective short-range radius at `0.58 * r_eq`
            // (lacking ZBL nuclear 1/r repulsion) and rounds forces in TF32!
            let (_, _, r_eq) = pair_outer_params(pot, zi, zj);
            let r_eff = r.max(0.58 * r_eq);
            let (v_out, dv_out, _) =
                shifted_outer_energy_and_deriv(pot, r_eff, BUILTIN_POTENTIAL_RCUT_A, zi, zj);

            energy_acc_f32 += v_out as f32;
            let f_over_r = round_tf32(-dv_out / r);
            let fj = [
                round_tf32(f_over_r * dr[0]),
                round_tf32(f_over_r * dr[1]),
                round_tf32(f_over_r * dr[2]),
            ];
            for (fi_c, &fj_c) in forces[i].iter_mut().zip(fj.iter()) {
                *fi_c = (*fi_c as f32 - fj_c as f32) as f64;
            }
            for (fj_dst, &fj_c) in forces[j].iter_mut().zip(fj.iter()) {
                *fj_dst = (*fj_dst as f32 + fj_c as f32) as f64;
            }
            for (row_idx, &dra) in dr.iter().enumerate() {
                for (col_idx, &fjb) in fj.iter().enumerate() {
                    virial[row_idx * 3 + col_idx] += round_tf32(dra * fjb);
                }
            }
        },
    );

    PotentialEvalOutput {
        energy_ev: f64::from(energy_acc_f32),
        forces_ev_per_a: forces,
        virial_ev: virial,
    }
}

// ============================================================================
// 4. `i-PI` Socket Roles: Integrator-Facing Client + Engine-Facing Servers
// ============================================================================
//
// In the `i-PI` protocol the **integrator is the server**: i-PI itself or ASE
// `SocketIOCalculator` binds the socket and *sends* `STATUS` / `INIT` / `POSDATA` /
// `GETFORCE`. **Force engines are clients**: LAMMPS `fix ipi`, CP2K `&DRIVER`, Quantum
// ESPRESSO `pw.x --ipi`, ASE `SocketClient` (wrapping VASP, FHI-aims, DFTB+, ...) connect and
// *read*. `lupinectl serve-ipi` sits between them as a pre-commit proxy:
//
// ```text
//   integrator (i-PI / ASE)  <--client--  serve-ipi  --server-->  fast engine (LAMMPS, ...)
//                                                    --server-->  certified engine (DFT, ...)
// ```
//
// Toward the integrator it is an ordinary `i-PI` client driver (answers `STATUS`, receives
// `INIT` / `POSDATA`, returns `FORCEREADY`). Toward each engine it is an ordinary `i-PI`
// server (listens, sends `STATUS` / `INIT` / `POSDATA` / `GETFORCE`, reads `FORCEREADY`).

/// Directory prefix that i-PI, ASE, LAMMPS `fix ipi`, CP2K `&DRIVER` and Quantum ESPRESSO
/// `--ipi NAME:UNIX` all prepend to a bare UNIX socket name.
pub const IPI_UNIX_SOCKET_PREFIX: &str = "/tmp/ipi_";

/// Resolve an `i-PI` UNIX socket argument the way stock `i-PI` programs do.
///
/// A bare `NAME` (no `/`) maps to `/tmp/ipi_NAME`, so `--fast-unix lupine` binds exactly the
/// path LAMMPS dials for `fix 1 all ipi lupine 31415 unix`. A value containing `/` is used as a
/// literal filesystem path.
pub fn ipi_unix_socket_path(name_or_path: &str) -> PathBuf {
    let trimmed = name_or_path.trim();
    if trimmed.contains('/') {
        PathBuf::from(trimmed)
    } else {
        PathBuf::from(format!("{IPI_UNIX_SOCKET_PREFIX}{trimmed}"))
    }
}

#[derive(Clone, Debug)]
pub enum IpiEndpointSpec {
    #[cfg(unix)]
    Unix(PathBuf),
    Tcp(String),
}

impl IpiEndpointSpec {
    pub fn display_label(&self) -> String {
        match self {
            #[cfg(unix)]
            Self::Unix(p) => format!("unix:{}", p.display()),
            Self::Tcp(addr) => format!("tcp:{addr}"),
        }
    }

    /// Build an endpoint from mutually exclusive `--<flag>-unix NAME|PATH` / `--<flag>-tcp HOST:PORT`.
    pub fn from_flag_pair(
        flag: &str,
        unix: Option<&str>,
        tcp: Option<&str>,
    ) -> Result<Option<Self>> {
        match (unix, tcp) {
            (Some(_), Some(_)) => bail!("pass either --{flag}-unix or --{flag}-tcp, not both"),
            #[cfg(unix)]
            (Some(u), None) => {
                if u.trim().is_empty() {
                    bail!("--{flag}-unix needs a socket NAME or path");
                }
                Ok(Some(Self::Unix(ipi_unix_socket_path(u))))
            }
            #[cfg(not(unix))]
            (Some(_), None) => bail!("--{flag}-unix is only supported on Unix platforms"),
            (None, Some(t)) => {
                if t.trim().is_empty() {
                    bail!("--{flag}-tcp needs HOST:PORT");
                }
                Ok(Some(Self::Tcp(t.trim().to_string())))
            }
            (None, None) => Ok(None),
        }
    }
}

enum IpiStream {
    #[cfg(unix)]
    Unix(UnixStream),
    Tcp(TcpStream),
}

impl Read for IpiStream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            #[cfg(unix)]
            Self::Unix(s) => s.read(buf),
            Self::Tcp(s) => s.read(buf),
        }
    }
}

impl Write for IpiStream {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            #[cfg(unix)]
            Self::Unix(s) => s.write(buf),
            Self::Tcp(s) => s.write(buf),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            #[cfg(unix)]
            Self::Unix(s) => s.flush(),
            Self::Tcp(s) => s.flush(),
        }
    }
}

/// Which pre-commit lane an engine-facing `i-PI` server feeds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EngineLane {
    Fast,
    Certified,
}

impl EngineLane {
    fn as_str(self) -> &'static str {
        match self {
            Self::Fast => "fast",
            Self::Certified => "certified",
        }
    }

    fn env_prefix(self) -> &'static str {
        match self {
            Self::Fast => "LUPINE_IPI_FAST",
            Self::Certified => "LUPINE_IPI_CERTIFIED",
        }
    }
}

/// Fail if a `--spawn` child exited, quoting the tail of its log.
fn ensure_spawned_child_alive(
    supervised: &mut Option<SupervisedProcessGroup>,
    log_dir: Option<&Path>,
    spawn_command: &[String],
    waiting_for: &str,
) -> Result<()> {
    if let Some(sup) = supervised.as_mut() {
        if let Some(exit_st) = sup.try_wait()? {
            let tail = log_dir
                .and_then(|d| fs::read_to_string(d.join("spawn.log")).ok())
                .unwrap_or_default();
            let tail = tail.trim();
            let tail_short: String = tail
                .chars()
                .rev()
                .take(2000)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            bail!(
                "spawned command '{}' exited ({exit_st}) while serve-ipi was waiting for {waiting_for}{}",
                spawn_command.first().map_or("", String::as_str),
                if tail_short.is_empty() {
                    String::new()
                } else {
                    format!(": {tail_short}")
                }
            );
        }
    }
    Ok(())
}

/// `i-PI` **server** toward one force engine (LAMMPS `fix ipi`, CP2K, QE, ASE `SocketClient`).
///
/// The listener is bound before any `--spawn` child starts; the engine's connection is
/// accepted the first time a frame is routed to this lane.
struct EngineIpiServer {
    lane: EngineLane,
    listener: BoundIpiListener,
    _cleanup: UnixSocketCleanupGuard,
    stream: Option<IpiStream>,
}

impl EngineIpiServer {
    fn bind(lane: EngineLane, spec: &IpiEndpointSpec) -> Result<Self> {
        let (listener, cleanup) = BoundIpiListener::bind(spec)
            .with_context(|| format!("binding the {} engine i-PI listener", lane.as_str()))?;
        Ok(Self {
            lane,
            listener,
            _cleanup: cleanup,
            stream: None,
        })
    }

    fn label(&self) -> String {
        format!(
            "{} engine ({})",
            self.lane.as_str(),
            self.listener.display_label()
        )
    }

    fn child_env_pairs(&self) -> Vec<(String, String)> {
        self.listener.child_env_pairs(self.lane.env_prefix())
    }

    fn ensure_connected(
        &mut self,
        accept_timeout: Duration,
        supervised: &mut Option<SupervisedProcessGroup>,
        log_dir: Option<&Path>,
        spawn_command: &[String],
    ) -> Result<()> {
        if self.stream.is_some() {
            return Ok(());
        }
        let deadline = Instant::now() + accept_timeout;
        let label = self.label();
        loop {
            if let Some(s) = self.listener.try_accept()? {
                self.stream = Some(s);
                return Ok(());
            }
            ensure_spawned_child_alive(
                supervised,
                log_dir,
                spawn_command,
                &format!("the {label} to connect"),
            )?;
            if Instant::now() >= deadline {
                bail!(
                    "no i-PI engine connected to the {label} within {}s; start the engine \
                     (e.g. LAMMPS `fix ... ipi <name> <port> unix`) or raise --engine-accept-seconds",
                    accept_timeout.as_secs()
                );
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    /// Run one full server-side exchange: `STATUS` (+`INIT`) -> `POSDATA` -> `STATUS` ->
    /// `GETFORCE` -> read `FORCEREADY`.
    fn evaluate_posdata(
        &mut self,
        pos_data: &IpiPosData,
        init_pkt: Option<&IpiInitPacket>,
    ) -> Result<IpiForceReady> {
        let label = self.label();
        let stream = self
            .stream
            .as_mut()
            .ok_or_else(|| anyhow!("{label} is not connected"))?;

        IpiHeader::Status
            .write_to(stream)
            .map_err(|e| anyhow!("{label} STATUS write error: {e}"))?;
        stream.flush()?;
        let mut status = IpiHeader::read_from(stream)
            .map_err(|e| anyhow!("{label} STATUS read error: {e}"))?
            .ok_or_else(|| anyhow!("{label} closed the connection on STATUS"))?;

        // In the i-PI protocol, INIT is sent ONLY when the engine client answers NEEDINIT.
        // Stock engines such as LAMMPS `fix ipi` (without `reset`) answer READY immediately and
        // abort if sent an unsolicited INIT packet before POSDATA.
        if status == IpiHeader::NeedInit {
            let fallback_init = IpiInitPacket::from_utf8(0, "{}");
            let pkt = init_pkt.unwrap_or(&fallback_init);
            pkt.write_message(stream)
                .map_err(|e| anyhow!("{label} INIT write error: {e}"))?;
            stream.flush()?;

            IpiHeader::Status
                .write_to(stream)
                .map_err(|e| anyhow!("{label} post-INIT STATUS write error: {e}"))?;
            stream.flush()?;
            status = IpiHeader::read_from(stream)
                .map_err(|e| anyhow!("{label} post-INIT STATUS read error: {e}"))?
                .ok_or_else(|| anyhow!("{label} closed the connection after INIT"))?;
        }

        if status != IpiHeader::Ready {
            bail!(
                "{label} answered '{}' instead of READY before POSDATA",
                status.as_str()
            );
        }

        pos_data
            .write_message(stream)
            .map_err(|e| anyhow!("{label} POSDATA write error: {e}"))?;
        stream.flush()?;

        IpiHeader::Status
            .write_to(stream)
            .map_err(|e| anyhow!("{label} post-POSDATA STATUS write error: {e}"))?;
        stream.flush()?;
        let have_hdr = IpiHeader::read_from(stream)
            .map_err(|e| anyhow!("{label} post-POSDATA STATUS read error: {e}"))?
            .ok_or_else(|| anyhow!("{label} closed the connection during force evaluation"))?;
        if have_hdr != IpiHeader::HaveData {
            bail!(
                "{label} answered '{}' instead of HAVEDATA after POSDATA",
                have_hdr.as_str()
            );
        }

        IpiHeader::GetForce
            .write_to(stream)
            .map_err(|e| anyhow!("{label} GETFORCE write error: {e}"))?;
        stream.flush()?;
        let fr_hdr = IpiHeader::read_from(stream)
            .map_err(|e| anyhow!("{label} FORCEREADY header read error: {e}"))?
            .ok_or_else(|| anyhow!("{label} closed the connection before FORCEREADY"))?;
        if fr_hdr != IpiHeader::ForceReady {
            bail!(
                "{label} answered '{}' instead of FORCEREADY",
                fr_hdr.as_str()
            );
        }
        let fr = IpiForceReady::read_payload(stream)
            .map_err(|e| anyhow!("{label} FORCEREADY payload error: {e}"))?;
        if fr.natoms() != pos_data.natoms() {
            bail!(
                "{label} returned forces for {} atoms but POSDATA carried {}",
                fr.natoms(),
                pos_data.natoms()
            );
        }
        Ok(fr)
    }

    /// Send `EXIT` to the engine (accepting a pending connection first, so an engine that
    /// connected but was never needed is released too).
    fn shutdown_best_effort(&mut self) {
        if self.stream.is_none() {
            if let Ok(Some(s)) = self.listener.try_accept() {
                self.stream = Some(s);
            }
        }
        if let Some(mut s) = self.stream.take() {
            let _ = IpiHeader::Exit.write_to(&mut s);
            let _ = s.flush();
        }
    }
}

impl Drop for EngineIpiServer {
    fn drop(&mut self) {
        self.shutdown_best_effort();
    }
}

/// Connect to the integrator's `i-PI` server (i-PI, ASE `SocketIOCalculator`), retrying until
/// it is listening or `wait` elapses.
fn connect_to_integrator(
    spec: &IpiEndpointSpec,
    wait: Duration,
    supervised: &mut Option<SupervisedProcessGroup>,
    log_dir: Option<&Path>,
    spawn_command: &[String],
) -> Result<IpiStream> {
    let deadline = Instant::now() + wait;
    let label = spec.display_label();
    loop {
        let attempt: std::io::Result<IpiStream> = match spec {
            #[cfg(unix)]
            IpiEndpointSpec::Unix(path) => UnixStream::connect(path).map(IpiStream::Unix),
            IpiEndpointSpec::Tcp(addr) => TcpStream::connect(addr.as_str()).map(|s| {
                let _ = s.set_nodelay(true);
                IpiStream::Tcp(s)
            }),
        };
        match attempt {
            Ok(s) => return Ok(s),
            Err(e) => {
                ensure_spawned_child_alive(
                    supervised,
                    log_dir,
                    spawn_command,
                    &format!("the integrator at {label}"),
                )?;
                if Instant::now() >= deadline {
                    bail!(
                        "could not connect to the i-PI integrator at {label} within {}s ({e}); \
                         start i-PI or ASE SocketIOCalculator first, or raise --integrator-wait-seconds",
                        wait.as_secs()
                    );
                }
                thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

// ============================================================================
// 5. Bidirectional Loopback WebSocket Server (`LPT2` + `ipi_control`/`ipi_telemetry`)
// ============================================================================

pub fn encode_ws_text_frame(text: &str) -> Vec<u8> {
    let payload = text.as_bytes();
    let len = payload.len();
    let mut frame = Vec::with_capacity(10 + len);
    frame.push(0x81); // FIN=1, opcode=0x1 (UTF-8 text)
    if len <= 125 {
        frame.push(len as u8);
    } else if len <= u16::MAX as usize {
        frame.push(126);
        frame.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        frame.push(127);
        frame.extend_from_slice(&(len as u64).to_be_bytes());
    }
    frame.extend_from_slice(payload);
    frame
}

fn encode_ws_pong_frame(payload: &[u8]) -> Vec<u8> {
    let capped = &payload[..payload.len().min(125)];
    let mut frame = Vec::with_capacity(2 + capped.len());
    frame.push(0x8A); // FIN=1, opcode=0xA (Pong)
    frame.push(capped.len() as u8);
    frame.extend_from_slice(capped);
    frame
}

/// Read one raw RFC-6455 frame `(fin, opcode, unmasked_payload)` from a loopback WebSocket client.
fn read_ws_raw_frame<R: Read>(reader: &mut R) -> std::io::Result<Option<(bool, u8, Vec<u8>)>> {
    let mut hdr = [0_u8; 2];
    match reader.read(&mut hdr[..1]) {
        Ok(0) => return Ok(None),
        Ok(_) => {}
        Err(e) => return Err(e),
    }
    reader.read_exact(&mut hdr[1..2])?;

    let fin = (hdr[0] & 0x80) != 0;
    let opcode = hdr[0] & 0x0F;
    let masked = (hdr[1] & 0x80) != 0;
    let len_code = (hdr[1] & 0x7F) as usize;
    let payload_len = if len_code <= 125 {
        len_code
    } else if len_code == 126 {
        let mut ext = [0_u8; 2];
        reader.read_exact(&mut ext)?;
        u16::from_be_bytes(ext) as usize
    } else {
        let mut ext = [0_u8; 8];
        reader.read_exact(&mut ext)?;
        let raw_len = u64::from_be_bytes(ext);
        if raw_len > 1_048_576 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "WebSocket control frame exceeds 1 MiB cap",
            ));
        }
        raw_len as usize
    };

    let mut mask_key = [0_u8; 4];
    if masked {
        reader.read_exact(&mut mask_key)?;
    }
    let mut payload = vec![0_u8; payload_len];
    if payload_len > 0 {
        reader.read_exact(&mut payload)?;
    }
    if masked {
        for (idx, byte) in payload.iter_mut().enumerate() {
            *byte ^= mask_key[idx & 3];
        }
    }
    Ok(Some((fin, opcode, payload)))
}

#[cfg(test)]
fn read_ws_client_frame<R: Read>(reader: &mut R) -> std::io::Result<Option<(u8, Vec<u8>)>> {
    Ok(read_ws_raw_frame(reader)?.map(|(_, opcode, payload)| (opcode, payload)))
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0_u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn mint_onsite_capability_token(explicit_cap: Option<&str>) -> Result<String> {
    let env_cap = env::var("LUPINE_ONSITE_CAP").ok();
    let candidate = explicit_cap
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| env_cap.as_deref().map(str::trim).filter(|s| !s.is_empty()));
    if let Some(tok) = candidate {
        if tok.len() < 16
            || !tok
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            bail!("LUPINE_ONSITE_CAP must be >=16 ASCII alphanumeric/'-'/'_' characters");
        }
        return Ok(tok.to_string());
    }
    use rand::RngCore as _;
    let mut raw = [0_u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut raw);
    let mut hex = String::with_capacity(64);
    for b in raw {
        let _ = write!(&mut hex, "{b:02x}");
    }
    Ok(hex)
}

struct BidirWsState {
    latest_lpt2: Option<Arc<Vec<u8>>>,
    latest_telemetry_json: Option<String>,
    latest_generation: u64,
    final_generation: Option<u64>,
    delivered_final_clients: usize,
    clients: Vec<TcpStream>,
    control_queue: VecDeque<IpiControlMessage>,
    stopping: bool,
}

/// Loopback-only (`127.0.0.1` / `[::1]`) capability-gated bidirectional RFC-6455 WebSocket server
/// streaming binary `LPT2` (`0x82`) + JSON `ipi_telemetry` (`0x81`) and receiving `ipi_control`.
pub struct BidirectionalIpiWsServer {
    local_addr: SocketAddr,
    cap_token: String,
    shared: Arc<(Mutex<BidirWsState>, Condvar)>,
    accept_thread: Option<JoinHandle<()>>,
}

impl BidirectionalIpiWsServer {
    pub fn bind(addr_spec: &str, explicit_cap: Option<&str>) -> Result<Self> {
        let bind_addr = parse_strict_loopback_bind_addr(addr_spec)?;
        let cap_token = mint_onsite_capability_token(explicit_cap)?;
        let listener = TcpListener::bind(bind_addr).with_context(|| {
            format!("failed binding loopback i-PI WebSocket server on '{bind_addr}'")
        })?;
        let local_addr = listener.local_addr()?;
        if !local_addr.ip().is_loopback() {
            bail!("bound socket address '{local_addr}' is not loopback");
        }

        let shared = Arc::new((
            Mutex::new(BidirWsState {
                latest_lpt2: None,
                latest_telemetry_json: None,
                latest_generation: 0,
                final_generation: None,
                delivered_final_clients: 0,
                clients: Vec::new(),
                control_queue: VecDeque::new(),
                stopping: false,
            }),
            Condvar::new(),
        ));
        let shared_bg = Arc::clone(&shared);
        let expected_cap = cap_token.clone();

        let accept_thread = thread::Builder::new()
            .name("lupine-ipi-ws".to_string())
            .spawn(move || {
                for incoming in listener.incoming() {
                    let Ok(mut stream) = incoming else {
                        let (lock, _) = &*shared_bg;
                        if lock.lock().map_or(true, |st| st.stopping) {
                            break;
                        }
                        continue;
                    };
                    {
                        let (lock, _) = &*shared_bg;
                        if lock.lock().map_or(true, |st| st.stopping) {
                            break;
                        }
                    }
                    let _ = stream.set_nodelay(true);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

                    if Self::handle_upgrade(&mut stream, &expected_cap).is_ok() {
                        let _ = stream.set_read_timeout(None);
                        let Ok(mut reader_clone) = stream.try_clone() else {
                            continue;
                        };
                        let Ok(mut pong_writer) = stream.try_clone() else {
                            continue;
                        };

                        let (lock, cvar) = &*shared_bg;
                        let mut alive = true;
                        if let Ok(mut st) = lock.lock() {
                            if st.stopping {
                                break;
                            }
                            if let Some(ref payload) = st.latest_lpt2 {
                                let bin_frame = encode_ws_binary_frame(payload);
                                if stream
                                    .write_all(&bin_frame)
                                    .and_then(|()| stream.flush())
                                    .is_ok()
                                {
                                    if st.final_generation == Some(st.latest_generation) {
                                        st.delivered_final_clients += 1;
                                        cvar.notify_all();
                                    }
                                } else {
                                    alive = false;
                                }
                            }
                            if alive {
                                if let Some(ref tjson) = st.latest_telemetry_json {
                                    let txt_frame = encode_ws_text_frame(tjson);
                                    if stream
                                        .write_all(&txt_frame)
                                        .and_then(|()| stream.flush())
                                        .is_err()
                                    {
                                        alive = false;
                                    }
                                }
                            }
                            if alive {
                                st.clients.push(stream);
                            }
                        }
                        if alive {
                            let reader_shared = Arc::clone(&shared_bg);
                            let _ = thread::Builder::new()
                                .name("lupine-ipi-ws-rx".to_string())
                                .spawn(move || {
                                    let mut frag_buf: Option<(u8, Vec<u8>)> = None;
                                    while let Ok(Some((fin, opcode, payload))) =
                                        read_ws_raw_frame(&mut reader_clone)
                                    {
                                        match opcode {
                                            0x1 | 0x2 => {
                                                if fin {
                                                    frag_buf = None;
                                                    if let Ok(ctrl) =
                                                        serde_json::from_slice::<IpiControlMessage>(
                                                            &payload,
                                                        )
                                                    {
                                                        let (lk, cv) = &*reader_shared;
                                                        if let Ok(mut st) = lk.lock() {
                                                            if st.stopping {
                                                                break;
                                                            }
                                                            st.control_queue.push_back(ctrl);
                                                            cv.notify_all();
                                                        }
                                                    }
                                                } else {
                                                    frag_buf = Some((opcode, payload));
                                                }
                                            }
                                            0x0 => {
                                                if let Some((_, ref mut acc)) = frag_buf {
                                                    if acc.len() + payload.len() > 1_048_576 {
                                                        break;
                                                    }
                                                    acc.extend_from_slice(&payload);
                                                    if fin {
                                                        let (_, complete) =
                                                            frag_buf.take().unwrap();
                                                        if let Ok(ctrl) = serde_json::from_slice::<
                                                            IpiControlMessage,
                                                        >(
                                                            &complete
                                                        ) {
                                                            let (lk, cv) = &*reader_shared;
                                                            if let Ok(mut st) = lk.lock() {
                                                                if st.stopping {
                                                                    break;
                                                                }
                                                                st.control_queue.push_back(ctrl);
                                                                cv.notify_all();
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                            0x8 => break,
                                            0x9 => {
                                                let pong = encode_ws_pong_frame(&payload);
                                                let _ = pong_writer.write_all(&pong);
                                                let _ = pong_writer.flush();
                                            }
                                            _ => {}
                                        }
                                    }
                                });
                        }
                    }
                }
            })
            .context("failed spawning loopback i-PI WebSocket accept thread")?;

        Ok(Self {
            local_addr,
            cap_token,
            shared,
            accept_thread: Some(accept_thread),
        })
    }

    fn handle_upgrade(stream: &mut TcpStream, expected_cap: &str) -> Result<()> {
        let mut req_buf = Vec::with_capacity(1024);
        let mut chunk = [0_u8; 512];
        while !req_buf.windows(4).any(|w| w == b"\r\n\r\n") {
            if req_buf.len() >= 8192 {
                let _ = stream.write_all(
                    b"HTTP/1.1 431 Request Header Fields Too Large\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
                bail!("HTTP header too large");
            }
            let n = stream.read(&mut chunk)?;
            if n == 0 {
                bail!("client closed before HTTP upgrade completed");
            }
            req_buf.extend_from_slice(&chunk[..n]);
        }

        let header_end = req_buf
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .unwrap_or(req_buf.len());
        let text = String::from_utf8_lossy(&req_buf[..header_end]);
        let mut lines = text.split("\r\n");
        let req_line = lines.next().unwrap_or("");
        let mut parts = req_line.split_whitespace();
        let method = parts.next().unwrap_or("");
        let target = parts.next().unwrap_or("");
        if method != "GET" {
            let _ = stream.write_all(
                b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            );
            let _ = stream.flush();
            bail!("unsupported HTTP method");
        }

        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        if path != "/" && path != "/onsite" && path != "/onsite/" {
            let _ = stream.write_all(
                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            );
            let _ = stream.flush();
            bail!("unexpected WebSocket path '{path}'");
        }

        let provided_cap = query.split('&').find_map(|kv| {
            let (k, v) = kv.split_once('=')?;
            (k == "cap").then_some(v)
        });
        let cap_ok =
            provided_cap.is_some_and(|c| constant_time_eq(c.as_bytes(), expected_cap.as_bytes()));
        if !cap_ok {
            let _ = stream.write_all(
                b"HTTP/1.1 403 Forbidden\r\nContent-Type: text/plain\r\nContent-Length: 9\r\nConnection: close\r\n\r\nForbidden",
            );
            let _ = stream.flush();
            bail!("rejected invalid or missing capability token");
        }

        let mut ws_key: Option<String> = None;
        let mut has_upgrade = false;
        for line in lines {
            if let Some((k, v)) = line.split_once(':') {
                let k_low = k.trim().to_ascii_lowercase();
                let v_trim = v.trim();
                if k_low == "sec-websocket-key" && !v_trim.is_empty() {
                    ws_key = Some(v_trim.to_string());
                } else if k_low == "upgrade" && v_trim.to_ascii_lowercase().contains("websocket") {
                    has_upgrade = true;
                }
            }
        }
        let Some(sec_key) = ws_key.filter(|_| has_upgrade) else {
            let _ = stream.write_all(
                b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            );
            let _ = stream.flush();
            bail!("missing WebSocket upgrade headers");
        };

        let accept = websocket_accept_key(&sec_key);
        let resp = format!(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
        );
        stream.write_all(resp.as_bytes())?;
        stream.flush()?;
        Ok(())
    }

    #[allow(dead_code)]
    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    #[allow(dead_code)]
    pub fn capability_token(&self) -> &str {
        &self.cap_token
    }

    /// Client-only `#on_site_ws=<HOST:PORT>&cap=<TOKEN>` URL fragment (never sent to cloud).
    pub fn fragment(&self) -> String {
        format!("#on_site_ws={}&cap={}", self.local_addr, self.cap_token)
    }

    /// Broadcast binary `LPT2` trajectory bytes (`0x82`) to all authenticated loopback clients.
    pub fn publish_lpt2(&self, lpt2_bytes: Vec<u8>, is_final: bool) {
        let frame = encode_ws_binary_frame(&lpt2_bytes);
        let arc_payload = Arc::new(lpt2_bytes);
        let (lock, cvar) = &*self.shared;
        if let Ok(mut st) = lock.lock() {
            st.latest_generation += 1;
            let gen = st.latest_generation;
            if is_final {
                st.final_generation = Some(gen);
            }
            st.latest_lpt2 = Some(arc_payload);
            let mut delivered = 0_usize;
            st.clients.retain_mut(|client| {
                if client
                    .write_all(&frame)
                    .and_then(|()| client.flush())
                    .is_ok()
                {
                    delivered += 1;
                    true
                } else {
                    false
                }
            });
            if is_final {
                st.delivered_final_clients += delivered;
            }
            cvar.notify_all();
        }
    }

    /// Broadcast JSON `IpiTelemetryMessage` (`0x81`) to all authenticated loopback clients.
    pub fn publish_telemetry(&self, telemetry: &IpiTelemetryMessage) {
        let Ok(json_str) = serde_json::to_string(telemetry) else {
            return;
        };
        let frame = encode_ws_text_frame(&json_str);
        let (lock, _) = &*self.shared;
        if let Ok(mut st) = lock.lock() {
            st.latest_telemetry_json = Some(json_str);
            st.clients.retain_mut(|client| {
                client
                    .write_all(&frame)
                    .and_then(|()| client.flush())
                    .is_ok()
            });
        }
    }

    /// Drain all queued `IpiControlMessage` commands received from loopback clients.
    pub fn drain_controls(&self) -> Vec<IpiControlMessage> {
        let (lock, _) = &*self.shared;
        let Ok(mut st) = lock.lock() else {
            return Vec::new();
        };
        st.control_queue.drain(..).collect()
    }

    /// Block up to `timeout` waiting for new `IpiControlMessage` commands to arrive.
    pub fn wait_for_controls(&self, timeout: Duration) -> Vec<IpiControlMessage> {
        let (lock, cvar) = &*self.shared;
        let Ok(mut st) = lock.lock() else {
            return Vec::new();
        };
        if st.control_queue.is_empty() && !st.stopping {
            if let Ok((guard, _)) = cvar.wait_timeout(st, timeout) {
                st = guard;
            } else {
                return Vec::new();
            }
        }
        st.control_queue.drain(..).collect()
    }

    pub fn wait_for_final_delivery(&self, timeout: Duration) -> Result<usize> {
        let deadline = Instant::now() + timeout;
        let (lock, cvar) = &*self.shared;
        let mut st = lock
            .lock()
            .map_err(|_| anyhow!("i-PI WebSocket state mutex poisoned"))?;
        while st.delivered_final_clients == 0 && !st.stopping {
            let now = Instant::now();
            if now >= deadline {
                bail!(
                    "timed out after {:.1}s waiting for authenticated loopback WebSocket client on {}",
                    timeout.as_secs_f64(),
                    self.local_addr
                );
            }
            let (guard, _) = cvar
                .wait_timeout(st, deadline - now)
                .map_err(|_| anyhow!("i-PI WebSocket condvar poisoned"))?;
            st = guard;
        }
        Ok(st.delivered_final_clients)
    }

    pub fn shutdown(&mut self) {
        let (lock, cvar) = &*self.shared;
        if let Ok(mut st) = lock.lock() {
            if st.stopping {
                return;
            }
            st.stopping = true;
            for mut client in st.clients.drain(..) {
                let _ = client.write_all(&[0x88, 0x00]);
                let _ = client.flush();
                let _ = client.shutdown(Shutdown::Both);
            }
            cvar.notify_all();
        }
        let _ = TcpStream::connect_timeout(&self.local_addr, Duration::from_millis(50));
        if let Some(handle) = self.accept_thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for BidirectionalIpiWsServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

// ============================================================================
// 6. `0600` `.extxyz` DFT Relabel Snapshot Formatter
// ============================================================================

#[allow(clippy::too_many_arguments)]
fn format_relabel_extxyz_snapshot(
    step: u64,
    routed_backend: IpiRoutedBackend,
    pcell: &PeriodicCell,
    atomic_numbers: &[u8],
    positions_a: &[[f64; 3]],
    forces_ev_a: &[[f64; 3]],
    calm_gamma: &[f32],
    energy_ev: f64,
    calm_max_gamma: f64,
    r_min_a: f64,
    structure_sha256: &str,
    pocket_filter: Option<(usize, f64)>,
) -> String {
    let n = atomic_numbers.len().min(positions_a.len());
    let selected: Vec<(usize, [f64; 3])> = match pocket_filter {
        Some((center, rad_a)) if center < n && rad_a.is_finite() && rad_a > 0.0 => {
            let center_p = positions_a[center];
            let r2_max = rad_a * rad_a;
            let mut sub = Vec::new();
            for (idx, &pos) in positions_a.iter().take(n).enumerate() {
                let mic = pcell.mic_delta_f64(center_p, pos);
                let d2 = mic[0] * mic[0] + mic[1] * mic[1] + mic[2] * mic[2];
                if idx == center || d2 <= r2_max {
                    // Unwrap around `center_p` so periodic boundary pockets form a contiguous DFT cluster
                    sub.push((
                        idx,
                        [
                            center_p[0] + mic[0],
                            center_p[1] + mic[1],
                            center_p[2] + mic[2],
                        ],
                    ));
                }
            }
            sub
        }
        _ => positions_a
            .iter()
            .take(n)
            .copied()
            .enumerate()
            .collect::<Vec<_>>(),
    };

    let pbc_str = format!(
        "{} {} {}",
        if pcell.pbc[0] { "T" } else { "F" },
        if pcell.pbc[1] { "T" } else { "F" },
        if pcell.pbc[2] { "T" } else { "F" }
    );
    let h = &pcell.h;
    let mut out = String::with_capacity(256 + selected.len() * 96);
    let _ = writeln!(out, "{}", selected.len());
    let _ = writeln!(
        out,
        "Lattice=\"{:.8} {:.8} {:.8} {:.8} {:.8} {:.8} {:.8} {:.8} {:.8}\" Properties=species:S:1:pos:R:3:forces:R:3:calm_gamma:R:1 energy={:.8} pbc=\"{}\" step={} routed_backend=\"{}\" calm_max_gamma={:.4} r_min_a={:.4} structure_commitment_sha256=\"{}\"",
        h[0],
        h[1],
        h[2],
        h[3],
        h[4],
        h[5],
        h[6],
        h[7],
        h[8],
        energy_ev,
        pbc_str,
        step,
        routed_backend.as_str(),
        calm_max_gamma,
        r_min_a,
        structure_sha256
    );
    for (idx, coord) in selected {
        let sym = element_or_fallback(atomic_numbers[idx]).symbol;
        let f = forces_ev_a.get(idx).copied().unwrap_or([0.0; 3]);
        let g = f64::from(calm_gamma.get(idx).copied().unwrap_or(0.0));
        let _ = writeln!(
            out,
            "{sym:<2} {:14.8} {:14.8} {:14.8} {:14.8} {:14.8} {:14.8} {:8.4}",
            coord[0], coord[1], coord[2], f[0], f[1], f[2], g
        );
    }
    out
}

fn write_relabel_snapshot_0600(
    relabel_dir: &Path,
    filename: &str,
    extxyz_text: &str,
) -> Result<PathBuf> {
    fs::create_dir_all(relabel_dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = fs::set_permissions(relabel_dir, fs::Permissions::from_mode(0o700));
    }
    let out_path = relabel_dir.join(filename);
    write_utf8_atomic_0600(&out_path, extxyz_text)?;
    Ok(out_path)
}

// ============================================================================
// 7. In-Flight `lupinectl serve-ipi` Socket Guard & Pre-Commit Split Router
// ============================================================================

/// Default seconds `serve-ipi` keeps retrying the connection to the integrator's `i-PI` server.
pub const DEFAULT_INTEGRATOR_WAIT_SECONDS: u64 = 60;

/// Default seconds `serve-ipi` waits for a force engine to connect when a frame first needs it.
pub const DEFAULT_ENGINE_ACCEPT_SECONDS: u64 = 300;

/// Configuration for `lupinectl serve-ipi`.
#[derive(Clone, Debug)]
pub struct ServeIpiConfig {
    /// The integrator's `i-PI` server (i-PI, ASE `SocketIOCalculator`); `serve-ipi` connects to it.
    pub integrator: Option<IpiEndpointSpec>,
    /// How long to keep retrying the integrator connection.
    pub integrator_wait_seconds: u64,
    /// How long to wait for an engine to connect the first time a frame is routed to it.
    pub engine_accept_seconds: u64,
    pub species_spec: Option<String>,
    pub template_path: Option<PathBuf>,
    pub calm_model_path: Option<PathBuf>,
    pub tau_refuse: f64,
    pub min_distance_a: f64,
    pub fast_endpoint: Option<IpiEndpointSpec>,
    pub certified_endpoint: Option<IpiEndpointSpec>,
    pub builtin_potential: BuiltinIpiPotential,
    /// Rigid-ion model file (`dev.lupine.rigid-ion/v1`) to evaluate in place of `builtin_potential`.
    pub rigid_ion_model_path: Option<PathBuf>,
    pub relabel_dir: Option<PathBuf>,
    pub max_steps: Option<usize>,
    /// Pass a full comparison document to the caller on the first step and then every this many steps.
    /// `0` builds only the final one. Each costs time in proportion to the length of the run so far.
    pub snapshot_every_steps: usize,
    pub start_paused: bool,
    pub profile: ByoProblemProfile,
    pub simulator_label: Option<String>,
    pub model_label: Option<String>,
    pub comparison_id: Option<String>,
    pub spawn_command: Vec<String>,
    pub kill_grace_seconds: u64,
}

impl Default for ServeIpiConfig {
    fn default() -> Self {
        Self {
            integrator: None,
            integrator_wait_seconds: DEFAULT_INTEGRATOR_WAIT_SECONDS,
            engine_accept_seconds: DEFAULT_ENGINE_ACCEPT_SECONDS,
            species_spec: None,
            template_path: None,
            calm_model_path: None,
            tau_refuse: DEFAULT_CALM_GAMMA_HALT_LIMIT,
            min_distance_a: DEFAULT_MIN_PAIR_DISTANCE_A,
            fast_endpoint: None,
            certified_endpoint: None,
            builtin_potential: BuiltinIpiPotential::MorseZbl,
            rigid_ion_model_path: None,
            relabel_dir: None,
            max_steps: None,
            snapshot_every_steps: 1,
            start_paused: false,
            profile: ByoProblemProfile::Auto,
            simulator_label: None,
            model_label: None,
            comparison_id: None,
            spawn_command: Vec::new(),
            kill_grace_seconds: DEFAULT_KILL_GRACE_SECONDS,
        }
    }
}

/// Output produced by a completed `lupinectl serve-ipi` session.
#[derive(Clone, Debug)]
pub struct ServeIpiSessionOutput {
    pub comparison_doc: Value,
    #[allow(dead_code)]
    pub lptraj_bytes: Option<Vec<u8>>,
    pub steps_executed: usize,
    pub relabel_snapshots_saved: usize,
}

struct LatestEvaluatedGeometry {
    step: u64,
    routed_backend: IpiRoutedBackend,
    pcell: PeriodicCell,
    atomic_numbers: Vec<u8>,
    positions_a: Vec<[f64; 3]>,
    forces_ev_a: Vec<[f64; 3]>,
    calm_gamma: Vec<f32>,
    energy_ev: f64,
    calm_max_gamma: f64,
    r_min_a: f64,
    structure_sha256: String,
}

struct UnixSocketCleanupGuard {
    path: Option<PathBuf>,
}

impl Drop for UnixSocketCleanupGuard {
    fn drop(&mut self) {
        if let Some(ref p) = self.path {
            let _ = fs::remove_file(p);
        }
    }
}

enum BoundIpiListener {
    #[cfg(unix)]
    Unix(UnixListener, PathBuf),
    Tcp(TcpListener, SocketAddr),
}

impl BoundIpiListener {
    fn bind(spec: &IpiEndpointSpec) -> Result<(Self, UnixSocketCleanupGuard)> {
        match spec {
            #[cfg(unix)]
            IpiEndpointSpec::Unix(sock_path) => {
                if let Some(parent) = sock_path.parent() {
                    if !parent.as_os_str().is_empty() {
                        fs::create_dir_all(parent)?;
                    }
                }
                if let Ok(meta) = fs::symlink_metadata(sock_path) {
                    use std::os::unix::fs::FileTypeExt as _;
                    if !meta.file_type().is_socket() {
                        bail!(
                            "refusing to overwrite non-socket file '{}' for an i-PI UNIX socket",
                            sock_path.display()
                        );
                    }
                    fs::remove_file(sock_path)?;
                }
                let listener = UnixListener::bind(sock_path).with_context(|| {
                    format!(
                        "failed binding i-PI UNIX domain socket '{}'",
                        sock_path.display()
                    )
                })?;
                {
                    use std::os::unix::fs::PermissionsExt as _;
                    fs::set_permissions(sock_path, fs::Permissions::from_mode(0o600))?;
                }
                let _ = listener.set_nonblocking(true);
                Ok((
                    Self::Unix(listener, sock_path.clone()),
                    UnixSocketCleanupGuard {
                        path: Some(sock_path.clone()),
                    },
                ))
            }
            IpiEndpointSpec::Tcp(addr_str) => {
                let listener = TcpListener::bind(addr_str.trim()).with_context(|| {
                    format!("failed binding i-PI TCP listener '{}'", addr_str.trim())
                })?;
                let local = listener.local_addr()?;
                let _ = listener.set_nonblocking(true);
                Ok((
                    Self::Tcp(listener, local),
                    UnixSocketCleanupGuard { path: None },
                ))
            }
        }
    }

    fn display_label(&self) -> String {
        match self {
            #[cfg(unix)]
            Self::Unix(_, p) => format!("unix:{}", p.display()),
            Self::Tcp(_, addr) => format!("tcp:{addr}"),
        }
    }

    /// Environment handed to a `--spawn` child so its input deck can name the socket, e.g.
    /// `LUPINE_IPI_FAST_NAME=lupine` for LAMMPS `fix 1 all ipi ${name} 31415 unix`.
    fn child_env_pairs(&self, prefix: &str) -> Vec<(String, String)> {
        match self {
            #[cfg(unix)]
            Self::Unix(_, p) => {
                let full = p.display().to_string();
                let mut out = vec![(format!("{prefix}_UNIX"), full.clone())];
                if let Some(name) = full.strip_prefix(IPI_UNIX_SOCKET_PREFIX) {
                    if !name.contains('/') {
                        out.push((format!("{prefix}_NAME"), name.to_string()));
                    }
                }
                out
            }
            Self::Tcp(_, addr) => vec![
                (format!("{prefix}_TCP_HOST"), addr.ip().to_string()),
                (format!("{prefix}_TCP_PORT"), addr.port().to_string()),
            ],
        }
    }

    fn try_accept(&self) -> std::io::Result<Option<IpiStream>> {
        match self {
            #[cfg(unix)]
            Self::Unix(l, _) => match l.accept() {
                Ok((s, _)) => {
                    let _ = s.set_nonblocking(false);
                    Ok(Some(IpiStream::Unix(s)))
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => Ok(None),
                Err(e) => Err(e),
            },
            Self::Tcp(l, _) => match l.accept() {
                Ok((s, _)) => {
                    let _ = s.set_nonblocking(false);
                    let _ = s.set_nodelay(true);
                    Ok(Some(IpiStream::Tcp(s)))
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => Ok(None),
                Err(e) => Err(e),
            },
        }
    }
}

fn compute_force_stats(forces: &[[f64; 3]]) -> (f64, f64, Vec<f32>, f32) {
    if forces.is_empty() {
        return (0.0, 0.0, Vec::new(), 0.0);
    }
    let mut f_max = 0.0_f64;
    let mut sum_sq = 0.0_f64;
    let mut mags = Vec::with_capacity(forces.len());
    for f in forces {
        let sq = f[0] * f[0] + f[1] * f[1] + f[2] * f[2];
        let m = sq.sqrt();
        if m > f_max {
            f_max = m;
        }
        sum_sq += sq;
        mags.push(m as f32);
    }
    let f_rms = (sum_sq / (forces.len() as f64)).sqrt();
    (f_max, f_rms, mags, f_max as f32)
}

struct LiveIpiComparisonAccumulator {
    profile: ProblemProfile,
    simulator_label: String,
    model_label: String,
    second_opinion_label: String,
    passive_policy: &'static str,
    passive_action: &'static str,
    comparison_id: String,
    ood_source: OodSourceKind,
    atomic_numbers: Vec<u8>,
    system_formula: String,
    init_sha256: Option<String>,
    init_pbc_mask: u16,
    init_energy_ev: f64,
    latest_virial_margin_gpa: Option<f64>,

    prev_pos_f64: Vec<[f64; 3]>,
    prev_passive_forces: Vec<[f64; 3]>,
    prev_active_forces: Vec<[f64; 3]>,
    prev_passive_energy_ev: f64,
    prev_active_energy_ev: f64,

    passive_frames: Vec<SimulatorFrame>,
    active_frames: Vec<SimulatorFrame>,
    passive_raw: Vec<RawTrajectoryFrame>,
    active_raw: Vec<RawTrajectoryFrame>,
    interventions: Vec<SimulatorIntervention>,

    passive_peak_t4_mev: f64,
    passive_t4_count: usize,
    passive_cum_work_mev: f64,
    active_cum_work_mev: f64,
    passive_min_r_a: f64,
    active_min_r_a: f64,
}

impl LiveIpiComparisonAccumulator {
    fn new(
        cfg: &ServeIpiConfig,
        rigid_ion: Option<&RigidIonModel>,
        has_calm_sidecar: bool,
    ) -> Self {
        let profile = match cfg.profile.to_problem_profile() {
            ProblemProfile::Auto => ProblemProfile::MdNve,
            explicit => explicit,
        };
        let simulator_label = cfg
            .simulator_label
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "i-pi-integrator".to_string());
        let model_label = cfg
            .model_label
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| match &cfg.fast_endpoint {
                Some(ep) => format!("Fast i-PI engine ({})", ep.display_label()),
                None => match rigid_ion {
                    Some(model) => format!(
                        "{} rigid ions (FP64 active, the same result in TF32/FP32 as comparison)",
                        model.name()
                    ),
                    None => format!(
                        "{} (FP64 active, TF32/FP32 comparison)",
                        cfg.builtin_potential.model_label()
                    ),
                },
            });
        let second_opinion_label = match &cfg.certified_endpoint {
            Some(ep) => format!("Certified i-PI engine ({})", ep.display_label()),
            None => match rigid_ion {
                Some(model) => format!("FP64 rigid ions with Ewald sums ({})", model.name()),
                None => format!(
                    "Certified FP64 + C2-ZBL Core Shield ({})",
                    cfg.builtin_potential.as_str()
                ),
            },
        };
        let comparison_id = cfg
            .comparison_id
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "ipi-live-precommit-split-router".to_string());
        let ood_source = if has_calm_sidecar {
            OodSourceKind::PrewhitenedCalmSidecar
        } else {
            OodSourceKind::CorderoZblContactProxy
        };

        Self {
            profile,
            simulator_label,
            model_label,
            second_opinion_label,
            passive_policy: if rigid_ion.is_some() && cfg.fast_endpoint.is_none() {
                "same_model_tf32_fp32_storage"
            } else {
                "fast_unshielded_tf32_trial"
            },
            passive_action: if rigid_ion.is_some() && cfg.fast_endpoint.is_none() {
                "reduced_precision_copy"
            } else {
                "unshielded_fast_trial"
            },
            comparison_id,
            ood_source,
            atomic_numbers: Vec::new(),
            system_formula: "Empty".to_string(),
            init_sha256: None,
            init_pbc_mask: 0b111,
            init_energy_ev: 0.0,
            latest_virial_margin_gpa: None,
            prev_pos_f64: Vec::new(),
            prev_passive_forces: Vec::new(),
            prev_active_forces: Vec::new(),
            prev_passive_energy_ev: 0.0,
            prev_active_energy_ev: 0.0,
            passive_frames: Vec::new(),
            active_frames: Vec::new(),
            passive_raw: Vec::new(),
            active_raw: Vec::new(),
            interventions: Vec::new(),
            passive_peak_t4_mev: 0.0,
            passive_t4_count: 0,
            passive_cum_work_mev: 0.0,
            active_cum_work_mev: 0.0,
            passive_min_r_a: f64::INFINITY,
            active_min_r_a: f64::INFINITY,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn record_step(
        &mut self,
        step_idx: u64,
        pcell: &PeriodicCell,
        atomic_numbers: &[u8],
        cell_f32: [f32; 9],
        pos_f64: &[[f64; 3]],
        pos_f32: &[[f32; 3]],
        r_min_a: f64,
        calm_gamma_vec: &[f32],
        calm_max_gamma: f64,
        tau_refuse: f64,
        min_distance_a: f64,
        routed_backend: IpiRoutedBackend,
        passive_eval: &PotentialEvalOutput,
        active_eval: &PotentialEvalOutput,
        virial_ha: &[f64; 9],
        capture_on_site: bool,
    ) {
        let n = atomic_numbers.len();
        let commit_sha = canonical_structure_commitment_sha256(
            atomic_numbers,
            &cell_f32,
            pos_f32,
            pcell.pbc_mask,
        );
        if self.passive_frames.is_empty() {
            self.atomic_numbers = atomic_numbers.to_vec();
            self.system_formula = format_hill_formula(atomic_numbers);
            self.init_sha256 = Some(commit_sha.clone());
            self.init_pbc_mask = pcell.pbc_mask;
            self.init_energy_ev = active_eval.energy_ev;
        }

        let virial_margin = if pcell.volume_a3 > 1e-9 {
            let voigt_gpa = ha_virial_tensor_to_voigt6_gpa(virial_ha, pcell.volume_a3);
            let m = compute_virial_stress_margin_gpa(&voigt_gpa);
            self.latest_virial_margin_gpa = Some(m);
            Some(m)
        } else {
            None
        };

        let is_first = self.passive_frames.is_empty();
        let mut delta_w_passive_ev = 0.0_f64;
        let mut delta_w_active_ev = 0.0_f64;
        if !is_first && self.prev_pos_f64.len() == n {
            for (i, &cur_p) in pos_f64.iter().enumerate() {
                let dr = pcell.mic_delta_f64(self.prev_pos_f64[i], cur_p);
                for (c, &drc) in dr.iter().enumerate() {
                    delta_w_passive_ev -= 0.5
                        * (passive_eval.forces_ev_per_a[i][c] + self.prev_passive_forces[i][c])
                        * drc;
                    delta_w_active_ev -= 0.5
                        * (active_eval.forces_ev_per_a[i][c] + self.prev_active_forces[i][c])
                        * drc;
                }
            }
        }

        let (p_de64, p_de32, p_t4_mev, p_work_mev, a_de64, a_work_mev) = if is_first {
            (0.0, 0.0, 0.0, 0.0, 0.0, 0.0)
        } else {
            let pd64 = (passive_eval.energy_ev - self.prev_passive_energy_ev) * 1000.0;
            let pd32 = (f64::from(passive_eval.energy_ev as f32)
                - f64::from(self.prev_passive_energy_ev as f32))
                * 1000.0;
            let ulp_floor = 0.25 * fp32_ulp_mev_at_energy_ev(active_eval.energy_ev);
            let t4 = (pd64 - pd32)
                .abs()
                .max(if routed_backend != IpiRoutedBackend::Fast {
                    ulp_floor
                } else {
                    0.0
                });
            let pw = ((passive_eval.energy_ev - self.prev_passive_energy_ev) - delta_w_passive_ev)
                .abs()
                * 1000.0;

            let ad64 = (active_eval.energy_ev - self.prev_active_energy_ev) * 1000.0;
            let aw = ((active_eval.energy_ev - self.prev_active_energy_ev) - delta_w_active_ev)
                .abs()
                * 1000.0;
            (pd64, pd32, t4, pw, ad64, aw)
        };

        if p_t4_mev > self.passive_peak_t4_mev {
            self.passive_peak_t4_mev = p_t4_mev;
        }
        if p_t4_mev > 1e-6 {
            self.passive_t4_count += 1;
        }
        self.passive_cum_work_mev += p_work_mev;
        self.active_cum_work_mev += a_work_mev;
        self.passive_min_r_a = self.passive_min_r_a.min(r_min_a);
        self.active_min_r_a = self.active_min_r_a.min(r_min_a);

        let (p_fmax, p_frms, p_mags, p_fmax_f32) =
            compute_force_stats(&passive_eval.forces_ev_per_a);
        let (a_fmax, a_frms, a_mags, a_fmax_f32) =
            compute_force_stats(&active_eval.forces_ev_per_a);

        // Compute 3D force-correction / T4 vectors `F_active - F_passive` for 3D WebGL2 glyph display
        let mut t4_vecs = Vec::with_capacity(n);
        let mut f_t4_max_f32 = 0.0_f32;
        for (fa, fp) in active_eval
            .forces_ev_per_a
            .iter()
            .zip(passive_eval.forces_ev_per_a.iter())
        {
            let df = [
                (fa[0] - fp[0]) as f32,
                (fa[1] - fp[1]) as f32,
                (fa[2] - fp[2]) as f32,
            ];
            let norm = (df[0] * df[0] + df[1] * df[1] + df[2] * df[2]).sqrt();
            if norm > f_t4_max_f32 {
                f_t4_max_f32 = norm;
            }
            t4_vecs.push(df);
        }

        let sim_time_fs = (step_idx as f64) * 1.0;
        let p_drift = (passive_eval.energy_ev - self.init_energy_ev) * 1000.0 / (n.max(1) as f64);
        let a_drift = (active_eval.energy_ev - self.init_energy_ev) * 1000.0 / (n.max(1) as f64);

        let mut p_flags = Vec::new();
        let mut a_flags = Vec::new();
        let act_action = match routed_backend {
            IpiRoutedBackend::Fast => "route_fast_evaluator".to_string(),
            IpiRoutedBackend::CertifiedFp64 => {
                p_flags.push("calm_ood_excursion".to_string());
                a_flags.push("pre_commit_certified_fp64".to_string());
                self.interventions.push(SimulatorIntervention {
                    step: step_idx as usize,
                    kind: "pre_commit_certified_fp64_escalation".to_string(),
                    taxonomy: "T3".to_string(),
                    trigger_summary: format!(
                        "Pre-commit CALM gamma {calm_max_gamma:.3} >= tau_refuse {tau_refuse:.3} (or operator audit requested)"
                    ),
                    action_taken: "Escalated POSDATA trial step to certified_fp64 before FORCEREADY"
                        .to_string(),
                    metric_before: round6(calm_max_gamma.max(p_fmax)),
                    metric_after: round6(a_work_mev.min(calm_max_gamma)),
                });
                "escalate_certified_fp64".to_string()
            }
            IpiRoutedBackend::ZblShield => {
                p_flags.push("core_overlap_risk".to_string());
                a_flags.push("pre_commit_zbl_core_shield".to_string());
                self.interventions.push(SimulatorIntervention {
                    step: step_idx as usize,
                    kind: "pre_commit_zbl_core_overlap_shield".to_string(),
                    taxonomy: "T1".to_string(),
                    trigger_summary: format!(
                        "Pre-commit triclinic MIC r_min {r_min_a:.4} A < r_ZBL {min_distance_a:.4} A"
                    ),
                    action_taken:
                        "Engaged C2-switched ZBL nuclear repulsion shield in FP64 before FORCEREADY"
                            .to_string(),
                    metric_before: round6(r_min_a),
                    metric_after: round6(a_fmax.max(min_distance_a)),
                });
                "engage_zbl_core_shield".to_string()
            }
        };

        self.passive_frames.push(SimulatorFrame {
            step: step_idx as usize,
            sim_time_fs: round6(sim_time_fs),
            total_energy_ev: round6(passive_eval.energy_ev),
            delta_e_fp64_mev: round6(p_de64),
            delta_e_fp32_mev: round6(p_de32),
            t4_erasure_mev: round6(p_t4_mev),
            f_max_ev_per_a: round8(p_fmax),
            f_rms_ev_per_a: round8(p_frms),
            work_defect_mev: round6(p_work_mev),
            symplectic_drift_mev_per_atom: round6(p_drift),
            r_min_a: round6(r_min_a),
            born_min_eigen_gpa: 0.0,
            ood_score: round6(calm_max_gamma),
            structure_commitment_sha256: commit_sha.clone(),
            flags: p_flags,
            action: self.passive_action.to_string(),
            virial_stress_margin_gpa: virial_margin,
        });

        self.active_frames.push(SimulatorFrame {
            step: step_idx as usize,
            sim_time_fs: round6(sim_time_fs),
            total_energy_ev: round6(active_eval.energy_ev),
            delta_e_fp64_mev: round6(a_de64),
            delta_e_fp32_mev: round6(a_de64),
            t4_erasure_mev: 0.0,
            f_max_ev_per_a: round8(a_fmax),
            f_rms_ev_per_a: round8(a_frms),
            work_defect_mev: round6(a_work_mev),
            symplectic_drift_mev_per_atom: round6(a_drift),
            r_min_a: round6(r_min_a),
            born_min_eigen_gpa: 0.0,
            ood_score: round6(calm_max_gamma),
            structure_commitment_sha256: commit_sha.clone(),
            flags: a_flags,
            action: act_action,
            virial_stress_margin_gpa: virial_margin,
        });

        if capture_on_site {
            self.passive_raw.push(RawTrajectoryFrame {
                step: step_idx,
                sim_time_fs,
                atomic_numbers: self.atomic_numbers.clone(),
                cell: cell_f32,
                positions: pos_f32.to_vec(),
                frame_commitment_sha256: Some(commit_sha.clone()),
                f_t4_max_ev_a: f_t4_max_f32,
                t4_force_vectors: Some(t4_vecs.clone()),
                calm_gamma: Some(calm_gamma_vec.to_vec()),
                f_mag_max_ev_a: p_fmax_f32,
                force_magnitudes_ev_a: Some(p_mags),
            });
            self.active_raw.push(RawTrajectoryFrame {
                step: step_idx,
                sim_time_fs,
                atomic_numbers: self.atomic_numbers.clone(),
                cell: cell_f32,
                positions: pos_f32.to_vec(),
                frame_commitment_sha256: Some(commit_sha),
                f_t4_max_ev_a: f_t4_max_f32,
                t4_force_vectors: Some(t4_vecs),
                calm_gamma: Some(calm_gamma_vec.to_vec()),
                f_mag_max_ev_a: a_fmax_f32,
                force_magnitudes_ev_a: Some(a_mags),
            });
        }

        self.prev_pos_f64 = pos_f64.to_vec();
        self.prev_passive_forces = passive_eval.forces_ev_per_a.clone();
        self.prev_active_forces = active_eval.forces_ev_per_a.clone();
        self.prev_passive_energy_ev = passive_eval.energy_ev;
        self.prev_active_energy_ev = active_eval.energy_ev;
    }

    fn build_outputs(
        &self,
        is_final: bool,
        wall_ms: f64,
        capture_on_site: bool,
        relabel_snapshots_saved: usize,
    ) -> Result<(Value, Option<Vec<u8>>)> {
        if self.passive_frames.is_empty() {
            bail!("i-PI session completed 0 POSDATA steps");
        }
        let init_sha = self
            .init_sha256
            .clone()
            .ok_or_else(|| anyhow!("missing initial SHA-256 structure commitment"))?;

        let mut p_frames = self.passive_frames.clone();
        if p_frames.len() == 1 {
            let mut f1 = p_frames[0].clone();
            f1.step = f1.step.saturating_add(1);
            f1.delta_e_fp64_mev = 0.0;
            f1.delta_e_fp32_mev = 0.0;
            f1.t4_erasure_mev = 0.0;
            f1.work_defect_mev = 0.0;
            p_frames.push(f1);
        }
        let mut a_frames = self.active_frames.clone();
        if a_frames.len() == 1 {
            let mut f1 = a_frames[0].clone();
            f1.step = f1.step.saturating_add(1);
            f1.delta_e_fp64_mev = 0.0;
            f1.delta_e_fp32_mev = 0.0;
            f1.t4_erasure_mev = 0.0;
            f1.work_defect_mev = 0.0;
            a_frames.push(f1);
        }

        let (prof_slug, metric_key, metric_label, metric_unit, target, lower_is_better) =
            match self.profile {
                ProblemProfile::Relaxation | ProblemProfile::Auto => (
                    "relaxation",
                    "f_max_ev_per_a",
                    "Max atomic force f_max",
                    "eV/A",
                    0.020,
                    true,
                ),
                ProblemProfile::NebBarrier => (
                    "neb_barrier",
                    "f_max_ev_per_a",
                    "Saddle perpendicular force f_max",
                    "eV/A",
                    0.045,
                    true,
                ),
                ProblemProfile::ElasticStrain => (
                    "elastic_strain",
                    "born_min_eigen_gpa",
                    "Born stability min eigenvalue",
                    "GPa",
                    0.0,
                    false,
                ),
                ProblemProfile::MdThermostat => (
                    "md_thermostat",
                    "work_defect_mev",
                    "Step mechanical work residual",
                    "meV",
                    10.0,
                    true,
                ),
                ProblemProfile::MdNve => (
                    "md_nve",
                    "work_defect_mev",
                    "Step mechanical work residual",
                    "meV",
                    10.0,
                    true,
                ),
            };

        let eval_metric = |frames: &[SimulatorFrame]| -> f64 {
            match self.profile {
                ProblemProfile::Relaxation | ProblemProfile::NebBarrier | ProblemProfile::Auto => {
                    frames.last().map_or(0.0, |f| f.f_max_ev_per_a)
                }
                ProblemProfile::ElasticStrain => {
                    frames.last().map_or(0.0, |f| f.born_min_eigen_gpa)
                }
                ProblemProfile::MdNve | ProblemProfile::MdThermostat => frames
                    .iter()
                    .map(|f| f.work_defect_mev)
                    .fold(0.0_f64, f64::max),
            }
        };

        let p_primary = round8(eval_metric(&p_frames));
        let a_primary = round8(eval_metric(&a_frames));
        let ratio = if !lower_is_better {
            1.0
        } else if a_primary.abs() <= 1e-12 {
            if p_primary.abs() <= 1e-12 {
                1.0
            } else {
                (p_primary / 1e-6).clamp(1.0, 9999.0)
            }
        } else {
            (p_primary / a_primary).clamp(1e-4, 9999.0)
        };
        let work_ratio = if self.active_cum_work_mev <= 1e-12 {
            if self.passive_cum_work_mev <= 1e-12 {
                1.0
            } else {
                (self.passive_cum_work_mev / 1e-6).clamp(1.0, 9999.0)
            }
        } else {
            (self.passive_cum_work_mev / self.active_cum_work_mev).clamp(1e-4, 9999.0)
        };

        let final_sha = a_frames
            .last()
            .map(|f| f.structure_commitment_sha256.clone())
            .unwrap_or_else(|| init_sha.clone());
        let term_reason = if is_final {
            "ipi_precommit_session_completed".to_string()
        } else {
            "live_ipi_session_in_progress".to_string()
        };

        let doc = SimulatorComparisonDoc {
            schema: SIMULATOR_COMPARISON_SCHEMA.to_string(),
            comparison_id: self.comparison_id.clone(),
            simulator: self.simulator_label.clone(),
            simulator_version: "Zero-Python Rust i-PI Pre-Commit Socket Guard (v1.1.0)".to_string(),
            problem_profile: prof_slug.to_string(),
            problem_title: format!(
                "In-Flight i-PI Pre-Commit Split Router ({})",
                self.system_formula
            ),
            system_formula: self.system_formula.clone(),
            atom_count: self.atomic_numbers.len(),
            model_label: self.model_label.clone(),
            second_opinion_label: self.second_opinion_label.clone(),
            hardware_label: "CPU IEEE-754 FP64 + Pre-Commit i-PI Socket Guard".to_string(),
            raw_coordinates_retained_on_site: true,
            initial_structure_commitment_sha256: init_sha.clone(),
            primary_metric_key: metric_key.to_string(),
            primary_metric_label: metric_label.to_string(),
            primary_metric_unit: metric_unit.to_string(),
            target_threshold: target,
            lower_is_better,
            passive_run: SimulatorArm {
                mode: "passive".to_string(),
                precision_policy: self.passive_policy.to_string(),
                converged_or_stable: self.interventions.is_empty(),
                termination_reason: if self.interventions.is_empty() {
                    term_reason.clone()
                } else {
                    "ood_or_core_overlap_intercepted_precommit".to_string()
                },
                steps_executed: self.passive_frames.len(),
                wall_ms: round6(wall_ms),
                final_primary_metric: p_primary,
                peak_t4_step_erasure_mev: round6(self.passive_peak_t4_mev),
                t4_erased_step_count: self.passive_t4_count,
                cumulative_work_defect_mev: round6(self.passive_cum_work_mev),
                min_pair_distance_a: round6(self.passive_min_r_a.max(1e-6)),
                born_min_eigen_gpa: 0.0,
                final_structure_commitment_sha256: final_sha.clone(),
                frames: p_frames,
                interventions: Vec::new(),
            },
            active_run: SimulatorArm {
                mode: "active".to_string(),
                precision_policy: "precommit_calm_cholesky_and_c2_zbl_fp64_router".to_string(),
                converged_or_stable: true,
                termination_reason: term_reason,
                steps_executed: self.active_frames.len(),
                wall_ms: round6(wall_ms),
                final_primary_metric: a_primary,
                peak_t4_step_erasure_mev: 0.0,
                t4_erased_step_count: 0,
                cumulative_work_defect_mev: round6(self.active_cum_work_mev),
                min_pair_distance_a: round6(self.active_min_r_a.max(1e-6)),
                born_min_eigen_gpa: 0.0,
                final_structure_commitment_sha256: final_sha,
                frames: a_frames,
                interventions: self.interventions.clone(),
            },
            summary: SimulatorSummary {
                primary_improvement_ratio: round6(ratio),
                primary_delta: round6(p_primary - a_primary),
                steps_saved: 0,
                interventions_count: self.interventions.len(),
                harmful_interventions: 0,
                t4_erasures_prevented: self.passive_t4_count,
                work_defect_reduction_ratio: round6(work_ratio),
                headline: format!(
                    "Pre-commit i-PI socket router audited {} steps ({} escalations, {} 0600 .extxyz relabel snapshots saved).",
                    self.active_frames.len(),
                    self.interventions.len(),
                    relabel_snapshots_saved
                ),
            },
            preset_id: None,
            category: Some("In-Flight i-PI Socket Split Routing".to_string()),
            paper_citation: None,
            paper_doi_or_arxiv: None,
            scientific_summary: Some(
                "Zero-Python in-flight i-PI pre-commit split router evaluating triclinic MIC r_min and FP64 Cholesky CALM gamma before FORCEREADY.".to_string(),
            ),
            active_arm_provenance: Some(ActiveArmProvenance::LiveCoupledSimulator),
            ood_source: Some(self.ood_source),
            virial_stress_margin_gpa: self.latest_virial_margin_gpa,
            ptx_attestation_kind: Some(PtxAttestationKind::CpuIeee754Fp64),
            executed_ptx_sha256: None,
        };

        validate_simulator_comparison_doc(&doc).map_err(|e| anyhow!("{e}"))?;
        let val = serde_json::to_value(&doc)?;
        assert_no_raw_coordinates(&val, "$").map_err(|e| anyhow!("{e}"))?;
        assert_valid_simulator_comparison_doc(&val)?;

        let lpt2_opt = if capture_on_site && !self.active_raw.is_empty() {
            let mut p_raw = self.passive_raw.clone();
            if p_raw.len() == 1 {
                let mut f1 = p_raw[0].clone();
                f1.step = f1.step.saturating_add(1);
                p_raw.push(f1);
            }
            let mut a_raw = self.active_raw.clone();
            if a_raw.len() == 1 {
                let mut f1 = a_raw[0].clone();
                f1.step = f1.step.saturating_add(1);
                a_raw.push(f1);
            }
            let encoded = encode_lpt2_frames(
                &p_raw,
                &a_raw,
                &init_sha,
                self.init_pbc_mask,
                DEFAULT_LPT2_REANCHOR_STRIDE,
            )
            .map_err(|e| anyhow!("{e}"))?;
            Some(encoded)
        } else {
            None
        };

        Ok((val, lpt2_opt))
    }
}

/// Read and check a rigid-ion model file.
fn load_rigid_ion_model(path: &Path) -> Result<RigidIonModel> {
    let text = fs::read_to_string(path)
        .with_context(|| format!("failed reading rigid-ion model '{}'", path.display()))?;
    RigidIonModel::from_json(&text).with_context(|| format!("rigid-ion model '{}'", path.display()))
}

/// Execute an in-flight `lupinectl serve-ipi` pre-commit split-routing session, invoking `on_step`
/// after the steps selected by `ServeIpiConfig::snapshot_every_steps`.
pub fn run_serve_ipi_session<F>(
    cfg: &ServeIpiConfig,
    ws_server: Option<&BidirectionalIpiWsServer>,
    on_site_traj: Option<&Path>,
    capture_on_site: bool,
    mut on_step: F,
) -> Result<ServeIpiSessionOutput>
where
    F: FnMut(usize, &Value, Option<&[u8]>) -> Result<()>,
{
    if !cfg.tau_refuse.is_finite() || cfg.tau_refuse <= 0.0 {
        bail!("--calm-gamma-limit / --tau-refuse must be finite and > 0");
    }
    if !cfg.min_distance_a.is_finite() || cfg.min_distance_a <= 0.0 {
        bail!("--min-distance-a must be finite and > 0");
    }
    if cfg.max_steps == Some(0) {
        bail!("--max-steps must be >= 1 when specified");
    }

    let template_z = cfg
        .template_path
        .as_deref()
        .map(load_template_atomic_numbers)
        .transpose()?;
    let cli_species_z = cfg
        .species_spec
        .as_deref()
        .map(parse_species_list)
        .transpose()?;
    let calm_sidecar = cfg
        .calm_model_path
        .as_deref()
        .map(load_calm_sidecar_file)
        .transpose()?;

    let rigid_ion = cfg
        .rigid_ion_model_path
        .as_deref()
        .map(load_rigid_ion_model)
        .transpose()?;

    let Some(integrator_spec) = cfg.integrator.clone() else {
        bail!(
            "lupinectl serve-ipi needs the integrator's i-PI socket: --integrator-unix <NAME|PATH> \
             or --integrator-tcp <HOST:PORT> (i-PI or ASE SocketIOCalculator listens there)"
        );
    };

    // 1. Bind the engine-facing i-PI server sockets BEFORE spawning any `--spawn` child, so a
    //    spawned engine (e.g. LAMMPS `fix ipi`) always finds its socket.
    let mut fast_engine = cfg
        .fast_endpoint
        .as_ref()
        .map(|spec| EngineIpiServer::bind(EngineLane::Fast, spec))
        .transpose()?;
    let mut cert_engine = cfg
        .certified_endpoint
        .as_ref()
        .map(|spec| EngineIpiServer::bind(EngineLane::Certified, spec))
        .transpose()?;
    let engine_accept_timeout = Duration::from_secs(cfg.engine_accept_seconds.max(1));

    // 2. Optionally spawn supervised `-pgid` child tree (engines, or the integrator itself)
    let mut scratch_log_dir: Option<PathBuf> = None;
    let mut supervised_child: Option<SupervisedProcessGroup> = if !cfg.spawn_command.is_empty() {
        let log_dir = env::temp_dir().join(format!("lupinectl-serve-ipi-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&log_dir)?;
        let out_f = fs::File::create(log_dir.join("spawn.log"))?;
        let err_f = out_f.try_clone()?;
        scratch_log_dir = Some(log_dir);

        let mut owned_envs: Vec<(String, String)> = Vec::new();
        for eng in [fast_engine.as_ref(), cert_engine.as_ref()]
            .into_iter()
            .flatten()
        {
            owned_envs.extend(eng.child_env_pairs());
        }
        match &integrator_spec {
            #[cfg(unix)]
            IpiEndpointSpec::Unix(p) => {
                owned_envs.push((
                    "LUPINE_IPI_INTEGRATOR_UNIX".to_string(),
                    p.display().to_string(),
                ));
            }
            IpiEndpointSpec::Tcp(a) => {
                owned_envs.push(("LUPINE_IPI_INTEGRATOR_TCP".to_string(), a.clone()));
            }
        }
        let env_refs: Vec<(&str, &str)> = owned_envs
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        Some(SupervisedProcessGroup::spawn(
            &cfg.spawn_command,
            out_f,
            err_f,
            &env_refs,
            cfg.kill_grace_seconds,
        )?)
    } else {
        None
    };

    let t0 = Instant::now();
    let mut paused = cfg.start_paused;
    let mut step_once_budget = 0_usize;
    let mut force_certified_next = false;
    let mut tau_refuse = cfg.tau_refuse;
    let mut relabel_snapshots_saved = 0_usize;
    let mut latest_geom: Option<LatestEvaluatedGeometry> = None;
    let mut last_backend = IpiRoutedBackend::Fast;
    let mut last_gamma = 0.0_f64;
    let mut last_rmin = 0.0_f64;
    let mut steps_completed = 0_usize;
    let mut last_view: Option<(Instant, Duration)> = None;

    let publish_current_telemetry = |ws_opt: Option<&BidirectionalIpiWsServer>,
                                     paused_now: bool,
                                     step_now: u64,
                                     tau_now: f64,
                                     backend_now: IpiRoutedBackend,
                                     gamma_now: f64,
                                     rmin_now: f64,
                                     saved_now: usize| {
        if let Some(ws) = ws_opt {
            ws.publish_telemetry(&IpiTelemetryMessage::new(
                paused_now,
                step_now,
                round6(tau_now),
                backend_now,
                round6(gamma_now),
                round6(rmin_now),
                saved_now,
            ));
        }
    };

    publish_current_telemetry(
        ws_server,
        paused,
        0,
        tau_refuse,
        last_backend,
        0.0,
        0.0,
        relabel_snapshots_saved,
    );

    let apply_control_msg = |ctrl: IpiControlMessage,
                             paused_ref: &mut bool,
                             budget_ref: &mut usize,
                             force_cert_ref: &mut bool,
                             tau_ref: &mut f64,
                             saved_ref: &mut usize,
                             geom_opt: &Option<LatestEvaluatedGeometry>,
                             step_now: u64,
                             backend_now: IpiRoutedBackend,
                             gamma_now: f64,
                             rmin_now: f64| {
        match ctrl.action {
            IpiControlAction::Pause => {
                *paused_ref = true;
                *budget_ref = 0;
            }
            IpiControlAction::Resume => {
                *paused_ref = false;
                *budget_ref = 0;
            }
            IpiControlAction::StepOnce => {
                *paused_ref = true;
                *budget_ref = budget_ref.saturating_add(1);
            }
            IpiControlAction::ForceCertifiedAudit => {
                *force_cert_ref = true;
            }
            IpiControlAction::SetCalmThreshold => {
                if let Some(next_tau) = ctrl.tau_refuse {
                    if next_tau.is_finite() && next_tau > 0.0 {
                        *tau_ref = next_tau;
                    }
                }
            }
            IpiControlAction::ExportRelabelExtxyz => {
                if let (Some(ref rdir), Some(ref g)) = (&cfg.relabel_dir, geom_opt) {
                    let pocket = match (ctrl.center_atom, ctrl.radius_a) {
                        (Some(ca), Some(ra)) if ra.is_finite() && ra > 0.0 => Some((ca, ra)),
                        _ => None,
                    };
                    let snap = format_relabel_extxyz_snapshot(
                        g.step,
                        g.routed_backend,
                        &g.pcell,
                        &g.atomic_numbers,
                        &g.positions_a,
                        &g.forces_ev_a,
                        &g.calm_gamma,
                        g.energy_ev,
                        g.calm_max_gamma,
                        g.r_min_a,
                        &g.structure_sha256,
                        pocket,
                    );
                    let fname = format!("manual_step_{:06}_{:04}.extxyz", g.step, *saved_ref + 1);
                    if write_relabel_snapshot_0600(rdir, &fname, &snap).is_ok() {
                        *saved_ref += 1;
                    }
                }
            }
        }
        publish_current_telemetry(
            ws_server,
            *paused_ref,
            step_now,
            *tau_ref,
            backend_now,
            gamma_now,
            rmin_now,
            *saved_ref,
        );
    };

    // 3. Connect to the integrator's i-PI server as an ordinary i-PI client driver
    if let Some(ws) = ws_server {
        for ctrl in ws.drain_controls() {
            apply_control_msg(
                ctrl,
                &mut paused,
                &mut step_once_budget,
                &mut force_certified_next,
                &mut tau_refuse,
                &mut relabel_snapshots_saved,
                &latest_geom,
                steps_completed as u64,
                last_backend,
                last_gamma,
                last_rmin,
            );
        }
    }
    let mut sim_stream = connect_to_integrator(
        &integrator_spec,
        Duration::from_secs(cfg.integrator_wait_seconds.max(1)),
        &mut supervised_child,
        scratch_log_dir.as_deref(),
        &cfg.spawn_command,
    )?;

    // 4. Main `i-PI` client loop toward the integrator (`STATUS` answers `NEEDINIT` until `INIT`
    //    or `POSDATA` arrives, `HAVEDATA` while a `FORCEREADY` is pending, else `READY`)
    let mut initialized = false;
    let mut latest_init_pkt: Option<IpiInitPacket> = None;
    let mut init_species_z: Option<Vec<u8>> = None;
    let mut pending_force_ready: Option<IpiForceReady> = None;
    let mut prev_pos_for_proxy: Vec<[f64; 3]> = Vec::new();
    let mut accum =
        LiveIpiComparisonAccumulator::new(cfg, rigid_ion.as_ref(), calm_sidecar.is_some());

    loop {
        if let Some(ws) = ws_server {
            for ctrl in ws.drain_controls() {
                apply_control_msg(
                    ctrl,
                    &mut paused,
                    &mut step_once_budget,
                    &mut force_certified_next,
                    &mut tau_refuse,
                    &mut relabel_snapshots_saved,
                    &latest_geom,
                    steps_completed as u64,
                    last_backend,
                    last_gamma,
                    last_rmin,
                );
            }
        }

        let Some(msg) =
            IpiMessage::read_from(&mut sim_stream).map_err(|e| anyhow!("i-PI wire error: {e}"))?
        else {
            break;
        };

        match msg {
            IpiMessage::Status => {
                let reply = if pending_force_ready.is_some() {
                    IpiHeader::HaveData
                } else if !initialized {
                    IpiHeader::NeedInit
                } else {
                    IpiHeader::Ready
                };
                reply
                    .write_to(&mut sim_stream)
                    .map_err(|e| anyhow!("{e}"))?;
                sim_stream.flush()?;
            }
            IpiMessage::Init(pkt) => {
                if let Some(zs) = parse_species_from_init_bytes(&pkt.init_bytes) {
                    init_species_z = Some(zs);
                }
                latest_init_pkt = Some(pkt);
                initialized = true;
            }
            IpiMessage::PosData(pos_data) => {
                initialized = true;
                if pending_force_ready.is_some() {
                    bail!("i-PI protocol error: integrator sent POSDATA before collecting the previous FORCEREADY");
                }

                // Honor live WebSocket cockpit `pause` / `step_once` before committing evaluation
                while paused && step_once_budget == 0 {
                    if let Some(ws) = ws_server {
                        let ctrls = ws.wait_for_controls(Duration::from_millis(50));
                        for ctrl in ctrls {
                            apply_control_msg(
                                ctrl,
                                &mut paused,
                                &mut step_once_budget,
                                &mut force_certified_next,
                                &mut tau_refuse,
                                &mut relabel_snapshots_saved,
                                &latest_geom,
                                steps_completed as u64,
                                last_backend,
                                last_gamma,
                                last_rmin,
                            );
                        }
                    } else {
                        break;
                    }
                }
                if paused && step_once_budget > 0 {
                    step_once_budget -= 1;
                }

                let natoms = pos_data.natoms();
                let atomic_numbers = if let Some(ref tz) = template_z {
                    expand_species_for_natoms(tz, natoms, true)?
                } else if let Some(ref sz) = cli_species_z {
                    expand_species_for_natoms(sz, natoms, false)?
                } else if let Some(ref iz) = init_species_z {
                    expand_species_for_natoms(iz, natoms, false)?
                } else {
                    vec![29_u8; natoms]
                };

                let (cell_a_f64, pos_a_f64) = pos_data.to_row_major_angstrom();
                let (mut cell_a_f32, pos_a_f32) = pos_data.to_row_major_angstrom_f32();
                let cand_cell = PeriodicCell::from_row_major_f64(&cell_a_f64, 0b111);
                if !cell_a_f32
                    .iter()
                    .chain(pos_a_f32.iter().flatten())
                    .all(|x| x.is_finite())
                {
                    bail!("i-PI geometry exceeds the trajectory representation");
                }
                let pcell = if cell_a_f64.iter().all(|&x| x == 0.0) {
                    let open = PeriodicCell::inferred_open_bounding_box(&pos_a_f32, 4.0);
                    cell_a_f32 = open.to_row_major_f32();
                    open
                } else {
                    cand_cell
                };

                // Decide on the original wire coordinates. Never let the display
                // or trajectory quantization remove candidates from the guard.
                let nb = pcell
                    .analyze_neighbors_and_bonds_f64(&atomic_numbers, &pos_a_f64, 5.0)
                    .map_err(|e| anyhow!("i-PI geometry: {e}"))?;
                let r_min_a = nb
                    .closest_pair
                    .map_or_else(|| pcell.shortest_lattice_translation_a(), |(_, _, d, _)| d);
                if !r_min_a.is_finite() || r_min_a <= 1e-9 {
                    bail!("Non-finite distance or coincident atoms, refusing undefined force");
                }

                // O(N) FP64 Cholesky `.calm.json` Mahalanobis gamma (or Cordero/ZBL proxy) BEFORE FORCEREADY
                let (calm_gamma_f32, calm_max_gamma) = if let Some(ref model) = calm_sidecar {
                    let gammas = model.evaluate_calm_gamma(&pcell, &atomic_numbers, &pos_a_f32);
                    let mut peak = 0.0_f64;
                    let mut out = Vec::with_capacity(natoms);
                    for g in gammas {
                        if !g.is_finite() {
                            bail!("Non-finite CALM score, refusing an unqualified frame");
                        }
                        let clean = g.clamp(0.0, 25.0);
                        peak = peak.max(clean);
                        out.push(clean as f32);
                    }
                    (out, peak)
                } else {
                    let disps: Vec<f64> = if prev_pos_for_proxy.len() == natoms {
                        prev_pos_for_proxy
                            .iter()
                            .zip(pos_a_f64.iter())
                            .map(|(&p0, &p1)| {
                                let d = pcell.mic_delta_f64(p0, p1);
                                (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
                            })
                            .collect()
                    } else {
                        vec![0.0; natoms]
                    };
                    let proxy = cordero_zbl_contact_ood_proxy(&nb.per_atom_min_ratio, &disps);
                    let mut peak = 0.20_f64;
                    let mut out = Vec::with_capacity(natoms);
                    for g in proxy {
                        peak = peak.max(g);
                        out.push(g as f32);
                    }
                    (out, peak)
                };
                prev_pos_for_proxy.clone_from(&pos_a_f64);

                // Pre-Commit Split Routing Decision
                let routed_backend = if r_min_a < cfg.min_distance_a {
                    force_certified_next = false;
                    IpiRoutedBackend::ZblShield
                } else if calm_max_gamma >= tau_refuse || force_certified_next {
                    force_certified_next = false;
                    IpiRoutedBackend::CertifiedFp64
                } else {
                    IpiRoutedBackend::Fast
                };

                let step_no = steps_completed as u64;
                let commit_sha = canonical_structure_commitment_sha256(
                    &atomic_numbers,
                    &cell_a_f32,
                    &pos_a_f32,
                    pcell.pbc_mask,
                );

                // Choose external engines exactly as requested. In built-in mode
                // the active trajectory always follows one switched FP64 potential.
                // The deliberately softened TF32 model is a passive comparison only.
                let is_fast = routed_backend == IpiRoutedBackend::Fast;
                let engine = if is_fast {
                    fast_engine.as_mut()
                } else {
                    cert_engine.as_mut()
                };
                let evaluator = match (engine.is_some(), is_fast) {
                    (false, _) if rigid_ion.is_some() => "rigid_ion_fp64",
                    (false, _) => "builtin_fp64",
                    (true, true) => "external_fast",
                    (true, false) => "external_certified",
                };
                let mut electrostatics = Value::Null;
                let (active_eval, mut force_ready) = if let Some(eng) = engine {
                    eng.ensure_connected(
                        engine_accept_timeout,
                        &mut supervised_child,
                        scratch_log_dir.as_deref(),
                        &cfg.spawn_command,
                    )?;
                    let fr = eng.evaluate_posdata(&pos_data, latest_init_pkt.as_ref())?;
                    let (energy_ev, forces_ev_per_a, virial_ev) = fr.to_ev_and_angstrom();
                    (
                        PotentialEvalOutput {
                            energy_ev,
                            forces_ev_per_a,
                            virial_ev,
                        },
                        fr,
                    )
                } else {
                    let out = if let Some(ref model) = rigid_ion {
                        let verify = steps_completed == 0 || !is_fast;
                        let (out, audit) =
                            evaluate_rigid_ion(model, &pcell, &atomic_numbers, &pos_a_f64, verify)?;
                        electrostatics = audit;
                        out
                    } else {
                        evaluate_builtin_certified_fp64(
                            cfg.builtin_potential,
                            &pcell,
                            &atomic_numbers,
                            &pos_a_f64,
                            &pos_a_f32,
                            cfg.min_distance_a,
                        )
                    };
                    let fr = IpiForceReady::from_ev_and_angstrom(
                        out.energy_ev,
                        &out.forces_ev_per_a,
                        &out.virial_ev,
                        None,
                    )
                    .map_err(|e| anyhow!("{e}"))?;
                    (out, fr)
                };
                // Never send a rejected geometry to an external fast engine.
                let passive_eval = if is_fast && fast_engine.is_some() {
                    active_eval.clone()
                } else if let Some(ref model) = rigid_ion {
                    if evaluator == "rigid_ion_fp64" {
                        stored_in_tf32(&active_eval)
                    } else {
                        let own =
                            evaluate_rigid_ion(model, &pcell, &atomic_numbers, &pos_a_f64, false)?;
                        stored_in_tf32(&own.0)
                    }
                } else {
                    evaluate_builtin_fast_tf32(
                        cfg.builtin_potential,
                        &pcell,
                        &atomic_numbers,
                        &pos_a_f64,
                        &pos_a_f32,
                    )
                };

                // Auto-write 0600 `.extxyz` DFT relabel snapshot on pre-commit escalation
                let mut saved_this_step = false;
                if routed_backend != IpiRoutedBackend::Fast {
                    if let Some(ref rdir) = cfg.relabel_dir {
                        let snap = format_relabel_extxyz_snapshot(
                            step_no,
                            routed_backend,
                            &pcell,
                            &atomic_numbers,
                            &pos_a_f64,
                            &active_eval.forces_ev_per_a,
                            &calm_gamma_f32,
                            active_eval.energy_ev,
                            calm_max_gamma,
                            r_min_a,
                            &commit_sha,
                            None,
                        );
                        let fname = format!("step_{step_no:06}_{}.extxyz", routed_backend.as_str());
                        write_relabel_snapshot_0600(rdir, &fname, &snap)?;
                        relabel_snapshots_saved += 1;
                        saved_this_step = true;
                    }
                }

                // Stamp coordinate-free UTF-8 JSON audit metadata into FORCEREADY `extra_bytes`
                let mut audit_meta = json!({
                    "schema": "dev.lupine.ipi-step-audit/v1",
                    "step": step_no,
                    "routed_backend": routed_backend,
                    "calm_max_gamma": round6(calm_max_gamma),
                    "tau_refuse": round6(tau_refuse),
                    "r_min_a": r_min_a,
                    "min_distance_a": cfg.min_distance_a,
                    "distance_margin_a": r_min_a - cfg.min_distance_a,
                    "distance_precision": "fp64",
                    "evaluator": evaluator,
                    "relabel_snapshot_saved": saved_this_step,
                    "relabel_snapshots_saved": relabel_snapshots_saved,
                    "structure_commitment_sha256": commit_sha,
                });
                if !electrostatics.is_null() {
                    audit_meta["electrostatics"] = electrostatics;
                }
                assert_no_raw_coordinates(&audit_meta, "$.forceready_extra")
                    .map_err(|e| anyhow!("{e}"))?;
                force_ready.extra_bytes = serde_json::to_vec(&audit_meta)?;

                latest_geom = Some(LatestEvaluatedGeometry {
                    step: step_no,
                    routed_backend,
                    pcell,
                    atomic_numbers: atomic_numbers.clone(),
                    positions_a: pos_a_f64.clone(),
                    forces_ev_a: active_eval.forces_ev_per_a.clone(),
                    calm_gamma: calm_gamma_f32.clone(),
                    energy_ev: active_eval.energy_ev,
                    calm_max_gamma,
                    r_min_a,
                    structure_sha256: commit_sha,
                });

                accum.record_step(
                    step_no,
                    &pcell,
                    &atomic_numbers,
                    cell_a_f32,
                    &pos_a_f64,
                    &pos_a_f32,
                    r_min_a,
                    &calm_gamma_f32,
                    calm_max_gamma,
                    tau_refuse,
                    cfg.min_distance_a,
                    routed_backend,
                    &passive_eval,
                    &active_eval,
                    &force_ready.virial_ha,
                    capture_on_site,
                );

                pending_force_ready = Some(force_ready);
                steps_completed += 1;
                last_backend = routed_backend;
                last_gamma = calm_max_gamma;
                last_rmin = r_min_a;

                publish_current_telemetry(
                    ws_server,
                    paused,
                    step_no,
                    tau_refuse,
                    routed_backend,
                    calm_max_gamma,
                    r_min_a,
                    relabel_snapshots_saved,
                );

                let every = cfg.snapshot_every_steps;
                let snapshot_due =
                    every > 0 && (steps_completed == 1 || steps_completed.is_multiple_of(every));
                // Someone stepping by hand always sees the step they asked for.
                let view_due = capture_on_site
                    && (paused
                        || last_view.is_none_or(|(done, cost): (Instant, Duration)| {
                            done.elapsed().mul_f64(LIVE_VIEW_TIME_SHARE) >= cost
                        }));
                if snapshot_due || view_due {
                    let started = Instant::now();
                    let (snap_doc, snap_lpt2) = accum.build_outputs(
                        false,
                        t0.elapsed().as_secs_f64() * 1000.0,
                        view_due,
                        relabel_snapshots_saved,
                    )?;
                    if let Some(ref lpt2_bytes) = snap_lpt2 {
                        if let Some(traj_path) = on_site_traj {
                            write_lptraj_atomic_0600(traj_path, lpt2_bytes)?;
                        }
                        if let Some(ws) = ws_server {
                            ws.publish_lpt2(lpt2_bytes.clone(), false);
                        }
                        last_view = Some((Instant::now(), started.elapsed()));
                    }
                    if snapshot_due {
                        on_step(steps_completed, &snap_doc, snap_lpt2.as_deref())?;
                    }
                }
            }
            IpiMessage::GetForce => {
                let Some(fr) = pending_force_ready.take() else {
                    bail!("i-PI protocol error: integrator sent GETFORCE before POSDATA");
                };
                fr.write_message(&mut sim_stream)
                    .map_err(|e| anyhow!("{e}"))?;
                sim_stream.flush()?;

                if cfg.max_steps.is_some_and(|m| steps_completed >= m) {
                    break;
                }
            }
            IpiMessage::Exit => {
                break;
            }
            other => {
                bail!(
                    "unexpected i-PI message '{}' from the integrator (serve-ipi is its client)",
                    other.header().as_str()
                );
            }
        }
    }

    // 5. Release the integrator, send EXIT to every engine, then let a `--spawn` tree exit on
    //    its own for a moment before tearing the `-pgid` group down.
    drop(sim_stream);
    if let Some(ref mut eng) = fast_engine {
        eng.shutdown_best_effort();
    }
    if let Some(ref mut eng) = cert_engine {
        eng.shutdown_best_effort();
    }
    if let Some(ref mut sup) = supervised_child {
        let natural_deadline =
            Instant::now() + Duration::from_secs(cfg.kill_grace_seconds.clamp(1, 5));
        while Instant::now() < natural_deadline {
            if sup.try_wait().ok().flatten().is_some() {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        let _ = sup.terminate_group();
    }
    if let Some(ref d) = scratch_log_dir {
        let _ = fs::remove_dir_all(d);
    }

    let (final_doc, final_lpt2) = accum.build_outputs(
        true,
        t0.elapsed().as_secs_f64() * 1000.0,
        capture_on_site,
        relabel_snapshots_saved,
    )?;

    if let Some(ref lpt2_bytes) = final_lpt2 {
        if let Some(traj_path) = on_site_traj {
            write_lptraj_atomic_0600(traj_path, lpt2_bytes)?;
        }
        if let Some(ws) = ws_server {
            ws.publish_lpt2(lpt2_bytes.clone(), true);
        }
    }
    publish_current_telemetry(
        ws_server,
        paused,
        steps_completed.saturating_sub(1) as u64,
        tau_refuse,
        last_backend,
        last_gamma,
        last_rmin,
        relabel_snapshots_saved,
    );

    Ok(ServeIpiSessionOutput {
        comparison_doc: final_doc,
        lptraj_bytes: final_lpt2,
        steps_executed: steps_completed,
        relabel_snapshots_saved,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use lupine_atomistic::CalmSidecarModel;
    use lupine_protocol::UnifiedLptrajArchive;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct TestDir {
        path: PathBuf,
    }

    impl TestDir {
        fn new(prefix: &str) -> Self {
            let path = env::temp_dir().join(format!("{prefix}-{}", uuid::Uuid::new_v4()));
            fs::create_dir_all(&path).unwrap();
            Self { path }
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn encode_masked_ws_client_text_frame(text: &str, mask: [u8; 4]) -> Vec<u8> {
        let raw = text.as_bytes();
        let len = raw.len();
        let mut frame = Vec::with_capacity(14 + len);
        frame.push(0x81); // FIN + text
        if len <= 125 {
            frame.push(0x80 | (len as u8));
        } else {
            frame.push(0x80 | 126);
            frame.extend_from_slice(&(len as u16).to_be_bytes());
        }
        frame.extend_from_slice(&mask);
        for (idx, &b) in raw.iter().enumerate() {
            frame.push(b ^ mask[idx & 3]);
        }
        frame
    }

    #[test]
    fn builtin_morse_zbl_and_lj_zbl_forces_match_finite_difference_gradients_and_repel_core_overlap(
    ) {
        let cell_h = [8.0_f64, 0.0, 0.0, 0.4, 8.0, 0.0, 0.0, 0.0, 8.0];
        let pcell = PeriodicCell::from_row_major_f64(&cell_h, 0b111);
        let z = [29_u8, 40, 29];
        // Include both an equilibrium bond (~2.55 A) and a spline-blended ZBL close contact (1.32 A)
        let pos_f64 = [
            [0.20_f64, 0.15, 0.10],
            [1.52, 0.18, 0.12],
            [3.95, 0.20, 0.15],
        ];
        let to_f32 = |pts: &[[f64; 3]]| -> Vec<[f32; 3]> {
            pts.iter()
                .map(|p| [p[0] as f32, p[1] as f32, p[2] as f32])
                .collect()
        };

        for pot in [BuiltinIpiPotential::MorseZbl, BuiltinIpiPotential::LjZbl] {
            let base =
                evaluate_builtin_certified_fp64(pot, &pcell, &z, &pos_f64, &to_f32(&pos_f64), 1.65);
            // Repulsive ZBL shield between atom 0 (x=0.20) and atom 1 (x=1.52) pushes atom 0 left (< 0) and atom 1 right (> 0)
            assert!(
                base.forces_ev_per_a[0][0] < -5.0 && base.forces_ev_per_a[1][0] > 5.0,
                "ZBL core shield must strongly repel close pair ({pot:?}): {:?}",
                base.forces_ev_per_a
            );

            // Finite-difference gradient verification: F_{i,c} == -(E(r + h) - E(r - h)) / (2h)
            let eps = 1e-6_f64;
            for (atom_idx, analytic_vec) in base.forces_ev_per_a.iter().enumerate() {
                for (axis, &analytic) in analytic_vec.iter().enumerate() {
                    let mut p_plus = pos_f64;
                    let mut p_minus = pos_f64;
                    p_plus[atom_idx][axis] += eps;
                    p_minus[atom_idx][axis] -= eps;
                    let e_plus = evaluate_builtin_certified_fp64(
                        pot,
                        &pcell,
                        &z,
                        &p_plus,
                        &to_f32(&p_plus),
                        1.65,
                    )
                    .energy_ev;
                    let e_minus = evaluate_builtin_certified_fp64(
                        pot,
                        &pcell,
                        &z,
                        &p_minus,
                        &to_f32(&p_minus),
                        1.65,
                    )
                    .energy_ev;
                    let fd_force = -(e_plus - e_minus) / (2.0 * eps);
                    assert!(
                        (analytic - fd_force).abs() < 1e-5,
                        "{pot:?} atom {atom_idx} axis {axis}: analytic={analytic} vs fd={fd_force}"
                    );
                }
            }
        }
    }

    #[test]
    fn lammps_data_template_species_list_and_init_json_parsers_resolve_atomic_numbers() {
        let lmp_data = br#"# Cu-Zr B2 binary alloy LAMMPS read_data file
4 atoms
2 atom types

0.0 6.40 xlo xhi
0.0 6.40 ylo yhi
0.0 6.40 zlo zhi

Masses

1 63.546 # Cu
2 91.224

Atoms # atomic

3 1 3.20 0.00 0.00
1 1 0.00 0.00 0.00
4 2 4.80 1.60 1.60
2 2 1.60 1.60 1.60
"#;
        let zs = parse_lammps_data_template_bytes(lmp_data).unwrap();
        // Sorted by atom ID 1..=4 => [Cu(29), Zr(40), Cu(29), Zr(40)]
        assert_eq!(zs, vec![29, 40, 29, 40]);

        assert_eq!(parse_species_list("Cu,Zr").unwrap(), vec![29, 40]);
        assert_eq!(
            expand_species_for_natoms(&[29, 40], 6, false).unwrap(),
            vec![29, 40, 29, 40, 29, 40]
        );
        assert_eq!(
            parse_species_from_init_bytes(br#"{"species":["Si","C"]}"#).unwrap(),
            vec![14, 6]
        );
        assert_eq!(
            parse_species_from_init_bytes(br#"{"atomic_numbers":[3,15,16]}"#).unwrap(),
            vec![3, 15, 16]
        );
    }

    // ------------------------------------------------------------------------
    // Minimal spec-only reference i-PI server (integrator) & client (engine)
    // written directly from the i-PI wire specification using stdlib I/O only
    // (no `lupine_protocol::IpiMessage`), modelled on `ipi_server_control.py`.
    // ------------------------------------------------------------------------

    const SPEC_BOHR_A: f64 = 0.529_177_210_903;
    const SPEC_HA_EV: f64 = 27.211_386_245_988;

    fn spec_send_hdr<W: Write>(w: &mut W, word: &str) -> std::io::Result<()> {
        let mut buf = [b' '; 12];
        let raw = word.as_bytes();
        assert!(raw.len() <= 12);
        buf[..raw.len()].copy_from_slice(raw);
        w.write_all(&buf)?;
        w.flush()
    }

    fn spec_recv_hdr<R: Read>(r: &mut R) -> std::io::Result<Option<String>> {
        let mut buf = [0_u8; 12];
        // A signal interrupts a read that has a timeout, such as when another test's child exits.
        let first = loop {
            match r.read(&mut buf[..1]) {
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                done => break done?,
            }
        };
        match first {
            0 => return Ok(None),
            1 => {}
            _ => unreachable!(),
        }
        r.read_exact(&mut buf[1..])?;
        Ok(Some(
            std::str::from_utf8(&buf)
                .expect("ASCII i-PI header")
                .trim()
                .to_string(),
        ))
    }

    fn spec_read_f64<R: Read>(r: &mut R) -> f64 {
        let mut b = [0_u8; 8];
        r.read_exact(&mut b).unwrap();
        f64::from_le_bytes(b)
    }

    fn spec_read_i32<R: Read>(r: &mut R) -> i32 {
        let mut b = [0_u8; 4];
        r.read_exact(&mut b).unwrap();
        i32::from_le_bytes(b)
    }

    struct SpecForceReply {
        energy_ev: f64,
        forces_ev_per_a: Vec<[f64; 3]>,
        natoms: usize,
        extra_json: Value,
    }

    fn spec_send_positions<S: Read + Write>(
        conn: &mut S,
        cubic_box_a: f64,
        coords_a: &[[f64; 3]],
        init_json: &str,
    ) {
        spec_send_hdr(conn, "STATUS").unwrap();
        let mut st = spec_recv_hdr(conn).unwrap().expect("EOF on STATUS");
        if st == "NEEDINIT" {
            spec_send_hdr(conn, "INIT").unwrap();
            let ib = init_json.as_bytes();
            conn.write_all(&0_i32.to_le_bytes()).unwrap();
            conn.write_all(&(ib.len() as i32).to_le_bytes()).unwrap();
            conn.write_all(ib).unwrap();
            conn.flush().unwrap();

            spec_send_hdr(conn, "STATUS").unwrap();
            st = spec_recv_hdr(conn)
                .unwrap()
                .expect("EOF on post-INIT STATUS");
        }
        assert_eq!(st, "READY", "expected READY before POSDATA");

        let box_b = cubic_box_a / SPEC_BOHR_A;
        let h = [box_b, 0.0, 0.0, 0.0, box_b, 0.0, 0.0, 0.0, box_b];
        let hi = [
            1.0 / box_b,
            0.0,
            0.0,
            0.0,
            1.0 / box_b,
            0.0,
            0.0,
            0.0,
            1.0 / box_b,
        ];
        spec_send_hdr(conn, "POSDATA").unwrap();
        for v in h {
            conn.write_all(&v.to_le_bytes()).unwrap();
        }
        for v in hi {
            conn.write_all(&v.to_le_bytes()).unwrap();
        }
        conn.write_all(&(coords_a.len() as i32).to_le_bytes())
            .unwrap();
        for p in coords_a {
            for &c in p {
                conn.write_all(&(c / SPEC_BOHR_A).to_le_bytes()).unwrap();
            }
        }
        conn.flush().unwrap();
    }

    /// Drive one integrator-side `STATUS (+INIT) -> POSDATA -> STATUS -> GETFORCE -> FORCEREADY`
    /// exchange over an accepted stream using raw wire bytes from the i-PI specification.
    fn spec_integrator_step<S: Read + Write>(
        conn: &mut S,
        cubic_box_a: f64,
        coords_a: &[[f64; 3]],
        init_json: &str,
    ) -> SpecForceReply {
        spec_send_positions(conn, cubic_box_a, coords_a, init_json);
        spec_send_hdr(conn, "STATUS").unwrap();
        assert_eq!(
            spec_recv_hdr(conn).unwrap().as_deref(),
            Some("HAVEDATA"),
            "expected HAVEDATA after POSDATA"
        );

        spec_send_hdr(conn, "GETFORCE").unwrap();
        assert_eq!(
            spec_recv_hdr(conn).unwrap().as_deref(),
            Some("FORCEREADY"),
            "expected FORCEREADY after GETFORCE"
        );

        let energy_ha = spec_read_f64(conn);
        let nat = spec_read_i32(conn);
        assert_eq!(nat as usize, coords_a.len());
        let mut forces_ev_per_a = vec![[0.; 3]; nat as usize];
        for component in forces_ev_per_a.iter_mut().flatten() {
            *component = spec_read_f64(conn) * SPEC_HA_EV / SPEC_BOHR_A;
            assert!(component.is_finite());
        }
        for _ in 0..9 {
            let w = spec_read_f64(conn);
            assert!(w.is_finite());
        }
        let nx = spec_read_i32(conn);
        assert!(nx >= 0);
        let mut extra = vec![0_u8; nx as usize];
        if nx > 0 {
            conn.read_exact(&mut extra).unwrap();
        }
        let extra_json: Value = if extra.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&extra).unwrap()
        };
        SpecForceReply {
            energy_ev: energy_ha * SPEC_HA_EV,
            forces_ev_per_a,
            natoms: nat as usize,
            extra_json,
        }
    }

    #[test]
    fn builtin_driver_preserves_fp64_margins_and_refuses_periodic_coincidence() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let cfg = ServeIpiConfig {
            integrator: Some(IpiEndpointSpec::Tcp(
                listener.local_addr().unwrap().to_string(),
            )),
            species_spec: Some("C".to_string()),
            min_distance_a: 1.45,
            ..ServeIpiConfig::default()
        };
        let integrator = thread::spawn(move || {
            let (mut conn, _) = listener.accept().unwrap();
            conn.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            conn.set_nodelay(true).unwrap();
            // Both separations quantize to the same FP32 number. They must
            // take different routes and return the same physical potential.
            let low = 1.45_f64 - 1e-8;
            let high = 1.45_f64 + 1e-8;
            assert_eq!(low as f32, high as f32);
            for (r, route) in [(low, "zbl_shield"), (high, "fast")] {
                let reply = spec_integrator_step(&mut conn, 16., &[[0.; 3], [r, 0., 0.]], "{}");
                let audit = &reply.extra_json;
                assert_eq!(audit["routed_backend"], route);
                assert_eq!(audit["evaluator"], "builtin_fp64");
                assert_eq!(audit["distance_precision"], "fp64");
                assert_eq!(audit["min_distance_a"], 1.45);
                assert!((audit["r_min_a"].as_f64().unwrap() - r).abs() < 1e-14);
                let margin = audit["distance_margin_a"].as_f64().unwrap();
                assert!((margin - (r - 1.45)).abs() < 1e-14);
                assert_eq!(margin < 0., route == "zbl_shield");

                // This C-C pair lies outside the blend. Compare both wire
                // replies to the shifted Morse potential and its derivative.
                let (value, slope, equilibrium) = shifted_outer_energy_and_deriv(
                    BuiltinIpiPotential::MorseZbl,
                    r,
                    BUILTIN_POTENTIAL_RCUT_A,
                    6,
                    6,
                );
                assert!(r > 0.88 * equilibrium.max(1.6));
                assert!((reply.energy_ev - (value - 7.)).abs() < 1e-11);
                assert!((reply.forces_ev_per_a[0][0] - slope).abs() < 1e-11);
                assert!((reply.forces_ev_per_a[1][0] + slope).abs() < 1e-11);
            }
            // The second atom now coincides with an image of the first.
            spec_send_positions(&mut conn, 16., &[[0.; 3], [16., 0., 0.]], "{}");
            assert!(spec_recv_hdr(&mut conn).unwrap().is_none());
        });

        let mut steps = 0;
        let result = run_serve_ipi_session(&cfg, None, None, false, |step, _, _| {
            steps = step;
            Ok(())
        });
        integrator.join().unwrap();
        assert_eq!(steps, 2);
        assert!(result.unwrap_err().to_string().contains("coincident atoms"));
    }

    #[test]
    fn long_runs_build_reports_only_when_asked() {
        for (every, expected) in [(0, vec![]), (1, (1..=12).collect()), (5, vec![1, 5, 10])] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let cfg = ServeIpiConfig {
                integrator: Some(IpiEndpointSpec::Tcp(
                    listener.local_addr().unwrap().to_string(),
                )),
                species_spec: Some("Cu".to_string()),
                snapshot_every_steps: every,
                ..ServeIpiConfig::default()
            };
            let integrator = thread::spawn(move || {
                let (mut conn, _) = listener.accept().unwrap();
                for step in 0..12 {
                    let r = 2.6 + 0.01 * f64::from(step);
                    spec_integrator_step(&mut conn, 12., &[[0.; 3], [r, 0., 0.]], "{}");
                }
                let _ = spec_send_hdr(&mut conn, "EXIT");
            });
            let mut seen: Vec<usize> = Vec::new();
            let out = run_serve_ipi_session(&cfg, None, None, false, |step, _, _| {
                seen.push(step);
                Ok(())
            })
            .unwrap();
            integrator.join().unwrap();
            assert_eq!(seen, expected);
            // The final report always covers the whole run.
            assert_eq!(out.comparison_doc["active_run"]["steps_executed"], 12);
        }
    }

    fn rigid_ion_config(
        listener: &TcpListener,
        species: &str,
        scratch: &TestDir,
        model: &str,
    ) -> ServeIpiConfig {
        let path = scratch.path.join("model.json");
        fs::write(&path, model).unwrap();
        ServeIpiConfig {
            integrator: Some(IpiEndpointSpec::Tcp(
                listener.local_addr().unwrap().to_string(),
            )),
            species_spec: Some(species.to_string()),
            rigid_ion_model_path: Some(path),
            ..ServeIpiConfig::default()
        }
    }

    const NACL_MODEL: &str = include_str!("../crates/lupine-atomistic/models/nacl-fumi-tosi.json");

    #[test]
    fn rigid_ion_molecular_dynamics_over_the_socket_conserves_energy() {
        let scratch = TestDir::new("lupine-ipi-rigid-ion");
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let cfg = rigid_ion_config(&listener, "Na,Cl", &scratch, NACL_MODEL);

        // Velocity Verlet for 64 ions of rock salt, started from displaced positions.
        let integrator = thread::spawn(move || {
            let (mut conn, _) = listener.accept().unwrap();
            conn.set_nodelay(true).unwrap();
            conn.set_read_timeout(Some(Duration::from_secs(30)))
                .unwrap();
            let (a, steps, dt_fs) = (5.683, 60, 1.0);
            let mut positions = Vec::new();
            for site in 0..32 {
                // Each Na at an fcc site is followed by the Cl half a cell along x.
                let cell = [site / 16, site / 8 % 2, site / 4 % 2];
                let base = [[0., 0., 0.], [0., 0.5, 0.5], [0.5, 0., 0.5], [0.5, 0.5, 0.]][site % 4];
                for ion in 0..2 {
                    let shake = |c: usize| 0.18 * ((7 * site + 31 * ion + 13 * c) as f64).sin();
                    let mut r: [f64; 3] =
                        std::array::from_fn(|c| (cell[c] as f64 + base[c]) * a + shake(c));
                    r[0] += 0.5 * a * ion as f64;
                    positions.push(r);
                }
            }
            let mass = |i: usize| if i.is_multiple_of(2) { 22.990 } else { 35.45 };
            // (eV/Å)/u in Å/fs².
            let unit = 9.648_533_212e-3;
            let mut velocity = vec![[0.0_f64; 3]; positions.len()];
            let mut totals = Vec::new();
            let mut audits = Vec::new();
            let mut reply = spec_integrator_step(&mut conn, 2.0 * a, &positions, "{}");
            for step in 0..=steps {
                let kinetic: f64 = velocity
                    .iter()
                    .enumerate()
                    .flat_map(|(i, v)| v.iter().map(move |x| 0.5 * mass(i) * x * x / unit))
                    .sum();
                totals.push((kinetic, reply.energy_ev + kinetic));
                audits.push(reply.extra_json.clone());
                if step == steps {
                    break;
                }
                let kick = |v: &mut [[f64; 3]], f: &[[f64; 3]]| {
                    for (i, (v, f)) in v.iter_mut().zip(f).enumerate() {
                        for (v, f) in v.iter_mut().zip(f) {
                            *v += 0.5 * dt_fs * unit * f / mass(i);
                        }
                    }
                };
                kick(&mut velocity, &reply.forces_ev_per_a);
                for (r, v) in positions.iter_mut().zip(&velocity) {
                    for (r, v) in r.iter_mut().zip(v) {
                        *r += dt_fs * v;
                    }
                }
                reply = spec_integrator_step(&mut conn, 2.0 * a, &positions, "{}");
                kick(&mut velocity, &reply.forces_ev_per_a);
            }
            let _ = spec_send_hdr(&mut conn, "EXIT");
            (totals, audits)
        });

        let out = run_serve_ipi_session(&cfg, None, None, false, |_, _, _| Ok(())).unwrap();
        let (totals, audits) = integrator.join().unwrap();

        // Kinetic energy rises to about an eV while the total stays put.
        let start = totals[0].1;
        let moved = totals.iter().map(|t| t.0).fold(0.0, f64::max);
        let drift = totals
            .iter()
            .map(|t| (t.1 - start).abs())
            .fold(0.0, f64::max);
        assert!(moved > 0.5, "the ions should move, got {moved} eV");
        assert!(drift < 2e-3 * moved, "energy drifted by {drift} eV");

        // Every frame reports its error bounds. The first one is also computed with a second split.
        for (step, audit) in audits.iter().enumerate() {
            assert_eq!(audit["evaluator"], "rigid_ion_fp64");
            let e = &audit["electrostatics"];
            assert!(e["truncation_bound_ev"].as_f64().unwrap() <= ELECTROSTATIC_TOLERANCE_EV);
            assert!(e["split"]["alpha_per_a"].as_f64().unwrap() > 0.0);
            let checked = e["split_check"]["difference_ev"].as_f64();
            let escalated = audit["routed_backend"] != "fast";
            assert_eq!(checked.is_some(), step == 0 || escalated);
        }
        let doc = &out.comparison_doc;
        assert_eq!(doc["system_formula"], "Cl32Na32");
        assert!(doc["model_label"]
            .as_str()
            .unwrap()
            .starts_with("NaCl Fumi-Tosi rigid ions"));
        assert_eq!(
            doc["passive_run"]["precision_policy"],
            "same_model_tf32_fp32_storage"
        );
    }

    #[test]
    fn rigid_ion_sessions_refuse_what_the_model_does_not_cover() {
        let cases = [
            ("Na,F", NACL_MODEL.to_string(), "no parameters for F"),
            ("Na", NACL_MODEL.to_string(), "net charge of +2"),
            (
                "Na,Cl",
                NACL_MODEL.replace("[1.0, 1.7]", "[0.1, 0.2]"),
                "attracts",
            ),
        ];
        for (species, model, expected) in cases {
            let scratch = TestDir::new("lupine-ipi-rigid-ion-refusal");
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let cfg = rigid_ion_config(&listener, species, &scratch, &model);
            let integrator = thread::spawn(move || {
                // A bad model is refused before the driver connects.
                listener.set_nonblocking(true).unwrap();
                for _ in 0..200 {
                    if let Ok((mut conn, _)) = listener.accept() {
                        conn.set_nonblocking(false).unwrap();
                        let pair = [[0.; 3], [2.8, 0., 0.]];
                        spec_send_positions(&mut conn, 12., &pair, "{}");
                        return spec_recv_hdr(&mut conn).unwrap().is_none();
                    }
                    thread::sleep(Duration::from_millis(5));
                }
                true
            });
            let error = run_serve_ipi_session(&cfg, None, None, false, |_, _, _| Ok(()));
            assert!(integrator.join().unwrap(), "no forces may be returned");
            let error = format!("{:#}", error.unwrap_err());
            assert!(error.contains(expected), "{error}");
        }
    }

    /// Stock force-engine client loop (the role LAMMPS `fix ipi`, CP2K `&DRIVER`, QE `--ipi`, and
    /// ASE `SocketClient` play): connect to `serve-ipi`, block in `read()` waiting for server
    /// commands, and return constant-energy forces on `GETFORCE`.
    #[cfg(unix)]
    fn spawn_spec_unix_engine_client(
        sock_path: PathBuf,
        energy_ev: f64,
        require_init: bool,
        counter: Arc<AtomicUsize>,
    ) -> JoinHandle<()> {
        thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(5);
            let mut stream = loop {
                if let Ok(s) = UnixStream::connect(&sock_path) {
                    break s;
                }
                assert!(
                    Instant::now() < deadline,
                    "timed out waiting for serve-ipi engine listener {}",
                    sock_path.display()
                );
                thread::sleep(Duration::from_millis(10));
            };
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();

            let mut inited = !require_init;
            let mut have_data = false;
            let mut last_n = 0_usize;
            while let Some(hdr) = spec_recv_hdr(&mut stream).unwrap() {
                match hdr.as_str() {
                    "STATUS" => {
                        let reply = if have_data {
                            "HAVEDATA"
                        } else if !inited {
                            "NEEDINIT"
                        } else {
                            "READY"
                        };
                        spec_send_hdr(&mut stream, reply).unwrap();
                    }
                    "INIT" => {
                        assert!(
                            !inited,
                            "server violated i-PI spec by sending INIT after engine answered READY"
                        );
                        let _bead = spec_read_i32(&mut stream);
                        let n = spec_read_i32(&mut stream);
                        let mut buf = vec![0_u8; n as usize];
                        if n > 0 {
                            stream.read_exact(&mut buf).unwrap();
                        }
                        inited = true;
                    }
                    "POSDATA" => {
                        for _ in 0..18 {
                            let _ = spec_read_f64(&mut stream);
                        }
                        let nat = spec_read_i32(&mut stream) as usize;
                        for _ in 0..(3 * nat) {
                            let _ = spec_read_f64(&mut stream);
                        }
                        inited = true;
                        last_n = nat;
                        counter.fetch_add(1, Ordering::SeqCst);
                        have_data = true;
                    }
                    "GETFORCE" => {
                        assert!(have_data, "GETFORCE before POSDATA");
                        have_data = false;
                        spec_send_hdr(&mut stream, "FORCEREADY").unwrap();
                        let e_ha = energy_ev / SPEC_HA_EV;
                        stream.write_all(&e_ha.to_le_bytes()).unwrap();
                        stream.write_all(&(last_n as i32).to_le_bytes()).unwrap();
                        let f_conv = SPEC_BOHR_A / SPEC_HA_EV;
                        for _ in 0..last_n {
                            for comp_ev_a in [0.12_f64, -0.04, 0.01] {
                                stream
                                    .write_all(&(comp_ev_a * f_conv).to_le_bytes())
                                    .unwrap();
                            }
                        }
                        let vir_ev = [0.5_f64, 0.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.5];
                        for w in vir_ev {
                            stream.write_all(&(w / SPEC_HA_EV).to_le_bytes()).unwrap();
                        }
                        stream.write_all(&0_i32.to_le_bytes()).unwrap();
                        stream.flush().unwrap();
                    }
                    "EXIT" => break,
                    other => panic!("unexpected server->engine header '{other}'"),
                }
            }
        })
    }

    #[test]
    fn ipi_unix_socket_naming_matches_stock_lammps_and_ipi_prefix() {
        assert_eq!(
            ipi_unix_socket_path("lupine"),
            PathBuf::from("/tmp/ipi_lupine")
        );
        assert_eq!(
            ipi_unix_socket_path("  lupine_cert  "),
            PathBuf::from("/tmp/ipi_lupine_cert")
        );
        assert_eq!(
            ipi_unix_socket_path("/var/run/custom.sock"),
            PathBuf::from("/var/run/custom.sock")
        );
        assert_eq!(
            ipi_unix_socket_path("./local.sock"),
            PathBuf::from("./local.sock")
        );
        assert!(IpiEndpointSpec::from_flag_pair("fast", Some("a"), Some("127.0.0.1:9")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn precommit_proxy_speaks_client_to_integrator_and_server_to_engines_and_saves_0600_extxyz() {
        let scratch = TestDir::new("lupine-ipi-split-route");
        let integrator_sock = scratch.path.join("integrator_srv.sock");
        // Exercise bare `<name>` -> `/tmp/ipi_<name>` resolution on `--fast-unix` so the exact
        // path LAMMPS `fix 1 all ipi <name> 31415 unix` dials is tested end to end!
        let bare_fast_name = format!(
            "lupine_ut_{}",
            &uuid::Uuid::new_v4().simple().to_string()[..12]
        );
        let expected_fast_path = PathBuf::from(format!("/tmp/ipi_{bare_fast_name}"));
        let _ = fs::remove_file(&expected_fast_path);
        let cert_sock = scratch.path.join("cert_engine.sock");
        let relabel_dir = scratch.path.join("relabel_dft");
        let lptraj_path = scratch.path.join("ipi_live.lptraj");

        // Fit a real FP64 Cholesky `.calm.json` sidecar on 32-atom FCC Cu equilibrium frames
        let a = 3.615_f32;
        let l = 2.0 * a;
        let ref_cell =
            PeriodicCell::from_row_major_f32(&[l, 0.0, 0.0, 0.0, l, 0.0, 0.0, 0.0, l], 0b111);
        let basis = [
            [0.0_f32, 0.0, 0.0],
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
                            (ix as f32 + b[0]) * a,
                            (iy as f32 + b[1]) * a,
                            (iz as f32 + b[2]) * a,
                        ]);
                    }
                }
            }
        }
        let z32 = vec![29_u8; 32];
        let mut seed = 0x517C_C1B7_2722_0A95_u64;
        let mut jitter = || -> f32 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let u = ((seed >> 11) as f64) / ((1_u64 << 53) as f64);
            (2.0 * u - 1.0) as f32
        };
        let mut ref_frames = Vec::with_capacity(10);
        for _ in 0..10 {
            let pts: Vec<[f32; 3]> = ideal_pos
                .iter()
                .map(|p| {
                    [
                        p[0] + 0.02 * jitter(),
                        p[1] + 0.02 * jitter(),
                        p[2] + 0.02 * jitter(),
                    ]
                })
                .collect();
            ref_frames.push((ref_cell, z32.clone(), pts));
        }
        let calm_model =
            CalmSidecarModel::fit_from_reference_frames(&ref_frames, 3.5, 8, 1e-4).unwrap();
        let calm_path = scratch.path.join("cu32.calm.json");
        write_utf8_atomic_0600(&calm_path, &calm_model.to_json_pretty().unwrap()).unwrap();

        // 1. Bind the reference i-PI SERVER (integrator role: listens, accepts serve-ipi, SENDS commands)
        let integrator_listener = UnixListener::bind(&integrator_sock).unwrap();
        let ideal_f64: Vec<[f64; 3]> = ideal_pos
            .iter()
            .map(|p| [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])])
            .collect();
        let l_f64 = f64::from(l);

        let integrator_thr = thread::spawn(move || {
            let (mut conn, _) = integrator_listener.accept().unwrap();
            conn.set_read_timeout(Some(Duration::from_secs(5))).unwrap();

            // Step 0: In-distribution equilibrium FCC Cu -> MUST route to `fast` engine (-100 eV)
            let r0 = spec_integrator_step(&mut conn, l_f64, &ideal_f64, r#"{"species":["Cu"]}"#);
            assert_eq!(r0.natoms, 32);
            assert!((r0.energy_ev - (-100.0)).abs() < 1e-6);
            assert_eq!(r0.extra_json["routed_backend"], "fast");

            // Step 1: OOD interstitial rattle (r_min ~ 1.285 A >= 1.10 A, CALM gamma >= 2.2)
            // -> MUST route to `certified_fp64` engine (-200 eV), bypassing fast engine!
            let mut ood_pos = ideal_f64.clone();
            ood_pos[0][0] += 0.95;
            ood_pos[0][1] += 0.85;
            let r1 = spec_integrator_step(&mut conn, l_f64, &ood_pos, r#"{"species":["Cu"]}"#);
            assert!((r1.energy_ev - (-200.0)).abs() < 1e-6);
            assert_eq!(r1.extra_json["routed_backend"], "certified_fp64");

            // Step 2: Core overlap (r_min = 0.85 A < 1.10 A) -> MUST route to `zbl_shield` (-200 eV)
            let mut core_pos = ideal_f64.clone();
            core_pos[1] = [core_pos[0][0] + 0.85, core_pos[0][1], core_pos[0][2]];
            let r2 = spec_integrator_step(&mut conn, l_f64, &core_pos, r#"{"species":["Cu"]}"#);
            assert!((r2.energy_ev - (-200.0)).abs() < 1e-6);
            assert_eq!(r2.extra_json["routed_backend"], "zbl_shield");

            let _ = spec_send_hdr(&mut conn, "EXIT");
        });

        // 2. Spawn reference i-PI CLIENT engines (stock LAMMPS/CP2K/QE role: connect & READ first!)
        let fast_calls = Arc::new(AtomicUsize::new(0));
        let cert_calls = Arc::new(AtomicUsize::new(0));
        // Fast engine mimics stock LAMMPS `fix ipi` without `reset` (starts directly in `READY`
        // and aborts if sent an unsolicited `INIT`); certified engine starts in `NEEDINIT`.
        let fast_thr = spawn_spec_unix_engine_client(
            expected_fast_path.clone(),
            -100.0,
            false,
            Arc::clone(&fast_calls),
        );
        let cert_thr =
            spawn_spec_unix_engine_client(cert_sock.clone(), -200.0, true, Arc::clone(&cert_calls));

        let fast_ep = IpiEndpointSpec::from_flag_pair("fast", Some(&bare_fast_name), None)
            .unwrap()
            .unwrap();
        let cfg = ServeIpiConfig {
            integrator: Some(IpiEndpointSpec::Unix(integrator_sock)),
            integrator_wait_seconds: 5,
            engine_accept_seconds: 5,
            species_spec: Some("Cu".to_string()),
            calm_model_path: Some(calm_path),
            tau_refuse: 2.2,
            min_distance_a: 1.10,
            fast_endpoint: Some(fast_ep),
            certified_endpoint: Some(IpiEndpointSpec::Unix(cert_sock)),
            relabel_dir: Some(relabel_dir.clone()),
            ..ServeIpiConfig::default()
        };

        let out = run_serve_ipi_session(&cfg, None, Some(&lptraj_path), true, |_, doc, _| {
            assert_no_raw_coordinates(doc, "$").map_err(|e| anyhow!("{e}"))
        })
        .unwrap();

        integrator_thr.join().unwrap();
        fast_thr.join().unwrap();
        cert_thr.join().unwrap();

        // Socket cleanup guard unlinked `/tmp/ipi_<bare_fast_name>` when `run_serve_ipi_session` returned
        assert!(
            !expected_fast_path.exists(),
            "temporary engine UNIX socket {} must be cleaned up",
            expected_fast_path.display()
        );

        // Fast engine received ONLY Step 0 (never touched on OOD Step 1 or Core-Overlap Step 2!)
        assert_eq!(fast_calls.load(Ordering::SeqCst), 1);
        assert_eq!(cert_calls.load(Ordering::SeqCst), 2);
        assert_eq!(out.steps_executed, 3);
        assert_eq!(out.relabel_snapshots_saved, 2);

        // Verify 0-coordinate receipt schema & provenance
        assert_no_raw_coordinates(&out.comparison_doc, "$").unwrap();
        assert_valid_simulator_comparison_doc(&out.comparison_doc).unwrap();
        assert_eq!(
            out.comparison_doc["active_arm_provenance"],
            "live_coupled_simulator"
        );
        assert_eq!(out.comparison_doc["ood_source"], "prewhitened_calm_sidecar");
        assert_eq!(out.comparison_doc["summary"]["interventions_count"], 2);

        // Verify 0600 `.extxyz` DFT relabel snapshots
        use std::os::unix::fs::PermissionsExt as _;
        for fname in [
            "step_000001_certified_fp64.extxyz",
            "step_000002_zbl_shield.extxyz",
        ] {
            let p = relabel_dir.join(fname);
            assert!(p.is_file(), "missing relabel snapshot {fname}");
            let mode = fs::metadata(&p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "relabel .extxyz must be 0600");
            let (_, parsed) = parse_atomistic_file(&p, None).unwrap();
            assert_eq!(parsed.len(), 1);
            assert_eq!(parsed[0].atomic_numbers.len(), 32);
        }

        // Verify 0600 `LPT2` archive
        let lpt_bytes = fs::read(&lptraj_path).unwrap();
        assert_eq!(&lpt_bytes[0..4], b"LPT2");
        let arch = UnifiedLptrajArchive::from_bytes(&lpt_bytes).unwrap();
        assert_eq!(arch.header.n_atoms, 32);
        assert_eq!(arch.header.n_active_frames, 3);
        assert_eq!(
            fs::metadata(&lptraj_path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    #[test]
    fn driver_mode_and_bidirectional_loopback_ws_steer_pause_step_once_and_pocket_export() {
        let scratch = TestDir::new("lupine-ipi-ws-steer");
        let relabel_dir = scratch.path.join("ws_relabels");

        // Bind the reference i-PI SERVER (integrator role) on loopback TCP; `serve-ipi` connects
        // to it in driver mode (`--builtin-potential morse-zbl`, no downstream engines).
        let integrator_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let tcp_addr = integrator_listener.local_addr().unwrap().to_string();

        let det_cap = "c0ffee1234567890abcdef1234567890c0ffee1234567890abcdef1234567890";
        let mut ws = BidirectionalIpiWsServer::bind("127.0.0.1:0", Some(det_cap)).unwrap();
        let ws_addr = ws.local_addr();

        // Reject wrong capability token with 403 Forbidden
        {
            let mut bad = TcpStream::connect(ws_addr).unwrap();
            let req = format!(
                "GET /?cap=wrong_cap_000000000000 HTTP/1.1\r\nHost: {ws_addr}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
            );
            bad.write_all(req.as_bytes()).unwrap();
            let mut resp = Vec::new();
            bad.read_to_end(&mut resp).unwrap();
            assert!(String::from_utf8_lossy(&resp).starts_with("HTTP/1.1 403 Forbidden"));
        }

        let cfg = ServeIpiConfig {
            integrator: Some(IpiEndpointSpec::Tcp(tcp_addr)),
            integrator_wait_seconds: 5,
            engine_accept_seconds: 5,
            species_spec: Some("Cu,Zr".to_string()),
            builtin_potential: BuiltinIpiPotential::MorseZbl,
            relabel_dir: Some(relabel_dir.clone()),
            start_paused: true,
            max_steps: Some(2),
            ..ServeIpiConfig::default()
        };

        // Integrator server over TCP
        let integrator_thr = thread::spawn(move || {
            let (mut s, _) = integrator_listener.accept().unwrap();
            s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let pts0 = [
                [0.0_f64, 0.0, 0.0],
                [2.65, 0.0, 0.0],
                [0.0, 2.65, 0.0],
                [2.65, 2.65, 0.0],
            ];
            let mut backends = Vec::new();
            for step in 0..2 {
                let mut pts = pts0;
                pts[0][0] += 0.02 * (step as f64);
                let rep = spec_integrator_step(&mut s, 7.0, &pts, "{}");
                backends.push(
                    rep.extra_json["routed_backend"]
                        .as_str()
                        .unwrap()
                        .to_string(),
                );
            }
            let _ = spec_send_hdr(&mut s, "EXIT");
            backends
        });

        // WebSocket cockpit client steering the paused `serve-ipi` session
        let ws_client_thr = thread::spawn(move || {
            let mut ws_conn = TcpStream::connect(ws_addr).unwrap();
            ws_conn
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let req = format!(
                "GET /?cap={det_cap} HTTP/1.1\r\nHost: {ws_addr}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
            );
            ws_conn.write_all(req.as_bytes()).unwrap();
            let mut hdr = Vec::new();
            let mut b = [0_u8; 1];
            while !hdr.windows(4).any(|w| w == b"\r\n\r\n") {
                ws_conn.read_exact(&mut b).unwrap();
                hdr.push(b[0]);
            }
            assert!(String::from_utf8_lossy(&hdr).starts_with("HTTP/1.1 101 Switching Protocols"));

            let mask = [0x37, 0xFA, 0x21, 0x3D];
            for msg in [
                r#"{"type":"auth","cap":"ignored"}"#,
                r#"{"type":"ipi_control","action":"set_calm_threshold","tau_refuse":3.1}"#,
                r#"{"type":"ipi_control","action":"force_certified_audit"}"#,
                r#"{"type":"ipi_control","action":"step_once"}"#,
            ] {
                ws_conn
                    .write_all(&encode_masked_ws_client_text_frame(msg, mask))
                    .unwrap();
            }
            ws_conn.flush().unwrap();

            let mut saw_step0_telem = false;
            let mut saw_lpt2 = false;
            while !(saw_step0_telem && saw_lpt2) {
                let (opcode, payload) = read_ws_client_frame(&mut ws_conn).unwrap().unwrap();
                if opcode == 0x1 {
                    let t: IpiTelemetryMessage = serde_json::from_slice(&payload).unwrap();
                    if t.routed_backend == IpiRoutedBackend::CertifiedFp64
                        && (t.tau_refuse - 3.1).abs() < 1e-6
                    {
                        saw_step0_telem = true;
                    }
                } else if opcode == 0x2 {
                    assert_eq!(&payload[..4], b"LPT2");
                    saw_lpt2 = true;
                }
            }

            for msg in [
                r#"{"type":"ipi_control","action":"export_relabel_extxyz","center_atom":0,"radius_a":2.8}"#,
                r#"{"type":"ipi_control","action":"resume"}"#,
            ] {
                ws_conn
                    .write_all(&encode_masked_ws_client_text_frame(msg, mask))
                    .unwrap();
            }
            ws_conn.flush().unwrap();
        });

        let out = run_serve_ipi_session(&cfg, Some(&ws), None, true, |_, _, _| Ok(())).unwrap();
        let sim_backends = integrator_thr.join().unwrap();
        ws_client_thr.join().unwrap();
        ws.shutdown();

        assert_eq!(sim_backends, vec!["certified_fp64", "fast"]);
        assert_eq!(out.steps_executed, 2);
        assert_eq!(out.relabel_snapshots_saved, 2);

        let manual_pocket = relabel_dir.join("manual_step_000000_0002.extxyz");
        assert!(manual_pocket.is_file());
        let (_, pocket_frames) = parse_atomistic_file(&manual_pocket, None).unwrap();
        assert_eq!(pocket_frames[0].atomic_numbers.len(), 3);
    }

    #[cfg(unix)]
    #[test]
    fn supervised_process_group_kills_sigterm_trapping_grandchildren_with_zero_orphans() {
        let scratch = TestDir::new("lupine-pgid-kill");
        let log_f = fs::File::create(scratch.path.join("pgid.log")).unwrap();
        let err_f = log_f.try_clone().unwrap();
        let grandchild_pid_file = scratch.path.join("grandchild.pid");

        // Verify SLURM/MPI metadata extraction cleanly distinguishes `srun` steps from outer batch jobs
        let meta_srun = SlurmStepMetadata::from_lookup(
            &["/usr/bin/srun".to_string(), "lmp".to_string()],
            |k| match k {
                "SLURM_JOB_ID" => Some("98412".to_string()),
                "SLURM_STEP_ID" => Some("2".to_string()),
                "SLURM_NTASKS" => Some("16".to_string()),
                _ => None,
            },
        );
        assert_eq!(
            meta_srun.isolated_srun_step_target().as_deref(),
            Some("98412.2")
        );
        let meta_batch = SlurmStepMetadata::from_lookup(
            &["/bin/sh".to_string(), "-c".to_string(), "lmp".to_string()],
            |k| match k {
                "SLURM_JOB_ID" => Some("98412".to_string()),
                "SLURM_STEP_ID" => Some("batch".to_string()),
                _ => None,
            },
        );
        assert_eq!(meta_batch.isolated_srun_step_target(), None);

        // Spawn a multi-level process tree where a grandchild traps/ignores SIGTERM and writes its PID!
        // With `kill_grace_seconds = 1`, `SupervisedProcessGroup::terminate_group` must escalate to
        // `/bin/kill -KILL -- -<pgid>` even if the parent `/bin/sh` exits immediately on SIGTERM!
        let script = format!(
            "sh -c 'trap \"\" TERM; sleep 30' & echo $! > '{}'; sleep 30",
            grandchild_pid_file.display()
        );
        let cmd = vec!["/bin/sh".to_string(), "-c".to_string(), script];
        let mut sup = SupervisedProcessGroup::spawn(&cmd, log_f, err_f, &[], 1).unwrap();
        let pgid = sup.pgid();

        let wait_pid_deadline = Instant::now() + Duration::from_secs(3);
        let grandchild_pid: u32 = loop {
            if let Ok(raw) = fs::read_to_string(&grandchild_pid_file) {
                if let Ok(pid) = raw.trim().parse::<u32>() {
                    break pid;
                }
            }
            assert!(Instant::now() < wait_pid_deadline);
            thread::sleep(Duration::from_millis(15));
        };
        assert!(pgid_has_living_members(pgid));

        sup.terminate_group();

        // Both the `-pgid` group AND the SIGTERM-ignoring grandchild PID must be completely dead!
        assert!(!pgid_has_living_members(pgid));
        let grandchild_alive = Command::new(resolve_kill_binary())
            .args(["-0", &grandchild_pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        assert!(
            !grandchild_alive,
            "grandchild PID {grandchild_pid} must leave zero orphans after -pgid termination"
        );
    }
}
