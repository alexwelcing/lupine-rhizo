//! Child-process boundary. No shell, project-supplied commands, or downloads.
use crate::{Config, Engine};
use std::{
    env, fs,
    io::{self, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

const LIMIT: usize = 512 * 1024;
const TIMEOUT: Duration = Duration::from_secs(60);

fn local(path: &Path) -> bool {
    if !path.is_absolute() {
        return false;
    }
    // Avoid SMB paths and device namespace lookups on Windows.
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        return matches!(path.components().next(), Some(Component::Prefix(p))
            if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)));
    }
    #[cfg(not(windows))]
    true
}

pub(crate) fn local_dir(path: &Path) -> bool {
    local(path) && path.is_dir()
}

fn executable(path: &Path) -> bool {
    if !local(path) {
        return false;
    }
    #[cfg(windows)]
    {
        // Store aliases can launch the Store. Batch files can launch cmd.exe.
        if !path
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("exe"))
            || path
                .components()
                .any(|p| p.as_os_str().eq_ignore_ascii_case("WindowsApps"))
        {
            return false;
        }
    }
    #[cfg(target_os = "macos")]
    if path == Path::new("/usr/bin/python3")
        && !Path::new("/Library/Developer/CommandLineTools/usr/bin/python3").is_file()
        && !Path::new("/Applications/Xcode.app/Contents/Developer/usr/bin/python3").is_file()
    {
        return false; // Avoid the system developer-tools installation prompt.
    }
    let Ok(metadata) = fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 == 0 {
            return false;
        }
    }
    metadata.is_file() && metadata.len() > 0
}

pub(crate) fn resolve(config: &Config) -> Result<PathBuf, String> {
    if let Some(path) = &config.executable {
        // Keep interpreter symlinks as selected. Resolving a virtual environment's
        // python link to its target can silently run the system interpreter.
        return executable(path)
            .then(|| path.clone())
            .ok_or_else(|| "Choose the absolute path to a trusted local executable file.".into());
    }
    let names: &[&str] = match config.engine {
        Engine::Lammps => &["lmp", "lmp_serial", "lmp_mpi", "lammps"],
        Engine::PyTorch if cfg!(windows) => &["python", "python3"],
        Engine::PyTorch => &["python3", "python"],
    };
    let search = env::var_os("PATH").unwrap_or_default();
    let dirs = env::split_paths(&search).filter(|p| local(p));
    #[cfg(target_os = "macos")]
    let dirs = dirs.chain(["/opt/homebrew/bin", "/opt/local/bin"].map(PathBuf::from));
    #[cfg(unix)]
    let dirs = dirs.chain(["/usr/local/bin", "/usr/bin"].map(PathBuf::from));
    for dir in dirs {
        for name in names {
            let path = dir.join(format!("{name}{}", env::consts::EXE_SUFFIX));
            if executable(&path) {
                return Ok(path);
            }
        }
    }
    Err(match config.engine {
        Engine::Lammps => "Choose a local LAMMPS executable or install LAMMPS on PATH.",
        Engine::PyTorch => "Choose a Python interpreter with PyTorch installed.",
    }
    .into())
}

pub(crate) fn check_cancel(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Acquire) {
        Err("Cancelled.".into())
    } else {
        Ok(())
    }
}

/// Read both streams concurrently. A bounded queue applies backpressure even
/// when an incorrect executable writes continuously or never emits a newline.
fn pump(
    mut stream: impl Read + Send + 'static,
    stderr: bool,
    tx: mpsc::SyncSender<(bool, io::Result<Vec<u8>>)>,
) {
    thread::spawn(move || {
        let mut bytes = [0; 8192];
        loop {
            let chunk = match stream.read(&mut bytes) {
                Ok(0) => break,
                Ok(n) => Ok(bytes[..n].to_vec()),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => Err(e),
            };
            if tx.send((stderr, chunk)).is_err() {
                break;
            }
        }
    });
}

fn failure(log: &str, code: std::process::ExitStatus) -> String {
    let reason = log
        .lines()
        .find(|s| s.contains("ERROR:") || s.contains("PyTorch installed."))
        .or_else(|| log.lines().rev().find(|s| !s.trim().is_empty()))
        .unwrap_or("");
    let detail: String = reason
        .chars()
        .filter(|c| !c.is_control())
        .take(220)
        .collect();
    format!("Engine stopped ({code}). {detail}")
        .trim()
        .to_owned()
}

pub(crate) fn invoke(
    program: &Path,
    dir: &Path,
    args: &[&str],
    cancel: &AtomicBool,
) -> Result<String, String> {
    invoke_for(program, dir, args, cancel, TIMEOUT)
}

fn invoke_for(
    program: &Path,
    dir: &Path,
    args: &[&str],
    cancel: &AtomicBool,
    timeout: Duration,
) -> Result<String, String> {
    let mut cmd = Command::new(program);
    cmd.current_dir(dir)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("OMP_NUM_THREADS", "1")
        .env("OPENBLAS_NUM_THREADS", "1")
        .env("MKL_NUM_THREADS", "1")
        .env("CUDA_VISIBLE_DEVICES", "")
        .env("HIP_VISIBLE_DEVICES", "")
        .env("LC_ALL", "C")
        .env("HWLOC_COMPONENTS", "-gl,-cuda,-nvml,-opencl")
        .env("UCX_VFS_ENABLE", "n") // Disable the optional UCX diagnostics socket.
        .env("OMPI_MCA_mtl", "^ofi") // Prevent single-rank OpenMPI libfabric VPN/RDMA probe hangs.
        .env("OMPI_MCA_pml", "ob1")
        .env("OMPI_MCA_btl", "self,vader")
        .env_remove("LAMMPS_PLUGIN_PATH");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    check_cancel(cancel)?;
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Could not start the engine. {e}"))?;
    let (tx, rx) = mpsc::sync_channel(8);
    pump(child.stdout.take().unwrap(), false, tx.clone());
    pump(child.stderr.take().unwrap(), true, tx);
    let start = Instant::now();
    let mut log = Vec::new();
    let mut errors = Vec::new();
    let result = (|| loop {
        check_cancel(cancel)?;
        if start.elapsed() >= timeout {
            return Err(format!(
                "Engine timed out after {} seconds.",
                timeout.as_secs()
            ));
        }
        match rx.recv_timeout(Duration::from_millis(25)) {
            Ok((stderr, Ok(chunk))) => {
                if log.len() + errors.len() + chunk.len() > LIMIT {
                    return Err("Engine output exceeded 512 KiB.".into());
                }
                if stderr {
                    errors.extend_from_slice(&chunk);
                } else {
                    log.extend_from_slice(&chunk);
                }
            }
            Ok((_, Err(e))) => return Err(format!("Could not read engine output. {e}")),
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                let status = child
                    .try_wait()
                    .map_err(|e| format!("Engine wait failed. {e}"))?;
                if let Some(code) = status {
                    let text = String::from_utf8_lossy(&log);
                    return if code.success() {
                        Ok(text.into_owned())
                    } else {
                        Err(failure(
                            &format!("{text}\n{}", String::from_utf8_lossy(&errors)),
                            code,
                        ))
                    };
                }
                thread::sleep(Duration::from_millis(10));
            }
        }
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn bounded_child_stops_on_timeout_or_cancellation() {
        let dir = tempfile::tempdir().unwrap();
        let flag = AtomicBool::new(false);
        let sleep = Path::new("/usr/bin/sleep");
        let result = invoke_for(sleep, dir.path(), &["5"], &flag, Duration::from_millis(50));
        assert!(result.unwrap_err().contains("timed out"));
        thread::scope(|scope| {
            scope.spawn(|| {
                thread::sleep(Duration::from_millis(100));
                flag.store(true, Ordering::Release);
            });
            let result = invoke(sleep, dir.path(), &["5"], &flag);
            assert_eq!(result.unwrap_err(), "Cancelled.");
        });
    }

    #[test]
    fn cap_counts_binary_output_without_newlines() {
        let dir = tempfile::tempdir().unwrap();
        let result = invoke(
            Path::new("/usr/bin/head"),
            dir.path(),
            &["-c", "524289", "/dev/zero"],
            &AtomicBool::new(false),
        );
        assert!(result.unwrap_err().contains("512 KiB"));
    }

    #[test]
    fn executable_path_is_literal_and_preserves_symlinks() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("engine ; exit 42");
        fs::create_dir(&folder).unwrap();
        let name = folder.join("printf");
        symlink("/usr/bin/printf", &name).unwrap();
        let config = Config {
            executable: Some(name.clone()),
            ..Config::default()
        };
        assert_eq!(resolve(&config).unwrap(), name);
        let text = invoke(
            &name,
            dir.path(),
            &["%s", "$(exit 42)"],
            &AtomicBool::new(false),
        );
        assert_eq!(text.unwrap(), "$(exit 42)");
    }
}
