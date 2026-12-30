//! Direct and reciprocal checks for a synthetic 1 eV periodic Gaussian pair.
//!
//! The infinite-sum identity is [Poisson summation for dual bases](https://github.com/constantterm/gln/blob/2e2c0bfdd88e/ForMathlib/Analysis/Fourier/LatticePoissonSummation.lean#L208-L214).
//! The rapid decay of the Gaussian permits differentiation term by term.
//! The finite sums, numerical derivatives and tolerances are local checks.
//! They provide no error guarantee for Coulomb forces or other potentials.

use crate::PeriodicCell;
use serde::Serialize;
use std::f64::consts::TAU;

#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct GaussianPair {
    pub energy_ev: f64,
    /// Negative gradient with respect to the supplied Cartesian displacement.
    pub force_ev_per_a: [f64; 3],
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct GaussianCheck {
    pub direct: GaussianPair,
    pub reciprocal: GaussianPair,
    pub energy_abs_error_ev: f64,
    pub force_max_abs_error_ev_per_a: f64,
    /// Central difference of direct energies versus the reciprocal force.
    pub finite_difference_max_abs_error_ev_per_a: f64,
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn row_product(n: [f64; 3], h: &[f64; 9]) -> [f64; 3] {
    std::array::from_fn(|j| n[0] * h[j] + n[1] * h[j + 3] + n[2] * h[j + 6])
}

fn indices(cutoff: i32) -> impl Iterator<Item = [f64; 3]> {
    (-cutoff..=cutoff).flat_map(move |i| {
        (-cutoff..=cutoff)
            .flat_map(move |j| (-cutoff..=cutoff).map(move |k| [i, j, k].map(f64::from)))
    })
}

fn direct(h: &[f64; 9], x: [f64; 3], sigma_sq: f64, cutoff: i32) -> GaussianPair {
    let mut sum = GaussianPair::default();
    for n in indices(cutoff) {
        let offset = row_product(n, h);
        let r = std::array::from_fn(|j| x[j] + offset[j]);
        let weight = (-0.5 * dot(r, r) / sigma_sq).exp();
        sum.energy_ev += weight;
        for (f, component) in sum.force_ev_per_a.iter_mut().zip(r) {
            *f += weight * component / sigma_sq;
        }
    }
    sum
}

fn reciprocal(
    dual: &[f64; 9],
    x: [f64; 3],
    sigma_sq: f64,
    scale: f64,
    cutoff: i32,
) -> GaussianPair {
    let mut sum = GaussianPair::default();
    for m in indices(cutoff) {
        let k = row_product(m, dual).map(|v| TAU * v);
        let weight = scale * (-0.5 * sigma_sq * dot(k, k)).exp();
        let (sin, cos) = dot(k, x).sin_cos();
        sum.energy_ev += weight * cos;
        for (f, component) in sum.force_ev_per_a.iter_mut().zip(k) {
            *f += weight * sin * component;
        }
    }
    sum
}

fn max_error(a: [f64; 3], b: [f64; 3]) -> Result<f64, &'static str> {
    let mut worst = 0.0_f64;
    for (a, b) in a.into_iter().zip(b) {
        let error = (a - b).abs();
        if !error.is_finite() {
            return Err("non-finite Gaussian force or finite difference");
        }
        worst = worst.max(error);
    }
    Ok(worst)
}

/// Compare periodic sums of exp(-|x|² / (2 σ²)) in a fully periodic row cell H.
///
/// Each axis runs from -cutoff to +cutoff, capped at 64 for this cubic-cost
/// diagnostic. Both sums use the supplied displacement without wrapping.
/// For an unwrapped pair the direct window must contain its relevant images.
/// Increase the cutoff to check convergence. A returned report can have large
/// discrepancies. The caller decides which tolerances apply.
///
/// Returns an error for a degenerate cell, invalid width, non-finite data,
/// unresolvable finite-difference step or unsupported cutoff.
pub fn verify_periodic_gaussian(
    cell_rows_a: [f64; 9],
    displacement_a: [f64; 3],
    sigma_a: f64,
    cutoff: u32,
) -> Result<GaussianCheck, &'static str> {
    if cutoff > 64 {
        return Err("Gaussian cutoff must be in 0..=64");
    }
    let cutoff = cutoff as i32;
    let sigma_sq = sigma_a * sigma_a;
    if sigma_a <= 0.0 || !sigma_sq.is_normal() {
        return Err("Gaussian width must be positive with representable squared width");
    }
    if !displacement_a.iter().all(|v| v.is_finite()) {
        return Err("Gaussian displacement must be finite");
    }
    let cell = PeriodicCell::from_row_major_f64(&cell_rows_a, 0b111);
    let inv = cell
        .h_inv
        .ok_or("Gaussian check requires a finite, invertible cell")?;
    // The rows of H and the dual must have dot products δ_ij.
    let dual = std::array::from_fn(|i| inv[(i % 3) * 3 + i / 3]);
    let scale = (TAU * sigma_sq).powf(1.5) / cell.volume_a3;
    if !scale.is_normal() || !dual.iter().all(|v| v.is_finite()) {
        return Err("Gaussian reciprocal scale or basis is out of range");
    }

    let step = 1e-5 * sigma_a.min(1.0);
    let mut fd = [0.0; 3];
    for (axis, f) in fd.iter_mut().enumerate() {
        let mut lo = displacement_a;
        let mut hi = displacement_a;
        lo[axis] -= step;
        hi[axis] += step;
        if lo[axis] == displacement_a[axis] || hi[axis] == displacement_a[axis] {
            return Err("Gaussian finite-difference step below coordinate resolution");
        }
        *f = (direct(&cell.h, lo, sigma_sq, cutoff).energy_ev
            - direct(&cell.h, hi, sigma_sq, cutoff).energy_ev)
            / (hi[axis] - lo[axis]);
    }
    let direct = direct(&cell.h, displacement_a, sigma_sq, cutoff);
    let reciprocal = reciprocal(&dual, displacement_a, sigma_sq, scale, cutoff);
    let energy_abs_error_ev = (direct.energy_ev - reciprocal.energy_ev).abs();
    if !energy_abs_error_ev.is_finite() {
        return Err("non-finite Gaussian energy");
    }
    Ok(GaussianCheck {
        direct,
        reciprocal,
        energy_abs_error_ev,
        force_max_abs_error_ev_per_a: max_error(direct.force_ev_per_a, reciprocal.force_ev_per_a)?,
        finite_difference_max_abs_error_ev_per_a: max_error(fd, reciprocal.force_ev_per_a)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const CUBE: [f64; 9] = [6., 0., 0., 0., 6., 0., 0., 0., 6.];
    const SKEW: [f64; 9] = [6., 0., 0., 1.5, 5.5, 0., -0.8, 1., 6.5];
    const X: [f64; 3] = [0.73, -0.57, 1.16];

    #[test]
    fn both_sums_converge_and_force_matches_energy_difference() {
        for h in [CUBE, SKEW] {
            for x in [X, [2.92, 0.4, -0.7], [5.8, 0.7, 0.2]] {
                let coarse = verify_periodic_gaussian(h, x, 1.2, 3).unwrap();
                let fine = verify_periodic_gaussian(h, x, 1.2, 9).unwrap();
                assert!(fine.energy_abs_error_ev < coarse.energy_abs_error_ev.min(1e-11));
                assert!(
                    fine.force_max_abs_error_ev_per_a
                        < coarse.force_max_abs_error_ev_per_a.min(1e-11)
                );
                assert!(fine.finite_difference_max_abs_error_ev_per_a < 1e-8);
            }
        }
    }

    #[test]
    fn a_missing_transpose_hides_in_a_cube_but_fails_in_a_skew_cell() {
        for h in [CUBE, SKEW] {
            let cell = PeriodicCell::from_row_major_f64(&h, 7);
            let x = [5.8, 0.7, 0.2];
            let real = direct(&h, x, 1.44, 9);
            // Deliberate mutation, passing H^-1 instead of H^-T.
            let wrong = reciprocal(
                &cell.h_inv.unwrap(),
                x,
                1.44,
                (TAU * 1.44).powf(1.5) / cell.volume_a3,
                9,
            );
            let de = (real.energy_ev - wrong.energy_ev).abs();
            let df = max_error(real.force_ev_per_a, wrong.force_ev_per_a).unwrap();
            if h == CUBE {
                assert!(de.max(df) < 1e-11);
            } else {
                assert!(de > 0.2 && df > 0.5, "{de} {df}");
            }
        }
    }

    #[test]
    fn periodic_translation_and_basis_orientation_preserve_results() {
        let [a, b, c, d, e, f, g, h, i] = SKEW;
        let swapped = [d, e, f, a, b, c, g, h, i];
        let x = std::array::from_fn(|j| X[j] + SKEW[3 + j]);
        let original = verify_periodic_gaussian(SKEW, X, 1.6, 9).unwrap();
        let changed = verify_periodic_gaussian(swapped, x, 1.6, 9).unwrap();
        for (lhs, rhs) in [
            (original.direct, changed.direct),
            (original.reciprocal, changed.reciprocal),
        ] {
            assert!((lhs.energy_ev - rhs.energy_ev).abs() < 1e-11);
            assert!(max_error(lhs.force_ev_per_a, rhs.force_ev_per_a).unwrap() < 1e-11);
        }
    }

    #[test]
    fn rotating_a_pair_and_cell_rotates_the_forces() {
        fn rotate([x, y, z]: [f64; 3]) -> [f64; 3] {
            [(4. * x - 3. * y) / 5., (3. * x + 4. * y) / 5., z]
        }
        let mut h = SKEW;
        for row in h.as_chunks_mut::<3>().0 {
            *row = rotate(*row);
        }
        let original = verify_periodic_gaussian(SKEW, X, 1.2, 9).unwrap();
        let rotated = verify_periodic_gaussian(h, rotate(X), 1.2, 9).unwrap();
        for (lhs, rhs) in [
            (original.direct, rotated.direct),
            (original.reciprocal, rotated.reciprocal),
        ] {
            assert!((lhs.energy_ev - rhs.energy_ev).abs() < 1e-11);
            assert!(max_error(rotate(lhs.force_ev_per_a), rhs.force_ev_per_a).unwrap() < 1e-11);
        }
    }

    #[test]
    fn cutoff_zero_retains_the_origin_and_reports_the_disagreement() {
        let report = verify_periodic_gaussian(CUBE, [1., 0., 0.], 1., 0).unwrap();
        let value = (-0.5_f64).exp();
        assert!((report.direct.energy_ev - value).abs() < 1e-14);
        assert_eq!(report.direct.force_ev_per_a, [value, 0., 0.]);
        assert!((report.reciprocal.energy_ev - TAU.powf(1.5) / 216.).abs() < 1e-14);
        assert_eq!(report.reciprocal.force_ev_per_a, [0.; 3]);
        assert!(report.energy_abs_error_ev > 0.5);
    }

    #[test]
    fn invalid_inputs_fail_without_masking_nonfinite_components() {
        for sigma in [
            0.,
            -1.,
            f64::NAN,
            f64::INFINITY,
            f64::MIN_POSITIVE,
            f64::MAX,
        ] {
            assert!(verify_periodic_gaussian(CUBE, X, sigma, 1).is_err());
        }
        assert!(verify_periodic_gaussian([0.; 9], X, 1., 1).is_err());
        assert!(verify_periodic_gaussian([f64::NAN; 9], X, 1., 1).is_err());
        assert!(verify_periodic_gaussian(CUBE, [f64::INFINITY; 3], 1., 1).is_err());
        assert!(verify_periodic_gaussian(CUBE, [f64::MAX; 3], 1., 1).is_err());
        assert!(verify_periodic_gaussian(CUBE, X, 1., u32::MAX).is_err());
        assert!(max_error([0., f64::NAN, 0.], [0.; 3]).is_err());
    }
}
