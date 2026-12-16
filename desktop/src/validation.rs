//! Acceptance checks on local output, separate from the subprocess adapters.

use crate::study::{Analysis, DATA_SHA256, Settings};
use lupine_engines::{DT, Engine, Receipt, STEPS, STRIDE, Sample, Status};
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Checks {
    pub max_energy_drift_epsilon: f64,
    pub max_separation_difference_sigma: f64,
}

pub fn compare(samples: &[Sample], reference: &[Sample]) -> Result<Checks, String> {
    let expected = (STEPS / STRIDE + 1) as usize;
    if samples.len() != expected || reference.len() != expected {
        return Err(format!("Expected {expected} samples including step zero."));
    }
    let mut drift = 0.0_f64;
    let mut error = 0.0_f64;
    for (i, (s, r)) in samples.iter().zip(reference).enumerate() {
        let step = i as u32 * STRIDE;
        if s.step != step || !s.time.is_finite() || (s.time - f64::from(step) * DT).abs() > 1e-10 {
            return Err(format!("Unexpected sample time at step {step}."));
        }
        if [s.separation, s.total, s.potential, s.kinetic]
            .iter()
            .any(|v| !v.is_finite())
            || s.separation <= 0.0
            || s.kinetic < -1.0e-10
        {
            return Err(format!("Nonphysical sample at step {step}."));
        }
        let r6 = s.separation.powi(-6);
        if (s.total - s.potential - s.kinetic).abs() > 1e-7
            || (4.0 * r6 * (r6 - 1.0) - s.potential).abs() > 1e-6
        {
            return Err(format!("Energy consistency check failed at step {step}."));
        }
        error = error.max((s.separation - r.separation).abs());
        drift = drift.max((s.total - samples[0].total).abs());
        if error > 1e-5 || (s.total - r.total).abs() > 1e-5 {
            return Err(format!(
                "Trajectory differs from the recorded run at step {step}."
            ));
        }
    }
    if drift >= 0.0001 {
        return Err(format!(
            "Sampled energy drift exceeded the limit ({drift:.7} ε)."
        ));
    }
    Ok(Checks {
        max_energy_drift_epsilon: drift,
        max_separation_difference_sigma: error,
    })
}

pub fn reference() -> Result<Vec<Sample>, String> {
    let data = lupine_engines::sample();
    compare(&data, &data)?;
    if (data[0].separation - 1.2).abs() > 1e-10
        || data[0].kinetic != 0.0
        || (data[data.len() - 1].separation - 1.17677812).abs() > 1e-7
    {
        return Err("Recorded LAMMPS dimer failed the endpoint checks.".into());
    }
    Ok(data)
}

pub fn accept(receipt: &Receipt, expected_engine: Engine) -> Result<Checks, String> {
    if receipt.status != Status::Completed
        || !receipt.probe.ready
        || receipt.engine != expected_engine
    {
        return Err("Missing completed run or environment confirmation.".into());
    }
    let checks = compare(&receipt.samples, &reference()?)?;
    if expected_engine == Engine::PyTorch {
        let s = Analysis::evaluate(Settings::default())?;
        let p = receipt
            .precision
            .as_ref()
            .ok_or("Missing PyTorch precision results.")?;
        if p.input_sha256 != DATA_SHA256
            || p.output_sha256 != s.output_sha256
            || p.pairs as usize != s.rows.len()
            || p.early_failures as usize != s.round_first.outside_tolerance
            || p.late_failures as usize != s.subtract_first.outside_tolerance
            || p.exact_subtractions as usize != s.exact_subtractions
            || !p.early_max_mev.is_finite()
            || !p.late_max_mev.is_finite()
            || (p.early_max_mev - s.round_first.max_abs_error_mev).abs() > 1e-9
            || (p.late_max_mev - s.subtract_first.max_abs_error_mev).abs() > 1e-9
        {
            return Err("The PyTorch result differs from the embedded reference study.".into());
        }
    }
    Ok(checks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_reject_corrupted_series() {
        let data = reference().unwrap();
        let result = compare(&data, &data).unwrap();
        assert!(result.max_energy_drift_epsilon > 0.00007);
        assert_eq!(result.max_separation_difference_sigma, 0.0);
        assert!(compare(&data[..80], &data).is_err());
        let mut broken = data.clone();
        broken[2].time = f64::NAN;
        assert!(compare(&broken, &data).is_err());
        broken = data.clone();
        broken[20].separation += 0.01;
        assert!(compare(&broken, &data).is_err());
        broken = data.clone();
        broken[40].kinetic += 0.0002;
        broken[40].total += 0.0002;
        assert!(compare(&broken, &data).is_err());
    }
}
