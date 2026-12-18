#![forbid(unsafe_code)]
//! Pure-Rust Bring-Your-Own-Experiment (BYOE) atomistic trajectory & structure
//! qualification adapter (`Lupine Desktop v0.9.0`).
//!
//! Delegates multi-format parsing, `O(N)` triclinic `PeriodicCell` spatial-hash
//! neighbor/bond analysis, Cordero/ZBL core-overlap & `.calm.json` OOD scoring,
//! `FP64` vs `FP32` `T4` erasure, counterfactual kinematic trust-region active guard,
//! `LPT2` (`dev.lupine.lptraj/v2`) binary trajectory encoding, and `lupinectl` CLI
//! prescriptions to [`lupine_atomistic`] and [`lupine_protocol`].

use crate::{
    molecule::{LPT1_MAGIC, LPT2_MAGIC, LptrajArchive},
    record,
    simulator::{SimulatorComparison, SimulatorSourceKind, is_simulator_comparison_json},
};
use lupine_atomistic::{
    AtomisticFormat, DEFAULT_CALM_GAMMA_HALT_LIMIT, DEFAULT_MIN_PAIR_DISTANCE_A,
    IncrementalQualifier, ParsedAtomisticFrame, QualifierConfig, build_recommended_lupinectl_cmd,
    detect_atomistic_format, parse_atomistic_bytes,
};
pub use lupine_atomistic::{
    FOUNDATION_INT32_STRIDE_CEILINGS, Int64StrideCheck, evaluate_int64_stride_checks,
    fp32_ulp_mev_at_energy_ev,
};
use lupine_protocol::verify_archive_sha256_against_comparison;

/// Supported native atomistic laboratory trajectory and structure formats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ByoFormat {
    ExtendedXyz,
    PlainXyz,
    LammpsDump,
    VaspOutcar,
    VaspPoscarXdatcar,
    LptrajBinary,
}

impl From<AtomisticFormat> for ByoFormat {
    fn from(fmt: AtomisticFormat) -> Self {
        match fmt {
            AtomisticFormat::ExtendedXyz => Self::ExtendedXyz,
            AtomisticFormat::PlainXyz => Self::PlainXyz,
            AtomisticFormat::LammpsDump => Self::LammpsDump,
            AtomisticFormat::VaspOutcar => Self::VaspOutcar,
            AtomisticFormat::VaspPoscarXdatcar => Self::VaspPoscarXdatcar,
        }
    }
}

impl ByoFormat {
    pub fn label(self) -> &'static str {
        match self {
            Self::ExtendedXyz => AtomisticFormat::ExtendedXyz.label(),
            Self::PlainXyz => AtomisticFormat::PlainXyz.label(),
            Self::LammpsDump => AtomisticFormat::LammpsDump.label(),
            Self::VaspOutcar => AtomisticFormat::VaspOutcar.label(),
            Self::VaspPoscarXdatcar => AtomisticFormat::VaspPoscarXdatcar.label(),
            Self::LptrajBinary => "Lupine On-Site Binary Trajectory (LPT1/LPT2 .lptraj)",
        }
    }

    pub fn simulator_id(self) -> &'static str {
        match self {
            Self::ExtendedXyz => AtomisticFormat::ExtendedXyz.default_simulator_id(),
            Self::PlainXyz => AtomisticFormat::PlainXyz.default_simulator_id(),
            Self::LammpsDump => AtomisticFormat::LammpsDump.default_simulator_id(),
            Self::VaspOutcar => AtomisticFormat::VaspOutcar.default_simulator_id(),
            Self::VaspPoscarXdatcar => AtomisticFormat::VaspPoscarXdatcar.default_simulator_id(),
            Self::LptrajBinary => "lupine-lptraj",
        }
    }

    pub fn simulator_version_label(self) -> &'static str {
        match self {
            Self::ExtendedXyz => AtomisticFormat::ExtendedXyz.default_simulator_version(),
            Self::PlainXyz => AtomisticFormat::PlainXyz.default_simulator_version(),
            Self::LammpsDump => AtomisticFormat::LammpsDump.default_simulator_version(),
            Self::VaspOutcar => AtomisticFormat::VaspOutcar.default_simulator_version(),
            Self::VaspPoscarXdatcar => {
                AtomisticFormat::VaspPoscarXdatcar.default_simulator_version()
            }
            Self::LptrajBinary => "BYOE Lupine Unified LPT1/LPT2 Binary Archive",
        }
    }
}

/// End-to-end verified BYOE qualification bundle ready for `SimulatorComparison`
/// charts, proof receipts, and 3D dual-arm `LPT1`/`LPT2` viewport rendering.
#[derive(Clone, Debug, PartialEq)]
pub struct QualifiedByoExperiment {
    pub format: ByoFormat,
    pub format_label: String,
    pub filename: String,
    pub comparison: SimulatorComparison,
    pub lptraj_bytes: Vec<u8>,
    pub archive: LptrajArchive,
    pub has_explicit_energy: bool,
    pub has_explicit_forces: bool,
    pub fp32_ulp_at_etot_mev: f64,
    pub int64_stride_checks: Vec<Int64StrideCheck>,
    pub diagnosis_headline: String,
    pub recommended_lupinectl_cmd: String,
}

fn file_basename_lower(filename: &str) -> String {
    filename
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(filename)
        .trim()
        .to_ascii_lowercase()
}

fn first_nonempty_trimmed_byte(bytes: &[u8]) -> Option<u8> {
    let slice = if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        &bytes[3..]
    } else {
        bytes
    };
    slice.iter().copied().find(|b| !b.is_ascii_whitespace())
}

/// Format a chemical formula using Hill order (`C`, `H`, alphabetical) when organic (`C` + `H`),
/// or species appearance order for inorganic alloys/crystals (preserving e.g. `Fe14Cr5Ni5`, `Li2S`).
pub fn format_chemical_formula(atomic_numbers: &[u8]) -> String {
    if atomic_numbers.is_empty() {
        return "Empty".to_owned();
    }
    let has_c = atomic_numbers.contains(&6);
    let has_h = atomic_numbers.contains(&1);
    if has_c && has_h {
        return lupine_atomistic::elements::format_hill_formula(atomic_numbers);
    }
    let mut order: Vec<u8> = Vec::new();
    let mut counts = std::collections::BTreeMap::<u8, usize>::new();
    for &z in atomic_numbers {
        if !counts.contains_key(&z) {
            order.push(z);
        }
        *counts.entry(z).or_insert(0) += 1;
    }
    let mut out = String::new();
    for z in order {
        let sym = lupine_atomistic::elements::element_or_fallback(z).symbol;
        let c = counts[&z];
        out.push_str(sym);
        if c > 1 {
            out.push_str(&c.to_string());
        }
    }
    out
}

/// Auto-detect the BYOE lab format from `filename` and raw file `bytes`.
pub fn detect_byo_format(filename: &str, bytes: &[u8]) -> Option<ByoFormat> {
    if bytes.starts_with(LPT1_MAGIC) || bytes.starts_with(LPT2_MAGIC) {
        return Some(ByoFormat::LptrajBinary);
    }
    let base = file_basename_lower(filename);
    if base.ends_with(".lptraj") {
        return Some(ByoFormat::LptrajBinary);
    }
    // Never intercept JSON comparison/study/receipt bundles, CSV/TSV tables, or LAMMPS input decks.
    if base.ends_with(".json")
        || base.ends_with(".csv")
        || base.ends_with(".tsv")
        || base.ends_with(".lmp")
        || base.ends_with(".lammps")
        || base.starts_with("in.")
        || matches!(first_nonempty_trimmed_byte(bytes), Some(b'{' | b'['))
        || is_simulator_comparison_json(bytes)
    {
        return None;
    }
    detect_atomistic_format(filename, bytes, false).map(ByoFormat::from)
}

/// Returns `true` when `(filename, bytes)` looks like a BYOE atomistic structure
/// or trajectory (`.extxyz`, `.xyz`, `.lammpstrj`, `.dump`, `OUTCAR`, `POSCAR`,
/// `CONTCAR`, `XDATCAR`, `.vasp`, or `LPT1`/`LPT2` `.lptraj`).
pub fn looks_like_byo_trajectory(filename: &str, bytes: &[u8]) -> bool {
    detect_byo_format(filename, bytes).is_some()
}

fn apply_species_formula(
    doc: &mut crate::simulator::SimulatorComparisonDoc,
    atomic_numbers: &[u8],
) {
    let custom_formula = format_chemical_formula(atomic_numbers);
    if doc.system_formula != custom_formula && !doc.system_formula.is_empty() {
        doc.problem_title = doc
            .problem_title
            .replace(&doc.system_formula, &custom_formula);
        doc.summary.headline = doc
            .summary
            .headline
            .replace(&doc.system_formula, &custom_formula);
        doc.system_formula = custom_formula;
    }
}

fn adaptive_cordero_min_distance_a(atomic_numbers: &[u8]) -> f64 {
    if atomic_numbers.len() < 2 {
        return DEFAULT_MIN_PAIR_DISTANCE_A;
    }
    let mut min_rcov = f64::INFINITY;
    let mut second_min_rcov = f64::INFINITY;
    for &z in atomic_numbers {
        let r = f64::from(lupine_atomistic::elements::cordero_covalent_radius_a(z));
        if r < min_rcov {
            second_min_rcov = min_rcov;
            min_rcov = r;
        } else if r < second_min_rcov {
            second_min_rcov = r;
        }
    }
    (0.60 * (min_rcov + second_min_rcov)).clamp(0.32, DEFAULT_MIN_PAIR_DISTANCE_A)
}

fn qualify_lptraj_binary(filename: &str, bytes: &[u8]) -> Result<QualifiedByoExperiment, String> {
    let archive = LptrajArchive::from_bytes(bytes)?;
    let pbc_mask = archive.header.pbc_mask;
    let is_lpt2 = archive.header.is_lpt2();
    let tag = if is_lpt2 { "LPT2" } else { "LPT1" };

    // If a standalone legacy LPT1 archive (12-byte SHA-256 prefix) matches one of the bundled
    // verified literature presets, pair it directly with its authoritative ground-truth receipt
    // rather than forging a hybrid SHA-256 from quantized u16 coordinates.
    if !is_lpt2 {
        for preset in crate::simulator::LiteraturePreset::ALL {
            if let Ok(comp) = SimulatorComparison::bundled_preset(preset)
                && comp.doc.atom_count == archive.header.n_atoms as usize
                && verify_archive_sha256_against_comparison(
                    &archive.header.initial_sha256_hex,
                    &comp.doc.initial_structure_commitment_sha256,
                )
                .is_ok()
            {
                let int64_stride_checks = evaluate_int64_stride_checks(comp.doc.atom_count);
                let e0 = comp
                    .doc
                    .passive_run
                    .frames
                    .first()
                    .map_or(0.0, |f| f.total_energy_ev);
                let fp32_ulp_at_etot_mev = fp32_ulp_mev_at_energy_ev(e0);
                let diagnosis_headline = comp.doc.summary.headline.clone();
                let recommended_lupinectl_cmd = build_recommended_lupinectl_cmd(
                    AtomisticFormat::ExtendedXyz,
                    filename,
                    DEFAULT_CALM_GAMMA_HALT_LIMIT,
                    DEFAULT_MIN_PAIR_DISTANCE_A,
                );
                return Ok(QualifiedByoExperiment {
                    format: ByoFormat::LptrajBinary,
                    format_label: ByoFormat::LptrajBinary.label().to_owned(),
                    filename: filename.to_owned(),
                    comparison: comp,
                    lptraj_bytes: bytes.to_vec(),
                    archive,
                    has_explicit_energy: true,
                    has_explicit_forces: true,
                    fp32_ulp_at_etot_mev,
                    int64_stride_checks,
                    diagnosis_headline,
                    recommended_lupinectl_cmd,
                });
            }
        }
    }

    let min_dist_a = adaptive_cordero_min_distance_a(&archive.atomic_numbers);
    let mut cfg = QualifierConfig {
        filename: filename.to_owned(),
        format: AtomisticFormat::ExtendedXyz,
        simulator_label: Some(format!(
            "BYOE Lupine {tag} Binary Archive (dev.lupine.lptraj/v{})",
            archive.header.version
        )),
        model_label: Some(format!("On-Site {tag} Dual-Arm Binary Trajectory Archive")),
        capture_on_site_frames: false,
        ..QualifierConfig::default()
    };
    cfg.calm_gamma_limit = DEFAULT_CALM_GAMMA_HALT_LIMIT;
    cfg.min_distance_a = min_dist_a;

    let mut qualifier = IncrementalQualifier::new(cfg);
    for (idx, kf) in archive.inner.passive_frames.iter().enumerate() {
        let positions = archive
            .inner
            .resolved_keyframe_positions(&archive.inner.passive_frames, idx);
        let cell = kf.cell.unwrap_or(archive.cell0);
        let explicit_calm_gamma = kf
            .calm_milli
            .as_ref()
            .map(|v| v.iter().map(|&m| f64::from(m) * 0.001).collect());
        let fmax_override_ev_a = if kf.f_mag_max_ev_a > 0.0 {
            Some(f64::from(kf.f_mag_max_ev_a))
        } else if kf.f_t4_max_ev_a > 0.0 {
            Some(f64::from(kf.f_t4_max_ev_a))
        } else {
            None
        };
        qualifier.push_frame(ParsedAtomisticFrame {
            step: kf.step,
            sim_time_fs: Some(kf.sim_time_fs),
            pbc_mask,
            cell,
            atomic_numbers: archive.atomic_numbers.clone(),
            positions,
            forces: None,
            energy_ev: None,
            stress_gpa_voigt6: None,
            explicit_calm_gamma,
            total_hamiltonian_ev: None,
            fmax_override_ev_a,
            measured_born_min_eigen_gpa: None,
            has_explicit_cell: true,
            comment_hint: String::new(),
        })?;
    }

    let mut report = qualifier.build_report(true, 0.0)?;
    apply_species_formula(&mut report.comparison_doc, &archive.atomic_numbers);

    // LPT2 headers carry the complete, exact 32-byte (64-hex) pre-quantization SHA-256 commitment
    // of frame 0; preserve that full 32-byte digest directly (never splicing a hybrid SHA-256).
    if is_lpt2 {
        let exact_sha = archive.header.initial_sha256_hex.clone();
        let prev_init = report
            .comparison_doc
            .initial_structure_commitment_sha256
            .clone();
        report.comparison_doc.initial_structure_commitment_sha256 = exact_sha.clone();
        if let Some(f0) = report.comparison_doc.passive_run.frames.first_mut() {
            f0.structure_commitment_sha256 = exact_sha.clone();
        }
        if report
            .comparison_doc
            .passive_run
            .final_structure_commitment_sha256
            == prev_init
            && report.comparison_doc.passive_run.frames.len() <= 1
        {
            report
                .comparison_doc
                .passive_run
                .final_structure_commitment_sha256 = exact_sha.clone();
        }
        if let Some(f0) = report.comparison_doc.active_run.frames.first_mut() {
            f0.structure_commitment_sha256 = exact_sha.clone();
        }
        if report
            .comparison_doc
            .active_run
            .final_structure_commitment_sha256
            == prev_init
            && report.comparison_doc.active_run.frames.len() <= 1
        {
            report
                .comparison_doc
                .active_run
                .final_structure_commitment_sha256 = exact_sha;
        }
    }

    // Fail-closed cryptographic commitment check against the decoded LPT1 (24-hex) or LPT2 (64-hex) header:
    // never splice or forge hybrid SHA-256 digests.
    verify_archive_sha256_against_comparison(
        &archive.header.initial_sha256_hex,
        &report.comparison_doc.initial_structure_commitment_sha256,
    )?;

    let diagnosis_headline = report.comparison_doc.summary.headline.clone();
    let json_bytes = record::serialize(&report.comparison_doc)?;
    let comparison = SimulatorComparison::from_json_bytes(
        &json_bytes,
        SimulatorSourceKind::ByoLocalTrajectory,
        None,
    )?;
    archive.verify_against_comparison(&comparison)?;

    let recommended_lupinectl_cmd = build_recommended_lupinectl_cmd(
        AtomisticFormat::ExtendedXyz,
        filename,
        DEFAULT_CALM_GAMMA_HALT_LIMIT,
        DEFAULT_MIN_PAIR_DISTANCE_A,
    );

    Ok(QualifiedByoExperiment {
        format: ByoFormat::LptrajBinary,
        format_label: ByoFormat::LptrajBinary.label().to_owned(),
        filename: filename.to_owned(),
        comparison,
        lptraj_bytes: bytes.to_vec(),
        archive,
        has_explicit_energy: false,
        has_explicit_forces: false,
        fp32_ulp_at_etot_mev: report.fp32_ulp_at_etot_mev,
        int64_stride_checks: report.int64_stride_checks,
        diagnosis_headline,
        recommended_lupinectl_cmd,
    })
}

/// Parse, physically/epistemically qualify, and dual-arm `LPT2`-encode a
/// Bring-Your-Own-Experiment trajectory or static structure file.
pub fn qualify_byo_experiment(
    filename: &str,
    bytes: &[u8],
) -> Result<QualifiedByoExperiment, String> {
    if bytes.is_empty() {
        return Err("BYOE input file is empty.".into());
    }
    let detected = detect_byo_format(filename, bytes).ok_or_else(|| {
        format!(
            "Could not auto-detect supported BYOE trajectory format for '{}' (supported: .extxyz, .xyz, .lammpstrj, .dump, OUTCAR, POSCAR/CONTCAR/XDATCAR, .vasp, .lptraj).",
            filename
        )
    })?;

    if detected == ByoFormat::LptrajBinary {
        return qualify_lptraj_binary(filename, bytes);
    }

    let (atomistic_fmt, frames) = parse_atomistic_bytes(filename, bytes)?;
    if frames.is_empty() {
        return Err(format!("No atomistic frames parsed from '{filename}'."));
    }
    let has_explicit_energy = frames.iter().any(|f| f.energy_ev.is_some());
    let has_explicit_forces = frames.iter().any(|f| f.forces.is_some());
    let was_single_frame = frames.len() == 1;
    let first_species = frames[0].atomic_numbers.clone();

    let min_dist_a = adaptive_cordero_min_distance_a(&first_species);
    let cfg = QualifierConfig {
        filename: filename.to_owned(),
        format: atomistic_fmt,
        min_distance_a: min_dist_a,
        capture_on_site_frames: true,
        ..QualifierConfig::default()
    };
    let mut qualifier = IncrementalQualifier::new(cfg);
    for frame in frames {
        qualifier.push_frame(frame)?;
    }

    let mut report = qualifier.build_report(true, 0.0)?;
    apply_species_formula(&mut report.comparison_doc, &first_species);
    if was_single_frame && report.first_breach.is_none() {
        report.comparison_doc.passive_run.termination_reason =
            "single_frame_structural_audit".to_owned();
        report.comparison_doc.active_run.termination_reason =
            "single_frame_structural_audit".to_owned();
    }

    let lptraj_bytes = report.encode_lpt2(64)?;
    let archive = LptrajArchive::from_bytes(&lptraj_bytes)?;
    let diagnosis_headline = report.comparison_doc.summary.headline.clone();

    let json_bytes = record::serialize(&report.comparison_doc)?;
    let comparison = SimulatorComparison::from_json_bytes(
        &json_bytes,
        SimulatorSourceKind::ByoLocalTrajectory,
        None,
    )?;
    archive.verify_against_comparison(&comparison)?;

    let format = ByoFormat::from(atomistic_fmt);
    Ok(QualifiedByoExperiment {
        format,
        format_label: format.label().to_owned(),
        filename: filename.to_owned(),
        comparison,
        lptraj_bytes,
        archive,
        has_explicit_energy,
        has_explicit_forces,
        fp32_ulp_at_etot_mev: report.fp32_ulp_at_etot_mev,
        int64_stride_checks: report.int64_stride_checks,
        diagnosis_headline,
        recommended_lupinectl_cmd: report.recommended_lupinectl_cmd,
    })
}

// ---------------------------------------------------------------------------
// Built-In Realistic 7-Frame, 24-Atom Fe14Cr5Ni5 Stainless-Steel Lab Fixture
// ---------------------------------------------------------------------------

const SAMPLE_LAB_EXTXYZ_NAME: &str = "fe_cr_ni_vacancy_hop_lab.extxyz";

const SAMPLE_LAB_EXTXYZ_BODY: &str = "\
24
Lattice=\"7.16 0.0 0.0 0.0 7.16 0.0 0.0 0.0 7.16\" Properties=species:S:1:pos:R:3:forces:R:3 energy=-184320.512400 pbc=\"T T T\" Time=0.0
Fe 0.0400 0.0400 0.0000  0.8500  0.8500  0.0000
Fe 3.5800 3.5800 0.0000 -0.1200 -0.1200  0.0000
Fe 1.7900 0.0000 1.7900 -0.0600  0.0400 -0.0500
Fe 0.0000 1.7900 1.7900  0.0400 -0.0600 -0.0500
Fe 3.5800 0.0000 0.0000 -0.0800  0.0200  0.0000
Fe 5.3700 0.0000 1.7900  0.0300  0.0100 -0.0200
Fe 3.5800 1.7900 1.7900 -0.0900 -0.0400  0.0600
Fe 0.0000 3.5800 0.0000  0.0200 -0.0800  0.0000
Fe 1.7900 3.5800 1.7900 -0.0400 -0.0900  0.0600
Fe 0.0000 5.3700 1.7900  0.0100  0.0300 -0.0200
Fe 0.0000 0.0000 3.5800 -0.0300 -0.0300  0.0500
Fe 1.7900 1.7900 3.5800 -0.0700 -0.0700  0.0800
Fe 1.7900 0.0000 5.3700 -0.0200  0.0200  0.0300
Fe 0.0000 1.7900 5.3700  0.0200 -0.0200  0.0300
Cr 5.3700 1.7900 0.0000  0.0500 -0.0400  0.0000
Cr 1.7900 5.3700 0.0000 -0.0400  0.0500  0.0000
Cr 5.3700 5.3700 0.0000 -0.0300 -0.0300  0.0000
Cr 3.5800 0.0000 3.5800  0.0200  0.0000 -0.0300
Cr 0.0000 3.5800 3.5800  0.0000  0.0200 -0.0300
Ni 5.3700 3.5800 1.7900 -0.0500 -0.0200 -0.0100
Ni 3.5800 5.3700 1.7900 -0.0200 -0.0500 -0.0100
Ni 5.3700 1.7900 3.5800 -0.0300  0.0100 -0.0200
Ni 1.7900 5.3700 3.5800  0.0100 -0.0300 -0.0200
Ni 3.5800 3.5800 3.5800 -0.0400 -0.0400 -0.0500
24
Lattice=\"7.16 0.0 0.0 0.0 7.16 0.0 0.0 0.0 7.16\" Properties=species:S:1:pos:R:3:forces:R:3 energy=-184320.428100 pbc=\"T T T\" Time=1.0
Fe 0.4600 0.4600 0.0050  1.1200  1.1200  0.0200
Fe 3.5800 3.5800 0.0000 -0.1500 -0.1500  0.0000
Fe 1.7920 0.0020 1.7920 -0.0800  0.0500 -0.0600
Fe 0.0020 1.7920 1.7920  0.0500 -0.0800 -0.0600
Fe 3.5800 0.0000 0.0000 -0.0700  0.0200  0.0000
Fe 5.3700 0.0000 1.7900  0.0300  0.0100 -0.0200
Fe 3.5810 1.7910 1.7910 -0.1100 -0.0500  0.0700
Fe 0.0000 3.5800 0.0000  0.0200 -0.0700  0.0000
Fe 1.7910 3.5810 1.7910 -0.0500 -0.1100  0.0700
Fe 0.0000 5.3700 1.7900  0.0100  0.0300 -0.0200
Fe 0.0000 0.0000 3.5800 -0.0300 -0.0300  0.0400
Fe 1.7900 1.7900 3.5800 -0.0800 -0.0800  0.0900
Fe 1.7900 0.0000 5.3700 -0.0200  0.0200  0.0300
Fe 0.0000 1.7900 5.3700  0.0200 -0.0200  0.0300
Cr 5.3700 1.7900 0.0000  0.0500 -0.0400  0.0000
Cr 1.7900 5.3700 0.0000 -0.0400  0.0500  0.0000
Cr 5.3700 5.3700 0.0000 -0.0300 -0.0300  0.0000
Cr 3.5800 0.0000 3.5800  0.0200  0.0000 -0.0300
Cr 0.0000 3.5800 3.5800  0.0000  0.0200 -0.0300
Ni 5.3700 3.5800 1.7900 -0.0500 -0.0200 -0.0100
Ni 3.5800 5.3700 1.7900 -0.0200 -0.0500 -0.0100
Ni 5.3700 1.7900 3.5800 -0.0300  0.0100 -0.0200
Ni 1.7900 5.3700 3.5800  0.0100 -0.0300 -0.0200
Ni 3.5800 3.5800 3.5800 -0.0400 -0.0400 -0.0500
24
Lattice=\"7.16 0.0 0.0 0.0 7.16 0.0 0.0 0.0 7.16\" Properties=species:S:1:pos:R:3:forces:R:3 energy=-184319.962400 pbc=\"T T T\" Time=2.0
Fe 0.9100 0.9100 0.0100  0.1800  0.1800  0.0100
Fe 3.5810 3.5810 0.0000 -0.2100 -0.2100  0.0000
Fe 1.7960 -0.0040 1.7960 -0.1400  0.0900 -0.1100
Fe -0.0040 1.7960 1.7960  0.0900 -0.1400 -0.1100
Fe 3.5800 0.0000 0.0000 -0.0600  0.0200  0.0000
Fe 5.3700 0.0000 1.7900  0.0300  0.0100 -0.0200
Fe 3.5840 1.7930 1.7930 -0.1500 -0.0800  0.1000
Fe 0.0000 3.5800 0.0000  0.0200 -0.0600  0.0000
Fe 1.7930 3.5840 1.7930 -0.0800 -0.1500  0.1000
Fe 0.0000 5.3700 1.7900  0.0100  0.0300 -0.0200
Fe 0.0000 0.0000 3.5800 -0.0200 -0.0200  0.0400
Fe 1.7900 1.7900 3.5810 -0.1000 -0.1000  0.1200
Fe 1.7900 0.0000 5.3700 -0.0200  0.0200  0.0300
Fe 0.0000 1.7900 5.3700  0.0200 -0.0200  0.0300
Cr 5.3700 1.7900 0.0000  0.0500 -0.0400  0.0000
Cr 1.7900 5.3700 0.0000 -0.0400  0.0500  0.0000
Cr 5.3700 5.3700 0.0000 -0.0300 -0.0300  0.0000
Cr 3.5800 0.0000 3.5800  0.0200  0.0000 -0.0300
Cr 0.0000 3.5800 3.5800  0.0000  0.0200 -0.0300
Ni 5.3700 3.5800 1.7900 -0.0500 -0.0200 -0.0100
Ni 3.5800 5.3700 1.7900 -0.0200 -0.0500 -0.0100
Ni 5.3700 1.7900 3.5800 -0.0300  0.0100 -0.0200
Ni 1.7900 5.3700 3.5800  0.0100 -0.0300 -0.0200
Ni 3.5800 3.5800 3.5800 -0.0400 -0.0400 -0.0500
24
Lattice=\"7.16 0.0 0.0 0.0 7.16 0.0 0.0 0.0 7.16\" Properties=species:S:1:pos:R:3:forces:R:3 energy=-184320.285200 pbc=\"T T T\" Time=3.0
Fe 1.4400 1.4400 0.0080 -1.4500 -1.4500 -0.0200
Fe 3.5830 3.5830 0.0000  0.3400  0.3400  0.0000
Fe 1.7930 -0.0020 1.7930 -0.0900  0.0600 -0.0700
Fe -0.0020 1.7930 1.7930  0.0600 -0.0900 -0.0700
Fe 3.5800 0.0000 0.0000 -0.0500  0.0200  0.0000
Fe 5.3700 0.0000 1.7900  0.0300  0.0100 -0.0200
Fe 3.5820 1.7920 1.7920 -0.1200 -0.0600  0.0800
Fe 0.0000 3.5800 0.0000  0.0200 -0.0500  0.0000
Fe 1.7920 3.5820 1.7920 -0.0600 -0.1200  0.0800
Fe 0.0000 5.3700 1.7900  0.0100  0.0300 -0.0200
Fe 0.0000 0.0000 3.5800 -0.0200 -0.0200  0.0300
Fe 1.7900 1.7900 3.5800 -0.0700 -0.0700  0.0800
Fe 1.7900 0.0000 5.3700 -0.0200  0.0200  0.0300
Fe 0.0000 1.7900 5.3700  0.0200 -0.0200  0.0300
Cr 5.3700 1.7900 0.0000  0.0500 -0.0400  0.0000
Cr 1.7900 5.3700 0.0000 -0.0400  0.0500  0.0000
Cr 5.3700 5.3700 0.0000 -0.0300 -0.0300  0.0000
Cr 3.5800 0.0000 3.5800  0.0200  0.0000 -0.0300
Cr 0.0000 3.5800 3.5800  0.0000  0.0200 -0.0300
Ni 5.3700 3.5800 1.7900 -0.0500 -0.0200 -0.0100
Ni 3.5800 5.3700 1.7900 -0.0200 -0.0500 -0.0100
Ni 5.3700 1.7900 3.5800 -0.0300  0.0100 -0.0200
Ni 1.7900 5.3700 3.5800  0.0100 -0.0300 -0.0200
Ni 3.5800 3.5800 3.5800 -0.0400 -0.0400 -0.0500
24
Lattice=\"7.16 0.0 0.0 0.0 7.16 0.0 0.0 0.0 7.16\" Properties=species:S:1:pos:R:3:forces:R:3 energy=-184318.412400 pbc=\"T T T\" Time=4.0
Fe 2.6600 2.6600 0.0000 -8.9500 -8.9500  0.0000
Fe 3.5934 3.5934 0.0000  8.8000  8.8000  0.0000
Fe 1.7920 0.0000 1.7920 -0.1800  0.1200 -0.1400
Fe 0.0000 1.7920 1.7920  0.1200 -0.1800 -0.1400
Fe 3.5840 -0.0040 0.0000  0.2200 -0.1400  0.0000
Fe 5.3700 0.0000 1.7900  0.0300  0.0100 -0.0200
Fe 3.5910 1.7960 1.7960  0.4200 -0.3100  0.2500
Fe -0.0040 3.5840 0.0000 -0.1400  0.2200  0.0000
Fe 1.7960 3.5910 1.7960 -0.3100  0.4200  0.2500
Fe 0.0000 5.3700 1.7900  0.0100  0.0300 -0.0200
Fe 0.0000 0.0000 3.5800 -0.0200 -0.0200  0.0300
Fe 1.7900 1.7900 3.5820 -0.1100 -0.1100  0.1400
Fe 1.7900 0.0000 5.3700 -0.0200  0.0200  0.0300
Fe 0.0000 1.7900 5.3700  0.0200 -0.0200  0.0300
Cr 5.3700 1.7900 0.0000  0.0500 -0.0400  0.0000
Cr 1.7900 5.3700 0.0000 -0.0400  0.0500  0.0000
Cr 5.3720 5.3720 0.0000  0.1400  0.1400  0.0000
Cr 3.5800 0.0000 3.5800  0.0200  0.0000 -0.0300
Cr 0.0000 3.5800 3.5800  0.0000  0.0200 -0.0300
Ni 5.3700 3.5800 1.7900 -0.0500 -0.0200 -0.0100
Ni 3.5800 5.3700 1.7900 -0.0200 -0.0500 -0.0100
Ni 5.3700 1.7900 3.5800 -0.0300  0.0100 -0.0200
Ni 1.7900 5.3700 3.5800  0.0100 -0.0300 -0.0200
Ni 3.5800 3.5800 3.5800 -0.0600 -0.0600 -0.0800
24
Lattice=\"7.16 0.0 0.0 0.0 7.16 0.0 0.0 0.0 7.16\" Properties=species:S:1:pos:R:3:forces:R:3 energy=-184320.523000 pbc=\"T T T\" Time=5.0
Fe 1.9100 1.9100 0.0040 -0.9200 -0.9200 -0.0100
Fe 3.5840 3.5840 0.0000  0.3100  0.3100  0.0000
Fe 1.7910 0.0000 1.7910 -0.0500  0.0300 -0.0400
Fe 0.0000 1.7910 1.7910  0.0300 -0.0500 -0.0400
Fe 3.5800 0.0000 0.0000 -0.0400  0.0100  0.0000
Fe 5.3700 0.0000 1.7900  0.0200  0.0100 -0.0100
Fe 3.5810 1.7910 1.7910 -0.0600 -0.0300  0.0400
Fe 0.0000 3.5800 0.0000  0.0100 -0.0400  0.0000
Fe 1.7910 3.5810 1.7910 -0.0300 -0.0600  0.0400
Fe 0.0000 5.3700 1.7900  0.0100  0.0200 -0.0100
Fe 0.0000 0.0000 3.5800 -0.0200 -0.0200  0.0200
Fe 1.7900 1.7900 3.5800 -0.0400 -0.0400  0.0500
Fe 1.7900 0.0000 5.3700 -0.0100  0.0100  0.0200
Fe 0.0000 1.7900 5.3700  0.0100 -0.0100  0.0200
Cr 5.3700 1.7900 0.0000  0.0300 -0.0200  0.0000
Cr 1.7900 5.3700 0.0000 -0.0200  0.0300  0.0000
Cr 5.3700 5.3700 0.0000 -0.0200 -0.0200  0.0000
Cr 3.5800 0.0000 3.5800  0.0100  0.0000 -0.0200
Cr 0.0000 3.5800 3.5800  0.0000  0.0100 -0.0200
Ni 5.3700 3.5800 1.7900 -0.0300 -0.0100 -0.0100
Ni 3.5800 5.3700 1.7900 -0.0100 -0.0300 -0.0100
Ni 5.3700 1.7900 3.5800 -0.0200  0.0100 -0.0100
Ni 1.7900 5.3700 3.5800  0.0100 -0.0200 -0.0100
Ni 3.5800 3.5800 3.5800 -0.0200 -0.0200 -0.0300
24
Lattice=\"7.16 0.0 0.0 0.0 7.16 0.0 0.0 0.0 7.16\" Properties=species:S:1:pos:R:3:forces:R:3 energy=-184320.524000 pbc=\"T T T\" Time=6.0
Fe 1.8350 1.8350 0.0020 -0.3200 -0.3200  0.0000
Fe 3.5810 3.5810 0.0000  0.0900  0.0900  0.0000
Fe 1.7900 0.0000 1.7900 -0.0200  0.0100 -0.0200
Fe 0.0000 1.7900 1.7900  0.0100 -0.0200 -0.0200
Fe 3.5800 0.0000 0.0000 -0.0200  0.0100  0.0000
Fe 5.3700 0.0000 1.7900  0.0100  0.0100 -0.0100
Fe 3.5800 1.7900 1.7900 -0.0300 -0.0100  0.0200
Fe 0.0000 3.5800 0.0000  0.0100 -0.0200  0.0000
Fe 1.7900 3.5800 1.7900 -0.0100 -0.0300  0.0200
Fe 0.0000 5.3700 1.7900  0.0100  0.0100 -0.0100
Fe 0.0000 0.0000 3.5800 -0.0100 -0.0100  0.0100
Fe 1.7900 1.7900 3.5800 -0.0200 -0.0200  0.0200
Fe 1.7900 0.0000 5.3700 -0.0100  0.0100  0.0100
Fe 0.0000 1.7900 5.3700  0.0100 -0.0100  0.0100
Cr 5.3700 1.7900 0.0000  0.0200 -0.0100  0.0000
Cr 1.7900 5.3700 0.0000 -0.0100  0.0200  0.0000
Cr 5.3700 5.3700 0.0000 -0.0100 -0.0100  0.0000
Cr 3.5800 0.0000 3.5800  0.0100  0.0000 -0.0100
Cr 0.0000 3.5800 3.5800  0.0000  0.0100 -0.0100
Ni 5.3700 3.5800 1.7900 -0.0100 -0.0100  0.0000
Ni 3.5800 5.3700 1.7900 -0.0100 -0.0100  0.0000
Ni 5.3700 1.7900 3.5800 -0.0100  0.0000 -0.0100
Ni 1.7900 5.3700 3.5800  0.0000 -0.0100 -0.0100
Ni 3.5800 3.5800 3.5800 -0.0100 -0.0100 -0.0100
";

/// Returns `("fe_cr_ni_vacancy_hop_lab.extxyz", <7-frame 24-atom Fe14Cr5Ni5 extxyz>)`
/// demonstrating extensive `FP32` ULP step erasure (`~15.6 meV` at `-184,320.51 eV`),
/// frame-4 `<110>` recoil close-contact overshoot (`r_min ≈ 1.32 Å`), non-conservative
/// mechanical work defect, and dual-arm `LPT2` Active Guard recovery.
pub fn sample_lab_extxyz_fixture() -> (&'static str, &'static str) {
    (SAMPLE_LAB_EXTXYZ_NAME, SAMPLE_LAB_EXTXYZ_BODY)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simulator::{ActiveArmProvenance, OodSourceKind, assert_no_raw_coordinates};
    use serde_json::Value;

    #[test]
    fn sample_lab_extxyz_fixture_qualifies_and_round_trips_lpt2() {
        let (name, body) = sample_lab_extxyz_fixture();
        assert!(looks_like_byo_trajectory(name, body.as_bytes()));

        let q = qualify_byo_experiment(name, body.as_bytes()).expect("fixture must qualify");
        assert_eq!(q.format, ByoFormat::ExtendedXyz);
        assert!(q.has_explicit_energy);
        assert!(q.has_explicit_forces);
        assert!((q.fp32_ulp_at_etot_mev - 15.625).abs() < 0.05);
        assert_eq!(&q.lptraj_bytes[0..4], b"LPT2");
        assert!(q.lptraj_bytes.len() >= 64);
        assert_eq!(q.lptraj_bytes.len() % 4, 0);

        let doc = &q.comparison.doc;
        assert_eq!(doc.atom_count, 24);
        assert_eq!(doc.system_formula, "Fe14Cr5Ni5");
        assert_eq!(doc.passive_run.frames.len(), 7);
        assert!(
            doc.active_run.frames.len() >= 2 && doc.active_run.frames.len() <= 7,
            "active guard soft-halts at trust boundary without fabricating continuation frames"
        );
        assert!(doc.raw_coordinates_retained_on_site);
        assert_eq!(
            doc.active_arm_provenance,
            Some(ActiveArmProvenance::CounterfactualKinematicProjection)
        );
        assert_eq!(doc.ood_source, Some(OodSourceKind::CorderoZblContactProxy));

        let json_val: Value =
            serde_json::from_slice(&q.comparison.raw_json).expect("valid canonical JSON");
        assert_no_raw_coordinates(&json_val, "$").expect("zero raw coordinates in JSON");

        let p4 = &doc.passive_run.frames[4];
        assert!(
            (p4.r_min_a - 1.32).abs() < 0.02,
            "expected r_min ~ 1.32 A, got {}",
            p4.r_min_a
        );
        assert!(p4.flags.iter().any(|f| f == "close_contact_core_overlap"));
        assert!(doc.passive_run.t4_erased_step_count >= 1);

        assert_eq!(doc.active_run.t4_erased_step_count, 0);
        assert_eq!(doc.active_run.peak_t4_step_erasure_mev, 0.0);
        assert!(doc.active_run.min_pair_distance_a >= 1.45);
        assert!(!doc.active_run.interventions.is_empty());

        let decoded =
            LptrajArchive::from_bytes(&q.lptraj_bytes).expect("LPT2 binary round-trip must pass");
        assert!(decoded.header.is_lpt2());
        assert_eq!(decoded, q.archive);
        decoded
            .verify_against_comparison(&q.comparison)
            .expect("LPT2 full 32-byte SHA-256 commitment must match comparison");

        // Verify valid lupinectl qualify & exec --watch CLI prescription (never invalid `exec --input`).
        assert!(
            q.recommended_lupinectl_cmd
                .contains("lupinectl qualify --input fe_cr_ni_vacancy_hop_lab.extxyz")
        );
        assert!(
            q.recommended_lupinectl_cmd
                .contains("lupinectl exec --watch")
        );
        assert!(
            !q.recommended_lupinectl_cmd
                .contains("lupinectl exec --input")
        );
    }

    #[test]
    fn covalent_h2_h2o_and_sic_bonds_do_not_trigger_false_ood_alarms() {
        let h2_xyz = "2\nH2 equilibrium bond 0.74 A\nH 0.0 0.0 0.0\nH 0.74 0.0 0.0\n";
        let q_h2 = qualify_byo_experiment("h2.xyz", h2_xyz.as_bytes()).expect("H2 qualifies");
        assert!(
            q_h2.comparison.peak_calm_or_ood_score() < 1.0,
            "equilibrium H2 (0.74 A) must NOT trigger Cordero/ZBL OOD false alarm, got {}",
            q_h2.comparison.peak_calm_or_ood_score()
        );

        let h2o_xyz = "\
3
Water monomer single-point audit
O  0.0000  0.0000  0.1173
H  0.0000  0.7572 -0.4692
H  0.0000 -0.7572 -0.4692
";
        let q_h2o =
            qualify_byo_experiment("h2o_single.xyz", h2o_xyz.as_bytes()).expect("H2O qualifies");
        assert_eq!(q_h2o.format, ByoFormat::PlainXyz);
        assert!(q_h2o.comparison.peak_calm_or_ood_score() < 1.0);
        assert_eq!(
            q_h2o.comparison.doc.passive_run.termination_reason,
            "single_frame_structural_audit"
        );

        let sic_xyz = "\
2
SiC equilibrium covalent bond 1.89 A
Si 0.0000 0.0000 0.0000
C  1.8900 0.0000 0.0000
";
        let q_sic = qualify_byo_experiment("sic.xyz", sic_xyz.as_bytes()).expect("SiC qualifies");
        assert!(q_sic.comparison.peak_calm_or_ood_score() < 1.0);
        assert_eq!(
            q_sic.comparison.doc.passive_run.termination_reason,
            "single_frame_structural_audit"
        );
    }

    #[test]
    fn lammps_triclinic_large_u64_step_and_vasp_formats_qualify() {
        let dump = "\
ITEM: TIMESTEP
0
ITEM: NUMBER OF ATOMS
3
ITEM: BOX BOUNDS xy xz yz pp pp pp
0.0 9.5 1.0
0.0 8.25 0.5
0.0 8.0 0.25
ITEM: ATOMS id element xs ys zs fx fy fz c_pe c_calm
3 Fe 0.50 0.50 0.50  0.01 -0.02  0.00 -4.120 0.24
1 Cu 0.00 0.00 0.00 -0.10  0.05  0.00 -3.540 0.20
2 Si 0.30 0.00 0.00  0.09 -0.03  0.00 -4.630 0.22
ITEM: TIMESTEP
100000
ITEM: NUMBER OF ATOMS
3
ITEM: BOX BOUNDS xy xz yz pp pp pp
0.0 9.5 1.0
0.0 8.25 0.5
0.0 8.0 0.25
ITEM: ATOMS id element xs ys zs fx fy fz c_pe c_calm
2 Si 0.16 0.00 0.00  6.20  0.00  0.00 -2.910 3.10
3 Fe 0.51 0.50 0.50  0.02 -0.01  0.00 -4.115 0.26
1 Cu 0.00 0.00 0.00 -6.22  0.01  0.00 -2.850 3.20
";
        let q = qualify_byo_experiment("cascade.lammpstrj", dump.as_bytes())
            .expect("triclinic unsorted LAMMPS dump with step > 65,535 must qualify");
        assert_eq!(q.format, ByoFormat::LammpsDump);
        assert_eq!(q.archive.atomic_numbers, vec![29, 14, 26]);
        assert_eq!(q.comparison.doc.system_formula, "CuSiFe");
        assert_eq!(
            q.archive.cell0,
            [8.0, 0.0, 0.0, 1.0, 8.0, 0.0, 0.5, 0.25, 8.0]
        );
        // LPT2 preserves exact u64 step = 100,000 (> u16::MAX 65,535)!
        assert_eq!(q.archive.inner.passive_frames[1].step, 100_000);
        assert_eq!(
            q.comparison.doc.ood_source,
            Some(OodSourceKind::NativeGraceCalm)
        );

        let xdatcar = "\
Li2S AIMD
 1.0
 5.72 0.00 0.00
 0.00 5.72 0.00
 0.00 0.00 5.72
 Li S
 2 1
Direct configuration=     1
 0.25 0.25 0.25
 0.75 0.75 0.75
 0.00 0.00 0.00
Direct configuration=     2
 0.26 0.25 0.25
 0.74 0.75 0.75
 0.00 0.00 0.00
";
        let qx =
            qualify_byo_experiment("XDATCAR", xdatcar.as_bytes()).expect("XDATCAR must qualify");
        assert_eq!(qx.format, ByoFormat::VaspPoscarXdatcar);
        assert_eq!(qx.comparison.doc.system_formula, "Li2S");
    }

    #[test]
    fn standalone_lpt2_and_lpt1_lptraj_requalify_without_hybrid_sha_hack() {
        let (name, body) = sample_lab_extxyz_fixture();
        let q0 = qualify_byo_experiment(name, body.as_bytes()).expect("fixture qualifies");
        assert_eq!(&q0.lptraj_bytes[0..4], b"LPT2");

        let q_re = qualify_byo_experiment("saved_run.lptraj", &q0.lptraj_bytes)
            .expect("standalone LPT2 .lptraj must re-qualify directly");
        assert_eq!(q_re.format, ByoFormat::LptrajBinary);
        assert_eq!(q_re.comparison.doc.atom_count, 24);
        assert_eq!(q_re.comparison.doc.system_formula, "Fe14Cr5Ni5");
        assert_eq!(
            q_re.comparison.doc.initial_structure_commitment_sha256,
            q0.comparison.doc.initial_structure_commitment_sha256
        );
        q_re.archive
            .verify_against_comparison(&q_re.comparison)
            .expect("re-qualified LPT2 archive must verify full 32-byte SHA-256");

        // Also verify standalone opening of a committed LPT1 research .lptraj archive!
        let bundled_lpt1 = crate::molecule::load_bundled_preset_lptraj(
            crate::simulator::LiteraturePreset::TorchSimCantorHeaRelax,
        )
        .expect("bundled Cantor LPT1 .lptraj bytes exist");
        assert_eq!(&bundled_lpt1[0..4], b"LPT1");
        let q_lpt1 = qualify_byo_experiment("cantor_standalone.lptraj", bundled_lpt1)
            .expect("bundled LPT1 .lptraj must open standalone");
        q_lpt1
            .archive
            .verify_against_comparison(&q_lpt1.comparison)
            .expect("bundled LPT1 commitment prefix must align without fake hybrid SHA");

        assert!(!looks_like_byo_trajectory(
            "cantor.lupine.json",
            &q0.comparison.raw_json
        ));
        assert!(!looks_like_byo_trajectory(
            "pairs.csv",
            b"frame_ev,base_ev\n-100.12,-100.00\n"
        ));
    }
}
