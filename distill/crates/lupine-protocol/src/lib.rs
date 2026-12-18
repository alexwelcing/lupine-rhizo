#![forbid(unsafe_code)]
//! Pure-Rust protocol primitives shared across native tools, desktop viewers,
//! and `wasm32-unknown-unknown` browser verification:
//! - [`codec`]: Base64, Base64URL, hex encoding/decoding, and 4-byte alignment (`pad4`).
//! - [`commitment`]: Canonical `lupine-structure-v2` SHA-256 atomic geometry commitments.
//! - [`privacy`]: Superset raw-coordinate & capability-secret leak validator.
//! - [`comparison`]: `dev.lupine.simulator-comparison/v1` schema types, provenance enums, and validation.
//! - [`lptraj`]: Unified `LPT1` and `LPT2` scale binary trajectory encoder, decoder, and `O(N)` interpolator.
//! - [`durable_kernels`]: Exact IEEE-754 reference evaluators for the 4 allowlisted durable computation kernels.
//! - [`ipi`]: Binary `i-PI` socket wire protocol, atomic unit conversions, and live WebSocket steering messages.

pub mod codec;
pub mod commitment;
pub mod comparison;
pub mod durable_kernels;
pub mod ipi;
pub mod lptraj;
pub mod privacy;

pub use codec::{
    decode_base64_any, encode_base64, encode_base64url_nopad, hex_decode_exact, hex_decode_prefix,
    hex_encode, is_lower_hex64, pad4,
};
pub use commitment::{
    canonical_structure_commitment_sha256, canonical_structure_commitment_sha256_flat,
    verify_archive_sha256_against_comparison, STRUCTURE_COMMITMENT_DOMAIN_V2,
};
pub use comparison::{
    is_simulator_comparison_json, parse_and_validate_simulator_comparison_json,
    validate_simulator_comparison_doc, ActiveArmProvenance, OodSourceKind, PtxAttestationKind,
    SimulatorArm, SimulatorComparisonDoc, SimulatorFrame, SimulatorIntervention, SimulatorSummary,
    SIMULATOR_COMPARISON_SCHEMA,
};
pub use durable_kernels::{
    eval_error_geometry_audit_csv, eval_halide_rounding_csv, eval_mlip_refusal_audit_csv,
    eval_radial_pair_batch_csv, verify_canonical_conformance_vectors,
    BOUNDED_SIMULATION_BATCH_TASK_ID, ERROR_GEOMETRY_AUDIT_TASK_ID, ERROR_GEOMETRY_ROW_BYTES,
    EV_PER_A3_TO_GPA, HALIDE_ROUNDING_TASK_ID, HALIDE_ROW_BYTES, MLIP_REFUSAL_AUDIT_TASK_ID,
    MLIP_REFUSAL_ROW_BYTES, RADIAL_PAIR_ROW_BYTES,
};
pub use ipi::{
    angstrom_to_bohr, bohr_to_angstrom, ev_per_a_to_ha_per_bohr, ev_to_hartree, ev_virial_to_gpa,
    gpa_to_ev_virial, ha_per_bohr_to_ev_per_a, ha_virial_tensor_to_voigt6_gpa, hartree_to_ev,
    invert_3x3_matrix, transpose_3x3_matrix, IpiControlAction, IpiControlMessage, IpiControlTag,
    IpiForceReady, IpiHeader, IpiInitPacket, IpiMessage, IpiPosData, IpiRoutedBackend,
    IpiTelemetryMessage, IpiTelemetryTag, ANGSTROM_TO_BOHR, BOHR_TO_ANGSTROM,
    EV_PER_A_TO_HA_PER_BOHR, EV_TO_HARTREE, HARTREE_TO_EV, HA_PER_BOHR_TO_EV_PER_A,
    IPI_HEADER_BYTES, IPI_MAX_ATOMS, IPI_MAX_EXTRA_BYTES,
};
pub use lptraj::{
    encode_lpt2_frames, InterpolatedArmState, InterpolatedDualArmStep, RawTrajectoryFrame,
    UnifiedLptrajArchive, UnifiedLptrajHeader, UnifiedLptrajKeyframe, HAS_CALM_GAMMA,
    HAS_DEFORMING_CELL, HAS_FORCE_MAG, HAS_PERIODIC_REANCHORS, HAS_T4_VECTORS, KF_FLAG_REANCHOR,
    LPT1_HEADER_BYTES, LPT1_MAGIC, LPT1_MAX_ATOMS, LPT1_VERSION, LPT2_HEADER_BYTES, LPT2_MAGIC,
    LPT2_MAX_ATOMS, LPT2_REANCHOR_DISP_THRESHOLD_A, LPT2_VERSION,
};
pub use privacy::{assert_no_raw_coordinates, FORBIDDEN_RAW_COORDINATE_KEYS};
