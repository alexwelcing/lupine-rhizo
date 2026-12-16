//! Acceptance gates for both backends. A zero exit code alone is insufficient.
#[cfg(not(target_arch = "wasm32"))]
use crate::process;
#[cfg(not(target_arch = "wasm32"))]
use crate::Precision;
use crate::{Sample, DT, STEPS, STRIDE};
use sha2::{Digest, Sha256};
use std::path::Path;
#[cfg(not(target_arch = "wasm32"))]
use std::{fs, io::Read};

pub(crate) const HALIDES: &str = include_str!("../../research/halides.csv");
const DATA_SHA: &str = "89f8483b44ee3d34fb1d0eecf53efc71ad9bceff766646ff8fa8ba68dfce953e";
#[cfg(not(target_arch = "wasm32"))]
const OUTPUT_SHA: &str = "61c30f7908af1404997063bf8bb7ef9e9b9c1f64bb76723da335d3f2a91e4fd7";
const MANIFEST: &str = include_str!("../data/tensorlean.sha256");
const TARGETS: &str = include_str!("../data/Targets.lean");
const LEAN_LOG: &str = include_str!("../data/lean.txt");

const MANIFEST_SHA: &str = "925189b45f2fdb5416afabfbff5294f3a47b4bf61a7048ccd4a585046030861a";
const TARGETS_SHA: &str = "7f0442ab9b46f35ed3a297894c50befacfa2088601a54dd47a833300980a2a79";
const LOG_SHA: &str = "140dab6ae5268bac41d1bb5185901a1cf327735307d6f29665d1d77bfa642fce";

pub(crate) fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

#[cfg(not(target_arch = "wasm32"))]
fn verify_source(root: &Path, relative: &str, expected: &str) -> Result<(), String> {
    let path = root.join(relative);
    let error = || format!("TensorLean source is missing or changed at {relative}");
    // Fixed paths from the embedded manifest. Every pinned file is <64 KiB.
    if !path.is_file() {
        return Err(error());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|file| file.take(65537).read_to_end(&mut bytes))
        .map_err(|_| error())?;
    if sha(&bytes) != expected {
        return Err(error());
    }
    Ok(())
}

/// Verify evidence identity, never execute code from the checkout or a build.
pub(crate) fn evidence(checkout: Option<&Path>) -> Result<String, String> {
    for (source, expected) in [
        (HALIDES, DATA_SHA),
        (MANIFEST, MANIFEST_SHA),
        (TARGETS, TARGETS_SHA),
        (LEAN_LOG, LOG_SHA),
    ] {
        if sha(source.replace("\r\n", "\n").as_bytes()) != expected {
            return Err("Embedded study data or TensorLean record changed.".into());
        }
    }
    let Some(root) = checkout else {
        return Ok("Recorded Lean 4.34.1 evidence matches its hashes. No live proof.".into());
    };
    #[cfg(target_arch = "wasm32")]
    {
        let _ = root;
        Err("Local filesystem proof checkouts require the native desktop executable.".into())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if !process::local_dir(root) {
            return Err("Choose a local TensorLean source folder or clear its path.".into());
        }
        // The portable archive removes the top-level specs/ and proofs/ prefixes.
        let archive = root.join("Targets.lean").is_file();
        if archive {
            verify_source(root, "Targets.lean", TARGETS_SHA)?;
        }
        for line in MANIFEST.lines() {
            let (expected, relative) = line.split_once("  ").ok_or("Invalid source manifest.")?;
            let name = if archive {
                relative.split_once('/').ok_or("Invalid source path.")?.1
            } else {
                relative
            };
            verify_source(root, name, expected)?;
        }
        Ok("All 10 source hashes match the recorded Lean checks. No live proof.".into())
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn precision(text: &str) -> Result<Precision, String> {
    let mut lines = text
        .lines()
        .filter_map(|s| s.strip_prefix("LUPINE_PRECISION "));
    let mut values = lines
        .next()
        .ok_or("Missing PyTorch precision result.")?
        .split_whitespace();
    let mut next = || values.next().ok_or("Incomplete PyTorch precision result.");
    let err = |_| "Invalid precision count.";
    let measured = Precision {
        pairs: next()?.parse().map_err(err)?,
        early_failures: next()?.parse().map_err(err)?,
        late_failures: next()?.parse().map_err(err)?,
        early_max_mev: number(next()?)?,
        late_max_mev: number(next()?)?,
        exact_subtractions: next()?.parse().map_err(err)?,
        control_mev: number(next()?)?,
        input_sha256: next()?.to_owned(),
        output_sha256: next()?.to_owned(),
        tensorlean_manifest_sha256: MANIFEST_SHA.to_owned(),
        lean_target_sha256: TARGETS_SHA.to_owned(),
        lean_log_sha256: LOG_SHA.to_owned(),
    };
    if lines.next().is_some()
        || values.next().is_some()
        || measured.input_sha256 != DATA_SHA
        || measured.output_sha256 != OUTPUT_SHA
        || measured.pairs != 1238
        || measured.exact_subtractions != 1238
        || measured.early_failures != 174
        || measured.late_failures != 0
        || (measured.early_max_mev - 6.459380834712647).abs() > 1e-10
        || (measured.late_max_mev - 0.0017823913367465138).abs() > 1e-10
        || measured.control_mev != 3.90625
    {
        return Err("PyTorch did not reproduce the energy readout and control.".into());
    }
    Ok(measured)
}

fn number(s: &str) -> Result<f64, String> {
    s.parse::<f64>()
        .ok()
        .filter(|x| x.is_finite())
        .ok_or_else(|| "Invalid or non-finite result.".into())
}

// The pair moves along one axis. With unit masses and zero center-of-mass
// velocity, the separation r has reduced mass 1/2 and kinetic energy r'²/4.
fn acceleration(r: f64) -> f64 {
    48.0 * (2.0 * r.powi(-13) - r.powi(-7))
}

fn rows<'a>(mut lines: impl Iterator<Item = &'a str>) -> Result<Vec<Sample>, String> {
    let (mut r, mut speed) = (1.2_f64, 0.0_f64);
    let mut samples = Vec::new();
    for step in 0..=STEPS {
        if step > 0 {
            speed += 0.5 * DT * acceleration(r);
            r += DT * speed;
            speed += 0.5 * DT * acceleration(r);
        }
        if step % STRIDE != 0 {
            continue;
        }
        let fields = lines
            .next()
            .ok_or("Truncated trajectory.")?
            .split_whitespace()
            .collect::<Vec<_>>();
        if fields.len() != 5 || fields[0].parse::<u32>() != Ok(step) {
            return Err(format!("Malformed trajectory at step {step}."));
        }
        let row = Sample {
            step,
            time: step as f64 * DT,
            separation: number(fields[1])?,
            potential: number(fields[2])?,
            kinetic: number(fields[3])?,
            total: number(fields[4])?,
        };
        let u = 4.0 * (r.powi(-12) - r.powi(-6));
        let k = speed * speed / 4.0;
        if (row.separation - r).abs() > 1e-8
            || (row.potential - u).abs() > 1e-8
            || (row.kinetic - k).abs() > 1e-8
            || (row.total - (k + u)).abs() > 1e-8
            || (row.total - row.kinetic - row.potential).abs() > 1e-8
        {
            return Err(format!(
                "Dimer result disagrees with the radial solution at step {step}."
            ));
        }
        samples.push(row);
    }
    if lines.next().is_some() {
        return Err("Unexpected extra trajectory rows.".into());
    }
    if samples
        .iter()
        .any(|s| (s.total - samples[0].total).abs() >= 1e-4)
    {
        return Err("Pair energy drift reached 0.0001 in reduced units.".into());
    }
    Ok(samples)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn trajectory(text: &str) -> Result<Vec<Sample>, String> {
    let lines = text.lines().map(str::trim).collect::<Vec<_>>();
    let marker = |name| {
        let mut positions = lines
            .iter()
            .enumerate()
            .filter_map(|(i, &s)| (s == name).then_some(i));
        match (positions.next(), positions.next()) {
            (Some(i), None) => Ok(i),
            _ => Err("Missing or duplicate simulation markers."),
        }
    };
    let begin = marker("LUPINE_BEGIN")?;
    let end = marker("LUPINE_END")?;
    let mut data = lines
        .get(begin + 1..end)
        .ok_or("Simulation markers out of order.")?
        .iter()
        .copied();
    if !data.any(|s| {
        s.split_whitespace()
            .eq(["Step", "v_separation", "PotEng", "KinEng", "TotEng"])
    }) {
        return Err("Missing thermodynamic columns.".into());
    }
    rows(data.take_while(|s| !s.starts_with("Loop time of")))
}

pub(crate) fn sample() -> Vec<Sample> {
    // The application checks the length and endpoints before exposing replay.
    rows(include_str!("../data/lammps-10-dec-2025.tsv").lines()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_recorded_row_matches_independent_radial_dynamics() {
        let s = sample();
        assert_eq!(s.len(), 81);
        assert_eq!(s[0].time, 0.0);
        assert_eq!(s[80].time, 2.0);
        assert!((s[80].separation - 1.1767781207938357).abs() < 1e-12);
        let max_drift = s
            .iter()
            .map(|a| (a.total - s[0].total).abs())
            .fold(0.0, f64::max);
        assert!((max_drift - 7.237344189625627e-5).abs() < 1e-14);
    }

    #[test]
    fn bad_or_incomplete_rows_cannot_pass() {
        let raw = include_str!("../data/lammps-10-dec-2025.tsv");
        let log =
            format!("LUPINE_BEGIN\nStep v_separation PotEng KinEng TotEng\n{raw}LUPINE_END\n");
        assert_eq!(trajectory(&log.replace('\n', "\r\n")).unwrap(), sample());
        for bad in [
            log.replace("LUPINE_END", ""),
            format!("LUPINE_END\n{}", log.replace("LUPINE_END", "")),
            log.replace("LUPINE_BEGIN", ""),
            log.replace("v_separation", "Temp"),
            log.replacen("1.2\t", "NaN\t", 1),
            log.replacen("1.2\t", "1.21\t", 1),
            log.replacen("0.8909652", "0.9909652", 1),
            log.replacen("\n5\t", "\n0\t", 1),
            log.split("\n400\t").next().unwrap().to_owned() + "\nLUPINE_END",
            log.replace("LUPINE_END", "401 0 0 0 0\nLUPINE_END"),
        ] {
            assert!(trajectory(&bad).is_err());
        }
    }

    #[test]
    fn check_all_pair_outputs_against_independent_rust_conversions() {
        let mut h = Sha256::new();
        let mut n = 0;
        for row in HALIDES.lines().skip(1) {
            let mut fields = row.split(',').skip(3);
            let base = number(fields.next().unwrap()).unwrap();
            let frame = number(fields.next().unwrap()).unwrap();
            let delta = frame - base;
            h.update(delta.to_le_bytes());
            h.update((frame as f32 - base as f32).to_le_bytes());
            h.update((delta as f32).to_le_bytes());
            n += 1;
        }
        assert_eq!(n, 1238);
        assert_eq!(format!("{:x}", h.finalize()), OUTPUT_SHA);
        let line = format!("LUPINE_PRECISION 1238 174 0 6.459380834712647 0.0017823913367465138 1238 3.90625 {DATA_SHA} {OUTPUT_SHA}");
        assert_eq!(precision(&line).unwrap().early_failures, 174);
        for broken in [
            line.replace("174", "173"),
            line.replace("3.90625", "NaN"),
            line.replace(OUTPUT_SHA, DATA_SHA),
            line.replace(DATA_SHA, OUTPUT_SHA),
            format!("{line}\n{line}"),
        ] {
            assert!(precision(&broken).is_err());
        }
    }

    #[test]
    fn evidence_is_pinned_and_optional_checkout_must_match() {
        assert!(evidence(None).is_ok());
        assert!(evidence(Some(Path::new("relative"))).is_err());
        let empty = tempfile::tempdir().unwrap();
        assert!(evidence(Some(empty.path())).is_err());
        let first = MANIFEST.lines().next().unwrap().split_once("  ").unwrap().1;
        let path = empty.path().join(first);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"changed file").unwrap();
        assert!(evidence(Some(empty.path())).unwrap_err().contains(first));
    }
}
