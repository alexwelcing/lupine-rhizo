use lupine_engines::{probe, probe_with_cancel, run, sample, Config, Engine, Status};
use std::{env, path::PathBuf, sync::atomic::AtomicBool};

#[test]
fn bad_explicit_path_never_falls_back_to_path_or_sample() {
    for engine in [Engine::Lammps, Engine::PyTorch] {
        let config = Config {
            engine,
            executable: Some("relative/tool".into()),
            tensorlean: None,
        };
        assert!(!probe(&config).ready);
        let receipt = run(&config, &AtomicBool::new(false), |_| {});
        assert_eq!(receipt.status, Status::Failed);
        assert!(!receipt.detail.is_empty());
        assert!(receipt.samples.is_empty() && receipt.precision.is_none());
    }
}

#[test]
fn cancellation_precedes_discovery() {
    let config = Config::default();
    let stopped = probe_with_cancel(&config, &AtomicBool::new(true));
    assert!(!stopped.ready && stopped.detail.contains("Cancelled"));
    let receipt = run(&config, &AtomicBool::new(true), |_| {});
    assert_eq!(receipt.status, Status::Cancelled);
    assert!(receipt.samples.is_empty() && receipt.precision.is_none());
    assert!(!receipt.probe.ready);
}

#[test]
#[cfg(target_os = "linux")]
fn unrelated_program_cannot_claim_success_by_exiting_zero() {
    for engine in [Engine::Lammps, Engine::PyTorch] {
        let config = Config {
            engine,
            executable: Some("/usr/bin/true".into()),
            tensorlean: None,
        };
        assert!(!probe(&config).ready);
        let receipt = run(&config, &AtomicBool::new(false), |_| {});
        assert_eq!(receipt.status, Status::Failed);
        assert!(receipt.samples.is_empty());
        assert!(receipt.precision.is_none());
    }
}

fn live(engine: Engine) {
    let path = |key: &str| env::var_os(key).map(PathBuf::from);
    let config = Config {
        engine,
        executable: match engine {
            Engine::Lammps => path("LUPINE_TEST_LAMMPS"),
            Engine::PyTorch => path("LUPINE_TEST_PYTHON"),
        },
        tensorlean: path("LUPINE_TEST_TENSORLEAN"),
    };
    let info = probe(&config);
    assert!(info.ready, "{}", info.detail);
    let mut previous = 0.0;
    let receipt = run(&config, &AtomicBool::new(false), |p| {
        assert!(previous < p.fraction && p.fraction <= 1.0);
        previous = p.fraction;
    });
    assert_eq!(receipt.status, Status::Completed, "{}", receipt.detail);
    assert!(receipt.probe.ready);
    assert_eq!(info.executable, receipt.probe.executable);
    assert_eq!(receipt.recipe_sha256.len(), 64);
    assert_eq!(previous, 1.0);
    assert_eq!(receipt.precision.is_some(), engine == Engine::PyTorch);
    let expected = sample();
    assert_eq!(receipt.samples.len(), expected.len());
    for (s, r) in receipt.samples.iter().zip(&expected) {
        assert_eq!(s.step, r.step);
        for (a, b) in [
            (s.separation, r.separation),
            (s.potential, r.potential),
            (s.kinetic, r.kinetic),
            (s.total, r.total),
        ] {
            assert!((a - b).abs() < 1e-8);
        }
    }
    eprintln!(
        "{}: {} rows. {} {:?}",
        receipt.probe.version,
        receipt.samples.len(),
        receipt.probe.tensorlean,
        receipt.precision
    );
}

#[test]
#[ignore = "needs trusted LAMMPS on PATH or LUPINE_TEST_LAMMPS"]
fn local_lammps() {
    live(Engine::Lammps);
}

#[test]
#[ignore = "needs CPU torch on PATH or LUPINE_TEST_PYTHON"]
fn local_pytorch() {
    live(Engine::PyTorch);
}

#[test]
fn inter_engine_agreement_is_distinct_from_integration_accuracy() {
    // A different, much finer integrator gives a check on the physical scale
    // of the timestep error even if all three velocity-Verlet implementations
    // agree to roundoff. State is (pair separation, relative velocity).
    fn derivative([r, speed]: [f64; 2]) -> [f64; 2] {
        let inv6 = 1.0 / r.powi(6);
        [speed, 48.0 * inv6 * (2.0 * inv6 - 1.0) / r]
    }
    fn trace(substeps: u32) -> Vec<f64> {
        let h = lupine_engines::DT / f64::from(substeps);
        let mut state = [1.2, 0.0];
        let mut solution = vec![state[0]];
        for i in 1..=lupine_engines::STEPS * substeps {
            let trial = |k: [f64; 2], weight: f64| {
                derivative([state[0] + weight * h * k[0], state[1] + weight * h * k[1]])
            };
            let a = derivative(state);
            let b = trial(a, 0.5);
            let c = trial(b, 0.5);
            let d = trial(c, 1.0);
            for j in 0..2 {
                state[j] += h / 6.0 * (a[j] + 2.0 * (b[j] + c[j]) + d[j]);
            }
            if i % (lupine_engines::STRIDE * substeps) == 0 {
                solution.push(state[0]);
            }
        }
        solution
    }
    let (fine, finer) = (trace(32), trace(64));
    let measured = sample();
    assert_eq!(measured.len(), finer.len());
    let mut peak = 0.0_f64;
    for (i, row) in measured.iter().enumerate() {
        assert!((fine[i] - finer[i]).abs() < 1e-10);
        peak = peak.max((finer[i] - row.separation).abs());
    }
    assert!((peak - 0.0001418141458).abs() < 1e-9);
}
