//! Display-free verification of the same study and data the app shows.

use crate::{
    durable, record,
    study::{Analysis, EXAMPLE_CSV, EXAMPLE_FRAME, Settings},
    validation,
};
use std::{ffi::OsString, path::Path};

const HELP: &str = "Lupine — materials precision and molecular dynamics
  lupine                      Start the desktop application
  lupine --self-test          Check bundled data and arithmetic offline
  lupine --save-modes PATH    Save the AgCu 4³ periodic study for offline replay
  lupine --save-study PATH    Save the reference study to a new JSON file
  lupine --save-example PATH  Save five example energy pairs as CSV
  lupine --save-geometry-template PATH
                              Save the 12-row partner-lab cubic elasticity CSV template
  lupine --save-kelvin-template PATH
                              Save the 12-row 6x6 Kelvin non-cubic (Ti/ZrO2/LiFePO4) CSV template
  lupine --save-simulator-comparison <torchsim|lammps> PATH
                              Save a bundled verified side-by-side simulator comparison
  lupine --save-sample-trajectory PATH
                              Save the 24-atom Fe14Cr5Ni5 lab .extxyz sample trajectory
  lupine --qualify IN OUT.lupine.json [OUT.lptraj]
                              Qualify any .extxyz, .xyz, .lammpstrj, OUTCAR, POSCAR or .lptraj in pure Rust (0 Python, 0 exported coordinates)
  lupine --check-csv PATH     Compare local energy gaps or cubic elastic predictions
  lupine --import-csv IN OUT  Save a replayable JSON study from an energy or elastic CSV
  lupine --verify PATH        Recalculate a periodic, precision, error-geometry, or simulator study offline
  lupine --save-durable-run PATH
                              Save the bundled recovered durable run offline
  lupine --verify-durable-run PATH [A_BIN B_BIN]
                              Verify an exported durable run and optional part bytes
  lupine --verify-receipt PATH [--lean]
                              Verify a lupine-lab experiment receipt or campaign dir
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
            let panel = crate::periodic::panel()?;
            crate::periodic::replay(&crate::periodic::document(
                panel,
                panel.select(panel.example, 4),
            )?)?;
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
            durable::bundled()?;
            let geom = crate::geometry::GeometryStudy::evaluate(
                crate::geometry::GeometrySettings::default(),
            )?;
            if geom.total_cells != 165 || geom.born_stable_cells != 154 {
                return Err("Bundled 165-cell error geometry verification failed.".into());
            }
            let kelvin = crate::geometry::GeometryStudy::kelvin_example(
                crate::geometry::GeometrySettings::default(),
            )?;
            if kelvin.total_cells != 12 || kelvin.born_stable_cells != 11 {
                return Err(
                    "Bundled 6x6 Kelvin error geometry template verification failed.".into(),
                );
            }
            let amb = crate::ambiguity::AmbiguityCampaign::bundled_3domain()?;
            if amb.domains.len() != 3 || amb.promoted_domains_count != 0 {
                return Err("Bundled 3-domain ambiguity campaign verification failed.".into());
            }
            for preset in crate::simulator::LiteraturePreset::ALL {
                let comp = crate::simulator::SimulatorComparison::bundled_preset(preset)?;
                if comp.doc.atom_count == 0 || comp.doc.summary.harmful_interventions > 0 {
                    return Err(format!(
                        "Bundled literature simulator preset '{}' failed verification.",
                        preset.id()
                    ));
                }
            }
            let epi = crate::simulator::bundled_open_weights_epistemic_study()?;
            if epi.factorial_models.len() != 4 {
                return Err("Bundled 2x2 open-weights epistemic study failed verification.".into());
            }
            let (sample_name, sample_txt) = crate::byo::sample_lab_extxyz_fixture();
            let byo = crate::byo::qualify_byo_experiment(sample_name, sample_txt.as_bytes())?;
            if byo.comparison.doc.atom_count == 0 || byo.lptraj_bytes.len() < 32 {
                return Err("Pure-Rust BYOE sample trajectory qualification failed.".into());
            }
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
        ("--save-geometry-template", 2) => {
            record::write(
                Path::new(&args[1]),
                crate::geometry::LAB_EXAMPLE_CSV.as_bytes(),
                false,
            )?;
            Ok("Saved 12-row partner-lab cubic elasticity CSV template (in GPa).".into())
        }
        ("--save-kelvin-template", 2) => {
            record::write(
                Path::new(&args[1]),
                crate::geometry::LAB_KELVIN_6X6_TEMPLATE_CSV.as_bytes(),
                false,
            )?;
            Ok(
                "Saved 12-row partner-lab 6x6 Kelvin anisotropic elasticity CSV template (Ti HCP, ZrO2 tetragonal, LiFePO4 orthorhombic, in GPa)."
                    .into(),
            )
        }
        ("--save-sample-trajectory", 2) => {
            let (name, text) = crate::byo::sample_lab_extxyz_fixture();
            record::write(Path::new(&args[1]), text.as_bytes(), false)?;
            Ok(format!(
                "Saved sample lab trajectory {name} ({} bytes).",
                text.len()
            ))
        }
        ("--qualify", 3 | 4) => {
            let in_path = Path::new(&args[1]);
            let filename = in_path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("experiment.extxyz");
            let raw = record::read(in_path)?;
            let qualified = crate::byo::qualify_byo_experiment(filename, &raw)?;
            record::write(Path::new(&args[2]), &qualified.comparison.raw_json, false)?;
            if args.len() == 4 {
                record::write(Path::new(&args[3]), &qualified.lptraj_bytes, false)?;
            }
            Ok(format!(
                "PASS  Qualified {} ({}, {} atoms, {}, {:.2}x guard improvement, {} interventions, 0 raw coordinates). Receipt SHA-256 {}",
                filename,
                qualified.format_label,
                qualified.comparison.doc.atom_count,
                qualified.comparison.doc.system_formula,
                qualified.comparison.doc.summary.primary_improvement_ratio,
                qualified.comparison.doc.summary.interventions_count,
                qualified.comparison.file_sha256
            ))
        }
        ("--save-simulator-comparison", 3) => {
            let which = args[1].to_str().unwrap_or_default();
            let preset = crate::simulator::LiteraturePreset::from_id(which).ok_or_else(|| {
                format!(
                    "Unknown simulator comparison preset '{which}'; choose 'torchsim', 'lammps', or one of the 8 literature preset IDs."
                )
            })?;
            let comp = crate::simulator::SimulatorComparison::bundled_preset(preset)?;
            record::write(Path::new(&args[2]), &comp.raw_json, false)?;
            Ok(format!(
                "Saved {} side-by-side simulator comparison ({} atoms, SHA-256 {}).",
                comp.doc.simulator,
                comp.doc.atom_count,
                record::digest(&comp.raw_json)
            ))
        }
        ("--check-csv", 2) | ("--import-csv", 3) => {
            let raw = record::read(Path::new(&args[1]))?;
            if crate::geometry::is_geometry_csv(&raw) {
                let geom = crate::geometry::GeometryStudy::from_csv_bytes(
                    &raw,
                    crate::geometry::GeometrySettings::default(),
                )?;
                let symmetry_tag = if geom.has_anisotropic_kelvin() {
                    "6x6 Kelvin anisotropic"
                } else {
                    "cubic"
                };
                let mut result = format!(
                    "PASS  {} {} elastic predictions across {} phases ({}/{} Born-stable, {} Born-refused, median PR {:.2}). Input SHA-256 {}",
                    geom.total_cells,
                    symmetry_tag,
                    geom.elements.len(),
                    geom.born_stable_cells,
                    geom.active_cohort_cells,
                    geom.born_refused_cells,
                    geom.median_pr,
                    geom.input_sha256
                );
                if command == "--import-csv" {
                    let bytes = geom.to_document_bytes(0)?;
                    record::write(Path::new(&args[2]), &bytes, false)?;
                    result.push_str(&format!(
                        " Saved error-geometry study. File SHA-256 {}",
                        record::digest(&bytes)
                    ));
                }
                return Ok(result);
            }
            let study = Analysis::from_csv(&raw, Settings::default())?;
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
        ("--save-modes", 2) => {
            let panel = crate::periodic::panel()?;
            let bytes = crate::periodic::document(panel, panel.select(panel.example, 4))?;
            record::write(Path::new(&args[1]), &bytes, false)?;
            Ok(format!(
                "Saved AgCu periodic study. SHA-256 {}",
                record::digest(&bytes)
            ))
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
            if crate::periodic::recognizes(&bytes) {
                let s = crate::periodic::replay(&bytes)?;
                let p = crate::periodic::panel()?;
                let scan = p.scan(s);
                return Ok(format!(
                    "PASS  {} on {}³, sampled minimum {} at {}. SHA-256 {}",
                    p.cases[s.row].id,
                    s.grid,
                    crate::periodic::signed(scan.minimum_thz[1]),
                    crate::periodic::fractions(scan.weakest_eighths),
                    record::digest(&bytes)
                ));
            }
            if crate::simulator::is_simulator_comparison_json(&bytes) {
                let comp = crate::simulator::SimulatorComparison::from_json_bytes(
                    &bytes,
                    crate::simulator::SimulatorSourceKind::ImportedFile,
                    None,
                )?;
                return Ok(format!(
                    "PASS  Verified simulator comparison {} ({}, {} atoms, {:.2}x improvement, {} interventions, 0 raw coordinates). SHA-256 {}",
                    comp.doc.comparison_id,
                    comp.doc.simulator,
                    comp.doc.atom_count,
                    comp.doc.summary.primary_improvement_ratio,
                    comp.doc.summary.interventions_count,
                    comp.file_sha256
                ));
            }
            if crate::geometry::is_geometry_study_json(&bytes) {
                let (geom, sel, sha) = crate::geometry::GeometryStudy::replay_document(&bytes)?;
                let symmetry_tag = if geom.has_anisotropic_kelvin() {
                    "6x6 Kelvin anisotropic"
                } else {
                    "cubic"
                };
                return Ok(format!(
                    "PASS  Recomputed {} {} elastic cells across {} phases ({}/{} Born-stable, {} Born-refused). Selected {}. SHA-256 {}",
                    geom.total_cells,
                    symmetry_tag,
                    geom.elements.len(),
                    geom.born_stable_cells,
                    geom.active_cohort_cells,
                    geom.born_refused_cells,
                    geom.elements
                        .get(sel)
                        .map(|e| e.element.as_str())
                        .unwrap_or("—"),
                    sha
                ));
            }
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
        ("--save-durable-run", 2) => {
            let checked = durable::bundled()?;
            record::write(Path::new(&args[1]), &checked.raw_document, false)?;
            Ok(format!(
                "Saved {} bytes ({}). SHA-256 {}",
                checked.raw_document.len(),
                checked.bundle.run.run_id,
                checked.file_sha256
            ))
        }
        ("--verify-durable-run", 2 | 4) => {
            let bytes = record::read(Path::new(&args[1]))?;
            let checked = durable::replay(&bytes)?;
            if args.len() == 4 {
                if checked.parts.len() != 2
                    || checked.parts[0].raw_bytes.is_none()
                    || checked.parts[1].raw_bytes.is_none()
                {
                    return Err(
                        "Both Part A and Part B must be verified before exporting local replay binaries."
                            .into(),
                    );
                }
                record::write(
                    Path::new(&args[2]),
                    checked.parts[0].raw_bytes.as_deref().unwrap(),
                    false,
                )?;
                record::write(
                    Path::new(&args[3]),
                    checked.parts[1].raw_bytes.as_deref().unwrap(),
                    false,
                )?;
            }
            Ok(format!(
                "PASS  Durable run {} ({}, outside_mlip_release_gate={}). {}/{} parts verified, {} attempts, {} hold, {} refused late, combined_sha256 {}. File SHA-256 {}",
                checked.bundle.run.run_id,
                checked.bundle.category,
                checked.bundle.outside_mlip_release_gate,
                checked.verified_parts_count,
                checked.parts.len(),
                checked.bundle.attempts.len(),
                checked.interrupted_holds_count,
                checked.refused_submissions.len(),
                checked
                    .bundle
                    .run
                    .combined_sha256
                    .as_deref()
                    .unwrap_or("incomplete"),
                checked.file_sha256
            ))
        }
        ("--verify-receipt", 2 | 3) => {
            let check_lean = if args.len() == 3 {
                if args[2].to_str() != Some("--lean") {
                    return Err(HELP.to_owned());
                }
                true
            } else {
                false
            };
            let target = Path::new(&args[1]);
            if target.is_dir() {
                let report =
                    lupine_lab::receipt::verify_campaign_study_dir(target, check_lean, None)
                        .map_err(|e| e.to_string())?;
                let promoted = report
                    .master_receipt
                    .ledgers
                    .iter()
                    .filter(|l| l.promoted)
                    .count();
                let lean_checked = report.master_receipt.lean_certificate.is_some();
                let neg_controls = report
                    .master_receipt
                    .lean_certificate
                    .as_ref()
                    .map_or(0, |c| c.negative_controls_rejected);
                Ok(format!(
                    "PASS  Campaign study ({} SHA256SUMS files, {} stages, {}/{} domains promoted, Lean verified={}, {} negative controls).",
                    report.files_verified,
                    report.stages.len(),
                    promoted,
                    report.master_receipt.ledgers.len(),
                    lean_checked,
                    neg_controls
                ))
            } else {
                let bytes = record::read(target)?;
                durable::verify_experiment_receipt_offline(&bytes, check_lean)
            }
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
