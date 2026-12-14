//! Display-free verification of the same study and data the app shows.

use crate::{
    record,
    study::{Analysis, EXAMPLE_CSV, EXAMPLE_FRAME, Settings},
    validation,
};
use std::{ffi::OsString, path::Path};

const HELP: &str = "Lupine — materials precision and molecular dynamics
  lupine                      Start the desktop application
  lupine --self-test          Check bundled data and arithmetic offline
  lupine --save-study PATH    Save the reference study to a new JSON file
  lupine --save-example PATH  Save five example energy pairs as CSV
  lupine --check-csv PATH     Compare local energy gaps in eV
  lupine --import-csv IN OUT  Save a replayable JSON study from a CSV
  lupine --verify PATH        Recalculate a saved study and compare its bytes
  lupine --check-lammps [EXE] Run a trusted local LAMMPS dimer test
  lupine --check-pytorch [PYTHON] [PROOF_DIR]
                              Run the local dimer and precision tests
  lupine --version            Print the application version";

pub fn execute(args: &[OsString]) -> Result<String, String> {
    let command = args.first().and_then(|x| x.to_str()).unwrap_or_default();
    match (command, args.len()) {
        ("--version" | "-V", 1) => Ok(format!("Lupine {}", env!("CARGO_PKG_VERSION"))),
        ("--help" | "-h", 1) => Ok(HELP.to_owned()),
        ("--self-test", 1) => {
            let analysis = Analysis::evaluate(Settings::default())?;
            analysis.reference_check()?;
            crate::exact::verify(&analysis)?;
            crate::exact::verify(&Analysis::from_csv(EXAMPLE_CSV, Settings::default())?)?;
            let data = validation::reference()?;
            let bytes = record::document(&analysis, EXAMPLE_FRAME)?;
            if record::digest(&bytes) != record::REFERENCE_SHA256 {
                return Err("The reference document differs from the v1 example.".into());
            }
            record::replay(&bytes)?;
            Ok(format!(
                "PASS  {} halide pairs, {} vs {} above 1.5 meV, {} archived dimer samples, study replay matched. No external engines were run.",
                analysis.rows.len(),
                analysis.round_first.outside_tolerance,
                analysis.subtract_first.outside_tolerance,
                data.len()
            ))
        }
        ("--save-example", 2) => {
            record::write(Path::new(&args[1]), EXAMPLE_CSV, false)?;
            Ok("Saved five constructed energy pairs, in eV per cell.".into())
        }
        ("--check-csv", 2) | ("--import-csv", 3) => {
            let study =
                Analysis::from_csv(&record::read(Path::new(&args[1]))?, Settings::default())?;
            let check = crate::exact::verify(&study)?;
            let mut result = format!(
                "{check} Tolerance ±1.5 meV. Output SHA-256 {}",
                study.output_sha256,
            );
            if command == "--import-csv" {
                let bytes =
                    record::document(&study, if study.local() { 1 } else { EXAMPLE_FRAME })?;
                record::write(Path::new(&args[2]), &bytes, false)?;
                result.push_str(&format!(
                    " Saved study. File SHA-256 {}",
                    record::digest(&bytes)
                ));
            }
            Ok(result)
        }
        ("--save-study", 2) => {
            let study = Analysis::evaluate(Settings::default())?;
            study.reference_check()?;
            let bytes = record::document(&study, EXAMPLE_FRAME)?;
            record::write(Path::new(&args[1]), &bytes, false)?;
            Ok(format!(
                "Saved {} bytes. SHA-256 {}",
                bytes.len(),
                record::digest(&bytes)
            ))
        }
        ("--verify", 2) => {
            let bytes = record::read(Path::new(&args[1]))?;
            let (study, index) = record::replay(&bytes)?;
            crate::exact::verify(&study)?;
            Ok(format!(
                "PASS  Recomputed {} pairs. {} vs {} above {} meV at offset {} eV. Selected {} {}. SHA-256 {}",
                study.rows.len(),
                study.round_first.outside_tolerance,
                study.subtract_first.outside_tolerance,
                study.settings.tolerance_mev,
                study.settings.offset_ev,
                if study.local() { "row" } else { "frame" },
                study.rows[index].pair.frame_id,
                record::digest(&bytes)
            ))
        }
        ("--check-lammps", 1..=2) | ("--check-pytorch", 1..=3) => {
            use lupine_engines::{Config, Engine, Status};
            let engine = if command == "--check-lammps" {
                Engine::Lammps
            } else {
                Engine::PyTorch
            };
            let config = Config {
                engine,
                executable: args.get(1).map(Into::into),
                tensorlean: args.get(2).map(Into::into),
            };
            let run = lupine_engines::run(
                &config,
                &std::sync::atomic::AtomicBool::new(false),
                |stage| eprintln!("{}", stage.stage),
            );
            if run.status != Status::Completed {
                return Err(run.detail);
            }
            let checks = validation::accept(&run, engine)?;
            let precision = run
                .precision
                .map(|p| {
                    format!(
                        " Replayed {} pairs. {} vs {} above 1.5 meV. {}",
                        p.pairs, p.early_failures, p.late_failures, run.probe.tensorlean
                    )
                })
                .unwrap_or_default();
            Ok(format!(
                "PASS  {}. {} samples, maximum sampled energy drift {:.8} epsilon, maximum separation difference vs archived LAMMPS {:.4e} sigma.{}",
                run.probe.version,
                run.samples.len(),
                checks.max_energy_drift_epsilon,
                checks.max_separation_difference_sigma,
                precision
            ))
        }
        _ => Err(HELP.to_owned()),
    }
}
