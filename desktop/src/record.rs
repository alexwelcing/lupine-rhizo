//! A compact, replayable study document. Open a document by reading only its
//! settings and recomputing from bundled inputs or the embedded CSV. No paths,
//! commands, or URLs from a document are interpreted.

use crate::study::{AUTHORS, Analysis, DATA_SHA256, DATA_TITLE, DOI, LICENSE, Settings};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::Read,
    path::Path,
};

const LOCAL: &str = "dev.lupine.local-energies/v1";
pub const FORMAT: &str = "dev.lupine.precision-study/v1";
/// Default study at frame 1402. Keep v1 stable across OSes and release builds.
pub const REFERENCE_SHA256: &str =
    "d47ea7b627f93fefef32059c5d400afde2c387f11f2b64de99b14ba4b94af135";
pub const MAX_BYTES: u64 = 2 * 1024 * 1024;
const METHOD: &str = "For each exact composition, compare the recorded cell energy of each non-reference frame with its lowest energy frame. Measure signed error against the original binary64 energy difference. Apply the common offset in binary64 to both totals. Round first computes binary32(frame) minus binary32(base) in binary32. Subtract first computes the difference in binary64 and rounds only the result to binary32. Count absolute errors strictly above tolerance. All pairs are used regardless of retained. Frame numbers start at zero.";
const LIMIT: &str = "This record reproduces arithmetic on stored inputs. It establishes neither DFT accuracy nor a migration barrier. A matching replay confirms internal consistency. It cannot identify the author.";

#[derive(Deserialize)]
struct Header {
    format: String,
    settings: Settings,
    selected_frame: u32,
    input_csv: Option<String>,
}

pub fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub fn document(analysis: &Analysis, selected_frame: u32) -> Result<Vec<u8>, String> {
    if analysis.index_of(selected_frame).is_none() {
        return Err("This frame is absent from the study.".into());
    }
    if let Some(input) = &analysis.input_csv {
        let measurements: Vec<_> = analysis
            .rows
            .iter()
            .map(|row| {
                serde_json::json!({
                    "row": row.pair.frame_id,
                    "reference_gap_mev": row.reference_gap_mev,
                    "round_first": row.round_first,
                    "subtract_first": row.subtract_first,
                    "subtraction_of_rounded_values_exact": row.subtraction_of_rounded_values_exact,
                })
            })
            .collect();
        let bytes = serialize(&serde_json::json!({
            "format": LOCAL,
            "input_csv": input.as_ref(),
            "csv_sha256": digest(input.as_bytes()),
            "erased_nonzero_gaps": {
                "round_first": analysis.erased_count(crate::study::Order::RoundFirst),
                "subtract_first": analysis.erased_count(crate::study::Order::SubtractFirst),
            },
            "method": "Each row is independent. The reference is frame_ev minus base_ev in binary64. Add the common offset to each energy in binary64. Compare rounding both shifted energies to binary32 before subtraction with rounding only their difference. Count absolute errors strictly above tolerance. Row numbers start at one.",
            "scope": LIMIT,
            "settings": analysis.settings,
            "selected_frame": selected_frame,
            "pairs": analysis.rows.len(),
            "round_first": analysis.round_first,
            "subtract_first": analysis.subtract_first,
            "exact_subtractions_of_rounded_totals": analysis.exact_subtractions,
            "output_sha256": analysis.output_sha256,
            "measurements": measurements,
        }))?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err("The saved study would exceed 2 MiB. Import fewer rows.".into());
        }
        return Ok(bytes);
    }
    let payload = serde_json::json!({
        "format": FORMAT,
        "title": "Subtract before compressing",
        "source": {
            "authors": AUTHORS,
            "title": DATA_TITLE,
            "doi": DOI,
            "license": LICENSE,
            "derived_by": "Lupine",
            "archive": "Materials Cloud Archive 2026.157",
            "archive_member": "MatCloud/dataset/dataset.extxyz",
            "matcloud_zip_sha256": "055db60891b52d9f35704c7bbbe4c38faf9e29e1aa40a821242ceb5e8db4259e",
            "halides_csv_sha256": DATA_SHA256,
            "pairing": "Group 2,279 frames by element counts. Ties for lowest energy follow file order. Include every non-reference frame in a group of size two or greater.",
            "retained": "Separate subset with gaps from 0.005 through 5 eV. Skip later gaps less than 0.001 eV from a previously retained gap in that composition.",
        },
        "method": METHOD,
        "scope": LIMIT,
        "settings": analysis.settings,
        "selected_frame": selected_frame,
        "pairs": analysis.rows.len(),
        "round_first": analysis.round_first,
        "subtract_first": analysis.subtract_first,
        "exact_subtractions_of_rounded_totals": analysis.exact_subtractions,
        "output_sha256": analysis.output_sha256,
        "output_encoding": "In measurement order, concatenate the original reference gap (binary64), round-first gap (binary32) and subtract-first gap (binary32). All three use eV per cell, little-endian, without padding.",
        "measurements": analysis.rows,
    });
    serialize(&payload)
}

pub fn serialize<T: Serialize>(data: &T) -> Result<Vec<u8>, String> {
    let mut bytes =
        serde_json::to_vec_pretty(data).map_err(|err| format!("Could not encode JSON: {err}"))?;
    bytes.push(b'\n');
    Ok(bytes)
}

/// Each version specifies a canonical JSON encoding, down to the final LF.
/// Even duplicate keys, unknown keys and edits below display precision fail.
pub fn replay(bytes: &[u8]) -> Result<(Analysis, usize), String> {
    if bytes.len() as u64 > MAX_BYTES {
        return Err("This document exceeds the 2 MiB study limit.".into());
    }
    let header: Header = serde_json::from_slice(bytes)
        .map_err(|_| "Select a complete Lupine study JSON file.".to_string())?;
    let analysis =
        match (header.format.as_str(), header.input_csv.as_deref()) {
            (FORMAT, None) => Analysis::evaluate(header.settings)?,
            (LOCAL, Some(csv)) => Analysis::from_csv(csv.as_bytes(), header.settings)?,
            _ => return Err(
                "Unsupported study. Choose a Lupine energy study JSON or a CSV of energy pairs."
                    .into(),
            ),
        };
    let index = analysis
        .index_of(header.selected_frame)
        .ok_or("The selected pair is absent from this study.")?;
    let expected = document(&analysis, header.selected_frame)?;
    if bytes != expected.as_slice() {
        return Err("Replay mismatch. The results, source or JSON formatting have changed.".into());
    }
    Ok((analysis, index))
}

pub fn read(path: &Path) -> Result<Vec<u8>, String> {
    let meta = fs::metadata(path).map_err(|err| format!("Cannot inspect the file: {err}"))?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return Err("Choose a regular study file up to 2 MiB.".into());
    }
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|f| f.take(MAX_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|err| format!("Cannot read the file: {err}"))?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("This document exceeds the 2 MiB study limit.".into());
    }
    Ok(bytes)
}

/// Write next to the destination and only then rename. Occupied paths are
/// rejected from the CLI. The native save dialog handles overwrite consent.
#[cfg(not(target_arch = "wasm32"))]
pub fn write(path: &Path, bytes: &[u8], replace: bool) -> Result<(), String> {
    use std::io::Write;
    let folder = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut tmp = tempfile::NamedTempFile::new_in(folder)
        .map_err(|err| format!("Cannot write in this folder: {err}"))?;
    tmp.write_all(bytes)
        .and_then(|()| tmp.as_file().sync_all())
        .map_err(|err| format!("Cannot save the file: {err}"))?;
    if replace {
        tmp.persist(path)
    } else {
        tmp.persist_noclobber(path)
    }
    .map_err(|err| format!("Cannot save the file: {}", err.error))?;
    Ok(())
}

#[cfg(target_arch = "wasm32")]
pub fn write(path: &Path, bytes: &[u8], replace: bool) -> Result<(), String> {
    let _ = (path, bytes, replace);
    Err("Direct local filesystem saves are unavailable in Cloudflare web mode.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::study::{EXAMPLE_FRAME, Order};

    #[test]
    fn v1_matches_the_frozen_example() {
        let study = Analysis::evaluate(Settings::default()).unwrap();
        let bytes = document(&study, EXAMPLE_FRAME).unwrap();
        assert_eq!(digest(&bytes), REFERENCE_SHA256);
        assert!(replay(&bytes).is_ok());
    }

    #[test]
    fn records_recompute_every_entry_and_include_attribution() {
        for order in Order::BOTH {
            let study = Analysis::evaluate(Settings {
                order,
                tolerance_mev: 0.001,
                offset_ev: -100_000,
            })
            .unwrap();
            let bytes = document(&study, EXAMPLE_FRAME).unwrap();
            assert!(bytes.len() < MAX_BYTES as usize);
            let (decoded, index) = replay(&bytes).unwrap();
            assert_eq!(decoded, study);
            assert_eq!(decoded.rows[index].pair.frame_id, EXAMPLE_FRAME);
            let source = std::str::from_utf8(&bytes).unwrap();
            assert!(
                source.contains(AUTHORS)
                    && source.contains(LICENSE)
                    && source.contains(DATA_SHA256)
            );
        }
    }

    #[test]
    fn altered_incomplete_and_oversized_records_fail() {
        let study = Analysis::evaluate(Settings::default()).unwrap();
        let bytes = document(&study, EXAMPLE_FRAME).unwrap();
        let mut j: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        j["measurements"][1200]["round_first"]["gap_mev"] = 0.into();
        assert!(replay(&serialize(&j).unwrap()).is_err());
        assert!(replay(&bytes[..bytes.len() / 2]).is_err());
        assert!(replay(&vec![0; MAX_BYTES as usize + 1]).is_err());
    }

    #[test]
    fn a_local_study_keeps_its_input_and_cannot_impersonate_the_reference() {
        let source = b"\xef\xbb\xbflabel,base_ev,frame_ev\r\n\"A, B\",-0.7,1.2\r\nY,0.0,-3.2\r\n";
        let mut study = Analysis::from_csv(source, Settings::default()).unwrap();
        assert_eq!(study.rows[0].pair.formula, "A, B");
        study = study
            .reconfigure(Settings {
                order: Order::SubtractFirst,
                tolerance_mev: 0.5,
                offset_ev: -100_000,
            })
            .unwrap();
        let bytes = document(&study, 2).unwrap();
        let (copy, index) = replay(&bytes).unwrap();
        assert_eq!(copy, study);
        assert_eq!(index, 1);
        assert_eq!(copy.input_csv.unwrap().as_bytes(), source);
        let original: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert!(original.get("source").is_none());
        for (key, value) in [
            ("input_csv", "base_ev,frame_ev\n0,1\n1,2\n"),
            ("format", FORMAT),
            ("csv_sha256", "wrong"),
            ("output_sha256", "wrong"),
        ] {
            let mut changed = original.clone();
            changed[key] = value.into();
            assert!(replay(&serialize(&changed).unwrap()).is_err());
        }
        let mut changed = original;
        changed["measurements"][1]["subtract_first"]["error_mev"] = 10.0.into();
        assert!(replay(&serialize(&changed).unwrap()).is_err());
    }

    #[test]
    fn existing_data_is_preserved_from_cli() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("file.json");
        write(&file, b"one", false).unwrap();
        assert!(write(&file, b"two", false).is_err());
        assert_eq!(&read(&file).unwrap(), b"one");
        write(&file, b"two", true).unwrap();
        assert_eq!(&read(&file).unwrap(), b"two");
    }
}
