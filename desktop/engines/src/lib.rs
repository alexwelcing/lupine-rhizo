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
