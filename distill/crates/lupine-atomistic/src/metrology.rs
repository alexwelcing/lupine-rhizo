//! 2-, 3-, and 4-atom triclinic minimum-image (`MIC`) geometric metrology (pair distance with
//! integer Bravais lattice shift, bond angle, IUPAC torsion/dihedral angle) and total/partial
//! radial distribution function $g_{\alpha\beta}(r)$ with running coordination number.

use crate::cell::PeriodicCell;
use crate::elements::cordero_covalent_radius_a;
use crate::qualifier::DEFAULT_MIN_PAIR_DISTANCE_A;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::f64::consts::PI;

/// ZBL core-overlap Cordero covalent-radius compression ratio matching `calm::cordero_zbl_contact_ood_proxy`.
const ZBL_COVALENT_FLOOR_RATIO: f64 = 0.72;

/// 2-atom minimum-image distance measurement and integer Bravais image shift.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PairMeasurement {
    pub i: usize,
    pub j: usize,
    /// Minimum-image Euclidean distance $\|\Delta\mathbf{r}_{\mathrm{MIC}}\|_2$ in Å.
    pub distance_a: f64,
    /// Minimum-image vector $(\mathbf{r}_j + \mathbf{m}\mathbf{H}) - \mathbf{r}_i$ in Å.
    pub mic_delta: [f64; 3],
    /// Integer lattice translation $\mathbf{m} = [m_a, m_b, m_c]$ applied to atom `j`.
    pub image_shift: [i32; 3],
}

/// 3-atom minimum-image bond angle measurement $\angle(a - b - c)$ centered at `vertex_b`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct AngleMeasurement {
    pub a: usize,
    pub vertex_b: usize,
    pub c: usize,
    /// Interior bond angle in degrees (`0.0..=180.0`).
    pub angle_deg: f64,
    /// Minimum-image arm length $\|(\mathbf{r}_a - \mathbf{r}_b)_{\mathrm{MIC}}\|_2$ in Å.
    pub arm_ba_a: f64,
    /// Minimum-image arm length $\|(\mathbf{r}_c - \mathbf{r}_b)_{\mathrm{MIC}}\|_2$ in Å.
    pub arm_bc_a: f64,
}

/// 4-atom minimum-image IUPAC torsion / dihedral measurement $\phi(a - b - c - d)$.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct DihedralMeasurement {
    pub a: usize,
    pub b: usize,
    pub c: usize,
    pub d: usize,
    /// Signed IUPAC torsion angle in degrees (`-180.0..=180.0`; `0°` = *cis*, `±180°` = *trans*,
    /// positive = clockwise rotation of `c -> d` relative to `b -> a` sighting along `b -> c`).
    pub dihedral_deg: f64,
}

/// Total and partial radial distribution function $g(r)$ & $g_{\alpha\beta}(r)$ with running
/// coordination number $\mathrm{CN}(r)$.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RdfCurve {
    /// Bin centers $r_b = (b + 0.5)\Delta r$ in Å (`len == n_bins`).
    pub r_centers_a: Vec<f64>,
    /// Total normalized radial distribution function $g(r)$ (`len == n_bins`).
    pub g_total: Vec<f64>,
    /// Cumulative average coordination number $\mathrm{CN}(r)$ up to each bin's upper edge.
    pub running_cn: Vec<f64>,
    /// Species-resolved partial RDFs `(z_alpha, z_beta, g_alpha_beta)` sorted by `z_alpha <= z_beta`.
    pub partials: Vec<(u8, u8, Vec<f64>)>,
    /// Radius (Å) of the first prominent coordination shell peak in `g_total` (`0.0` if empty).
    pub first_peak_r_a: f64,
    /// Species-aware ZBL core-overlap floor distance (Å) for the present atomic species.
    pub zbl_floor_a: f64,
}

#[inline]
fn dot3(u: [f64; 3], v: [f64; 3]) -> f64 {
    u[0] * v[0] + u[1] * v[1] + u[2] * v[2]
}

#[inline]
fn cross3(u: [f64; 3], v: [f64; 3]) -> [f64; 3] {
    [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ]
}

#[inline]
fn norm3(u: [f64; 3]) -> f64 {
    dot3(u, u).sqrt()
}

#[inline]
fn pos_f64(p: [f32; 3]) -> [f64; 3] {
    [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])]
}

/// Compute exact triclinic minimum-image displacement `b - a` and integer Bravais image shift `[m0, m1, m2]`.
fn mic_delta_and_image_shift(
    cell: &PeriodicCell,
    a: [f64; 3],
    b: [f64; 3],
) -> ([f64; 3], [i32; 3]) {
    let raw = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    if !raw.iter().all(|v| v.is_finite()) || cell.pbc_mask == 0 {
        return (raw, [0, 0, 0]);
    }
    let Some(ref inv) = cell.h_inv else {
        return (raw, [0, 0, 0]);
    };

    if cell.is_orthorhombic() {
        let mut d = raw;
        let mut shift = [0_i32; 3];
        for ((axis, dk), sk) in (0..3).zip(d.iter_mut()).zip(shift.iter_mut()) {
            if cell.pbc[axis] {
                let l = cell.h[axis * 4];
                let m = -(*dk / l).round() as i64;
                *dk += (m as f64) * l;
                *sk = m.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
            }
        }
        return (d, shift);
    }

    let s_raw = [
        raw[0] * inv[0] + raw[1] * inv[3] + raw[2] * inv[6],
        raw[0] * inv[1] + raw[1] * inv[4] + raw[2] * inv[7],
        raw[0] * inv[2] + raw[1] * inv[5] + raw[2] * inv[8],
    ];
    let m_init = [
        if cell.pbc[0] {
            -(s_raw[0].round() as i64)
        } else {
            0
        },
        if cell.pbc[1] {
            -(s_raw[1].round() as i64)
        } else {
            0
        },
        if cell.pbc[2] {
            -(s_raw[2].round() as i64)
        } else {
            0
        },
    ];

    let va = [cell.h[0], cell.h[1], cell.h[2]];
    let vb = [cell.h[3], cell.h[4], cell.h[5]];
    let vc = [cell.h[6], cell.h[7], cell.h[8]];

    let m0f = m_init[0] as f64;
    let m1f = m_init[1] as f64;
    let m2f = m_init[2] as f64;
    let r_base = [
        raw[0] + m0f * va[0] + m1f * vb[0] + m2f * vc[0],
        raw[1] + m0f * va[1] + m1f * vb[1] + m2f * vc[1],
        raw[2] + m0f * va[2] + m1f * vb[2] + m2f * vc[2],
    ];

    // Match `PeriodicCell` lattice-projection search radius (`1..=3`) for unreduced/skewed cells.
    let vecs = [va, vb, vc];
    let lens2 = [dot3(va, va), dot3(vb, vb), dot3(vc, vc)];
    let mut max_proj_ratio = 0.0_f64;
    for (p, &vp) in vecs.iter().enumerate() {
        for (q, (&vq, &lq2)) in vecs.iter().zip(lens2.iter()).enumerate() {
            if p != q && lq2 > 1e-12 {
                let ratio = dot3(vp, vq).abs() / lq2;
                if ratio > max_proj_ratio {
                    max_proj_ratio = ratio;
                }
            }
        }
    }
    let rad = if max_proj_ratio > 1.02 {
        (max_proj_ratio.ceil() as i32).clamp(2, 3)
    } else {
        1
    };

    let range0 = if cell.pbc[0] { -rad..=rad } else { 0..=0 };
    let range1 = if cell.pbc[1] { -rad..=rad } else { 0..=0 };
    let range2 = if cell.pbc[2] { -rad..=rad } else { 0..=0 };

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

    let shift = [
        (m_init[0] + best_dm[0]).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
        (m_init[1] + best_dm[1]).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
        (m_init[2] + best_dm[2]).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
    ];
    (best_v, shift)
}

/// Measure the exact 27-image triclinic MIC distance, displacement vector, and Bravais image shift
/// between two explicit `f32` atomic coordinates tagged with indices `i` and `j`.
#[inline]
pub fn measure_pair_coords(
    cell: &PeriodicCell,
    pos_i: [f32; 3],
    pos_j: [f32; 3],
    i: usize,
    j: usize,
) -> PairMeasurement {
    let (mic_delta, image_shift) = mic_delta_and_image_shift(cell, pos_f64(pos_i), pos_f64(pos_j));
    let distance_a = norm3(mic_delta);
    PairMeasurement {
        i,
        j,
        distance_a: if distance_a.is_finite() {
            distance_a
        } else {
            0.0
        },
        mic_delta,
        image_shift,
    }
}

/// Measure the exact 27-image triclinic MIC pair geometry between atoms `i` and `j`.
///
/// Returns `None` if `i >= positions.len()` or `j >= positions.len()`.
pub fn measure_pair(
    cell: &PeriodicCell,
    positions: &[[f32; 3]],
    i: usize,
    j: usize,
) -> Option<PairMeasurement> {
    let &pi = positions.get(i)?;
    let &pj = positions.get(j)?;
    Some(measure_pair_coords(cell, pi, pj, i, j))
}

/// Evaluate the minimum-image interatomic distance time series $r_{ij}(t)$ (in Å) across a sequence
/// of `(cell, positions)` trajectory frames. Frames where `i` or `j` is out of bounds yield `0.0`.
pub fn measure_pair_trajectory(
    frames: &[(&PeriodicCell, &[[f32; 3]])],
    i: usize,
    j: usize,
) -> Vec<f64> {
    frames
        .iter()
        .map(|&(cell, positions)| measure_pair(cell, positions, i, j).map_or(0.0, |m| m.distance_a))
        .collect()
}

/// Measure the interior minimum-image bond angle $\angle(a - b - c)$ in degrees (`0.0..=180.0`)
/// with vertex at `vertex_b`.
///
/// Returns `None` if any atom index is out of bounds.
pub fn measure_angle(
    cell: &PeriodicCell,
    positions: &[[f32; 3]],
    a: usize,
    vertex_b: usize,
    c: usize,
) -> Option<AngleMeasurement> {
    let &pa = positions.get(a)?;
    let &pb = positions.get(vertex_b)?;
    let &pc = positions.get(c)?;

    let u_ba = cell.mic_delta(pb, pa);
    let u_bc = cell.mic_delta(pb, pc);
    let arm_ba_a = norm3(u_ba);
    let arm_bc_a = norm3(u_bc);

    let angle_deg =
        if arm_ba_a > 1e-12 && arm_bc_a > 1e-12 && arm_ba_a.is_finite() && arm_bc_a.is_finite() {
            let sin_part = norm3(cross3(u_ba, u_bc));
            let cos_part = dot3(u_ba, u_bc);
            sin_part.atan2(cos_part).to_degrees().clamp(0.0, 180.0)
        } else {
            0.0
        };

    Some(AngleMeasurement {
        a,
        vertex_b,
        c,
        angle_deg,
        arm_ba_a: if arm_ba_a.is_finite() { arm_ba_a } else { 0.0 },
        arm_bc_a: if arm_bc_a.is_finite() { arm_bc_a } else { 0.0 },
    })
}

/// Measure the signed IUPAC torsion / dihedral angle $\phi(a - b - c - d)$ in degrees
/// (`-180.0..=180.0`) across minimum-image sequential bond vectors `a -> b`, `b -> c`, and `c -> d`.
///
/// - `0.0°` = *synperiplanar* (`cis`)
/// - `180.0°` = *antiperiplanar* (`trans`)
/// - `+60.0°` / `-60.0°` = `+gauche` / `-gauche` (positive clockwise rotation of `c -> d` relative
///   to `b -> a` when sighting down `b -> c`).
///
/// Returns `None` if any atom index is out of bounds.
pub fn measure_dihedral(
    cell: &PeriodicCell,
    positions: &[[f32; 3]],
    a: usize,
    b: usize,
    c: usize,
    d: usize,
) -> Option<DihedralMeasurement> {
    let &pa = positions.get(a)?;
    let &pb = positions.get(b)?;
    let &pc = positions.get(c)?;
    let &pd = positions.get(d)?;

    let b1 = cell.mic_delta(pa, pb);
    let b2 = cell.mic_delta(pb, pc);
    let b3 = cell.mic_delta(pc, pd);

    let len_b2 = norm3(b2);
    if !len_b2.is_finite() || len_b2 <= 1e-12 {
        return Some(DihedralMeasurement {
            a,
            b,
            c,
            d,
            dihedral_deg: 0.0,
        });
    }

    let n1 = cross3(b1, b2);
    let n2 = cross3(b2, b3);
    let len_n1 = norm3(n1);
    let len_n2 = norm3(n2);
    if !len_n1.is_finite() || !len_n2.is_finite() || len_n1 <= 1e-12 || len_n2 <= 1e-12 {
        return Some(DihedralMeasurement {
            a,
            b,
            c,
            d,
            dihedral_deg: 0.0,
        });
    }

    let b2_hat = [b2[0] / len_b2, b2[1] / len_b2, b2[2] / len_b2];
    let x = dot3(n1, n2);
    let y = dot3(cross3(n1, n2), b2_hat);
    let mut deg = y.atan2(x).to_degrees();
    if !deg.is_finite() {
        deg = 0.0;
    } else if (deg + 180.0).abs() <= 1e-12 {
        deg = 180.0;
    } else if deg.abs() <= 1e-12 {
        deg = 0.0;
    } else {
        deg = deg.clamp(-180.0, 180.0);
    }

    Some(DihedralMeasurement {
        a,
        b,
        c,
        d,
        dihedral_deg: deg,
    })
}

fn compute_species_zbl_floor_a(species_counts: &BTreeMap<u8, usize>, has_pbc: bool) -> f64 {
    if species_counts.is_empty() {
        return DEFAULT_MIN_PAIR_DISTANCE_A;
    }
    let entries: Vec<(u8, usize)> = species_counts.iter().map(|(&z, &cnt)| (z, cnt)).collect();
    let mut best_floor = f64::INFINITY;
    for (idx_a, &(za, cnt_a)) in entries.iter().enumerate() {
        let ra = f64::from(cordero_covalent_radius_a(za));
        if cnt_a >= 2 || has_pbc {
            best_floor = best_floor.min(ZBL_COVALENT_FLOOR_RATIO * (2.0 * ra));
        }
        for &(zb, _) in entries.iter().skip(idx_a + 1) {
            let rb = f64::from(cordero_covalent_radius_a(zb));
            best_floor = best_floor.min(ZBL_COVALENT_FLOOR_RATIO * (ra + rb));
        }
    }
    if best_floor.is_finite() {
        best_floor
    } else {
        let (z0, _) = entries[0];
        ZBL_COVALENT_FLOOR_RATIO * (2.0 * f64::from(cordero_covalent_radius_a(z0)))
    }
}

fn local_cluster_sphere_volume_a3(positions: &[[f32; 3]]) -> f64 {
    let mut cx = 0.0_f64;
    let mut cy = 0.0_f64;
    let mut cz = 0.0_f64;
    let mut count = 0_usize;
    for &p in positions {
        let q = pos_f64(p);
        if q.iter().all(|v| v.is_finite()) {
            cx += q[0];
            cy += q[1];
            cz += q[2];
            count += 1;
        }
    }
    if count == 0 {
        return (4.0 / 3.0) * PI * 1.5_f64.powi(3);
    }
    let inv_n = 1.0 / (count as f64);
    let centroid = [cx * inv_n, cy * inv_n, cz * inv_n];
    let mut max_r2 = 0.0_f64;
    for &p in positions {
        let q = pos_f64(p);
        if q.iter().all(|v| v.is_finite()) {
            let d = [q[0] - centroid[0], q[1] - centroid[1], q[2] - centroid[2]];
            let r2 = dot3(d, d);
            if r2 > max_r2 {
                max_r2 = r2;
            }
        }
    }
    // Pad outer atomic radius by `1.0 Å` skin so surface shell volume encloses the finite cluster.
    let r_eff = (max_r2.sqrt() + 1.0).max(1.5);
    (4.0 / 3.0) * PI * r_eff * r_eff * r_eff
}

/// Compute the total radial distribution function $g(r)$, cumulative running coordination number
/// $\mathrm{CN}(r)$, and all unique species-pair partial RDFs $g_{\alpha\beta}(r)$ (`z_alpha <= z_beta`).
///
/// - Uses exact spherical-shell periodic number-density normalization
///   $\rho \, \frac{4\pi}{3}(r_{\mathrm{hi}}^3 - r_{\mathrm{lo}}^3)$ ($\approx 4\pi r^2 \Delta r \rho$)
///   when `cell.has_active_pbc()` is active, or a local enclosing-sphere density fallback for
///   open clusters.
/// - Automatically enumerates multi-image periodic shells on small crystallographic unit cells
///   (`perp_widths_a < 2 * r_max_a` and `N <= 256`) and uses `O(N)` linked-cell spatial hashing on
///   large supercells.
pub fn compute_rdf(
    cell: &PeriodicCell,
    atomic_numbers: &[u8],
    positions: &[[f32; 3]],
    r_max_a: f64,
    n_bins: usize,
) -> RdfCurve {
    let n = positions.len();
    let mut species_counts: BTreeMap<u8, usize> = BTreeMap::new();
    for (idx, _) in positions.iter().enumerate() {
        let z = atomic_numbers.get(idx).copied().unwrap_or(0);
        *species_counts.entry(z).or_insert(0) += 1;
    }
    if n == 0 && !atomic_numbers.is_empty() {
        for &z in atomic_numbers {
            *species_counts.entry(z).or_insert(0) += 1;
        }
    }
    let zbl_floor_a = compute_species_zbl_floor_a(&species_counts, cell.has_active_pbc());

    if n_bins == 0 || !r_max_a.is_finite() || r_max_a <= 0.0 {
        return RdfCurve {
            r_centers_a: Vec::new(),
            g_total: Vec::new(),
            running_cn: Vec::new(),
            partials: Vec::new(),
            first_peak_r_a: 0.0,
            zbl_floor_a,
        };
    }

    let dr = r_max_a / (n_bins as f64);
    let r_centers_a: Vec<f64> = (0..n_bins).map(|b| (b as f64 + 0.5) * dr).collect();

    let species_list: Vec<(u8, usize)> = species_counts.iter().map(|(&z, &c)| (z, c)).collect();
    let mut pair_key_to_slot: BTreeMap<(u8, u8), usize> = BTreeMap::new();
    let mut pair_meta: Vec<(u8, u8, usize, usize)> = Vec::new();
    for (ia, &(za, ca)) in species_list.iter().enumerate() {
        for &(zb, cb) in species_list.iter().skip(ia) {
            let slot = pair_meta.len();
            pair_key_to_slot.insert((za, zb), slot);
            pair_meta.push((za, zb, ca, cb));
        }
    }

    if n == 0 || (n == 1 && !cell.has_active_pbc()) {
        let partials = pair_meta
            .into_iter()
            .map(|(za, zb, _, _)| (za, zb, vec![0.0; n_bins]))
            .collect();
        return RdfCurve {
            r_centers_a,
            g_total: vec![0.0; n_bins],
            running_cn: vec![0.0; n_bins],
            partials,
            first_peak_r_a: 0.0,
            zbl_floor_a,
        };
    }

    let z_vec: Vec<u8> = (0..n)
        .map(|idx| atomic_numbers.get(idx).copied().unwrap_or(0))
        .collect();

    let mut total_directed_counts = vec![0.0_f64; n_bins];
    let mut partial_directed_counts = vec![vec![0.0_f64; n_bins]; pair_meta.len()];

    let mut record_unordered_pair = |za: u8, zb: u8, dist: f64| {
        if !dist.is_finite() || dist <= 1e-12 || dist >= r_max_a {
            return;
        }
        let bin = ((dist / dr).floor() as usize).min(n_bins - 1);
        // Each unordered pair `{i, j}` contributes 2 directed observations (`i -> j` and `j -> i`).
        total_directed_counts[bin] += 2.0;
        let (lo_z, hi_z) = if za <= zb { (za, zb) } else { (zb, za) };
        if let Some(&slot) = pair_key_to_slot.get(&(lo_z, hi_z)) {
            if lo_z == hi_z {
                partial_directed_counts[slot][bin] += 2.0;
            } else {
                partial_directed_counts[slot][bin] += 1.0;
            }
        }
    };

    let small_periodic_multi_image = cell.has_active_pbc()
        && n <= 256
        && (0..3).any(|axis| cell.pbc[axis] && cell.perp_widths_a[axis] < 2.0 * r_max_a);

    if small_periodic_multi_image {
        let va = [cell.h[0], cell.h[1], cell.h[2]];
        let vb = [cell.h[3], cell.h[4], cell.h[5]];
        let vc = [cell.h[6], cell.h[7], cell.h[8]];
        let m_rad = |axis: usize| -> i32 {
            if cell.pbc[axis] && cell.perp_widths_a[axis] > 1e-6 {
                ((r_max_a / cell.perp_widths_a[axis] + 0.5001).floor() as i32).clamp(1, 6)
            } else {
                0
            }
        };
        let m0 = m_rad(0);
        let m1 = m_rad(1);
        let m2 = m_rad(2);
        let r2_max = r_max_a * r_max_a;
        let pts64: Vec<[f64; 3]> = positions.iter().copied().map(pos_f64).collect();

        for (i, &pi) in pts64.iter().enumerate() {
            if !pi.iter().all(|v| v.is_finite()) {
                continue;
            }
            // Self-images (`j == i`, `m > (0,0,0)` lexicographically so each unordered image pair is counted once):
            for i0 in -m0..=m0 {
                for i1 in -m1..=m1 {
                    for i2 in -m2..=m2 {
                        if (i0, i1, i2) <= (0, 0, 0) {
                            continue;
                        }
                        let f0 = f64::from(i0);
                        let f1 = f64::from(i1);
                        let f2 = f64::from(i2);
                        let v = [
                            f0 * va[0] + f1 * vb[0] + f2 * vc[0],
                            f0 * va[1] + f1 * vb[1] + f2 * vc[1],
                            f0 * va[2] + f1 * vb[2] + f2 * vc[2],
                        ];
                        let d2 = dot3(v, v);
                        if d2 < r2_max {
                            record_unordered_pair(z_vec[i], z_vec[i], d2.sqrt());
                        }
                    }
                }
            }
            // Distinct atom pairs `i < j` wrapped into fractional `[-0.5, 0.5]^3` before sweeping `-m..=m`:
            for (j, &pj) in pts64.iter().enumerate().skip(i + 1) {
                if !pj.iter().all(|v| v.is_finite()) {
                    continue;
                }
                let raw = [pj[0] - pi[0], pj[1] - pi[1], pj[2] - pi[2]];
                let r_base = if let Some(ref inv) = cell.h_inv {
                    let s_raw = [
                        raw[0] * inv[0] + raw[1] * inv[3] + raw[2] * inv[6],
                        raw[0] * inv[1] + raw[1] * inv[4] + raw[2] * inv[7],
                        raw[0] * inv[2] + raw[1] * inv[5] + raw[2] * inv[8],
                    ];
                    let m0i = if cell.pbc[0] { -s_raw[0].round() } else { 0.0 };
                    let m1i = if cell.pbc[1] { -s_raw[1].round() } else { 0.0 };
                    let m2i = if cell.pbc[2] { -s_raw[2].round() } else { 0.0 };
                    [
                        raw[0] + m0i * va[0] + m1i * vb[0] + m2i * vc[0],
                        raw[1] + m0i * va[1] + m1i * vb[1] + m2i * vc[1],
                        raw[2] + m0i * va[2] + m1i * vb[2] + m2i * vc[2],
                    ]
                } else {
                    raw
                };
                for i0 in -m0..=m0 {
                    let f0 = f64::from(i0);
                    let b0 = [
                        r_base[0] + f0 * va[0],
                        r_base[1] + f0 * va[1],
                        r_base[2] + f0 * va[2],
                    ];
                    for i1 in -m1..=m1 {
                        let f1 = f64::from(i1);
                        let b1 = [b0[0] + f1 * vb[0], b0[1] + f1 * vb[1], b0[2] + f1 * vb[2]];
                        for i2 in -m2..=m2 {
                            let f2 = f64::from(i2);
                            let v = [b1[0] + f2 * vc[0], b1[1] + f2 * vc[1], b1[2] + f2 * vc[2]];
                            let d2 = dot3(v, v);
                            if d2 < r2_max {
                                record_unordered_pair(z_vec[i], z_vec[j], d2.sqrt());
                            }
                        }
                    }
                }
            }
        }
    } else {
        cell.for_each_pair_within_cutoff(positions, r_max_a, |i, j, dist, _mic, _crossed| {
            record_unordered_pair(z_vec[i], z_vec[j], dist);
        });
    }

    let volume_norm = if cell.has_active_pbc() && cell.volume_a3 > 1e-6 {
        cell.volume_a3
    } else {
        local_cluster_sphere_volume_a3(positions)
    };
    let n_f64 = n as f64;
    let rho_total = n_f64 / volume_norm;

    let shell_volumes: Vec<f64> = (0..n_bins)
        .map(|b| {
            let r_lo = (b as f64) * dr;
            let r_hi = ((b + 1) as f64) * dr;
            (4.0 / 3.0) * PI * (r_hi * r_hi * r_hi - r_lo * r_lo * r_lo)
        })
        .collect();

    let mut g_total = Vec::with_capacity(n_bins);
    let mut running_cn = Vec::with_capacity(n_bins);
    let mut cum_directed = 0.0_f64;
    for (&cnt, &v_shell) in total_directed_counts.iter().zip(shell_volumes.iter()) {
        cum_directed += cnt;
        running_cn.push(cum_directed / n_f64);
        let denom = n_f64 * rho_total * v_shell;
        g_total.push(if denom > 1e-18 { cnt / denom } else { 0.0 });
    }

    let partials: Vec<(u8, u8, Vec<f64>)> = pair_meta
        .into_iter()
        .zip(partial_directed_counts)
        .map(|((za, zb, ca, cb), counts)| {
            let pair_factor = (ca as f64) * (cb as f64) / volume_norm;
            let curve: Vec<f64> = counts
                .iter()
                .zip(shell_volumes.iter())
                .map(|(&cnt, &v_shell)| {
                    let denom = pair_factor * v_shell;
                    if denom > 1e-18 {
                        cnt / denom
                    } else {
                        0.0
                    }
                })
                .collect();
            (za, zb, curve)
        })
        .collect();

    // Locate the first prominent coordination peak (`first_peak_r_a`) rather than naive global max
    // so open tetrahedral structures (e.g. Diamond Si where 2nd shell has 12 neighbors vs 4 in 1st)
    // still report the true 1st coordination shell peak!
    let g_max = g_total.iter().copied().fold(0.0_f64, f64::max);
    let first_peak_r_a = if g_max <= 0.0 {
        0.0
    } else {
        let prominence_floor = (0.15 * g_max).min(g_max);
        let mut found_idx = None;
        for (b, &gb) in g_total.iter().enumerate() {
            if gb < prominence_floor {
                continue;
            }
            let prev_ok = b == 0 || gb >= g_total[b - 1];
            let next_ok = b + 1 == n_bins || gb > g_total[b + 1];
            if prev_ok && next_ok {
                found_idx = Some(b);
                break;
            }
        }
        let peak_bin = found_idx.unwrap_or_else(|| {
            g_total
                .iter()
                .enumerate()
                .max_by(|(_, a), (_, b)| a.total_cmp(b))
                .map_or(0, |(idx, _)| idx)
        });
        r_centers_a[peak_bin]
    };

    RdfCurve {
        r_centers_a,
        g_total,
        running_cn,
        partials,
        first_peak_r_a,
        zbl_floor_a,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skewed_triclinic_pair_angle_and_iupac_dihedral_metrology() {
        // 45°-sheared triclinic cell (`a = [10, 0, 0]`, `b = [10, 10, 0]`, `c = [5, 4, 10]`):
        let cell = PeriodicCell::from_row_major_f32(
            &[10.0, 0.0, 0.0, 10.0, 10.0, 0.0, 5.0, 4.0, 10.0],
            0b111,
        );
        assert!(cell.is_skewed);

        // Place atom 0 near origin `[0.5, 0.5, 0.5]`, and atom 1 shifted by `[1.2, -0.4, 0.3]`
        // PLUS wrapped across `+1 * a - 1 * b + 1 * c` (so MIC image shift must recover `[-1, +1, -1]`!):
        let p0 = [0.5_f64, 0.5, 0.5];
        let true_delta = [1.2_f64, -0.4, 0.3];
        let wrap_m = [1_i32, -1, 1];
        let p1 = [
            p0[0]
                + true_delta[0]
                + f64::from(wrap_m[0]) * cell.h[0]
                + f64::from(wrap_m[1]) * cell.h[3]
                + f64::from(wrap_m[2]) * cell.h[6],
            p0[1]
                + true_delta[1]
                + f64::from(wrap_m[0]) * cell.h[1]
                + f64::from(wrap_m[1]) * cell.h[4]
                + f64::from(wrap_m[2]) * cell.h[7],
            p0[2]
                + true_delta[2]
                + f64::from(wrap_m[0]) * cell.h[2]
                + f64::from(wrap_m[1]) * cell.h[5]
                + f64::from(wrap_m[2]) * cell.h[8],
        ];
        // Atom 2 forms an exact 90° bond angle at vertex atom 0 (`u_02 = [0.4, 1.2, 0.0]`, orthogonal to `[1.2, -0.4, 0.3]`!),
        // wrapped across `-1 * a`:
        let u02 = [0.4_f64, 1.2, 0.0];
        let p2 = [
            p0[0] + u02[0] - cell.h[0],
            p0[1] + u02[1] - cell.h[1],
            p0[2] + u02[2] - cell.h[2],
        ];

        let pos = [
            [p0[0] as f32, p0[1] as f32, p0[2] as f32],
            [p1[0] as f32, p1[1] as f32, p1[2] as f32],
            [p2[0] as f32, p2[1] as f32, p2[2] as f32],
        ];

        let pm = measure_pair(&cell, &pos, 0, 1).expect("pair measurement");
        let expected_d = (1.2_f64 * 1.2 + 0.4 * 0.4 + 0.3 * 0.3).sqrt();
        assert!((pm.distance_a - expected_d).abs() < 1e-5);
        assert_eq!(pm.image_shift, [-1, 1, -1]);
        for (&got, &exp) in pm.mic_delta.iter().zip(true_delta.iter()) {
            assert!((got - exp).abs() < 1e-5);
        }

        let am = measure_angle(&cell, &pos, 1, 0, 2).expect("angle measurement");
        assert!((am.angle_deg - 90.0).abs() < 1e-4, "got {}", am.angle_deg);
        assert!((am.arm_ba_a - expected_d).abs() < 1e-5);
        assert!((am.arm_bc_a - (0.4_f64 * 0.4 + 1.2 * 1.2).sqrt()).abs() < 1e-5);

        // Trajectory helper across 2 frames:
        let mut pos_f2 = pos;
        pos_f2[2] = [
            (p0[0] + 2.0 * u02[0] - cell.h[0]) as f32,
            (p0[1] + 2.0 * u02[1] - cell.h[1]) as f32,
            (p0[2] + 2.0 * u02[2] - cell.h[2]) as f32,
        ];
        let series = measure_pair_trajectory(&[(&cell, &pos[..]), (&cell, &pos_f2[..])], 0, 2);
        assert_eq!(series.len(), 2);
        assert!((series[1] - 2.0 * series[0]).abs() < 1e-4);

        // IUPAC 4-atom dihedral tests across periodic boundary (`cis = 0°`, `trans = 180°`, `+60°`, `-90°`, chain reversal):
        // B = [0.2, 0.2, 0.2], C = [0.2, 0.2, 1.7] (`B -> C` along `+z`), A = [0.2, 1.4, 0.2] (`B -> A` along `+y`),
        // wrapped across `+c` and `+a` boundaries:
        let b_pt = [0.2_f32, 0.2, 0.2];
        let c_pt = [0.2_f32, 0.2, 1.7];
        let a_wrapped = [
            0.2 + cell.h[0] as f32,
            1.4 + cell.h[1] as f32,
            0.2 + cell.h[2] as f32,
        ];
        // +60° clockwise viewing down B -> C (+z): rotate `(0, +1.2, 0)` by `+60°` -> `(-1.2 * sin60, +1.2 * cos60, 0)`
        let phi_target = 60.0_f32.to_radians();
        let d_gauche_wrapped = [
            c_pt[0] - 1.2 * phi_target.sin() - cell.h[6] as f32,
            c_pt[1] + 1.2 * phi_target.cos() - cell.h[7] as f32,
            c_pt[2] - cell.h[8] as f32,
        ];
        let d_cis = [c_pt[0], c_pt[1] + 1.2, c_pt[2]];
        let d_trans = [c_pt[0], c_pt[1] - 1.2, c_pt[2]];
        let d_minus90 = [c_pt[0] + 1.2, c_pt[1], c_pt[2]];

        let dih_pts = [
            a_wrapped,
            b_pt,
            c_pt,
            d_gauche_wrapped,
            d_cis,
            d_trans,
            d_minus90,
        ];
        let g60 = measure_dihedral(&cell, &dih_pts, 0, 1, 2, 3).expect("+60 gauche");
        let g60_rev = measure_dihedral(&cell, &dih_pts, 3, 2, 1, 0).expect("reversed +60");
        let cis = measure_dihedral(&cell, &dih_pts, 0, 1, 2, 4).expect("cis");
        let trans = measure_dihedral(&cell, &dih_pts, 0, 1, 2, 5).expect("trans");
        let m90 = measure_dihedral(&cell, &dih_pts, 0, 1, 2, 6).expect("-90");

        assert!(
            (g60.dihedral_deg - 60.0).abs() < 1e-3,
            "got {}",
            g60.dihedral_deg
        );
        assert!((g60_rev.dihedral_deg - 60.0).abs() < 1e-3);
        assert!(cis.dihedral_deg.abs() < 1e-4);
        assert!((trans.dihedral_deg - 180.0).abs() < 1e-4);
        assert!((m90.dihedral_deg - (-90.0)).abs() < 1e-4);
    }

    #[test]
    fn rdf_fcc_cu_shell_peaks_exact_coordination_12_and_sic_partial_sum_rule() {
        // 3x3x3 FCC Cu supercell (`N = 108`, `a = 3.615 A`, `L = 10.845 A`):
        let a = 3.615_f32;
        let l = 3.0 * a;
        let cell =
            PeriodicCell::from_row_major_f32(&[l, 0.0, 0.0, 0.0, l, 0.0, 0.0, 0.0, l], 0b111);
        let basis = [
            [0.0_f32, 0.0, 0.0],
            [0.0, 0.5, 0.5],
            [0.5, 0.0, 0.5],
            [0.5, 0.5, 0.0],
        ];
        let mut pos = Vec::with_capacity(108);
        for ix in 0..3 {
            for iy in 0..3 {
                for iz in 0..3 {
                    for b in &basis {
                        pos.push([
                            (ix as f32 + b[0]) * a,
                            (iy as f32 + b[1]) * a,
                            (iz as f32 + b[2]) * a,
                        ]);
                    }
                }
            }
        }
        let z = vec![29_u8; pos.len()];

        let rdf = compute_rdf(&cell, &z, &pos, 5.2, 104); // dr = 0.05 A
                                                          // 1NN Cu-Cu distance = `3.615 / sqrt(2) = 2.5562 A`:
        assert!(
            (rdf.first_peak_r_a - 2.556).abs() < 0.05,
            "unexpected first peak {}",
            rdf.first_peak_r_a
        );
        // ZBL floor for Cu (`r_cov = 1.32 A`): `0.72 * 2.64 = 1.9008 A`
        assert!((rdf.zbl_floor_a - 1.9008).abs() < 1e-3);

        // Between 1st shell (2.556 A) and 2nd shell (3.615 A), e.g. at `r ≈ 3.0 A` (bin 60):
        // cumulative coordination number MUST equal 12.0!
        let bin_3a = rdf
            .r_centers_a
            .iter()
            .position(|&r| r > 3.0)
            .expect("bin > 3.0 A");
        assert!(
            (rdf.running_cn[bin_3a] - 12.0).abs() < 1e-9,
            "expected CN=12.0 after 1st FCC shell, got {}",
            rdf.running_cn[bin_3a]
        );
        // Between 2nd shell (3.615 A, +6 = 18) and 3rd shell (4.427 A), e.g. at `r ≈ 4.0 A`:
        let bin_4a = rdf
            .r_centers_a
            .iter()
            .position(|&r| r > 4.0)
            .expect("bin > 4.0 A");
        assert!(
            (rdf.running_cn[bin_4a] - 18.0).abs() < 1e-9,
            "expected CN=18.0 after 2nd FCC shell, got {}",
            rdf.running_cn[bin_4a]
        );
        // Between 3rd shell (4.427 A, +24 = 42) and 4th shell (5.112 A), e.g. at `r ≈ 4.8 A`:
        let bin_48a = rdf
            .r_centers_a
            .iter()
            .position(|&r| r > 4.8)
            .expect("bin > 4.8 A");
        assert!(
            (rdf.running_cn[bin_48a] - 42.0).abs() < 1e-9,
            "expected CN=42.0 after 3rd FCC shell, got {}",
            rdf.running_cn[bin_48a]
        );

        // 2. Binary 3C-SiC 8-atom zincblende cell (`a = 4.360 A`, 1NN Si-C = `1.888 A`, 2NN Si-Si/C-C = `3.083 A`):
        // Exercises BOTH multi-image small-cell periodic expansion AND Faber-Ziman partial sum rule!
        let a_sic = 4.360_f32;
        let sic_cell = PeriodicCell::from_row_major_f32(
            &[a_sic, 0.0, 0.0, 0.0, a_sic, 0.0, 0.0, 0.0, a_sic],
            0b111,
        );
        let diamond_basis = [
            [0.0_f32, 0.0, 0.0],
            [0.0, 0.5, 0.5],
            [0.5, 0.0, 0.5],
            [0.5, 0.5, 0.0],
            [0.25, 0.25, 0.25],
            [0.25, 0.75, 0.75],
            [0.75, 0.25, 0.75],
            [0.75, 0.75, 0.25],
        ];
        let sic_pos: Vec<[f32; 3]> = diamond_basis
            .iter()
            .map(|f| [f[0] * a_sic, f[1] * a_sic, f[2] * a_sic])
            .collect();
        let sic_z = [14_u8, 14, 14, 14, 6, 6, 6, 6];
        let sic_rdf = compute_rdf(&sic_cell, &sic_z, &sic_pos, 4.0, 80);

        // Even though 2nd shell has 12 neighbors vs 4 in 1st shell, `first_peak_r_a` must find the 1st shell at 1.888 A!
        assert!(
            (sic_rdf.first_peak_r_a - 1.888).abs() < 0.06,
            "3C-SiC first peak must be 1.888 A, got {}",
            sic_rdf.first_peak_r_a
        );
        assert_eq!(sic_rdf.partials.len(), 3); // (6,6), (6,14), (14,14)
        assert_eq!(sic_rdf.partials[0].0, 6);
        assert_eq!(sic_rdf.partials[0].1, 6);
        assert_eq!(sic_rdf.partials[1].0, 6);
        assert_eq!(sic_rdf.partials[1].1, 14);
        assert_eq!(sic_rdf.partials[2].0, 14);
        assert_eq!(sic_rdf.partials[2].1, 14);

        // Verify exact Faber-Ziman partial sum rule (`c_C = 0.5`, `c_Si = 0.5`):
        // `g_total == 0.25 * g_CC + 0.50 * g_CSi + 0.25 * g_SiSi` across all bins!
        for (bin, &gt) in sic_rdf.g_total.iter().enumerate() {
            let reconstructed = 0.25 * sic_rdf.partials[0].2[bin]
                + 0.50 * sic_rdf.partials[1].2[bin]
                + 0.25 * sic_rdf.partials[2].2[bin];
            assert!((gt - reconstructed).abs() < 1e-10);
        }

        // 3. Non-periodic cluster fallback (`pbc_mask = 0`): CH4 molecule (`C` at origin, 4 `H` at 1.09 A):
        let t = 1.09_f32 / 3.0_f32.sqrt();
        let ch4_pos = [
            [0.0_f32, 0.0, 0.0],
            [t, t, t],
            [t, -t, -t],
            [-t, t, -t],
            [-t, -t, t],
        ];
        let ch4_z = [6_u8, 1, 1, 1, 1];
        let open_cell = PeriodicCell::inferred_open_bounding_box(&ch4_pos, 3.0);
        let ch4_rdf = compute_rdf(&open_cell, &ch4_z, &ch4_pos, 3.0, 60);
        assert!((ch4_rdf.first_peak_r_a - 1.09).abs() < 0.06);
        assert!(ch4_rdf.g_total.iter().all(|v| v.is_finite() && *v >= 0.0));
        // Total directed pairs in 5-atom cluster = `5 * 4 = 20` -> final `running_cn == 20 / 5 = 4.0`!
        assert!((*ch4_rdf.running_cn.last().expect("last cn") - 4.0).abs() < 1e-9);

        // 4. Unwrapped small-cell periodic coordinates (`atom 4` shifted by `+3 * a_sic` and
        //    boundary-straddling `-0.20 A` vs `4.31 A` pair at `r_max_a = 4.30 A`):
        let mut sic_unwrapped = sic_pos.clone();
        sic_unwrapped[4][0] += 3.0 * a_sic;
        sic_unwrapped[6][1] -= 2.0 * a_sic;
        let sic_unwrapped_rdf = compute_rdf(&sic_cell, &sic_z, &sic_unwrapped, 4.0, 80);
        for (&g_orig, &g_unw) in sic_rdf.g_total.iter().zip(sic_unwrapped_rdf.g_total.iter()) {
            assert!(
                (g_orig - g_unw).abs() < 1e-9,
                "unwrapped 3C-SiC RDF diverged from wrapped RDF"
            );
        }

        let straddle_pos = [[-0.20_f32, 0.0, 0.0], [4.31, 0.0, 0.0]];
        let straddle_rdf = compute_rdf(&sic_cell, &[14, 6], &straddle_pos, 4.30, 86);
        // Must count BOTH `+0.15 A` AND `-4.21 A` (`|d| = 4.21 A < 4.30 A`) periodic images -> `running_cn == 2.0`!
        assert!(
            (*straddle_rdf.running_cn.last().expect("straddle cn") - 2.0).abs() < 1e-9,
            "expected both 0.15 A and 4.21 A periodic images, got CN={}",
            straddle_rdf.running_cn.last().copied().unwrap_or(0.0)
        );
    }
}
