//! Real-LAMMPS (`fix ipi`) end-to-end integration gate for `lupinectl serve-ipi`.
//!
//! Topology under test (true `i-PI` wire roles):
//!   stdlib-Python `i-PI` server (`tools/ipi_reference_server.py`, integrator stand-in)
//!       <--client-- `lupinectl serve-ipi` --server--> stock `/usr/bin/lmp` (`fix 1 all ipi <name> 31415 unix`)
//!
//! This test runs automatically whenever `lmp` is installed (e.g. `/usr/bin/lmp`), and fails
//! closed whenever `LUPINE_REQUIRE_REAL_LAMMPS=1` or `LUPINE_TEST_LMP_BIN` is set (as enforced
//! in `.github/workflows/build-distill.yml`) so CI can never skip it.

#![cfg(unix)]

use serde_json::Value;
use std::env;
use std::fs;
use std::os::unix::fs::{FileTypeExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

struct ScratchDir {
    path: PathBuf,
    sockets_to_clean: Vec<PathBuf>,
}

impl ScratchDir {
    fn new(tag: &str, pid_salt: u32) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .subsec_nanos();
        let path = env::temp_dir().join(format!("lupine-lmp-ipi-{tag}-{pid_salt}-{nanos}"));
        fs::create_dir_all(&path).expect("failed creating scratch dir");
        Self {
            path,
            sockets_to_clean: Vec::new(),
        }
    }

    fn register_bare_ipi_name(&mut self, bare: &str) -> PathBuf {
        let sock = PathBuf::from(format!("/tmp/ipi_{bare}"));
        let _ = fs::remove_file(&sock);
        self.sockets_to_clean.push(sock.clone());
        sock
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        for s in &self.sockets_to_clean {
            let _ = fs::remove_file(s);
        }
        let _ = fs::remove_dir_all(&self.path);
    }
}

struct ChildGuard(Option<Child>);

impl ChildGuard {
    fn new(child: Child) -> Self {
        Self(Some(child))
    }

    fn wait_with_timeout(&mut self, label: &str, timeout: Duration) -> std::process::ExitStatus {
        let mut child = self.0.take().expect("child already waited");
        let deadline = Instant::now() + timeout;
        loop {
            match child.try_wait().expect("try_wait failed") {
                Some(st) => return st,
                None => {
                    if Instant::now() >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        panic!("{label} timed out after {}s (deadlock?)", timeout.as_secs());
                    }
                    thread::sleep(Duration::from_millis(20));
                }
            }
        }
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if let Some(mut c) = self.0.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

fn configure_headless_mpi_env(cmd: &mut Command) -> &mut Command {
    cmd.env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .env("OMP_NUM_THREADS", "1")
        .env("HWLOC_COMPONENTS", "-gl,-opencl,-cuda,-nvml")
        .env("OMPI_MCA_btl_vader_single_copy_mechanism", "none")
}

fn resolve_and_verify_lmp_binary() -> Option<PathBuf> {
    let require_lmp = env::var("LUPINE_REQUIRE_REAL_LAMMPS")
        .is_ok_and(|v| matches!(v.trim(), "1" | "true" | "TRUE" | "yes" | "YES"))
        || env::var_os("LUPINE_TEST_LMP_BIN").is_some();

    let candidate = if let Ok(explicit) = env::var("LUPINE_TEST_LMP_BIN") {
        PathBuf::from(explicit)
    } else {
        let mut found: Option<PathBuf> = None;
        if let Ok(path_var) = env::var("PATH") {
            for dir in env::split_paths(&path_var) {
                let p = dir.join("lmp");
                if p.is_file() {
                    found = Some(p);
                    break;
                }
            }
        }
        if found.is_none() {
            for fallback in ["/usr/bin/lmp", "/usr/local/bin/lmp"] {
                let p = Path::new(fallback);
                if p.is_file() {
                    found = Some(p.to_path_buf());
                    break;
                }
            }
        }
        match found {
            Some(p) => p,
            None if require_lmp => {
                panic!(
                    "LUPINE_REQUIRE_REAL_LAMMPS=1: real-LAMMPS CI gate requires an executable `lmp` binary with MISC `fix ipi`"
                );
            }
            None => {
                eprintln!(
                    "note: `lmp` not installed in this environment; real-LAMMPS gate is enforced with LUPINE_REQUIRE_REAL_LAMMPS=1 in build-distill.yml"
                );
                return None;
            }
        }
    };

    let mut help_cmd = Command::new(&candidate);
    configure_headless_mpi_env(&mut help_cmd);
    let out = help_cmd
        .arg("-h")
        .stdin(Stdio::null())
        .output()
        .unwrap_or_else(|e| {
            panic!(
                "real-LAMMPS gate failed executing '{} -h': {e}",
                candidate.display()
            )
        });
    assert!(
        out.status.success(),
        "lmp -h failed with status {}: {}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let has_fix_ipi = stdout.split_whitespace().any(|tok| tok == "ipi");
    assert!(
        has_fix_ipi,
        "installed LAMMPS '{}' was built without MISC `fix ipi` support",
        candidate.display()
    );
    Some(candidate)
}

fn reference_server_script() -> PathBuf {
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("distill crate must live under repo root");
    let script = repo_root.join("tools/ipi_reference_server.py");
    assert!(
        script.is_file(),
        "missing reference integrator server script at {}",
        script.display()
    );
    script
}

fn wait_for_file(path: &Path, timeout: Duration, what: &str) {
    let deadline = Instant::now() + timeout;
    while !path.is_file() {
        assert!(
            Instant::now() < deadline,
            "timed out waiting {}s for {what} at {}",
            timeout.as_secs(),
            path.display()
        );
        thread::sleep(Duration::from_millis(15));
    }
}

fn wait_for_unix_socket(path: &Path, timeout: Duration, what: &str) {
    let deadline = Instant::now() + timeout;
    loop {
        if let Ok(meta) = fs::symlink_metadata(path) {
            if meta.file_type().is_socket() {
                return;
            }
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting {}s for UNIX socket {what} at {}",
            timeout.as_secs(),
            path.display()
        );
        thread::sleep(Duration::from_millis(15));
    }
}

fn write_lammps_cu_ipi_deck(path: &Path, bare_socket_name: &str, run_steps: usize) {
    let deck = format!(
        "units metal\n\
         atom_style atomic\n\
         lattice fcc 3.615\n\
         region b block 0 2 0 2 0 2\n\
         create_box 1 b\n\
         create_atoms 1 box\n\
         mass 1 63.546\n\
         pair_style lj/cut 5.0\n\
         pair_coeff 1 1 0.409 2.338\n\
         fix 1 all ipi {bare_socket_name} 31415 unix\n\
         run {run_steps}\n"
    );
    fs::write(path, deck).expect("failed writing cu.in");
}

#[test]
fn real_lammps_fix_ipi_completes_round_trips_and_precommit_core_overlap_escalation() {
    let Some(lmp_bin) = resolve_and_verify_lmp_binary() else {
        return;
    };
    let lupinectl_bin = PathBuf::from(env!("CARGO_BIN_EXE_lupinectl"));
    let ref_srv = reference_server_script();
    let pid = std::process::id();

    // ========================================================================
    // Case A: 3 peaceful steps end-to-end:
    //   ipi_reference_server.py (integrator server)
    //     <-- serve-ipi --integrator-unix ... --fast-unix ... -->
    //       /usr/bin/lmp `fix 1 all ipi <name> 31415 unix` (`run 3`, exits rc=0)
    // ========================================================================
    {
        let mut scratch = ScratchDir::new("peaceful3", pid);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .subsec_nanos();
        let int_name = format!("lpi_a_{pid}_{}", nanos % 100_000);
        let fast_name = format!("lpf_a_{pid}_{}", nanos % 100_000);
        let _int_sock = scratch.register_bare_ipi_name(&int_name);
        let fast_sock = scratch.register_bare_ipi_name(&fast_name);

        let ready_file = scratch.path.join("srv_ready.txt");
        let report_file = scratch.path.join("srv_report.json");
        let receipt_file = scratch.path.join("peaceful.lupine.json");
        let traj_file = scratch.path.join("peaceful.lptraj");
        let cu_in = scratch.path.join("cu.in");
        let srv_log = fs::File::create(scratch.path.join("srv.log")).unwrap();
        let srv_err = srv_log.try_clone().unwrap();
        let guard_log = fs::File::create(scratch.path.join("serve_ipi.log")).unwrap();
        let guard_err = guard_log.try_clone().unwrap();
        let lmp_log = fs::File::create(scratch.path.join("lmp.log")).unwrap();
        let lmp_err = lmp_log.try_clone().unwrap();

        write_lammps_cu_ipi_deck(&cu_in, &fast_name, 3);

        // 1. Start integrator i-PI server stand-in
        let mut srv_guard = ChildGuard::new(
            Command::new("python3")
                .arg(&ref_srv)
                .args(["--unix", &int_name, "--steps", "3", "--timeout", "30"])
                .arg("--ready-file")
                .arg(&ready_file)
                .arg("--report")
                .arg(&report_file)
                .stdin(Stdio::null())
                .stdout(Stdio::from(srv_log))
                .stderr(Stdio::from(srv_err))
                .spawn()
                .expect("failed spawning tools/ipi_reference_server.py"),
        );
        wait_for_file(
            &ready_file,
            Duration::from_secs(10),
            "integrator ready file",
        );

        // 2. Start `lupinectl serve-ipi` pre-commit proxy
        let mut proxy_guard = ChildGuard::new(
            Command::new(&lupinectl_bin)
                .args([
                    "serve-ipi",
                    "--integrator-unix",
                    &int_name,
                    "--fast-unix",
                    &fast_name,
                    "--species",
                    "Cu",
                    "--min-distance-a",
                    "1.45",
                    "--integrator-wait-seconds",
                    "15",
                    "--engine-accept-seconds",
                    "25",
                ])
                .arg("--output")
                .arg(&receipt_file)
                .arg("--on-site-traj")
                .arg(&traj_file)
                .stdin(Stdio::null())
                .stdout(Stdio::from(guard_log))
                .stderr(Stdio::from(guard_err))
                .spawn()
                .expect("failed spawning lupinectl serve-ipi"),
        );
        wait_for_unix_socket(&fast_sock, Duration::from_secs(10), "--fast-unix");

        // 3. Start stock LAMMPS `fix 1 all ipi <fast_name> 31415 unix` client
        let mut lmp_cmd = Command::new(&lmp_bin);
        configure_headless_mpi_env(&mut lmp_cmd);
        let mut lmp_guard = ChildGuard::new(
            lmp_cmd
                .arg("-in")
                .arg(&cu_in)
                .args(["-log", "none"])
                .current_dir(&scratch.path)
                .stdin(Stdio::null())
                .stdout(Stdio::from(lmp_log))
                .stderr(Stdio::from(lmp_err))
                .spawn()
                .expect("failed spawning lmp"),
        );

        let lmp_st =
            lmp_guard.wait_with_timeout("LAMMPS (peaceful 3 steps)", Duration::from_secs(30));
        let srv_st = srv_guard.wait_with_timeout("ipi_reference_server", Duration::from_secs(15));
        let proxy_st =
            proxy_guard.wait_with_timeout("lupinectl serve-ipi", Duration::from_secs(15));

        assert!(
            lmp_st.success(),
            "LAMMPS exited with {lmp_st}; log:\n{}",
            fs::read_to_string(scratch.path.join("lmp.log")).unwrap_or_default()
        );
        assert!(
            srv_st.success(),
            "integrator server exited with {srv_st}; log:\n{}",
            fs::read_to_string(scratch.path.join("srv.log")).unwrap_or_default()
        );
        assert!(
            proxy_st.success(),
            "lupinectl serve-ipi exited with {proxy_st}; log:\n{}",
            fs::read_to_string(scratch.path.join("serve_ipi.log")).unwrap_or_default()
        );

        let report: Value = serde_json::from_slice(&fs::read(&report_file).unwrap())
            .expect("valid srv_report.json");
        assert_eq!(report["ok"], true);
        let steps = report["steps"].as_array().unwrap();
        assert_eq!(steps.len(), 3);
        for (idx, st) in steps.iter().enumerate() {
            assert_eq!(st["natoms"], 32, "step {idx} natoms");
            assert_eq!(st["routed_backend"], "fast", "step {idx} routed_backend");
            let e_ha = st["energy_ha"].as_f64().unwrap();
            // Real LAMMPS `lj/cut 5.0` (`0.409 eV`, `2.338 A`) on 32-atom FCC Cu yields ~ -3.67 Ha
            assert!(
                (-3.80..-3.50).contains(&e_ha),
                "step {idx} energy_ha={e_ha} did not match real LAMMPS Cu LJ energy"
            );
        }

        let receipt: Value = serde_json::from_slice(&fs::read(&receipt_file).unwrap()).unwrap();
        assert_eq!(receipt["active_run"]["frames"].as_array().unwrap().len(), 3);
        assert_eq!(receipt["summary"]["interventions_count"], 0);
        let lpt = fs::read(&traj_file).unwrap();
        assert_eq!(&lpt[..4], b"LPT2");
    }

    // ========================================================================
    // Case B: Pre-commit core-overlap & snap-back OOD escalation with real LAMMPS:
    //   5 integrator steps (`--core-overlap-step 1` injects r_min = 0.85 A < 1.45 A
    //   on Step 1 -> `zbl_shield`, followed by the 2.4 A snap-back jump on Step 2 ->
    //   `certified_fp64`, then peaceful resumption on Steps 3 & 4 -> `fast`).
    //   Real `/usr/bin/lmp` (`run 3`) receives ONLY the 3 peaceful frames (0, 3, 4),
    //   never sees the core overlap, and exits cleanly with rc=0!
    // ========================================================================
    {
        let mut scratch = ScratchDir::new("escalate4", pid);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .subsec_nanos();
        let int_name = format!("lpi_b_{pid}_{}", nanos % 100_000);
        let fast_name = format!("lpf_b_{pid}_{}", nanos % 100_000);
        let _int_sock = scratch.register_bare_ipi_name(&int_name);
        let fast_sock = scratch.register_bare_ipi_name(&fast_name);

        let ready_file = scratch.path.join("srv_ready.txt");
        let report_file = scratch.path.join("srv_report.json");
        let receipt_file = scratch.path.join("escalate.lupine.json");
        let relabel_dir = scratch.path.join("relabel_dft");
        let cu_in = scratch.path.join("cu.in");
        let srv_log = fs::File::create(scratch.path.join("srv.log")).unwrap();
        let srv_err = srv_log.try_clone().unwrap();
        let guard_log = fs::File::create(scratch.path.join("serve_ipi.log")).unwrap();
        let guard_err = guard_log.try_clone().unwrap();
        let lmp_log = fs::File::create(scratch.path.join("lmp.log")).unwrap();
        let lmp_err = lmp_log.try_clone().unwrap();

        // LAMMPS runs `run 3` because Step 1 (core-overlap) is intercepted pre-commit!
        write_lammps_cu_ipi_deck(&cu_in, &fast_name, 3);

        let mut srv_guard = ChildGuard::new(
            Command::new("python3")
                .arg(&ref_srv)
                .args([
                    "--unix",
                    &int_name,
                    "--steps",
                    "5",
                    "--core-overlap-step",
                    "1",
                    "--timeout",
                    "30",
                ])
                .arg("--ready-file")
                .arg(&ready_file)
                .arg("--report")
                .arg(&report_file)
                .stdin(Stdio::null())
                .stdout(Stdio::from(srv_log))
                .stderr(Stdio::from(srv_err))
                .spawn()
                .expect("failed spawning tools/ipi_reference_server.py"),
        );
        wait_for_file(
            &ready_file,
            Duration::from_secs(10),
            "integrator ready file",
        );

        let mut proxy_guard = ChildGuard::new(
            Command::new(&lupinectl_bin)
                .args([
                    "serve-ipi",
                    "--integrator-unix",
                    &int_name,
                    "--fast-unix",
                    &fast_name,
                    "--species",
                    "Cu",
                    "--min-distance-a",
                    "1.45",
                    "--builtin-potential",
                    "lj-zbl",
                    "--integrator-wait-seconds",
                    "15",
                    "--engine-accept-seconds",
                    "25",
                ])
                .arg("--relabel-dir")
                .arg(&relabel_dir)
                .arg("--output")
                .arg(&receipt_file)
                .stdin(Stdio::null())
                .stdout(Stdio::from(guard_log))
                .stderr(Stdio::from(guard_err))
                .spawn()
                .expect("failed spawning lupinectl serve-ipi"),
        );
        wait_for_unix_socket(&fast_sock, Duration::from_secs(10), "--fast-unix");

        let mut lmp_cmd = Command::new(&lmp_bin);
        configure_headless_mpi_env(&mut lmp_cmd);
        let mut lmp_guard = ChildGuard::new(
            lmp_cmd
                .arg("-in")
                .arg(&cu_in)
                .args(["-log", "none"])
                .current_dir(&scratch.path)
                .stdin(Stdio::null())
                .stdout(Stdio::from(lmp_log))
                .stderr(Stdio::from(lmp_err))
                .spawn()
                .expect("failed spawning lmp"),
        );

        let lmp_st =
            lmp_guard.wait_with_timeout("LAMMPS (escalate 4 steps)", Duration::from_secs(30));
        let srv_st = srv_guard.wait_with_timeout("ipi_reference_server", Duration::from_secs(15));
        let proxy_st =
            proxy_guard.wait_with_timeout("lupinectl serve-ipi", Duration::from_secs(15));

        assert!(
            lmp_st.success(),
            "LAMMPS exited with {lmp_st}; log:\n{}",
            fs::read_to_string(scratch.path.join("lmp.log")).unwrap_or_default()
        );
        assert!(
            srv_st.success(),
            "integrator server exited with {srv_st}; log:\n{}",
            fs::read_to_string(scratch.path.join("srv.log")).unwrap_or_default()
        );
        assert!(
            proxy_st.success(),
            "lupinectl serve-ipi exited with {proxy_st}; log:\n{}",
            fs::read_to_string(scratch.path.join("serve_ipi.log")).unwrap_or_default()
        );

        let report: Value = serde_json::from_slice(&fs::read(&report_file).unwrap()).unwrap();
        let steps = report["steps"].as_array().unwrap();
        assert_eq!(steps.len(), 5);
        let routes: Vec<&str> = steps
            .iter()
            .map(|s| s["routed_backend"].as_str().unwrap())
            .collect();
        assert_eq!(
            routes,
            vec!["fast", "zbl_shield", "certified_fp64", "fast", "fast"]
        );

        // Step 1 ZBL core repulsion (`0.85 A` Cu-Cu contact) produces a large repulsive force
        let fmax_shield = steps[1]["fmax_ha_bohr"].as_f64().unwrap();
        assert!(
            fmax_shield > 1.0,
            "expected strong ZBL repulsive force on 0.85 A core overlap, got {fmax_shield} Ha/Bohr"
        );
        // Peaceful steps 0, 3, 4 carry real LAMMPS LJ energies (~ -3.67 Ha)
        for &peaceful_idx in &[0_usize, 3, 4] {
            let e_ha = steps[peaceful_idx]["energy_ha"].as_f64().unwrap();
            assert!((-3.80..-3.50).contains(&e_ha));
        }

        for fname in [
            "step_000001_zbl_shield.extxyz",
            "step_000002_certified_fp64.extxyz",
        ] {
            let snap = relabel_dir.join(fname);
            assert!(
                snap.is_file(),
                "expected 0600 .extxyz relabel snapshot {fname}"
            );
            assert_eq!(
                fs::metadata(&snap).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }

        let receipt: Value = serde_json::from_slice(&fs::read(&receipt_file).unwrap()).unwrap();
        assert_eq!(receipt["active_run"]["frames"].as_array().unwrap().len(), 5);
        assert_eq!(receipt["summary"]["interventions_count"], 2);
    }
}
