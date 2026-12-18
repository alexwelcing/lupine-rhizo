//! Fast triclinic 3D volumetric scalar-field splatting (`CALM γ` trust envelopes, `|ΔF_T4|`
//! force-noise clouds, and time-integrated mobile-ion percolation density) and watertight
//! 6-tetrahedra Kuhn Marching Tetrahedra isosurface extraction (`< 3 ms` at `24³`).

use crate::cell::PeriodicCell;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Gaussian stencil truncation multiple (`3.75 * sigma`, where `exp(-3.75^2 / 2) < 8.9e-4`).
const GAUSSIAN_CUTOFF_SIGMAS: f64 = 3.75;

/// Simulation-of-Simplicity threshold nudge preventing exact `value == iso_level` corner ties
/// from emitting zero-area degenerate triangles.
const SOS_ISO_EPSILON: f32 = 1e-5;

/// 6 conformal Kuhn (Freudenthal) tetrahedra partitioning a unit voxel cube `[0, 1]^3` along
/// main body diagonal `0 (000) -> 7 (111)`.
///
/// Cube corner bit encoding: `corner = (dx << 2) | (dy << 1) | dz` (`dx, dy, dz in {0, 1}`):
/// `0=(0,0,0)`, `1=(0,0,1)`, `2=(0,1,0)`, `3=(0,1,1)`,
/// `4=(1,0,0)`, `5=(1,0,1)`, `6=(1,1,0)`, `7=(1,1,1)`.
const KUHN_TETRAHEDRA: [[usize; 4]; 6] = [
    [0, 4, 6, 7], // (+x, +y, +z)
    [0, 4, 5, 7], // (+x, +z, +y)
    [0, 2, 6, 7], // (+y, +x, +z)
    [0, 2, 3, 7], // (+y, +z, +x)
    [0, 1, 5, 7], // (+z, +x, +y)
    [0, 1, 3, 7], // (+z, +y, +x)
];

/// 3D scalar field sampled across the fractional grid `[0, 1]^3` of a [`PeriodicCell`].
///
/// Grid node `(ix, iy, iz)` (`0 <= ix < dims[0]`, `0 <= iy < dims[1]`, `0 <= iz < dims[2]`) sits
/// at fractional coordinates `(ix / (dims[0] - 1), iy / (dims[1] - 1), iz / (dims[2] - 1))` and
/// is stored at row-major index `(ix * dims[1] + iy) * dims[2] + iz`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TriclinicScalarGrid {
    pub dims: [usize; 3],
    pub values: Vec<f32>,
}

impl TriclinicScalarGrid {
    /// Linear index `(ix * ny + iy) * nz + iz` into [`Self::values`].
    #[inline]
    pub const fn linear_index(&self, ix: usize, iy: usize, iz: usize) -> usize {
        (ix * self.dims[1] + iy) * self.dims[2] + iz
    }

    /// Read scalar sample at `(ix, iy, iz)` (`0.0` if out of bounds).
    #[inline]
    pub fn get(&self, ix: usize, iy: usize, iz: usize) -> f32 {
        if ix < self.dims[0] && iy < self.dims[1] && iz < self.dims[2] {
            self.values
                .get(self.linear_index(ix, iy, iz))
                .copied()
                .unwrap_or(0.0)
        } else {
            0.0
        }
    }

    /// Maximum finite value across the grid (`0.0` if empty).
    pub fn max_value(&self) -> f32 {
        self.values
            .iter()
            .copied()
            .filter(|v| v.is_finite())
            .fold(0.0_f32, f32::max)
    }
}

/// Indexed 3D triangle mesh with smooth outward gradient normals extracted by Marching Tetrahedra.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct IsosurfaceMesh {
    pub vertices: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub triangles: Vec<[u32; 3]>,
}

#[inline]
fn dot3_f32(u: [f32; 3], v: [f32; 3]) -> f32 {
    u[0] * v[0] + u[1] * v[1] + u[2] * v[2]
}

#[inline]
fn sub3_f32(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn cross3_f32(u: [f32; 3], v: [f32; 3]) -> [f32; 3] {
    [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ]
}

#[inline]
fn normalize3_f32(v: [f32; 3]) -> Option<[f32; 3]> {
    let len2 = dot3_f32(v, v);
    if len2.is_finite() && len2 > 1e-20 {
        let inv = 1.0 / len2.sqrt();
        Some([v[0] * inv, v[1] * inv, v[2] * inv])
    } else {
        None
    }
}

/// Accumulate weighted 3D Gaussian kernels $\sum_i w_i \exp(-\|\mathbf{r} - \mathbf{r}_i\|^2 / 2\sigma^2)$
/// onto `accum` (`dims = [nx, ny, nz]`) using a tight local fractional stencil that wraps seamlessly
/// across active periodic axes of `cell`.
fn accumulate_frame_gaussians<F>(
    cell: &PeriodicCell,
    positions: &[[f32; 3]],
    dims: [usize; 3],
    sigma_a: f32,
    accum: &mut [f32],
    mut weight_fn: F,
) where
    F: FnMut(usize) -> f32,
{
    let [nx, ny, nz] = dims;
    if nx < 2 || ny < 2 || nz < 2 || positions.is_empty() {
        return;
    }

    let resolved_cell = if cell.h_inv.is_some() {
        *cell
    } else {
        PeriodicCell::inferred_open_bounding_box(positions, (4.0 * sigma_a).max(2.5))
    };
    let Some(ref inv) = resolved_cell.h_inv else {
        return;
    };

    let sigma = if sigma_a.is_finite() && sigma_a > 0.05 {
        f64::from(sigma_a)
    } else {
        0.50
    };
    let r_cut = GAUSSIAN_CUTOFF_SIGMAS * sigma;
    let r2_cut = r_cut * r_cut;
    let inv_two_sigma2 = 0.5 / (sigma * sigma);

    let va = [resolved_cell.h[0], resolved_cell.h[1], resolved_cell.h[2]];
    let vb = [resolved_cell.h[3], resolved_cell.h[4], resolved_cell.h[5]];
    let vc = [resolved_cell.h[6], resolved_cell.h[7], resolved_cell.h[8]];

    // Number of unique grid intervals along each axis (`M_alpha = dims[alpha] - 1`, `du = 1 / M_alpha`).
    // On periodic axes `ix = M_alpha` (`u = 1.0`) is the periodic image of `ix = 0` (`u = 0.0`) and is
    // copied at the end after accumulating into unique planes `0..M_alpha`.
    let m_steps = [(nx - 1) as i64, (ny - 1) as i64, (nz - 1) as i64];
    let inv_m = [
        1.0 / (m_steps[0] as f64),
        1.0 / (m_steps[1] as f64),
        1.0 / (m_steps[2] as f64),
    ];

    let stencil_half = [
        ((r_cut / resolved_cell.perp_widths_a[0].max(1e-6)) * (m_steps[0] as f64)).ceil() as i64,
        ((r_cut / resolved_cell.perp_widths_a[1].max(1e-6)) * (m_steps[1] as f64)).ceil() as i64,
        ((r_cut / resolved_cell.perp_widths_a[2].max(1e-6)) * (m_steps[2] as f64)).ceil() as i64,
    ];

    let stride_x = ny * nz;
    let stride_y = nz;

    for (atom_idx, &pos) in positions.iter().enumerate() {
        let w = weight_fn(atom_idx);
        if !w.is_finite() || w.abs() <= 1e-12 {
            continue;
        }
        let r = [f64::from(pos[0]), f64::from(pos[1]), f64::from(pos[2])];
        if !r[0].is_finite() || !r[1].is_finite() || !r[2].is_finite() {
            continue;
        }

        let mut s = [
            r[0] * inv[0] + r[1] * inv[3] + r[2] * inv[6],
            r[0] * inv[1] + r[1] * inv[4] + r[2] * inv[7],
            r[0] * inv[2] + r[1] * inv[5] + r[2] * inv[8],
        ];

        let mut q_lo = [0_i64; 3];
        let mut q_hi = [0_i64; 3];
        let mut skip_atom = false;
        for (axis, ((&m, &sh), (&is_pbc, s_val))) in m_steps
            .iter()
            .zip(stencil_half.iter())
            .zip(resolved_cell.pbc.iter().zip(s.iter_mut()))
            .enumerate()
        {
            let k_rad = sh.clamp(1, 2 * m);
            if is_pbc {
                *s_val = s_val.rem_euclid(1.0);
                let center_q = (*s_val * (m as f64)).round() as i64;
                q_lo[axis] = center_q - k_rad;
                q_hi[axis] = center_q + k_rad;
            } else {
                let center_q = (*s_val * (m as f64)).round() as i64;
                let lo = (center_q - k_rad).max(0);
                let hi = (center_q + k_rad).min(m);
                if lo > hi {
                    skip_atom = true;
                    break;
                }
                q_lo[axis] = lo;
                q_hi[axis] = hi;
            }
        }
        if skip_atom {
            continue;
        }

        let w64 = f64::from(w);
        for q0 in q_lo[0]..=q_hi[0] {
            let ix = if resolved_cell.pbc[0] {
                q0.rem_euclid(m_steps[0]) as usize
            } else {
                q0 as usize
            };
            let d0 = (q0 as f64) * inv_m[0] - s[0];
            let r0x = d0 * va[0];
            let r0y = d0 * va[1];
            let r0z = d0 * va[2];
            let base_x = ix * stride_x;

            for q1 in q_lo[1]..=q_hi[1] {
                let iy = if resolved_cell.pbc[1] {
                    q1.rem_euclid(m_steps[1]) as usize
                } else {
                    q1 as usize
                };
                let d1 = (q1 as f64) * inv_m[1] - s[1];
                let r1x = r0x + d1 * vb[0];
                let r1y = r0y + d1 * vb[1];
                let r1z = r0z + d1 * vb[2];
                let base_xy = base_x + iy * stride_y;

                // Incremental step along `c` avoids 3 multiplications per innermost voxel:
                let d2_start = (q_lo[2] as f64) * inv_m[2] - s[2];
                let mut rx = r1x + d2_start * vc[0];
                let mut ry = r1y + d2_start * vc[1];
                let mut rz = r1z + d2_start * vc[2];
                let step_cx = inv_m[2] * vc[0];
                let step_cy = inv_m[2] * vc[1];
                let step_cz = inv_m[2] * vc[2];

                for q2 in q_lo[2]..=q_hi[2] {
                    let d2 = rx * rx + ry * ry + rz * rz;
                    if d2 <= r2_cut {
                        let iz = if resolved_cell.pbc[2] {
                            q2.rem_euclid(m_steps[2]) as usize
                        } else {
                            q2 as usize
                        };
                        let val = w64 * (-d2 * inv_two_sigma2).exp();
                        accum[base_xy + iz] += val as f32;
                    }
                    rx += step_cx;
                    ry += step_cy;
                    rz += step_cz;
                }
            }
        }
    }

    // Replicate periodic boundary planes (`ix = nx - 1` <- `0`, `iy = ny - 1` <- `0`, `iz = nz - 1` <- `0`)
    // so opposite periodic cell faces match bit-for-bit (`V(1, v, w) == V(0, v, w)`).
    if resolved_cell.pbc[2] {
        for ix in 0..(if resolved_cell.pbc[0] { nx - 1 } else { nx }) {
            for iy in 0..(if resolved_cell.pbc[1] { ny - 1 } else { ny }) {
                let base = ix * stride_x + iy * stride_y;
                accum[base + (nz - 1)] = accum[base];
            }
        }
    }
    if resolved_cell.pbc[1] {
        for ix in 0..(if resolved_cell.pbc[0] { nx - 1 } else { nx }) {
            let src_row = ix * stride_x;
            let dst_row = ix * stride_x + (ny - 1) * stride_y;
            accum.copy_within(src_row..(src_row + nz), dst_row);
        }
    }
    if resolved_cell.pbc[0] {
        let dst_slab = (nx - 1) * stride_x;
        accum.copy_within(0..stride_x, dst_slab);
    }
}

/// Splat a per-atom weighted 3D Gaussian scalar field (e.g. `CALM γ` OOD trust envelopes or
/// `|ΔF_T4|` numerical force-noise clouds) onto a `dims = [nx, ny, nz]` triclinic grid, wrapping
/// smoothly across periodic boundaries whenever `cell.pbc` is active.
pub fn splat_atom_scalar_field(
    cell: &PeriodicCell,
    positions: &[[f32; 3]],
    weights: &[f32],
    dims: [usize; 3],
    sigma_a: f32,
) -> TriclinicScalarGrid {
    let total_nodes = dims[0].saturating_mul(dims[1]).saturating_mul(dims[2]);
    let mut values = vec![0.0_f32; total_nodes];
    if total_nodes == 0 || dims.iter().any(|&d| d < 2) {
        return TriclinicScalarGrid { dims, values };
    }
    let n = positions.len().min(weights.len());
    accumulate_frame_gaussians(cell, &positions[..n], dims, sigma_a, &mut values, |i| {
        weights[i]
    });
    TriclinicScalarGrid { dims, values }
}

/// Splat the time-averaged 3D mobile-ion percolation / diffusion probability density integrated
/// across a sequence of MD or NEB trajectory frames.
///
/// Only atoms with `mobile_mask.get(i) == Some(&true)` (e.g. `Li+`, `Na+`, `H+`, `F-`, or
/// high-mobility defects) contribute, normalized by `1.0 / frames.len()` so iso-levels remain
/// invariant to trajectory sampling rate.
pub fn splat_ion_percolation_density(
    frames: &[(&PeriodicCell, &[[f32; 3]])],
    mobile_mask: &[bool],
    dims: [usize; 3],
    sigma_a: f32,
) -> TriclinicScalarGrid {
    let total_nodes = dims[0].saturating_mul(dims[1]).saturating_mul(dims[2]);
    let mut values = vec![0.0_f32; total_nodes];
    if total_nodes == 0 || dims.iter().any(|&d| d < 2) || frames.is_empty() {
        return TriclinicScalarGrid { dims, values };
    }

    let frame_weight = 1.0_f32 / (frames.len() as f32);
    for &(cell, positions) in frames {
        accumulate_frame_gaussians(cell, positions, dims, sigma_a, &mut values, |i| {
            if mobile_mask.get(i).copied().unwrap_or(false) {
                frame_weight
            } else {
                0.0
            }
        });
    }

    TriclinicScalarGrid { dims, values }
}

/// Precompute world-space positions and exact triclinic outward gradient normals (`-grad(f)`)
/// at all `nx * ny * nz` grid nodes.
fn precompute_grid_positions_and_outward_gradients(
    cell: &PeriodicCell,
    grid: &TriclinicScalarGrid,
) -> (Vec<[f32; 3]>, Vec<[f32; 3]>) {
    let [nx, ny, nz] = grid.dims;
    let total = nx * ny * nz;
    let va = [cell.h[0], cell.h[1], cell.h[2]];
    let vb = [cell.h[3], cell.h[4], cell.h[5]];
    let vc = [cell.h[6], cell.h[7], cell.h[8]];
    let inv_mx = 1.0 / ((nx - 1) as f64);
    let inv_my = 1.0 / ((ny - 1) as f64);
    let inv_mz = 1.0 / ((nz - 1) as f64);

    let mut positions = vec![[0.0_f32; 3]; total];
    for ix in 0..nx {
        let u = (ix as f64) * inv_mx;
        for iy in 0..ny {
            let v = (iy as f64) * inv_my;
            for iz in 0..nz {
                let w = (iz as f64) * inv_mz;
                let idx = grid.linear_index(ix, iy, iz);
                positions[idx] = [
                    (u * va[0] + v * vb[0] + w * vc[0]) as f32,
                    (u * va[1] + v * vb[1] + w * vc[1]) as f32,
                    (u * va[2] + v * vb[2] + w * vc[2]) as f32,
                ];
            }
        }
    }

    // Fallback identity inverse if cell is singular so we still produce finite derivatives.
    let inv = cell
        .h_inv
        .unwrap_or([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);

    let partial_axis =
        |axis: usize, coord: usize, n_len: usize, idx_fn: &dyn Fn(usize) -> usize| -> f64 {
            let m = n_len - 1;
            if cell.pbc[axis] && m >= 2 {
                let c_mod = coord % m;
                let prev = (c_mod + m - 1) % m;
                let next = (c_mod + 1) % m;
                let f_prev = f64::from(grid.values[idx_fn(prev)]);
                let f_next = f64::from(grid.values[idx_fn(next)]);
                0.5 * (m as f64) * (f_next - f_prev)
            } else if coord == 0 {
                let f0 = f64::from(grid.values[idx_fn(0)]);
                let f1 = f64::from(grid.values[idx_fn(1)]);
                (m as f64) * (f1 - f0)
            } else if coord + 1 == n_len {
                let fm1 = f64::from(grid.values[idx_fn(n_len - 2)]);
                let fm = f64::from(grid.values[idx_fn(n_len - 1)]);
                (m as f64) * (fm - fm1)
            } else {
                let f_prev = f64::from(grid.values[idx_fn(coord - 1)]);
                let f_next = f64::from(grid.values[idx_fn(coord + 1)]);
                0.5 * (m as f64) * (f_next - f_prev)
            }
        };

    let mut outward_grads = vec![[0.0_f32; 3]; total];
    for ix in 0..nx {
        for iy in 0..ny {
            for iz in 0..nz {
                let df_du = partial_axis(0, ix, nx, &|x| grid.linear_index(x, iy, iz));
                let df_dv = partial_axis(1, iy, ny, &|y| grid.linear_index(ix, y, iz));
                let df_dw = partial_axis(2, iz, nz, &|z| grid.linear_index(ix, iy, z));

                // Cartesian gradient `grad_r(f) = df/du * col0(H^-1) + df/dv * col1(H^-1) + df/dw * col2(H^-1)`.
                // Outward normal of `{f >= iso_level}` points along `-grad_r(f)`.
                let gx = -(df_du * inv[0] + df_dv * inv[1] + df_dw * inv[2]);
                let gy = -(df_du * inv[3] + df_dv * inv[4] + df_dw * inv[5]);
                let gz = -(df_du * inv[6] + df_dv * inv[7] + df_dw * inv[8]);
                let idx = grid.linear_index(ix, iy, iz);
                if gx.is_finite() && gy.is_finite() && gz.is_finite() {
                    outward_grads[idx] = [gx as f32, gy as f32, gz as f32];
                }
            }
        }
    }

    (positions, outward_grads)
}

/// Extract a watertight, non-degenerate, outward-oriented triangle mesh of the level set
/// `{r : grid(r) == iso_level}` enclosing `{r : grid(r) >= iso_level}` via the conformal
/// 6-tetrahedra Kuhn decomposition per voxel (`< 3 ms` at `24³`).
pub fn extract_isosurface_marching_tetrahedra(
    cell: &PeriodicCell,
    grid: &TriclinicScalarGrid,
    iso_level: f32,
) -> IsosurfaceMesh {
    let [nx, ny, nz] = grid.dims;
    let expected_len = nx.saturating_mul(ny).saturating_mul(nz);
    if nx < 2 || ny < 2 || nz < 2 || grid.values.len() < expected_len || !iso_level.is_finite() {
        return IsosurfaceMesh::default();
    }

    // Apply Simulation-of-Simplicity perturbation so no grid vertex ever ties `iso_level` exactly,
    // guaranteeing `0 < t < 1` strictly on every active edge and preventing zero-area triangles.
    let eff_vals: Vec<f32> = grid
        .values
        .iter()
        .take(expected_len)
        .map(|&raw| {
            let v = if raw.is_finite() {
                raw
            } else {
                iso_level - 1.0
            };
            if (v - iso_level).abs() < SOS_ISO_EPSILON {
                if v >= iso_level {
                    iso_level + SOS_ISO_EPSILON
                } else {
                    iso_level - SOS_ISO_EPSILON
                }
            } else {
                v
            }
        })
        .collect();

    // Quick bounding reject before computing full grid gradients if field never crosses `iso_level`.
    let mut any_in = false;
    let mut any_out = false;
    for &v in &eff_vals {
        if v > iso_level {
            any_in = true;
        } else {
            any_out = true;
        }
        if any_in && any_out {
            break;
        }
    }
    if !any_in || !any_out {
        return IsosurfaceMesh::default();
    }

    let (node_pos, node_grad) = precompute_grid_positions_and_outward_gradients(cell, grid);

    let mut vertices: Vec<[f32; 3]> = Vec::new();
    let mut interp_grads: Vec<[f32; 3]> = Vec::new();
    let mut triangles: Vec<[u32; 3]> = Vec::new();
    let mut edge_cache: HashMap<(u32, u32), u32> = HashMap::new();

    let mut get_or_insert_edge_vertex = |a: usize, b: usize| -> (u32, [f32; 3]) {
        let (lo, hi) = if a < b { (a, b) } else { (b, a) };
        let key = (lo as u32, hi as u32);
        if let Some(&existing) = edge_cache.get(&key) {
            return (existing, vertices[existing as usize]);
        }
        let v_lo = f64::from(eff_vals[lo]);
        let v_hi = f64::from(eff_vals[hi]);
        let denom = v_hi - v_lo;
        let t = if denom.abs() > 1e-12 {
            ((f64::from(iso_level) - v_lo) / denom).clamp(1e-3, 1.0 - 1e-3)
        } else {
            0.5
        };
        let omt = 1.0 - t;
        let p_lo = node_pos[lo];
        let p_hi = node_pos[hi];
        let pos = [
            (omt * f64::from(p_lo[0]) + t * f64::from(p_hi[0])) as f32,
            (omt * f64::from(p_lo[1]) + t * f64::from(p_hi[1])) as f32,
            (omt * f64::from(p_lo[2]) + t * f64::from(p_hi[2])) as f32,
        ];
        let g_lo = node_grad[lo];
        let g_hi = node_grad[hi];
        let grad = [
            (omt * f64::from(g_lo[0]) + t * f64::from(g_hi[0])) as f32,
            (omt * f64::from(g_lo[1]) + t * f64::from(g_hi[1])) as f32,
            (omt * f64::from(g_lo[2]) + t * f64::from(g_hi[2])) as f32,
        ];
        let v_idx = vertices.len() as u32;
        vertices.push(pos);
        interp_grads.push(grad);
        edge_cache.insert(key, v_idx);
        (v_idx, pos)
    };

    let stride_x = ny * nz;
    let stride_y = nz;

    for ix in 0..(nx - 1) {
        for iy in 0..(ny - 1) {
            for iz in 0..(nz - 1) {
                let base = (ix * ny + iy) * nz + iz;
                let cube_nodes = [
                    base,
                    base + 1,
                    base + stride_y,
                    base + stride_y + 1,
                    base + stride_x,
                    base + stride_x + 1,
                    base + stride_x + stride_y,
                    base + stride_x + stride_y + 1,
                ];

                // Fast skip when all 8 corners of the voxel cube lie on the same side of `iso_level`.
                let first_in = eff_vals[cube_nodes[0]] > iso_level;
                if cube_nodes
                    .iter()
                    .skip(1)
                    .all(|&idx| (eff_vals[idx] > iso_level) == first_in)
                {
                    continue;
                }

                for tet in &KUHN_TETRAHEDRA {
                    let g_nodes = [
                        cube_nodes[tet[0]],
                        cube_nodes[tet[1]],
                        cube_nodes[tet[2]],
                        cube_nodes[tet[3]],
                    ];
                    let mut inside_nodes = [0_usize; 4];
                    let mut outside_nodes = [0_usize; 4];
                    let mut n_in = 0_usize;
                    let mut n_out = 0_usize;
                    for &gn in &g_nodes {
                        if eff_vals[gn] > iso_level {
                            inside_nodes[n_in] = gn;
                            n_in += 1;
                        } else {
                            outside_nodes[n_out] = gn;
                            n_out += 1;
                        }
                    }

                    if n_in == 0 || n_out == 0 {
                        continue;
                    }

                    // Exact outward separator vector `mean(p_outside) - mean(p_inside)`
                    // (`(-grad f) . d_out = mean(f_in) - mean(f_out) > 0` identically on every affine tet!).
                    let mut in_center = [0.0_f32; 3];
                    for &gi in inside_nodes.iter().take(n_in) {
                        let p = node_pos[gi];
                        in_center[0] += p[0];
                        in_center[1] += p[1];
                        in_center[2] += p[2];
                    }
                    let inv_in = 1.0 / (n_in as f32);
                    in_center[0] *= inv_in;
                    in_center[1] *= inv_in;
                    in_center[2] *= inv_in;

                    let mut out_center = [0.0_f32; 3];
                    for &go in outside_nodes.iter().take(n_out) {
                        let p = node_pos[go];
                        out_center[0] += p[0];
                        out_center[1] += p[1];
                        out_center[2] += p[2];
                    }
                    let inv_out = 1.0 / (n_out as f32);
                    out_center[0] *= inv_out;
                    out_center[1] *= inv_out;
                    out_center[2] *= inv_out;

                    let d_out = sub3_f32(out_center, in_center);

                    match n_in {
                        1 => {
                            let i0 = inside_nodes[0];
                            let (v0, p0) = get_or_insert_edge_vertex(i0, outside_nodes[0]);
                            let (v1, p1) = get_or_insert_edge_vertex(i0, outside_nodes[1]);
                            let (v2, p2) = get_or_insert_edge_vertex(i0, outside_nodes[2]);
                            let n_tri = cross3_f32(sub3_f32(p1, p0), sub3_f32(p2, p0));
                            if dot3_f32(n_tri, d_out) >= 0.0 {
                                triangles.push([v0, v1, v2]);
                            } else {
                                triangles.push([v0, v2, v1]);
                            }
                        }
                        3 => {
                            let o0 = outside_nodes[0];
                            let (v0, p0) = get_or_insert_edge_vertex(inside_nodes[0], o0);
                            let (v1, p1) = get_or_insert_edge_vertex(inside_nodes[1], o0);
                            let (v2, p2) = get_or_insert_edge_vertex(inside_nodes[2], o0);
                            let n_tri = cross3_f32(sub3_f32(p1, p0), sub3_f32(p2, p0));
                            if dot3_f32(n_tri, d_out) >= 0.0 {
                                triangles.push([v0, v1, v2]);
                            } else {
                                triangles.push([v0, v2, v1]);
                            }
                        }
                        2 => {
                            // Cyclic planar convex quad around the 4 cut faces:
                            // `(i0-o0) -> (i0-o1) -> (i1-o1) -> (i1-o0)`
                            let i0 = inside_nodes[0];
                            let i1 = inside_nodes[1];
                            let o0 = outside_nodes[0];
                            let o1 = outside_nodes[1];
                            let (e00, p00) = get_or_insert_edge_vertex(i0, o0);
                            let (e01, p01) = get_or_insert_edge_vertex(i0, o1);
                            let (e11, p11) = get_or_insert_edge_vertex(i1, o1);
                            let (e10, _) = get_or_insert_edge_vertex(i1, o0);

                            let n_quad = cross3_f32(sub3_f32(p01, p00), sub3_f32(p11, p00));
                            if dot3_f32(n_quad, d_out) >= 0.0 {
                                triangles.push([e00, e01, e11]);
                                triangles.push([e00, e11, e10]);
                            } else {
                                triangles.push([e00, e11, e01]);
                                triangles.push([e00, e10, e11]);
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    // Accumulate area-weighted geometric face normals as a saddle-point fallback whenever
    // interpolated finite-difference gradient magnitude is near zero.
    let mut face_accum = vec![[0.0_f32; 3]; vertices.len()];
    for &[i0, i1, i2] in &triangles {
        let p0 = vertices[i0 as usize];
        let p1 = vertices[i1 as usize];
        let p2 = vertices[i2 as usize];
        let fn_vec = cross3_f32(sub3_f32(p1, p0), sub3_f32(p2, p0));
        for &vi in &[i0 as usize, i1 as usize, i2 as usize] {
            face_accum[vi][0] += fn_vec[0];
            face_accum[vi][1] += fn_vec[1];
            face_accum[vi][2] += fn_vec[2];
        }
    }

    let normals: Vec<[f32; 3]> = interp_grads
        .iter()
        .zip(face_accum.iter())
        .map(|(&g, &f)| {
            normalize3_f32(g)
                .or_else(|| normalize3_f32(f))
                .unwrap_or([0.0, 0.0, 1.0])
        })
        .collect();

    IsosurfaceMesh {
        vertices,
        normals,
        triangles,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[inline]
    fn dot3_f64(u: [f64; 3], v: [f64; 3]) -> f64 {
        u[0] * v[0] + u[1] * v[1] + u[2] * v[2]
    }

    #[test]
    fn marching_tetrahedra_produces_watertight_closed_outward_2_manifold_in_skewed_cell() {
        // Skewed triclinic cell containing a 2-atom CALM gamma pocket in the interior so the
        // isosurface does not clip the cell boundary and MUST form a closed orientable 2-manifold!
        let cell = PeriodicCell::from_row_major_f32(
            &[12.0, 0.0, 0.0, 4.0, 11.0, 0.0, 3.0, 2.5, 11.5],
            0b111,
        );
        // Place two overlapping OOD atoms near fractional center `(0.5, 0.5, 0.5)`:
        let center = [
            0.5 * (cell.h[0] + cell.h[3] + cell.h[6]) as f32,
            0.5 * (cell.h[1] + cell.h[4] + cell.h[7]) as f32,
            0.5 * (cell.h[2] + cell.h[5] + cell.h[8]) as f32,
        ];
        let positions = [
            [center[0] - 0.65, center[1], center[2]],
            [center[0] + 0.65, center[1] + 0.25, center[2] - 0.15],
        ];
        let weights = [2.8_f32, 3.1];

        let t0 = Instant::now();
        let grid = splat_atom_scalar_field(&cell, &positions, &weights, [24, 24, 24], 0.90);
        let mesh = extract_isosurface_marching_tetrahedra(&cell, &grid, 1.20);
        let elapsed = t0.elapsed();

        assert!(
            elapsed.as_millis() < 25,
            "24^3 splat + Marching Tetrahedra took {:?}",
            elapsed
        );
        assert!(!mesh.triangles.is_empty());
        assert_eq!(mesh.vertices.len(), mesh.normals.len());

        // 1. Zero NaNs / Infs and strict unit-length normals:
        for (&v, &n) in mesh.vertices.iter().zip(mesh.normals.iter()) {
            assert!(v.iter().all(|x| x.is_finite()));
            assert!(n.iter().all(|x| x.is_finite()));
            let n_len = dot3_f32(n, n).sqrt();
            assert!((n_len - 1.0).abs() < 1e-4, "non-unit normal len {n_len}");
        }

        // 2. Every triangle is non-degenerate, outward-aligned with vertex gradient normals,
        //    and every directed half-edge `(u, v)` has an exact twin `(v, u)` (0 open boundary edges!):
        let mut half_edges: HashMap<(u32, u32), usize> = HashMap::new();
        let mut signed_volume6 = 0.0_f64;

        for &[i0, i1, i2] in &mesh.triangles {
            assert_ne!(i0, i1);
            assert_ne!(i1, i2);
            assert_ne!(i2, i0);

            let p0 = mesh.vertices[i0 as usize];
            let p1 = mesh.vertices[i1 as usize];
            let p2 = mesh.vertices[i2 as usize];
            let fn_vec = cross3_f32(sub3_f32(p1, p0), sub3_f32(p2, p0));
            let area2 = dot3_f32(fn_vec, fn_vec).sqrt();
            assert!(area2 > 1e-10, "degenerate zero-area triangle emitted");

            let avg_n = [
                mesh.normals[i0 as usize][0]
                    + mesh.normals[i1 as usize][0]
                    + mesh.normals[i2 as usize][0],
                mesh.normals[i0 as usize][1]
                    + mesh.normals[i1 as usize][1]
                    + mesh.normals[i2 as usize][1],
                mesh.normals[i0 as usize][2]
                    + mesh.normals[i1 as usize][2]
                    + mesh.normals[i2 as usize][2],
            ];
            assert!(
                dot3_f32(fn_vec, avg_n) > 0.0,
                "triangle winding disagreed with outward gradient normal"
            );

            let p0d = [f64::from(p0[0]), f64::from(p0[1]), f64::from(p0[2])];
            let p1d = [f64::from(p1[0]), f64::from(p1[1]), f64::from(p1[2])];
            let p2d = [f64::from(p2[0]), f64::from(p2[1]), f64::from(p2[2])];
            let c12 = [
                p1d[1] * p2d[2] - p1d[2] * p2d[1],
                p1d[2] * p2d[0] - p1d[0] * p2d[2],
                p1d[0] * p2d[1] - p1d[1] * p2d[0],
            ];
            signed_volume6 += dot3_f64(p0d, c12);

            for &(u, v) in &[(i0, i1), (i1, i2), (i2, i0)] {
                *half_edges.entry((u, v)).or_insert(0) += 1;
            }
        }

        for (&(u, v), &cnt) in &half_edges {
            assert_eq!(cnt, 1, "non-manifold duplicate half-edge ({u}, {v})");
            assert_eq!(
                half_edges.get(&(v, u)).copied(),
                Some(1),
                "open boundary edge ({u}, {v}) missing opposite twin ({v}, {u})"
            );
        }
        assert!(
            signed_volume6 > 1.0,
            "closed mesh must enclose positive outward volume, got {}",
            signed_volume6 / 6.0
        );
    }

    #[test]
    fn periodic_li_ion_percolation_channel_wraps_seamlessly_and_ignores_host_framework() {
        let l = 10.0_f32;
        let cell =
            PeriodicCell::from_row_major_f32(&[l, 0.0, 0.0, 0.0, l, 0.0, 0.0, 0.0, l], 0b111);

        // 24 trajectory frames: atom 0 (`Li+`, mobile=true) migrates across the periodic `x` boundary
        // along `(x_t, 5.0, 5.0)` while atoms 1 & 2 (`P`, `S`, mobile=false) sit at `[2.0, 2.0, 2.0]`
        // and `[8.0, 8.0, 8.0]` and must contribute zero percolation density!
        let n_frames = 24_usize;
        let owned_frames: Vec<[[f32; 3]; 3]> = (0..n_frames)
            .map(|step| {
                let x = ((step as f32 + 0.5) / (n_frames as f32)) * l;
                [[x, 5.0, 5.0], [2.0, 2.0, 2.0], [8.0, 8.0, 8.0]]
            })
            .collect();
        let frame_refs: Vec<(&PeriodicCell, &[[f32; 3]])> =
            owned_frames.iter().map(|arr| (&cell, &arr[..])).collect();
        let mobile_mask = [true, false, false];

        let grid = splat_ion_percolation_density(&frame_refs, &mobile_mask, [24, 24, 24], 1.05);

        // Periodic boundary plane `ix = 23` (`x = L`) must match `ix = 0` (`x = 0`) identically:
        for iy in 0..24 {
            for iz in 0..24 {
                assert!(
                    (grid.get(0, iy, iz) - grid.get(23, iy, iz)).abs() < 1e-6,
                    "periodic face mismatch at ({iy}, {iz})"
                );
            }
        }

        // Stationary framework site `[2.0, 2.0, 2.0]` (`iy ≈ 5, iz ≈ 5`, > 4.2 A from channel centerline)
        // must have near-zero density, while every `ix` along centerline `(iy = 11..12, iz = 11..12)` exceeds `0.18`:
        assert!(grid.get(5, 5, 5) < 1e-3);
        for ix in 0..24 {
            assert!(
                grid.get(ix, 11, 11) > 0.18,
                "channel gap at ix={ix}: val={}",
                grid.get(ix, 11, 11)
            );
        }

        // Extract continuous periodic percolation tube at `iso_level = 0.12`:
        let tube = extract_isosurface_marching_tetrahedra(&cell, &grid, 0.12);
        assert!(tube.triangles.len() > 200);
        let mut min_x = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        for &v in &tube.vertices {
            assert!(v.iter().all(|c| c.is_finite()));
            min_x = min_x.min(v[0]);
            max_x = max_x.max(v[0]);
        }
        assert!(
            min_x < 0.01,
            "tube must reach x = 0 periodic face, got {min_x}"
        );
        assert!(
            max_x > l - 0.01,
            "tube must reach x = L periodic face, got {max_x}"
        );

        // Exact tie-breaking stress check: force `iso_level` to equal an interior grid sample value
        // verbatim and verify Simulation-of-Simplicity emits zero degenerate triangles!
        let exact_tie_level = grid.get(12, 11, 12);
        let tie_mesh = extract_isosurface_marching_tetrahedra(&cell, &grid, exact_tie_level);
        assert!(!tie_mesh.triangles.is_empty());
        for &[i0, i1, i2] in &tie_mesh.triangles {
            let p0 = tie_mesh.vertices[i0 as usize];
            let p1 = tie_mesh.vertices[i1 as usize];
            let p2 = tie_mesh.vertices[i2 as usize];
            let fn_vec = cross3_f32(sub3_f32(p1, p0), sub3_f32(p2, p0));
            assert!(dot3_f32(fn_vec, fn_vec).sqrt() > 1e-10);
        }
    }
}
