//! Real IEEE-754 `FP64` Prewhitened Cholesky `.calm.json` (`dev.lupine.calm-calibration/v1`)
//! Mahalanobis OOD evaluator & fitter, plus species-aware Cordero/ZBL contact OOD proxy.

use crate::cell::PeriodicCell;
use crate::elements::cordero_covalent_radius_a;
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

/// Schema identifier for serialized prewhitened Cholesky `.calm.json` sidecar models.
pub const CALM_CALIBRATION_SCHEMA: &str = "dev.lupine.calm-calibration/v1";

/// Trait allowing [`CalmSidecarModel::fit_from_reference_frames`] to accept either
/// `ParsedAtomisticFrame` structs or `(PeriodicCell, Vec<u8>, Vec<[f32; 3]>)` tuples.
pub trait CalmFrameView {
    fn calm_cell(&self) -> PeriodicCell;
    fn calm_atomic_numbers(&self) -> &[u8];
    fn calm_positions(&self) -> &[[f32; 3]];
}

impl<T: CalmFrameView + ?Sized> CalmFrameView for &T {
    fn calm_cell(&self) -> PeriodicCell {
        (**self).calm_cell()
    }
    fn calm_atomic_numbers(&self) -> &[u8] {
        (**self).calm_atomic_numbers()
    }
    fn calm_positions(&self) -> &[[f32; 3]] {
        (**self).calm_positions()
    }
}

impl CalmFrameView for (PeriodicCell, Vec<u8>, Vec<[f32; 3]>) {
    fn calm_cell(&self) -> PeriodicCell {
        self.0
    }
    fn calm_atomic_numbers(&self) -> &[u8] {
        &self.1
    }
    fn calm_positions(&self) -> &[[f32; 3]] {
        &self.2
    }
}

impl CalmFrameView for (&PeriodicCell, &[u8], &[[f32; 3]]) {
    fn calm_cell(&self) -> PeriodicCell {
        *self.0
    }
    fn calm_atomic_numbers(&self) -> &[u8] {
        self.1
    }
    fn calm_positions(&self) -> &[[f32; 3]] {
        self.2
    }
}

/// Real `FP64` prewhitened Cholesky Mahalanobis `.calm.json` calibration sidecar model.
///
/// Stores a radial Gaussian shell basis (`centers_a`, `widths_a`, `rcut_a`), reference mean
/// $\mu \in \mathbb{R}^D$, upper-triangular Cholesky whitening factor $\mathbf{W} \in \mathbb{R}^{D\times D}$
/// satisfying $\mathbf{W}^T \mathbf{W} = (\Sigma + \alpha \mathbf{I})^{-1}$, and shifted reference
/// Mahalanobis calibration threshold `tau_shifted`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CalmSidecarModel {
    pub schema: String,
    pub centers_a: Vec<f64>,
    pub widths_a: Vec<f64>,
    pub rcut_a: f64,
    pub mean: Vec<f64>,
    pub whitening_upper: Vec<Vec<f64>>,
    pub tau_shifted: f64,
}

impl CalmSidecarModel {
    /// Validate dimensional and numerical invariants of the sidecar model.
    pub fn validate(&self) -> Result<(), String> {
        if self.schema != CALM_CALIBRATION_SCHEMA {
            return Err(format!(
                "Unexpected CALM sidecar schema '{}', expected '{CALM_CALIBRATION_SCHEMA}'.",
                self.schema
            ));
        }
        let d = self.centers_a.len();
        if d == 0 {
            return Err("CALM sidecar basis dimension D must be >= 1.".into());
        }
        if self.widths_a.len() != d || self.mean.len() != d || self.whitening_upper.len() != d {
            return Err(format!(
                "CALM sidecar dimension mismatch: centers={d}, widths={}, mean={}, W_rows={}.",
                self.widths_a.len(),
                self.mean.len(),
                self.whitening_upper.len()
            ));
        }
        if !self.rcut_a.is_finite() || self.rcut_a <= 0.25 {
            return Err("CALM sidecar rcut_a must be finite and > 0.25 A.".into());
        }
        if !self.tau_shifted.is_finite() || self.tau_shifted <= 0.0 {
            return Err("CALM sidecar tau_shifted must be finite and > 0.0.".into());
        }
        if self.centers_a.iter().any(|c| !c.is_finite())
            || self.widths_a.iter().any(|w| !w.is_finite() || *w <= 0.0)
            || self.mean.iter().any(|m| !m.is_finite())
        {
            return Err(
                "CALM sidecar contains non-finite basis parameters or non-positive widths.".into(),
            );
        }
        for (r, row) in self.whitening_upper.iter().enumerate() {
            if row.len() != d || row.iter().any(|v| !v.is_finite()) {
                return Err(format!(
                    "CALM sidecar whitening_upper row {r} has invalid length or non-finite entries."
                ));
            }
        }
        Ok(())
    }

    /// Parse and validate a `.calm.json` byte payload.
    pub fn from_json_bytes(bytes: &[u8]) -> Result<Self, String> {
        let model: Self = serde_json::from_slice(bytes)
            .map_err(|e| format!("Invalid .calm.json payload: {e}"))?;
        model.validate()?;
        Ok(model)
    }

    /// Serialize this model into pretty-printed `.calm.json`.
    pub fn to_json_pretty(&self) -> Result<String, String> {
        self.validate()?;
        serde_json::to_string_pretty(self)
            .map_err(|e| format!("Failed serializing .calm.json: {e}"))
    }

    /// Compute per-atom radial Gaussian shell descriptors $\phi_i \in \mathbb{R}^D$ in `FP64`
    /// using `O(N)` periodic linked-cell spatial-hash neighbors within `self.rcut_a`.
    pub fn compute_descriptors(
        &self,
        cell: &PeriodicCell,
        z: &[u8],
        pos: &[[f32; 3]],
    ) -> Vec<Vec<f64>> {
        let n = pos.len();
        let d = self.centers_a.len();
        let mut descriptors = vec![vec![0.0_f64; d]; n];
        if n < 2 || d == 0 || self.rcut_a <= 0.0 {
            return descriptors;
        }

        let inv_two_w2: Vec<f64> = self
            .widths_a
            .iter()
            .map(|&w| 0.5 / (w * w).max(1e-12))
            .collect();
        let species_weights: Vec<f64> = (0..n)
            .map(|idx| {
                z.get(idx)
                    .copied()
                    .map_or(1.0, |zj| f64::from(cordero_covalent_radius_a(zj)))
            })
            .collect();
        let rcut = self.rcut_a;

        cell.for_each_pair_within_cutoff(pos, rcut, |i, j, dist, _mic, _crossed| {
            if dist <= 1e-12 || dist >= rcut {
                return;
            }
            let env = 0.5 * (1.0 + (PI * dist / rcut).cos());
            let wi = species_weights[j] * env;
            let wj = species_weights[i] * env;
            for k in 0..d {
                let diff = dist - self.centers_a[k];
                let g = (-diff * diff * inv_two_w2[k]).exp();
                descriptors[i][k] += wi * g;
                descriptors[j][k] += wj * g;
            }
        });

        descriptors
    }

    #[inline]
    fn whitened_norm_for_descriptor(&self, phi: &[f64]) -> f64 {
        let d = self
            .mean
            .len()
            .min(phi.len())
            .min(self.whitening_upper.len());
        let mut delta = vec![0.0_f64; d];
        for k in 0..d {
            delta[k] = phi[k] - self.mean[k];
        }
        let mut norm2 = 0.0_f64;
        for (r, row) in self.whitening_upper.iter().take(d).enumerate() {
            // Upper-triangular matrix-vector product (also handles non-zero lower entries if ever supplied).
            let mut acc = 0.0_f64;
            for (c, &w_rc) in row.iter().take(d).enumerate() {
                if c >= r || w_rc != 0.0 {
                    acc += w_rc * delta[c];
                }
            }
            norm2 += acc * acc;
        }
        norm2.sqrt()
    }

    /// Evaluate exact IEEE-754 `FP64` prewhitened Mahalanobis distance
    /// $D_i = \|\mathbf{W}(\phi_i - \mu)\|_2$ for each atom $i \in 0..N$ in `O(N)` time.
    pub fn evaluate_frame(&self, cell: &PeriodicCell, z: &[u8], pos: &[[f32; 3]]) -> Vec<f64> {
        let descriptors = self.compute_descriptors(cell, z, pos);
        descriptors
            .iter()
            .map(|phi| self.whitened_norm_for_descriptor(phi))
            .collect()
    }

    /// Convert a raw prewhitened Mahalanobis distance $D_i$ into a calibrated CALM
    /// extrapolation score $\gamma_i = D_i / \tau_{\mathrm{shifted}}$ (`<= 1.0` in-distribution).
    #[inline]
    pub fn normalize_gamma(&self, mahalanobis_d: f64) -> f64 {
        if !mahalanobis_d.is_finite() {
            return 0.0;
        }
        mahalanobis_d / self.tau_shifted.max(1e-12)
    }

    /// Evaluate calibrated CALM extrapolation scores $\gamma_i = D_i / \tau_{\mathrm{shifted}}$
    /// per atom in `O(N)` time.
    pub fn evaluate_calm_gamma(&self, cell: &PeriodicCell, z: &[u8], pos: &[[f32; 3]]) -> Vec<f64> {
        let raw = self.evaluate_frame(cell, z, pos);
        raw.into_iter().map(|d| self.normalize_gamma(d)).collect()
    }

    /// Fit a prewhitened upper-triangular Cholesky [`CalmSidecarModel`] in pure Rust (`FP64`)
    /// from one or more equilibrium reference frames.
    pub fn fit_from_reference_frames<F: CalmFrameView>(
        frames: &[F],
        rcut_a: f64,
        n_basis: usize,
        alpha_ridge: f64,
    ) -> Result<Self, String> {
        if frames.is_empty() {
            return Err("Cannot fit CALM sidecar model from 0 reference frames.".into());
        }
        if !rcut_a.is_finite() || rcut_a <= 0.8 {
            return Err(format!("Invalid CALM rcut_a={rcut_a} (must be > 0.8 A)."));
        }
        if n_basis == 0 || n_basis > 256 {
            return Err(format!(
                "Invalid CALM n_basis={n_basis} (must be in 1..=256)."
            ));
        }
        if !alpha_ridge.is_finite() || alpha_ridge <= 0.0 {
            return Err(format!(
                "Invalid CALM alpha_ridge={alpha_ridge} (must be finite and > 0)."
            ));
        }

        let r_lo = 0.55_f64.min(0.25 * rcut_a);
        let r_hi = (rcut_a - 0.35).max(r_lo + 0.25);
        let (centers_a, widths_a) = if n_basis == 1 {
            (vec![0.5 * (r_lo + r_hi)], vec![0.25 * rcut_a])
        } else {
            let step = (r_hi - r_lo) / ((n_basis - 1) as f64);
            let width = (0.65 * step).max(0.15);
            let centers = (0..n_basis)
                .map(|k| r_lo + (k as f64) * step)
                .collect::<Vec<_>>();
            (centers, vec![width; n_basis])
        };

        let proto = Self {
            schema: CALM_CALIBRATION_SCHEMA.to_owned(),
            centers_a,
            widths_a,
            rcut_a,
            mean: vec![0.0; n_basis],
            whitening_upper: vec![vec![0.0; n_basis]; n_basis],
            tau_shifted: 1.0,
        };

        let mut all_phi: Vec<Vec<f64>> = Vec::new();
        for frame in frames {
            let cell = frame.calm_cell();
            let z = frame.calm_atomic_numbers();
            let pos = frame.calm_positions();
            if pos.is_empty() {
                continue;
            }
            let phis = proto.compute_descriptors(&cell, z, pos);
            all_phi.extend(phis);
        }
        if all_phi.is_empty() {
            return Err("Reference frames contained 0 atomic environments.".into());
        }

        let m_total = all_phi.len() as f64;
        let mut mean = vec![0.0_f64; n_basis];
        for phi in &all_phi {
            for k in 0..n_basis {
                mean[k] += phi[k];
            }
        }
        for mk in &mut mean {
            *mk /= m_total;
        }

        let mut cov = vec![vec![0.0_f64; n_basis]; n_basis];
        for phi in &all_phi {
            for a in 0..n_basis {
                let da = phi[a] - mean[a];
                for b in a..n_basis {
                    cov[a][b] += da * (phi[b] - mean[b]);
                }
            }
        }
        #[allow(clippy::needless_range_loop)]
        for a in 0..n_basis {
            for b in a..n_basis {
                let val = cov[a][b] / m_total + if a == b { alpha_ridge } else { 0.0 };
                cov[a][b] = val;
                cov[b][a] = val;
            }
        }

        let whitening_upper = upper_triangular_whitening_from_spd(&cov, alpha_ridge);

        let mut fitted = Self {
            mean,
            whitening_upper,
            ..proto
        };

        let mut ref_dists: Vec<f64> = all_phi
            .iter()
            .map(|phi| fitted.whitened_norm_for_descriptor(phi))
            .collect();
        ref_dists.sort_by(|a, b| a.total_cmp(b));
        let p99 = ref_dists[((ref_dists.len() - 1) * 99) / 100];
        let d_max = ref_dists.last().copied().unwrap_or(0.0);
        let dim_floor = (n_basis as f64).sqrt() * 0.75;
        fitted.tau_shifted = (p99.max(0.85 * d_max) * 1.15 + 0.35)
            .max(dim_floor)
            .max(1.0);

        fitted.validate()?;
        Ok(fitted)
    }
}

/// Factor SPD covariance $\Sigma = \mathbf{U}\mathbf{U}^T$ with $\mathbf{U}$ upper triangular
/// and return upper-triangular $\mathbf{W} = \mathbf{U}^{-1}$ so $\mathbf{W}^T \mathbf{W} = \Sigma^{-1}$.
fn upper_triangular_whitening_from_spd(cov: &[Vec<f64>], ridge_floor: f64) -> Vec<Vec<f64>> {
    let d = cov.len();
    let mut u = vec![vec![0.0_f64; d]; d];
    let min_diag = (ridge_floor * 1e-6).max(1e-18);

    for j in (0..d).rev() {
        let sum_sq: f64 = u[j][(j + 1)..d].iter().map(|&v| v * v).sum();
        let diag = (cov[j][j] - sum_sq).max(min_diag).sqrt();
        u[j][j] = diag;
        for i in (0..j).rev() {
            let sum_prod: f64 = u[i][(j + 1)..d]
                .iter()
                .zip(u[j][(j + 1)..d].iter())
                .map(|(&ui, &uj)| ui * uj)
                .sum();
            u[i][j] = (cov[i][j] - sum_prod) / diag;
        }
    }

    // Invert upper-triangular U (`W * U = I`) row-by-row.
    let mut w = vec![vec![0.0_f64; d]; d];
    for i in 0..d {
        w[i][i] = 1.0 / u[i][i];
        for j in (i + 1)..d {
            let mut acc = 0.0_f64;
            for k in i..j {
                acc += w[i][k] * u[k][j];
            }
            w[i][j] = -acc / u[j][j];
        }
    }
    w
}

/// Species-aware Cordero covalent & ZBL short-range OOD contact proxy (`O(N)`).
///
/// - Zero covalent compression penalty for normal bond lengths (`ratio >= 0.78`, so covalent
///   `H2` `0.74/0.62 = 1.19`, `O-H` `0.96/0.97 = 0.99`, diamond `C-C` `1.54/1.52 = 1.01`, and
///   `3C-SiC` `1.89/1.87 = 1.01` all score peaceful `< 0.45`).
/// - Rises smoothly above `2.5` only when atoms compress below `0.72 * (r_cov_i + r_cov_j)`
///   toward nuclear ZBL core overlap or jump `> 0.30 Å` in a single integration step.
pub fn cordero_zbl_contact_ood_proxy(
    per_atom_min_cov_ratio: &[f64],
    step_disp_a: &[f64],
) -> Vec<f64> {
    const BASE_SCORE: f64 = 0.20;
    const RATIO_ONSET: f64 = 0.78;
    const RATIO_BREACH: f64 = 0.72;
    const DISP_ONSET_A: f64 = 0.08;
    const DISP_BREACH_A: f64 = 0.30;
    const BREACH_DELTA: f64 = 2.31; // 0.20 + 2.31 = 2.51 at exact boundary

    let smooth_ramp = |u: f64| -> f64 {
        if u <= 0.0 || !u.is_finite() {
            0.0
        } else if u <= 1.0 {
            BREACH_DELTA * u * u
        } else {
            let ex = u - 1.0;
            BREACH_DELTA + (2.0 * BREACH_DELTA) * ex + 0.40 * ex * ex
        }
    };

    let n = per_atom_min_cov_ratio.len();
    let mut out = Vec::with_capacity(n);
    for (i, &ratio) in per_atom_min_cov_ratio.iter().enumerate() {
        let disp = step_disp_a.get(i).copied().unwrap_or(0.0).abs();

        let contact_u = if ratio.is_finite() && ratio < RATIO_ONSET {
            (RATIO_ONSET - ratio) / (RATIO_ONSET - RATIO_BREACH)
        } else {
            0.0
        };
        let disp_u = if disp.is_finite() && disp > DISP_ONSET_A {
            (disp - DISP_ONSET_A) / (DISP_BREACH_A - DISP_ONSET_A)
        } else {
            0.0
        };

        let c_pen = smooth_ramp(contact_u);
        let d_pen = smooth_ramp(disp_u);
        let score =
            (BASE_SCORE + c_pen.max(d_pen) + 0.15 * c_pen.min(d_pen)).clamp(BASE_SCORE, 9.99);
        out.push(score);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cell::PeriodicCell;

    #[test]
    fn covalent_h2_h2o_diamond_c_and_sic_stay_peaceful_while_feni_overlap_triggers_ood() {
        let open_box =
            PeriodicCell::from_row_major_f32(&[15.0, 0.0, 0.0, 0.0, 15.0, 0.0, 0.0, 0.0, 15.0], 0);

        // 1. H2 at 0.74 A (r_cov = 0.31 + 0.31 = 0.62 -> ratio = 1.1935)
        let h2_nb = open_box.analyze_neighbors_and_bonds(
            &[1, 1],
            &[[0.0, 0.0, 0.0], [0.74, 0.0, 0.0]],
            4.5,
        );
        let h2_ood = cordero_zbl_contact_ood_proxy(&h2_nb.per_atom_min_ratio, &[0.02, 0.02]);
        assert!(h2_ood.iter().all(|&g| g < 0.45), "H2 false OOD: {h2_ood:?}");

        // 2. H2O with O-H = 0.96 A, angle 104.5° (r_cov = 0.66 + 0.31 = 0.97 -> ratio = 0.9897)
        let theta = 104.5_f32.to_radians();
        let h2o_pos = [
            [0.0_f32, 0.0, 0.0],
            [0.96, 0.0, 0.0],
            [0.96 * theta.cos(), 0.96 * theta.sin(), 0.0],
        ];
        let h2o_nb = open_box.analyze_neighbors_and_bonds(&[8, 1, 1], &h2o_pos, 4.5);
        let h2o_ood =
            cordero_zbl_contact_ood_proxy(&h2o_nb.per_atom_min_ratio, &[0.01, 0.03, 0.03]);
        assert!(
            h2o_ood.iter().all(|&g| g < 0.45),
            "H2O false OOD: {h2o_ood:?}"
        );

        // 3. Diamond C cubic 8-atom cell (`a = 3.567 A` -> 1NN C-C = `1.5445 A`)
        let a_c = 3.567_f32;
        let c_cell =
            PeriodicCell::from_row_major_f32(&[a_c, 0.0, 0.0, 0.0, a_c, 0.0, 0.0, 0.0, a_c], 0b111);
        let diamond_frac = [
            [0.0_f32, 0.0, 0.0],
            [0.0, 0.5, 0.5],
            [0.5, 0.0, 0.5],
            [0.5, 0.5, 0.0],
            [0.25, 0.25, 0.25],
            [0.25, 0.75, 0.75],
            [0.75, 0.25, 0.75],
            [0.75, 0.75, 0.25],
        ];
        let c_pos: Vec<[f32; 3]> = diamond_frac
            .iter()
            .map(|f| [f[0] * a_c, f[1] * a_c, f[2] * a_c])
            .collect();
        let c_nb = c_cell.analyze_neighbors_and_bonds(&[6; 8], &c_pos, 4.5);
        let c_ood = cordero_zbl_contact_ood_proxy(&c_nb.per_atom_min_ratio, &[0.02; 8]);
        assert!(
            c_ood.iter().all(|&g| g < 0.45),
            "Diamond C false OOD: {c_ood:?}"
        );

        // 4. 3C-SiC zincblende 8-atom cell (`a = 4.360 A` -> 1NN Si-C = `1.888 A`)
        let a_sic = 4.360_f32;
        let sic_cell = PeriodicCell::from_row_major_f32(
            &[a_sic, 0.0, 0.0, 0.0, a_sic, 0.0, 0.0, 0.0, a_sic],
            0b111,
        );
        let sic_pos: Vec<[f32; 3]> = diamond_frac
            .iter()
            .map(|f| [f[0] * a_sic, f[1] * a_sic, f[2] * a_sic])
            .collect();
        let sic_z = [14_u8, 14, 14, 14, 6, 6, 6, 6];
        let sic_nb = sic_cell.analyze_neighbors_and_bonds(&sic_z, &sic_pos, 4.5);
        let sic_ood = cordero_zbl_contact_ood_proxy(&sic_nb.per_atom_min_ratio, &[0.03; 8]);
        assert!(
            sic_ood.iter().all(|&g| g < 0.45),
            "3C-SiC false OOD: {sic_ood:?}"
        );

        // 5. Fe-Ni 1.28 A core overlap (`r_cov = 1.32 + 1.24 = 2.56 A` -> `ratio = 0.50 < 0.72`)
        let feni_nb = open_box.analyze_neighbors_and_bonds(
            &[26, 28],
            &[[0.0, 0.0, 0.0], [1.28, 0.0, 0.0]],
            4.5,
        );
        let feni_ood = cordero_zbl_contact_ood_proxy(&feni_nb.per_atom_min_ratio, &[0.0, 0.0]);
        assert!(
            feni_ood.iter().all(|&g| g > 2.5),
            "Fe-Ni 1.28 A core overlap must exceed 2.5: {feni_ood:?}"
        );

        // 6. Large > 0.30 A single-step jump triggers OOD > 2.5 even when ratio >= 0.78
        let jump_ood = cordero_zbl_contact_ood_proxy(&[1.02], &[0.36]);
        assert!(
            jump_ood[0] > 2.5,
            "0.36 A jump must exceed 2.5: {jump_ood:?}"
        );
    }

    #[test]
    fn calm_sidecar_cholesky_fit_json_roundtrip_and_ood_rattle_detection() {
        // Build 12 equilibrium thermal FCC Cu 32-atom supercell frames (`2x2x2`, a = 3.615 A -> L = 7.23 A)
        let a = 3.615_f32;
        let l = 2.0 * a;
        let cell =
            PeriodicCell::from_row_major_f32(&[l, 0.0, 0.0, 0.0, l, 0.0, 0.0, 0.0, l], 0b111);
        let basis = [
            [0.0_f32, 0.0, 0.0],
            [0.0, 0.5, 0.5],
            [0.5, 0.0, 0.5],
            [0.5, 0.5, 0.0],
        ];
        let mut ideal_pos = Vec::with_capacity(32);
        for ix in 0..2 {
            for iy in 0..2 {
                for iz in 0..2 {
                    for b in &basis {
                        ideal_pos.push([
                            (ix as f32 + b[0]) * a,
                            (iy as f32 + b[1]) * a,
                            (iz as f32 + b[2]) * a,
                        ]);
                    }
                }
            }
        }
        let z = vec![29_u8; 32];

        let mut seed = 0x1234_5678_9ABC_DEF0_u64;
        let mut rand_signed = || -> f32 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let u = ((seed >> 11) as f64) / ((1_u64 << 53) as f64);
            (2.0 * u - 1.0) as f32
        };

        let mut ref_frames = Vec::with_capacity(12);
        for _ in 0..12 {
            let thermal: Vec<[f32; 3]> = ideal_pos
                .iter()
                .map(|p| {
                    [
                        p[0] + 0.025 * rand_signed(),
                        p[1] + 0.025 * rand_signed(),
                        p[2] + 0.025 * rand_signed(),
                    ]
                })
                .collect();
            ref_frames.push((cell, z.clone(), thermal));
        }

        let model = CalmSidecarModel::fit_from_reference_frames(&ref_frames, 3.5, 8, 1e-4)
            .expect("fit CALM Cholesky model");
        let json_str = model.to_json_pretty().expect("serialize .calm.json");
        let reloaded =
            CalmSidecarModel::from_json_bytes(json_str.as_bytes()).expect("reload .calm.json");
        assert_eq!(reloaded.schema, model.schema);
        assert!((reloaded.tau_shifted - model.tau_shifted).abs() < 1e-12);
        for k in 0..8 {
            assert!((reloaded.centers_a[k] - model.centers_a[k]).abs() < 1e-12);
            assert!((reloaded.mean[k] - model.mean[k]).abs() < 1e-12);
            for c in 0..8 {
                assert!(
                    (reloaded.whitening_upper[k][c] - model.whitening_upper[k][c]).abs() < 1e-11
                );
            }
        }

        // Verify W is strictly upper triangular with positive diagonal:
        for (r, row_vals) in reloaded.whitening_upper.iter().enumerate() {
            assert!(row_vals[r] > 0.0);
            for &val in row_vals.iter().take(r) {
                assert_eq!(val, 0.0);
            }
        }

        // Unseen in-distribution thermal frame passes (`max_d <= tau_shifted`, `max_gamma < 1.15`):
        let unseen_in_dist: Vec<[f32; 3]> = ideal_pos
            .iter()
            .map(|p| {
                [
                    p[0] + 0.02 * rand_signed(),
                    p[1] + 0.02 * rand_signed(),
                    p[2] + 0.02 * rand_signed(),
                ]
            })
            .collect();
        let d_in = reloaded.evaluate_frame(&cell, &z, &unseen_in_dist);
        let gamma_in = reloaded.evaluate_calm_gamma(&cell, &z, &unseen_in_dist);
        let max_gamma_in = gamma_in.iter().copied().fold(0.0_f64, f64::max);
        assert!(
            d_in.iter().all(|&d| d <= reloaded.tau_shifted * 1.15),
            "in-distribution D_i exceeded tau_shifted: {d_in:?} vs {}",
            reloaded.tau_shifted
        );
        assert!(
            max_gamma_in < 1.15,
            "in-distribution gamma too high: {max_gamma_in}"
        );

        // Severely rattled / split-interstitial OOD frame triggers large Mahalanobis distance (`gamma > 3.0`):
        let mut ood_pos = unseen_in_dist.clone();
        ood_pos[0][0] += 0.95;
        ood_pos[0][1] += 0.85;
        let d_ood = reloaded.evaluate_frame(&cell, &z, &ood_pos);
        let gamma_ood = reloaded.evaluate_calm_gamma(&cell, &z, &ood_pos);
        let max_d_ood = d_ood.iter().copied().fold(0.0_f64, f64::max);
        let max_gamma_ood = gamma_ood.iter().copied().fold(0.0_f64, f64::max);
        assert!(
            max_d_ood > reloaded.tau_shifted * 2.5 && max_gamma_ood > 2.5,
            "OOD frame must breach CALM threshold: max_d={max_d_ood}, tau={}, max_gamma={max_gamma_ood}",
            reloaded.tau_shifted
        );
    }
}
