#![forbid(unsafe_code)]
//! `lupine-atomistic` — Unified pure-Rust atomistic chemistry, periodic triclinic MIC geometry,
//! `FP64` prewhitened Cholesky `.calm.json` sidecar OOD calibration, and `O(N)` incremental
//! multi-format trajectory parsers & physical/epistemic qualifier.
//!
//! Zero unsafe code, `wasm32-unknown-unknown`-clean, and minimal dependencies (`serde`,
//! `serde_json`, `sha2`).

pub mod calm;
pub mod cell;
pub mod elements;
pub mod ewald;
mod images;
pub mod isosurface;
pub mod metrology;
pub mod parsers;
pub mod qualifier;
pub mod rigid_ion;
pub mod topology;

pub use calm::{
    cordero_zbl_contact_ood_proxy, CalmFrameView, CalmSidecarModel, CALM_CALIBRATION_SCHEMA,
};
pub use cell::{
    analyze_neighbors_and_bonds, NeighborBondAnalysis, PeriodicCell, BOND_COVALENT_TOLERANCE,
    SKEWED_COSINE_THRESHOLD,
};
pub use elements::{
    atomic_number_by_symbol, atomic_number_from_mass_amu, cordero_covalent_radius_a, element_by_z,
    element_or_fallback, format_hill_formula, infer_lammps_type_map_from_script,
    zbl_energy_and_deriv, zbl_screening_length_a, zbl_universal_screening_phi, ElementSpec,
    BOHR_RADIUS_A, PERIODIC_TABLE, ZBL_SCREENING_PREFACTOR,
};
pub use ewald::{
    check_split, ewald_sum, ewald_sum_with_split, madelung_potential_v, EwaldError, EwaldSplit,
    EwaldSum, SplitCheck, COULOMB_EV_A,
};
pub use isosurface::{
    extract_isosurface_marching_tetrahedra, splat_atom_scalar_field, splat_ion_percolation_density,
    IsosurfaceMesh, TriclinicScalarGrid,
};
pub use metrology::{
    compute_rdf, measure_angle, measure_dihedral, measure_pair, measure_pair_coords,
    measure_pair_trajectory, AngleMeasurement, DihedralMeasurement, PairMeasurement, RdfCurve,
};
pub use parsers::{
    detect_atomistic_format, merge_lammps_thermo_into_frames, parse_atomistic_bytes,
    parse_atomistic_file, parse_lammps_thermo_log, split_vasp_floats, AtomisticFormat,
    IncrementalTrajectoryReader, LammpsThermoRow, ParsedAtomisticFrame, ParsedLammpsThermoLog,
    BAR_TO_GPA, EV_PER_A3_TO_GPA, KBAR_TO_GPA,
};
pub use qualifier::{
    assert_no_raw_coordinates_json, build_recommended_lupinectl_cmd,
    canonical_structure_commitment_sha256, compute_virial_stress_margin_gpa,
    evaluate_int64_stride_checks, fp32_ulp_mev_at_energy_ev, qualify_parsed_frames,
    qualify_trajectory_bytes, ActiveArmProvenance, IncrementalFrameAudit, IncrementalQualifier,
    Int64StrideCheck, OnSiteTrajectoryFrame, OodSource, OodSourceKind, ProblemProfile,
    PtxAttestationKind, QualificationReport, QualifierConfig, QualifyBreachEvent, SimulatorArm,
    SimulatorComparisonDoc, SimulatorFrame, SimulatorIntervention, SimulatorSummary,
    DEFAULT_CALM_GAMMA_CAUTION_LIMIT, DEFAULT_CALM_GAMMA_HALT_LIMIT, DEFAULT_MIN_PAIR_DISTANCE_A,
    FOUNDATION_INT32_STRIDE_CEILINGS, SIMULATOR_COMPARISON_SCHEMA, STRUCTURE_COMMITMENT_DOMAIN_V2,
};
pub use rigid_ion::{PairParameters, RigidIonError, RigidIonModel, RigidIonSum, RIGID_ION_SCHEMA};
pub use topology::{
    analyze_wigner_seitz, classify_local_crystal_phase, CrystalPhase, DefectRole, VacancySite,
    WignerSeitzResult, WIGNER_SEITZ_DISPLACED_SHELL_FRACTION,
};
