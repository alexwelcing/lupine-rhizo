#![forbid(unsafe_code)]
//! Pure-Rust unified `LPT1` + `LPT2` (`dev.lupine.lptraj/v1` & `/v2`) binary
//! trajectory adapter, dual-arm (`passive` vs `active`) lockstep interpolation,
//! 118-element CPK & Cordero covalent-radius table delegated to `lupine-atomistic`,
//! spatial-hash covalent bond perception via `lupine_atomistic::PeriodicCell`,
//! `2×2×2` orthorhombic volume-conserving $C'$ `MetalShearScene` with `CALM γ`
//! refusal lock, exact `i128` proper-axis cubic crystal symmetry force
//! projection, quaternion arcball 3D camera math, and `lupi.live` deep-link /
//! scene-bundle serialization with fail-closed Tier C coordinate privacy.

use crate::{
    durable::EV_PER_A3_TO_GPA,
    geometry::{CurvaturePrecision, ElementGeometryRow},
    simulator::{
        LiteraturePreset, SimulatorComparison, SimulatorSourceKind, assert_no_raw_coordinates,
    },
};
pub use lupine_protocol::{
    HAS_CALM_GAMMA, HAS_DEFORMING_CELL, HAS_FORCE_MAG, HAS_PERIODIC_REANCHORS, HAS_T4_VECTORS,
    InterpolatedArmState, InterpolatedDualArmStep, KF_FLAG_REANCHOR, LPT1_HEADER_BYTES, LPT1_MAGIC,
    LPT1_MAX_ATOMS, LPT1_VERSION, LPT2_HEADER_BYTES, LPT2_MAGIC, LPT2_MAX_ATOMS,
    LPT2_REANCHOR_DISP_THRESHOLD_A, LPT2_VERSION, RawTrajectoryFrame, UnifiedLptrajArchive,
    UnifiedLptrajHeader, UnifiedLptrajKeyframe, decode_base64_any, encode_base64,
    encode_base64url_nopad, encode_lpt2_frames, hex_decode_exact, hex_decode_prefix, hex_encode,
    pad4,
};
use nsh_core::prelude::{Rgba, hsla, rgb};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::HashMap, f32::consts::FRAC_1_SQRT_2};

/// Type alias aligning `GeometryPrecision` with [`CurvaturePrecision`].
pub type GeometryPrecision = CurvaturePrecision;

pub const MAX_PERCEIVED_BONDS: usize = 1_600;
pub const BOND_COVALENT_TOLERANCE_FACTOR: f32 = 1.18;
pub const CLOSE_CONTACT_CHORD_THRESHOLD_A: f32 = 1.85;
pub const CALM_GAMMA_LOCK_THRESHOLD: f64 = 2.5;

// ---------------------------------------------------------------------------
// Stage Modes, Camera Presets & Quaternion Arcball Math
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StageCompareMode {
    GhostDiff,
    SplitLockstep,
    ActiveOnly,
}

impl StageCompareMode {
    pub const ALL: [Self; 3] = [Self::GhostDiff, Self::SplitLockstep, Self::ActiveOnly];

    pub fn id(self) -> &'static str {
        match self {
            Self::GhostDiff => "ghost_diff",
            Self::SplitLockstep => "split_lockstep",
            Self::ActiveOnly => "active_only",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::GhostDiff => "Ghost Diff",
            Self::SplitLockstep => "Split Lockstep",
            Self::ActiveOnly => "Active Only",
        }
    }
}

// ---------------------------------------------------------------------------
// 4D Observatory Control Modes & Scientific Colormaps (v1.0.0)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColormapMode {
    #[default]
    Species,
    CalmGamma,
    T4Force,
    Displacement,
    ForceMag,
    Coordination,
    CrystalPhase,
    WignerSeitz,
}

impl ColormapMode {
    pub const ALL: [Self; 8] = [
        Self::Species,
        Self::CalmGamma,
        Self::T4Force,
        Self::Displacement,
        Self::ForceMag,
        Self::Coordination,
        Self::CrystalPhase,
        Self::WignerSeitz,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Species => "species",
            Self::CalmGamma => "calm_gamma",
            Self::T4Force => "t4_force",
            Self::Displacement => "displacement",
            Self::ForceMag => "force_mag",
            Self::Coordination => "coordination",
            Self::CrystalPhase => "crystal_phase",
            Self::WignerSeitz => "wigner_seitz",
        }
    }

    pub fn from_id(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.id() == s.trim())
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Species => "Species",
            Self::CalmGamma => "CALM γ",
            Self::T4Force => "|ΔF_T4|",
            Self::Displacement => "|Δr|",
            Self::ForceMag => "|F|",
            Self::Coordination => "Coord",
            Self::CrystalPhase => "Phase",
            Self::WignerSeitz => "Wigner–Seitz",
        }
    }

    pub fn unit(self) -> &'static str {
        match self {
            Self::Species | Self::CrystalPhase | Self::WignerSeitz => "",
            Self::CalmGamma => "σ",
            Self::T4Force => "meV/Å",
            Self::Displacement => "Å",
            Self::ForceMag => "eV/Å",
            Self::Coordination => "CN",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SupercellMode {
    #[default]
    #[serde(rename = "1x1x1")]
    Unit1x1x1,
    #[serde(rename = "ghost_shell")]
    GhostShell,
    #[serde(rename = "2x2x2")]
    Super2x2x2,
}

impl SupercellMode {
    pub const ALL: [Self; 3] = [Self::Unit1x1x1, Self::GhostShell, Self::Super2x2x2];

    pub fn id(self) -> &'static str {
        match self {
            Self::Unit1x1x1 => "1x1x1",
            Self::GhostShell => "ghost_shell",
            Self::Super2x2x2 => "2x2x2",
        }
    }

    pub fn from_id(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.id() == s.trim())
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Unit1x1x1 => "1×1×1",
            Self::GhostShell => "+Ghost",
            Self::Super2x2x2 => "2×2×2",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClipHklMode {
    #[default]
    #[serde(rename = "off")]
    Off,
    #[serde(rename = "100")]
    H100,
    #[serde(rename = "110")]
    H110,
    #[serde(rename = "111")]
    H111,
    #[serde(rename = "001")]
    H001,
}

impl ClipHklMode {
    pub const ALL: [Self; 5] = [Self::Off, Self::H100, Self::H110, Self::H111, Self::H001];
    pub const UI_PILLS: [Self; 4] = [Self::Off, Self::H100, Self::H110, Self::H111];

    pub fn id(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::H100 => "100",
            Self::H110 => "110",
            Self::H111 => "111",
            Self::H001 => "001",
        }
    }

    pub fn from_id(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.id() == s.trim())
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::H100 => "(100)",
            Self::H110 => "(110)",
            Self::H111 => "(111)",
            Self::H001 => "(001)",
        }
    }

    pub fn miller_indices(self) -> Option<[f64; 3]> {
        match self {
            Self::Off => None,
            Self::H100 => Some([1.0, 0.0, 0.0]),
            Self::H110 => Some([1.0, 1.0, 0.0]),
            Self::H111 => Some([1.0, 1.0, 1.0]),
            Self::H001 => Some([0.0, 0.0, 1.0]),
        }
    }

    /// World-space crystallographic plane unit normal from reciprocal lattice `H^-T * [h, k, l]`.
    pub fn world_normal(self, cell: Option<&[f32; 9]>) -> Option<[f32; 3]> {
        let [mh, mk, ml] = self.miller_indices()?;
        let g = if let Some(c) = cell {
            let pcell = lupine_atomistic::PeriodicCell::from_row_major_f32(c, 0b111);
            if let Some(inv) = pcell.h_inv {
                // Columns of H^-1 are reciprocal basis vectors b1, b2, b3 (without 2π)
                [
                    mh * inv[0] + mk * inv[1] + ml * inv[2],
                    mh * inv[3] + mk * inv[4] + ml * inv[5],
                    mh * inv[6] + mk * inv[7] + ml * inv[8],
                ]
            } else {
                [mh, mk, ml]
            }
        } else {
            [mh, mk, ml]
        };
        let norm = (g[0] * g[0] + g[1] * g[1] + g[2] * g[2]).sqrt();
        if norm > 1e-12 && norm.is_finite() {
            Some([
                (g[0] / norm) as f32,
                (g[1] / norm) as f32,
                (g[2] / norm) as f32,
            ])
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BulkFilterMode {
    #[default]
    All,
    XrayBulk,
    DefectPocketOnly,
}

impl BulkFilterMode {
    pub const ALL: [Self; 3] = [Self::All, Self::XrayBulk, Self::DefectPocketOnly];

    pub fn id(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::XrayBulk => "xray_bulk",
            Self::DefectPocketOnly => "defect_pocket_only",
        }
    }

    pub fn from_id(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.id() == s.trim())
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::XrayBulk => "X-Ray",
            Self::DefectPocketOnly => "Defect Pocket",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IsosurfaceMode {
    #[default]
    Off,
    CalmEnvelope,
    T4Cloud,
    IonPercolation,
}

impl IsosurfaceMode {
    pub const ALL: [Self; 4] = [
        Self::Off,
        Self::CalmEnvelope,
        Self::T4Cloud,
        Self::IonPercolation,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::CalmEnvelope => "calm_envelope",
            Self::T4Cloud => "t4_cloud",
            Self::IonPercolation => "ion_percolation",
        }
    }

    pub fn from_id(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.id() == s.trim())
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::CalmEnvelope => "CALM γ",
            Self::T4Cloud => "|ΔF_T4|",
            Self::IonPercolation => "Ion Percolation",
        }
    }
}

/// Auto-selects `SplitLockstep` for `"md_nve"` or large-displacement cascades
/// (`max_disp_a >= 1.5 Å`) and `GhostDiff` for `"relaxation"`, `"neb_barrier"`,
/// and `"elastic_strain"`.
pub fn auto_stage_compare_mode(problem_profile: &str, max_disp_a: f32) -> StageCompareMode {
    if problem_profile == "md_nve" || max_disp_a >= 1.5 {
        StageCompareMode::SplitLockstep
    } else {
        StageCompareMode::GhostDiff
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CameraPreset {
    Iso,
    Xy,
    Xz,
    Yz,
}

impl CameraPreset {
    pub const ALL: [Self; 4] = [Self::Iso, Self::Xy, Self::Xz, Self::Yz];

    pub fn id(self) -> &'static str {
        match self {
            Self::Iso => "iso",
            Self::Xy => "xy",
            Self::Xz => "xz",
            Self::Yz => "yz",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Iso => "ISO",
            Self::Xy => "XY",
            Self::Xz => "XZ",
            Self::Yz => "YZ",
        }
    }

    /// Canonical unit quaternion `[x, y, z, w]` for this camera view.
    pub fn quaternion(self) -> [f32; 4] {
        match self {
            Self::Iso => {
                // Tilt -22 deg around X, +34 deg around Y
                let qx = quat_from_axis_angle([1.0, 0.0, 0.0], -22.0_f32.to_radians());
                let qy = quat_from_axis_angle([0.0, 1.0, 0.0], 34.0_f32.to_radians());
                quat_normalize(quat_mul(qx, qy))
            }
            Self::Xy => [0.0, 0.0, 0.0, 1.0],
            Self::Xz => [-FRAC_1_SQRT_2, 0.0, 0.0, FRAC_1_SQRT_2],
            Self::Yz => [0.0, -FRAC_1_SQRT_2, 0.0, FRAC_1_SQRT_2],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SelectedAtomHud {
    pub atom_index: usize,
    pub atomic_number: u8,
    pub symbol: String,
    pub passive_pos: [f32; 3],
    pub active_pos: [f32; 3],
    pub disp_a: f32,
    pub t4_df_ev_a: [f32; 3],
    pub t4_df_norm_ev_a: f32,
    pub calm_gamma: f32,
}

pub fn quat_from_axis_angle(axis: [f32; 3], angle_rad: f32) -> [f32; 4] {
    let len = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
    if len <= 1e-8 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let (s, c) = (0.5 * angle_rad).sin_cos();
    let k = s / len;
    quat_normalize([axis[0] * k, axis[1] * k, axis[2] * k, c])
}

pub fn quat_normalize(q: [f32; 4]) -> [f32; 4] {
    let n = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if n <= 1e-8 || !n.is_finite() {
        [0.0, 0.0, 0.0, 1.0]
    } else {
        [q[0] / n, q[1] / n, q[2] / n, q[3] / n]
    }
}

pub fn quat_conjugate(q: [f32; 4]) -> [f32; 4] {
    [-q[0], -q[1], -q[2], q[3]]
}

/// Hamilton product of two `[x, y, z, w]` quaternions.
pub fn quat_mul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

/// Rotate 3D vector `v` by unit quaternion `q = [x, y, z, w]`.
pub fn quat_rotate_vec3(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let u = [q[0], q[1], q[2]];
    let w = q[3];
    let uv = cross3(u, v);
    let uuv = cross3(u, uv);
    [
        v[0] + 2.0 * (w * uv[0] + uuv[0]),
        v[1] + 2.0 * (w * uv[1] + uuv[1]),
        v[2] + 2.0 * (w * uv[2] + uuv[2]),
    ]
}

#[inline]
pub fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[inline]
pub fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
pub fn dist3(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    (dx * dx + dy * dy + dz * dz).sqrt()
}

/// Shoemake unit-sphere arcball projection for screen coordinates `(px, py)`.
pub fn arcball_point_on_sphere(px: f32, py: f32, width: f32, height: f32) -> [f32; 3] {
    let span = width.min(height).max(1.0) * 0.85;
    let nx = (2.0 * px - width) / span;
    let ny = (height - 2.0 * py) / span;
    let r2 = nx * nx + ny * ny;
    if r2 <= 1.0 {
        [nx, ny, (1.0 - r2).sqrt()]
    } else {
        let inv = 1.0 / r2.sqrt();
        [nx * inv, ny * inv, 0.0]
    }
}

/// Computes updated camera quaternion from an arcball pointer drag.
pub fn arcball_drag_quat(
    start_px: (f32, f32),
    cur_px: (f32, f32),
    width: f32,
    height: f32,
    base_quat: [f32; 4],
) -> [f32; 4] {
    let v0 = arcball_point_on_sphere(start_px.0, start_px.1, width, height);
    let v1 = arcball_point_on_sphere(cur_px.0, cur_px.1, width, height);
    let axis = cross3(v0, v1);
    let d = dot3(v0, v1).clamp(-1.0, 1.0);
    let dq = quat_normalize([axis[0], axis[1], axis[2], 1.0 + d]);
    // Apply twice for comfortable full-tumbling across compact stage viewports.
    let dq2 = quat_normalize(quat_mul(dq, dq));
    quat_normalize(quat_mul(dq2, base_quat))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProjectedPoint {
    pub x: f32,
    pub y: f32,
    pub depth: f32,
    pub px_per_a: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StageProjector {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
    pub center: [f32; 3],
    pub scene_radius_a: f32,
    pub camera_quat: [f32; 4],
    pub camera_zoom: f32,
}

impl StageProjector {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        left: f32,
        top: f32,
        width: f32,
        height: f32,
        center: [f32; 3],
        scene_radius_a: f32,
        camera_quat: [f32; 4],
        camera_zoom: f32,
    ) -> Self {
        Self {
            left,
            top,
            width: width.max(1.0),
            height: height.max(1.0),
            center,
            scene_radius_a: scene_radius_a.max(0.75),
            camera_quat: quat_normalize(camera_quat),
            camera_zoom: camera_zoom.clamp(0.35, 4.0),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn from_positions_and_cell(
        left: f32,
        top: f32,
        width: f32,
        height: f32,
        positions: &[[f32; 3]],
        cell: Option<&[f32; 9]>,
        camera_quat: [f32; 4],
        camera_zoom: f32,
    ) -> Self {
        let mut min_v = [f32::INFINITY; 3];
        let mut max_v = [f32::NEG_INFINITY; 3];
        let mut count = 0_usize;
        for p in positions {
            if p[0].is_finite() && p[1].is_finite() && p[2].is_finite() {
                for k in 0..3 {
                    min_v[k] = min_v[k].min(p[k]);
                    max_v[k] = max_v[k].max(p[k]);
                }
                count += 1;
            }
        }
        if let Some(c) = cell {
            for corner in unit_cell_vertices(c) {
                if corner[0].is_finite() && corner[1].is_finite() && corner[2].is_finite() {
                    for k in 0..3 {
                        min_v[k] = min_v[k].min(corner[k]);
                        max_v[k] = max_v[k].max(corner[k]);
                    }
                    count += 1;
                }
            }
        }
        let (center, radius) = if count == 0 {
            ([0.0, 0.0, 0.0], 4.0)
        } else {
            let c = [
                0.5 * (min_v[0] + max_v[0]),
                0.5 * (min_v[1] + max_v[1]),
                0.5 * (min_v[2] + max_v[2]),
            ];
            let dx = max_v[0] - min_v[0];
            let dy = max_v[1] - min_v[1];
            let dz = max_v[2] - min_v[2];
            let r = (0.5 * (dx * dx + dy * dy + dz * dz).sqrt()).max(1.25) + 0.55;
            (c, r)
        };
        Self::new(
            left,
            top,
            width,
            height,
            center,
            radius,
            camera_quat,
            camera_zoom,
        )
    }

    pub fn project(self, pos: [f32; 3]) -> ProjectedPoint {
        let rel = [
            pos[0] - self.center[0],
            pos[1] - self.center[1],
            pos[2] - self.center[2],
        ];
        let cam = quat_rotate_vec3(self.camera_quat, rel);
        let cam_dist = self.scene_radius_a * 3.55;
        let denom = (cam_dist - cam[2]).max(self.scene_radius_a * 0.45);
        let persp = cam_dist / denom;
        let base_scale =
            (self.width.min(self.height) * 0.41 * self.camera_zoom) / self.scene_radius_a;
        let px_per_a = base_scale * persp;
        ProjectedPoint {
            x: self.left + self.width * 0.5 + cam[0] * px_per_a,
            y: self.top + self.height * 0.5 - cam[1] * px_per_a,
            depth: cam[2],
            px_per_a,
        }
    }

    /// Analytical frontmost sphere hit-testing at viewport point `(click_x, click_y)`.
    pub fn pick_atom(
        self,
        atomic_numbers: &[u8],
        positions: &[[f32; 3]],
        click_x: f32,
        click_y: f32,
    ) -> Option<usize> {
        if click_x < self.left
            || click_x > self.left + self.width
            || click_y < self.top
            || click_y > self.top + self.height
        {
            return None;
        }
        let mut best: Option<(usize, f32, f32)> = None;
        for (idx, (&z, &pos)) in atomic_numbers.iter().zip(positions.iter()).enumerate() {
            let pr = self.project(pos);
            let r_px = (element_info(z).display_radius_a * pr.px_per_a).clamp(3.5, 34.0);
            let hit_r = r_px.max(7.0) + 3.0;
            let d2 = (click_x - pr.x).powi(2) + (click_y - pr.y).powi(2);
            if d2 <= hit_r * hit_r {
                let replace = match best {
                    None => true,
                    Some((_, best_depth, best_d2)) => {
                        pr.depth > best_depth + 0.04
                            || ((pr.depth - best_depth).abs() <= 0.04 && d2 < best_d2)
                    }
                };
                if replace {
                    best = Some((idx, pr.depth, d2));
                }
            }
        }
        best.map(|(i, _, _)| i)
    }
}

/// Returns the 8 Cartesian vertices of a 3×3 row-major triclinic/cubic lattice cell.
pub fn unit_cell_vertices(cell: &[f32; 9]) -> [[f32; 3]; 8] {
    let a = [cell[0], cell[1], cell[2]];
    let b = [cell[3], cell[4], cell[5]];
    let c = [cell[6], cell[7], cell[8]];
    let add = |u: [f32; 3], v: [f32; 3]| [u[0] + v[0], u[1] + v[1], u[2] + v[2]];
    let ab = add(a, b);
    let ac = add(a, c);
    let bc = add(b, c);
    let abc = add(ab, c);
    [[0.0, 0.0, 0.0], a, b, c, ab, ac, bc, abc]
}

/// The 12 edge index pairs connecting [`unit_cell_vertices`].
pub const UNIT_CELL_EDGES: [(usize, usize); 12] = [
    (0, 1),
    (0, 2),
    (0, 3),
    (1, 4),
    (1, 5),
    (2, 4),
    (2, 6),
    (3, 5),
    (3, 6),
    (4, 7),
    (5, 7),
    (6, 7),
];

// ---------------------------------------------------------------------------
// Complete 118-Element Periodic Table (Delegated to lupine_atomistic::elements)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ElementInfo {
    pub z: u8,
    pub symbol: &'static str,
    pub name: &'static str,
    pub covalent_radius_a: f32,
    pub display_radius_a: f32,
    pub cpk_color: Rgba,
    pub cpk_hex: u32,
}

impl From<lupine_atomistic::ElementSpec> for ElementInfo {
    #[inline]
    fn from(spec: lupine_atomistic::ElementSpec) -> Self {
        Self {
            z: spec.z,
            symbol: spec.symbol,
            name: spec.name,
            covalent_radius_a: spec.cordero_covalent_radius_a,
            display_radius_a: spec.display_radius_a,
            cpk_color: rgb(spec.cpk_rgb_hex),
            cpk_hex: spec.cpk_rgb_hex,
        }
    }
}

pub fn element_by_z(z: u8) -> Option<ElementInfo> {
    lupine_atomistic::elements::element_by_z(z)
        .copied()
        .map(ElementInfo::from)
}

/// Look up periodic element metadata (`symbol`, `name`, `covalent_radius_a`,
/// `display_radius_a`, `cpk_color`) for atomic number `z`.
pub fn element_info(z: u8) -> ElementInfo {
    if let Some(info) = element_by_z(z) {
        info
    } else {
        let hue_turns = ((f32::from(z) * 137.508) % 360.0) / 360.0;
        let color = Rgba::from(hsla(hue_turns, 0.70, 0.65, 1.0));
        let packed = u32::from(color) >> 8;
        ElementInfo {
            z,
            symbol: "X",
            name: "Unknown Isotope",
            covalent_radius_a: 1.40,
            display_radius_a: 0.70,
            cpk_color: color,
            cpk_hex: packed,
        }
    }
}

pub fn atomic_number_by_symbol(symbol: &str) -> Option<u8> {
    lupine_atomistic::elements::atomic_number_by_symbol(symbol)
}

pub fn element_by_symbol(symbol: &str) -> Option<ElementInfo> {
    atomic_number_by_symbol(symbol).and_then(element_by_z)
}

/// Extract constituent atomic numbers from a chemical formula or symbol
/// (`"V"` -> `[23]`, `"LiCl"` -> `[3, 17]`, `"VCrTi"` -> `[23, 24, 22]`).
pub fn parse_formula_species(formula: &str) -> Vec<u8> {
    let bytes = formula.trim().as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_uppercase() {
            let start = i;
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_lowercase() {
                i += 1;
            }
            if let Ok(sym) = std::str::from_utf8(&bytes[start..i])
                && let Some(z) = atomic_number_by_symbol(sym)
            {
                out.push(z);
            }
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
        } else {
            i += 1;
        }
    }
    if out.is_empty() {
        out.push(29); // Cu fallback
    }
    out
}

// ---------------------------------------------------------------------------
// Spatial-Hash Covalent Bond Perception & Closest-Pair Search (lupine-atomistic)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PeriodicBond {
    pub i: usize,
    pub j: usize,
    pub crosses_pbc: bool,
    pub mic_vec: [f32; 3],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClosestMicContact {
    pub i: usize,
    pub j: usize,
    pub dist_a: f32,
    pub mic_vec: [f32; 3],
    pub crosses_pbc: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PeriodicNeighborSummary {
    pub non_pbc_bonds: Vec<(usize, usize)>,
    pub periodic_bonds: Vec<PeriodicBond>,
    pub closest_contact: Option<ClosestMicContact>,
    pub coord_counts: Vec<u16>,
}

pub fn build_periodic_cell(
    cell: Option<&[f32; 9]>,
    pbc_mask: u16,
    positions: &[[f32; 3]],
) -> lupine_atomistic::PeriodicCell {
    if let Some(c) = cell
        && pbc_mask != 0
    {
        let pcell = lupine_atomistic::PeriodicCell::from_row_major_f32(c, pbc_mask);
        if pcell.has_active_pbc() && pcell.volume_a3 > 1e-3 {
            return pcell;
        }
    }
    lupine_atomistic::PeriodicCell::inferred_open_bounding_box(positions, 4.0)
}

pub fn analyze_periodic_bonds_and_closest(
    atomic_numbers: &[u8],
    positions: &[[f32; 3]],
    cell: Option<&[f32; 9]>,
    pbc_mask: u16,
) -> PeriodicNeighborSummary {
    let n = atomic_numbers.len().min(positions.len());
    if n == 0 {
        return PeriodicNeighborSummary {
            non_pbc_bonds: Vec::new(),
            periodic_bonds: Vec::new(),
            closest_contact: None,
            coord_counts: Vec::new(),
        };
    }
    if n == 1 {
        return PeriodicNeighborSummary {
            non_pbc_bonds: Vec::new(),
            periodic_bonds: Vec::new(),
            closest_contact: None,
            coord_counts: vec![0],
        };
    }

    let mut max_cov = 0.31_f32;
    for &z in &atomic_numbers[..n] {
        max_cov = max_cov.max(lupine_atomistic::elements::cordero_covalent_radius_a(z));
    }
    let cutoff = f64::from((2.0 * max_cov * BOND_COVALENT_TOLERANCE_FACTOR).max(3.6));
    let pcell = build_periodic_cell(cell, pbc_mask, &positions[..n]);
    let nb = pcell.analyze_neighbors_and_bonds(&atomic_numbers[..n], &positions[..n], cutoff);

    let mut candidates: Vec<(f32, PeriodicBond)> = Vec::with_capacity(nb.perceived_bonds.len());
    for (i, j, crosses_pbc) in nb.perceived_bonds {
        let mic = pcell.mic_delta(positions[i], positions[j]);
        let d = (mic[0] * mic[0] + mic[1] * mic[1] + mic[2] * mic[2]).sqrt() as f32;
        if d >= 0.24 {
            let r_sum = (lupine_atomistic::elements::cordero_covalent_radius_a(atomic_numbers[i])
                + lupine_atomistic::elements::cordero_covalent_radius_a(atomic_numbers[j]))
                * BOND_COVALENT_TOLERANCE_FACTOR;
            let rel = d / r_sum.max(1e-3);
            candidates.push((
                rel,
                PeriodicBond {
                    i,
                    j,
                    crosses_pbc,
                    mic_vec: [mic[0] as f32, mic[1] as f32, mic[2] as f32],
                },
            ));
        }
    }
    if candidates.len() > MAX_PERCEIVED_BONDS {
        candidates.sort_by(|a, b| {
            a.0.total_cmp(&b.0)
                .then_with(|| a.1.i.cmp(&b.1.i))
                .then_with(|| a.1.j.cmp(&b.1.j))
        });
        candidates.truncate(MAX_PERCEIVED_BONDS);
    }
    let mut periodic_bonds: Vec<PeriodicBond> = candidates.into_iter().map(|(_, b)| b).collect();
    periodic_bonds.sort_by(|a, b| a.i.cmp(&b.i).then_with(|| a.j.cmp(&b.j)));
    periodic_bonds.dedup_by(|a, b| a.i == b.i && a.j == b.j);

    let non_pbc_bonds: Vec<(usize, usize)> = periodic_bonds
        .iter()
        .filter(|b| !b.crosses_pbc)
        .map(|b| (b.i, b.j))
        .collect();

    let closest_contact = if let Some((i, j, d, mic)) = nb.closest_pair {
        let (_, crossed) = pcell.mic_delta_f64_with_pbc(
            [
                f64::from(positions[i][0]),
                f64::from(positions[i][1]),
                f64::from(positions[i][2]),
            ],
            [
                f64::from(positions[j][0]),
                f64::from(positions[j][1]),
                f64::from(positions[j][2]),
            ],
        );
        Some(ClosestMicContact {
            i,
            j,
            dist_a: d as f32,
            mic_vec: [mic[0] as f32, mic[1] as f32, mic[2] as f32],
            crosses_pbc: crossed,
        })
    } else if n <= 256 {
        let mut best_d2 = f64::INFINITY;
        let mut best_contact = None;
        for (i, &pa) in positions[..n].iter().enumerate() {
            let pa64 = [f64::from(pa[0]), f64::from(pa[1]), f64::from(pa[2])];
            for (j, &pb) in positions[..n].iter().enumerate().skip(i + 1) {
                let pb64 = [f64::from(pb[0]), f64::from(pb[1]), f64::from(pb[2])];
                let (mic, crossed) = pcell.mic_delta_f64_with_pbc(pa64, pb64);
                let d2 = mic[0] * mic[0] + mic[1] * mic[1] + mic[2] * mic[2];
                if d2 > 1e-10 && d2 < best_d2 {
                    best_d2 = d2;
                    best_contact = Some(ClosestMicContact {
                        i,
                        j,
                        dist_a: d2.sqrt() as f32,
                        mic_vec: [mic[0] as f32, mic[1] as f32, mic[2] as f32],
                        crosses_pbc: crossed,
                    });
                }
            }
        }
        best_contact
    } else {
        let mic = pcell.mic_delta(positions[0], positions[1]);
        let d = (mic[0] * mic[0] + mic[1] * mic[1] + mic[2] * mic[2]).sqrt() as f32;
        Some(ClosestMicContact {
            i: 0,
            j: 1,
            dist_a: d,
            mic_vec: [mic[0] as f32, mic[1] as f32, mic[2] as f32],
            crosses_pbc: false,
        })
    };

    PeriodicNeighborSummary {
        non_pbc_bonds,
        periodic_bonds,
        closest_contact,
        coord_counts: nb.per_atom_coord_count,
    }
}

/// Perceive covalent bonds using `lupine_atomistic::PeriodicCell` (`O(N)` linked-cell spatial hash).
/// Two atoms `(i, j)` with `i < j` form a bond when
/// `0.24 <= |r_i - r_j| <= (r_cov(i) + r_cov(j)) * 1.18`, capped at
/// `<= 1,600` tightest bonds.
pub fn perceive_bonds(atomic_numbers: &[u8], positions: &[[f32; 3]]) -> Vec<(usize, usize)> {
    analyze_periodic_bonds_and_closest(atomic_numbers, positions, None, 0).non_pbc_bonds
}

// ---------------------------------------------------------------------------
// Unified LPT1 + LPT2 Binary Trajectory Archive & Dual-Arm Interpolation
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct LptrajHeader {
    pub version: u16,
    pub flags: u16,
    pub n_atoms: u32,
    pub n_passive_frames: u32,
    pub n_active_frames: u32,
    pub pbc_mask: u16,
    pub reanchor_stride: u16,
    pub pos_scale_a: f32,
    pub initial_sha256_hex: String,
}

impl From<&UnifiedLptrajHeader> for LptrajHeader {
    fn from(h: &UnifiedLptrajHeader) -> Self {
        Self {
            version: h.version,
            flags: h.flags,
            n_atoms: h.n_atoms,
            n_passive_frames: h.n_passive_frames,
            n_active_frames: h.n_active_frames,
            pbc_mask: h.pbc_mask,
            reanchor_stride: h.reanchor_stride,
            pos_scale_a: h.pos_scale_a,
            initial_sha256_hex: h.initial_sha256_hex.clone(),
        }
    }
}

impl LptrajHeader {
    #[inline]
    pub fn is_lpt2(&self) -> bool {
        self.version == LPT2_VERSION
    }

    #[inline]
    pub fn has_t4_vectors(&self) -> bool {
        (self.flags & HAS_T4_VECTORS) != 0
    }

    #[inline]
    pub fn has_calm_gamma(&self) -> bool {
        (self.flags & HAS_CALM_GAMMA) != 0
    }

    #[inline]
    pub fn has_deforming_cell(&self) -> bool {
        (self.flags & HAS_DEFORMING_CELL) != 0
    }

    #[inline]
    pub fn has_periodic_reanchors(&self) -> bool {
        (self.flags & HAS_PERIODIC_REANCHORS) != 0
    }

    #[inline]
    pub fn has_force_mag(&self) -> bool {
        (self.flags & HAS_FORCE_MAG) != 0
    }

    #[inline]
    pub fn initial_sha256_prefix_hex(&self) -> String {
        let h = self.initial_sha256_hex.as_str();
        h[..h.len().min(24)].to_owned()
    }
}

pub type LptrajKeyframe = UnifiedLptrajKeyframe;

#[derive(Clone, Debug, PartialEq)]
pub struct DualArmSnapshot {
    pub step: usize,
    pub fractional_step: f64,
    pub pbc_mask: u16,
    pub atomic_numbers: Vec<u8>,
    pub ref_pos0: Vec<[f32; 3]>,
    pub ref_cell0: [f32; 9],
    pub passive_pos: Vec<[f32; 3]>,
    pub active_pos: Vec<[f32; 3]>,
    pub passive_cell: [f32; 9],
    pub cell: [f32; 9],
    /// Primary T4 force-error vectors (`passive` noise vs `active`, in `eV/Å`).
    pub t4_df: Vec<[f32; 3]>,
    pub passive_t4_df: Vec<[f32; 3]>,
    pub active_t4_df: Vec<[f32; 3]>,
    pub calm_gamma: Vec<f32>,
    pub peak_calm_gamma: f32,
    pub force_mag_ev_a: Vec<f32>,
    pub coordination_counts: Vec<u16>,
    pub atom_displacements_a: Vec<f32>,
    pub max_displacement_a: f32,
    /// `(atom_a, atom_b, r_min_passive, r_min_active)` for the closest contact pair.
    pub closest_pair: Option<(usize, usize, f32, f32)>,
    pub passive_closest_pair: Option<(usize, usize, f32)>,
    pub active_closest_pair: Option<(usize, usize, f32)>,
    pub passive_mic_contact: Option<ClosestMicContact>,
    pub active_mic_contact: Option<ClosestMicContact>,
    pub hero_atom_index: usize,
    pub passive_trail: Vec<[f32; 3]>,
    pub active_trail: Vec<[f32; 3]>,
    pub passive_bonds: Vec<(usize, usize)>,
    pub bonds: Vec<(usize, usize)>,
    pub passive_periodic_bonds: Vec<PeriodicBond>,
    pub periodic_bonds: Vec<PeriodicBond>,
}

impl DualArmSnapshot {
    pub fn atom_hud(&self, atom_index: usize) -> Option<SelectedAtomHud> {
        let &z = self.atomic_numbers.get(atom_index)?;
        let p_pos = *self.passive_pos.get(atom_index)?;
        let a_pos = *self.active_pos.get(atom_index)?;
        let disp_a = self
            .atom_displacements_a
            .get(atom_index)
            .copied()
            .unwrap_or_else(|| dist3(p_pos, a_pos));
        let df = self
            .t4_df
            .get(atom_index)
            .copied()
            .unwrap_or([0.0, 0.0, 0.0]);
        let df_norm = (df[0] * df[0] + df[1] * df[1] + df[2] * df[2]).sqrt();
        let gamma = self.calm_gamma.get(atom_index).copied().unwrap_or(0.0);
        Some(SelectedAtomHud {
            atom_index,
            atomic_number: z,
            symbol: element_info(z).symbol.to_owned(),
            passive_pos: p_pos,
            active_pos: a_pos,
            disp_a,
            t4_df_ev_a: df,
            t4_df_norm_ev_a: df_norm,
            calm_gamma: gamma,
        })
    }
}

/// Unified `LPT1` + `LPT2` binary trajectory archive adapter delegating wire decoding,
/// commitment verification, and `O(N)` re-anchor-aware dual-arm interpolation to
/// [`lupine_protocol::UnifiedLptrajArchive`].
#[derive(Clone, Debug, PartialEq)]
pub struct LptrajArchive {
    pub inner: UnifiedLptrajArchive,
    pub header: LptrajHeader,
    pub atomic_numbers: Vec<u8>,
    pub cell0: [f32; 9],
    pub pos0: Vec<f32>,
    pub hero_atom_index: usize,
    pub max_arm_displacement_a: f32,
}

impl From<UnifiedLptrajArchive> for LptrajArchive {
    fn from(inner: UnifiedLptrajArchive) -> Self {
        let header = LptrajHeader::from(&inner.header);
        let atomic_numbers = inner.atomic_numbers.clone();
        let cell0 = inner.cell0;
        let pos0 = inner.pos0.clone();
        let hero_atom_index = inner.hero_atom_index;
        let max_arm_displacement_a = inner.max_arm_displacement_a;
        Self {
            inner,
            header,
            atomic_numbers,
            cell0,
            pos0,
            hero_atom_index,
            max_arm_displacement_a,
        }
    }
}

impl LptrajArchive {
    /// Decode either an `LPT1` (32-byte header) or `LPT2` (64-byte header, `u32` atoms up to
    /// `250,000`, `u64` steps `> 65,535`, `KF_FLAG_REANCHOR`, `u16` `0.001`-step `CALM γ`,
    /// full 32-byte `initial_sha256`) binary trajectory archive.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        UnifiedLptrajArchive::from_bytes(bytes).map(Self::from)
    }

    pub fn verify_against_comparison(&self, comp: &SimulatorComparison) -> Result<(), String> {
        self.inner.verify_against_comparison_doc(&comp.doc)
    }

    pub fn interpolate_step(&self, step: usize) -> DualArmSnapshot {
        self.interpolate_step_f64(step as f64)
    }

    pub fn interpolate_step_u64(&self, step: u64) -> DualArmSnapshot {
        self.interpolate_step_f64(step as f64)
    }

    /// MIC-unwrapped Catmull–Rom / cubic Hermite sub-step interpolation across `[k-1, k, k+1, k+2]`
    /// keyframes for smooth `60–120 Hz` 4D playback, preserving exact keyframe values at integer
    /// keyframe steps and handling both periodic wrapped jumps and unwrapped diffusive trajectories.
    pub fn interpolate_step_f64(&self, step_f64: f64) -> DualArmSnapshot {
        let clamped_step = if step_f64.is_finite() && step_f64 >= 0.0 {
            step_f64
        } else {
            0.0
        };
        let n = self.header.n_atoms as usize;
        let pbc_mask = self.header.pbc_mask;
        let mut ref_pos0 = Vec::with_capacity(n);
        for i in 0..n {
            ref_pos0.push([self.pos0[3 * i], self.pos0[3 * i + 1], self.pos0[3 * i + 2]]);
        }

        let passive =
            interpolate_arm_hermite_f64(&self.inner, &self.inner.passive_frames, clamped_step);
        let active =
            interpolate_arm_hermite_f64(&self.inner, &self.inner.active_frames, clamped_step);

        let active_pcell = build_periodic_cell(Some(&active.cell), pbc_mask, &active.positions);
        let passive_pcell = build_periodic_cell(Some(&passive.cell), pbc_mask, &passive.positions);

        let mut primary_t4_df = Vec::with_capacity(n);
        let mut combined_calm_gamma = Vec::with_capacity(n);
        let mut peak_calm_gamma = 0.0_f32;
        let mut atom_displacements_a = Vec::with_capacity(n);
        let mut max_displacement_a = 0.0_f32;
        let mut force_mag_ev_a = Vec::with_capacity(n);

        for i in 0..n {
            let pdf = passive.t4_df[i];
            let adf = active.t4_df[i];
            let p_norm2 = pdf[0] * pdf[0] + pdf[1] * pdf[1] + pdf[2] * pdf[2];
            let a_norm2 = adf[0] * adf[0] + adf[1] * adf[1] + adf[2] * adf[2];
            let chosen_df = if p_norm2 >= a_norm2 {
                [pdf[0] - adf[0], pdf[1] - adf[1], pdf[2] - adf[2]]
            } else {
                adf
            };
            let final_df = if p_norm2 > 1e-12
                && (chosen_df[0].powi(2) + chosen_df[1].powi(2) + chosen_df[2].powi(2)) < 1e-12
            {
                pdf
            } else {
                chosen_df
            };
            primary_t4_df.push(final_df);

            let cg = passive.calm_gamma[i].max(active.calm_gamma[i]);
            peak_calm_gamma = peak_calm_gamma.max(cg);
            combined_calm_gamma.push(cg);

            let fm = active.force_mag_ev_a[i]
                .max(passive.force_mag_ev_a[i])
                .max((final_df[0].powi(2) + final_df[1].powi(2) + final_df[2].powi(2)).sqrt());
            force_mag_ev_a.push(fm);

            let mic_arm = active_pcell.mic_delta(passive.positions[i], active.positions[i]);
            let disp = if active_pcell.has_active_pbc() {
                (mic_arm[0] * mic_arm[0] + mic_arm[1] * mic_arm[1] + mic_arm[2] * mic_arm[2]).sqrt()
                    as f32
            } else {
                dist3(passive.positions[i], active.positions[i])
            };
            max_displacement_a = max_displacement_a.max(disp);
            atom_displacements_a.push(disp);
        }

        let active_nb = analyze_periodic_bonds_and_closest(
            &self.atomic_numbers,
            &active.positions,
            Some(&active.cell),
            pbc_mask,
        );
        let passive_nb = if max_displacement_a > 0.35 {
            analyze_periodic_bonds_and_closest(
                &self.atomic_numbers,
                &passive.positions,
                Some(&passive.cell),
                pbc_mask,
            )
        } else {
            let p_only = analyze_periodic_bonds_and_closest(
                &self.atomic_numbers,
                &passive.positions,
                Some(&passive.cell),
                pbc_mask,
            );
            PeriodicNeighborSummary {
                non_pbc_bonds: active_nb.non_pbc_bonds.clone(),
                periodic_bonds: active_nb.periodic_bonds.clone(),
                closest_contact: p_only.closest_contact,
                coord_counts: p_only.coord_counts,
            }
        };

        let active_closest_pair = active_nb.closest_contact.map(|c| (c.i, c.j, c.dist_a));
        let passive_closest_pair = passive_nb.closest_contact.map(|c| (c.i, c.j, c.dist_a));

        let mic_pair_dist = |pcell: &lupine_atomistic::PeriodicCell,
                             pos: &[[f32; 3]],
                             ia: usize,
                             ib: usize|
         -> f32 {
            let d = pcell.mic_delta(pos[ia], pos[ib]);
            (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() as f32
        };

        let closest_pair = match (passive_closest_pair, active_closest_pair) {
            (Some((pa, pb, pd)), Some((aa, ab, ad))) => {
                if pd <= ad {
                    Some((
                        pa,
                        pb,
                        pd,
                        mic_pair_dist(&active_pcell, &active.positions, pa, pb),
                    ))
                } else {
                    Some((
                        aa,
                        ab,
                        mic_pair_dist(&passive_pcell, &passive.positions, aa, ab),
                        ad,
                    ))
                }
            }
            (None, Some((aa, ab, ad))) => Some((aa, ab, ad, ad)),
            (Some((pa, pb, pd)), None) => Some((pa, pb, pd, pd)),
            (None, None) => None,
        };

        DualArmSnapshot {
            step: usize::try_from(clamped_step.round() as u64).unwrap_or(usize::MAX),
            fractional_step: clamped_step,
            pbc_mask,
            atomic_numbers: self.atomic_numbers.clone(),
            ref_pos0,
            ref_cell0: self.cell0,
            passive_pos: passive.positions,
            active_pos: active.positions,
            passive_cell: passive.cell,
            cell: active.cell,
            t4_df: primary_t4_df,
            passive_t4_df: passive.t4_df,
            active_t4_df: active.t4_df,
            calm_gamma: combined_calm_gamma,
            peak_calm_gamma,
            force_mag_ev_a,
            coordination_counts: active_nb.coord_counts,
            atom_displacements_a,
            max_displacement_a,
            closest_pair,
            passive_closest_pair,
            active_closest_pair,
            passive_mic_contact: passive_nb.closest_contact,
            active_mic_contact: active_nb.closest_contact,
            hero_atom_index: self.hero_atom_index,
            passive_trail: passive.hero_trail,
            active_trail: active.hero_trail,
            passive_bonds: passive_nb.non_pbc_bonds,
            bonds: active_nb.non_pbc_bonds,
            passive_periodic_bonds: passive_nb.periodic_bonds,
            periodic_bonds: active_nb.periodic_bonds,
        }
    }
}

fn is_wrapped_inside_cell(pcell: &lupine_atomistic::PeriodicCell, pt: [f32; 3]) -> bool {
    let Some(ref inv) = pcell.h_inv else {
        return false;
    };
    let r = [f64::from(pt[0]), f64::from(pt[1]), f64::from(pt[2])];
    let s = [
        r[0] * inv[0] + r[1] * inv[3] + r[2] * inv[6],
        r[0] * inv[1] + r[1] * inv[4] + r[2] * inv[7],
        r[0] * inv[2] + r[1] * inv[5] + r[2] * inv[8],
    ];
    for (axis, &sc) in s.iter().enumerate() {
        if pcell.pbc[axis] && !(-0.15..=1.15).contains(&sc) {
            return false;
        }
    }
    true
}

fn unwrap_step_delta(
    pcell: &lupine_atomistic::PeriodicCell,
    from: [f32; 3],
    to: [f32; 3],
    allow_mic_unwrap: bool,
) -> ([f32; 3], bool) {
    let raw = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    if !allow_mic_unwrap || !pcell.has_active_pbc() {
        return (raw, false);
    }
    let (mic, crossed) = pcell.mic_delta_f64_with_pbc(
        [f64::from(from[0]), f64::from(from[1]), f64::from(from[2])],
        [f64::from(to[0]), f64::from(to[1]), f64::from(to[2])],
    );
    let raw_d2 = f64::from(raw[0]).powi(2) + f64::from(raw[1]).powi(2) + f64::from(raw[2]).powi(2);
    let mic_d2 = mic[0] * mic[0] + mic[1] * mic[1] + mic[2] * mic[2];
    if crossed && mic_d2 + 1e-6 < raw_d2 {
        ([mic[0] as f32, mic[1] as f32, mic[2] as f32], true)
    } else {
        (raw, false)
    }
}

fn wrap_point_into_cell(pcell: &lupine_atomistic::PeriodicCell, pt: [f32; 3]) -> [f32; 3] {
    let Some(ref inv) = pcell.h_inv else {
        return pt;
    };
    let r = [f64::from(pt[0]), f64::from(pt[1]), f64::from(pt[2])];
    let mut s = [
        r[0] * inv[0] + r[1] * inv[3] + r[2] * inv[6],
        r[0] * inv[1] + r[1] * inv[4] + r[2] * inv[7],
        r[0] * inv[2] + r[1] * inv[5] + r[2] * inv[8],
    ];
    for (axis, sc) in s.iter_mut().enumerate() {
        if pcell.pbc[axis] {
            *sc = sc.rem_euclid(1.0);
        }
    }
    let h = &pcell.h;
    [
        (s[0] * h[0] + s[1] * h[3] + s[2] * h[6]) as f32,
        (s[0] * h[1] + s[1] * h[4] + s[2] * h[7]) as f32,
        (s[0] * h[2] + s[1] * h[5] + s[2] * h[8]) as f32,
    ]
}

fn interpolate_arm_hermite_f64(
    archive: &UnifiedLptrajArchive,
    arm_frames: &[UnifiedLptrajKeyframe],
    step: f64,
) -> InterpolatedArmState {
    let n = archive.header.n_atoms as usize;
    if arm_frames.is_empty() {
        return archive.interpolate_arm(arm_frames, step.round() as u64);
    }
    let first_step = arm_frames[0].step as f64;
    let last_idx = arm_frames.len() - 1;
    let last_step = arm_frames[last_idx].step as f64;
    if arm_frames.len() == 1 || step <= first_step {
        return archive.interpolate_arm(arm_frames, arm_frames[0].step);
    }
    if step >= last_step {
        return archive.interpolate_arm(arm_frames, arm_frames[last_idx].step);
    }

    let hi = arm_frames
        .partition_point(|kf| (kf.step as f64) <= step)
        .clamp(1, last_idx);
    let lo = hi - 1;
    let s0 = arm_frames[lo].step as f64;
    let s1 = arm_frames[hi].step as f64;
    let dt01 = (s1 - s0).max(1e-9);
    let t = ((step - s0) / dt01).clamp(0.0, 1.0) as f32;
    if t <= 1e-6 {
        return archive.interpolate_arm(arm_frames, arm_frames[lo].step);
    }
    if t >= 1.0 - 1e-6 {
        return archive.interpolate_arm(arm_frames, arm_frames[hi].step);
    }

    let kf0 = &arm_frames[lo];
    let kf1 = &arm_frames[hi];
    let c0 = kf0.cell.unwrap_or(archive.cell0);
    let c1 = kf1.cell.unwrap_or(archive.cell0);
    let mut cell = [0.0_f32; 9];
    for ((dst, &a), &b) in cell.iter_mut().zip(c0.iter()).zip(c1.iter()) {
        *dst = a + t * (b - a);
    }
    let pcell = lupine_atomistic::PeriodicCell::from_row_major_f32(&cell, archive.header.pbc_mask);

    let idx_m1 = lo.saturating_sub(1);
    let idx_p2 = (hi + 1).min(last_idx);
    let pos_m1 = archive.resolved_keyframe_positions(arm_frames, idx_m1);
    let pos_0 = archive.resolved_keyframe_positions(arm_frames, lo);
    let pos_1 = archive.resolved_keyframe_positions(arm_frames, hi);
    let pos_2 = archive.resolved_keyframe_positions(arm_frames, idx_p2);

    let s_m1 = arm_frames[idx_m1].step as f64;
    let s_p2 = arm_frames[idx_p2].step as f64;
    let w0 = if lo > idx_m1 && s1 > s_m1 {
        (dt01 / (s1 - s_m1)).clamp(0.0, 1.5) as f32
    } else {
        0.5_f32
    };
    let w1 = if idx_p2 > hi && s_p2 > s0 {
        (dt01 / (s_p2 - s0)).clamp(0.0, 1.5) as f32
    } else {
        0.5_f32
    };

    let t2 = t * t;
    let t3 = t2 * t;
    let h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
    let h10 = t3 - 2.0 * t2 + t;
    let h01 = -2.0 * t3 + 3.0 * t2;
    let h11 = t3 - t2;

    let mut positions = Vec::with_capacity(n);
    for i in 0..n {
        let p0 = pos_0[i];
        let p1_raw = pos_1[i];
        let allow_unwrap = pcell.has_active_pbc()
            && is_wrapped_inside_cell(&pcell, p0)
            && is_wrapped_inside_cell(&pcell, p1_raw);
        let (d01, wrapped_01) = unwrap_step_delta(&pcell, p0, p1_raw, allow_unwrap);
        let p1 = [p0[0] + d01[0], p0[1] + d01[1], p0[2] + d01[2]];

        let m0 = if lo > idx_m1 {
            let (dm10, _) = unwrap_step_delta(&pcell, pos_m1[i], p0, allow_unwrap);
            let pm1 = [p0[0] - dm10[0], p0[1] - dm10[1], p0[2] - dm10[2]];
            [
                w0 * (p1[0] - pm1[0]),
                w0 * (p1[1] - pm1[1]),
                w0 * (p1[2] - pm1[2]),
            ]
        } else {
            d01
        };

        let m1 = if idx_p2 > hi {
            let (d12, _) = unwrap_step_delta(&pcell, p1_raw, pos_2[i], allow_unwrap);
            let p2 = [p1[0] + d12[0], p1[1] + d12[1], p1[2] + d12[2]];
            [
                w1 * (p2[0] - p0[0]),
                w1 * (p2[1] - p0[1]),
                w1 * (p2[2] - p0[2]),
            ]
        } else {
            d01
        };

        let interp = [
            h00 * p0[0] + h10 * m0[0] + h01 * p1[0] + h11 * m1[0],
            h00 * p0[1] + h10 * m0[1] + h01 * p1[1] + h11 * m1[1],
            h00 * p0[2] + h10 * m0[2] + h01 * p1[2] + h11 * m1[2],
        ];
        positions.push(if wrapped_01 {
            wrap_point_into_cell(&pcell, interp)
        } else {
            interp
        });
    }

    let mut t4_df = vec![[0.0_f32; 3]; n];
    if let (Some(df0), Some(df1)) = (&kf0.t4_df, &kf1.t4_df) {
        let m0 = kf0.f_t4_max_ev_a / 127.0;
        let m1 = kf1.f_t4_max_ev_a / 127.0;
        for (i, slot) in t4_df.iter_mut().enumerate() {
            for (c, slot_c) in slot.iter_mut().enumerate() {
                let k = 3 * i + c;
                let v0 = f32::from(df0[k]) * m0;
                let v1 = f32::from(df1[k]) * m1;
                *slot_c = v0 + t * (v1 - v0);
            }
        }
    }

    let mut calm_gamma = vec![0.0_f32; n];
    if let (Some(cm0), Some(cm1)) = (&kf0.calm_milli, &kf1.calm_milli) {
        for (slot, (&g0_raw, &g1_raw)) in calm_gamma.iter_mut().zip(cm0.iter().zip(cm1.iter())) {
            let g0 = f32::from(g0_raw) * 0.001;
            let g1 = f32::from(g1_raw) * 0.001;
            *slot = g0 + t * (g1 - g0);
        }
    }

    let mut force_mag_ev_a = vec![0.0_f32; n];
    if let (Some(fm0), Some(fm1)) = (&kf0.force_mag_q8, &kf1.force_mag_q8) {
        let sc0 = kf0.f_mag_max_ev_a / 255.0;
        let sc1 = kf1.f_mag_max_ev_a / 255.0;
        for (slot, (&q0, &q1)) in force_mag_ev_a.iter_mut().zip(fm0.iter().zip(fm1.iter())) {
            let v0 = f32::from(q0) * sc0;
            let v1 = f32::from(q1) * sc1;
            *slot = v0 + t * (v1 - v0);
        }
    }

    let hero = archive.hero_atom_index.min(n.saturating_sub(1));
    let trail_stride = ((lo + 1) / 256).max(1);
    let mut hero_trail = Vec::with_capacity(((lo + 1) / trail_stride) + 4);
    let mut t_idx = 0_usize;
    while t_idx <= lo {
        let kf_pos = archive.resolved_keyframe_positions(arm_frames, t_idx);
        if let Some(&hp) = kf_pos.get(hero) {
            hero_trail.push(hp);
        }
        t_idx += trail_stride;
    }
    if !lo.is_multiple_of(trail_stride)
        && let Some(&hp) = pos_0.get(hero)
    {
        hero_trail.push(hp);
    }
    if let Some(&cur_hp) = positions.get(hero) {
        hero_trail.push(cur_hp);
    }

    InterpolatedArmState {
        step: step.round() as u64,
        sim_time_fs: kf0.sim_time_fs + f64::from(t) * (kf1.sim_time_fs - kf0.sim_time_fs),
        positions,
        cell,
        t4_df,
        calm_gamma,
        force_mag_ev_a,
        hero_trail,
    }
}

// ---------------------------------------------------------------------------
// 4D Observatory Topology, Phase Classifier, Colormaps, Supercells & Metrology
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DefectRole {
    BulkLattice = 0,
    DisplacedShell = 1,
    Interstitial = 2,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct VacancySite {
    pub site_index: usize,
    pub position: [f32; 3],
    pub ref_atomic_number: u8,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WignerSeitzAnalysis {
    pub roles: Vec<DefectRole>,
    pub nearest_site: Vec<usize>,
    pub site_occupancy: Vec<u16>,
    pub vacancies: Vec<VacancySite>,
    pub interstitial_atoms: Vec<usize>,
}

/// O(N) Wigner–Seitz defect occupancy analysis under 27-image triclinic MIC.
pub fn analyze_wigner_seitz(
    ref_cell: &lupine_atomistic::PeriodicCell,
    ref_z: &[u8],
    ref_pos: &[[f32; 3]],
    cur_cell: &lupine_atomistic::PeriodicCell,
    cur_pos: &[[f32; 3]],
) -> WignerSeitzAnalysis {
    let n_ref = ref_pos.len().min(ref_z.len());
    let n_cur = cur_pos.len();
    if n_ref == 0 || n_cur == 0 {
        return WignerSeitzAnalysis {
            roles: vec![DefectRole::BulkLattice; n_cur],
            nearest_site: vec![0; n_cur],
            site_occupancy: vec![0; n_ref],
            vacancies: Vec::new(),
            interstitial_atoms: Vec::new(),
        };
    }

    // Estimate first-neighbor spacing r_nn from first <= 32 reference atoms
    let sample_ref = n_ref.min(32);
    let mut nn_sum = 0.0_f64;
    let mut nn_cnt = 0_usize;
    for (i, &pa) in ref_pos[..sample_ref].iter().enumerate() {
        let mut best_d2 = f64::INFINITY;
        for (j, &pb) in ref_pos[..n_ref].iter().enumerate() {
            if i == j {
                continue;
            }
            let d = ref_cell.mic_delta(pa, pb);
            let d2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
            if d2 > 1e-8 && d2 < best_d2 {
                best_d2 = d2;
            }
        }
        if best_d2.is_finite() {
            nn_sum += best_d2.sqrt();
            nn_cnt += 1;
        }
    }
    let r_nn = if nn_cnt > 0 {
        (nn_sum / (nn_cnt as f64)).clamp(1.4, 4.2)
    } else {
        2.55
    };
    let disp_shell_thresh = 0.35 * r_nn;

    // Map current fractional coordinates into reference cell if deforming
    let map_to_ref = |pt: [f32; 3]| -> [f32; 3] {
        if let (Some(cur_inv), true) = (cur_cell.h_inv, ref_cell.h_inv.is_some()) {
            let r = [f64::from(pt[0]), f64::from(pt[1]), f64::from(pt[2])];
            let s = [
                r[0] * cur_inv[0] + r[1] * cur_inv[3] + r[2] * cur_inv[6],
                r[0] * cur_inv[1] + r[1] * cur_inv[4] + r[2] * cur_inv[7],
                r[0] * cur_inv[2] + r[1] * cur_inv[5] + r[2] * cur_inv[8],
            ];
            let h = &ref_cell.h;
            [
                (s[0] * h[0] + s[1] * h[3] + s[2] * h[6]) as f32,
                (s[0] * h[1] + s[1] * h[4] + s[2] * h[7]) as f32,
                (s[0] * h[2] + s[1] * h[5] + s[2] * h[8]) as f32,
            ]
        } else {
            pt
        }
    };

    let mut nearest_site = vec![0_usize; n_cur];
    let mut nearest_dist = vec![0.0_f64; n_cur];
    let mut site_occupancy = vec![0_u16; n_ref];

    for (i, &cp) in cur_pos.iter().enumerate() {
        let mapped = map_to_ref(cp);
        // Fast check of same-index site first (0-cost when undisturbed!)
        let mut best_s = i.min(n_ref - 1);
        let d_self = ref_cell.mic_delta(ref_pos[best_s], mapped);
        let mut best_d2 = d_self[0] * d_self[0] + d_self[1] * d_self[1] + d_self[2] * d_self[2];

        // If within 0.45 * r_nn of Voronoi center, Voronoi theorem guarantees `best_s` is nearest!
        let voronoi_safe_r2 = (0.45 * r_nn) * (0.45 * r_nn);
        if best_d2 > voronoi_safe_r2 {
            for (s, &rp) in ref_pos[..n_ref].iter().enumerate() {
                let d = ref_cell.mic_delta(rp, mapped);
                let d2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
                if d2 < best_d2 {
                    best_d2 = d2;
                    best_s = s;
                }
            }
        }
        nearest_site[i] = best_s;
        nearest_dist[i] = best_d2.sqrt();
        site_occupancy[best_s] = site_occupancy[best_s].saturating_add(1);
    }

    let mut vacancies = Vec::new();
    for (s, &occ) in site_occupancy.iter().enumerate() {
        if occ == 0 {
            vacancies.push(VacancySite {
                site_index: s,
                position: ref_pos[s],
                ref_atomic_number: ref_z[s],
            });
        }
    }

    let mut roles = Vec::with_capacity(n_cur);
    let mut interstitial_atoms = Vec::new();
    for (i, (&s, &dist)) in nearest_site.iter().zip(nearest_dist.iter()).enumerate() {
        if site_occupancy[s] >= 2 {
            roles.push(DefectRole::Interstitial);
            interstitial_atoms.push(i);
        } else if dist > disp_shell_thresh {
            roles.push(DefectRole::DisplacedShell);
        } else {
            roles.push(DefectRole::BulkLattice);
        }
    }

    WignerSeitzAnalysis {
        roles,
        nearest_site,
        site_occupancy,
        vacancies,
        interstitial_atoms,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CrystalPhase {
    Fcc = 0,
    Hcp = 1,
    Bcc = 2,
    Icosahedral = 3,
    DiamondTetra = 4,
    Disordered = 5,
}

impl CrystalPhase {
    pub const ALL: [Self; 6] = [
        Self::Fcc,
        Self::Hcp,
        Self::Bcc,
        Self::Icosahedral,
        Self::DiamondTetra,
        Self::Disordered,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Fcc => "FCC",
            Self::Hcp => "HCP",
            Self::Bcc => "BCC",
            Self::Icosahedral => "ICO",
            Self::DiamondTetra => "Diamond",
            Self::Disordered => "Disordered",
        }
    }

    pub fn color(self) -> Rgba {
        match self {
            Self::Fcc => rgb(0x2dd4aa),
            Self::Hcp => rgb(0xff9f5a),
            Self::Bcc => rgb(0x4cb5f5),
            Self::Icosahedral => rgb(0xf5cb5c),
            Self::DiamondTetra => rgb(0x9ef0c8),
            Self::Disordered => rgb(0xc77dff),
        }
    }
}

/// Adaptive Ackland–Jones / bond-angle local crystal phase classifier under 27-image triclinic MIC.
pub fn classify_crystal_phases(
    cell: &lupine_atomistic::PeriodicCell,
    positions: &[[f32; 3]],
) -> Vec<CrystalPhase> {
    let n = positions.len();
    if n < 5 {
        return vec![CrystalPhase::Disordered; n];
    }

    let mut adj: Vec<Vec<(f32, [f32; 3])>> = vec![Vec::with_capacity(16); n];
    cell.for_each_pair_within_cutoff(positions, 4.35, |i, j, dist_a, mic, _| {
        if dist_a > 0.35 {
            let d = dist_a as f32;
            let inv = 1.0 / d;
            let u = [
                (mic[0] as f32) * inv,
                (mic[1] as f32) * inv,
                (mic[2] as f32) * inv,
            ];
            adj[i].push((d, u));
            adj[j].push((d, [-u[0], -u[1], -u[2]]));
        }
    });

    let mut phases = Vec::with_capacity(n);
    for nbrs in &mut adj {
        nbrs.sort_by(|a, b| a.0.total_cmp(&b.0));
        if nbrs.len() < 4 {
            phases.push(CrystalPhase::Disordered);
            continue;
        }
        let d0 = nbrs[0].0.max(0.5);

        // 1. Check 4-coordinated Diamond / Tetrahedral (cos θ ≈ -1/3, gap before 5th neighbor)
        let n_shell1 = nbrs.iter().take_while(|&&(d, _)| d <= d0 * 1.18).count();
        if n_shell1 == 4 && (nbrs.len() == 4 || nbrs[4].0 > d0 * 1.32) {
            let mut tetra_pairs = 0_usize;
            for a in 0..4 {
                for b in (a + 1)..4 {
                    let c = dot3(nbrs[a].1, nbrs[b].1);
                    if (-0.56..=-0.12).contains(&c) {
                        tetra_pairs += 1;
                    }
                }
            }
            if tetra_pairs >= 5 {
                phases.push(CrystalPhase::DiamondTetra);
                continue;
            }
        }

        if nbrs.len() < 12 {
            phases.push(CrystalPhase::Disordered);
            continue;
        }

        // 2. Check 14-neighbor BCC (8 inner at a*sqrt(3)/2 + 6 outer at a -> ratio ~ 1.1547)
        if nbrs.len() >= 14 {
            let r_inner = nbrs[7].0 / d0;
            let r_outer0 = nbrs[8].0 / d0;
            let r_outer5 = nbrs[13].0 / d0;
            if r_inner <= 1.11 && (1.08..=1.27).contains(&r_outer0) && r_outer5 <= 1.30 {
                let mut lin14 = 0_usize;
                for a in 0..14 {
                    for b in (a + 1)..14 {
                        if dot3(nbrs[a].1, nbrs[b].1) < -0.92 {
                            lin14 += 1;
                        }
                    }
                }
                if lin14 >= 6 {
                    phases.push(CrystalPhase::Bcc);
                    continue;
                }
            }
        }

        // 3. 12-neighbor close-packed (FCC vs HCP vs Icosahedral)
        if nbrs[11].0 / d0 <= 1.18 {
            let mut n_180 = 0_usize;
            let mut n_90 = 0_usize;
            let mut n_ico = 0_usize;
            for a in 0..12 {
                for b in (a + 1)..12 {
                    let c = dot3(nbrs[a].1, nbrs[b].1);
                    if c < -0.925 {
                        n_180 += 1;
                    } else if c.abs() < 0.16 {
                        n_90 += 1;
                    } else if (-0.54..=-0.34).contains(&c) {
                        n_ico += 1;
                    }
                }
            }
            if n_180 >= 5 && n_90 == 0 && n_ico >= 18 {
                phases.push(CrystalPhase::Icosahedral);
            } else if n_180 >= 5 {
                phases.push(CrystalPhase::Fcc);
            } else if (2..=4).contains(&n_180) && n_90 >= 6 {
                phases.push(CrystalPhase::Hcp);
            } else {
                phases.push(CrystalPhase::Disordered);
            }
        } else {
            phases.push(CrystalPhase::Disordered);
        }
    }

    phases
}

pub fn defect_role_color(role: DefectRole) -> Rgba {
    match role {
        DefectRole::BulkLattice => rgb(0x617d7e),
        DefectRole::DisplacedShell => rgb(0xffb16f),
        DefectRole::Interstitial => rgb(0xe84a27),
    }
}

fn lerp_lut(lut: &[[u8; 3]], t: f32) -> Rgba {
    let clamped = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let max_idx = (lut.len() - 1) as f32;
    let scaled = clamped * max_idx;
    let i0 = (scaled.floor() as usize).min(lut.len() - 1);
    let i1 = (i0 + 1).min(lut.len() - 1);
    let f = scaled - (i0 as f32);
    let c0 = lut[i0];
    let c1 = lut[i1];
    Rgba {
        r: (f32::from(c0[0]) + f * (f32::from(c1[0]) - f32::from(c0[0]))) / 255.0,
        g: (f32::from(c0[1]) + f * (f32::from(c1[1]) - f32::from(c0[1]))) / 255.0,
        b: (f32::from(c0[2]) + f * (f32::from(c1[2]) - f32::from(c0[2]))) / 255.0,
        a: 1.0,
    }
}

const TURBO_LUT: [[u8; 3]; 9] = [
    [48, 18, 59],
    [70, 107, 227],
    [40, 188, 235],
    [50, 242, 152],
    [164, 252, 60],
    [238, 207, 58],
    [251, 126, 33],
    [208, 47, 5],
    [122, 4, 3],
];

const INFERNO_LUT: [[u8; 3]; 9] = [
    [4, 3, 20],
    [44, 11, 84],
    [101, 21, 110],
    [159, 42, 99],
    [212, 72, 66],
    [245, 125, 21],
    [250, 185, 39],
    [246, 235, 117],
    [252, 255, 164],
];

const VIRIDIS_LUT: [[u8; 3]; 9] = [
    [68, 1, 84],
    [71, 44, 122],
    [59, 81, 139],
    [44, 113, 142],
    [33, 144, 141],
    [39, 173, 129],
    [92, 200, 99],
    [170, 220, 50],
    [253, 231, 37],
];

const CIVIDIS_LUT: [[u8; 3]; 9] = [
    [0, 32, 77],
    [26, 56, 108],
    [65, 78, 108],
    [97, 101, 111],
    [127, 124, 117],
    [159, 150, 118],
    [194, 178, 109],
    [228, 207, 91],
    [253, 234, 69],
];

/// Map a scalar or categorical value into an `Rgba` color across all 8 Observatory modes.
pub fn map_observatory_colormap(
    mode: ColormapMode,
    value: f32,
    min_val: f32,
    max_val: f32,
    fallback: Rgba,
) -> Rgba {
    match mode {
        ColormapMode::Species => fallback,
        ColormapMode::CrystalPhase => match (value.round() as i32).clamp(0, 5) {
            0 => CrystalPhase::Fcc.color(),
            1 => CrystalPhase::Hcp.color(),
            2 => CrystalPhase::Bcc.color(),
            3 => CrystalPhase::Icosahedral.color(),
            4 => CrystalPhase::DiamondTetra.color(),
            _ => CrystalPhase::Disordered.color(),
        },
        ColormapMode::WignerSeitz => match (value.round() as i32).clamp(0, 3) {
            0 => defect_role_color(DefectRole::BulkLattice),
            1 => defect_role_color(DefectRole::DisplacedShell),
            2 => defect_role_color(DefectRole::Interstitial),
            _ => rgb(0x79e6c2),
        },
        ColormapMode::CalmGamma
        | ColormapMode::T4Force
        | ColormapMode::Displacement
        | ColormapMode::ForceMag
        | ColormapMode::Coordination => {
            let span = (max_val - min_val).max(1e-6);
            let t = ((value - min_val) / span).clamp(0.0, 1.0);
            match mode {
                ColormapMode::CalmGamma => lerp_lut(&TURBO_LUT, t),
                ColormapMode::T4Force => lerp_lut(&INFERNO_LUT, t),
                ColormapMode::Displacement | ColormapMode::ForceMag => lerp_lut(&VIRIDIS_LUT, t),
                ColormapMode::Coordination => lerp_lut(&CIVIDIS_LUT, t),
                _ => fallback,
            }
        }
    }
}

pub fn compute_histogram_16(values: &[f32], min_val: f32, max_val: f32) -> [f32; 16] {
    let mut bins = [0.0_f32; 16];
    if values.is_empty() {
        return bins;
    }
    let span = (max_val - min_val).max(1e-6);
    for &v in values {
        if v.is_finite() {
            let idx = (((v - min_val) / span) * 16.0).floor() as isize;
            bins[idx.clamp(0, 15) as usize] += 1.0;
        }
    }
    let peak = bins.iter().copied().fold(0.0_f32, f32::max).max(1.0);
    for b in &mut bins {
        *b /= peak;
    }
    bins
}

#[derive(Clone, Debug, PartialEq)]
pub struct SupercellExpansion {
    pub cell: [f32; 9],
    pub ghost_images: Vec<(usize, [f32; 3])>,
    pub replicated_atoms: Vec<(usize, [f32; 3])>,
}

/// Expand periodic primary positions for `1x1x1`, `ghost_shell` (within `3.2 Å` of periodic faces),
/// or `2x2x2` supercell rendering.
pub fn expand_periodic_supercell(
    mode: SupercellMode,
    cell: &[f32; 9],
    pbc_mask: u16,
    positions: &[[f32; 3]],
) -> SupercellExpansion {
    if mode == SupercellMode::Unit1x1x1 || pbc_mask == 0 {
        return SupercellExpansion {
            cell: *cell,
            ghost_images: Vec::new(),
            replicated_atoms: Vec::new(),
        };
    }
    let pcell = lupine_atomistic::PeriodicCell::from_row_major_f32(cell, pbc_mask);
    if !pcell.has_active_pbc() {
        return SupercellExpansion {
            cell: *cell,
            ghost_images: Vec::new(),
            replicated_atoms: Vec::new(),
        };
    }
    let va = [cell[0], cell[1], cell[2]];
    let vb = [cell[3], cell[4], cell[5]];
    let vc = [cell[6], cell[7], cell[8]];

    match mode {
        SupercellMode::Unit1x1x1 => unreachable!(),
        SupercellMode::Super2x2x2 => {
            let rx = if pcell.pbc[0] { 0..=1 } else { 0..=0 };
            let ry = if pcell.pbc[1] { 0..=1 } else { 0..=0 };
            let rz = if pcell.pbc[2] { 0..=1 } else { 0..=0 };
            let mut replicated = Vec::new();
            for ix in rx {
                for iy in ry.clone() {
                    for iz in rz.clone() {
                        if ix == 0 && iy == 0 && iz == 0 {
                            continue;
                        }
                        let sx = ix as f32;
                        let sy = iy as f32;
                        let sz = iz as f32;
                        let shift = [
                            sx * va[0] + sy * vb[0] + sz * vc[0],
                            sx * va[1] + sy * vb[1] + sz * vc[1],
                            sx * va[2] + sy * vb[2] + sz * vc[2],
                        ];
                        for (idx, &p) in positions.iter().enumerate() {
                            replicated
                                .push((idx, [p[0] + shift[0], p[1] + shift[1], p[2] + shift[2]]));
                        }
                    }
                }
            }
            let m0 = if pcell.pbc[0] { 2.0 } else { 1.0 };
            let m1 = if pcell.pbc[1] { 2.0 } else { 1.0 };
            let m2 = if pcell.pbc[2] { 2.0 } else { 1.0 };
            let cell2 = [
                va[0] * m0,
                va[1] * m0,
                va[2] * m0,
                vb[0] * m1,
                vb[1] * m1,
                vb[2] * m1,
                vc[0] * m2,
                vc[1] * m2,
                vc[2] * m2,
            ];
            SupercellExpansion {
                cell: cell2,
                ghost_images: Vec::new(),
                replicated_atoms: replicated,
            }
        }
        SupercellMode::GhostShell => {
            let Some(ref inv) = pcell.h_inv else {
                return SupercellExpansion {
                    cell: *cell,
                    ghost_images: Vec::new(),
                    replicated_atoms: Vec::new(),
                };
            };
            let shell_a = 3.2_f64;
            let ds = [
                if pcell.perp_widths_a[0] > 1e-6 {
                    (shell_a / pcell.perp_widths_a[0]).min(0.48)
                } else {
                    0.0
                },
                if pcell.perp_widths_a[1] > 1e-6 {
                    (shell_a / pcell.perp_widths_a[1]).min(0.48)
                } else {
                    0.0
                },
                if pcell.perp_widths_a[2] > 1e-6 {
                    (shell_a / pcell.perp_widths_a[2]).min(0.48)
                } else {
                    0.0
                },
            ];
            let mut ghosts = Vec::new();
            let cap = 1_200_usize;
            'atoms: for (idx, &p) in positions.iter().enumerate() {
                let r = [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])];
                let s = [
                    (r[0] * inv[0] + r[1] * inv[3] + r[2] * inv[6]).rem_euclid(1.0),
                    (r[0] * inv[1] + r[1] * inv[4] + r[2] * inv[7]).rem_euclid(1.0),
                    (r[0] * inv[2] + r[1] * inv[5] + r[2] * inv[8]).rem_euclid(1.0),
                ];
                let dx_opts = if !pcell.pbc[0] {
                    &[0_i32][..]
                } else if s[0] < ds[0] {
                    &[0, 1][..]
                } else if s[0] > 1.0 - ds[0] {
                    &[-1, 0][..]
                } else {
                    &[0][..]
                };
                let dy_opts = if !pcell.pbc[1] {
                    &[0_i32][..]
                } else if s[1] < ds[1] {
                    &[0, 1][..]
                } else if s[1] > 1.0 - ds[1] {
                    &[-1, 0][..]
                } else {
                    &[0][..]
                };
                let dz_opts = if !pcell.pbc[2] {
                    &[0_i32][..]
                } else if s[2] < ds[2] {
                    &[0, 1][..]
                } else if s[2] > 1.0 - ds[2] {
                    &[-1, 0][..]
                } else {
                    &[0][..]
                };

                let h = &pcell.h;
                for &ox in dx_opts {
                    for &oy in dy_opts {
                        for &oz in dz_opts {
                            if ox == 0 && oy == 0 && oz == 0 {
                                continue;
                            }
                            let sx = s[0] + f64::from(ox);
                            let sy = s[1] + f64::from(oy);
                            let sz = s[2] + f64::from(oz);
                            ghosts.push((
                                idx,
                                [
                                    (sx * h[0] + sy * h[3] + sz * h[6]) as f32,
                                    (sx * h[1] + sy * h[4] + sz * h[7]) as f32,
                                    (sx * h[2] + sy * h[5] + sz * h[8]) as f32,
                                ],
                            ));
                            if ghosts.len() >= cap {
                                break 'atoms;
                            }
                        }
                    }
                }
            }
            SupercellExpansion {
                cell: *cell,
                ghost_images: ghosts,
                replicated_atoms: Vec::new(),
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PairMeasurement {
    pub i: usize,
    pub j: usize,
    pub distance_a: f64,
    pub mic_delta: [f64; 3],
    pub crosses_pbc: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AngleMeasurement {
    pub a: usize,
    pub vertex_b: usize,
    pub c: usize,
    pub angle_deg: f64,
    pub arm_ba_a: f64,
    pub arm_bc_a: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DihedralMeasurement {
    pub a: usize,
    pub b: usize,
    pub c: usize,
    pub d: usize,
    pub dihedral_deg: f64,
}

pub fn measure_pair_mic(
    cell: &lupine_atomistic::PeriodicCell,
    positions: &[[f32; 3]],
    i: usize,
    j: usize,
) -> Option<PairMeasurement> {
    let &pi = positions.get(i)?;
    let &pj = positions.get(j)?;
    let (mic, crosses_pbc) = cell.mic_delta_f64_with_pbc(
        [f64::from(pi[0]), f64::from(pi[1]), f64::from(pi[2])],
        [f64::from(pj[0]), f64::from(pj[1]), f64::from(pj[2])],
    );
    let distance_a = (mic[0] * mic[0] + mic[1] * mic[1] + mic[2] * mic[2]).sqrt();
    Some(PairMeasurement {
        i,
        j,
        distance_a,
        mic_delta: mic,
        crosses_pbc,
    })
}

pub fn measure_angle_mic(
    cell: &lupine_atomistic::PeriodicCell,
    positions: &[[f32; 3]],
    a: usize,
    vertex_b: usize,
    c: usize,
) -> Option<AngleMeasurement> {
    let &pa = positions.get(a)?;
    let &pb = positions.get(vertex_b)?;
    let &pc = positions.get(c)?;
    let u = cell.mic_delta(pb, pa);
    let v = cell.mic_delta(pb, pc);
    let lu = (u[0] * u[0] + u[1] * u[1] + u[2] * u[2]).sqrt();
    let lv = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if lu <= 1e-12 || lv <= 1e-12 {
        return None;
    }
    let cos_th = ((u[0] * v[0] + u[1] * v[1] + u[2] * v[2]) / (lu * lv)).clamp(-1.0, 1.0);
    Some(AngleMeasurement {
        a,
        vertex_b,
        c,
        angle_deg: cos_th.acos().to_degrees(),
        arm_ba_a: lu,
        arm_bc_a: lv,
    })
}

pub fn measure_dihedral_mic(
    cell: &lupine_atomistic::PeriodicCell,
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
    let l2 = (b2[0] * b2[0] + b2[1] * b2[1] + b2[2] * b2[2]).sqrt();
    if l2 <= 1e-12 {
        return None;
    }
    let b2_hat = [b2[0] / l2, b2[1] / l2, b2[2] / l2];
    let cross64 = |u: [f64; 3], v: [f64; 3]| {
        [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ]
    };
    let n1 = cross64(b1, b2);
    let n2 = cross64(b2, b3);
    let n1_len = (n1[0] * n1[0] + n1[1] * n1[1] + n1[2] * n1[2]).sqrt();
    let n2_len = (n2[0] * n2[0] + n2[1] * n2[1] + n2[2] * n2[2]).sqrt();
    if n1_len <= 1e-12 || n2_len <= 1e-12 {
        return None;
    }
    let m1 = cross64(n1, b2_hat);
    let x = n1[0] * n2[0] + n1[1] * n2[1] + n1[2] * n2[2];
    let y = m1[0] * n2[0] + m1[1] * n2[1] + m1[2] * n2[2];
    Some(DihedralMeasurement {
        a,
        b,
        c,
        d,
        dihedral_deg: y.atan2(x).to_degrees(),
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct RdfCurve {
    pub r_centers_a: Vec<f64>,
    pub g_total: Vec<f64>,
    pub running_cn: Vec<f64>,
    pub first_peak_r_a: f64,
    pub first_peak_g: f64,
    pub zbl_floor_a: f64,
}

/// Compute radial distribution function `g(r)` under 27-image triclinic MIC with periodic shell density normalization.
pub fn compute_rdf_curve(
    cell: &lupine_atomistic::PeriodicCell,
    positions: &[[f32; 3]],
    r_max_a: f64,
    n_bins: usize,
) -> RdfCurve {
    let bins = n_bins.clamp(8, 256);
    let r_max = r_max_a.clamp(2.5, 10.0);
    let dr = r_max / (bins as f64);
    let r_centers_a: Vec<f64> = (0..bins).map(|k| (k as f64 + 0.5) * dr).collect();
    let n = positions.len();
    if n < 2 {
        return RdfCurve {
            r_centers_a,
            g_total: vec![0.0; bins],
            running_cn: vec![0.0; bins],
            first_peak_r_a: 0.0,
            first_peak_g: 0.0,
            zbl_floor_a: 0.95,
        };
    }

    let mut counts = vec![0.0_f64; bins];
    cell.for_each_pair_within_cutoff(positions, r_max, |_, _, dist_a, _, _| {
        if dist_a > 1e-6 && dist_a < r_max {
            let b = ((dist_a / dr).floor() as usize).min(bins - 1);
            counts[b] += 2.0; // both i->j and j->i
        }
    });

    let vol = if cell.volume_a3 > 1.0 {
        cell.volume_a3
    } else {
        (4.0 / 3.0) * std::f64::consts::PI * r_max.powi(3)
    };
    let rho = (n as f64) / vol;
    let mut g_total = Vec::with_capacity(bins);
    let mut running_cn = Vec::with_capacity(bins);
    let mut cum_neighbors = 0.0_f64;
    let mut first_peak_r_a = 0.0_f64;
    let mut first_peak_g = 0.0_f64;

    for (k, &c) in counts.iter().enumerate() {
        let r_lo = (k as f64) * dr;
        let r_hi = r_lo + dr;
        let shell_vol = (4.0 / 3.0) * std::f64::consts::PI * (r_hi.powi(3) - r_lo.powi(3));
        let avg_neighbors = c / (n as f64);
        cum_neighbors += avg_neighbors;
        let ideal = (rho * shell_vol).max(1e-12);
        let g = avg_neighbors / ideal;
        if g > first_peak_g && r_centers_a[k] <= 4.2 {
            first_peak_g = g;
            first_peak_r_a = r_centers_a[k];
        }
        g_total.push(g);
        running_cn.push(cum_neighbors);
    }

    RdfCurve {
        r_centers_a,
        g_total,
        running_cn,
        first_peak_r_a,
        first_peak_g,
        zbl_floor_a: 0.95,
    }
}

/// Extract time-integrated mobile-ion (`Li`/`Na`/`H`/`F`, or top-mobility defect atoms) worldlines
/// across an [`LptrajArchive`] for 2.5D percolation channel contour rendering.
pub fn sample_ion_percolation_waypoints(archive: &LptrajArchive) -> Vec<Vec<[f32; 3]>> {
    let frames = &archive.inner.active_frames;
    let n = archive.atomic_numbers.len();
    if frames.is_empty() || n == 0 {
        return Vec::new();
    }
    let mobile_species = |z: u8| matches!(z, 1 | 3 | 9 | 11 | 19 | 29);
    let mut selected: Vec<usize> = archive
        .atomic_numbers
        .iter()
        .enumerate()
        .filter_map(|(i, &z)| (z == 3 || z == 11 || z == 1 || z == 9).then_some(i))
        .take(24)
        .collect();

    let first_pos = archive.inner.resolved_keyframe_positions(frames, 0);
    let last_pos = archive
        .inner
        .resolved_keyframe_positions(frames, frames.len() - 1);

    if selected.is_empty() {
        let mut ranked: Vec<(f32, usize)> = (0..n)
            .map(|i| {
                let bonus = if mobile_species(archive.atomic_numbers[i]) {
                    1.15
                } else {
                    1.0
                };
                (dist3(first_pos[i], last_pos[i]) * bonus, i)
            })
            .collect();
        ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
        selected = ranked.into_iter().take(10).map(|(_, i)| i).collect();
    }

    let stride = (frames.len() / 20).max(1);
    let mut tracks = vec![Vec::new(); selected.len()];
    let mut kf_idx = 0_usize;
    while kf_idx < frames.len() {
        let pos = archive.inner.resolved_keyframe_positions(frames, kf_idx);
        for (slot, &atom_idx) in tracks.iter_mut().zip(selected.iter()) {
            if let Some(&p) = pos.get(atom_idx) {
                slot.push(p);
            }
        }
        kf_idx += stride;
    }
    if !(frames.len() - 1).is_multiple_of(stride) {
        for (slot, &atom_idx) in tracks.iter_mut().zip(selected.iter()) {
            if let Some(&p) = last_pos.get(atom_idx) {
                slot.push(p);
            }
        }
    }
    tracks
}

/// Load bundled `.lptraj` bytes for any of the 8 published-literature presets.
pub fn load_bundled_preset_lptraj(preset: LiteraturePreset) -> Option<&'static [u8]> {
    let bytes: &'static [u8] = match preset {
        LiteraturePreset::TorchSimCantorHeaRelax => {
            include_bytes!("../research/trajectories/torchsim-cantor-hea-relax.lptraj")
        }
        LiteraturePreset::TorchSimArgyroditeNeb => {
            include_bytes!("../research/trajectories/torchsim-argyrodite-neb-barrier.lptraj")
        }
        LiteraturePreset::TorchSimVanadiumBorn => {
            include_bytes!("../research/trajectories/torchsim-bcc-v-born-elastic.lptraj")
        }
        LiteraturePreset::TorchSimWaterNve => {
            include_bytes!("../research/trajectories/torchsim-water-symplectic-nve.lptraj")
        }
        LiteraturePreset::LammpsCuCascade => {
            include_bytes!("../research/trajectories/lammps-cu-pka-cascade-nve.lptraj")
        }
        LiteraturePreset::LammpsSicZblCascade => {
            include_bytes!("../research/trajectories/lammps-sic-tersoff-zbl-cascade.lptraj")
        }
        LiteraturePreset::LammpsSiSwDivacancy => {
            include_bytes!("../research/trajectories/lammps-si-sw-divacancy-relax.lptraj")
        }
        LiteraturePreset::LammpsFeDumbbellZbl => {
            include_bytes!("../research/trajectories/lammps-fe-dumbbell-zbl-relax.lptraj")
        }
    };
    (!bytes.is_empty()).then_some(bytes)
}

/// Tier C zero-coordinate invariant proxy snapshot when raw coordinates stay
/// on-site and no matching `.lptraj` archive is attached.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RedactedInvariantSnapshot {
    pub step: usize,
    pub comparison_id: String,
    pub system_formula: String,
    pub atom_count: usize,
    pub problem_profile: String,
    pub initial_sha256_prefix24: String,
    pub passive_r_min_a: f64,
    pub active_r_min_a: f64,
    pub zbl_overlap_floor_a: f64,
    pub passive_born_min_eigen_gpa: f64,
    pub active_born_min_eigen_gpa: f64,
    pub passive_t4_erasure_mev: f64,
    pub active_t4_erasure_mev: f64,
    pub calm_gamma: f64,
    pub calm_locked: bool,
}

impl RedactedInvariantSnapshot {
    pub fn from_comparison(comp: &SimulatorComparison, step: usize) -> Self {
        let p = comp.passive_frame_at_or_before(step);
        let a = comp.active_frame_at_or_before(step);
        let sha = comp.doc.initial_structure_commitment_sha256.as_str();
        let prefix = sha[..sha.len().min(24)].to_owned();
        let calm_gamma = a.ood_score.max(p.ood_score);
        Self {
            step,
            comparison_id: comp.doc.comparison_id.clone(),
            system_formula: comp.doc.system_formula.clone(),
            atom_count: comp.doc.atom_count,
            problem_profile: comp.doc.problem_profile.clone(),
            initial_sha256_prefix24: prefix,
            passive_r_min_a: p.r_min_a,
            active_r_min_a: a.r_min_a,
            zbl_overlap_floor_a: 0.95,
            passive_born_min_eigen_gpa: p.born_min_eigen_gpa,
            active_born_min_eigen_gpa: a.born_min_eigen_gpa,
            passive_t4_erasure_mev: p.t4_erasure_mev,
            active_t4_erasure_mev: a.t4_erasure_mev,
            calm_gamma,
            calm_locked: calm_gamma >= CALM_GAMMA_LOCK_THRESHOLD,
        }
    }
}

/// Resolves a `SimulatorComparison` and optional on-site `.lptraj` into Tier A
/// (`BundledPreset`), Tier B (`OnSiteLptraj`), or Tier C (`RedactedInvariant`).
#[derive(Clone, Debug, PartialEq)]
pub enum ResolvedSimulatorTrajectory {
    BundledPreset {
        preset: LiteraturePreset,
        raw_bytes: &'static [u8],
        archive: LptrajArchive,
    },
    OnSiteLptraj {
        label: String,
        raw_bytes: Vec<u8>,
        archive: LptrajArchive,
    },
    RedactedInvariant(RedactedInvariantSnapshot),
}

pub fn resolve_simulator_trajectory(
    comp: &SimulatorComparison,
    step: usize,
    on_site: Option<&(String, Vec<u8>, LptrajArchive)>,
) -> ResolvedSimulatorTrajectory {
    if let Some((label, bytes, archive)) = on_site
        && archive.verify_against_comparison(comp).is_ok()
    {
        return ResolvedSimulatorTrajectory::OnSiteLptraj {
            label: label.clone(),
            raw_bytes: bytes.clone(),
            archive: archive.clone(),
        };
    }

    let candidate_preset = match comp.source_kind {
        SimulatorSourceKind::BundledPreset(p) => Some(p),
        _ => comp
            .doc
            .preset_id
            .as_deref()
            .and_then(LiteraturePreset::from_id)
            .or_else(|| LiteraturePreset::from_id(&comp.doc.comparison_id)),
    };

    if let Some(preset) = candidate_preset
        && let Some(bytes) = load_bundled_preset_lptraj(preset)
        && let Ok(archive) = LptrajArchive::from_bytes(bytes)
        && archive.verify_against_comparison(comp).is_ok()
    {
        return ResolvedSimulatorTrajectory::BundledPreset {
            preset,
            raw_bytes: bytes,
            archive,
        };
    }

    for preset in LiteraturePreset::ALL {
        if let Some(bytes) = load_bundled_preset_lptraj(preset)
            && let Ok(archive) = LptrajArchive::from_bytes(bytes)
            && archive.verify_against_comparison(comp).is_ok()
        {
            return ResolvedSimulatorTrajectory::BundledPreset {
                preset,
                raw_bytes: bytes,
                archive,
            };
        }
    }

    ResolvedSimulatorTrajectory::RedactedInvariant(RedactedInvariantSnapshot::from_comparison(
        comp, step,
    ))
}

// ---------------------------------------------------------------------------
// 2x2x2 Metal C' Orthorhombic Shear & CALM Shield Stage
// ---------------------------------------------------------------------------

/// Paired GPAW PAW `DFT-r²SCAN` $C'$ stiffness anchors (in GPa) across the
/// 15-metal benchmark (`paired_dft_pbe_r2scan_15metal_elastic_anchor.json`).
pub fn dft_r2scan_cprime_anchor_gpa(element: &str) -> Option<f64> {
    match element.trim() {
        "Al" => Some(45.8),
        "Cu" => Some(38.2),
        "Ni" => Some(69.7),
        "Ag" => Some(31.4),
        "Au" => Some(28.4),
        "Pt" => Some(47.8),
        "Pd" => Some(21.3),
        "Pb" => Some(6.7),
        "Fe" => Some(48.1),
        "Cr" => Some(187.2),
        "Mo" => Some(160.9),
        "W" => Some(164.9),
        "V" => Some(55.5),
        "Nb" => Some(79.1),
        "Ta" => Some(39.1),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MetalShearScene {
    pub element: String,
    pub primary_z: u8,
    pub structure: String,
    pub is_bcc: bool,
    pub is_afm_b2: bool,
    pub precision: GeometryPrecision,
    pub a0_angstrom: f64,
    pub shear_delta: f64,
    pub magnify: f64,
    /// Clamped visual deformation parameter `d = shear_delta * magnify`.
    pub visual_d: f64,
    pub cell0: [f32; 9],
    pub sheared_cell: [f32; 9],
    pub atomic_numbers: Vec<u8>,
    /// `+1` / `-1` for `Cr` AFM-B2 spin sublattice, `0` otherwise.
    pub spins: Vec<i8>,
    pub undeformed_pos: Vec<[f32; 3]>,
    pub sheared_pos: Vec<[f32; 3]>,
    pub bonds: Vec<(usize, usize)>,
    pub ref_cprime_gpa: f64,
    pub dft_r2scan_cprime_gpa: Option<f64>,
    pub cprime_fp64_gpa: f64,
    pub cprime_fp32_gpa: f64,
    pub active_cprime_gpa: f64,
    pub max_t4_cprime_error_gpa: f64,
    pub false_born_instabilities_fp32: usize,
    pub calm_gamma: f64,
    pub calm_gamma_limit: f64,
    pub calm_locked: bool,
}

impl MetalShearScene {
    pub fn precision_id(&self) -> &'static str {
        match self.precision {
            CurvaturePrecision::Fp64SubtractFirst => "fp64_subtract_first",
            CurvaturePrecision::Fp32RoundFirst => "fp32_round_first",
        }
    }

    /// Builds a `2×2×2` FCC or BCC (with AFM-B2 spin sublattice on `Cr`) crystal
    /// cell deformed by volume-conserving orthorhombic $C'$ shear
    /// `diag(1 + d, 1 - d, 1 / (1 - d^2))` (`d = shear_delta * magnify`),
    /// computing `FP64` vs `FP32` round-first $C'$ stiffness, `DFT-r²SCAN`
    /// anchor (`55.5 GPa` on `V`), and `CALM γ` lock threshold (`2.5`).
    pub fn from_geometry_element(
        row: &ElementGeometryRow,
        precision: GeometryPrecision,
        shear_delta: f64,
        magnify: f64,
    ) -> Self {
        let is_bcc = row.structure.eq_ignore_ascii_case("bcc");
        let is_afm_b2 = row.element.trim() == "Cr";
        let species = parse_formula_species(&row.element);
        let primary_z = species[0];

        let a0 = row
            .cells
            .first()
            .map(|c| c.raw.a0_angstrom)
            .unwrap_or(if is_bcc { 3.00 } else { 3.62 })
            .clamp(1.5, 12.0);

        let delta = if shear_delta.is_finite() && shear_delta.abs() >= 1e-7 {
            shear_delta
        } else {
            0.0004
        };
        let mag = if magnify.is_finite() { magnify } else { 1.0 };
        let d = (delta * mag).clamp(-0.42, 0.42);
        let sx = 1.0 + d;
        let sy = 1.0 - d;
        let sz = 1.0 / (1.0 - d * d);

        let edge = 2.0 * a0;
        let cell0 = [
            edge as f32,
            0.0,
            0.0,
            0.0,
            edge as f32,
            0.0,
            0.0,
            0.0,
            edge as f32,
        ];
        let sheared_cell = [
            (edge * sx) as f32,
            0.0,
            0.0,
            0.0,
            (edge * sy) as f32,
            0.0,
            0.0,
            0.0,
            (edge * sz) as f32,
        ];

        let basis: &[[f64; 3]] = if is_bcc {
            &[[0.0, 0.0, 0.0], [0.5, 0.5, 0.5]]
        } else {
            &[
                [0.0, 0.0, 0.0],
                [0.0, 0.5, 0.5],
                [0.5, 0.0, 0.5],
                [0.5, 0.5, 0.0],
            ]
        };

        let cap = 8 * basis.len();
        let mut atomic_numbers = Vec::with_capacity(cap);
        let mut spins = Vec::with_capacity(cap);
        let mut undeformed_pos = Vec::with_capacity(cap);
        let mut sheared_pos = Vec::with_capacity(cap);

        let mut site_counter = 0_usize;
        for iz in 0..2 {
            for iy in 0..2 {
                for ix in 0..2 {
                    for (b_idx, b) in basis.iter().enumerate() {
                        let fx = (f64::from(ix) + b[0]) * 0.5;
                        let fy = (f64::from(iy) + b[1]) * 0.5;
                        let fz = (f64::from(iz) + b[2]) * 0.5;

                        let z_atom = species[(b_idx + (ix + iy + iz) as usize) % species.len()];
                        atomic_numbers.push(z_atom);
                        spins.push(if is_afm_b2 {
                            if b_idx == 0 { 1 } else { -1 }
                        } else {
                            0
                        });

                        let ux = (fx * edge) as f32;
                        let uy = (fy * edge) as f32;
                        let uz = (fz * edge) as f32;
                        undeformed_pos.push([ux, uy, uz]);
                        sheared_pos.push([
                            (fx * edge * sx) as f32,
                            (fy * edge * sy) as f32,
                            (fz * edge * sz) as f32,
                        ]);
                        site_counter += 1;
                    }
                }
            }
        }
        let _ = site_counter;

        let bonds = perceive_bonds(&atomic_numbers, &sheared_pos);

        // Evaluate FP64 subtract-first vs FP32 round-first C' second-difference stiffness
        // across the element's cohort models at `delta` (using industrial 5x5x5 supercell scale
        // matching `bcc_vanadium_shear_cprime_ladder` when k <= 4).
        let apc = if is_bcc { 2.0 } else { 4.0 };
        let mut fp64_vals = Vec::new();
        let mut fp32_vals = Vec::new();
        let mut max_t4_err = 0.0_f64;
        let mut false_born_fp32 = 0_usize;

        for cell in &row.cells {
            let k_eval = f64::from(cell.raw.supercell_k.max(5));
            let k3 = k_eval * k_eval * k_eval;
            let n_eval = apc * k3;
            let v0 = cell.raw.a0_angstrom.powi(3) * k3;
            let e0 = n_eval * cell.raw.coh_ev_per_atom;
            let true_cprime = 0.5 * (cell.raw.pred_c11_gpa - cell.raw.pred_c12_gpa);

            // E(+-delta) = E0 + (2 * V0 * C' / EV_PER_A3_TO_GPA) * delta^2
            let de = (2.0 * v0 * true_cprime / EV_PER_A3_TO_GPA) * (delta * delta);
            let e_strained = e0 + de;
            let denom = 4.0 * v0 * delta * delta;

            let cp_64 = (((e_strained - e0) + (e_strained - e0)) / denom) * EV_PER_A3_TO_GPA;

            let e0_f32 = f64::from(e0 as f32);
            let es_f32 = f64::from(e_strained as f32);
            let cp_32 = ((es_f32 - 2.0 * e0_f32 + es_f32) / denom) * EV_PER_A3_TO_GPA;

            let err = (cp_32 - cp_64).abs();
            max_t4_err = max_t4_err.max(err);
            if cp_64 > 0.0 && cp_32 <= 0.0 {
                false_born_fp32 += 1;
            }
            if cell.tier1_born_stable || row.born_stable_models == 0 {
                fp64_vals.push(cp_64);
                fp32_vals.push(cp_32);
            }
        }

        let cprime_fp64_gpa = if fp64_vals.is_empty() {
            row.ref_cprime_gpa
        } else {
            fp64_vals.iter().sum::<f64>() / (fp64_vals.len() as f64)
        };
        let cprime_fp32_gpa = if fp32_vals.is_empty() {
            cprime_fp64_gpa
        } else {
            fp32_vals.iter().sum::<f64>() / (fp32_vals.len() as f64)
        };
        let active_cprime_gpa = match precision {
            CurvaturePrecision::Fp64SubtractFirst => cprime_fp64_gpa,
            CurvaturePrecision::Fp32RoundFirst => cprime_fp32_gpa,
        };

        let base_gamma = 0.36
            + if row.decoupled_ribbon { 0.14 } else { 0.04 }
            + (row.born_refused_models as f64) * 0.03;
        let calm_gamma = base_gamma + 30.0 * delta.abs();
        let calm_locked = calm_gamma >= CALM_GAMMA_LOCK_THRESHOLD;

        Self {
            element: row.element.clone(),
            primary_z,
            structure: row.structure.clone(),
            is_bcc,
            is_afm_b2,
            precision,
            a0_angstrom: a0,
            shear_delta: delta,
            magnify: mag,
            visual_d: d,
            cell0,
            sheared_cell,
            atomic_numbers,
            spins,
            undeformed_pos,
            sheared_pos,
            bonds,
            ref_cprime_gpa: row.ref_cprime_gpa,
            dft_r2scan_cprime_gpa: dft_r2scan_cprime_anchor_gpa(&row.element),
            cprime_fp64_gpa,
            cprime_fp32_gpa,
            active_cprime_gpa,
            max_t4_cprime_error_gpa: max_t4_err,
            false_born_instabilities_fp32: false_born_fp32,
            calm_gamma,
            calm_gamma_limit: CALM_GAMMA_LOCK_THRESHOLD,
            calm_locked,
        }
    }
}

// ---------------------------------------------------------------------------
// Port of lupine-nsh-force-lab Exact i128 Cubic Symmetry Force Projection
// ---------------------------------------------------------------------------

pub type SymVec3 = [i64; 3];
const SYM_MAX_SITES: usize = 200_000;
const SYM_COORD_LIMIT: i64 = 100_000_000_000;
const SYM_MAG_LIMIT: i64 = 1_000_000_000_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SymmetrySite {
    pub species: String,
    pub position: SymVec3,
    pub force_micro: SymVec3,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SymmetryCell {
    pub label: String,
    pub ticks_per_angstrom: i64,
    pub lattice: [SymVec3; 3],
    pub center: SymVec3,
    pub tolerance_micro: i64,
    pub sites: Vec<SymmetrySite>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SymmetryOutcome {
    RequiresContext,
    RoundingSensitive,
    Inconclusive,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SymmetryBound {
    pub proper_rotations: u32,
    pub sites: usize,
    pub tolerance_micro: i64,
    pub outcome: SymmetryOutcome,
    pub rms_ev_per_angstrom: f64,
    pub squared_micro_numerator: String,
    pub squared_micro_denominator: String,
    /// One-based site index with largest symmetry-breaking force residual.
    pub largest_site: usize,
    pub largest_norm_ev_per_angstrom: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SymmetryProjection {
    pub bound: SymmetryBound,
    /// Projected force sums; divide by `proper_rotations` for micro-eV/Å.
    pub sums: Vec<SymVec3>,
}

impl SymmetryProjection {
    pub fn projected_force_ev_per_a(&self, site_index: usize) -> Option<[f64; 3]> {
        let denom = 1.0e6 * f64::from(self.bound.proper_rotations.max(1));
        self.sums.get(site_index).map(|q| {
            [
                q[0] as f64 / denom,
                q[1] as f64 / denom,
                q[2] as f64 / denom,
            ]
        })
    }
}

#[derive(Clone, Copy)]
struct ProperRotation {
    indices: [usize; 3],
    signs: SymVec3,
}

impl ProperRotation {
    fn apply(self, v: SymVec3) -> SymVec3 {
        std::array::from_fn(|j| self.signs[j] * v[self.indices[j]])
    }
}

fn proper_cubic_rotations() -> impl Iterator<Item = ProperRotation> {
    (0..3).flat_map(|start| {
        [1, 2].into_iter().flat_map(move |step| {
            let indices = [start, (start + step) % 3, (start + step * 2) % 3];
            let parity = if step == 1 { 1 } else { -1 };
            [[1, 1], [1, -1], [-1, 1], [-1, -1]]
                .into_iter()
                .map(move |[a, b]| ProperRotation {
                    indices,
                    signs: [a, b, parity * a * b],
                })
        })
    })
}

fn sym_dual(a: SymVec3, b: SymVec3) -> [i128; 3] {
    std::array::from_fn(|k| {
        let (i, j) = ((k + 1) % 3, (k + 2) % 3);
        i128::from(a[i]) * i128::from(b[j]) - i128::from(a[j]) * i128::from(b[i])
    })
}

fn sym_dot(x: SymVec3, y: [i128; 3]) -> i128 {
    (0..3).map(|i| i128::from(x[i]) * y[i]).sum()
}

fn sym_in_range(v: SymVec3, max: i64) -> bool {
    v.iter().all(|q| (-max..=max).contains(q))
}

fn classify_sym_outcome(num: i128, den: i128, t: i64) -> SymmetryOutcome {
    let r = i128::from(t);
    if 4 * num > den * (2 * r + 1).pow(2) {
        SymmetryOutcome::RequiresContext
    } else if num > den * r * r {
        SymmetryOutcome::RoundingSensitive
    } else {
        SymmetryOutcome::Inconclusive
    }
}

/// Exact `i128` proper-axis crystal symmetry force projection ported from
/// `lupine-nsh-force-lab/symmetry`. Uses zero floating-point tolerances for
/// lattice equivalence or subgroup discovery.
pub fn project_cubic_symmetry_forces(cell: &SymmetryCell) -> Result<SymmetryProjection, String> {
    if cell.label.trim().is_empty()
        || cell.label.len() > 128
        || cell.label.chars().any(char::is_control)
    {
        return Err("Symmetry record requires a short, single-line label.".into());
    }
    if !(1..=SYM_COORD_LIMIT).contains(&cell.ticks_per_angstrom)
        || !(0..=SYM_MAG_LIMIT).contains(&cell.tolerance_micro)
    {
        return Err("Invalid length scale or force tolerance.".into());
    }
    if !sym_in_range(cell.center, SYM_COORD_LIMIT)
        || cell
            .lattice
            .iter()
            .any(|&x| !sym_in_range(x, SYM_COORD_LIMIT))
    {
        return Err("Lattice or center outside supported integer coordinate range.".into());
    }
    if !(1..=SYM_MAX_SITES).contains(&cell.sites.len()) {
        return Err(format!("Expected between 1 and {SYM_MAX_SITES} sites."));
    }
    for (j, s) in cell.sites.iter().enumerate() {
        if s.species.is_empty()
            || s.species.len() > 32
            || !s
                .species
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return Err(format!("Invalid species tag on site {}.", j + 1));
        }
        if !sym_in_range(s.position, SYM_COORD_LIMIT) || !sym_in_range(s.force_micro, SYM_MAG_LIMIT)
        {
            return Err(format!(
                "Position or force on site {} is outside supported range.",
                j + 1
            ));
        }
    }

    let rows = cell.lattice;
    let cof: [[i128; 3]; 3] =
        std::array::from_fn(|j| sym_dual(rows[(j + 1) % 3], rows[(j + 2) % 3]));
    let volume = sym_dot(rows[0], cof[0]).abs();
    if volume == 0 {
        return Err("Singular crystal lattice.".into());
    }
    let key = |x: SymVec3| cof.map(|r| sym_dot(x, r).rem_euclid(volume));
    let relative = |v: SymVec3| std::array::from_fn(|j| v[j] - cell.center[j]);

    let m = cell.sites.len();
    let mut occupied = HashMap::with_capacity(m);
    for (i, s) in cell.sites.iter().enumerate() {
        if let Some(k) = occupied.insert(key(relative(s.position)), i) {
            return Err(format!(
                "Sites {} and {} coincide modulo the lattice.",
                k + 1,
                i + 1
            ));
        }
    }

    let mut sums = vec![[0_i64; 3]; m];
    let mut n = 0_i64;
    let mut destination = vec![0_usize; m];

    'group: for r in proper_cubic_rotations() {
        if rows.iter().any(|&x| key(r.apply(x)) != [0; 3]) {
            continue;
        }
        for (i, s) in cell.sites.iter().enumerate() {
            let Some(&j) = occupied.get(&key(r.apply(relative(s.position)))) else {
                continue 'group;
            };
            if cell.sites[j].species != s.species {
                continue 'group;
            }
            destination[i] = j;
        }
        n += 1;
        for (s, &j) in cell.sites.iter().zip(&destination) {
            for (x, y) in sums[j].iter_mut().zip(r.apply(s.force_micro)) {
                *x += y;
            }
        }
    }

    if n == 0 || 24 % n != 0 {
        return Err("Internal proper-axis rotation subgroup count failed.".into());
    }

    let (mut num, mut peak, mut site) = (0_i128, 0_i128, 0_usize);
    for (i, (s, u)) in cell.sites.iter().zip(&sums).enumerate() {
        let sq = (0..3)
            .map(|k| i128::from(n * s.force_micro[k] - u[k]).pow(2))
            .sum::<i128>();
        num += sq;
        if sq > peak {
            peak = sq;
            site = i;
        }
    }
    let den = 3 * (m as i128) * i128::from(n).pow(2);
    Ok(SymmetryProjection {
        bound: SymmetryBound {
            proper_rotations: n as u32,
            sites: m,
            tolerance_micro: cell.tolerance_micro,
            outcome: classify_sym_outcome(num, den, cell.tolerance_micro),
            rms_ev_per_angstrom: (num as f64 / den as f64).sqrt() / 1.0e6,
            squared_micro_numerator: num.to_string(),
            squared_micro_denominator: den.to_string(),
            largest_site: site + 1,
            largest_norm_ev_per_angstrom: (peak as f64).sqrt() / (1.0e6 * n as f64),
        },
        sums,
    })
}

// ---------------------------------------------------------------------------
// lupi.live Deep-Link & Privacy-Enforced Scene Bundle Encoder
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub enum LupiSceneSource<'a> {
    BundledPreset {
        preset: LiteraturePreset,
        archive: &'a LptrajArchive,
        step: usize,
        mode: StageCompareMode,
    },
    OnSiteLptraj {
        label: &'a str,
        archive: &'a LptrajArchive,
        step: usize,
        mode: StageCompareMode,
        allow_inline_xyz: bool,
    },
    MetalUnitCell {
        scene: &'a MetalShearScene,
    },
    Dimer {
        step: usize,
        separation_sigma: f64,
    },
    RedactedTierC {
        comp: &'a SimulatorComparison,
        step: usize,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LupiDeepLink {
    pub url: String,
    pub scene_bundle_json: String,
    pub redacted_tier_c: bool,
}

fn format_extxyz(
    atomic_numbers: &[u8],
    positions: &[[f32; 3]],
    cell: &[f32; 9],
    comment: &str,
) -> String {
    let n = atomic_numbers.len().min(positions.len());
    let mut out = format!(
        "{n}\nLattice=\"{:.5} {:.5} {:.5} {:.5} {:.5} {:.5} {:.5} {:.5} {:.5}\" Properties=species:S:1:pos:R:3 {}\n",
        cell[0], cell[1], cell[2], cell[3], cell[4], cell[5], cell[6], cell[7], cell[8], comment
    );
    for (&z, p) in atomic_numbers.iter().zip(positions.iter()).take(n) {
        let sym = element_info(z).symbol;
        out.push_str(&format!(
            "{sym:<3} {:11.6} {:11.6} {:11.6}\n",
            p[0], p[1], p[2]
        ));
    }
    out
}

/// Builds a canonical `https://lupi.live/#/embed/mobile?s=<base64url>` deep link
/// and companion JSON scene bundle. Refuses fail-closed whenever `include_inline_xyz`
/// is requested on a Tier C on-site redacted comparison (or unapproved on-site `.lptraj`).
pub fn encode_lupi_live_deep_link(
    source: &LupiSceneSource<'_>,
    camera_quat: [f32; 4],
    camera_zoom: f32,
    show_unit_cell: bool,
    include_inline_xyz: bool,
) -> Result<LupiDeepLink, String> {
    let q = quat_normalize(camera_quat);
    let cam_dist = (42.0 / camera_zoom.clamp(0.35, 4.0)).clamp(10.0, 120.0);
    let cam_eye = quat_rotate_vec3(quat_conjugate(q), [0.0, 0.0, cam_dist]);
    let round2 = |v: f32| (f64::from(v) * 100.0).round() / 100.0;

    match source {
        LupiSceneSource::RedactedTierC { comp, step } => {
            if include_inline_xyz {
                return Err(
                    "Refused inline XYZ export: source is Tier C redacted on-site geometry (raw atomic coordinates never leave the compute host)."
                        .into(),
                );
            }
            let proxy = RedactedInvariantSnapshot::from_comparison(comp, *step);
            let viewer_delta = json!({
                "f": proxy.step,
                "show_box": i32::from(show_unit_cell),
                "bonds": 0,
                "fov": 45,
                "lupine_tier": "tier_c_redacted_invariant",
                "comparison_id": proxy.comparison_id,
                "sha256_prefix24": proxy.initial_sha256_prefix24,
                "active_r_min_a": proxy.active_r_min_a,
                "active_born_gpa": proxy.active_born_min_eigen_gpa,
                "calm_gamma": proxy.calm_gamma
            });
            assert_no_raw_coordinates(&viewer_delta, "$")?;
            let state_bytes = serde_json::to_vec(&viewer_delta)
                .map_err(|e| format!("Failed to encode lupi.live viewer state: {e}"))?;
            let token = encode_base64url_nopad(&state_bytes);
            let bundle = serde_json::to_string_pretty(&viewer_delta)
                .map_err(|e| format!("Failed to serialize scene bundle: {e}"))?;
            Ok(LupiDeepLink {
                url: format!("https://lupi.live/#/embed/mobile?s={token}"),
                scene_bundle_json: bundle,
                redacted_tier_c: true,
            })
        }
        LupiSceneSource::OnSiteLptraj {
            label,
            archive,
            step,
            mode,
            allow_inline_xyz,
        } => {
            if include_inline_xyz && !allow_inline_xyz {
                return Err(
                    "Refused inline XYZ export: local on-site .lptraj has not been marked for coordinate sharing."
                        .into(),
                );
            }
            let snap = archive.interpolate_step(*step);
            let viewer_delta = json!({
                "f": step,
                "cell": i32::from(show_unit_cell),
                "bonds": 1,
                "cp3": [round2(cam_eye[0]), round2(cam_eye[1]), round2(cam_eye[2])],
                "ct": [0, 0, 0],
                "fov": 45,
                "lupine_label": label,
                "mode": mode.id(),
                "sha256_prefix24": archive.header.initial_sha256_prefix_hex()
            });
            let state_bytes = serde_json::to_vec(&viewer_delta)
                .map_err(|e| format!("Failed to encode lupi.live viewer state: {e}"))?;
            let token = encode_base64url_nopad(&state_bytes);
            let mut bundle_val = viewer_delta;
            if include_inline_xyz {
                bundle_val["extxyz"] = Value::String(format_extxyz(
                    &snap.atomic_numbers,
                    &snap.active_pos,
                    &snap.cell,
                    &format!("step={step} mode={}", mode.id()),
                ));
            }
            let bundle = serde_json::to_string_pretty(&bundle_val)
                .map_err(|e| format!("Failed to serialize scene bundle: {e}"))?;
            Ok(LupiDeepLink {
                url: format!("https://lupi.live/#/embed/mobile?s={token}"),
                scene_bundle_json: bundle,
                redacted_tier_c: false,
            })
        }
        LupiSceneSource::BundledPreset {
            preset,
            archive,
            step,
            mode,
        } => {
            let snap = archive.interpolate_step(*step);
            let viewer_delta = json!({
                "f": step,
                "cell": i32::from(show_unit_cell),
                "bonds": 1,
                "cp3": [round2(cam_eye[0]), round2(cam_eye[1]), round2(cam_eye[2])],
                "ct": [0, 0, 0],
                "fov": 45,
                "lupine_preset": preset.id(),
                "mode": mode.id(),
                "sha256_prefix24": archive.header.initial_sha256_prefix_hex()
            });
            let state_bytes = serde_json::to_vec(&viewer_delta)
                .map_err(|e| format!("Failed to encode lupi.live viewer state: {e}"))?;
            let token = encode_base64url_nopad(&state_bytes);
            let mut bundle_val = viewer_delta;
            if include_inline_xyz {
                bundle_val["extxyz"] = Value::String(format_extxyz(
                    &snap.atomic_numbers,
                    &snap.active_pos,
                    &snap.cell,
                    &format!("preset={} step={step}", preset.id()),
                ));
            }
            let bundle = serde_json::to_string_pretty(&bundle_val)
                .map_err(|e| format!("Failed to serialize scene bundle: {e}"))?;
            Ok(LupiDeepLink {
                url: format!("https://lupi.live/#/embed/mobile?s={token}"),
                scene_bundle_json: bundle,
                redacted_tier_c: false,
            })
        }
        LupiSceneSource::MetalUnitCell { scene } => {
            let viewer_delta = json!({
                "f": 0,
                "cell": 1,
                "bonds": 1,
                "cp3": [round2(cam_eye[0]), round2(cam_eye[1]), round2(cam_eye[2])],
                "ct": [0, 0, 0],
                "fov": 45,
                "lupine_metal": scene.element,
                "structure": scene.structure,
                "shear_delta": scene.shear_delta,
                "calm_gamma": scene.calm_gamma
            });
            let state_bytes = serde_json::to_vec(&viewer_delta)
                .map_err(|e| format!("Failed to encode lupi.live viewer state: {e}"))?;
            let token = encode_base64url_nopad(&state_bytes);
            let mut bundle_val = viewer_delta;
            if include_inline_xyz {
                bundle_val["extxyz"] = Value::String(format_extxyz(
                    &scene.atomic_numbers,
                    &scene.sheared_pos,
                    &scene.sheared_cell,
                    &format!(
                        "element={} shear_delta={}",
                        scene.element, scene.shear_delta
                    ),
                ));
            }
            let bundle = serde_json::to_string_pretty(&bundle_val)
                .map_err(|e| format!("Failed to serialize scene bundle: {e}"))?;
            Ok(LupiDeepLink {
                url: format!("https://lupi.live/#/embed/mobile?s={token}"),
                scene_bundle_json: bundle,
                redacted_tier_c: false,
            })
        }
        LupiSceneSource::Dimer {
            step,
            separation_sigma,
        } => {
            let viewer_delta = json!({
                "f": step,
                "cell": 0,
                "bonds": 1,
                "cp3": [round2(cam_eye[0]), round2(cam_eye[1]), round2(cam_eye[2])],
                "ct": [0, 0, 0],
                "fov": 45,
                "lupine_dimer": "Ar2",
                "separation_sigma": separation_sigma
            });
            let state_bytes = serde_json::to_vec(&viewer_delta)
                .map_err(|e| format!("Failed to encode lupi.live viewer state: {e}"))?;
            let token = encode_base64url_nopad(&state_bytes);
            let bundle = serde_json::to_string_pretty(&viewer_delta)
                .map_err(|e| format!("Failed to serialize scene bundle: {e}"))?;
            Ok(LupiDeepLink {
                url: format!("https://lupi.live/#/embed/mobile?s={token}"),
                scene_bundle_json: bundle,
                redacted_tier_c: false,
            })
        }
    }
}

// ---------------------------------------------------------------------------
// Comprehensive Unit Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{GeometrySettings, GeometryStudy};

    fn sample_lpt2_archive_bytes(sha64_hex: &str, n_atoms: usize) -> Vec<u8> {
        let atomic_numbers: Vec<u8> = (0..n_atoms)
            .map(|i| match i % 3 {
                0 => 3,  // Li
                1 => 15, // P
                _ => 16, // S
            })
            .collect();
        let cell0 = [10.0_f32, 0.0, 0.0, 0.0, 10.0, 0.0, 0.0, 0.0, 10.0];
        let mk_pos = |shift_hero: f32, shift_rest: f32| -> Vec<[f32; 3]> {
            (0..n_atoms)
                .map(|i| {
                    let s = if i == 0 { shift_hero } else { shift_rest };
                    [
                        (i as f32) * 1.45 + s,
                        ((i % 2) as f32) * 0.90 + s,
                        ((i % 3) as f32) * 0.75 + s,
                    ]
                })
                .collect()
        };
        let mut p0 =
            RawTrajectoryFrame::new(0, 0.0, atomic_numbers.clone(), cell0, mk_pos(0.0, 0.0));
        p0.f_t4_max_ev_a = 0.25;
        p0.t4_force_vectors = Some(vec![[0.25, -0.10, 0.05]; n_atoms]);
        p0.calm_gamma = Some(vec![0.500; n_atoms]);

        let mut p1 = RawTrajectoryFrame::new(
            70_000,
            70_000.0,
            atomic_numbers.clone(),
            [10.1, 0.0, 0.0, 0.0, 9.9, 0.0, 0.0, 0.0, 10.0],
            mk_pos(15.0, 0.30), // > 12 A triggers KF_FLAG_REANCHOR!
        );
        p1.f_t4_max_ev_a = 0.50;
        p1.t4_force_vectors = Some(vec![[0.50, -0.20, 0.10]; n_atoms]);
        p1.calm_gamma = Some(vec![1.600; n_atoms]);

        let mut a0 =
            RawTrajectoryFrame::new(0, 0.0, atomic_numbers.clone(), cell0, mk_pos(0.0, 0.0));
        a0.calm_gamma = Some(vec![0.500; n_atoms]);

        let mut a1 = RawTrajectoryFrame::new(
            70_000,
            70_000.0,
            atomic_numbers,
            [10.1, 0.0, 0.0, 0.0, 9.9, 0.0, 0.0, 0.0, 10.0],
            mk_pos(14.6, 0.10),
        );
        a1.calm_gamma = Some(vec![0.925; n_atoms]);

        encode_lpt2_frames(&[p0, p1], &[a0, a1], sha64_hex, 0b0111, 2).expect("encode LPT2")
    }

    #[test]
    fn lpt2_encode_decode_reanchor_u64_steps_and_interpolation_verified() {
        let sha = "10e054f19a025e70cc3a716900112233445566778899aabbccddeeff00112233";
        let bytes = sample_lpt2_archive_bytes(sha, 5);
        assert_eq!(&bytes[0..4], b"LPT2");
        assert!(bytes.len() >= LPT2_HEADER_BYTES);
        assert_eq!(bytes.len() % 4, 0, "all LPT2 blocks are 4-byte aligned");

        let b64 = encode_base64(&bytes);
        let from_b64 = decode_base64_any(&b64).expect("decode base64");
        assert_eq!(from_b64, bytes);

        let decoded = LptrajArchive::from_bytes(&bytes).expect("decode LPT2");
        assert!(decoded.header.is_lpt2());
        assert_eq!(decoded.header.n_atoms, 5);
        assert_eq!(decoded.header.initial_sha256_hex, sha);
        assert_eq!(decoded.header.initial_sha256_prefix_hex(), &sha[..24]);
        assert!(decoded.header.has_periodic_reanchors());
        assert_eq!(decoded.hero_atom_index, 0);

        // Midpoint step = 35,000 (> u16::MAX/2) interpolates halfway to step 70,000 (> 65,535)!
        let snap = decoded.interpolate_step_u64(35_000);
        assert_eq!(snap.step, 35_000);
        assert!((snap.passive_pos[0][0] - 7.50).abs() < 1e-3);
        assert!((snap.active_pos[0][0] - 7.30).abs() < 1e-3);
        assert!((snap.calm_gamma[0] - 1.05).abs() < 5e-3);
        assert_eq!(snap.active_trail.len(), 2);
    }

    #[test]
    fn lptraj_rejects_sha256_mismatch_and_malformed_headers() {
        let comp = SimulatorComparison::bundled_torchsim_a100().expect("bundled cantor");
        let matching_bytes = sample_lpt2_archive_bytes(
            &comp.doc.initial_structure_commitment_sha256,
            comp.doc.atom_count,
        );
        let matching = LptrajArchive::from_bytes(&matching_bytes).expect("decode LPT2");
        matching
            .verify_against_comparison(&comp)
            .expect("matching full 32-byte SHA-256 and atom count must verify");

        let mut wrong_sha_str = comp.doc.initial_structure_commitment_sha256.clone();
        let tail = if wrong_sha_str.ends_with('0') {
            '1'
        } else {
            '0'
        };
        wrong_sha_str.pop();
        wrong_sha_str.push(tail);
        let wrong_bytes = sample_lpt2_archive_bytes(&wrong_sha_str, comp.doc.atom_count);
        let wrong_sha = LptrajArchive::from_bytes(&wrong_bytes).expect("decode wrong sha");
        assert!(
            wrong_sha.verify_against_comparison(&comp).is_err(),
            "must reject 1-char mismatch even in tail bytes 25..64 of LPT2 SHA-256"
        );

        let wrong_count_bytes = sample_lpt2_archive_bytes(
            &comp.doc.initial_structure_commitment_sha256,
            comp.doc.atom_count + 1,
        );
        let wrong_count = LptrajArchive::from_bytes(&wrong_count_bytes).expect("decode");
        assert!(wrong_count.verify_against_comparison(&comp).is_err());

        let mut raw = matching_bytes.clone();
        raw[0] = b'X';
        assert!(LptrajArchive::from_bytes(&raw).is_err());
        assert!(LptrajArchive::from_bytes(&matching_bytes[..matching_bytes.len() - 4]).is_err());
    }

    #[test]
    fn perceive_bonds_spatial_hash_respects_cordero_cutoff_and_1600_cap() {
        // Water molecule: O at origin, two H at 0.96 A (104.5 deg); O-H bonded, H-H (~1.52 A > 0.73 A) unbonded.
        let z_h2o = [8_u8, 1, 1];
        let pos_h2o = [
            [0.0_f32, 0.0, 0.0],
            [0.9572, 0.0, 0.0],
            [-0.2400, 0.9266, 0.0],
        ];
        let bonds = perceive_bonds(&z_h2o, &pos_h2o);
        assert_eq!(bonds, vec![(0, 1), (0, 2)]);

        // Dense 8x8x8 simple-cubic Cu grid (512 atoms, spacing 2.1 A -> > 1,600 candidate bonds) is capped at 1,600.
        let mut z_dense = Vec::with_capacity(512);
        let mut pos_dense = Vec::with_capacity(512);
        for iz in 0..8 {
            for iy in 0..8 {
                for ix in 0..8 {
                    z_dense.push(29);
                    pos_dense.push([ix as f32 * 1.85, iy as f32 * 1.85, iz as f32 * 1.85]);
                }
            }
        }
        let capped = perceive_bonds(&z_dense, &pos_dense);
        assert_eq!(capped.len(), MAX_PERCEIVED_BONDS);
    }

    #[test]
    fn quaternion_arcball_projection_and_atom_hit_testing_verified() {
        let center_pt = arcball_point_on_sphere(200.0, 150.0, 400.0, 300.0);
        assert!((center_pt[2] - 1.0).abs() < 1e-5);
        let rim_pt = arcball_point_on_sphere(395.0, 295.0, 400.0, 300.0);
        let norm = (rim_pt[0].powi(2) + rim_pt[1].powi(2) + rim_pt[2].powi(2)).sqrt();
        assert!((norm - 1.0).abs() < 1e-5);

        let dragged = arcball_drag_quat(
            (200.0, 150.0),
            (265.0, 115.0),
            400.0,
            300.0,
            CameraPreset::Iso.quaternion(),
        );
        let qnorm =
            (dragged[0].powi(2) + dragged[1].powi(2) + dragged[2].powi(2) + dragged[3].powi(2))
                .sqrt();
        assert!((qnorm - 1.0).abs() < 1e-5);

        let v = [1.8_f32, -0.7, 2.4];
        let rv = quat_rotate_vec3(dragged, v);
        assert!(
            ((v[0].powi(2) + v[1].powi(2) + v[2].powi(2)).sqrt()
                - (rv[0].powi(2) + rv[1].powi(2) + rv[2].powi(2)).sqrt())
            .abs()
                < 1e-4
        );

        // Two overlapping atoms along Z under XY camera: front atom (+Z, index 1) wins hit-test!
        let zs = [29_u8, 79];
        let pts = [[0.0_f32, 0.0, -2.0], [0.0, 0.0, 2.0]];
        let proj = StageProjector::from_positions_and_cell(
            0.0,
            0.0,
            400.0,
            300.0,
            &pts,
            None,
            CameraPreset::Xy.quaternion(),
            1.0,
        );
        assert_eq!(proj.pick_atom(&zs, &pts, 200.0, 150.0), Some(1));
        assert_eq!(proj.pick_atom(&zs, &pts, 20.0, 20.0), None);
    }

    #[test]
    fn metal_shear_scene_bcc_vanadium_and_chromium_afm_b2_verified() {
        let study = GeometryStudy::evaluate(GeometrySettings::default()).expect("165 study");
        let v_row = &study.elements[study.index_of_element("V").expect("V present")];
        let v_scene = MetalShearScene::from_geometry_element(
            v_row,
            CurvaturePrecision::Fp32RoundFirst,
            0.0002,
            150.0,
        );
        assert!(v_scene.is_bcc && !v_scene.is_afm_b2);
        assert_eq!(v_scene.atomic_numbers.len(), 16);
        assert_eq!(v_scene.dft_r2scan_cprime_gpa, Some(55.5));
        // Volume conservation: det(diag(1+d, 1-d, 1/(1-d^2))) == 1
        let vol0 =
            f64::from(v_scene.cell0[0]) * f64::from(v_scene.cell0[4]) * f64::from(v_scene.cell0[8]);
        let vol_s = f64::from(v_scene.sheared_cell[0])
            * f64::from(v_scene.sheared_cell[4])
            * f64::from(v_scene.sheared_cell[8]);
        assert!((vol_s / vol0 - 1.0).abs() < 1e-5);
        assert!(
            v_scene.max_t4_cprime_error_gpa > 15.0,
            "expected substantial FP32 T4 C' quantization error at delta=2e-4, got {}",
            v_scene.max_t4_cprime_error_gpa
        );
        assert!(!v_scene.calm_locked);

        let locked = MetalShearScene::from_geometry_element(
            v_row,
            CurvaturePrecision::Fp64SubtractFirst,
            0.08,
            2.5,
        );
        assert!(locked.calm_locked && locked.calm_gamma >= CALM_GAMMA_LOCK_THRESHOLD);

        let cr_row = &study.elements[study.index_of_element("Cr").expect("Cr present")];
        let cr_scene = MetalShearScene::from_geometry_element(
            cr_row,
            CurvaturePrecision::Fp64SubtractFirst,
            0.0004,
            120.0,
        );
        assert!(cr_scene.is_afm_b2);
        assert_eq!(cr_scene.spins.iter().filter(|&&s| s == 1).count(), 8);
        assert_eq!(cr_scene.spins.iter().filter(|&&s| s == -1).count(), 8);
    }

    #[test]
    fn exact_i128_symmetry_force_projection_and_deep_link_privacy_verified() {
        let cell_sym = SymmetryCell {
            label: "BCC-V 1-cell".into(),
            ticks_per_angstrom: 1_000_000,
            lattice: [[3_000_000, 0, 0], [0, 3_000_000, 0], [0, 0, 3_000_000]],
            center: [0, 0, 0],
            tolerance_micro: 50,
            sites: vec![
                SymmetrySite {
                    species: "V".into(),
                    position: [0, 0, 0],
                    force_micro: [0, 0, 0],
                },
                SymmetrySite {
                    species: "V".into(),
                    position: [1_500_000, 1_500_000, 1_500_000],
                    force_micro: [120_000, 0, 0], // breaks O_h inversion/cubic symmetry!
                },
            ],
        };
        let proj = project_cubic_symmetry_forces(&cell_sym).expect("project cubic");
        assert_eq!(proj.bound.proper_rotations, 24);
        assert_eq!(proj.bound.outcome, SymmetryOutcome::RequiresContext);
        assert_eq!(proj.bound.projected_check_zero(&proj), [0.0, 0.0, 0.0]);
        assert!((proj.bound.largest_norm_ev_per_angstrom - 0.12).abs() < 1e-9);

        // Tier C redacted deep link MUST refuse inline XYZ!
        let comp = SimulatorComparison::bundled_torchsim_a100().expect("bundled");
        let refused = encode_lupi_live_deep_link(
            &LupiSceneSource::RedactedTierC {
                comp: &comp,
                step: 10,
            },
            CameraPreset::Iso.quaternion(),
            1.0,
            true,
            true,
        );
        assert!(refused.is_err());

        let safe_link = encode_lupi_live_deep_link(
            &LupiSceneSource::RedactedTierC {
                comp: &comp,
                step: 10,
            },
            CameraPreset::Iso.quaternion(),
            1.0,
            true,
            false,
        )
        .expect("safe zero-coord link");
        assert!(
            safe_link
                .url
                .starts_with("https://lupi.live/#/embed/mobile?s=")
        );
        assert!(safe_link.redacted_tier_c);
    }

    #[test]
    fn bundled_preset_lptraj_archives_decode_and_verify() {
        for preset in LiteraturePreset::ALL {
            let bytes = load_bundled_preset_lptraj(preset).expect("non-empty bundled .lptraj");
            let archive = LptrajArchive::from_bytes(bytes)
                .unwrap_or_else(|e| panic!("Preset '{}' failed LPT1 decode: {e}", preset.id()));
            let comp = SimulatorComparison::bundled_preset(preset).expect("bundled comparison");
            archive
                .verify_against_comparison(&comp)
                .unwrap_or_else(|e| {
                    panic!("Preset '{}' failed SHA-256 verification: {e}", preset.id())
                });
            let snap = archive.interpolate_step(comp.max_steps() / 2);
            assert_eq!(snap.atomic_numbers.len(), comp.doc.atom_count);
        }
    }

    #[test]
    fn observatory_wigner_seitz_cna_phase_metrology_rdf_and_hermite_mic_verified() {
        // 1. 3x3x3 FCC Cu supercell (108 atoms, a = 3.615 A): verify CNA classifies every site as FCC
        //    and g(r) first shell peak hits ~2.556 A (a / sqrt(2)).
        let a_cu = 3.615_f32;
        let fcc_basis = [
            [0.0_f32, 0.0, 0.0],
            [0.0, 0.5, 0.5],
            [0.5, 0.0, 0.5],
            [0.5, 0.5, 0.0],
        ];
        let mut cu_z = Vec::with_capacity(108);
        let mut cu_pos = Vec::with_capacity(108);
        for iz in 0..3 {
            for iy in 0..3 {
                for ix in 0..3 {
                    for b in &fcc_basis {
                        cu_z.push(29);
                        cu_pos.push([
                            (ix as f32 + b[0]) * a_cu,
                            (iy as f32 + b[1]) * a_cu,
                            (iz as f32 + b[2]) * a_cu,
                        ]);
                    }
                }
            }
        }
        let l_cu = 3.0 * a_cu;
        let cu_cell_arr = [l_cu, 0.0, 0.0, 0.0, l_cu, 0.0, 0.0, 0.0, l_cu];
        let cu_cell = lupine_atomistic::PeriodicCell::from_row_major_f32(&cu_cell_arr, 0b111);
        let phases_fcc = classify_crystal_phases(&cu_cell, &cu_pos);
        assert!(phases_fcc.iter().all(|&p| p == CrystalPhase::Fcc));

        let rdf = compute_rdf_curve(&cu_cell, &cu_pos, 5.5, 64);
        assert!((rdf.first_peak_r_a - 2.556).abs() < 0.14);

        // 2. 3x3x3 BCC Fe supercell (54 atoms, a = 2.866 A): create <110> split dumbbell at site 0
        //    by moving site 1 near site 0 -> 1 vacancy (at site 1) + 2 interstitials (at site 0).
        let a_fe = 2.866_f32;
        let bcc_basis = [[0.0_f32, 0.0, 0.0], [0.5, 0.5, 0.5]];
        let mut fe_z = Vec::with_capacity(54);
        let mut fe_ref = Vec::with_capacity(54);
        for iz in 0..3 {
            for iy in 0..3 {
                for ix in 0..3 {
                    for b in &bcc_basis {
                        fe_z.push(26);
                        fe_ref.push([
                            (ix as f32 + b[0]) * a_fe,
                            (iy as f32 + b[1]) * a_fe,
                            (iz as f32 + b[2]) * a_fe,
                        ]);
                    }
                }
            }
        }
        let l_fe = 3.0 * a_fe;
        let fe_cell_arr = [l_fe, 0.0, 0.0, 0.0, l_fe, 0.0, 0.0, 0.0, l_fe];
        let fe_cell = lupine_atomistic::PeriodicCell::from_row_major_f32(&fe_cell_arr, 0b111);
        let phases_bcc = classify_crystal_phases(&fe_cell, &fe_ref);
        assert!(phases_bcc.iter().all(|&p| p == CrystalPhase::Bcc));

        let mut fe_cur = fe_ref.clone();
        fe_cur[0] = [-0.35, -0.35, 0.0];
        fe_cur[1] = [0.35, 0.35, 0.0];
        let ws = analyze_wigner_seitz(&fe_cell, &fe_z, &fe_ref, &fe_cell, &fe_cur);
        assert_eq!(ws.vacancies.len(), 1);
        assert_eq!(ws.vacancies[0].site_index, 1);
        assert_eq!(ws.interstitial_atoms, vec![0, 1]);

        // 3. 2/3/4-atom triclinic MIC metrology across periodic boundary
        let skew_cell = lupine_atomistic::PeriodicCell::from_row_major_f32(
            &[10.0, 0.0, 0.0, 3.0, 9.5, 0.0, 0.0, 0.0, 10.0],
            0b111,
        );
        let metro_pts = [
            [0.2_f32, 0.5, 5.0],
            [9.7, 0.5, 5.0], // MIC distance to atom 0 across x-PBC is 0.5 A!
            [0.2, 2.0, 5.0], // 90 deg angle 1-0-2
            [0.2, 2.0, 6.5], // 90 deg dihedral
        ];
        let pair_m = measure_pair_mic(&skew_cell, &metro_pts, 0, 1).expect("pair");
        assert!(pair_m.crosses_pbc);
        assert!((pair_m.distance_a - 0.5).abs() < 1e-5);
        let ang_m = measure_angle_mic(&skew_cell, &metro_pts, 1, 0, 2).expect("angle");
        assert!((ang_m.angle_deg - 90.0).abs() < 1e-4);
        let dih_m = measure_dihedral_mic(&skew_cell, &metro_pts, 1, 0, 2, 3).expect("dihedral");
        assert!((dih_m.dihedral_deg.abs() - 90.0).abs() < 1e-4);

        // 4. Hermite MIC fractional-step unwrapping across periodic boundary (x: 9.8 -> 0.2 in L = 10.0)
        let sha = "10e054f19a025e70cc3a716900112233445566778899aabbccddeeff00112233";
        let c10 = [10.0_f32, 0.0, 0.0, 0.0, 10.0, 0.0, 0.0, 0.0, 10.0];
        let f0 = RawTrajectoryFrame::new(
            0,
            0.0,
            vec![3, 17],
            c10,
            vec![[9.8, 5.0, 5.0], [4.0, 4.0, 4.0]],
        );
        let f1 = RawTrajectoryFrame::new(
            10,
            10.0,
            vec![3, 17],
            c10,
            vec![[0.2, 5.0, 5.0], [4.0, 4.0, 4.0]],
        );
        let lpt2 = encode_lpt2_frames(&[f0.clone(), f1.clone()], &[f0, f1], sha, 0b111, 1)
            .expect("encode wrapped LPT2");
        let arch = LptrajArchive::from_bytes(&lpt2).expect("decode wrapped LPT2");
        let mid = arch.interpolate_step_f64(5.0);
        // Wrapped midpoint between 9.8 and 10.2 is 10.0 -> wraps cleanly near 0.0 / 10.0 (never 5.0!)
        assert!(
            mid.active_pos[0][0] < 0.05 || mid.active_pos[0][0] > 9.95,
            "MIC Hermite must cross boundary at x~0, got {}",
            mid.active_pos[0][0]
        );

        // 5. Colormaps, supercell expansion & [hkl] Miller normals
        for cm in ColormapMode::ALL {
            let col = map_observatory_colormap(cm, 1.4, 0.0, 3.0, rgb(0x336699));
            assert!(col.r.is_finite() && col.g.is_finite() && col.b.is_finite());
        }
        let exp2 =
            expand_periodic_supercell(SupercellMode::Super2x2x2, &cu_cell_arr, 0b111, &cu_pos);
        assert_eq!(exp2.replicated_atoms.len(), cu_pos.len() * 7);
        let ghost =
            expand_periodic_supercell(SupercellMode::GhostShell, &cu_cell_arr, 0b111, &cu_pos);
        assert!(!ghost.ghost_images.is_empty());
        let n111 = ClipHklMode::H111
            .world_normal(Some(&cu_cell_arr))
            .expect("(111) normal");
        assert!((n111[0] - (1.0_f32 / 3.0_f32.sqrt())).abs() < 1e-4);
    }

    impl SymmetryBound {
        fn projected_check_zero(&self, proj: &SymmetryProjection) -> [f64; 3] {
            proj.projected_force_ev_per_a(1).unwrap_or([1.0, 1.0, 1.0])
        }
    }
}
