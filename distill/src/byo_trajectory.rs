//! Pure-Rust zero-Python universal Bring-Your-Own (BYO) trajectory qualifier,
//! incremental live-tailing facade, `.calm.json` prewhitened Cholesky OOD sidecar
//! loader/fitter, atomic `0600` receipt writer, and `LPT2` binary archive emitter.
//!
//! Delegates all element chemistry, exact triclinic minimum-image geometry, `O(N)`
//! linked-cell neighbor/bond perception, multi-format trajectory parsing (`.extxyz`,
//! `.xyz`, `.lammpstrj`/`.dump` + `log.lammps`, VASP `OUTCAR`/`POSCAR`/`CONTCAR`/`XDATCAR`),
//! stateful `O(N)`-per-frame qualification, canonical `lupine-structure-v2` SHA-256
//! commitments, coordinate-leak validation, and `LPT2` trajectory encoding directly
//! to [`lupine_atomistic`] and [`lupine_protocol`].

#![forbid(unsafe_code)]

use anyhow::{anyhow, bail, Context, Result};
use clap::ValueEnum;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

pub use lupine_atomistic::DEFAULT_MIN_PAIR_DISTANCE_A;
use lupine_atomistic::{
    AtomisticFormat, CalmSidecarModel, IncrementalQualifier, ParsedAtomisticFrame, ProblemProfile,
    QualificationReport, QualifierConfig, QualifyBreachEvent,
};
use lupine_protocol::{
    assert_no_raw_coordinates, validate_simulator_comparison_doc, SimulatorComparisonDoc,
};

/// Default periodic full-`f32` keyframe re-anchor stride for `LPT2` archives.
pub const DEFAULT_LPT2_REANCHOR_STRIDE: u16 = 64;

#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, ValueEnum, Serialize, Deserialize)]
pub enum ByoProblemProfile {
    #[default]
    Auto,
    Relaxation,
    MdNve,
    NebBarrier,
    ElasticStrain,
    MdThermostat,
}

impl ByoProblemProfile {
    pub fn to_problem_profile(self) -> ProblemProfile {
        match self {
            Self::Auto => ProblemProfile::Auto,
            Self::Relaxation => ProblemProfile::Relaxation,
            Self::MdNve => ProblemProfile::MdNve,
            Self::NebBarrier => ProblemProfile::NebBarrier,
            Self::ElasticStrain => ProblemProfile::ElasticStrain,
            Self::MdThermostat => ProblemProfile::MdThermostat,
        }
    }
}

impl From<ByoProblemProfile> for ProblemProfile {
    fn from(value: ByoProblemProfile) -> Self {
        value.to_problem_profile()
    }
}

#[derive(Clone, Debug)]
pub struct ByoQualifyConfig {
    pub profile: ByoProblemProfile,
    pub simulator_label: Option<String>,
    pub model_label: Option<String>,
    pub comparison_id: Option<String>,
    pub calm_gamma_limit: f64,
    pub min_distance_a: f64,
    pub calm_sidecar: Option<CalmSidecarModel>,
    pub wall_ms: f64,
    pub is_final: bool,
    pub actively_halted_child: bool,
}

impl Default for ByoQualifyConfig {
    fn default() -> Self {
        Self {
            profile: ByoProblemProfile::Auto,
            simulator_label: None,
            model_label: None,
            comparison_id: None,
            calm_gamma_limit: lupine_atomistic::DEFAULT_CALM_GAMMA_HALT_LIMIT,
            min_distance_a: DEFAULT_MIN_PAIR_DISTANCE_A,
            calm_sidecar: None,
            wall_ms: 0.0,
            is_final: true,
            actively_halted_child: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct QualifiedTrajectoryOutput {
    pub comparison_doc: Value,
    pub lptraj_bytes: Option<Vec<u8>>,
    #[cfg_attr(not(test), allow(dead_code))]
    pub first_breach: Option<QualifyBreachEvent>,
}

#[inline]
fn round6(v: f64) -> f64 {
    if !v.is_finite() {
        0.0
    } else {
        (v * 1_000_000.0).round() / 1_000_000.0
    }
}

/// Resolve a chemical symbol (`Z = 1..=118`, POTCAR pseudopotential suffix, or integer string) into `u8`.
#[allow(dead_code)]
pub fn parse_species_token(token: &str) -> Option<u8> {
    lupine_atomistic::atomic_number_by_symbol(token)
}

/// Look up the IUPAC element symbol for atomic number `z` (`1..=118`).
#[allow(dead_code)]
pub fn atomic_number_to_symbol(z: u8) -> &'static str {
    lupine_atomistic::element_or_fallback(z).symbol
}

/// Format an IUPAC Hill-system chemical formula string from atomic numbers.
#[allow(dead_code)]
pub fn formula_from_atomic_numbers(atomic_numbers: &[u8]) -> String {
    lupine_atomistic::format_hill_formula(atomic_numbers)
}

/// Load and validate a prewhitened `FP64` Cholesky `.calm.json` (`dev.lupine.calm-calibration/v1`) sidecar file.
pub fn load_calm_sidecar_file(path: &Path) -> Result<CalmSidecarModel> {
    let bytes = fs::read(path)
        .with_context(|| format!("failed reading CALM sidecar model '{}'", path.display()))?;
    CalmSidecarModel::from_json_bytes(&bytes)
        .map_err(|e| anyhow!("invalid CALM sidecar model '{}': {e}", path.display()))
}

/// Parse reference equilibrium/DFT frames from `input_path` (with optional LAMMPS `thermo_path`)
/// and fit a pure-Rust `FP64` prewhitened Cholesky [`CalmSidecarModel`].
pub fn fit_calm_sidecar_file(
    input_path: &Path,
    thermo_path: Option<&Path>,
    rcut_a: f64,
    n_basis: usize,
    alpha_ridge: f64,
) -> Result<(CalmSidecarModel, usize, AtomisticFormat)> {
    let (fmt, frames) = lupine_atomistic::parse_atomistic_file(input_path, thermo_path)
        .map_err(|e| anyhow!("{e}"))?;
    let n_frames = frames.len();
    let model = CalmSidecarModel::fit_from_reference_frames(&frames, rcut_a, n_basis, alpha_ridge)
        .map_err(|e| anyhow!("{e}"))?;
    Ok((model, n_frames, fmt))
}

/// Fail-closed validation checking BOTH untyped raw-coordinate / secret-key leakage
/// (`lupine_protocol::assert_no_raw_coordinates`) AND full `SimulatorComparisonDoc` schema invariants.
pub fn assert_valid_simulator_comparison_doc(doc: &Value) -> Result<()> {
    assert_no_raw_coordinates(doc, "$").map_err(|e| anyhow!("{e}"))?;
    let typed: SimulatorComparisonDoc = serde_json::from_value(doc.clone())
        .context("malformed dev.lupine.simulator-comparison/v1 schema")?;
    validate_simulator_comparison_doc(&typed).map_err(|e| anyhow!("{e}"))?;
    Ok(())
}

/// Atomically write a UTF-8 file (`0600` on Unix) via temporary sibling + `sync_all` + `rename`.
pub fn write_utf8_atomic_0600(path: &Path, contents: &str) -> Result<()> {
    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => {
            fs::create_dir_all(p)?;
            p.to_path_buf()
        }
        _ => PathBuf::from("."),
    };
    let fname = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("receipt.json");
    let tmp_path = parent.join(format!(".{fname}.tmp-{}", uuid::Uuid::new_v4().simple()));
    let write_res: Result<()> = (|| {
        #[cfg(unix)]
        {
            use std::io::Write as _;
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
            let mut f = fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(&tmp_path)
                .with_context(|| format!("failed opening temp file '{}'", tmp_path.display()))?;
            fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o600))?;
            f.write_all(contents.as_bytes())?;
            f.sync_all()?;
        }
        #[cfg(not(unix))]
        {
            fs::write(&tmp_path, contents.as_bytes())?;
        }
        fs::rename(&tmp_path, path)
            .with_context(|| format!("failed renaming temp file to '{}'", path.display()))?;
        Ok(())
    })();
    if write_res.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    write_res
}

/// Atomically write a JSON document (`0600` on Unix) via temporary sibling + `rename`.
pub fn write_json_atomic_0600(path: &Path, val: &Value) -> Result<()> {
    let mut pretty = serde_json::to_string_pretty(val)?;
    pretty.push('\n');
    write_utf8_atomic_0600(path, &pretty)
}

/// Write an atomic `0600` `dev.lupine.halt-receipt/v1` JSON receipt immediately upon physical or OOD breach.
pub fn write_halt_receipt_atomic(
    halt_path: &Path,
    breach: &QualifyBreachEvent,
    input_path: &Path,
) -> Result<()> {
    let payload = json!({
        "schema": "dev.lupine.halt-receipt/v1",
        "halted": true,
        "input_trajectory": input_path.display().to_string(),
        "frame_index": breach.frame_index,
        "step": breach.step,
        "reason": breach.reason,
        "r_min_a": round6(breach.r_min_a),
        "min_distance_a": round6(breach.min_distance_a),
        "ood_score": round6(breach.ood_score),
        "ood_source": breach.ood_source,
        "calm_gamma_limit": round6(breach.calm_gamma_limit),
        "structure_commitment_sha256": breach.structure_commitment_sha256,
    });
    write_json_atomic_0600(halt_path, &payload)
}

/// Convert a [`QualificationReport`] into a validated [`QualifiedTrajectoryOutput`] and optional `LPT2` archive.
pub fn finalize_qualification_report(
    report: QualificationReport,
    capture_on_site: bool,
) -> Result<QualifiedTrajectoryOutput> {
    let lptraj_bytes = if capture_on_site {
        Some(
            report
                .encode_lpt2(DEFAULT_LPT2_REANCHOR_STRIDE)
                .map_err(|e| anyhow!("{e}"))?,
        )
    } else {
        None
    };
    let comparison_doc = serde_json::to_value(&report.comparison_doc)
        .context("failed serializing SimulatorComparisonDoc")?;
    assert_valid_simulator_comparison_doc(&comparison_doc)?;
    Ok(QualifiedTrajectoryOutput {
        comparison_doc,
        lptraj_bytes,
        first_breach: report.first_breach,
    })
}

/// Qualify pre-parsed [`ParsedAtomisticFrame`] records in `O(F · N)` time via [`IncrementalQualifier`]
/// and emit a zero-coordinate `dev.lupine.simulator-comparison/v1` receipt plus optional `LPT2` bytes.
pub fn qualify_parsed_frames(
    raw_frames: &[ParsedAtomisticFrame],
    fmt: AtomisticFormat,
    input_path: &Path,
    cfg: &ByoQualifyConfig,
    capture_on_site: bool,
) -> Result<QualifiedTrajectoryOutput> {
    if raw_frames.is_empty() {
        bail!(
            "trajectory '{}' yielded 0 complete atomistic frames",
            input_path.display()
        );
    }
    let filename = input_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("trajectory")
        .to_owned();
    let has_calm_sidecar = cfg.calm_sidecar.is_some();
    let mut qualifier = IncrementalQualifier::new(QualifierConfig {
        filename,
        format: fmt,
        profile: cfg.profile.to_problem_profile(),
        simulator_label: cfg.simulator_label.clone(),
        model_label: cfg.model_label.clone(),
        comparison_id: cfg.comparison_id.clone(),
        calm_gamma_limit: cfg.calm_gamma_limit,
        min_distance_a: cfg.min_distance_a,
        neighbor_cutoff_a: 5.0,
        calm_sidecar: cfg.calm_sidecar.clone(),
        capture_on_site_frames: capture_on_site,
        actively_halted_child: cfg.actively_halted_child,
    });
    for frame in raw_frames {
        let mut owned = frame.clone();
        if has_calm_sidecar {
            owned.explicit_calm_gamma = None;
        }
        qualifier.push_frame(owned).map_err(|e| anyhow!("{e}"))?;
    }
    let report = qualifier
        .build_report(cfg.is_final, cfg.wall_ms)
        .map_err(|e| anyhow!("{e}"))?;
    finalize_qualification_report(report, capture_on_site)
}

/// Offline one-shot qualification of a complete `.extxyz`/`.xyz`, `.lammpstrj`/`.dump` (+ optional `log.lammps`),
/// or VASP `OUTCAR`/`POSCAR`/`CONTCAR`/`XDATCAR` file.
pub fn qualify_trajectory_file(
    input_path: &Path,
    thermo_path: Option<&Path>,
    cfg: &ByoQualifyConfig,
    capture_on_site: bool,
) -> Result<QualifiedTrajectoryOutput> {
    let t0 = Instant::now();
    let (fmt, frames) = lupine_atomistic::parse_atomistic_file(input_path, thermo_path)
        .map_err(|e| anyhow!("{e}"))?;
    let mut timed_cfg = cfg.clone();
    if timed_cfg.wall_ms <= 0.0 {
        timed_cfg.wall_ms = t0.elapsed().as_secs_f64() * 1000.0;
    }
    qualify_parsed_frames(&frames, fmt, input_path, &timed_cfg, capture_on_site)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lupine_atomistic::{
        merge_lammps_thermo_into_frames, parse_lammps_thermo_log, IncrementalTrajectoryReader,
    };
    use lupine_protocol::{UnifiedLptrajArchive, LPT2_MAGIC};
    use std::env;

    struct TempScratch {
        dir: PathBuf,
    }

    impl TempScratch {
        fn new(prefix: &str) -> Self {
            let base = env::temp_dir();
            let dir = base.join(format!("{prefix}-{}", uuid::Uuid::new_v4()));
            fs::create_dir_all(&dir).unwrap();
            Self { dir }
        }
    }

    impl Drop for TempScratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn extxyz_qualification_passes_privacy_schema_and_lpt2_roundtrip() {
        let scratch = TempScratch::new("lupine-byo-extxyz");
        let path = scratch.dir.join("mace_cu_relax.extxyz");
        let extxyz = r#"4
Lattice="3.615 0.0 0.0 0.0 3.615 0.0 0.0 0.0 3.615" Properties=species:S:1:pos:R:3:forces:R:3:calm_gamma:R:1 energy=-14.81234567 pbc="T T T"
Cu 0.050000 0.020000 0.010000 -1.250000 -0.450000 -0.200000 0.32
Cu 1.807500 1.807500 0.000000  0.450000  0.250000  0.050000 0.28
Cu 1.807500 0.000000 1.807500  0.400000  0.100000  0.100000 0.25
Cu 0.000000 1.807500 1.807500  0.400000  0.100000  0.050000 0.22
4
Lattice="3.615 0.0 0.0 0.0 3.615 0.0 0.0 0.0 3.615" Properties=species:S:1:pos:R:3:forces:R:3:calm_gamma:R:1 energy=-14.84511234 pbc="T T T"
Cu 0.015000 0.006000 0.002000 -0.220000 -0.080000 -0.030000 0.24
Cu 1.807500 1.807500 0.000000  0.080000  0.040000  0.010000 0.21
Cu 1.807500 0.000000 1.807500  0.070000  0.020000  0.010000 0.20
Cu 0.000000 1.807500 1.807500  0.070000  0.020000  0.010000 0.19
4
Lattice="3.615 0.0 0.0 0.0 3.615 0.0 0.0 0.0 3.615" Properties=species:S:1:pos:R:3:forces:R:3:calm_gamma:R:1 energy=-14.84998765 pbc="T T T"
Cu 0.001000 0.000500 0.000100 -0.012000 -0.004000 -0.001000 0.19
Cu 1.807500 1.807500 0.000000  0.004000  0.002000  0.000300 0.18
Cu 1.807500 0.000000 1.807500  0.004000  0.001000  0.000400 0.18
Cu 0.000000 1.807500 1.807500  0.004000  0.001000  0.000300 0.17
"#;
        fs::write(&path, extxyz).unwrap();

        let out = qualify_trajectory_file(&path, None, &ByoQualifyConfig::default(), true).unwrap();
        assert_valid_simulator_comparison_doc(&out.comparison_doc).unwrap();
        assert!(out.first_breach.is_none());
        assert_eq!(out.comparison_doc["simulator"], "mace");
        assert_eq!(out.comparison_doc["atom_count"], 4);
        assert_eq!(out.comparison_doc["system_formula"], "Cu4");
        assert_eq!(out.comparison_doc["ood_source"], "native_grace_calm");

        let lpt2 = out.lptraj_bytes.expect("LPT2 bytes encoded");
        assert_eq!(&lpt2[0..4], LPT2_MAGIC);
        assert!(lpt2.len().is_multiple_of(4));

        let arch = UnifiedLptrajArchive::from_bytes(&lpt2).expect("decode LPT2 archive");
        assert!(arch.header.is_lpt2());
        assert_eq!(arch.header.n_atoms, 4);
        assert_eq!(arch.header.n_passive_frames, 3);
        assert_eq!(arch.header.n_active_frames, 3);
        assert!(arch.header.has_t4_vectors());
        assert!(arch.header.has_calm_gamma());
        assert_eq!(
            arch.header.initial_sha256_hex,
            out.comparison_doc["initial_structure_commitment_sha256"]
                .as_str()
                .unwrap()
        );
    }

    #[test]
    fn lammpstrj_triclinic_scaled_and_thermo_log_merge_cleanly() {
        let scratch = TempScratch::new("lupine-byo-lmp");
        let dump_path = scratch.dir.join("sic_nve.lammpstrj");
        let log_path = scratch.dir.join("log.lammps");

        // Out-of-order atom IDs (2 then 1) + triclinic BOX BOUNDS xy xz yz + steps > 65535 (u64 LPT2)
        let dump = r#"ITEM: TIMESTEP
0
ITEM: NUMBER OF ATOMS
2
ITEM: BOX BOUNDS xy xz yz pp pp pp
0.0 4.50 0.15
0.0 4.36 0.00
0.0 4.36 0.00
ITEM: ATOMS id type xs ys zs fx fy fz
2 2 0.25 0.25 0.25 -0.30 -0.25 -0.10
1 1 0.00 0.00 0.00  0.30  0.25  0.10
ITEM: TIMESTEP
100000
ITEM: NUMBER OF ATOMS
2
ITEM: BOX BOUNDS xy xz yz pp pp pp
0.0 4.50 0.15
0.0 4.36 0.00
0.0 4.36 0.00
ITEM: ATOMS id type xs ys zs fx fy fz
1 1 0.01 0.01 0.00  0.12  0.10  0.04
2 2 0.24 0.24 0.25 -0.12 -0.10 -0.04
"#;
        let log_txt = r#"LAMMPS (29 Aug 2024)
mass 1 28.0855
mass 2 12.011
Step Time PotEng KinEng TotEng Press Pxy Pxz Pyz v_calm
0 0.000 -12.450123 0.150000 -12.300123 1200.0 -150.0 10.0 0.0 0.41
100000 100.000 -12.442987 0.143000 -12.299987 1180.0 -140.0 12.0 0.0 1.25
Loop time of 0.012 on 1 procs for 100000 steps with 2 atoms
"#;
        fs::write(&dump_path, dump).unwrap();
        fs::write(&log_path, log_txt).unwrap();

        let thermo = parse_lammps_thermo_log(log_txt);
        assert_eq!(thermo.type_to_z.get(&1), Some(&14));
        assert_eq!(thermo.type_to_z.get(&2), Some(&6));

        let (_, mut parsed_direct) =
            lupine_atomistic::parse_atomistic_file(&dump_path, None).unwrap();
        merge_lammps_thermo_into_frames(&mut parsed_direct, &thermo);
        assert_eq!(parsed_direct[1].step, 100_000);

        let cfg = ByoQualifyConfig {
            profile: ByoProblemProfile::MdNve,
            ..Default::default()
        };
        let out = qualify_trajectory_file(&dump_path, Some(&log_path), &cfg, true).unwrap();
        assert_valid_simulator_comparison_doc(&out.comparison_doc).unwrap();
        assert_eq!(out.comparison_doc["system_formula"], "CSi");
        assert_eq!(out.comparison_doc["problem_profile"], "md_nve");

        let p_frames = out.comparison_doc["passive_run"]["frames"]
            .as_array()
            .unwrap();
        assert_eq!(p_frames.len(), 2);
        assert_eq!(p_frames[1]["step"], 100_000);
        assert!((p_frames[0]["total_energy_ev"].as_f64().unwrap() - (-12.450123)).abs() < 1e-6);
        assert!((p_frames[1]["ood_score"].as_f64().unwrap() - 1.25).abs() < 1e-5);

        let lpt2 = out.lptraj_bytes.unwrap();
        assert_eq!(&lpt2[0..4], b"LPT2");
        assert!(lpt2.len().is_multiple_of(4));
        let arch = UnifiedLptrajArchive::from_bytes(&lpt2).expect("decode LPT2 archive");
        assert_eq!(arch.atomic_numbers, vec![14, 6]);
        assert_eq!(arch.passive_frames[1].step, 100_000);
        assert_eq!(arch.active_frames[1].step, 100_000);
    }

    #[test]
    fn vasp_outcar_and_single_frame_poscar_qualify_validly() {
        let scratch = TempScratch::new("lupine-byo-vasp");
        let outcar_path = scratch.dir.join("OUTCAR");
        let poscar_path = scratch.dir.join("POSCAR");

        let outcar = r#" vasp.6.4.2 20Jul23 (build) complex
   VRHFIN =Fe: d7 s1
   VRHFIN =O : s2p4
   ions per type =               1   1
   POTIM  =    1.5000

      direct lattice vectors                 reciprocal lattice vectors
     4.200000000  0.000000000  0.000000000     0.238095238  0.000000000  0.000000000
     0.000000000  4.200000000  0.000000000     0.000000000  0.238095238  0.000000000
     0.000000000  0.000000000  4.200000000     0.000000000  0.000000000  0.238095238
  in kB       15.20      15.20      15.20       0.00       0.00       0.00
 POSITION                                       TOTAL-FORCE (eV/Angst)
 -----------------------------------------------------------------------------------
      0.00000      0.00000      0.00000         0.420000      0.000000      0.000000
      2.05000      0.00000      0.00000        -0.420000      0.000000      0.000000
 -----------------------------------------------------------------------------------
  FREE ENERGIE OF THE ION-ELECTRON SYSTEM (eV)
  ---------------------------------------------------
  free  energy   TOTEN  =       -14.51234567 eV

 POSITION                                       TOTAL-FORCE (eV/Angst)
 -----------------------------------------------------------------------------------
      0.01500      0.00000      0.00000         0.018000      0.000000      0.000000
      2.03500      0.00000      0.00000        -0.018000      0.000000      0.000000
 -----------------------------------------------------------------------------------
  free  energy   TOTEN  =       -14.52509876 eV
"#;
        fs::write(&outcar_path, outcar).unwrap();
        let out = qualify_trajectory_file(&outcar_path, None, &ByoQualifyConfig::default(), true)
            .unwrap();
        assert_valid_simulator_comparison_doc(&out.comparison_doc).unwrap();
        assert_eq!(out.comparison_doc["simulator"], "vasp");
        assert_eq!(out.comparison_doc["system_formula"], "FeO");
        let lpt2 = out.lptraj_bytes.unwrap();
        assert_eq!(&lpt2[0..4], b"LPT2");
        assert!(lpt2.len().is_multiple_of(4));
        let arch = UnifiedLptrajArchive::from_bytes(&lpt2).unwrap();
        assert_eq!(arch.header.n_passive_frames, 2);

        // 1-frame POSCAR static structure -> duplicated into 2-frame static structural audit
        let poscar = r#"Rock-salt FeO static audit
1.0
4.30 0.00 0.00
0.00 4.30 0.00
0.00 0.00 4.30
Fe O
1 1
Direct
0.000000 0.000000 0.000000
0.500000 0.500000 0.500000
"#;
        fs::write(&poscar_path, poscar).unwrap();
        let pos_out =
            qualify_trajectory_file(&poscar_path, None, &ByoQualifyConfig::default(), true)
                .unwrap();
        assert_valid_simulator_comparison_doc(&pos_out.comparison_doc).unwrap();
        assert_eq!(
            pos_out.comparison_doc["passive_run"]["frames"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert_eq!(
            pos_out.comparison_doc["active_run"]["frames"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
    }

    #[test]
    fn incremental_reader_and_qualifier_tail_partial_frames_without_reparsing() {
        let scratch = TempScratch::new("lupine-byo-tail");
        let traj_path = scratch.dir.join("growing.extxyz");

        let frame1 = concat!(
            "2\n",
            "Lattice=\"5.0 0.0 0.0 0.0 5.0 0.0 0.0 0.0 5.0\" Properties=species:S:1:pos:R:3 energy=-6.10\n",
            "Si 0.0 0.0 0.0\n",
            "Si 2.35 0.0 0.0\n"
        );
        let frame2_half = concat!(
            "2\n",
            "Lattice=\"5.0 0.0 0.0 0.0 5.0 0.0 0.0 0.0 5.0\" Properties=species:S:1:pos:R:3 energy=-6.12\n",
            "Si 0.01 0.0"
        );
        let frame2_rest = " 0.0\nSi 2.34 0.0 0.0\n";

        fs::write(&traj_path, format!("{frame1}{frame2_half}")).unwrap();
        let mut reader = IncrementalTrajectoryReader::new(traj_path.clone(), None);
        let mut qualifier = IncrementalQualifier::new(QualifierConfig {
            filename: "growing.extxyz".to_owned(),
            ..QualifierConfig::default()
        });

        let (new_bytes, batch1) = reader.poll_file(true).unwrap();
        assert!(new_bytes);
        assert_eq!(batch1.len(), 1);
        for f in batch1 {
            qualifier.push_frame(f).unwrap();
        }
        assert_eq!(qualifier.frame_count(), 1);

        // Polling again before completion yields 0 new frames
        let (new_bytes_idle, batch_idle) = reader.poll_file(true).unwrap();
        assert!(!new_bytes_idle);
        assert!(batch_idle.is_empty());

        // Append remaining bytes of frame 2
        {
            use std::io::Write as _;
            let mut f = fs::OpenOptions::new()
                .append(true)
                .open(&traj_path)
                .unwrap();
            f.write_all(frame2_rest.as_bytes()).unwrap();
            f.flush().unwrap();
        }
        let (new_bytes2, batch2) = reader.poll_file(true).unwrap();
        assert!(new_bytes2);
        assert_eq!(batch2.len(), 1);
        assert!((f64::from(batch2[0].positions[0][0]) - 0.01).abs() < 1e-6);
        for f in batch2 {
            qualifier.push_frame(f).unwrap();
        }
        assert_eq!(qualifier.frame_count(), 2);

        let out = finalize_qualification_report(qualifier.build_report(true, 1.0).unwrap(), true)
            .unwrap();
        let lpt2 = out.lptraj_bytes.unwrap();
        assert_eq!(&lpt2[0..4], b"LPT2");
        let arch = UnifiedLptrajArchive::from_bytes(&lpt2).unwrap();
        assert_eq!(arch.header.n_passive_frames, 2);
    }

    #[test]
    fn lammpstrj_partial_frame_tailing_and_calm_gamma_breach_guard_work() {
        let scratch = TempScratch::new("lupine-byo-lmp-tail");
        let dump_path = scratch.dir.join("calm_breach.lammpstrj");

        let frame1 = concat!(
            "ITEM: TIMESTEP\n0\n",
            "ITEM: NUMBER OF ATOMS\n2\n",
            "ITEM: BOX BOUNDS pp pp pp\n0.0 6.0\n0.0 6.0\n0.0 6.0\n",
            "ITEM: ATOMS id element x y z fx fy fz calm_gamma\n",
            "1 Cu 0.0 0.0 0.0  0.10 0.0 0.0 0.45\n",
            "2 Cu 2.5 0.0 0.0 -0.10 0.0 0.0 0.42\n"
        );
        let frame2_partial = concat!(
            "ITEM: TIMESTEP\n5\n",
            "ITEM: NUMBER OF ATOMS\n2\n",
            "ITEM: BOX BOUNDS pp pp pp\n0.0 6.0\n0.0 6.0\n0.0 6.0\n",
            "ITEM: ATOMS id element x y z fx fy fz calm_gamma\n",
            "1 Cu 0.02 0.0 0.0  1.40 0.0 0.0 3.10\n",
            "2 Cu 2.48 0.0"
        );
        let frame2_finish = " 0.0 -1.40 0.0 0.0 2.95\n";

        fs::write(&dump_path, format!("{frame1}{frame2_partial}")).unwrap();
        let mut reader = IncrementalTrajectoryReader::new(dump_path.clone(), None);
        let (_, batch1) = reader.poll_file(true).unwrap();
        assert_eq!(batch1.len(), 1);

        {
            use std::io::Write as _;
            let mut f = fs::OpenOptions::new()
                .append(true)
                .open(&dump_path)
                .unwrap();
            f.write_all(frame2_finish.as_bytes()).unwrap();
            f.flush().unwrap();
        }
        let (_, batch2) = reader.poll_file(true).unwrap();
        assert_eq!(batch2.len(), 1);

        let all_frames: Vec<ParsedAtomisticFrame> = batch1.into_iter().chain(batch2).collect();
        let out = qualify_parsed_frames(
            &all_frames,
            AtomisticFormat::LammpsDump,
            &dump_path,
            &ByoQualifyConfig::default(),
            true,
        )
        .unwrap();
        assert_valid_simulator_comparison_doc(&out.comparison_doc).unwrap();
        let breach = out
            .first_breach
            .expect("CALM gamma 3.10 >= 2.50 must breach");
        assert_eq!(breach.step, 5);
        assert!(breach.ood_score >= 3.09);
        assert_eq!(
            out.comparison_doc["active_run"]["termination_reason"],
            "active_guard_halted_on_calm_ood_boundary"
        );
        let arch = UnifiedLptrajArchive::from_bytes(&out.lptraj_bytes.unwrap()).unwrap();
        assert!(arch.header.is_lpt2());
    }
}
