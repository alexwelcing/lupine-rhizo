//! Offline numerical checks. The separate Lean contract covers exact identities.
use crate::byo_trajectory::write_utf8_atomic_0600;
use anyhow::{anyhow, ensure, Result};
use clap::Args;
use lupine_atomistic::{parse_atomistic_bytes, verify_periodic_gaussian, PeriodicCell};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::PathBuf;

const REVISION: &str = "2e2c0bfdd88ec0fd0bc137d3b503558aeb2d7474";
const ENERGY: f64 = 1e-11;
const FORCE: f64 = 1e-11;
const DIFFERENCE: f64 = 1e-8;
const SIGMA: f64 = 1.2;

#[derive(Args, Debug)]
pub struct Options {
    /// Also test the closest pair in a local structure with full periodicity.
    #[arg(long)]
    input: Option<PathBuf>,
    /// Zero-based frame in the input. The default is the first frame.
    #[arg(long, requires = "input")]
    frame: Option<usize>,
    /// Image and frequency cutoff on each side for local data only (2..=64).
    #[arg(long, requires = "input", value_parser = clap::value_parser!(u32).range(2..=64))]
    cutoff: Option<u32>,
    /// Save the scalar JSON report locally (Unix mode 0600).
    #[arg(long)]
    output: Option<PathBuf>,
}

fn rotate([x, y, z]: [f64; 3]) -> [f64; 3] {
    [(4. * x - 3. * y) / 5., (3. * x + 4. * y) / 5., z]
}

fn rotate_rows(mut h: [f64; 9]) -> [f64; 9] {
    for row in h.as_chunks_mut::<3>().0 {
        *row = rotate(*row);
    }
    h
}

fn difference(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.into_iter()
        .zip(b)
        .map(|(x, y)| (x - y).abs())
        .fold(0., f64::max)
}

// With a fixed finite window, compare two successive truncations as well as
// the rotated problem. Only scalar residuals leave this function.
fn check(h: [f64; 9], x: [f64; 3], n: u32) -> Result<Value> {
    let eval = |h, x, n| verify_periodic_gaussian(h, x, SIGMA, n).map_err(|e| anyhow!(e));
    let low = eval(h, x, n - 1)?;
    let high = eval(h, x, n)?;
    let rotated = eval(rotate_rows(h), rotate(x), n)?;
    let energy = high.energy_abs_error_ev.max(rotated.energy_abs_error_ev);
    let force = high
        .force_max_abs_error_ev_per_a
        .max(rotated.force_max_abs_error_ev_per_a);
    let fd = high
        .finite_difference_max_abs_error_ev_per_a
        .max(rotated.finite_difference_max_abs_error_ev_per_a);
    let mut de = 0_f64;
    let mut df = 0_f64;
    let mut re = 0_f64;
    let mut rf = 0_f64;
    for (a, b, c) in [
        (low.direct, high.direct, rotated.direct),
        (low.reciprocal, high.reciprocal, rotated.reciprocal),
    ] {
        de = de.max((a.energy_ev - b.energy_ev).abs());
        df = df.max(difference(a.force_ev_per_a, b.force_ev_per_a));
        re = re.max((b.energy_ev - c.energy_ev).abs());
        rf = rf.max(difference(rotate(b.force_ev_per_a), c.force_ev_per_a));
    }
    Ok(json!({
        "cutoff": n,
        "agreement": {"energy_ev":energy, "force_ev_per_a":force, "finite_difference_ev_per_a":fd},
        "cutoff_change": {"energy_ev":de,"force_ev_per_a":df},
        "rotation": {"energy_ev":re,"force_ev_per_a":rf},
        "passed": ([energy,de,re].iter().all(|&e| e<=ENERGY)
            && [force,df,rf].iter().all(|&e| e<=FORCE) && fd<=DIFFERENCE)
    }))
}

fn closest(h: [f64; 9], z: &[u8], positions: &[[f64; 3]]) -> Result<(f64, [f64; 3])> {
    let data = PeriodicCell::from_row_major_f64(&h, 7)
        .analyze_neighbors_and_bonds_f64(z, positions, 5.)
        .map_err(|e| anyhow!(e))?;
    let (_, _, d, v) = data
        .closest_pair
        .ok_or_else(|| anyhow!("expected at least two atoms"))?;
    ensure!(
        d > 0. && d.is_finite(),
        "invalid or coincident closest pair"
    );
    Ok((d, v))
}

fn audit(opts: &Options) -> Result<Value> {
    let mut tests = Vec::new();
    for (label, h) in [
        ("cube", [6., 0., 0., 0., 6., 0., 0., 0., 6.]),
        ("skew", [6., 0., 0., 1.5, 5.5, 0., -0.8, 1., 6.5]),
    ] {
        for (i, x) in [[0.73, -0.57, 1.16], [2.92, 0.4, -0.7], [5.8, 0.7, 0.2]]
            .into_iter()
            .enumerate()
        {
            let mut row = check(h, x, 9)?;
            row["case"] = json!(format!("{label}-{i}"));
            tests.push(row);
        }
    }
    if let Some(path) = &opts.input {
        if let Some(out) = &opts.output {
            ensure!(
                !out.exists() || out.canonicalize()? != path.canonicalize()?,
                "output would replace input"
            );
        }
        let bytes = std::fs::read(path)?;
        let filename = path.file_name().and_then(|n| n.to_str()).unwrap_or("input");
        let (_, frames) = parse_atomistic_bytes(filename, &bytes)
            .map_err(|_| anyhow!("cannot parse local structure"))?;
        let index = opts.frame.unwrap_or(0);
        let f = frames
            .get(index)
            .ok_or_else(|| anyhow!("frame index outside input"))?;
        ensure!(
            f.has_explicit_cell && f.pbc_mask == 7,
            "an explicit, fully periodic box is required"
        );
        let h = f.cell.map(f64::from);
        let positions: Vec<_> = f.positions.iter().map(|p| p.map(f64::from)).collect();
        let (d, x) = closest(h, &f.atomic_numbers, &positions)?;
        let rotated: Vec<_> = positions.into_iter().map(rotate).collect();
        let (dr, _) = closest(rotate_rows(h), &f.atomic_numbers, &rotated)?;
        let mut row = check(h, x, opts.cutoff.unwrap_or(16))?;
        let error = (dr - d).abs();
        row["case"] = json!("local-pair");
        row["input_sha256"] = json!(format!("{:x}", Sha256::digest(&bytes)));
        row["frame"] = json!(index);
        row["parsed_precision"] = json!("float32");
        row["closest_distance_rotation_error_a"] = json!(error);
        row["passed"] = json!(row["passed"] == true && error <= 1e-10);
        tests.push(row);
    }
    let report = json!({
        "schema":"dev.lupine.periodic-gaussian/v1",
        "gln_revision":REVISION,
        "sigma_a":SIGMA,
        "limits":{"energy_ev":ENERGY,"force_ev_per_a":FORCE,"finite_difference_ev_per_a":DIFFERENCE,"distance_a":1e-10},
        "passed":tests.iter().all(|row| row["passed"]==true),
        "checks":tests
    });
    lupine_protocol::assert_no_raw_coordinates(&report, "$").map_err(|e| anyhow!(e))?;
    Ok(report)
}

pub fn run(opts: Options) -> Result<()> {
    let report = audit(&opts)?;
    let text = serde_json::to_string_pretty(&report)?;
    if let Some(out) = opts.output {
        write_utf8_atomic_0600(&out, &text)?;
    }
    println!("{text}");
    ensure!(
        report["passed"] == true,
        "periodic check exceeded tolerance; inspect residuals and cutoff convergence"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn underresolved_window_fails() {
        assert_eq!(
            check([6., 0., 0., 0., 6., 0., 0., 0., 6.], [0.7, 0.8, 1.1], 2).unwrap()["passed"],
            false
        );
    }
    #[test]
    fn local_frame_is_redacted_and_must_be_periodic() {
        let path = std::env::temp_dir().join(format!("{}.extxyz", uuid::Uuid::new_v4()));
        let mut opts = Options {
            input: Some(path.clone()),
            frame: None,
            output: None,
            cutoff: None,
        };
        std::fs::write(&path, "2\nprivate\nCu 0 0 0\nCu 1.2357 0 0\n").unwrap();
        assert!(audit(&opts).is_err());
        std::fs::write(&path,"2\nLattice=\"6 0 0 1.5 5.5 0 -0.8 1 6.5\" pbc=\"T T T\" Properties=species:S:1:pos:R:3 private\nCu 0 0 0\nCu 1.2357 0 0\n").unwrap();
        let result = audit(&opts).unwrap();
        assert_eq!(result["passed"], true, "{result}");
        let row = &result["checks"][6];
        assert_eq!(row["case"], "local-pair");
        for fragment in ["private", "Cu 1.2357", path.to_str().unwrap()] {
            assert!(!result.to_string().contains(fragment));
        }
        opts.frame = Some(1);
        assert!(audit(&opts).is_err());
        opts.frame = None;
        opts.output = Some(path.clone());
        assert!(run(opts).is_err());
        std::fs::remove_file(path).unwrap();
    }
}
