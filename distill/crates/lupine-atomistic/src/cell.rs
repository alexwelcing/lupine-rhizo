//! Triclinic [`PeriodicCell`] minimum-image geometry and `O(N)` perpendicular-slab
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

/// 3D periodic or open triclinic simulation cell (`H = [a; b; c]` row-major).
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

/// Cartesian layers of a restricted triclinic box, in Å. Only the enabled
/// periodic rows participate. An orthogonal change of frame leaves distances
/// unchanged, and each earlier box row lies in every later row's layer plane.
/// Keep the original rows for computing the final Cartesian displacement.
#[derive(Clone, Copy)]
struct BoxLayers {
    rows: [[f64; 3]; 3],
    normals: [[f64; 3]; 3],
    heights: [f64; 3],
    axes: [usize; 3],
    count: usize,
}

impl BoxLayers {
    fn new(cell: &PeriodicCell) -> Result<Self, &'static str> {
        let mut layers = Self {
            rows: [[0.0; 3]; 3],
            normals: [[0.0; 3]; 3],
            heights: [0.0; 3],
            axes: [0, 1, 2],
            count: 0,
        };
        for axis in 0..3 {
            if !cell.pbc[axis] {
                continue;
            }
            let i = layers.count;
            let row = [cell.h[3 * axis], cell.h[3 * axis + 1], cell.h[3 * axis + 2]];
            let mut normal = row;
            for n in &layers.normals[..i] {
                let proj = dot3(normal, *n);
                normal = std::array::from_fn(|j| normal[j] - proj * n[j]);
            }
            let height = norm3(normal);
            if !height.is_finite() || height <= 1e-12 {
                return Err("degenerate periodic box height");
            }
            layers.rows[i] = row;
            layers.normals[i] = normal.map(|v| v / height);
            layers.heights[i] = height;
            layers.axes[i] = axis;
            layers.count += 1;
        }

        // Successively wrapping z,y,x gives a trial image within half the
        // diagonal of the rectangular box in the periodic subspace. A self
        // image is at most one first-row length away. Reject pathological
        // boxes up front instead of truncating a search and reporting a miss.
        let radius = (0.5 * norm3(layers.heights)).max(layers.heights[0]);
        let mut work = 1.0;
        for &height in layers.heights.iter().take(layers.count).skip(1) {
            work *= (2.0 * radius / height).ceil() + 3.0;
        }
        if !work.is_finite() || work > 65_536.0 {
            return Err("unsupported triclinic box, excessive periodic layers");
        }
        Ok(layers)
    }

    #[inline]
    fn center(&self, r: [f64; 3], i: usize) -> f64 {
        -dot3(r, self.normals[i]) / self.heights[i]
    }

    #[inline]
    fn translated(&self, r: [f64; 3], i: usize, m: i64) -> [f64; 3] {
        std::array::from_fn(|j| r[j] + m as f64 * self.rows[i][j])
    }

    fn layer_range(&self, r: [f64; 3], i: usize, radius: f64) -> std::ops::RangeInclusive<i64> {
        if i >= self.count {
            return 0..=0;
        }
        // A nearer image cannot be farther than radius from this plane.
        // Round the plane limits outward to include boundary images.
        let center = self.center(r, i);
        let half = radius / self.heights[i];
        (center - half).floor() as i64..=(center + half).ceil() as i64
    }

    fn nearest(&self, raw: [f64; 3], exclude_origin: bool) -> ([f64; 3], [i64; 3]) {
        let mut best = raw;
        let mut shift = [0; 3];
        if exclude_origin {
            best = self.rows[0];
            shift[self.axes[0]] = 1;
        } else {
            for i in (0..self.count).rev() {
                let m = self.center(best, i).round() as i64;
                best = self.translated(best, i, m);
                shift[self.axes[i]] = m;
            }
        }

        // After successive wrapping, the periodic projection is bounded
        // by half the box diagonal. This bound does not grow with absolute
        // coordinates or separation along the open directions of a slab.
        let radius = if exclude_origin {
            self.heights[0]
        } else {
            0.5 * norm3(self.heights)
        };
        let mut best_sq = dot3(best, best);
        for k in self.layer_range(raw, 2, radius) {
            let c = self.translated(raw, 2, k);
            for j in self.layer_range(c, 1, radius) {
                let bc = self.translated(c, 1, j);
                // For fixed z,y layers only a one-dimensional wrap remains.
                let i = self.center(bc, 0).round() as i64;
                if exclude_origin && [i, j, k] == [0; 3] {
                    continue; // ±first row was already considered
                }
                let candidate = self.translated(bc, 0, i);
                let sq = dot3(candidate, candidate);
                if sq < best_sq {
                    best = candidate;
                    best_sq = sq;
                    for (n, m) in [i, j, k].into_iter().take(self.count).enumerate() {
                        shift[self.axes[n]] = m;
                    }
                }
            }
        }
        (best, shift)
    }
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
            h_inv.is_some() && h[0] > 1e-6 && h[4] > 1e-6 && h[8] > 1e-6 && off_diag == 0.0;

        Self {
            h,
            h_inv,
            pbc,
            pbc_mask: mask,
            volume_a3,
            perp_widths_a,
            is_skewed,
            is_orthorhombic,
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

    /// Shortest non-zero periodic translation in Å for a one-atom cell.
    /// Open boxes retain the legacy 9.99 Å sentinel.
    pub fn shortest_lattice_translation_a(&self) -> f64 {
        if !self.has_active_pbc() {
            return 9.99;
        }
        if self.is_orthorhombic {
            return (0..3)
                .filter(|&i| self.pbc[i])
                .map(|i| self.h[4 * i])
                .fold(f64::INFINITY, f64::min);
        }
        BoxLayers::new(self).map_or(f64::NAN, |layers| norm3(layers.nearest([0.0; 3], true).0))
    }

    /// Shared pair displacement and translation for metrology and simulation.
    pub(crate) fn mic_delta_and_shift(&self, a: [f64; 3], b: [f64; 3]) -> ([f64; 3], [i64; 3]) {
        let mut raw = std::array::from_fn(|k| b[k] - a[k]);
        let mut shift = [0; 3];
        if !self.has_active_pbc() || !raw.iter().all(|x| x.is_finite()) {
            return (raw, shift);
        }
        if self.is_orthorhombic {
            for k in 0..3 {
                if self.pbc[k] {
                    let length = self.h[k * 4];
                    shift[k] = (-raw[k] / length).round() as i64;
                    raw[k] += shift[k] as f64 * length;
                }
            }
            return (raw, shift);
        }
        BoxLayers::new(self).map_or(([f64::NAN; 3], shift), |layers| layers.nearest(raw, false))
    }

    /// Minimum-image displacement and whether a periodic shift was applied.
    #[inline]
    pub fn mic_delta_f64_with_pbc(&self, a: [f64; 3], b: [f64; 3]) -> ([f64; 3], bool) {
        let (delta, shift) = self.mic_delta_and_shift(a, b);
        (delta, shift != [0; 3])
    }

    /// Minimum-image displacement vector `b - a` in `f64` for `f32` atomic coordinates.
    #[inline]
    pub fn mic_delta(&self, a: [f32; 3], b: [f32; 3]) -> [f64; 3] {
        self.mic_delta_f64_with_pbc(
            [f64::from(a[0]), f64::from(a[1]), f64::from(a[2])],
            [f64::from(b[0]), f64::from(b[1]), f64::from(b[2])],
        )
        .0
    }

    /// Minimum-image displacement vector `b - a` for `f64` atomic coordinates.
    #[inline]
    pub fn mic_delta_f64(&self, a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
        self.mic_delta_f64_with_pbc(a, b).0
    }

    /// Visit each pair within the cutoff once with `i < j`.
    pub fn for_each_pair_within_cutoff<F>(&self, positions: &[[f32; 3]], cutoff_a: f64, visit: F)
    where
        F: FnMut(usize, usize, f64, [f64; 3], bool),
    {
        self.visit_pairs(positions, cutoff_a, visit);
    }

    /// Same visitor with FP64 coordinates throughout, including binning and
    /// cutoff comparison. For use on frames accepted by the checked analysis.
    pub fn for_each_pair_within_cutoff_f64<F>(
        &self,
        positions: &[[f64; 3]],
        cutoff_a: f64,
        visit: F,
    ) where
        F: FnMut(usize, usize, f64, [f64; 3], bool),
    {
        self.visit_pairs(positions, cutoff_a, visit);
    }

    /// Perpendicular-slab bins, expected O(N) at fixed density and cutoff.
    fn visit_pairs<T: Copy, F>(&self, positions: &[[T; 3]], cutoff_a: f64, mut visit: F)
    where
        f64: From<T>,
        F: FnMut(usize, usize, f64, [f64; 3], bool),
    {
        let n = positions.len();
        if n < 2 || !cutoff_a.is_finite() || cutoff_a <= 0.0 {
            return;
        }
        let layers = if self.has_active_pbc() && !self.is_orthorhombic {
            let Ok(layers) = BoxLayers::new(self) else {
                return;
            };
            Some(layers)
        } else {
            None
        };
        let r2_cut = cutoff_a * cutoff_a;
        let mut check = |i: usize, j: usize| {
            let (lo, hi) = if i < j { (i, j) } else { (j, i) };
            let a = positions[lo].map(f64::from);
            let b = positions[hi].map(f64::from);
            let (mic, shift) = if let Some(ref layers) = layers {
                layers.nearest(std::array::from_fn(|k| b[k] - a[k]), false)
            } else {
                self.mic_delta_and_shift(a, b)
            };
            let d2 = dot3(mic, mic);
            if d2 <= r2_cut {
                visit(lo, hi, d2.sqrt(), mic, shift != [0; 3]);
            }
        };
        if n <= 96 {
            for i in 0..n {
                for j in i + 1..n {
                    check(i, j);
                }
            }
            return;
        }

        let bin_cutoff = cutoff_a * 1.000_01;
        let mut periodic_bins = [0_i32; 3];
        if self.has_active_pbc() {
            for (axis, count) in periodic_bins.iter_mut().enumerate() {
                if self.pbc[axis] {
                    *count = ((self.perp_widths_a[axis] / bin_cutoff).floor() as i32)
                        .clamp(1, i32::MAX / 4);
                }
            }
        }
        // Insert each atom after visiting earlier atoms in adjacent bins.
        // A cell can have just one or two bins along a thin periodic axis.
        // Visit distinct bins only, with no all-pairs fallback for that axis.
        let mut head = HashMap::<[i32; 3], usize>::with_capacity(n);
        let mut next = vec![usize::MAX; n];
        for (i, pos) in positions.iter().enumerate() {
            let r = pos.map(f64::from);
            if !r.iter().all(|x| x.is_finite()) {
                continue;
            }
            let mut key = [0; 3];
            let mut adjacent = [[0; 3]; 3];
            let mut len = [3; 3];
            for axis in 0..3 {
                let count = periodic_bins[axis];
                let s = if let Some(inv) = &self.h_inv {
                    dot3(r, [inv[axis], inv[3 + axis], inv[6 + axis]])
                } else {
                    r[axis]
                };
                if count == 0 {
                    let width = if self.h_inv.is_some() {
                        self.perp_widths_a[axis]
                    } else {
                        1.0
                    };
                    let c =
                        ((s * width / bin_cutoff).floor() as i32).clamp(i32::MIN + 1, i32::MAX - 1);
                    key[axis] = c;
                    adjacent[axis] = [c - 1, c, c + 1];
                } else {
                    let c = ((s.rem_euclid(1.0) * count as f64).floor() as i32).clamp(0, count - 1);
                    key[axis] = c;
                    adjacent[axis] = [c, (c - 1).rem_euclid(count), (c + 1).rem_euclid(count)];
                    len[axis] = count.min(3) as usize;
                }
            }
            for &x in &adjacent[0][..len[0]] {
                for &y in &adjacent[1][..len[1]] {
                    for &z in &adjacent[2][..len[2]] {
                        if let Some(&first) = head.get(&[x, y, z]) {
                            let mut j = first;
                            while j != usize::MAX {
                                check(j, i);
                                j = next[j];
                            }
                        }
                    }
                }
            }
            if let Some(prev) = head.insert(key, i) {
                next[i] = prev;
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
        self.analyze(atomic_numbers, positions, cutoff_a)
    }

    /// Checked simulation path. Keep FP64 coordinates for pair selection,
    /// distances and contact ratios, even if the trajectory codec uses FP32.
    pub fn analyze_neighbors_and_bonds_f64(
        &self,
        atomic_numbers: &[u8],
        positions: &[[f64; 3]],
        cutoff_a: f64,
    ) -> Result<NeighborBondAnalysis, &'static str> {
        if positions.len() != atomic_numbers.len() || positions.is_empty() {
            return Err("invalid atom count for periodic geometry");
        }
        if !cutoff_a.is_finite()
            || cutoff_a <= 0.0
            || !positions.iter().flatten().all(|x| x.is_finite())
        {
            return Err("invalid coordinates or cutoff for periodic geometry");
        }
        if self.pbc_mask != 0 {
            if self.h_inv.is_none()
                || self
                    .perp_widths_a
                    .iter()
                    .any(|&w| !w.is_finite() || w <= 0.0)
            {
                return Err("singular periodic box");
            }
            if !self.is_orthorhombic {
                BoxLayers::new(self)?;
            }
        }
        let result = self.analyze(atomic_numbers, positions, cutoff_a);
        if positions.len() > 1 && result.closest_pair.is_none() {
            return Err("no finite closest pair in simulation box");
        }
        Ok(result)
    }

    fn analyze<T: Copy>(
        &self,
        atomic_numbers: &[u8],
        positions: &[[T; 3]],
        cutoff_a: f64,
    ) -> NeighborBondAnalysis
    where
        f64: From<T>,
    {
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
            let r = cordero_covalent_radius_a(z) as f64;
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

        self.visit_pairs(&positions[..n], eff_cutoff, |i, j, dist, mic, crossed| {
            let is_closer = match closest_pair {
                None => true,
                Some((bi, bj, bd, _)) => dist < bd || (dist == bd && (i, j) < (bi, bj)),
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
        });

        // Rare dilute-gas fallback: if N > 96 and all pairs were farther than `eff_cutoff`,
        // widen once so `closest_pair` is always populated for `N >= 2`.
        if closest_pair.is_none() {
            let wide_cutoff = self
                .perp_widths_a
                .iter()
                .copied()
                .fold(eff_cutoff * 4.0, f64::max)
                .max(1e6);
            self.visit_pairs(&positions[..n], wide_cutoff, |i, j, dist, mic, _crossed| {
                let is_closer = match closest_pair {
                    None => true,
                    Some((bi, bj, bd, _)) => dist < bd || (dist == bd && (i, j) < (bi, bj)),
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
            });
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

    #[test]
    fn equivalent_sheared_cells_preserve_distance_shift_and_self_image() {
        let origin = [0.; 3];
        for shear in [0., 1., -6., 7., 12.] {
            let cell = PeriodicCell::from_row_major_f64(
                &[16., 0., 0., 16. * shear, 16., 0., 0., 16. * shear, 16.],
                7,
            );
            assert_eq!(
                cell.mic_delta_and_shift(origin, [0., 0., 1.25]),
                ([0., 0., 1.25], [0; 3])
            );
            let m = shear as i64;
            assert_eq!(
                cell.mic_delta_and_shift(origin, [0., 0., 17.25]),
                ([0., 0., 1.25], [-m * m, m, -1])
            );
            assert_eq!(cell.shortest_lattice_translation_a(), 16.);
        }
        let cell = PeriodicCell::from_row_major_f64(&[4., 0., 0., 36., 3., 0., 0., 0., 4.], 7);
        let pair = crate::measure_pair_coords(&cell, [0.; 3], [16., 1.25, 0.], 0, 1);
        assert_eq!(pair.image_shift, [-4, 0, 0]);
        assert_eq!(pair.mic_delta, [0., 1.25, 0.]);
        assert_eq!(cell.shortest_lattice_translation_a(), 3.);
    }

    #[test]
    fn distance_and_cutoff_use_fp64_before_and_after_rotation() {
        let d = 1.44999999;
        assert!((d as f32) as f64 >= 1.45);
        for (c, s) in [(1., 0.), (0.8, 0.6)] {
            let cell = PeriodicCell::from_row_major_f64(
                &[16. * c, 16. * s, 0., -16. * s, 16. * c, 0., 0., 0., 16.],
                7,
            );
            let xyz = [[0.; 3], [d * c, d * s, 0.]];
            let nb = cell
                .analyze_neighbors_and_bonds_f64(&[6, 6], &xyz, 5.)
                .unwrap();
            let closest = nb.closest_pair.unwrap().2;
            assert!(closest < 1.45 && (d - closest).abs() < 1e-14);
            let mut seen = 0;
            cell.for_each_pair_within_cutoff_f64(&xyz, 1.45, |_, _, r, _, _| {
                assert_eq!(r, closest);
                seen += 1;
            });
            assert_eq!(seen, 1);
        }
    }

    #[test]
    fn thin_and_open_axes_visit_every_neighbor_once() {
        let positions: Vec<[f64; 3]> = (0..120)
            .map(|i| {
                [
                    (i * 7 % 17) as f64 * 0.18,
                    (i * 11 % 31) as f64 * 0.22,
                    (i * 3 % 41) as f64 * 0.71,
                ]
            })
            .collect();
        for mask in 0..=7 {
            let cell =
                PeriodicCell::from_row_major_f64(&[3., 0., 0., 1., 5., 0., 0., 0.2, 30.], mask);
            let mut seen = vec![vec![false; positions.len()]; positions.len()];
            cell.for_each_pair_within_cutoff_f64(&positions, 2., |i, j, _, _, _| {
                assert!(i < j && !seen[i][j]);
                seen[i][j] = true;
            });
            for (i, &a) in positions.iter().enumerate() {
                for (j, &b) in positions.iter().enumerate().skip(i + 1) {
                    let (r, shift) = cell.mic_delta_and_shift(a, b);
                    for (periodic, m) in cell.pbc.into_iter().zip(shift) {
                        assert!(periodic || m == 0);
                    }
                    assert_eq!(seen[i][j], dot3(r, r) <= 4.);
                }
            }
        }
    }

    #[test]
    fn coincident_atoms_and_strict_order_survive_pair_selection() {
        let cell = PeriodicCell::from_row_major_f64(&[16., 0., 0., 16., 16., 0., 0., 0., 16.], 7);
        let closest = |p: &[[f64; 3]]| {
            cell.analyze_neighbors_and_bonds_f64(&[6; 3], p, 5.)
                .unwrap()
                .closest_pair
                .unwrap()
        };
        assert_eq!(
            closest(&[[0.; 3], [16., 0., 0.], [0.; 3]]),
            (0, 1, 0., [0.; 3])
        );
        let d = 1.45 - 1e-14;
        assert_eq!(closest(&[[0.; 3], [1.45, 0., 0.], [-d, 0., 0.]]).1, 2);
        assert_eq!(closest(&[[0.; 3], [1.45, 0., 0.], [-1.45, 0., 0.]]).1, 1);
    }

    #[test]
    fn unsupported_inputs_return_errors_in_checked_geometry() {
        for h in [[0.; 9], [10., 0., 0., 1., 1e-6, 0., 0., 0., 10.]] {
            let cell = PeriodicCell::from_row_major_f64(&h, 7);
            assert!(cell
                .analyze_neighbors_and_bonds_f64(&[6, 6], &[[0.; 3]; 2], 5.)
                .is_err());
        }
        let open = PeriodicCell::from_row_major_f64(&[0.; 9], 0);
        assert!(open
            .analyze_neighbors_and_bonds_f64(&[6], &[[f64::NAN; 3]], 5.)
            .is_err());
        assert!(open
            .analyze_neighbors_and_bonds_f64(&[6], &[[0.; 3]], 5.)
            .is_ok());
    }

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
