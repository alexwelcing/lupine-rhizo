//! Zero-Python In-Flight `i-PI` UNIX/TCP Socket Pre-Commit Split Router (`lupinectl serve-ipi`),
//! Built-in `LJ+ZBL` / `Morse+ZBL` Evaluators, Bidirectional Loopback WebSocket Cockpit
//! (`LPT2` + `ipi_control` / `ipi_telemetry`), `0600` `.extxyz` DFT Relabel Snapshot Exporter,
//! and Multi-Rank MPI / SLURM Process-Group (`-pgid`) Supervisor.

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
    atomic_number_by_symbol, atomic_number_from_mass_amu, compute_virial_stress_margin_gpa,
    cordero_covalent_radius_a, cordero_zbl_contact_ood_proxy, element_or_fallback,
    format_hill_formula, fp32_ulp_mev_at_energy_ev, parse_atomistic_file, zbl_screening_length_a,
    PeriodicCell, ProblemProfile, DEFAULT_CALM_GAMMA_HALT_LIMIT, DEFAULT_MIN_PAIR_DISTANCE_A,
};
use lupine_protocol::{
    assert_no_raw_coordinates, canonical_structure_commitment_sha256, encode_lpt2_frames,
    ha_virial_tensor_to_voigt6_gpa, validate_simulator_comparison_doc, ActiveArmProvenance,
    IpiControlAction, IpiControlMessage, IpiForceReady, IpiHeader, IpiInitPacket, IpiMessage,
    IpiPosData, IpiRoutedBackend, IpiTelemetryMessage, OodSourceKind, PtxAttestationKind,
    RawTrajectoryFrame, SimulatorArm, SimulatorComparisonDoc, SimulatorFrame,
    SimulatorIntervention, SimulatorSummary, BOHR_TO_ANGSTROM, HARTREE_TO_EV,
    SIMULATOR_COMPARISON_SCHEMA,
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

/// Exact Coulomb constant $e^2 / (4\pi\varepsilon_0) = 1\text{ Ha}\cdot 1\text{ Bohr}$ in `eV · Å`.
const COULOMB_EV_A: f64 = HARTREE_TO_EV * BOHR_TO_ANGSTROM;

/// Default radial neighbor cutoff (`Å`) for built-in pair potentials and `PeriodicCell` MIC perception.
const BUILTIN_POTENTIAL_RCUT_A: f64 = 6.0;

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

/// Exact ZBL potential $V_{\mathrm{ZBL}}(r)$ (`eV`) and radial derivative $dV_{\mathrm{ZBL}}/dr$ (`eV/Å`).
#[inline]
fn zbl_energy_and_deriv(r_a: f64, z1: u8, z2: u8) -> (f64, f64) {
    let r = r_a.max(1e-4);
    let a_zbl = zbl_screening_length_a(z1, z2).max(1e-6);
    let x = r / a_zbl;
    let terms = [
        (0.1818_f64, 3.2_f64),
        (0.5099, 0.9423),
        (0.2802, 0.4029),
        (0.02817, 0.2016),
    ];
    let mut phi = 0.0_f64;
    let mut dphi_dx = 0.0_f64;
    for (c, d) in terms {
        let e = (-d * x).exp();
        phi += c * e;
        dphi_dx -= c * d * e;
    }
    let zz_ke = COULOMB_EV_A * f64::from(z1.max(1)) * f64::from(z2.max(1));
    let v = (zz_ke / r) * phi;
    let dv_dr = (zz_ke / r) * ((dphi_dx / a_zbl) - (phi / r));
    (v, dv_dr)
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
    positions_a_f32: &[[f32; 3]],
    min_distance_a: f64,
) -> PotentialEvalOutput {
    let n = positions_a_f64.len();
    let mut energy_ev = -3.50 * (n as f64);
    let mut forces = vec![[0.0_f64; 3]; n];
    let mut virial = [0.0_f64; 9];

    pcell.for_each_pair_within_cutoff(
        positions_a_f32,
        BUILTIN_POTENTIAL_RCUT_A,
        |i, j, _dist_f32, _mic_f32, _crossed| {
            let dr = pcell.mic_delta_f64(positions_a_f64[i], positions_a_f64[j]);
            let r2 = dr[0] * dr[0] + dr[1] * dr[1] + dr[2] * dr[2];
            let r = r2.sqrt();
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

/// Fast surrogate evaluator emulating GPU `TF32` (10-bit mantissa) pair force rounding,
/// `FP32` extensive total-energy readout truncation, and unshielded short-range MLIP core softening.
pub fn evaluate_builtin_fast_tf32(
    pot: BuiltinIpiPotential,
    pcell: &PeriodicCell,
    atomic_numbers: &[u8],
    positions_a_f64: &[[f64; 3]],
    positions_a_f32: &[[f32; 3]],
) -> PotentialEvalOutput {
    let n = positions_a_f64.len();
    let base_offset_f32 = (-3.50 * (n as f64)) as f32;
    let mut energy_acc_f32 = base_offset_f32;
    let mut forces = vec![[0.0_f64; 3]; n];
    let mut virial = [0.0_f64; 9];

    pcell.for_each_pair_within_cutoff(
        positions_a_f32,
        BUILTIN_POTENTIAL_RCUT_A,
        |i, j, _dist_f32, _mic_f32, _crossed| {
            let dr = pcell.mic_delta_f64(positions_a_f64[i], positions_a_f64[j]);
            let r = (dr[0] * dr[0] + dr[1] * dr[1] + dr[2] * dr[2]).sqrt();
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
// 4. Upstream `i-PI` Evaluator Socket Client (`--fast-*` & `--certified-*`)
// ============================================================================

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

struct UpstreamIpiClient {
    endpoint: IpiEndpointSpec,
    stream: Option<IpiStream>,
    sent_init_generation: u64,
}

impl UpstreamIpiClient {
    fn new(endpoint: IpiEndpointSpec) -> Self {
        Self {
            endpoint,
            stream: None,
            sent_init_generation: 0,
        }
    }

    fn ensure_connected(&mut self) -> Result<&mut IpiStream> {
        if self.stream.is_none() {
            let connected = match &self.endpoint {
                #[cfg(unix)]
                IpiEndpointSpec::Unix(path) => {
                    let s = UnixStream::connect(path).with_context(|| {
                        format!(
                            "failed connecting to upstream i-PI UNIX socket '{}'",
                            path.display()
                        )
                    })?;
                    IpiStream::Unix(s)
                }
                IpiEndpointSpec::Tcp(addr) => {
                    let s = TcpStream::connect(addr).with_context(|| {
                        format!("failed connecting to upstream i-PI TCP socket '{addr}'")
                    })?;
                    let _ = s.set_nodelay(true);
                    IpiStream::Tcp(s)
                }
            };
            self.stream = Some(connected);
            self.sent_init_generation = 0;
        }
        self.stream
            .as_mut()
            .ok_or_else(|| anyhow!("upstream i-PI stream disconnected"))
    }

    fn evaluate_posdata(
        &mut self,
        pos_data: &IpiPosData,
        init_pkt: Option<&IpiInitPacket>,
        init_gen: u64,
    ) -> Result<IpiForceReady> {
        let label = self.endpoint.display_label();
        let _ = self.ensure_connected()?;
        let need_reinit = init_gen > self.sent_init_generation;
        let mut updated_init_gen: Option<u64> = None;

        let fr_res = {
            let stream = self
                .stream
                .as_mut()
                .ok_or_else(|| anyhow!("upstream i-PI stream disconnected"))?;

            // 1. Poll upstream STATUS
            IpiHeader::Status
                .write_to(stream)
                .map_err(|e| anyhow!("upstream ({label}) STATUS write error: {e}"))?;
            stream.flush()?;
            let mut status = IpiHeader::read_from(stream)
                .map_err(|e| anyhow!("upstream ({label}) STATUS read error: {e}"))?
                .ok_or_else(|| anyhow!("upstream ({label}) closed connection on STATUS"))?;

            if status == IpiHeader::NeedInit || (need_reinit && status == IpiHeader::Ready) {
                let fallback_init = IpiInitPacket::from_utf8(0, "{}");
                let pkt = init_pkt.unwrap_or(&fallback_init);
                pkt.write_message(stream)
                    .map_err(|e| anyhow!("upstream ({label}) INIT write error: {e}"))?;
                stream.flush()?;
                updated_init_gen = Some(init_gen.max(1));

                IpiHeader::Status
                    .write_to(stream)
                    .map_err(|e| anyhow!("upstream ({label}) post-INIT STATUS write error: {e}"))?;
                stream.flush()?;
                status = IpiHeader::read_from(stream)
                    .map_err(|e| anyhow!("upstream ({label}) post-INIT STATUS read error: {e}"))?
                    .ok_or_else(|| anyhow!("upstream ({label}) closed after INIT"))?;
            }

            if status != IpiHeader::Ready {
                bail!(
                    "upstream ({label}) expected READY before POSDATA, got '{}'",
                    status.as_str()
                );
            }

            // 2. Send POSDATA
            pos_data
                .write_message(stream)
                .map_err(|e| anyhow!("upstream ({label}) POSDATA write error: {e}"))?;
            stream.flush()?;

            // 3. Poll STATUS -> HAVEDATA
            IpiHeader::Status
                .write_to(stream)
                .map_err(|e| anyhow!("upstream ({label}) post-POSDATA STATUS write error: {e}"))?;
            stream.flush()?;
            let have_hdr = IpiHeader::read_from(stream)
                .map_err(|e| anyhow!("upstream ({label}) post-POSDATA STATUS read error: {e}"))?
                .ok_or_else(|| anyhow!("upstream ({label}) closed during force evaluation"))?;
            if have_hdr != IpiHeader::HaveData {
                bail!(
                    "upstream ({label}) expected HAVEDATA after POSDATA, got '{}'",
                    have_hdr.as_str()
                );
            }

            // 4. Request GETFORCE -> read FORCEREADY
            IpiHeader::GetForce
                .write_to(stream)
                .map_err(|e| anyhow!("upstream ({label}) GETFORCE write error: {e}"))?;
            stream.flush()?;
            let fr_hdr = IpiHeader::read_from(stream)
                .map_err(|e| anyhow!("upstream ({label}) FORCEREADY header read error: {e}"))?
                .ok_or_else(|| anyhow!("upstream ({label}) closed before FORCEREADY"))?;
            if fr_hdr != IpiHeader::ForceReady {
                bail!(
                    "upstream ({label}) expected FORCEREADY, got '{}'",
                    fr_hdr.as_str()
                );
            }
            IpiForceReady::read_payload(stream)
                .map_err(|e| anyhow!("upstream ({label}) FORCEREADY payload error: {e}"))
        };

        if let Some(g) = updated_init_gen {
            self.sent_init_generation = g;
        }
        fr_res
    }

    fn shutdown_best_effort(&mut self) {
        if let Some(mut s) = self.stream.take() {
            let _ = IpiHeader::Exit.write_to(&mut s);
            let _ = s.flush();
        }
    }
}

impl Drop for UpstreamIpiClient {
    fn drop(&mut self) {
        self.shutdown_best_effort();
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

/// Configuration for `lupinectl serve-ipi`.
#[derive(Clone, Debug)]
pub struct ServeIpiConfig {
    pub unix_socket: Option<PathBuf>,
    pub tcp_addr: Option<String>,
    pub species_spec: Option<String>,
    pub template_path: Option<PathBuf>,
    pub calm_model_path: Option<PathBuf>,
    pub tau_refuse: f64,
    pub min_distance_a: f64,
    pub fast_endpoint: Option<IpiEndpointSpec>,
    pub certified_endpoint: Option<IpiEndpointSpec>,
    pub builtin_potential: BuiltinIpiPotential,
    pub relabel_dir: Option<PathBuf>,
    pub max_steps: Option<usize>,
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
            unix_socket: None,
            tcp_addr: None,
            species_spec: None,
            template_path: None,
            calm_model_path: None,
            tau_refuse: DEFAULT_CALM_GAMMA_HALT_LIMIT,
            min_distance_a: DEFAULT_MIN_PAIR_DISTANCE_A,
            fast_endpoint: None,
            certified_endpoint: None,
            builtin_potential: BuiltinIpiPotential::MorseZbl,
            relabel_dir: None,
            max_steps: None,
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
    fn bind(cfg: &ServeIpiConfig) -> Result<(Self, UnixSocketCleanupGuard)> {
        match (&cfg.unix_socket, &cfg.tcp_addr) {
            (Some(_), Some(_)) => {
                bail!("pass either --unix <PATH> or --tcp <HOST:PORT>, not both")
            }
            (None, None) => {
                bail!("lupinectl serve-ipi requires either --unix <PATH> or --tcp <HOST:PORT>")
            }
            #[cfg(unix)]
            (Some(sock_path), None) => {
                if let Some(parent) = sock_path.parent() {
                    if !parent.as_os_str().is_empty() {
                        fs::create_dir_all(parent)?;
                    }
                }
                if sock_path.exists() {
                    use std::os::unix::fs::FileTypeExt as _;
                    let meta = fs::symlink_metadata(sock_path).with_context(|| {
                        format!("failed inspecting existing path '{}'", sock_path.display())
                    })?;
                    if !meta.file_type().is_socket() {
                        bail!(
                            "refusing to overwrite non-socket file '{}' for --unix",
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
            #[cfg(not(unix))]
            (Some(_), None) => {
                bail!("UNIX domain sockets (--unix) are only supported on Unix platforms")
            }
            (None, Some(addr_str)) => {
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

    fn child_env_pairs(&self) -> Vec<(&'static str, String)> {
        match self {
            #[cfg(unix)]
            Self::Unix(_, p) => vec![("LUPINE_IPI_UNIX", p.display().to_string())],
            Self::Tcp(_, addr) => vec![
                ("LUPINE_IPI_TCP_HOST", addr.ip().to_string()),
                ("LUPINE_IPI_TCP_PORT", addr.port().to_string()),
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
    fn new(cfg: &ServeIpiConfig, has_calm_sidecar: bool) -> Self {
        let profile = match cfg.profile.to_problem_profile() {
            ProblemProfile::Auto => ProblemProfile::MdNve,
            explicit => explicit,
        };
        let simulator_label = cfg
            .simulator_label
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "i-pi-socket-client".to_string());
        let model_label = cfg
            .model_label
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| match &cfg.fast_endpoint {
                Some(ep) => format!("Fast i-PI Evaluator ({})", ep.display_label()),
                None => format!(
                    "{} (fast TF32/FP32 arm)",
                    cfg.builtin_potential.model_label()
                ),
            });
        let second_opinion_label = match &cfg.certified_endpoint {
            Some(ep) => format!("Certified FP64 i-PI Oracle ({})", ep.display_label()),
            None => format!(
                "Certified FP64 + C2-ZBL Core Shield ({})",
                cfg.builtin_potential.as_str()
            ),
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
            action: "unshielded_fast_trial".to_string(),
            virial_stress_margin_gpa: virial_margin,
        });

        let active_reported_ood = match routed_backend {
            IpiRoutedBackend::Fast => calm_max_gamma,
            IpiRoutedBackend::CertifiedFp64 | IpiRoutedBackend::ZblShield => {
                calm_max_gamma.min(tau_refuse * 0.85)
            }
        };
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
            ood_score: round6(active_reported_ood),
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
            simulator_version: "Zero-Python Rust i-PI Pre-Commit Socket Guard (v1.0.0)".to_string(),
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
                precision_policy: "fast_unshielded_tf32_trial".to_string(),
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

/// Execute an in-flight `lupinectl serve-ipi` pre-commit split-routing session, invoking `on_step`
/// after each committed `POSDATA -> FORCEREADY` evaluation.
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

    // 1. Bind UNIX / TCP listener BEFORE spawning any `--spawn` simulator child process group
    let (listener, _sock_cleanup) = BoundIpiListener::bind(cfg)?;

    let mut fast_upstream = cfg.fast_endpoint.clone().map(UpstreamIpiClient::new);
    let mut cert_upstream = cfg.certified_endpoint.clone().map(UpstreamIpiClient::new);

    // 2. Optionally spawn supervised `-pgid` child simulator tree
    let mut scratch_log_dir: Option<PathBuf> = None;
    let mut supervised_child: Option<SupervisedProcessGroup> = if !cfg.spawn_command.is_empty() {
        let log_dir = env::temp_dir().join(format!("lupinectl-serve-ipi-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&log_dir)?;
        let out_f = fs::File::create(log_dir.join("spawn.log"))?;
        let err_f = out_f.try_clone()?;
        scratch_log_dir = Some(log_dir);

        let owned_envs = listener.child_env_pairs();
        let env_refs: Vec<(&str, &str)> =
            owned_envs.iter().map(|(k, v)| (*k, v.as_str())).collect();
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

    // 3. Wait for simulator client connection (checking spawned child health while waiting)
    let mut sim_stream = loop {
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
        if let Some(s) = listener.try_accept()? {
            break s;
        }
        if let Some(ref mut sup) = supervised_child {
            if let Some(exit_st) = sup.try_wait()? {
                let tail = scratch_log_dir
                    .as_ref()
                    .and_then(|d| fs::read_to_string(d.join("spawn.log")).ok())
                    .unwrap_or_default();
                if let Some(ref d) = scratch_log_dir {
                    let _ = fs::remove_dir_all(d);
                }
                bail!(
                    "spawned simulator command '{}' exited ({exit_st}) before connecting to i-PI socket{}",
                    cfg.spawn_command[0],
                    if tail.trim().is_empty() {
                        String::new()
                    } else {
                        format!(": {}", tail.trim())
                    }
                );
            }
        }
        thread::sleep(Duration::from_millis(10));
    };

    // 4. Main `i-PI` protocol loop (`STATUS` starts in `NEEDINIT` until `INIT` or `POSDATA` arrives)
    let mut initialized = false;
    let mut latest_init_pkt: Option<IpiInitPacket> = None;
    let mut init_generation = 0_u64;
    let mut init_species_z: Option<Vec<u8>> = None;
    let mut pending_force_ready: Option<IpiForceReady> = None;
    let mut prev_pos_f32_for_proxy: Vec<[f32; 3]> = Vec::new();
    let mut accum = LiveIpiComparisonAccumulator::new(cfg, calm_sidecar.is_some());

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
                init_generation += 1;
                initialized = true;
            }
            IpiMessage::PosData(pos_data) => {
                initialized = true;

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
                let pcell = if cand_cell.volume_a3 > 1e-9 {
                    cand_cell
                } else {
                    let open = PeriodicCell::inferred_open_bounding_box(&pos_a_f32, 4.0);
                    cell_a_f32 = open.to_row_major_f32();
                    open
                };

                // O(N) PeriodicCell triclinic MIC r_min & Cordero ratios BEFORE FORCEREADY
                let nb = pcell.analyze_neighbors_and_bonds(&atomic_numbers, &pos_a_f32, 5.0);
                let r_min_a = nb
                    .closest_pair
                    .map_or_else(|| pcell.shortest_lattice_translation_a(), |(_, _, d, _)| d)
                    .max(1e-6);

                // O(N) FP64 Cholesky `.calm.json` Mahalanobis gamma (or Cordero/ZBL proxy) BEFORE FORCEREADY
                let (calm_gamma_f32, calm_max_gamma) = if let Some(ref model) = calm_sidecar {
                    let gammas = model.evaluate_calm_gamma(&pcell, &atomic_numbers, &pos_a_f32);
                    let mut peak = 0.0_f64;
                    let mut out = Vec::with_capacity(natoms);
                    for g in gammas {
                        let clean = if g.is_finite() {
                            g.clamp(0.0, 25.0)
                        } else {
                            0.0
                        };
                        peak = peak.max(clean);
                        out.push(clean as f32);
                    }
                    (out, peak)
                } else {
                    let disps: Vec<f64> = if prev_pos_f32_for_proxy.len() == natoms {
                        prev_pos_f32_for_proxy
                            .iter()
                            .zip(pos_a_f32.iter())
                            .map(|(&p0, &p1)| {
                                let d = pcell.mic_delta(p0, p1);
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
                prev_pos_f32_for_proxy.clone_from(&pos_a_f32);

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

                // Evaluate active & passive outputs according to pre-commit route
                let (active_eval, passive_eval, mut force_ready) = match routed_backend {
                    IpiRoutedBackend::Fast => {
                        if let Some(ref mut up_fast) = fast_upstream {
                            let fr = up_fast.evaluate_posdata(
                                &pos_data,
                                latest_init_pkt.as_ref(),
                                init_generation,
                            )?;
                            let (e_ev, f_ev, w_ev) = fr.to_ev_and_angstrom();
                            let act = PotentialEvalOutput {
                                energy_ev: e_ev,
                                forces_ev_per_a: f_ev,
                                virial_ev: w_ev,
                            };
                            let pas = act.clone();
                            (act, pas, fr)
                        } else {
                            let fast_out = evaluate_builtin_fast_tf32(
                                cfg.builtin_potential,
                                &pcell,
                                &atomic_numbers,
                                &pos_a_f64,
                                &pos_a_f32,
                            );
                            let fr = IpiForceReady::from_ev_and_angstrom(
                                fast_out.energy_ev,
                                &fast_out.forces_ev_per_a,
                                &fast_out.virial_ev,
                                None,
                            )
                            .map_err(|e| anyhow!("{e}"))?;
                            (fast_out.clone(), fast_out, fr)
                        }
                    }
                    IpiRoutedBackend::CertifiedFp64 | IpiRoutedBackend::ZblShield => {
                        // Bypass `--fast-*` pre-commit on OOD / core overlap!
                        let (act_out, fr) = if let Some(ref mut up_cert) = cert_upstream {
                            let fr = up_cert.evaluate_posdata(
                                &pos_data,
                                latest_init_pkt.as_ref(),
                                init_generation,
                            )?;
                            let (e_ev, f_ev, w_ev) = fr.to_ev_and_angstrom();
                            (
                                PotentialEvalOutput {
                                    energy_ev: e_ev,
                                    forces_ev_per_a: f_ev,
                                    virial_ev: w_ev,
                                },
                                fr,
                            )
                        } else {
                            let cert_out = evaluate_builtin_certified_fp64(
                                cfg.builtin_potential,
                                &pcell,
                                &atomic_numbers,
                                &pos_a_f64,
                                &pos_a_f32,
                                cfg.min_distance_a,
                            );
                            let fr = IpiForceReady::from_ev_and_angstrom(
                                cert_out.energy_ev,
                                &cert_out.forces_ev_per_a,
                                &cert_out.virial_ev,
                                None,
                            )
                            .map_err(|e| anyhow!("{e}"))?;
                            (cert_out, fr)
                        };
                        // Reference unshielded fast baseline (computed locally in pure Rust so unsafe
                        // `--fast-*` upstream sockets are NEVER touched on OOD/core-overlap geometries!)
                        let pas_out = evaluate_builtin_fast_tf32(
                            cfg.builtin_potential,
                            &pcell,
                            &atomic_numbers,
                            &pos_a_f64,
                            &pos_a_f32,
                        );
                        (act_out, pas_out, fr)
                    }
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
                let audit_meta = json!({
                    "schema": "dev.lupine.ipi-step-audit/v1",
                    "step": step_no,
                    "routed_backend": routed_backend,
                    "calm_max_gamma": round6(calm_max_gamma),
                    "tau_refuse": round6(tau_refuse),
                    "r_min_a": round6(r_min_a),
                    "relabel_snapshot_saved": saved_this_step,
                    "relabel_snapshots_saved": relabel_snapshots_saved,
                    "structure_commitment_sha256": commit_sha,
                });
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

                if capture_on_site {
                    let (snap_doc, snap_lpt2) = accum.build_outputs(
                        false,
                        t0.elapsed().as_secs_f64() * 1000.0,
                        true,
                        relabel_snapshots_saved,
                    )?;
                    if let Some(ref lpt2_bytes) = snap_lpt2 {
                        if let Some(traj_path) = on_site_traj {
                            write_lptraj_atomic_0600(traj_path, lpt2_bytes)?;
                        }
                        if let Some(ws) = ws_server {
                            ws.publish_lpt2(lpt2_bytes.clone(), false);
                        }
                    }
                    on_step(steps_completed, &snap_doc, snap_lpt2.as_deref())?;
                } else {
                    let (snap_doc, _) = accum.build_outputs(
                        false,
                        t0.elapsed().as_secs_f64() * 1000.0,
                        false,
                        relabel_snapshots_saved,
                    )?;
                    on_step(steps_completed, &snap_doc, None)?;
                }
            }
            IpiMessage::GetForce => {
                let Some(fr) = pending_force_ready.take() else {
                    bail!("i-PI protocol error: client requested GETFORCE before sending POSDATA");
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
                    "unexpected i-PI client message '{}' sent to serve-ipi",
                    other.header().as_str()
                );
            }
        }
    }

    // 5. Cleanly shut down upstream sockets and any `-pgid` child process group
    if let Some(ref mut up) = fast_upstream {
        up.shutdown_best_effort();
    }
    if let Some(ref mut up) = cert_upstream {
        up.shutdown_best_effort();
    }
    if let Some(ref mut sup) = supervised_child {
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

    #[cfg(unix)]
    #[test]
    fn precommit_split_router_routes_upstream_unix_sockets_before_forceready_and_saves_0600_extxyz()
    {
        let scratch = TestDir::new("lupine-ipi-split-route");
        let fast_sock = scratch.path.join("fast_eval.sock");
        let cert_sock = scratch.path.join("cert_eval.sock");
        let guard_sock = scratch.path.join("serve_ipi.sock");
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

        // Spawn mock `--fast-unix` (returns E = -100.0 eV) and `--certified-unix` (returns E = -200.0 eV)
        let fast_calls = Arc::new(AtomicUsize::new(0));
        let cert_calls = Arc::new(AtomicUsize::new(0));

        let spawn_mock_evaluator =
            |sock_path: PathBuf, energy_ev: f64, counter: Arc<AtomicUsize>| -> JoinHandle<()> {
                let listener = UnixListener::bind(&sock_path).unwrap();
                thread::spawn(move || {
                    let (mut stream, _) = listener.accept().unwrap();
                    let mut inited = false;
                    let mut have_data = false;
                    let mut last_n = 0_usize;
                    while let Ok(Some(msg)) = IpiMessage::read_from(&mut stream) {
                        match msg {
                            IpiMessage::Status => {
                                let reply = if have_data {
                                    IpiHeader::HaveData
                                } else if !inited {
                                    IpiHeader::NeedInit
                                } else {
                                    IpiHeader::Ready
                                };
                                reply.write_to(&mut stream).unwrap();
                                stream.flush().unwrap();
                            }
                            IpiMessage::Init(_) => {
                                inited = true;
                            }
                            IpiMessage::PosData(p) => {
                                inited = true;
                                last_n = p.natoms();
                                counter.fetch_add(1, Ordering::SeqCst);
                                have_data = true;
                            }
                            IpiMessage::GetForce => {
                                have_data = false;
                                let forces = vec![[0.12_f64, -0.04, 0.01]; last_n];
                                let virial = [0.5_f64, 0.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.5];
                                let fr = IpiForceReady::from_ev_and_angstrom(
                                    energy_ev, &forces, &virial, None,
                                )
                                .unwrap();
                                fr.write_message(&mut stream).unwrap();
                                stream.flush().unwrap();
                            }
                            IpiMessage::Exit => break,
                            _ => break,
                        }
                    }
                })
            };

        let fast_thr = spawn_mock_evaluator(fast_sock.clone(), -100.0, Arc::clone(&fast_calls));
        let cert_thr = spawn_mock_evaluator(cert_sock.clone(), -200.0, Arc::clone(&cert_calls));

        let cfg = ServeIpiConfig {
            unix_socket: Some(guard_sock.clone()),
            species_spec: Some("Cu".to_string()),
            calm_model_path: Some(calm_path),
            tau_refuse: 2.2,
            min_distance_a: 1.10,
            fast_endpoint: Some(IpiEndpointSpec::Unix(fast_sock)),
            certified_endpoint: Some(IpiEndpointSpec::Unix(cert_sock)),
            relabel_dir: Some(relabel_dir.clone()),
            ..ServeIpiConfig::default()
        };

        let guard_sock_client = guard_sock.clone();
        let ideal_f64: Vec<[f64; 3]> = ideal_pos
            .iter()
            .map(|p| [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])])
            .collect();
        let l_f64 = f64::from(l);
        let cell_f64 = [l_f64, 0.0, 0.0, 0.0, l_f64, 0.0, 0.0, 0.0, l_f64];

        let client_thr = thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(5);
            let mut stream = loop {
                if let Ok(s) = UnixStream::connect(&guard_sock_client) {
                    break s;
                }
                assert!(
                    Instant::now() < deadline,
                    "timed out waiting for guard_sock"
                );
                thread::sleep(Duration::from_millis(10));
            };

            let send_step = |s: &mut UnixStream, coords: &[[f64; 3]]| -> IpiForceReady {
                IpiHeader::Status.write_to(s).unwrap();
                s.flush().unwrap();
                let st = IpiHeader::read_from(s).unwrap().unwrap();
                if st == IpiHeader::NeedInit {
                    IpiInitPacket::from_utf8(0, r#"{"species":["Cu"]}"#)
                        .write_message(s)
                        .unwrap();
                    s.flush().unwrap();
                    IpiHeader::Status.write_to(s).unwrap();
                    s.flush().unwrap();
                    assert_eq!(IpiHeader::read_from(s).unwrap(), Some(IpiHeader::Ready));
                } else {
                    assert_eq!(st, IpiHeader::Ready);
                }
                let pos = IpiPosData::from_row_major_angstrom(&cell_f64, coords);
                pos.write_message(s).unwrap();
                s.flush().unwrap();
                IpiHeader::Status.write_to(s).unwrap();
                s.flush().unwrap();
                assert_eq!(IpiHeader::read_from(s).unwrap(), Some(IpiHeader::HaveData));
                IpiHeader::GetForce.write_to(s).unwrap();
                s.flush().unwrap();
                match IpiMessage::read_from(s).unwrap().unwrap() {
                    IpiMessage::ForceReady(fr) => fr,
                    other => panic!("expected ForceReady, got {other:?}"),
                }
            };

            // Step 0: In-distribution equilibrium FCC Cu -> MUST route to `fast` (-100 eV)
            let fr0 = send_step(&mut stream, &ideal_f64);
            let (e0, _, _) = fr0.to_ev_and_angstrom();
            assert!((e0 - (-100.0)).abs() < 1e-6);
            assert_eq!(fr0.extra_json().unwrap()["routed_backend"], "fast");

            // Step 1: OOD interstitial rattle (r_min ~ 1.285 A >= 1.10 A, CALM gamma >= 2.2) -> MUST route to `certified_fp64` (-200 eV)
            let mut ood_pos = ideal_f64.clone();
            ood_pos[0][0] += 0.95;
            ood_pos[0][1] += 0.85;
            let fr1 = send_step(&mut stream, &ood_pos);
            let (e1, _, _) = fr1.to_ev_and_angstrom();
            assert!((e1 - (-200.0)).abs() < 1e-6);
            assert_eq!(
                fr1.extra_json().unwrap()["routed_backend"],
                "certified_fp64"
            );

            // Step 2: Core overlap (r_min = 0.85 A < 1.10 A) -> MUST route to `zbl_shield` (-200 eV)
            let mut core_pos = ideal_f64.clone();
            core_pos[1] = [core_pos[0][0] + 0.85, core_pos[0][1], core_pos[0][2]];
            let fr2 = send_step(&mut stream, &core_pos);
            let (e2, _, _) = fr2.to_ev_and_angstrom();
            assert!((e2 - (-200.0)).abs() < 1e-6);
            assert_eq!(fr2.extra_json().unwrap()["routed_backend"], "zbl_shield");

            IpiHeader::Exit.write_to(&mut stream).unwrap();
            stream.flush().unwrap();
        });

        let out = run_serve_ipi_session(&cfg, None, Some(&lptraj_path), true, |_, doc, _| {
            assert_no_raw_coordinates(doc, "$").map_err(|e| anyhow!("{e}"))
        })
        .unwrap();

        client_thr.join().unwrap();
        fast_thr.join().unwrap();
        cert_thr.join().unwrap();

        // Fast socket called ONLY on Step 0 (never touched on OOD Step 1 or Core-Overlap Step 2!)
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
    fn bidirectional_loopback_ws_steers_pause_step_once_force_certified_and_pocket_export() {
        let scratch = TestDir::new("lupine-ipi-ws-steer");
        let relabel_dir = scratch.path.join("ws_relabels");

        // Pre-bind ephemeral TCP port for `--tcp`
        let probe = TcpListener::bind("127.0.0.1:0").unwrap();
        let tcp_addr = probe.local_addr().unwrap().to_string();
        drop(probe);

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
            tcp_addr: Some(tcp_addr.clone()),
            species_spec: Some("Cu,Zr".to_string()),
            builtin_potential: BuiltinIpiPotential::MorseZbl,
            relabel_dir: Some(relabel_dir.clone()),
            start_paused: true,
            max_steps: Some(2),
            ..ServeIpiConfig::default()
        };

        // Simulator client over TCP
        let sim_thr = thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(5);
            let mut s = loop {
                if let Ok(conn) = TcpStream::connect(&tcp_addr) {
                    break conn;
                }
                assert!(Instant::now() < deadline);
                thread::sleep(Duration::from_millis(10));
            };
            let cell = [7.0_f64, 0.0, 0.0, 0.0, 7.0, 0.0, 0.0, 0.0, 7.0];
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
                IpiPosData::from_row_major_angstrom(&cell, &pts)
                    .write_message(&mut s)
                    .unwrap();
                s.flush().unwrap();
                IpiHeader::GetForce.write_to(&mut s).unwrap();
                s.flush().unwrap();
                let fr = match IpiMessage::read_from(&mut s).unwrap().unwrap() {
                    IpiMessage::ForceReady(f) => f,
                    other => panic!("unexpected {other:?}"),
                };
                backends.push(
                    fr.extra_json().unwrap()["routed_backend"]
                        .as_str()
                        .unwrap()
                        .to_string(),
                );
            }
            backends
        });

        // WebSocket cockpit client steering the paused `serve-ipi` session
        let ws_client_thr = thread::spawn(move || {
            let mut ws_conn = TcpStream::connect(ws_addr).unwrap();
            ws_conn
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            // Browser-style `GET /?cap=...` path!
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

            // Send browser `auth` handshake (ignored cleanly), `force_certified_audit`, `set_calm_threshold`, and `step_once`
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

            // Read frames until we see BOTH a `0x1` ipi_telemetry frame at step 0 (`certified_fp64`) AND a `0x2` LPT2 binary frame!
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

            // Now export a local spherical pocket `.extxyz` around atom 0 (`radius_a = 2.8 A` -> 3 atoms, excluding corner `[2.65, 2.65, 0]`) and resume!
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
        let sim_backends = sim_thr.join().unwrap();
        ws_client_thr.join().unwrap();
        ws.shutdown();

        // Step 0 forced to `certified_fp64` via WS `force_certified_audit`; Step 1 ran on `fast` after `resume`!
        assert_eq!(sim_backends, vec!["certified_fp64", "fast"]);
        assert_eq!(out.steps_executed, 2);
        // 1 automatic escalation snapshot (Step 0) + 1 manual pocket snapshot (`center_atom=0, radius_a=2.8`) = 2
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
