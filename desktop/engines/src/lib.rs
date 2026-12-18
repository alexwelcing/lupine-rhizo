//! CPU-only engine adapters for a fixed, reproducible Lennard-Jones dimer experiment.
use serde::{Deserialize, Serialize};
#[cfg(not(target_arch = "wasm32"))]
use std::{fs, path::Path, sync::atomic::Ordering, time::Instant};
use std::{path::PathBuf, sync::atomic::AtomicBool};

mod checks;
#[cfg(not(target_arch = "wasm32"))]
mod process;

const PYTHON: &str = include_str!("../inputs/dimer.py");
const LAMMPS: &str = include_str!("../inputs/dimer.in");

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Engine {
    #[default]
    Lammps,
    PyTorch,
}

/// Absolute paths to local, trusted installations. None discovers executables on PATH.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub engine: Engine,
    pub executable: Option<PathBuf>,
    pub tensorlean: Option<PathBuf>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Probe {
    pub ready: bool,
    pub executable: Option<PathBuf>,
    pub version: String,
    pub detail: String,
    pub tensorlean: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Status {
    Completed,
    Failed,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    pub step: u32,
    pub time: f64,
    pub separation: f64,
    pub potential: f64,
    pub kinetic: f64,
    pub total: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    pub fraction: f32,
    pub stage: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Precision {
    pub pairs: u32,
    pub early_failures: u32,
    pub late_failures: u32,
    pub early_max_mev: f64,
    pub late_max_mev: f64,
    pub exact_subtractions: u32,
    pub control_mev: f64,
    pub input_sha256: String,
    pub output_sha256: String,
    pub tensorlean_manifest_sha256: String,
    pub lean_target_sha256: String,
    pub lean_log_sha256: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Receipt {
    #[serde(default)]
    pub precision: Option<Precision>,
    pub engine: Engine,
    pub probe: Probe,
    pub status: Status,
    pub detail: String,
    pub samples: Vec<Sample>,
    pub elapsed_ms: u64,
    /// SHA-256 of the intended, LF-normalized simulation input file.
    pub recipe_sha256: String,
}

pub const STEPS: u32 = 400;
pub const DT: f64 = 0.005;
pub const STRIDE: u32 = 5;

#[cfg(not(target_arch = "wasm32"))]
fn prepare(engine: Engine, dir: &Path) -> Result<(), String> {
    let write = |name: &str, text: &str| {
        fs::write(dir.join(name), text.replace("\r\n", "\n"))
            .map_err(|e| format!("Could not prepare temporary input. {e}"))
    };
    match engine {
        Engine::Lammps => write("dimer.in", LAMMPS),
        Engine::PyTorch => {
            write("dimer.py", PYTHON)?;
            write("halides.csv", checks::HALIDES)
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy, PartialEq, Eq)]
enum Task {
    Probe,
    Simulate,
}

#[cfg(not(target_arch = "wasm32"))]
fn version(engine: Engine, log: &str, task: Task) -> Result<String, String> {
    match engine {
        Engine::Lammps => {
            let banner = log
                .lines()
                .map(str::trim)
                .find_map(|line| match task {
                    Task::Probe => line.strip_prefix(
                        "Large-scale Atomic/Molecular Massively Parallel Simulator - ",
                    ),
                    Task::Simulate => line.strip_prefix("LAMMPS (")?.strip_suffix(')'),
                })
                .filter(|s| !s.is_empty() && s.len() <= 80 && !s.chars().any(char::is_control))
                .ok_or("The selected program did not report a LAMMPS version.")?;
            if task == Task::Probe
                && !["atomic", "lj/cut", "nve"]
                    .iter()
                    .all(|&name| log.split_whitespace().any(|s| s == name))
            {
                return Err("LAMMPS needs atomic, lj/cut and nve support.".into());
            }
            Ok(format!("LAMMPS {banner}"))
        }
        Engine::PyTorch => {
            let banner = log
                .lines()
                .find_map(|s| s.strip_prefix("LUPINE_TORCH "))
                .ok_or("Choose a Python 3 environment containing PyTorch.")?;
            let mut parts = banner.split_whitespace();
            match (parts.next(), parts.next(), parts.next()) {
                (Some(torch), Some(py), None) if py.starts_with("3.") && banner.len() <= 80 => {
                    Ok(format!("PyTorch {torch} · Python {py}"))
                }
                _ => Err("Unexpected Python or PyTorch version.".into()),
            }
        }
    }
}

// Probe and run are separate user actions. A run reports the version from the
// same process as the measurements, so it needs only one Python import.
#[cfg(not(target_arch = "wasm32"))]
fn execute(
    config: &Config,
    cancel: &AtomicBool,
    result: &mut Probe,
    task: Task,
    launch: impl FnOnce(),
) -> Result<String, String> {
    process::check_cancel(cancel)?;
    result.executable = config.executable.clone();
    if config.engine == Engine::PyTorch {
        match checks::evidence(config.tensorlean.as_deref()) {
            Ok(text) => result.tensorlean = text,
            Err(e) => {
                result.tensorlean = e.clone();
                return Err(e);
            }
        }
    }
    let program = process::resolve(config)?;
    result.executable = Some(program.clone());
    let mut scratch = tempfile::Builder::new();
    scratch.prefix("lupine-");
    #[cfg(unix)]
    {
        // The interpreter will execute our temporary input. An ordinary
        // directory under a permissive umask could allow a second user to edit it.
        use std::os::unix::fs::PermissionsExt;
        scratch.permissions(fs::Permissions::from_mode(0o700));
    }
    let dir = scratch
        .tempdir()
        .map_err(|e| format!("Could not create a private work directory. {e}"))?;
    prepare(config.engine, dir.path())?;
    let args: &[&str] = match (config.engine, task) {
        (Engine::Lammps, Task::Probe) => &["-help"],
        (Engine::Lammps, Task::Simulate) => &["-log", "none", "-echo", "none", "-in", "dimer.in"],
        (Engine::PyTorch, Task::Probe) => &["-I", "-B", "-u", "dimer.py", "probe"],
        (Engine::PyTorch, Task::Simulate) => &["-I", "-B", "-u", "dimer.py", "run"],
    };
    launch();
    let output = process::invoke(&program, dir.path(), args, cancel)?;
    result.version = version(config.engine, &output, task)?;
    result.detail = match config.engine {
        Engine::Lammps => "Lennard-Jones and NVE support detected.",
        Engine::PyTorch => "CPU double-precision gradient check passed.",
    }
    .into();
    result.ready = true;
    Ok(output)
}

/// Check trusted local tools on a worker thread. Never installs dependencies.
pub fn probe(config: &Config) -> Probe {
    probe_with_cancel(config, &AtomicBool::new(false))
}

/// Same check with cancellation, for use when the window or task closes.
#[cfg(not(target_arch = "wasm32"))]
pub fn probe_with_cancel(config: &Config, cancel: &AtomicBool) -> Probe {
    let mut info = Probe::default();
    if let Err(e) = execute(config, cancel, &mut info, Task::Probe, || {}) {
        info.detail = e;
    }
    info
}

/// WebAssembly cloud host: local child-process engines are replaced by the Cloud GPU Lab.
#[cfg(target_arch = "wasm32")]
pub fn probe_with_cancel(_config: &Config, _cancel: &AtomicBool) -> Probe {
    Probe {
        ready: false,
        executable: None,
        version: String::new(),
        detail: "Cloudflare WebAssembly host runs sandboxed without local CLI executables; dispatch datacenter GPU runs on Run recovery.".into(),
        tensorlean: checks::evidence(None).unwrap_or_default(),
    }
}

/// Run a fixed CPU experiment on a worker thread. A failed or cancelled run
/// has no usable samples, and never silently substitutes the offline capture.
#[cfg(not(target_arch = "wasm32"))]
pub fn run(config: &Config, cancel: &AtomicBool, mut progress: impl FnMut(Progress)) -> Receipt {
    let start = Instant::now();
    let mut info = Probe::default();
    let mut report = |fraction, stage: &str| {
        progress(Progress {
            fraction,
            stage: stage.into(),
        })
    };
    let outcome: Result<_, String> = (|| {
        report(0.05, "Checking the environment");
        let output = execute(config, cancel, &mut info, Task::Simulate, || {
            report(
                0.35,
                match config.engine {
                    Engine::Lammps => "Integrating the dimer",
                    Engine::PyTorch => "Replaying energies and integrating the dimer",
                },
            );
        })
        .inspect_err(|e| info.detail = e.clone())?;
        report(0.85, "Checking the trajectory");
        process::check_cancel(cancel)?;
        let samples = checks::trajectory(&output)?;
        let precision = if config.engine == Engine::PyTorch {
            report(0.95, "Checking energy differences");
            Some(checks::precision(&output)?)
        } else {
            None
        };
        process::check_cancel(cancel)?;
        Ok((samples, precision))
    })();
    let (status, detail, samples, precision) = match outcome {
        Ok((samples, precision)) => {
            report(1.0, "Checks complete");
            let detail = match config.engine {
                Engine::Lammps => "Dimer trajectory passed the energy and motion checks.",
                Engine::PyTorch => {
                    "Dimer and energy readout matched. TensorLean evidence is recorded."
                }
            };
            (Status::Completed, detail.to_owned(), samples, precision)
        }
        Err(_) if cancel.load(Ordering::Acquire) => {
            (Status::Cancelled, "Cancelled.".into(), vec![], None)
        }
        Err(e) => (Status::Failed, e, vec![], None),
    };
    Receipt {
        engine: config.engine,
        probe: info,
        status,
        detail,
        samples,
        precision,
        elapsed_ms: start.elapsed().as_millis() as u64,
        recipe_sha256: checks::sha(
            match config.engine {
                Engine::Lammps => LAMMPS,
                Engine::PyTorch => PYTHON,
            }
            .replace("\r\n", "\n")
            .as_bytes(),
        ),
    }
}

#[cfg(target_arch = "wasm32")]
pub fn run(config: &Config, _cancel: &AtomicBool, _progress: impl FnMut(Progress)) -> Receipt {
    Receipt {
        engine: config.engine,
        probe: probe(config),
        status: Status::Failed,
        detail: "Use Cloud GPU dispatch on Run recovery when running in Cloudflare WebAssembly."
            .into(),
        samples: Vec::new(),
        precision: None,
        elapsed_ms: 0,
        recipe_sha256: checks::sha(
            match config.engine {
                Engine::Lammps => LAMMPS,
                Engine::PyTorch => PYTHON,
            }
            .replace("\r\n", "\n")
            .as_bytes(),
        ),
    }
}

/// Previously captured output from LAMMPS 10 Dec 2025, in reduced LJ units.
pub fn sample() -> Vec<Sample> {
    checks::sample()
}

/// Binary `LPT1` on-site trajectory format constants (little-endian, 4-byte aligned).
pub const LPT1_MAGIC: [u8; 4] = *b"LPT1";
pub const LPT1_VERSION: u16 = 1;
pub const LPT1_FLAG_HAS_T4_VECTORS: u16 = 0x0001;
pub const LPT1_FLAG_HAS_CALM_GAMMA: u16 = 0x0002;
pub const LPT1_FLAG_HAS_DEFORMING_CELL: u16 = 0x0004;

#[inline]
const fn pad4(n: usize) -> usize {
    (n + 3) & !3
}

const PERIODIC_TABLE_Z1_TO_92: [(&str, f64); 92] = [
    ("H", 1.008),
    ("He", 4.0026),
    ("Li", 6.94),
    ("Be", 9.0122),
    ("B", 10.81),
    ("C", 12.011),
    ("N", 14.007),
    ("O", 15.999),
    ("F", 18.998),
    ("Ne", 20.180),
    ("Na", 22.990),
    ("Mg", 24.305),
    ("Al", 26.982),
    ("Si", 28.085),
    ("P", 30.974),
    ("S", 32.06),
    ("Cl", 35.45),
    ("Ar", 39.948),
    ("K", 39.098),
    ("Ca", 40.078),
    ("Sc", 44.956),
    ("Ti", 47.867),
    ("V", 50.942),
    ("Cr", 51.996),
    ("Mn", 54.938),
    ("Fe", 55.845),
    ("Co", 58.933),
    ("Ni", 58.693),
    ("Cu", 63.546),
    ("Zn", 65.38),
    ("Ga", 69.723),
    ("Ge", 72.630),
    ("As", 74.922),
    ("Se", 78.971),
    ("Br", 79.904),
    ("Kr", 83.798),
    ("Rb", 85.468),
    ("Sr", 87.62),
    ("Y", 88.906),
    ("Zr", 91.224),
    ("Nb", 92.906),
    ("Mo", 95.95),
    ("Tc", 98.0),
    ("Ru", 101.07),
    ("Rh", 102.91),
    ("Pd", 106.42),
    ("Ag", 107.87),
    ("Cd", 112.41),
    ("In", 114.82),
    ("Sn", 118.71),
    ("Sb", 121.76),
    ("Te", 127.60),
    ("I", 126.90),
    ("Xe", 131.29),
    ("Cs", 132.91),
    ("Ba", 137.33),
    ("La", 138.91),
    ("Ce", 140.12),
    ("Pr", 140.91),
    ("Nd", 144.24),
    ("Pm", 145.0),
    ("Sm", 150.36),
    ("Eu", 151.96),
    ("Gd", 157.25),
    ("Tb", 158.93),
    ("Dy", 162.50),
    ("Ho", 164.93),
    ("Er", 167.26),
    ("Tm", 168.93),
    ("Yb", 173.05),
    ("Lu", 174.97),
    ("Hf", 178.49),
    ("Ta", 180.95),
    ("W", 183.84),
    ("Re", 186.21),
    ("Os", 190.23),
    ("Ir", 192.22),
    ("Pt", 195.08),
    ("Au", 196.97),
    ("Hg", 200.59),
    ("Tl", 204.38),
    ("Pb", 207.2),
    ("Bi", 208.98),
    ("Po", 209.0),
    ("At", 210.0),
    ("Rn", 222.0),
    ("Fr", 223.0),
    ("Ra", 226.0),
    ("Ac", 227.0),
    ("Th", 232.04),
    ("Pa", 231.04),
    ("U", 238.03),
];

fn symbol_to_atomic_number(sym: &str) -> Option<u8> {
    PERIODIC_TABLE_Z1_TO_92
        .iter()
        .position(|&(s, _)| s == sym)
        .map(|idx| (idx + 1) as u8)
}

fn mass_to_atomic_number(mass_amu: f64, is_lj_units: bool) -> Option<u8> {
    if is_lj_units && (mass_amu - 1.0).abs() < 1e-3 {
        return Some(18);
    }
    let mut best: Option<(u8, f64)> = None;
    for (idx, &(_, ref_m)) in PERIODIC_TABLE_Z1_TO_92.iter().enumerate() {
        let diff = (mass_amu - ref_m).abs();
        if diff <= 1.25 && best.is_none_or(|(_, b)| diff < b) {
            best = Some(((idx + 1) as u8, diff));
        }
    }
    best.map(|(z, _)| z)
}

/// Infer 1-based LAMMPS atom `type -> atomic_number (Z)` mappings from `pair_coeff` element lists and `mass` lines.
pub fn infer_lammps_atomic_numbers(script_text: &str) -> std::collections::BTreeMap<u32, u8> {
    let mut map = std::collections::BTreeMap::new();
    let is_lj = script_text.lines().any(|l| {
        let t = l.trim();
        !t.starts_with('#') && t.starts_with("units ") && t.split_whitespace().nth(1) == Some("lj")
    });

    for line in script_text.lines() {
        let trimmed = line.split('#').next().unwrap_or("").trim();
        if trimmed.is_empty() {
            continue;
        }
        let toks: Vec<&str> = trimmed.split_whitespace().collect();
        if toks.len() >= 3 && toks[0] == "mass" {
            if let (Ok(ty), Ok(m)) = (toks[1].parse::<u32>(), toks[2].parse::<f64>()) {
                if let Some(z) = mass_to_atomic_number(m, is_lj) {
                    map.entry(ty).or_insert(z);
                }
            }
        } else if toks.len() >= 5 && toks[0] == "pair_coeff" && toks[1] == "*" && toks[2] == "*" {
            let elems: Vec<Option<u8>> = toks[4..]
                .iter()
                .map(|&t| {
                    if t == "NULL" {
                        Some(0)
                    } else {
                        symbol_to_atomic_number(t)
                    }
                })
                .collect();
            if !elems.is_empty() && elems.iter().all(Option::is_some) {
                for (i, z_opt) in elems.into_iter().enumerate() {
                    if let Some(z) = z_opt.filter(|&z| z > 0) {
                        map.insert((i + 1) as u32, z);
                    }
                }
            }
        }
    }
    map
}

fn decode_hex_prefix<const N: usize>(hex: &str) -> [u8; N] {
    let mut out = [0_u8; N];
    let bytes = hex.trim().as_bytes();
    for (i, slot) in out.iter_mut().enumerate() {
        let hi_idx = i * 2;
        if hi_idx + 1 >= bytes.len() {
            break;
        }
        let nibble = |b: u8| -> Option<u8> {
            match b {
                b'0'..=b'9' => Some(b - b'0'),
                b'a'..=b'f' => Some(b - b'a' + 10),
                b'A'..=b'F' => Some(b - b'A' + 10),
                _ => None,
            }
        };
        if let (Some(hi), Some(lo)) = (nibble(bytes[hi_idx]), nibble(bytes[hi_idx + 1])) {
            *slot = (hi << 4) | lo;
        } else {
            break;
        }
    }
    out
}

/// Captured step commitment and minimum pair distance from a sandboxed LAMMPS run.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LammpsFrameCommitment {
    pub step: usize,
    pub commitment_sha256: String,
    pub r_min_a: f64,
}

/// In-memory on-site atomic geometry captured inside the 0700 LAMMPS sandbox before
/// `lupine_commit.dump` is unlinked. Never serialized into cloud JSON receipts.
#[derive(Clone, Debug, PartialEq)]
pub struct LammpsOnSiteFrame {
    pub step: usize,
    pub commitment_sha256: String,
    pub cell: [f32; 9],
    pub atomic_numbers: Vec<u8>,
    pub positions: Vec<[f32; 3]>,
    pub f_t4_max_ev_a: f32,
    pub t4_force_vectors: Option<Vec<[f32; 3]>>,
    pub calm_gamma: Option<Vec<f32>>,
}

/// Result of running an instrumented LAMMPS input script inside a private 0700 workspace.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LammpsInstrumentedOutput {
    pub version: String,
    pub atom_count: usize,
    pub stdout: String,
    pub commitments: Vec<LammpsFrameCommitment>,
    pub elapsed_ms: u64,
    #[serde(skip, default)]
    pub on_site_frames: Vec<LammpsOnSiteFrame>,
}

/// Encode passive and/or active in-memory `LammpsOnSiteFrame` sequences into a 4-byte-aligned
/// little-endian `LPT1` binary buffer.
pub fn encode_on_site_frames_lpt1(
    passive_frames: &[LammpsOnSiteFrame],
    active_frames: &[LammpsOnSiteFrame],
    init_sha256: &str,
    pbc_mask: u16,
) -> Option<Vec<u8>> {
    let anchor = passive_frames.first().or_else(|| active_frames.first())?;
    let n_atoms = anchor.positions.len();
    if n_atoms == 0
        || n_atoms > u16::MAX as usize
        || passive_frames.len() > u16::MAX as usize
        || active_frames.len() > u16::MAX as usize
    {
        return None;
    }
    if passive_frames
        .iter()
        .chain(active_frames.iter())
        .any(|f| f.positions.len() != n_atoms)
    {
        return None;
    }

    let cell0 = anchor.cell;
    let pos0 = &anchor.positions;
    let mut flags: u16 = 0;
    let mut max_abs_disp: f64 = 0.0;

    for frame in passive_frames.iter().chain(active_frames.iter()) {
        if frame
            .t4_force_vectors
            .as_ref()
            .is_some_and(|v| v.len() == n_atoms)
        {
            flags |= LPT1_FLAG_HAS_T4_VECTORS;
        }
        if frame.calm_gamma.as_ref().is_some_and(|g| !g.is_empty()) {
            flags |= LPT1_FLAG_HAS_CALM_GAMMA;
        }
        if frame
            .cell
            .iter()
            .zip(cell0.iter())
            .any(|(a, b)| (a - b).abs() > 1e-5)
        {
            flags |= LPT1_FLAG_HAS_DEFORMING_CELL;
        }
        for (p, p0) in frame.positions.iter().zip(pos0.iter()) {
            for axis in 0..3 {
                let d = ((p[axis] as f64) - (p0[axis] as f64)).abs();
                if d > max_abs_disp {
                    max_abs_disp = d;
                }
            }
        }
    }

    let pos_scale_a = ((max_abs_disp / 32000.0).max(1e-6)) as f32;
    let scale_f64 = (pos_scale_a as f64).max(1e-12);
    let init_prefix12 = decode_hex_prefix::<12>(init_sha256);

    let total_frames = passive_frames.len() + active_frames.len();
    let per_frame_est =
        16 + if (flags & LPT1_FLAG_HAS_DEFORMING_CELL) != 0 {
            36
        } else {
            0
        } + pad4(6 * n_atoms)
            + if (flags & LPT1_FLAG_HAS_T4_VECTORS) != 0 {
                pad4(3 * n_atoms)
            } else {
                0
            }
            + if (flags & LPT1_FLAG_HAS_CALM_GAMMA) != 0 {
                pad4(n_atoms)
            } else {
                0
            };
    let mut buf =
        Vec::with_capacity(32 + pad4(n_atoms) + 36 + 12 * n_atoms + total_frames * per_frame_est);

    // 1. Header (32 B)
    buf.extend_from_slice(&LPT1_MAGIC);
    buf.extend_from_slice(&LPT1_VERSION.to_le_bytes());
    buf.extend_from_slice(&flags.to_le_bytes());
    buf.extend_from_slice(&(n_atoms as u16).to_le_bytes());
    buf.extend_from_slice(&(passive_frames.len() as u16).to_le_bytes());
    buf.extend_from_slice(&(active_frames.len() as u16).to_le_bytes());
    buf.extend_from_slice(&pbc_mask.to_le_bytes());
    buf.extend_from_slice(&pos_scale_a.to_le_bytes());
    buf.extend_from_slice(&init_prefix12);
    debug_assert_eq!(buf.len(), 32);

    // 2. Anchor Block
    for i in 0..n_atoms {
        let z = anchor.atomic_numbers.get(i).copied().unwrap_or(1);
        buf.push(z);
    }
    buf.resize(buf.len() + (pad4(n_atoms) - n_atoms), 0);
    for &c in &cell0 {
        buf.extend_from_slice(&c.to_le_bytes());
    }
    for p in pos0 {
        buf.extend_from_slice(&p[0].to_le_bytes());
        buf.extend_from_slice(&p[1].to_le_bytes());
        buf.extend_from_slice(&p[2].to_le_bytes());
    }

    // 3. Keyframes (passive, then active)
    for frame in passive_frames.iter().chain(active_frames.iter()) {
        let step_u16 = frame.step.min(u16::MAX as usize) as u16;
        let mut f_t4_max = frame.f_t4_max_ev_a.max(0.0);
        if let Some(vecs) = &frame.t4_force_vectors {
            for v in vecs.iter().take(n_atoms) {
                let mag = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
                if mag > f_t4_max {
                    f_t4_max = mag;
                }
            }
        }
        let sha_prefix8 = decode_hex_prefix::<8>(&frame.commitment_sha256);
        buf.extend_from_slice(&step_u16.to_le_bytes());
        buf.extend_from_slice(&0_u16.to_le_bytes());
        buf.extend_from_slice(&f_t4_max.to_le_bytes());
        buf.extend_from_slice(&sha_prefix8);

        if (flags & LPT1_FLAG_HAS_DEFORMING_CELL) != 0 {
            for &c in &frame.cell {
                buf.extend_from_slice(&c.to_le_bytes());
            }
        }

        let disp_bytes_raw = 6 * n_atoms;
        for (p, p0) in frame.positions.iter().zip(pos0.iter()) {
            for axis in 0..3 {
                let d = ((p[axis] as f64) - (p0[axis] as f64)) / scale_f64;
                let q = d.round().clamp(-32767.0, 32767.0) as i16;
                buf.extend_from_slice(&q.to_le_bytes());
            }
        }
        buf.resize(buf.len() + (pad4(disp_bytes_raw) - disp_bytes_raw), 0);

        if (flags & LPT1_FLAG_HAS_T4_VECTORS) != 0 {
            let t4_raw = 3 * n_atoms;
            if let Some(vecs) = frame
                .t4_force_vectors
                .as_ref()
                .filter(|v| v.len() == n_atoms && f_t4_max > 1e-12)
            {
                for v in vecs {
                    for &comp in v {
                        let q = ((comp / f_t4_max) * 127.0).round().clamp(-127.0, 127.0) as i8;
                        buf.push(q as u8);
                    }
                }
            } else {
                buf.resize(buf.len() + t4_raw, 0);
            }
            buf.resize(buf.len() + (pad4(t4_raw) - t4_raw), 0);
        }

        if (flags & LPT1_FLAG_HAS_CALM_GAMMA) != 0 {
            if let Some(gammas) = frame.calm_gamma.as_ref().filter(|g| !g.is_empty()) {
                for i in 0..n_atoms {
                    let g = gammas
                        .get(i)
                        .or_else(|| gammas.first())
                        .copied()
                        .unwrap_or(0.0);
                    let q = (g / 0.02).round().clamp(0.0, 255.0) as u8;
                    buf.push(q);
                }
            } else {
                buf.resize(buf.len() + n_atoms, 0);
            }
            buf.resize(buf.len() + (pad4(n_atoms) - n_atoms), 0);
        }
    }

    debug_assert_eq!(buf.len() % 4, 0);
    Some(buf)
}

/// Encode paired `Passive` and `Active` local LAMMPS runs into an in-memory `LPT1` trajectory blob.
pub fn encode_dual_arm_lpt1(
    passive_out: &LammpsInstrumentedOutput,
    active_out: &LammpsInstrumentedOutput,
    init_sha256: &str,
) -> Option<Vec<u8>> {
    encode_on_site_frames_lpt1(
        &passive_out.on_site_frames,
        &active_out.on_site_frames,
        init_sha256,
        7,
    )
}

#[cfg(not(target_arch = "wasm32"))]
fn parse_dump_commitments(
    dump_path: &Path,
    type_to_z: &std::collections::BTreeMap<u32, u8>,
) -> Result<(usize, Vec<LammpsFrameCommitment>, Vec<LammpsOnSiteFrame>), String> {
    use sha2::{Digest, Sha256};

    let raw = fs::read_to_string(dump_path);
    let _ = fs::remove_file(dump_path);
    let raw = raw.map_err(|e| format!("Could not read LAMMPS commitment dump. {e}"))?;

    let mut lines = raw.lines();
    let mut atom_count = 0_usize;
    let mut out = Vec::new();
    let mut on_site_frames = Vec::new();

    while let Some(line) = lines.next() {
        if line.trim() == "ITEM: TIMESTEP" {
            let step: usize = lines.next().unwrap_or("0").trim().parse().unwrap_or(0);
            let _ = lines.next();
            let n_atoms: usize = lines.next().unwrap_or("0").trim().parse().unwrap_or(0);
            if atom_count == 0 {
                atom_count = n_atoms;
            }
            let mut hasher = Sha256::new();
            let box_hdr = lines.next().unwrap_or("");
            let is_triclinic = box_hdr.contains("xy xz yz");
            hasher.update(box_hdr.trim().as_bytes());
            hasher.update(b"\n");
            let mut box_rows = [[0.0_f64; 3]; 3];
            for row in &mut box_rows {
                let b_line = lines.next().unwrap_or("");
                let vals: Vec<f64> = b_line
                    .split_whitespace()
                    .filter_map(|tok| tok.parse::<f64>().ok())
                    .collect();
                for (c, &v) in vals.iter().take(3).enumerate() {
                    row[c] = v;
                }
                let canon: Vec<String> = vals
                    .iter()
                    .map(|&v| {
                        let clean = if v.abs() < 1e-11 { 0.0 } else { v };
                        format!("{clean:.6}")
                    })
                    .collect();
                hasher.update(canon.join(",").as_bytes());
                hasher.update(b"\n");
            }
            let (lx, ly, lz, xlo, ylo, zlo, cell) = if is_triclinic {
                let (xy, xz, yz) = (box_rows[0][2], box_rows[1][2], box_rows[2][2]);
                let xlo = box_rows[0][0] - 0.0_f64.min(xy).min(xz).min(xy + xz);
                let xhi = box_rows[0][1] - 0.0_f64.max(xy).max(xz).max(xy + xz);
                let ylo = box_rows[1][0] - 0.0_f64.min(yz);
                let yhi = box_rows[1][1] - 0.0_f64.max(yz);
                let zlo = box_rows[2][0];
                let zhi = box_rows[2][1];
                let (ax, by, cz) = (xhi - xlo, yhi - ylo, zhi - zlo);
                (
                    ax,
                    by,
                    cz,
                    xlo,
                    ylo,
                    zlo,
                    [
                        ax as f32, 0.0, 0.0, xy as f32, by as f32, 0.0, xz as f32, yz as f32,
                        cz as f32,
                    ],
                )
            } else {
                let (xlo, ylo, zlo) = (box_rows[0][0], box_rows[1][0], box_rows[2][0]);
                let (lx, ly, lz) = (
                    box_rows[0][1] - xlo,
                    box_rows[1][1] - ylo,
                    box_rows[2][1] - zlo,
                );
                (
                    lx,
                    ly,
                    lz,
                    xlo,
                    ylo,
                    zlo,
                    [
                        lx as f32, 0.0, 0.0, 0.0, ly as f32, 0.0, 0.0, 0.0, lz as f32,
                    ],
                )
            };
            let _ = lines.next();
            let mut pos: Vec<[f64; 3]> = Vec::with_capacity(n_atoms);
            let mut atoms_sorted: Vec<(u64, u8, [f32; 3])> = Vec::with_capacity(n_atoms);
            for idx in 0..n_atoms {
                let a_line = lines.next().unwrap_or("");
                let mut parts = a_line.split_whitespace();
                let id_tok = parts.next().unwrap_or("0");
                let ty_tok = parts.next().unwrap_or("1");
                let xyz: Vec<f64> = parts
                    .take(3)
                    .filter_map(|tok| tok.parse::<f64>().ok())
                    .collect();
                if xyz.len() == 3 {
                    pos.push([xyz[0], xyz[1], xyz[2]]);
                    let atom_id = id_tok.parse::<u64>().unwrap_or(idx as u64);
                    let ty_id = ty_tok.parse::<u32>().unwrap_or(1);
                    let z = type_to_z
                        .get(&ty_id)
                        .copied()
                        .unwrap_or_else(|| ty_id.clamp(1, 118) as u8);
                    atoms_sorted.push((
                        atom_id,
                        z,
                        [
                            (xyz[0] - xlo) as f32,
                            (xyz[1] - ylo) as f32,
                            (xyz[2] - zlo) as f32,
                        ],
                    ));
                }
                let coords: Vec<String> = xyz
                    .iter()
                    .map(|&v| {
                        let clean = if v.abs() < 1e-11 { 0.0 } else { v };
                        format!("{clean:.6}")
                    })
                    .collect();
                hasher.update(format!("{id_tok}:{ty_tok}:{}\n", coords.join(",")).as_bytes());
            }
            atoms_sorted.sort_by_key(|a| a.0);
            let mut min_d2 = f64::INFINITY;
            for i in 0..pos.len() {
                for j in (i + 1)..pos.len() {
                    let mut dx = pos[i][0] - pos[j][0];
                    let mut dy = pos[i][1] - pos[j][1];
                    let mut dz = pos[i][2] - pos[j][2];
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
            let commitment_sha256 = format!("{:x}", hasher.finalize());
            out.push(LammpsFrameCommitment {
                step,
                commitment_sha256: commitment_sha256.clone(),
                r_min_a: if min_d2.is_finite() {
                    min_d2.sqrt()
                } else {
                    99.0
                },
            });
            if atoms_sorted.len() == n_atoms && n_atoms > 0 {
                let mut atomic_numbers = Vec::with_capacity(n_atoms);
                let mut positions = Vec::with_capacity(n_atoms);
                for (_, z, p) in atoms_sorted {
                    atomic_numbers.push(z);
                    positions.push(p);
                }
                on_site_frames.push(LammpsOnSiteFrame {
                    step,
                    commitment_sha256,
                    cell,
                    atomic_numbers,
                    positions,
                    f_t4_max_ev_a: 0.0,
                    t4_force_vectors: None,
                    calm_gamma: None,
                });
            }
        }
    }
    if atom_count == 0 || out.is_empty() {
        return Err("LAMMPS run produced zero committed dump frames.".into());
    }
    Ok((atom_count, out, on_site_frames))
}

/// Execute an instrumented LAMMPS script in a private 0700 workspace and return
/// thermo stdout plus on-site SHA-256 atomic structure commitments.
#[cfg(not(target_arch = "wasm32"))]
pub fn run_instrumented_lammps(
    executable: Option<PathBuf>,
    script_text: &str,
    cancel: &AtomicBool,
) -> Result<LammpsInstrumentedOutput, String> {
    process::check_cancel(cancel)?;
    let cfg = Config {
        engine: Engine::Lammps,
        executable,
        tensorlean: None,
    };
    let program = process::resolve(&cfg)?;
    let mut scratch = tempfile::Builder::new();
    scratch.prefix("lupine-sim-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        scratch.permissions(fs::Permissions::from_mode(0o700));
    }
    let dir = scratch
        .tempdir()
        .map_err(|e| format!("Could not create a private LAMMPS work directory. {e}"))?;
    if script_text.contains("sic_devanathan1998.tersoff.zbl") {
        let sic_table = concat!(
            "# Devanathan, Diaz de la Rubia & Weber, J. Nucl. Mater. 253, 47 (1998)\n",
            "Si Si Si 1.0 1.0 0.0 1.0039e5 1.6217e1 -5.9825e-1 7.8734e-1 1.1e-6 1.7322 4.7118e2 2.85 .15 2.4799 1.8308e3 14 14 .95 14\n",
            "Si Si C  1.0 1.0 0.0 1.0039e5 1.6217e1 -5.9825e-1 0.0 0.0 0.0 0.0 2.36 .15 0.0 0.0 14 14 .95 14\n",
            "Si C  Si 1.0 1.0 0.0 1.0039e5 1.6217e1 -5.9825e-1 0.0 0.0 0.0 0.0 2.85 .15 0.0 0.0 14 6  .95 14\n",
            "C  Si Si 1.0 1.0 0.0 1.9981e4 7.034e0  -3.3953e-1 9.9054e-1 4.1612e-6 2.0193 4.3215e2 2.36 .15 2.9726 1.6817e3 6 14 .95 14\n",
            "C  C  Si 1.0 1.0 0.0 1.9981e4 7.034e0  -3.3953e-1 0.0 0.0 0.0 0.0 2.36 .15 0.0 0.0 6  6  .95 14\n",
            "C  Si C  1.0 1.0 0.0 1.9981e4 7.034e0  -3.3953e-1 0.0 0.0 0.0 0.0 1.95 .15 0.0 0.0 6  14 .95 14\n",
            "Si C  C  1.0 1.0 0.0 1.0039e5 1.6217e1 -5.9825e-1 7.8734e-1 1.1e-6 2.0193 4.3215e2 2.36 .15 2.9726 1.6817e3 14 6 .95 14\n",
            "C  C  C  1.0 1.0 0.0 1.9981e4 7.034e0  -3.3953e-1 9.9054e-1 4.1612e-6 2.3064 3.8963e2 1.95 .15 3.4653 1.5448e3 6  6 .95 14\n",
        );
        fs::write(dir.path().join("sic_devanathan1998.tersoff.zbl"), sic_table)
            .map_err(|e| format!("Could not stage 3C-SiC Tersoff/ZBL table. {e}"))?;
    }
    if script_text.contains("si_stillinger_weber1985.sw") {
        let sw_table = concat!(
            "# Stillinger & Weber, Phys. Rev. B 31, 5262 (1985)\n",
            "Si Si Si 2.1683 2.0951 1.80 21.0 1.20 -0.333333333333 7.049556277 0.6022245584 4.0 0.0 0.0\n",
        );
        fs::write(dir.path().join("si_stillinger_weber1985.sw"), sw_table)
            .map_err(|e| format!("Could not stage Silicon Stillinger-Weber table. {e}"))?;
    }
    let type_to_z = infer_lammps_atomic_numbers(script_text);
    fs::write(
        dir.path().join("plugin.in"),
        script_text.replace("\r\n", "\n"),
    )
    .map_err(|e| format!("Could not stage LAMMPS plugin script. {e}"))?;
    let start = Instant::now();
    let stdout = process::invoke(
        &program,
        dir.path(),
        &["-log", "none", "-echo", "none", "-in", "plugin.in"],
        cancel,
    )?;
    let elapsed_ms = start.elapsed().as_millis() as u64;
    let ver = version(Engine::Lammps, &stdout, Task::Simulate)?;
    let (atom_count, commitments, on_site_frames) =
        parse_dump_commitments(&dir.path().join("lupine_commit.dump"), &type_to_z)?;
    Ok(LammpsInstrumentedOutput {
        version: ver,
        atom_count,
        stdout,
        commitments,
        elapsed_ms,
        on_site_frames,
    })
}

#[cfg(target_arch = "wasm32")]
pub fn run_instrumented_lammps(
    _executable: Option<PathBuf>,
    _script_text: &str,
    _cancel: &AtomicBool,
) -> Result<LammpsInstrumentedOutput, String> {
    Err("Local LAMMPS child processes are unavailable in Cloudflare WebAssembly; sync a cloud simulator session instead.".into())
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod on_site_tests {
    use super::*;

    #[test]
    fn parse_dump_captures_on_site_frames_unlinks_dump_and_encodes_aligned_lpt1() {
        let dir = tempfile::tempdir().expect("tempdir");
        let dump_path = dir.path().join("lupine_commit.dump");
        let script = "units metal\nmass 1 28.0855\nmass 2 12.0107\npair_coeff * * sic_devanathan1998.tersoff.zbl Si C\n";
        let type_to_z = infer_lammps_atomic_numbers(script);
        assert_eq!(type_to_z.get(&1), Some(&14));
        assert_eq!(type_to_z.get(&2), Some(&6));

        // 3 atoms (odd atom count exercises pad4(n_atoms)=4 and pad4(6*n_atoms)=20) + triclinic box
        let dump_text = concat!(
            "ITEM: TIMESTEP\n0\n",
            "ITEM: NUMBER OF ATOMS\n3\n",
            "ITEM: BOX BOUNDS xy xz yz pp pp pp\n",
            "0.0 10.2 0.2\n",
            "0.0 10.0 0.0\n",
            "0.0 10.0 0.0\n",
            "ITEM: ATOMS id type x y z\n",
            "1 1 1.00000000 1.00000000 1.00000000\n",
            "2 2 2.10000000 2.10000000 2.10000000\n",
            "5 1 4.50000000 4.50000000 4.50000000\n",
            "ITEM: TIMESTEP\n1\n",
            "ITEM: NUMBER OF ATOMS\n3\n",
            "ITEM: BOX BOUNDS xy xz yz pp pp pp\n",
            "0.0 10.2 0.2\n",
            "0.0 10.0 0.0\n",
            "0.0 10.0 0.0\n",
            "ITEM: ATOMS id type x y z\n",
            "1 1 1.25000000 1.12000000 0.98000000\n",
            "2 2 2.05000000 2.15000000 2.12000000\n",
            "5 1 4.48000000 4.52000000 4.50000000\n",
        );
        fs::write(&dump_path, dump_text).expect("write dump");
        assert!(dump_path.exists());

        let (atom_count, commitments, frames) =
            parse_dump_commitments(&dump_path, &type_to_z).expect("parse dump");
        assert!(
            !dump_path.exists(),
            "lupine_commit.dump must leave zero disk residue"
        );
        assert_eq!(atom_count, 3);
        assert_eq!(commitments.len(), 2);
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].atomic_numbers, vec![14, 6, 14]);
        assert!((frames[0].cell[0] - 10.0).abs() < 1e-5);
        assert!((frames[0].cell[3] - 0.2).abs() < 1e-5);

        let passive_out = LammpsInstrumentedOutput {
            version: "LAMMPS 10 Dec 2025".into(),
            atom_count,
            stdout: String::new(),
            commitments: commitments.clone(),
            elapsed_ms: 4,
            on_site_frames: frames.clone(),
        };
        let mut active_frames = frames;
        active_frames[1].positions[0][0] = 1.40;
        active_frames[1].calm_gamma = Some(vec![0.40, 1.20, 2.50]);
        active_frames[1].t4_force_vectors = Some(vec![
            [0.10, -0.05, 0.0],
            [0.0, 0.02, -0.01],
            [-0.04, 0.0, 0.03],
        ]);
        let active_out = LammpsInstrumentedOutput {
            version: "LAMMPS 10 Dec 2025".into(),
            atom_count,
            stdout: String::new(),
            commitments,
            elapsed_ms: 5,
            on_site_frames: active_frames,
        };

        let init_sha = &passive_out.commitments[0].commitment_sha256;
        let blob = encode_dual_arm_lpt1(&passive_out, &active_out, init_sha).expect("encode LPT1");
        assert_eq!(blob.len() % 4, 0, "LPT1 must be 4-byte aligned throughout");
        assert_eq!(&blob[0..4], b"LPT1");
        assert_eq!(u16::from_le_bytes([blob[4], blob[5]]), 1);
        let flags = u16::from_le_bytes([blob[6], blob[7]]);
        assert_eq!(flags, LPT1_FLAG_HAS_T4_VECTORS | LPT1_FLAG_HAS_CALM_GAMMA);
        assert_eq!(u16::from_le_bytes([blob[8], blob[9]]), 3);
        assert_eq!(u16::from_le_bytes([blob[10], blob[11]]), 2);
        assert_eq!(u16::from_le_bytes([blob[12], blob[13]]), 2);
        assert_eq!(u16::from_le_bytes([blob[14], blob[15]]), 7);
        let pos_scale_a = f32::from_le_bytes([blob[16], blob[17], blob[18], blob[19]]);
        assert!(pos_scale_a >= 1e-6);
        assert_eq!(&blob[20..32], &decode_hex_prefix::<12>(init_sha));

        // Anchor block: atomic_numbers padded to 4 B (byte 35 == 0x00), cell0 (36 B), pos0 (36 B)
        assert_eq!(&blob[32..36], &[14, 6, 14, 0]);
        let anchor_end = 32 + 4 + 36 + 12 * 3;
        // Each keyframe: 16 B hdr + pad4(18)=20 B disp + pad4(9)=12 B t4_df + pad4(3)=4 B calm_q = 52 B
        assert_eq!(blob.len(), anchor_end + 4 * 52);

        // Verify reconstructed active frame 1 x-coordinate of atom 0: pos0 + disp * pos_scale_a ~= 1.40
        let active_kf1_off = anchor_end + 3 * 52;
        assert_eq!(
            u16::from_le_bytes([blob[active_kf1_off], blob[active_kf1_off + 1]]),
            1
        );
        let dx_q = i16::from_le_bytes([blob[active_kf1_off + 16], blob[active_kf1_off + 17]]);
        let recon_x = 1.0_f32 + (dx_q as f32) * pos_scale_a;
        assert!((recon_x - 1.40).abs() <= pos_scale_a + 1e-6);
        // Verify calm_q quantization: [0.40, 1.20, 2.50] / 0.02 -> [20, 60, 125, 0]
        let calm_off = active_kf1_off + 16 + 20 + 12;
        assert_eq!(&blob[calm_off..calm_off + 4], &[20, 60, 125, 0]);
    }
}
