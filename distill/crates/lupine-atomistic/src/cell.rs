//! Exact triclinic [`PeriodicCell`] minimum-image geometry and `O(N)` perpendicular-slab
//! linked-cell spatial hash for closest-pair, species-aware Cordero ratios, coordination counts,
//! and PBC-crossing covalent bond perception.

use crate::elements::cordero_covalent_radius_a;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Covalent bond perception tolerance multiplier over `(r_cov(Z_i) + r_cov(Z_j))`.
pub const BOND_COVALENT_TOLERANCE: f64 = 1.18;

/// Cosine threshold $|\cos\theta| > 0.47$ corresponding to inter-axis lattice angles
/// `< 61.97°` or `> 118.03°` (`~62°` / `~118°`).
pub const SKEWED_COSINE_THRESHOLD: f64 = 0.47;

/// Exact 3D periodic or open triclinic simulation cell (`H = [a; b; c]` row-major).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PeriodicCell {
    /// Row-major `3×3` lattice matrix `[ax, ay, az, bx, by, bz, cx, cy, cz]` in Å.
    pub h: [f64; 9],
    /// Row-major inverse matrix `H^-1` (`s = r * H^-1`), `None` if singular/degenerate.
    pub h_inv: Option<[f64; 9]>,
    /// Per-axis periodicity flags `[pbc_a, pbc_b, pbc_c]`.
    pub pbc: [bool; 3],
    /// Bitmask representation (`bit 0 = a`, `bit 1 = b`, `bit 2 = c`).
    pub pbc_mask: u16,
    /// Cell volume $|\det(\mathbf{H})|$ in $\text{Å}^3$.
    pub volume_a3: f64,
    /// Exact perpendicular slab widths $d_\alpha = 1 / \|(\mathbf{H}^{-1})_{\text{col }\alpha}\|_2$ in Å.
    pub perp_widths_a: [f64; 3],
    /// `true` when any inter-vector cosine satisfies $|\cos\theta| > 0.47$ (`< 62°` or `> 118°`).
    pub is_skewed: bool,
    is_orthorhombic: bool,
    image_search_radius: i32,
}

/// Output of a single `O(N)` neighbor and covalent bond analysis pass.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NeighborBondAnalysis {
    /// Global closest interatomic pair `(i, j, r_min_a, mic_vec_ij)` with `i < j`.
    pub closest_pair: Option<(usize, usize, f64, [f64; 3])>,
    /// Per-atom minimum ratio $\min_{j \ne i} d_{ij} / (r_{\mathrm{cov}}(Z_i) + r_{\mathrm{cov}}(Z_j))$.
    pub per_atom_min_ratio: Vec<f64>,
    /// Per-atom first-shell coordination count (`d <= 1.18 * (r_cov_i + r_cov_j)`).
    pub per_atom_coord_count: Vec<u16>,
    /// Perceived covalent bonds `(i, j, crosses_pbc_boundary)` sorted by `(i, j)` (`i < j`).
    pub perceived_bonds: Vec<(usize, usize, bool)>,
}

#[inline]
fn dot3(u: [f64; 3], v: [f64; 3]) -> f64 {
    u[0] * v[0] + u[1] * v[1] + u[2] * v[2]
}

#[inline]
fn norm3(u: [f64; 3]) -> f64 {
    dot3(u, u).sqrt()
}

impl PeriodicCell {
    /// Construct a [`PeriodicCell`] from a row-major `f64` lattice matrix `[a; b; c]` and `pbc_mask`.
    pub fn from_row_major_f64(cell: &[f64; 9], pbc_mask: u16) -> Self {
        let mask = pbc_mask & 0b111;
        let pbc = [(mask & 1) != 0, (mask & 2) != 0, (mask & 4) != 0];
        let h = *cell;

        let a = [h[0], h[1], h[2]];
        let b = [h[3], h[4], h[5]];
        let c = [h[6], h[7], h[8]];

        let c00 = b[1] * c[2] - b[2] * c[1];
        let c01 = -(b[0] * c[2] - b[2] * c[0]);
        let c02 = b[0] * c[1] - b[1] * c[0];

        let c10 = -(a[1] * c[2] - a[2] * c[1]);
        let c11 = a[0] * c[2] - a[2] * c[0];
        let c12 = -(a[0] * c[1] - a[1] * c[0]);

        let c20 = a[1] * b[2] - a[2] * b[1];
        let c21 = -(a[0] * b[2] - a[2] * b[0]);
        let c22 = a[0] * b[1] - a[1] * b[0];

        let det = a[0] * c00 + a[1] * c01 + a[2] * c02;
        let all_finite = h.iter().all(|v| v.is_finite()) && det.is_finite();
        let volume_a3 = if all_finite { det.abs() } else { 0.0 };

        let (h_inv, perp_widths_a) = if all_finite && volume_a3 > 1e-9 {
            let inv_det = 1.0 / det;
            let inv = [
                c00 * inv_det,
                c10 * inv_det,
                c20 * inv_det,
                c01 * inv_det,
                c11 * inv_det,
                c21 * inv_det,
                c02 * inv_det,
                c12 * inv_det,
                c22 * inv_det,
            ];
            let g0 = norm3([inv[0], inv[3], inv[6]]);
            let g1 = norm3([inv[1], inv[4], inv[7]]);
            let g2 = norm3([inv[2], inv[5], inv[8]]);
            let widths = [
                if g0 > 1e-15 { 1.0 / g0 } else { 0.0 },
                if g1 > 1e-15 { 1.0 / g1 } else { 0.0 },
                if g2 > 1e-15 { 1.0 / g2 } else { 0.0 },
            ];
            (Some(inv), widths)
        } else {
            (None, [0.0; 3])
        };

        let la = norm3(a);
        let lb = norm3(b);
        let lc = norm3(c);
        let cos_ab = if la > 1e-12 && lb > 1e-12 {
            (dot3(a, b) / (la * lb)).abs()
        } else {
            0.0
        };
        let cos_ac = if la > 1e-12 && lc > 1e-12 {
            (dot3(a, c) / (la * lc)).abs()
        } else {
            0.0
        };
        let cos_bc = if lb > 1e-12 && lc > 1e-12 {
            (dot3(b, c) / (lb * lc)).abs()
        } else {
            0.0
        };
        let is_skewed = cos_ab > SKEWED_COSINE_THRESHOLD
            || cos_ac > SKEWED_COSINE_THRESHOLD
            || cos_bc > SKEWED_COSINE_THRESHOLD;

        let off_diag = h[1].abs() + h[2].abs() + h[3].abs() + h[5].abs() + h[6].abs() + h[7].abs();
        let is_orthorhombic =
            h_inv.is_some() && h[0] > 1e-6 && h[4] > 1e-6 && h[8] > 1e-6 && off_diag <= 1e-12;

        // Determine lattice-image search radius along periodic axes (`1` for standard/45°-tilted cells,
        // automatically expanding up to `3` if an unreduced cell projects > 1x onto another axis).
        let mut max_proj_ratio = 0.0_f64;
        let vecs = [a, b, c];
        let lens2 = [la * la, lb * lb, lc * lc];
        for p in 0..3 {
            for q in 0..3 {
                if p != q && lens2[q] > 1e-12 {
                    let ratio = dot3(vecs[p], vecs[q]).abs() / lens2[q];
                    if ratio > max_proj_ratio {
                        max_proj_ratio = ratio;
                    }
                }
            }
        }
        let image_search_radius = if is_orthorhombic {
            0
        } else if max_proj_ratio > 1.02 {
            (max_proj_ratio.ceil() as i32).clamp(2, 3)
        } else {
            1
        };

        Self {
            h,
            h_inv,
            pbc,
            pbc_mask: mask,
            volume_a3,
            perp_widths_a,
            is_skewed,
            is_orthorhombic,
            image_search_radius,
        }
    }

    /// Construct a [`PeriodicCell`] from a row-major `f32` lattice matrix `[a; b; c]` and `pbc_mask`.
    pub fn from_row_major_f32(cell: &[f32; 9], pbc_mask: u16) -> Self {
        let mut h64 = [0.0_f64; 9];
        for (dst, &src) in h64.iter_mut().zip(cell.iter()) {
            *dst = f64::from(src);
        }
        Self::from_row_major_f64(&h64, pbc_mask)
    }

    /// Unwrap LAMMPS triclinic bounding-box bounds (`xlo_bound xhi_bound xy`, `ylo_bound yhi_bound xz`,
    /// `zlo_bound zhi_bound yz`) into an exact [`PeriodicCell`] and Cartesian box origin `[xlo, ylo, zlo]`.
    #[allow(clippy::too_many_arguments)]
    pub fn lammps_box_bounds_with_origin(
        xlo_b: f64,
        xhi_b: f64,
        xy: f64,
        ylo_b: f64,
        yhi_b: f64,
        xz: f64,
        zlo_b: f64,
        zhi_b: f64,
        yz: f64,
        pbc_mask: u16,
    ) -> (Self, [f64; 3]) {
        let xlo = xlo_b - 0.0_f64.min(xy).min(xz).min(xy + xz);
        let xhi = xhi_b - 0.0_f64.max(xy).max(xz).max(xy + xz);
        let ylo = ylo_b - 0.0_f64.min(yz);
        let yhi = yhi_b - 0.0_f64.max(yz);
        let zlo = zlo_b;
        let zhi = zhi_b;

        let lx = (xhi - xlo).max(0.0);
        let ly = (yhi - ylo).max(0.0);
        let lz = (zhi - zlo).max(0.0);
        let h = [lx, 0.0, 0.0, xy, ly, 0.0, xz, yz, lz];
        (Self::from_row_major_f64(&h, pbc_mask), [xlo, ylo, zlo])
    }

    /// Construct a [`PeriodicCell`] from LAMMPS triclinic bounding-box bounds (`ITEM: BOX BOUNDS xy xz yz`).
    #[allow(clippy::too_many_arguments)]
    pub fn from_lammps_box_bounds(
        xlo_b: f64,
        xhi_b: f64,
        xy: f64,
        ylo_b: f64,
        yhi_b: f64,
        xz: f64,
        zlo_b: f64,
        zhi_b: f64,
        yz: f64,
        pbc_mask: u16,
    ) -> Self {
        Self::lammps_box_bounds_with_origin(
            xlo_b, xhi_b, xy, ylo_b, yhi_b, xz, zlo_b, zhi_b, yz, pbc_mask,
        )
        .0
    }

    /// Infer an open (`pbc_mask = 0`) orthorhombic bounding box padded around `positions`.
    pub fn inferred_open_bounding_box(positions: &[[f32; 3]], padding_a: f32) -> Self {
        let pad = f64::from(padding_a).max(1.0);
        if positions.is_empty() {
            let side = (2.0 * pad).max(8.0);
            return Self::from_row_major_f64(&[side, 0.0, 0.0, 0.0, side, 0.0, 0.0, 0.0, side], 0);
        }
        let mut min_c = [f64::INFINITY; 3];
        let mut max_c = [f64::NEG_INFINITY; 3];
        let mut any_finite = false;
        for pos in positions {
            let p = [f64::from(pos[0]), f64::from(pos[1]), f64::from(pos[2])];
            if p.iter().all(|v| v.is_finite()) {
                any_finite = true;
                for k in 0..3 {
                    min_c[k] = min_c[k].min(p[k]);
                    max_c[k] = max_c[k].max(p[k]);
                }
            }
        }
        if !any_finite {
            let side = (2.0 * pad).max(8.0);
            return Self::from_row_major_f64(&[side, 0.0, 0.0, 0.0, side, 0.0, 0.0, 0.0, side], 0);
        }
        let lx = ((max_c[0] - min_c[0]) + 2.0 * pad).max(6.0);
        let ly = ((max_c[1] - min_c[1]) + 2.0 * pad).max(6.0);
        let lz = ((max_c[2] - min_c[2]) + 2.0 * pad).max(6.0);
        Self::from_row_major_f64(&[lx, 0.0, 0.0, 0.0, ly, 0.0, 0.0, 0.0, lz], 0)
    }

    /// Convert `self.h` to a row-major `[f32; 9]` array.
    #[inline]
    pub fn to_row_major_f32(&self) -> [f32; 9] {
        let mut out = [0.0_f32; 9];
        for (dst, &src) in out.iter_mut().zip(self.h.iter()) {
            *dst = src as f32;
        }
        out
    }

    /// Whether at least one periodic boundary axis is active and `H` is invertible.
    #[inline]
    pub fn has_active_pbc(&self) -> bool {
        self.pbc_mask != 0 && self.h_inv.is_some()
    }

    /// Whether `H` is diagonal with positive axis lengths.
    #[inline]
    pub fn is_orthorhombic(&self) -> bool {
        self.is_orthorhombic
    }

    /// Shortest non-zero periodic lattice translation $\|\mathbf{m}\mathbf{H}\|_2$ across enabled PBC axes
    /// (used for 1-atom primitive periodic cells; returns `9.99` when open).
    pub fn shortest_lattice_translation_a(&self) -> f64 {
        if !self.has_active_pbc() {
            return 9.99;
        }
        let a = [self.h[0], self.h[1], self.h[2]];
        let b = [self.h[3], self.h[4], self.h[5]];
        let c = [self.h[6], self.h[7], self.h[8]];
        let r0 = if self.pbc[0] { -1..=1 } else { 0..=0 };
        let r1 = if self.pbc[1] { -1..=1 } else { 0..=0 };
        let r2 = if self.pbc[2] { -1..=1 } else { 0..=0 };
        let mut best_d2 = f64::INFINITY;
        for i in r0 {
            for j in r1.clone() {
                for k in r2.clone() {
                    if i == 0 && j == 0 && k == 0 {
                        continue;
                    }
                    let fi = f64::from(i);
                    let fj = f64::from(j);
                    let fk = f64::from(k);
                    let v = [
                        fi * a[0] + fj * b[0] + fk * c[0],
                        fi * a[1] + fj * b[1] + fk * c[1],
                        fi * a[2] + fj * b[2] + fk * c[2],
                    ];
                    let d2 = dot3(v, v);
                    if d2 > 1e-12 && d2 < best_d2 {
                        best_d2 = d2;
                    }
                }
            }
        }
        if best_d2.is_finite() {
            best_d2.sqrt()
        } else {
            9.99
        }
    }

    /// Exact minimum-image displacement vector `b - a` in `f64` along with a flag indicating
    /// whether a non-zero periodic lattice image shift was applied (`crosses_pbc_boundary`).
    #[inline]
    pub fn mic_delta_f64_with_pbc(&self, a: [f64; 3], b: [f64; 3]) -> ([f64; 3], bool) {
        let raw = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        if self.pbc_mask == 0 {
            return (raw, false);
        }
        let Some(ref inv) = self.h_inv else {
            return (raw, false);
        };

        if self.is_orthorhombic {
            let mut d = raw;
            let mut crossed = false;
            for (k, dk) in d.iter_mut().enumerate() {
                if self.pbc[k] {
                    let l = self.h[k * 4];
                    let shift = -(*dk / l).round() as i64;
                    if shift != 0 {
                        *dk += (shift as f64) * l;
                        crossed = true;
                    }
                }
            }
            return (d, crossed);
        }

        let s_raw = [
            raw[0] * inv[0] + raw[1] * inv[3] + raw[2] * inv[6],
            raw[0] * inv[1] + raw[1] * inv[4] + raw[2] * inv[7],
            raw[0] * inv[2] + raw[1] * inv[5] + raw[2] * inv[8],
        ];
        let m_init = [
            if self.pbc[0] {
                -(s_raw[0].round() as i64)
            } else {
                0
            },
            if self.pbc[1] {
                -(s_raw[1].round() as i64)
            } else {
                0
            },
            if self.pbc[2] {
                -(s_raw[2].round() as i64)
            } else {
                0
            },
        ];

        let va = [self.h[0], self.h[1], self.h[2]];
        let vb = [self.h[3], self.h[4], self.h[5]];
        let vc = [self.h[6], self.h[7], self.h[8]];

        let m0f = m_init[0] as f64;
        let m1f = m_init[1] as f64;
        let m2f = m_init[2] as f64;
        let r_base = [
            raw[0] + m0f * va[0] + m1f * vb[0] + m2f * vc[0],
            raw[1] + m0f * va[1] + m1f * vb[1] + m2f * vc[1],
            raw[2] + m0f * va[2] + m1f * vb[2] + m2f * vc[2],
        ];

        let rad = self.image_search_radius;
        let range0 = if self.pbc[0] { -rad..=rad } else { 0..=0 };
        let range1 = if self.pbc[1] { -rad..=rad } else { 0..=0 };
        let range2 = if self.pbc[2] { -rad..=rad } else { 0..=0 };

        let mut best_v = r_base;
        let mut best_d2 = dot3(r_base, r_base);
        let mut best_dm = [0_i64; 3];

        for d0 in range0 {
            let f0 = f64::from(d0);
            let r0x = r_base[0] + f0 * va[0];
            let r0y = r_base[1] + f0 * va[1];
            let r0z = r_base[2] + f0 * va[2];
            for d1 in range1.clone() {
                let f1 = f64::from(d1);
                let r1x = r0x + f1 * vb[0];
                let r1y = r0y + f1 * vb[1];
                let r1z = r0z + f1 * vb[2];
                for d2 in range2.clone() {
                    if d0 == 0 && d1 == 0 && d2 == 0 {
                        continue;
                    }
                    let f2 = f64::from(d2);
                    let cand = [r1x + f2 * vc[0], r1y + f2 * vc[1], r1z + f2 * vc[2]];
                    let d2_len = dot3(cand, cand);
                    if d2_len + 1e-15 < best_d2 {
                        best_d2 = d2_len;
                        best_v = cand;
                        best_dm = [i64::from(d0), i64::from(d1), i64::from(d2)];
                    }
                }
            }
        }

        let total_m = [
            m_init[0] + best_dm[0],
            m_init[1] + best_dm[1],
            m_init[2] + best_dm[2],
        ];
        let crossed = total_m[0] != 0 || total_m[1] != 0 || total_m[2] != 0;
        (best_v, crossed)
    }

    /// Exact minimum-image displacement vector `b - a` in `f64` for `f32` atomic coordinates.
    ///
    /// Wraps `b - a` into fractional `[-0.5, 0.5)^3` on enabled periodic axes and searches
    /// periodic image shifts on tilted/skewed triclinic cells (`< 60°` or `> 120°`) so the
    /// mathematically shortest periodic vector is always returned.
    #[inline]
    pub fn mic_delta(&self, a: [f32; 3], b: [f32; 3]) -> [f64; 3] {
        self.mic_delta_f64_with_pbc(
            [f64::from(a[0]), f64::from(a[1]), f64::from(a[2])],
            [f64::from(b[0]), f64::from(b[1]), f64::from(b[2])],
        )
        .0
    }

    /// Exact minimum-image displacement vector `b - a` for `f64` atomic coordinates.
    #[inline]
    pub fn mic_delta_f64(&self, a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
        self.mic_delta_f64_with_pbc(a, b).0
    }

    /// Visit every unordered pair `(i, j)` (`i < j`) within `cutoff_a` in `O(N)` expected time
    /// using perpendicular-slab fractional binning (or direct MIC pair scan when `N <= 96` or
    /// `n_alpha < 3` along a periodic axis).
    ///
    /// Callback arguments: `(i, j, dist_a, mic_vec_ij, crosses_pbc_boundary)`.
    pub fn for_each_pair_within_cutoff<F>(
        &self,
        positions: &[[f32; 3]],
        cutoff_a: f64,
        mut visit: F,
    ) where
        F: FnMut(usize, usize, f64, [f64; 3], bool),
    {
        let n = positions.len();
        if n < 2 || !cutoff_a.is_finite() || cutoff_a <= 0.0 {
            return;
        }
        let r2_cut = cutoff_a * cutoff_a;
        let bin_cutoff = cutoff_a * 1.000_01;

        if let Some(ref inv) = self.h_inv {
            let mut periodic_bins = [1_i32; 3];
            let mut any_periodic_lt_3 = false;
            for (axis, pbin) in periodic_bins.iter_mut().enumerate() {
                if self.pbc[axis] {
                    let nb = (self.perp_widths_a[axis] / bin_cutoff).floor() as i64;
                    let nb_i32 = nb.clamp(1, i64::from(i32::MAX / 4)) as i32;
                    *pbin = nb_i32;
                    if nb_i32 < 3 {
                        any_periodic_lt_3 = true;
                    }
                }
            }

            if n <= 96 || any_periodic_lt_3 {
                for i in 0..n {
                    let pa = [
                        f64::from(positions[i][0]),
                        f64::from(positions[i][1]),
                        f64::from(positions[i][2]),
                    ];
                    for (j, pos_j) in positions.iter().enumerate().skip(i + 1) {
                        let pb = [
                            f64::from(pos_j[0]),
                            f64::from(pos_j[1]),
                            f64::from(pos_j[2]),
                        ];
                        let (mic, crossed) = self.mic_delta_f64_with_pbc(pa, pb);
                        let d2 = dot3(mic, mic);
                        if d2 <= r2_cut {
                            visit(i, j, d2.sqrt(), mic, crossed);
                        }
                    }
                }
                return;
            }

            // O(N) perpendicular-slab fractional linked-cell hash (no 64-bin cap!).
            let mut head: HashMap<(i32, i32, i32), u32> = HashMap::with_capacity(n);
            let mut next = vec![u32::MAX; n];

            for (idx, pos) in positions.iter().enumerate() {
                let r = [f64::from(pos[0]), f64::from(pos[1]), f64::from(pos[2])];
                if !r[0].is_finite() || !r[1].is_finite() || !r[2].is_finite() {
                    continue;
                }
                let s = [
                    r[0] * inv[0] + r[1] * inv[3] + r[2] * inv[6],
                    r[0] * inv[1] + r[1] * inv[4] + r[2] * inv[7],
                    r[0] * inv[2] + r[1] * inv[5] + r[2] * inv[8],
                ];
                let mut key = [0_i32; 3];
                for axis in 0..3 {
                    if self.pbc[axis] {
                        let nb = periodic_bins[axis];
                        let wrapped = s[axis].rem_euclid(1.0);
                        key[axis] = ((wrapped * f64::from(nb)).floor() as i32).clamp(0, nb - 1);
                    } else {
                        // Unbounded perpendicular slab index on open axes (`ds = bin_cutoff / d_alpha`).
                        let width = self.perp_widths_a[axis].max(bin_cutoff);
                        key[axis] = ((s[axis] * width) / bin_cutoff).floor() as i32;
                    }
                }
                let k_tuple = (key[0], key[1], key[2]);
                if let Some(prev) = head.insert(k_tuple, idx as u32) {
                    next[idx] = prev;
                }
            }

            let axis_neighbors = |axis: usize, c: i32| -> [i32; 3] {
                if self.pbc[axis] {
                    let nb = periodic_bins[axis];
                    [
                        (c - 1).rem_euclid(nb),
                        c.rem_euclid(nb),
                        (c + 1).rem_euclid(nb),
                    ]
                } else {
                    [c - 1, c, c + 1]
                }
            };

            for (&key_a, &head_a) in &head {
                let xs = axis_neighbors(0, key_a.0);
                let ys = axis_neighbors(1, key_a.1);
                let zs = axis_neighbors(2, key_a.2);

                for &nx in &xs {
                    for &ny in &ys {
                        for &nz in &zs {
                            let key_b = (nx, ny, nz);
                            if key_b < key_a {
                                continue;
                            }
                            let Some(&head_b) = head.get(&key_b) else {
                                continue;
                            };
                            if key_b == key_a {
                                let mut a = head_a;
                                while a != u32::MAX {
                                    let ia = a as usize;
                                    let pa = [
                                        f64::from(positions[ia][0]),
                                        f64::from(positions[ia][1]),
                                        f64::from(positions[ia][2]),
                                    ];
                                    let mut b = next[ia];
                                    while b != u32::MAX {
                                        let ib = b as usize;
                                        let (lo, hi) = if ia < ib { (ia, ib) } else { (ib, ia) };
                                        let pb = [
                                            f64::from(positions[ib][0]),
                                            f64::from(positions[ib][1]),
                                            f64::from(positions[ib][2]),
                                        ];
                                        let (p_lo, p_hi) =
                                            if ia < ib { (pa, pb) } else { (pb, pa) };
                                        let (mic, crossed) =
                                            self.mic_delta_f64_with_pbc(p_lo, p_hi);
                                        let d2 = dot3(mic, mic);
                                        if d2 <= r2_cut {
                                            visit(lo, hi, d2.sqrt(), mic, crossed);
                                        }
                                        b = next[ib];
                                    }
                                    a = next[ia];
                                }
                            } else {
                                let mut a = head_a;
                                while a != u32::MAX {
                                    let ia = a as usize;
                                    let pa = [
                                        f64::from(positions[ia][0]),
                                        f64::from(positions[ia][1]),
                                        f64::from(positions[ia][2]),
                                    ];
                                    let mut b = head_b;
                                    while b != u32::MAX {
                                        let ib = b as usize;
                                        let (lo, hi, p_lo, p_hi) = if ia < ib {
                                            (
                                                ia,
                                                ib,
                                                pa,
                                                [
                                                    f64::from(positions[ib][0]),
                                                    f64::from(positions[ib][1]),
                                                    f64::from(positions[ib][2]),
                                                ],
                                            )
                                        } else {
                                            (
                                                ib,
                                                ia,
                                                [
                                                    f64::from(positions[ib][0]),
                                                    f64::from(positions[ib][1]),
                                                    f64::from(positions[ib][2]),
                                                ],
                                                pa,
                                            )
                                        };
                                        let (mic, crossed) =
                                            self.mic_delta_f64_with_pbc(p_lo, p_hi);
                                        let d2 = dot3(mic, mic);
                                        if d2 <= r2_cut {
                                            visit(lo, hi, d2.sqrt(), mic, crossed);
                                        }
                                        b = next[ib];
                                    }
                                    a = next[ia];
                                }
                            }
                        }
                    }
                }
            }
            return;
        }

        // Fallback when H is singular (`h_inv == None`, purely open Cartesian coordinates):
        if n <= 96 {
            for i in 0..n {
                let pa = [
                    f64::from(positions[i][0]),
                    f64::from(positions[i][1]),
                    f64::from(positions[i][2]),
                ];
                for (j, pos_j) in positions.iter().enumerate().skip(i + 1) {
                    let mic = [
                        f64::from(pos_j[0]) - pa[0],
                        f64::from(pos_j[1]) - pa[1],
                        f64::from(pos_j[2]) - pa[2],
                    ];
                    let d2 = dot3(mic, mic);
                    if d2 <= r2_cut {
                        visit(i, j, d2.sqrt(), mic, false);
                    }
                }
            }
            return;
        }

        let inv_bin = 1.0 / bin_cutoff;
        let mut head: HashMap<(i32, i32, i32), u32> = HashMap::with_capacity(n);
        let mut next = vec![u32::MAX; n];
        for (idx, pos) in positions.iter().enumerate() {
            let r = [f64::from(pos[0]), f64::from(pos[1]), f64::from(pos[2])];
            if !r[0].is_finite() || !r[1].is_finite() || !r[2].is_finite() {
                continue;
            }
            let key = (
                (r[0] * inv_bin).floor() as i32,
                (r[1] * inv_bin).floor() as i32,
                (r[2] * inv_bin).floor() as i32,
            );
            if let Some(prev) = head.insert(key, idx as u32) {
                next[idx] = prev;
            }
        }
        for (&key_a, &head_a) in &head {
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        let key_b = (key_a.0 + dx, key_a.1 + dy, key_a.2 + dz);
                        if key_b < key_a {
                            continue;
                        }
                        let Some(&head_b) = head.get(&key_b) else {
                            continue;
                        };
                        if key_b == key_a {
                            let mut a = head_a;
                            while a != u32::MAX {
                                let ia = a as usize;
                                let pa = [
                                    f64::from(positions[ia][0]),
                                    f64::from(positions[ia][1]),
                                    f64::from(positions[ia][2]),
                                ];
                                let mut b = next[ia];
                                while b != u32::MAX {
                                    let ib = b as usize;
                                    let (lo, hi) = if ia < ib { (ia, ib) } else { (ib, ia) };
                                    let pb = [
                                        f64::from(positions[ib][0]),
                                        f64::from(positions[ib][1]),
                                        f64::from(positions[ib][2]),
                                    ];
                                    let (p_lo, p_hi) = if ia < ib { (pa, pb) } else { (pb, pa) };
                                    let mic =
                                        [p_hi[0] - p_lo[0], p_hi[1] - p_lo[1], p_hi[2] - p_lo[2]];
                                    let d2 = dot3(mic, mic);
                                    if d2 <= r2_cut {
                                        visit(lo, hi, d2.sqrt(), mic, false);
                                    }
                                    b = next[ib];
                                }
                                a = next[ia];
                            }
                        } else {
                            let mut a = head_a;
                            while a != u32::MAX {
                                let ia = a as usize;
                                let pa = [
                                    f64::from(positions[ia][0]),
                                    f64::from(positions[ia][1]),
                                    f64::from(positions[ia][2]),
                                ];
                                let mut b = head_b;
                                while b != u32::MAX {
                                    let ib = b as usize;
                                    let pb = [
                                        f64::from(positions[ib][0]),
                                        f64::from(positions[ib][1]),
                                        f64::from(positions[ib][2]),
                                    ];
                                    let (lo, hi, p_lo, p_hi) = if ia < ib {
                                        (ia, ib, pa, pb)
                                    } else {
                                        (ib, ia, pb, pa)
                                    };
                                    let mic =
                                        [p_hi[0] - p_lo[0], p_hi[1] - p_lo[1], p_hi[2] - p_lo[2]];
                                    let d2 = dot3(mic, mic);
                                    if d2 <= r2_cut {
                                        visit(lo, hi, d2.sqrt(), mic, false);
                                    }
                                    b = next[ib];
                                }
                                a = next[ia];
                            }
                        }
                    }
                }
            }
        }
    }

    /// Analyze closest pair, per-atom Cordero covalent distance ratios, coordination counts,
    /// and PBC-crossing covalent bonds in a single `O(N)` pass.
    pub fn analyze_neighbors_and_bonds(
        &self,
        atomic_numbers: &[u8],
        positions: &[[f32; 3]],
        cutoff_a: f64,
    ) -> NeighborBondAnalysis {
        let n = atomic_numbers.len().min(positions.len());
        if n == 0 {
            return NeighborBondAnalysis {
                closest_pair: None,
                per_atom_min_ratio: Vec::new(),
                per_atom_coord_count: Vec::new(),
                perceived_bonds: Vec::new(),
            };
        }
        let mut cov_radii = Vec::with_capacity(n);
        let mut max_cov = 0.31_f64;
        for &z in &atomic_numbers[..n] {
            let r = f64::from(cordero_covalent_radius_a(z));
            if r > max_cov {
                max_cov = r;
            }
            cov_radii.push(r);
        }

        if n == 1 {
            let self_dist = self.shortest_lattice_translation_a();
            let ratio = (self_dist / (2.0 * cov_radii[0]).max(0.2)).min(9.99);
            return NeighborBondAnalysis {
                closest_pair: None,
                per_atom_min_ratio: vec![ratio],
                per_atom_coord_count: vec![0],
                perceived_bonds: Vec::new(),
            };
        }

        let eff_cutoff = cutoff_a
            .max(2.0 * max_cov * BOND_COVALENT_TOLERANCE + 0.25)
            .max(3.5);

        let mut closest_pair: Option<(usize, usize, f64, [f64; 3])> = None;
        let mut per_atom_min_ratio = vec![f64::INFINITY; n];
        let mut per_atom_coord_count = vec![0_u16; n];
        let mut perceived_bonds: Vec<(usize, usize, bool)> = Vec::new();

        self.for_each_pair_within_cutoff(
            &positions[..n],
            eff_cutoff,
            |i, j, dist, mic, crossed| {
                let is_closer = match closest_pair {
                    None => true,
                    Some((bi, bj, bd, _)) => {
                        dist + 1e-13 < bd || ((dist - bd).abs() <= 1e-13 && (i, j) < (bi, bj))
                    }
                };
                if is_closer {
                    closest_pair = Some((i, j, dist, mic));
                }

                let cov_sum = (cov_radii[i] + cov_radii[j]).max(0.2);
                let ratio = dist / cov_sum;
                if ratio < per_atom_min_ratio[i] {
                    per_atom_min_ratio[i] = ratio;
                }
                if ratio < per_atom_min_ratio[j] {
                    per_atom_min_ratio[j] = ratio;
                }

                if dist <= BOND_COVALENT_TOLERANCE * cov_sum {
                    per_atom_coord_count[i] = per_atom_coord_count[i].saturating_add(1);
                    per_atom_coord_count[j] = per_atom_coord_count[j].saturating_add(1);
                    perceived_bonds.push((i, j, crossed));
                }
            },
        );

        // Rare dilute-gas fallback: if N > 96 and all pairs were farther than `eff_cutoff`,
        // widen once so `closest_pair` is always populated for `N >= 2`.
        if closest_pair.is_none() {
            let wide_cutoff = self
                .perp_widths_a
                .iter()
                .copied()
                .fold(eff_cutoff * 4.0, f64::max)
                .max(1e6);
            self.for_each_pair_within_cutoff(
                &positions[..n],
                wide_cutoff,
                |i, j, dist, mic, _crossed| {
                    let is_closer = match closest_pair {
                        None => true,
                        Some((bi, bj, bd, _)) => {
                            dist + 1e-13 < bd || ((dist - bd).abs() <= 1e-13 && (i, j) < (bi, bj))
                        }
                    };
                    if is_closer {
                        closest_pair = Some((i, j, dist, mic));
                    }
                    let cov_sum = (cov_radii[i] + cov_radii[j]).max(0.2);
                    let ratio = dist / cov_sum;
                    if ratio < per_atom_min_ratio[i] {
                        per_atom_min_ratio[i] = ratio;
                    }
                    if ratio < per_atom_min_ratio[j] {
                        per_atom_min_ratio[j] = ratio;
                    }
                },
            );
        }

        for r in &mut per_atom_min_ratio {
            if !r.is_finite() {
                *r = 9.99;
            }
        }
        perceived_bonds.sort_unstable_by_key(|&(i, j, _)| (i, j));

        NeighborBondAnalysis {
            closest_pair,
            per_atom_min_ratio,
            per_atom_coord_count,
            perceived_bonds,
        }
    }
}

/// Convenience free-function wrapper around [`PeriodicCell::analyze_neighbors_and_bonds`].
#[inline]
pub fn analyze_neighbors_and_bonds(
    cell: &PeriodicCell,
    atomic_numbers: &[u8],
    positions: &[[f32; 3]],
    cutoff_a: f64,
) -> NeighborBondAnalysis {
    cell.analyze_neighbors_and_bonds(atomic_numbers, positions, cutoff_a)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn brute_force_125_image_mic(cell: &PeriodicCell, a: [f32; 3], b: [f32; 3]) -> (f64, [f64; 3]) {
        let va = [cell.h[0], cell.h[1], cell.h[2]];
        let vb = [cell.h[3], cell.h[4], cell.h[5]];
        let vc = [cell.h[6], cell.h[7], cell.h[8]];
        let raw = [
            f64::from(b[0]) - f64::from(a[0]),
            f64::from(b[1]) - f64::from(a[1]),
            f64::from(b[2]) - f64::from(a[2]),
        ];
        let r0 = if cell.pbc[0] { -2..=2 } else { 0..=0 };
        let r1 = if cell.pbc[1] { -2..=2 } else { 0..=0 };
        let r2 = if cell.pbc[2] { -2..=2 } else { 0..=0 };
        let mut best_d2 = f64::INFINITY;
        let mut best_v = raw;
        for i in r0 {
            for j in r1.clone() {
                for k in r2.clone() {
                    let fi = f64::from(i);
                    let fj = f64::from(j);
                    let fk = f64::from(k);
                    let v = [
                        raw[0] + fi * va[0] + fj * vb[0] + fk * vc[0],
                        raw[1] + fi * va[1] + fj * vb[1] + fk * vc[1],
                        raw[2] + fi * va[2] + fj * vb[2] + fk * vc[2],
                    ];
                    let d2 = dot3(v, v);
                    if d2 < best_d2 {
                        best_d2 = d2;
                        best_v = v;
                    }
                }
            }
        }
        (best_d2.sqrt(), best_v)
    }

    #[test]
    fn acute_45_degree_skewed_triclinic_mic_matches_brute_force_125_image_search() {
        // 45° shear tilt in xy (`a = [10, 0, 0]`, `b = [10, 10, 0]`, cos(theta) = 1/sqrt(2) = 0.7071 > 0.47)
        // plus strong xz/yz triclinic tilt (`c = [6, 5, 9]`).
        let cell = PeriodicCell::from_row_major_f32(
            &[10.0, 0.0, 0.0, 10.0, 10.0, 0.0, 6.0, 5.0, 9.0],
            0b111,
        );
        assert!(cell.is_skewed, "45° shear cell must be flagged as skewed");
        // Exact 3D perpendicular distance between (b, c) faces: |det(H)| / ||b x c||_2 = 900 / sqrt(16300)
        let expected_d0 = 900.0 / 16_300.0_f64.sqrt();
        assert!((cell.perp_widths_a[0] - expected_d0).abs() < 1e-5);

        // Specifically include fractional delta `(0.48, 0.48, 0.0)` where naive `s - s.round()`
        // returns `|(0.48*a + 0.48*b)| = 10.733 A` instead of true `|(-0.52*a + 0.48*b)| = 4.817 A`!
        let p0 = [0.0_f32, 0.0, 0.0];
        let p_trap = [
            (0.48 * 10.0 + 0.48 * 10.0) as f32,
            (0.48 * 10.0) as f32,
            0.0,
        ];
        let (bf_trap_d, _) = brute_force_125_image_mic(&cell, p0, p_trap);
        let mic_trap = cell.mic_delta(p0, p_trap);
        let mic_trap_d = norm3(mic_trap);
        assert!(
            (mic_trap_d - bf_trap_d).abs() < 1e-9,
            "trap pair failed: got {mic_trap_d}, expected {bf_trap_d}"
        );
        // Verify naive fractional rounding would indeed have failed badly here:
        let naive_d = norm3([f64::from(p_trap[0]), f64::from(p_trap[1]), 0.0]);
        assert!(naive_d > bf_trap_d + 5.0);

        // Now build a 140-atom (> 96 atoms so linked-cell spatial hash runs!) skewed crystal/rattle test
        // and verify `analyze_neighbors_and_bonds` `r_min` matches brute-force 125-image search over all pairs!
        let mut positions = Vec::with_capacity(140);
        let mut z = Vec::with_capacity(140);
        let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
        let mut next_u = || -> f64 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            ((seed >> 11) as f64) / ((1_u64 << 53) as f64)
        };

        // Scale cell up to 24 A so `n_alpha >= 3` on all 3 periodic axes (`perp_width_0 = 16.97 A`, `cutoff = 4.5 A` -> `n_0 = 3`).
        let big_skew_cell = PeriodicCell::from_row_major_f32(
            &[24.0, 0.0, 0.0, 24.0, 24.0, 0.0, 12.0, 10.0, 22.0],
            0b111,
        );
        assert!(big_skew_cell.is_skewed);
        assert!(big_skew_cell.perp_widths_a[0] / 4.5 >= 3.0);

        for idx in 0..140 {
            let s0 = next_u();
            let s1 = next_u();
            let s2 = next_u();
            let rx = s0 * big_skew_cell.h[0] + s1 * big_skew_cell.h[3] + s2 * big_skew_cell.h[6];
            let ry = s0 * big_skew_cell.h[1] + s1 * big_skew_cell.h[4] + s2 * big_skew_cell.h[7];
            let rz = s0 * big_skew_cell.h[2] + s1 * big_skew_cell.h[5] + s2 * big_skew_cell.h[8];
            positions.push([rx as f32, ry as f32, rz as f32]);
            z.push(if idx % 2 == 0 { 14 } else { 6 });
        }
        // Inject a deliberate skewed corner-wrap close pair (fractional delta `(0.49, 0.49, 0.0)` -> shifted across `a`):
        positions[0] = [0.2, 0.2, 1.0];
        let s_corner = [0.97_f64, 0.03, 0.0]; // near `+a` image of atom 0 across skewed wall
        positions[139] = [
            (0.2 + s_corner[0] * big_skew_cell.h[0] + s_corner[1] * big_skew_cell.h[3]) as f32,
            (0.2 + s_corner[0] * big_skew_cell.h[1] + s_corner[1] * big_skew_cell.h[4]) as f32,
            1.0,
        ];

        let mut bf_rmin = f64::INFINITY;
        for i in 0..positions.len() {
            for j in (i + 1)..positions.len() {
                let (d, _) = brute_force_125_image_mic(&big_skew_cell, positions[i], positions[j]);
                if d < bf_rmin {
                    bf_rmin = d;
                }
            }
        }

        let analysis = big_skew_cell.analyze_neighbors_and_bonds(&z, &positions, 4.5);
        let (_, _, hash_rmin, _) = analysis.closest_pair.expect("closest pair");
        assert!(
            (hash_rmin - bf_rmin).abs() < 1e-6,
            "spatial hash r_min {hash_rmin} disagreed with brute-force 125-image {bf_rmin}"
        );
    }

    #[test]
    fn lammps_triclinic_box_bounds_unwrapping_and_pbc_bond_flagging() {
        // LAMMPS triclinic box with xy = -3.0, xz = 2.0, yz = -1.5 around true lx=10, ly=12, lz=14
        // and origin (xlo=1.0, ylo=2.0, zlo=-1.0):
        let (lx, ly, lz) = (10.0, 12.0, 14.0);
        let (xlo, ylo, zlo) = (1.0, 2.0, -1.0);
        let (xy, xz, yz) = (-3.0, 2.0, -1.5);
        let xlo_b = xlo + 0.0_f64.min(xy).min(xz).min(xy + xz);
        let xhi_b = (xlo + lx) + 0.0_f64.max(xy).max(xz).max(xy + xz);
        let ylo_b = ylo + 0.0_f64.min(yz);
        let yhi_b = (ylo + ly) + 0.0_f64.max(yz);

        let (cell, origin) = PeriodicCell::lammps_box_bounds_with_origin(
            xlo_b,
            xhi_b,
            xy,
            ylo_b,
            yhi_b,
            xz,
            zlo,
            zlo + lz,
            yz,
            0b111,
        );
        assert!((origin[0] - xlo).abs() < 1e-12);
        assert!((origin[1] - ylo).abs() < 1e-12);
        assert!((origin[2] - zlo).abs() < 1e-12);
        assert!((cell.h[0] - lx).abs() < 1e-12);
        assert!((cell.h[3] - xy).abs() < 1e-12);
        assert!((cell.h[4] - ly).abs() < 1e-12);
        assert!((cell.h[6] - xz).abs() < 1e-12);
        assert!((cell.h[7] - yz).abs() < 1e-12);
        assert!((cell.h[8] - lz).abs() < 1e-12);

        // Two C-C pairs: one interior bond (no PBC crossing), one straddling the x=0/x=10 face (crosses PBC)
        let ortho = PeriodicCell::from_row_major_f32(
            &[10.0, 0.0, 0.0, 0.0, 10.0, 0.0, 0.0, 0.0, 10.0],
            0b111,
        );
        let z = [6_u8, 6, 6, 6];
        let pos = [
            [2.0_f32, 5.0, 5.0],
            [3.54, 5.0, 5.0], // interior 1.54 A
            [0.40, 2.0, 2.0],
            [9.86, 2.0, 2.0], // PBC-wrapping 1.54 A across x wall
        ];
        let res = ortho.analyze_neighbors_and_bonds(&z, &pos, 4.5);
        assert_eq!(res.perceived_bonds.len(), 2);
        assert_eq!(res.perceived_bonds[0], (0, 1, false));
        assert_eq!(res.perceived_bonds[1], (2, 3, true));
    }

    #[test]
    fn spatial_hash_handles_1500_angstrom_supercell_without_64_bin_cap() {
        // 1,500 Å periodic supercell (> 300 bins per axis at cutoff 4.5 Å) with 200 atoms
        let giant = PeriodicCell::from_row_major_f32(
            &[1500.0, 0.0, 0.0, 0.0, 1500.0, 0.0, 0.0, 0.0, 1500.0],
            0b111,
        );
        let mut pos = Vec::with_capacity(200);
        let z = vec![6_u8; 200];
        for k in 0..198 {
            let x = (k as f32) * 7.5 + 3.0;
            pos.push([x, 500.0, 500.0]);
        }
        // Put one covalent C-C dimer straddling the 1,500 Å periodic boundary!
        pos.push([0.50, 120.0, 120.0]);
        pos.push([1498.96, 120.0, 120.0]); // MIC distance = 1.54 Å

        let res = giant.analyze_neighbors_and_bonds(&z, &pos, 4.5);
        let (i, j, r_min, _) = res.closest_pair.expect("closest pair in 1500 A supercell");
        assert_eq!((i, j), (198, 199));
        assert!((r_min - 1.54).abs() < 1e-4);
        assert_eq!(res.perceived_bonds, vec![(198, 199, true)]);
    }
}
