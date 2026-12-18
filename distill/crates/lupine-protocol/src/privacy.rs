//! Unified superset coordinate-leak & capability-secret validator for off-site JSON documents.

use serde_json::Value;

/// Superset of all 32 prohibited raw-coordinate, crystal-structure, binary-trajectory,
/// and capability-token keys that must never appear in off-site JSON documents.
pub const FORBIDDEN_RAW_COORDINATE_KEYS: &[&str; 32] = &[
    "positions",
    "coords",
    "coordinates",
    "coordinates_xyz",
    "cartesian_positions",
    "fractional_positions",
    "scaled_positions",
    "xyz",
    "atoms_xyz",
    "atomic_positions",
    "cartesian",
    "frac_coords",
    "fractional_coordinates",
    "lattice",
    "lattice_vectors",
    "cell",
    "cell_vectors",
    "cell_matrix",
    "species",
    "atomic_numbers",
    "trajectory",
    "poscar",
    "cif",
    "velocities",
    "raw_forces",
    "on_site_frames",
    "lpt1_bytes",
    "lpt2_bytes",
    "on_site_cap",
    "lptraj_bytes",
    "outcar",
    "xdatcar",
];

#[inline]
fn is_element_symbol_token(tok: &str) -> bool {
    let bytes = tok.as_bytes();
    match bytes.len() {
        1 => bytes[0].is_ascii_uppercase(),
        2 => bytes[0].is_ascii_uppercase() && bytes[1].is_ascii_lowercase(),
        _ => false,
    }
}

#[inline]
fn is_inline_xyz_coord_line(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.contains(',') {
        return false;
    }
    let mut iter = trimmed.split_whitespace();
    let Some(elem) = iter.next() else {
        return false;
    };
    if !is_element_symbol_token(elem) {
        return false;
    }
    let mut float_count = 0_usize;
    for tok in iter {
        if tok.parse::<f64>().is_ok_and(f64::is_finite) {
            float_count += 1;
        } else {
            return false;
        }
    }
    float_count >= 3
}

/// Fail-closed recursive privacy check on any JSON [`Value`]:
/// 1. Rejects all 32 forbidden coordinate/secret keys (case-insensitive, `-` normalized to `_`).
/// 2. Rejects non-empty arrays where every element is a 3-number finite float array `[[x, y, z], ...]`.
/// 3. Rejects multi-line strings containing `>= 2` inline XYZ coordinate lines (`<ElementSymbol> <float> <float> <float>`).
pub fn assert_no_raw_coordinates(val: &Value, path: &str) -> Result<(), String> {
    match val {
        Value::Null | Value::Bool(_) | Value::Number(_) => Ok(()),
        Value::String(s) => {
            if s.contains('\n') {
                let mut xyz_lines = 0_usize;
                for line in s.lines() {
                    if is_inline_xyz_coord_line(line) {
                        xyz_lines += 1;
                        if xyz_lines >= 2 {
                            return Err(format!(
                                "Prohibited inline XYZ atomic coordinate block detected at {path}."
                            ));
                        }
                    }
                }
            }
            Ok(())
        }
        Value::Array(arr) => {
            if !arr.is_empty()
                && arr.iter().all(|item| {
                    item.as_array().is_some_and(|xyz| {
                        xyz.len() == 3 && xyz.iter().all(|c| c.as_f64().is_some_and(f64::is_finite))
                    })
                })
            {
                return Err(format!(
                    "Prohibited 3D coordinate array detected at {path}."
                ));
            }
            for (i, item) in arr.iter().enumerate() {
                assert_no_raw_coordinates(item, &format!("{path}[{i}]"))?;
            }
            Ok(())
        }
        Value::Object(map) => {
            for (k, v) in map {
                let norm = k.trim().to_ascii_lowercase().replace('-', "_");
                if FORBIDDEN_RAW_COORDINATE_KEYS.contains(&norm.as_str()) {
                    return Err(format!(
                        "Prohibited raw coordinate or secret key '{k}' at {path}.{k} (coordinates must remain on site)."
                    ));
                }
                assert_no_raw_coordinates(v, &format!("{path}.{k}"))?;
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rejects_all_32_forbidden_keys_including_case_and_hyphen_variants() {
        assert_eq!(FORBIDDEN_RAW_COORDINATE_KEYS.len(), 32);
        for &key in FORBIDDEN_RAW_COORDINATE_KEYS {
            let doc = json!({ "meta": { key: "redacted" } });
            assert!(
                assert_no_raw_coordinates(&doc, "$").is_err(),
                "expected key '{key}' to be rejected"
            );
            let upper_hyphen = key.to_ascii_uppercase().replace('_', "-");
            let doc_variant = json!({ "meta": { upper_hyphen: 123 } });
            assert!(assert_no_raw_coordinates(&doc_variant, "$").is_err());
        }
    }

    #[test]
    fn rejects_3d_float_coordinate_matrices_and_multiline_inline_xyz() {
        let matrix = json!({
            "summary": "bad",
            "hidden": [[0.0, 0.0, 0.0], [1.35, 1.35, 1.35]]
        });
        assert!(assert_no_raw_coordinates(&matrix, "$").is_err());

        let single_vec = json!({
            "hidden": [[1.2, -3.4, 5.6]]
        });
        assert!(assert_no_raw_coordinates(&single_vec, "$").is_err());

        let inline_xyz = json!({
            "notes": "2\nSilicon dimer\nSi 0.0000 0.0000 0.0000\nSi 1.3577 1.3577 1.3577\n"
        });
        assert!(assert_no_raw_coordinates(&inline_xyz, "$").is_err());

        // Legitimate invariant arrays and multi-line scientific summaries pass cleanly
        let clean = json!({
            "raw_coordinates_retained_on_site": true,
            "metrics": [1.0, 2.0, 3.0, 4.0],
            "pairs": [[1.0, 2.0], [3.0, 4.0]],
            "scientific_summary": "Line 1: Active arm prevented T4 FP32 erasure.\nLine 2: Born stability margin remained +45.5 GPa."
        });
        assert!(assert_no_raw_coordinates(&clean, "$").is_ok());
    }
}
