//! Cryptographic file inventories (`SHA256SUMS`) and chronological stage-lock
//! commitments (`checks/design.sha256` -> `checks/trained.sha256` -> `checks/outcome.sha256`).

use crate::{is_lower_hex64, sha256_file, LabError};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path};

pub fn validate_relative_manifest_path(rel: &str) -> Result<(), LabError> {
    if rel.is_empty() || rel.contains('\\') || rel.starts_with('/') {
        return Err(LabError::new(
            "invalid_manifest_path",
            format!("manifest path must be relative POSIX: '{rel}'"),
        ));
    }
    let p = Path::new(rel);
    for comp in p.components() {
        match comp {
            Component::Normal(_) => {}
            _ => {
                return Err(LabError::new(
                    "path_traversal_rejected",
                    format!("disallowed path component in manifest entry: '{rel}'"),
                ));
            }
        }
    }
    Ok(())
}

pub fn parse_sha256_manifest(text: &str) -> Result<BTreeMap<String, String>, LabError> {
    let mut map = BTreeMap::new();
    for (idx, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let (digest, rel) = line.split_once("  ").ok_or_else(|| {
            LabError::new(
                "malformed_manifest_line",
                format!("line {}: expected '<sha256>  <path>'", idx + 1),
            )
        })?;
        if !is_lower_hex64(digest) {
            return Err(LabError::new(
                "invalid_sha256_hex",
                format!("line {}: invalid 64-char lowercase hex digest", idx + 1),
            ));
        }
        validate_relative_manifest_path(rel)?;
        if map.insert(rel.to_string(), digest.to_string()).is_some() {
            return Err(LabError::new(
                "duplicate_manifest_entry",
                format!("duplicate path in manifest: '{rel}'"),
            ));
        }
    }
    if map.is_empty() {
        return Err(LabError::new(
            "empty_manifest",
            "manifest contains zero entries",
        ));
    }
    Ok(map)
}

pub fn verify_sha256_manifest(
    manifest_path: &Path,
    root: &Path,
) -> Result<BTreeMap<String, String>, LabError> {
    let text = fs::read_to_string(manifest_path).map_err(|e| {
        LabError::new(
            "missing_manifest",
            format!("cannot read manifest {}: {e}", manifest_path.display()),
        )
    })?;
    let entries = parse_sha256_manifest(&text)?;
    for (rel, expected) in &entries {
        let full = root.join(rel);
        let actual = sha256_file(&full)?;
        if &actual != expected {
            return Err(LabError::new(
                "digest_mismatch",
                format!("digest mismatch for '{rel}': expected {expected}, got {actual}"),
            ));
        }
    }
    Ok(entries)
}

fn walk_inventory(
    dir: &Path,
    root: &Path,
    out: &mut BTreeMap<String, String>,
) -> Result<(), LabError> {
    let rd = fs::read_dir(dir)
        .map_err(|e| LabError::new("io_error", format!("cannot list {}: {e}", dir.display())))?;
    let mut entries = Vec::new();
    for item in rd {
        let entry = item.map_err(|e| LabError::new("io_error", e.to_string()))?;
        entries.push(entry.path());
    }
    entries.sort();
    for path in entries {
        let name = path.file_name().and_then(|n| n.to_str()).ok_or_else(|| {
            LabError::new(
                "non_utf8_path",
                format!("non-UTF8 path: {}", path.display()),
            )
        })?;
        if name == ".git" || name == "__pycache__" {
            continue;
        }
        let meta = fs::symlink_metadata(&path).map_err(|e| {
            LabError::new("io_error", format!("cannot stat {}: {e}", path.display()))
        })?;
        if meta.file_type().is_symlink() {
            return Err(LabError::new(
                "symlink_rejected",
                format!(
                    "symlink forbidden inside study directory: {}",
                    path.display()
                ),
            ));
        }
        if meta.is_dir() {
            walk_inventory(&path, root, out)?;
        } else if meta.is_file() {
            let rel_path = path
                .strip_prefix(root)
                .map_err(|e| LabError::new("path_error", e.to_string()))?;
            let rel_posix = rel_path
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            if rel_posix == "SHA256SUMS" {
                continue;
            }
            let digest = sha256_file(&path)?;
            out.insert(rel_posix, digest);
        }
    }
    Ok(())
}

pub fn compute_directory_inventory(root: &Path) -> Result<BTreeMap<String, String>, LabError> {
    let mut map = BTreeMap::new();
    walk_inventory(root, root, &mut map)?;
    Ok(map)
}

pub fn format_sha256_manifest(entries: &BTreeMap<String, String>) -> String {
    let mut out = String::new();
    for (rel, digest) in entries {
        out.push_str(digest);
        out.push_str("  ");
        out.push_str(rel);
        out.push('\n');
    }
    out
}

pub fn write_sha256_manifest(root: &Path) -> Result<BTreeMap<String, String>, LabError> {
    let entries = compute_directory_inventory(root)?;
    if entries.is_empty() {
        return Err(LabError::new(
            "empty_directory",
            "cannot seal empty study directory",
        ));
    }
    let body = format_sha256_manifest(&entries);
    fs::write(root.join("SHA256SUMS"), body)
        .map_err(|e| LabError::new("io_error", format!("failed writing SHA256SUMS: {e}")))?;
    Ok(entries)
}

/// Verifies `SHA256SUMS` and requires 1-to-1 set equality with every file in `root`.
pub fn verify_complete_inventory(root: &Path) -> Result<usize, LabError> {
    let recorded = verify_sha256_manifest(&root.join("SHA256SUMS"), root)?;
    let actual = compute_directory_inventory(root)?;
    let rec_keys: BTreeSet<&String> = recorded.keys().collect();
    let act_keys: BTreeSet<&String> = actual.keys().collect();
    if rec_keys != act_keys {
        let untracked: Vec<String> = act_keys
            .difference(&rec_keys)
            .map(|s| (*s).clone())
            .collect();
        let missing: Vec<String> = rec_keys
            .difference(&act_keys)
            .map(|s| (*s).clone())
            .collect();
        return Err(LabError::new(
            "inventory_mismatch",
            format!("SHA256SUMS mismatch: untracked={untracked:?}, missing={missing:?}"),
        ));
    }
    Ok(recorded.len())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedStage {
    pub name: String,
    pub timestamp_utc: String,
    pub committed_files: usize,
    pub manifest_sha256: String,
}

fn validate_iso8601_utc(ts: &str) -> Result<(), LabError> {
    // Expect canonical YYYY-MM-DDTHH:MM:SSZ (20 ASCII bytes) for unambiguous lexicographic order.
    let b = ts.as_bytes();
    let ok = b.len() == 20
        && b[4] == b'-'
        && b[7] == b'-'
        && b[10] == b'T'
        && b[13] == b':'
        && b[16] == b':'
        && b[19] == b'Z'
        && b.iter()
            .enumerate()
            .all(|(i, c)| matches!(i, 4 | 7 | 10 | 13 | 16 | 19) || c.is_ascii_digit());
    if !ok {
        return Err(LabError::new(
            "invalid_utc_timestamp",
            format!("expected YYYY-MM-DDTHH:MM:SSZ UTC timestamp, got '{ts}'"),
        ));
    }
    Ok(())
}

pub fn seal_stage_commitment(
    root: &Path,
    stage: &str,
    timestamp_utc: &str,
    rel_files: &[String],
) -> Result<VerifiedStage, LabError> {
    validate_iso8601_utc(timestamp_utc)?;
    if rel_files.is_empty() {
        return Err(LabError::new(
            "empty_stage",
            "stage commitment requires >= 1 file",
        ));
    }
    let checks_dir = root.join("checks");
    fs::create_dir_all(&checks_dir).map_err(|e| LabError::new("io_error", e.to_string()))?;
    let mut entries = BTreeMap::new();
    for rel in rel_files {
        validate_relative_manifest_path(rel)?;
        let digest = sha256_file(&root.join(rel))?;
        entries.insert(rel.clone(), digest);
    }
    let manifest_rel = format!("checks/{stage}.sha256");
    let utc_rel = format!("checks/{stage}.utc");
    let manifest_path = root.join(&manifest_rel);
    fs::write(&manifest_path, format_sha256_manifest(&entries))
        .map_err(|e| LabError::new("io_error", e.to_string()))?;
    fs::write(root.join(&utc_rel), format!("{timestamp_utc}\n"))
        .map_err(|e| LabError::new("io_error", e.to_string()))?;
    let manifest_sha256 = sha256_file(&manifest_path)?;
    Ok(VerifiedStage {
        name: stage.to_string(),
        timestamp_utc: timestamp_utc.to_string(),
        committed_files: entries.len(),
        manifest_sha256,
    })
}

/// Verifies ordered stage locks (e.g., `["design", "trained", "outcome"]`),
/// ensuring monotonic UTC timestamps and chained cryptographic inclusion.
pub fn verify_chronological_stages(
    root: &Path,
    stages: &[&str],
) -> Result<Vec<VerifiedStage>, LabError> {
    let mut out = Vec::with_capacity(stages.len());
    let mut prev_ts: Option<String> = None;
    let mut prev_manifest_rel: Option<String> = None;

    for &stage in stages {
        let manifest_rel = format!("checks/{stage}.sha256");
        let utc_rel = format!("checks/{stage}.utc");
        let entries = verify_sha256_manifest(&root.join(&manifest_rel), root)?;
        let ts_raw = fs::read_to_string(root.join(&utc_rel)).map_err(|e| {
            LabError::new("missing_stage_utc", format!("cannot read {utc_rel}: {e}"))
        })?;
        let ts = ts_raw.trim().to_string();
        validate_iso8601_utc(&ts)?;

        if let Some(prev) = &prev_ts {
            if &ts < prev {
                return Err(LabError::new(
                    "stage_chronology_violation",
                    format!("stage '{stage}' timestamp {ts} precedes prior stage {prev}"),
                ));
            }
        }
        if let Some(prev_rel) = &prev_manifest_rel {
            if !entries.contains_key(prev_rel) {
                return Err(LabError::new(
                    "broken_stage_chain",
                    format!("stage '{stage}' must cryptographically pin prior '{prev_rel}'"),
                ));
            }
        }
        let manifest_sha256 = sha256_file(&root.join(&manifest_rel))?;
        out.push(VerifiedStage {
            name: stage.to_string(),
            timestamp_utc: ts.clone(),
            committed_files: entries.len(),
            manifest_sha256,
        });
        prev_ts = Some(ts);
        prev_manifest_rel = Some(manifest_rel);
    }
    Ok(out)
}
