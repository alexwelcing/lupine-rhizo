//! `lupine-lab` — Pure-Rust scientific experiment verification, anti-leakage stage
//! commitments, cluster-stratified bootstrap scoring, and Lean 4 receipt checking.
//!
//! Replaces bespoke per-study Python verification scripts with one deterministic,
//! memory-safe (`#![forbid(unsafe_code)]`) library shared across CLI tools, workers,
//! and Lupine Desktop.
#![forbid(unsafe_code)]

pub mod bootstrap;
pub mod lean_receipt;
pub mod manifest;
pub mod receipt;
pub mod splits;

use sha2::{Digest, Sha256};
use std::fmt;
use std::fs;
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LabError {
    pub code: &'static str,
    pub message: String,
}

impl LabError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl fmt::Display for LabError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}] {}", self.code, self.message)
    }
}

impl std::error::Error for LabError {}

pub fn sha256_bytes(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub fn sha256_file(path: &Path) -> Result<String, LabError> {
    let meta = fs::symlink_metadata(path)
        .map_err(|e| LabError::new("io_error", format!("cannot stat {}: {e}", path.display())))?;
    if meta.file_type().is_symlink() {
        return Err(LabError::new(
            "symlink_rejected",
            format!("refusing symlink in verified artifact: {}", path.display()),
        ));
    }
    if !meta.is_file() {
        return Err(LabError::new(
            "not_a_file",
            format!("expected regular file: {}", path.display()),
        ));
    }
    let bytes = fs::read(path)
        .map_err(|e| LabError::new("io_error", format!("cannot read {}: {e}", path.display())))?;
    Ok(sha256_bytes(&bytes))
}

pub fn is_lower_hex64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}
