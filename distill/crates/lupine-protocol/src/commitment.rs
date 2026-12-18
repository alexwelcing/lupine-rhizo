//! Canonical versioned SHA-256 structure commitment (`lupine-structure-v2`).

use crate::codec::hex_encode;
use sha2::{Digest, Sha256};

/// Domain-separation prefix for canonical v2 atomic geometry SHA-256 commitments.
pub const STRUCTURE_COMMITMENT_DOMAIN_V2: &[u8] = b"lupine-structure-v2\0";

#[inline]
fn quantize_1e5_i64(value: f32) -> i64 {
    if !value.is_finite() {
        0
    } else {
        (f64::from(value) * 100_000.0).round() as i64
    }
}

/// Compute the single canonical `lupine-structure-v2` SHA-256 commitment over:
/// - `STRUCTURE_COMMITMENT_DOMAIN_V2` (`b"lupine-structure-v2\0"`)
/// - `pbc_mask.to_le_bytes()` (`u16`)
/// - `(n_atoms as u32).to_le_bytes()` (`u32`)
/// - `&atomic_numbers[..n]` (`u8[n]`)
/// - `cell[0..9]` quantized via `((c as f64) * 100_000.0).round() as i64` (`to_le_bytes()`)
/// - `positions[0..n][0..3]` quantized via `((p as f64) * 100_000.0).round() as i64` (`to_le_bytes()`)
///
/// Returns a 64-character lowercase hexadecimal SHA-256 digest.
pub fn canonical_structure_commitment_sha256(
    atomic_numbers: &[u8],
    cell: &[f32; 9],
    positions: &[[f32; 3]],
    pbc_mask: u16,
) -> String {
    let n = atomic_numbers.len().min(positions.len());
    let mut hasher = Sha256::new();
    hasher.update(STRUCTURE_COMMITMENT_DOMAIN_V2);
    hasher.update(pbc_mask.to_le_bytes());
    hasher.update((n as u32).to_le_bytes());
    hasher.update(&atomic_numbers[..n]);
    for &c in cell {
        hasher.update(quantize_1e5_i64(c).to_le_bytes());
    }
    for pos in &positions[..n] {
        for &coord in pos {
            hasher.update(quantize_1e5_i64(coord).to_le_bytes());
        }
    }
    hex_encode(&hasher.finalize())
}

/// Flat-buffer (`3 * n_atoms` `f32` coordinates) equivalent of [`canonical_structure_commitment_sha256`].
pub fn canonical_structure_commitment_sha256_flat(
    atomic_numbers: &[u8],
    cell: &[f32; 9],
    positions_flat: &[f32],
    pbc_mask: u16,
) -> String {
    let n = atomic_numbers.len().min(positions_flat.len() / 3);
    let mut hasher = Sha256::new();
    hasher.update(STRUCTURE_COMMITMENT_DOMAIN_V2);
    hasher.update(pbc_mask.to_le_bytes());
    hasher.update((n as u32).to_le_bytes());
    hasher.update(&atomic_numbers[..n]);
    for &c in cell {
        hasher.update(quantize_1e5_i64(c).to_le_bytes());
    }
    for &coord in &positions_flat[..3 * n] {
        hasher.update(quantize_1e5_i64(coord).to_le_bytes());
    }
    hex_encode(&hasher.finalize())
}

/// Verify an `.lptraj` archive initial SHA-256 hex digest against a comparison document's
/// `initial_structure_commitment_sha256`:
/// - `LPT2` (`archive_sha_hex` length 64 -> 32 bytes): requires full 64-hex match (case-insensitive).
/// - `LPT1` (`archive_sha_hex` length 24 -> 12-byte prefix): requires 24-hex prefix match (case-insensitive).
pub fn verify_archive_sha256_against_comparison(
    archive_sha_hex: &str,
    comparison_sha_hex: &str,
) -> Result<(), String> {
    let arch = archive_sha_hex.trim().to_ascii_lowercase();
    let comp = comparison_sha_hex.trim().to_ascii_lowercase();

    if !arch.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Archive initial SHA-256 contains non-hexadecimal characters.".into());
    }
    if !comp.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Comparison initial SHA-256 contains non-hexadecimal characters.".into());
    }

    match arch.len() {
        64 => {
            if comp.len() != 64 {
                return Err(format!(
                    "Comparison initial_structure_commitment_sha256 must be 64 hex chars for LPT2 verification (got {}).",
                    comp.len()
                ));
            }
            if arch != comp {
                return Err(format!(
                    "LPT2 initial SHA-256 mismatch: archive has '{arch}', comparison expects '{comp}'."
                ));
            }
            Ok(())
        }
        24 => {
            if comp.len() < 24 {
                return Err(format!(
                    "Comparison initial_structure_commitment_sha256 is shorter than 24 hex chars (got {}).",
                    comp.len()
                ));
            }
            if arch != comp[..24] {
                return Err(format!(
                    "LPT1 initial SHA-256 prefix mismatch: archive has '{arch}', comparison expects '{}'.",
                    &comp[..24]
                ));
            }
            Ok(())
        }
        other => Err(format!(
            "Unsupported archive initial SHA-256 hex length {other} (expected 24 for LPT1 or 64 for LPT2)."
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::is_lower_hex64;

    #[test]
    fn canonical_v2_commitment_is_deterministic_and_sensitive_to_pbc_z_cell_and_coords() {
        let z = [14_u8, 14];
        let cell = [5.431_f32, 0.0, 0.0, 0.0, 5.431, 0.0, 0.0, 0.0, 5.431];
        let pos = [[0.0_f32, 0.0, 0.0], [1.35775, 1.35775, 1.35775]];
        let flat = [0.0_f32, 0.0, 0.0, 1.35775, 1.35775, 1.35775];

        let sha_a = canonical_structure_commitment_sha256(&z, &cell, &pos, 7);
        let sha_flat = canonical_structure_commitment_sha256_flat(&z, &cell, &flat, 7);
        assert!(is_lower_hex64(&sha_a));
        assert_eq!(sha_a, sha_flat);

        // Sub-quantum perturbation within same 1e-5 A quantum hashes identically:
        let pos_sub_quantum = [[0.0_f32, 0.0, 0.0], [1.357751, 1.35775, 1.35775]];
        assert_eq!(
            canonical_structure_commitment_sha256(&z, &cell, &pos_sub_quantum, 7),
            sha_a
        );

        // Distinct pbc_mask, species, cell, or >1e-5 A shift changes digest:
        assert_ne!(
            canonical_structure_commitment_sha256(&z, &cell, &pos, 0),
            sha_a
        );
        assert_ne!(
            canonical_structure_commitment_sha256(&[14, 6], &cell, &pos, 7),
            sha_a
        );
        let mut cell_b = cell;
        cell_b[0] += 0.001;
        assert_ne!(
            canonical_structure_commitment_sha256(&z, &cell_b, &pos, 7),
            sha_a
        );
        let pos_b = [[0.0_f32, 0.0, 0.0], [1.35785, 1.35775, 1.35775]];
        assert_ne!(
            canonical_structure_commitment_sha256(&z, &cell, &pos_b, 7),
            sha_a
        );
    }

    #[test]
    fn verify_archive_sha256_handles_lpt2_full64_and_lpt1_prefix24_case_insensitively() {
        let full = "3bcbbf43ad8ab12d4483a9c0c86b91a92fa1db83099021933aff6d7061518a27";
        let prefix24 = &full[..24];

        assert!(verify_archive_sha256_against_comparison(full, full).is_ok());
        assert!(verify_archive_sha256_against_comparison(&full.to_ascii_uppercase(), full).is_ok());
        assert!(verify_archive_sha256_against_comparison(prefix24, full).is_ok());
        assert!(
            verify_archive_sha256_against_comparison(&prefix24.to_ascii_uppercase(), full).is_ok()
        );

        // Tail mismatch in byte 31 fails LPT2 full-64 check even when prefix24 matches!
        let tail_tampered = "3bcbbf43ad8ab12d4483a9c0c86b91a92fa1db83099021933aff6d7061518a28";
        assert!(verify_archive_sha256_against_comparison(tail_tampered, full).is_err());
        assert!(verify_archive_sha256_against_comparison(prefix24, tail_tampered).is_ok());

        // Prefix mismatch fails LPT1 check
        assert!(
            verify_archive_sha256_against_comparison("000000000000000000000000", full).is_err()
        );
        // Invalid lengths fail closed
        assert!(verify_archive_sha256_against_comparison(&full[..16], full).is_err());
        assert!(verify_archive_sha256_against_comparison(full, prefix24).is_err());
    }
}
