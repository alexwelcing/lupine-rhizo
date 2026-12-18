#![forbid(unsafe_code)]
//! Pure-Rust `LPT1` (`dev.lupine.lptraj/v1`) binary trajectory codec, dual-arm
//! (`passive` vs `active`) lockstep interpolation, `@atlas/core` 118-element
//! CPK & Cordero covalent-radius table, spatial-hash covalent bond perception,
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
use nsh_core::prelude::{Rgba, hsla, rgb};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::HashMap, f32::consts::FRAC_1_SQRT_2};

/// Type alias aligning `GeometryPrecision` with [`CurvaturePrecision`].
pub type GeometryPrecision = CurvaturePrecision;

pub const LPT1_MAGIC: &[u8; 4] = b"LPT1";
pub const LPT1_VERSION: u16 = 1;
pub const LPT1_HEADER_BYTES: usize = 32;
pub const LPT1_MAX_ATOMS: usize = 20_000;

pub const HAS_T4_VECTORS: u16 = 0x0001;
pub const HAS_CALM_GAMMA: u16 = 0x0002;
pub const HAS_DEFORMING_CELL: u16 = 0x0004;
const KNOWN_LPT1_FLAGS: u16 = HAS_T4_VECTORS | HAS_CALM_GAMMA | HAS_DEFORMING_CELL;

pub const MAX_PERCEIVED_BONDS: usize = 1_600;
pub const BOND_COVALENT_TOLERANCE_FACTOR: f32 = 1.18;
pub const CLOSE_CONTACT_CHORD_THRESHOLD_A: f32 = 1.85;
pub const CALM_GAMMA_LOCK_THRESHOLD: f64 = 2.5;

/// Round `n` up to the next 4-byte boundary (`(n + 3) & !3`).
pub const fn pad4(n: usize) -> usize {
    (n + 3) & !3
}

// ---------------------------------------------------------------------------
// Pure-Rust Base64 & Base64URL Codecs (Zero External Crates)
// ---------------------------------------------------------------------------

const B64_STD: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const B64_URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn encode_b64_inner(bytes: &[u8], alphabet: &[u8; 64], pad: bool) -> String {
    let mut out = Vec::with_capacity(bytes.len().div_ceil(3) * 4);
    let mut i = 0;
    while i + 3 <= bytes.len() {
        let n =
            (u32::from(bytes[i]) << 16) | (u32::from(bytes[i + 1]) << 8) | u32::from(bytes[i + 2]);
        out.push(alphabet[((n >> 18) & 0x3f) as usize]);
        out.push(alphabet[((n >> 12) & 0x3f) as usize]);
        out.push(alphabet[((n >> 6) & 0x3f) as usize]);
        out.push(alphabet[(n & 0x3f) as usize]);
        i += 3;
    }
    let rem = bytes.len() - i;
    if rem == 1 {
        let n = u32::from(bytes[i]) << 16;
        out.push(alphabet[((n >> 18) & 0x3f) as usize]);
        out.push(alphabet[((n >> 12) & 0x3f) as usize]);
        if pad {
            out.push(b'=');
            out.push(b'=');
        }
    } else if rem == 2 {
        let n = (u32::from(bytes[i]) << 16) | (u32::from(bytes[i + 1]) << 8);
        out.push(alphabet[((n >> 18) & 0x3f) as usize]);
        out.push(alphabet[((n >> 12) & 0x3f) as usize]);
        out.push(alphabet[((n >> 6) & 0x3f) as usize]);
        if pad {
            out.push(b'=');
        }
    }
    String::from_utf8(out).unwrap_or_default()
}

/// Standard RFC 4648 Base64 encoder with `=` padding (used for `inline_lptraj_b64`).
pub fn encode_base64(bytes: &[u8]) -> String {
    encode_b64_inner(bytes, B64_STD, true)
}

/// URL-safe RFC 4648 §5 Base64URL encoder without `=` padding (matches `lupi.live` `?s=`).
pub fn encode_base64url_nopad(bytes: &[u8]) -> String {
    encode_b64_inner(bytes, B64_URL, false)
}

fn b64_val(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' | b'-' => Some(62),
        b'/' | b'_' => Some(63),
        _ => None,
    }
}

/// Decodes either standard Base64 or URL-safe Base64URL (with or without `=` padding).
pub fn decode_base64_any(input: &str) -> Result<Vec<u8>, String> {
    let trimmed = input.trim().trim_end_matches('=');
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let clean: Vec<u8> = trimmed
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if clean.len() % 4 == 1 {
        return Err("Malformed base64 length.".into());
    }
    let mut out = Vec::with_capacity((clean.len() * 3) / 4);
    let mut i = 0;
    while i + 4 <= clean.len() {
        let a = b64_val(clean[i]).ok_or("Invalid base64 character.")?;
        let b = b64_val(clean[i + 1]).ok_or("Invalid base64 character.")?;
        let c = b64_val(clean[i + 2]).ok_or("Invalid base64 character.")?;
        let d = b64_val(clean[i + 3]).ok_or("Invalid base64 character.")?;
        let n = (u32::from(a) << 18) | (u32::from(b) << 12) | (u32::from(c) << 6) | u32::from(d);
        out.push(((n >> 16) & 0xff) as u8);
        out.push(((n >> 8) & 0xff) as u8);
        out.push((n & 0xff) as u8);
        i += 4;
    }
    let rem = clean.len() - i;
    if rem == 2 {
        let a = b64_val(clean[i]).ok_or("Invalid base64 character.")?;
        let b = b64_val(clean[i + 1]).ok_or("Invalid base64 character.")?;
        let n = (u32::from(a) << 18) | (u32::from(b) << 12);
        out.push(((n >> 16) & 0xff) as u8);
    } else if rem == 3 {
        let a = b64_val(clean[i]).ok_or("Invalid base64 character.")?;
        let b = b64_val(clean[i + 1]).ok_or("Invalid base64 character.")?;
        let c = b64_val(clean[i + 2]).ok_or("Invalid base64 character.")?;
        let n = (u32::from(a) << 18) | (u32::from(b) << 12) | (u32::from(c) << 6);
        out.push(((n >> 16) & 0xff) as u8);
        out.push(((n >> 8) & 0xff) as u8);
    }
    Ok(out)
}

pub fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

pub fn hex_decode_prefix<const N: usize>(hex_str: &str) -> Result<[u8; N], String> {
    if hex_str.len() < N * 2 {
        return Err(format!(
            "Expected at least {} hex chars, got {}.",
            N * 2,
            hex_str.len()
        ));
    }
    let nib = |c: u8| -> Result<u8, String> {
        match c {
            b'0'..=b'9' => Ok(c - b'0'),
            b'a'..=b'f' => Ok(c - b'a' + 10),
            b'A'..=b'F' => Ok(c - b'A' + 10),
            _ => Err(format!("Invalid hex digit '{}'.", c as char)),
        }
    };
    let raw = hex_str.as_bytes();
    let mut out = [0_u8; N];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = (nib(raw[2 * i])? << 4) | nib(raw[2 * i + 1])?;
    }
    Ok(out)
}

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
// Complete 118-Element Periodic Table (CPK Colors Matching @atlas/core)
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

const fn ball_and_stick_radius(covalent: f32) -> f32 {
    let half = covalent * 0.5;
    if half < 0.30 {
        0.30
    } else if half > 0.70 {
        0.70
    } else {
        half
    }
}

const fn el(z: u8, symbol: &'static str, name: &'static str, cov: f32, hex: u32) -> ElementInfo {
    ElementInfo {
        z,
        symbol,
        name,
        covalent_radius_a: cov,
        display_radius_a: ball_and_stick_radius(cov),
        cpk_color: rgb(hex),
        cpk_hex: hex,
    }
}

/// Complete 118-element table matching `@atlas/core/src/elements.ts` Cordero
/// covalent radii, `clamp(0.5 * r_cov, 0.30, 0.70)` ball-and-stick display
/// radii, and CPK hex colors.
pub static PERIODIC_ELEMENTS: [ElementInfo; 118] = [
    el(1, "H", "Hydrogen", 0.31, 0xffffff),
    el(2, "He", "Helium", 0.28, 0xd9ffff),
    el(3, "Li", "Lithium", 1.28, 0xcc80ff),
    el(4, "Be", "Beryllium", 0.96, 0xc2ff00),
    el(5, "B", "Boron", 0.84, 0xffb5b5),
    el(6, "C", "Carbon", 0.76, 0x909090),
    el(7, "N", "Nitrogen", 0.71, 0x3050f8),
    el(8, "O", "Oxygen", 0.66, 0xff0d0d),
    el(9, "F", "Fluorine", 0.57, 0x90e050),
    el(10, "Ne", "Neon", 0.58, 0xb3e3f5),
    el(11, "Na", "Sodium", 1.66, 0xab5cf2),
    el(12, "Mg", "Magnesium", 1.41, 0x8aff00),
    el(13, "Al", "Aluminum", 1.21, 0xbfa6a6),
    el(14, "Si", "Silicon", 1.11, 0xf0c8a0),
    el(15, "P", "Phosphorus", 1.07, 0xff8000),
    el(16, "S", "Sulfur", 1.05, 0xffff30),
    el(17, "Cl", "Chlorine", 1.02, 0x1ff01f),
    el(18, "Ar", "Argon", 1.06, 0x80d1e3),
    el(19, "K", "Potassium", 2.03, 0x8f40d4),
    el(20, "Ca", "Calcium", 1.76, 0x3dff00),
    el(21, "Sc", "Scandium", 1.70, 0xe6e6e6),
    el(22, "Ti", "Titanium", 1.60, 0xbfc2c7),
    el(23, "V", "Vanadium", 1.53, 0xa6a6ab),
    el(24, "Cr", "Chromium", 1.39, 0x8a99c7),
    el(25, "Mn", "Manganese", 1.39, 0x9c7ac7),
    el(26, "Fe", "Iron", 1.32, 0xe06633),
    el(27, "Co", "Cobalt", 1.26, 0xf090a0),
    el(28, "Ni", "Nickel", 1.24, 0x50d050),
    el(29, "Cu", "Copper", 1.32, 0xc88033),
    el(30, "Zn", "Zinc", 1.22, 0x7d80b0),
    el(31, "Ga", "Gallium", 1.22, 0xc28f8f),
    el(32, "Ge", "Germanium", 1.20, 0x668f8f),
    el(33, "As", "Arsenic", 1.19, 0xbd80e3),
    el(34, "Se", "Selenium", 1.20, 0xffa100),
    el(35, "Br", "Bromine", 1.20, 0xa62929),
    el(36, "Kr", "Krypton", 1.16, 0x5cb8d1),
    el(37, "Rb", "Rubidium", 2.20, 0x702eb0),
    el(38, "Sr", "Strontium", 1.95, 0x00ff00),
    el(39, "Y", "Yttrium", 1.90, 0x94ffff),
    el(40, "Zr", "Zirconium", 1.75, 0x94e0e0),
    el(41, "Nb", "Niobium", 1.64, 0x73c2c9),
    el(42, "Mo", "Molybdenum", 1.54, 0x54b5b5),
    el(43, "Tc", "Technetium", 1.47, 0x3b9e9e),
    el(44, "Ru", "Ruthenium", 1.46, 0x248f8f),
    el(45, "Rh", "Rhodium", 1.42, 0x0a7d8c),
    el(46, "Pd", "Palladium", 1.39, 0x006985),
    el(47, "Ag", "Silver", 1.45, 0xc0c0c0),
    el(48, "Cd", "Cadmium", 1.44, 0xffd98f),
    el(49, "In", "Indium", 1.42, 0xa67573),
    el(50, "Sn", "Tin", 1.39, 0x668080),
    el(51, "Sb", "Antimony", 1.39, 0x9e63b5),
    el(52, "Te", "Tellurium", 1.38, 0xd47a00),
    el(53, "I", "Iodine", 1.39, 0x940094),
    el(54, "Xe", "Xenon", 1.40, 0x429eb0),
    el(55, "Cs", "Cesium", 2.44, 0x57178f),
    el(56, "Ba", "Barium", 2.15, 0x00c900),
    el(57, "La", "Lanthanum", 2.07, 0x70d4ff),
    el(58, "Ce", "Cerium", 2.04, 0xffffc7),
    el(59, "Pr", "Praseodymium", 2.03, 0xd9ffc7),
    el(60, "Nd", "Neodymium", 2.01, 0xc7ffc7),
    el(61, "Pm", "Promethium", 1.99, 0xa3ffc7),
    el(62, "Sm", "Samarium", 1.98, 0x8fffc7),
    el(63, "Eu", "Europium", 1.98, 0x61ffc7),
    el(64, "Gd", "Gadolinium", 1.96, 0x45ffc7),
    el(65, "Tb", "Terbium", 1.94, 0x30ffc7),
    el(66, "Dy", "Dysprosium", 1.92, 0x1fffc7),
    el(67, "Ho", "Holmium", 1.92, 0x00ff9c),
    el(68, "Er", "Erbium", 1.89, 0x00e675),
    el(69, "Tm", "Thulium", 1.90, 0x00d452),
    el(70, "Yb", "Ytterbium", 1.87, 0x00bf38),
    el(71, "Lu", "Lutetium", 1.87, 0x00ab24),
    el(72, "Hf", "Hafnium", 1.75, 0x4dc2ff),
    el(73, "Ta", "Tantalum", 1.70, 0x4da6ff),
    el(74, "W", "Tungsten", 1.62, 0x2194d6),
    el(75, "Re", "Rhenium", 1.51, 0x267dab),
    el(76, "Os", "Osmium", 1.44, 0x266696),
    el(77, "Ir", "Iridium", 1.41, 0x175487),
    el(78, "Pt", "Platinum", 1.36, 0xd0d0e0),
    el(79, "Au", "Gold", 1.36, 0xffd123),
    el(80, "Hg", "Mercury", 1.32, 0xb8b8d0),
    el(81, "Tl", "Thallium", 1.45, 0xa6544d),
    el(82, "Pb", "Lead", 1.46, 0x575961),
    el(83, "Bi", "Bismuth", 1.48, 0x9e4fb5),
    el(84, "Po", "Polonium", 1.40, 0xab5c00),
    el(85, "At", "Astatine", 1.50, 0x754f45),
    el(86, "Rn", "Radon", 1.50, 0x428296),
    el(87, "Fr", "Francium", 2.60, 0x420066),
    el(88, "Ra", "Radium", 2.21, 0x42d046),
    el(89, "Ac", "Actinium", 2.15, 0x70abfa),
    el(90, "Th", "Thorium", 2.06, 0x00baff),
    el(91, "Pa", "Protactinium", 2.00, 0x00a1ff),
    el(92, "U", "Uranium", 1.96, 0x008fff),
    el(93, "Np", "Neptunium", 1.90, 0x0080ff),
    el(94, "Pu", "Plutonium", 1.87, 0x006bff),
    el(95, "Am", "Americium", 1.80, 0x545cf2),
    el(96, "Cm", "Curium", 1.69, 0x785ce3),
    el(97, "Bk", "Berkelium", 1.68, 0x8a4fe3),
    el(98, "Cf", "Californium", 1.68, 0xa136d4),
    el(99, "Es", "Einsteinium", 1.65, 0xb31fd4),
    el(100, "Fm", "Fermium", 1.67, 0xb31fba),
    el(101, "Md", "Mendelevium", 1.73, 0xb30da6),
    el(102, "No", "Nobelium", 1.76, 0xbd0d87),
    el(103, "Lr", "Lawrencium", 1.61, 0xc70066),
    el(104, "Rf", "Rutherfordium", 1.57, 0xcc0059),
    el(105, "Db", "Dubnium", 1.49, 0xd1004f),
    el(106, "Sg", "Seaborgium", 1.43, 0xd90045),
    el(107, "Bh", "Bohrium", 1.41, 0xe00038),
    el(108, "Hs", "Hassium", 1.34, 0xe6002e),
    el(109, "Mt", "Meitnerium", 1.29, 0xeb0026),
    el(110, "Ds", "Darmstadtium", 1.28, 0xee1a33),
    el(111, "Rg", "Roentgenium", 1.21, 0xf23345),
    el(112, "Cn", "Copernicium", 1.22, 0xf54c59),
    el(113, "Nh", "Nihonium", 1.36, 0x8a8578),
    el(114, "Fl", "Flerovium", 1.43, 0x7a766a),
    el(115, "Mc", "Moscovium", 1.62, 0x9e63b5),
    el(116, "Lv", "Livermorium", 1.75, 0xd47a00),
    el(117, "Ts", "Tennessine", 1.65, 0x37d0ba),
    el(118, "Og", "Oganesson", 1.57, 0x429eb0),
];

/// Look up periodic element metadata (`symbol`, `name`, `covalent_radius_a`,
/// `display_radius_a`, `cpk_color`) for atomic number `z`.
pub fn element_info(z: u8) -> ElementInfo {
    if (1..=118).contains(&z) {
        PERIODIC_ELEMENTS[(z - 1) as usize]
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

pub fn element_by_symbol(symbol: &str) -> Option<ElementInfo> {
    let trimmed = symbol.trim();
    PERIODIC_ELEMENTS
        .iter()
        .copied()
        .find(|e| e.symbol.eq_ignore_ascii_case(trimmed))
}

pub fn atomic_number_by_symbol(symbol: &str) -> Option<u8> {
    element_by_symbol(symbol).map(|e| e.z)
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
// Spatial-Hash Covalent Bond Perception & Closest-Pair Search
// ---------------------------------------------------------------------------

/// Perceive covalent bonds using a 3D spatial hash grid (`O(N)` expected time).
/// Two atoms `(i, j)` with `i < j` form a bond when
/// `0.24 <= |r_i - r_j| <= (r_cov(i) + r_cov(j)) * 1.18`, capped at
/// `<= 1,600` tightest bonds.
pub fn perceive_bonds(atomic_numbers: &[u8], positions: &[[f32; 3]]) -> Vec<(usize, usize)> {
    let n = atomic_numbers.len().min(positions.len());
    if n < 2 {
        return Vec::new();
    }
    let mut max_cov = 0.31_f32;
    let mut radii = Vec::with_capacity(n);
    for &z in &atomic_numbers[..n] {
        let r = element_info(z).covalent_radius_a;
        max_cov = max_cov.max(r);
        radii.push(r);
    }
    let cell_size = (2.0 * max_cov * BOND_COVALENT_TOLERANCE_FACTOR).max(1.5);
    let inv_cell = 1.0 / cell_size;

    let mut grid: HashMap<(i32, i32, i32), Vec<usize>> = HashMap::with_capacity(n);
    for (idx, p) in positions[..n].iter().enumerate() {
        if !p[0].is_finite() || !p[1].is_finite() || !p[2].is_finite() {
            continue;
        }
        let key = (
            (p[0] * inv_cell).floor() as i32,
            (p[1] * inv_cell).floor() as i32,
            (p[2] * inv_cell).floor() as i32,
        );
        grid.entry(key).or_default().push(idx);
    }

    // Half-shell of 14 neighbor offsets (including self cell (0,0,0)) visits every pair once.
    const HALF_NEIGHBORS: [(i32, i32, i32); 14] = [
        (0, 0, 0),
        (1, 0, 0),
        (-1, 1, 0),
        (0, 1, 0),
        (1, 1, 0),
        (-1, -1, 1),
        (0, -1, 1),
        (1, -1, 1),
        (-1, 0, 1),
        (0, 0, 1),
        (1, 0, 1),
        (-1, 1, 1),
        (0, 1, 1),
        (1, 1, 1),
    ];

    let mut candidates: Vec<(f32, usize, usize)> = Vec::with_capacity(n.min(2_048) * 3);
    let hard_candidate_cap = MAX_PERCEIVED_BONDS * 6;

    'outer: for (&(cx, cy, cz), bucket_a) in &grid {
        for &(dx, dy, dz) in &HALF_NEIGHBORS {
            let neighbor_key = (cx + dx, cy + dy, cz + dz);
            let Some(bucket_b) = grid.get(&neighbor_key) else {
                continue;
            };
            let same_cell = dx == 0 && dy == 0 && dz == 0;
            for (pos_in_a, &i) in bucket_a.iter().enumerate() {
                let pa = positions[i];
                let ra = radii[i];
                let slice_b = if same_cell {
                    &bucket_a[pos_in_a + 1..]
                } else {
                    bucket_b.as_slice()
                };
                for &j in slice_b {
                    let (lo, hi) = if i < j { (i, j) } else { (j, i) };
                    let pb = positions[j];
                    let cutoff = (ra + radii[j]) * BOND_COVALENT_TOLERANCE_FACTOR;
                    let ddx = pa[0] - pb[0];
                    if ddx.abs() > cutoff {
                        continue;
                    }
                    let ddy = pa[1] - pb[1];
                    if ddy.abs() > cutoff {
                        continue;
                    }
                    let ddz = pa[2] - pb[2];
                    if ddz.abs() > cutoff {
                        continue;
                    }
                    let d2 = ddx * ddx + ddy * ddy + ddz * ddz;
                    if d2 >= 0.0576 && d2 <= cutoff * cutoff {
                        let rel = d2 / (cutoff * cutoff).max(1e-6);
                        candidates.push((rel, lo, hi));
                        if candidates.len() >= hard_candidate_cap {
                            break 'outer;
                        }
                    }
                }
            }
        }
    }

    if candidates.len() > MAX_PERCEIVED_BONDS {
        candidates.sort_by(|a, b| {
            a.0.total_cmp(&b.0)
                .then_with(|| a.1.cmp(&b.1))
                .then_with(|| a.2.cmp(&b.2))
        });
        candidates.truncate(MAX_PERCEIVED_BONDS);
    }
    let mut bonds: Vec<(usize, usize)> = candidates.into_iter().map(|(_, i, j)| (i, j)).collect();
    bonds.sort_unstable();
    bonds.dedup();
    bonds
}

fn find_closest_pair(positions: &[[f32; 3]]) -> Option<(usize, usize, f32)> {
    let n = positions.len();
    if n < 2 {
        return None;
    }
    if n <= 320 {
        let mut best_d2 = f32::INFINITY;
        let mut best_pair = (0_usize, 1_usize);
        for i in 0..n {
            let pa = positions[i];
            for (j, &pb) in positions.iter().enumerate().skip(i + 1) {
                let dx = pa[0] - pb[0];
                let dy = pa[1] - pb[1];
                let dz = pa[2] - pb[2];
                let d2 = dx * dx + dy * dy + dz * dz;
                if d2 > 1e-10 && d2 < best_d2 {
                    best_d2 = d2;
                    best_pair = (i, j);
                }
            }
        }
        return best_d2
            .is_finite()
            .then(|| (best_pair.0, best_pair.1, best_d2.sqrt()));
    }

    // Spatial hash for > 320 atoms with 3.5 A cell size.
    let cell_size = 3.5_f32;
    let inv_cell = 1.0 / cell_size;
    let mut grid: HashMap<(i32, i32, i32), Vec<usize>> = HashMap::with_capacity(n);
    for (idx, p) in positions.iter().enumerate() {
        let key = (
            (p[0] * inv_cell).floor() as i32,
            (p[1] * inv_cell).floor() as i32,
            (p[2] * inv_cell).floor() as i32,
        );
        grid.entry(key).or_default().push(idx);
    }
    let mut best_d2 = f32::INFINITY;
    let mut best_pair = (0_usize, 1_usize);
    for (&(cx, cy, cz), bucket_a) in &grid {
        for dz in -1..=1 {
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let Some(bucket_b) = grid.get(&(cx + dx, cy + dy, cz + dz)) else {
                        continue;
                    };
                    for &i in bucket_a {
                        let pa = positions[i];
                        for &j in bucket_b {
                            if j <= i {
                                continue;
                            }
                            let pb = positions[j];
                            let d2 = (pa[0] - pb[0]).powi(2)
                                + (pa[1] - pb[1]).powi(2)
                                + (pa[2] - pb[2]).powi(2);
                            if d2 > 1e-10 && d2 < best_d2 {
                                best_d2 = d2;
                                best_pair = (i, j);
                            }
                        }
                    }
                }
            }
        }
    }
    if best_d2.is_finite() {
        Some((best_pair.0, best_pair.1, best_d2.sqrt()))
    } else {
        let d = dist3(positions[0], positions[1]);
        Some((0, 1, d))
    }
}

// ---------------------------------------------------------------------------
// LPT1 Binary Trajectory Archive & Dual-Arm Lockstep Interpolation
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LptrajHeader {
    pub version: u16,
    pub flags: u16,
    pub n_atoms: u16,
    pub n_passive_frames: u16,
    pub n_active_frames: u16,
    pub pbc_mask: u16,
    pub pos_scale_a: f32,
    pub initial_sha256_prefix12: [u8; 12],
}

impl LptrajHeader {
    pub fn has_t4_vectors(&self) -> bool {
        (self.flags & HAS_T4_VECTORS) != 0
    }

    pub fn has_calm_gamma(&self) -> bool {
        (self.flags & HAS_CALM_GAMMA) != 0
    }

    pub fn has_deforming_cell(&self) -> bool {
        (self.flags & HAS_DEFORMING_CELL) != 0
    }

    pub fn initial_sha256_prefix_hex(&self) -> String {
        hex_encode(&self.initial_sha256_prefix12)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LptrajKeyframe {
    pub step: u16,
    pub reserved: u16,
    pub f_t4_max_ev_a: f32,
    pub frame_sha256_prefix8: [u8; 8],
    pub cell: Option<[f32; 9]>,
    pub disp: Vec<i16>,
    pub t4_df: Option<Vec<i8>>,
    pub calm_q: Option<Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DualArmSnapshot {
    pub step: usize,
    pub atomic_numbers: Vec<u8>,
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
    pub atom_displacements_a: Vec<f32>,
    pub max_displacement_a: f32,
    /// `(atom_a, atom_b, r_min_passive, r_min_active)` for the closest contact pair.
    pub closest_pair: Option<(usize, usize, f32, f32)>,
    pub passive_closest_pair: Option<(usize, usize, f32)>,
    pub active_closest_pair: Option<(usize, usize, f32)>,
    pub hero_atom_index: usize,
    pub passive_trail: Vec<[f32; 3]>,
    pub active_trail: Vec<[f32; 3]>,
    pub passive_bonds: Vec<(usize, usize)>,
    pub bonds: Vec<(usize, usize)>,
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

#[derive(Clone, Debug, PartialEq)]
pub struct LptrajArchive {
    pub header: LptrajHeader,
    pub atomic_numbers: Vec<u8>,
    pub cell0: [f32; 9],
    pub pos0: Vec<f32>,
    pub passive_frames: Vec<LptrajKeyframe>,
    pub active_frames: Vec<LptrajKeyframe>,
    pub hero_atom_index: usize,
    pub max_arm_displacement_a: f32,
}

struct ByteCursor<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> ByteCursor<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    fn take(&mut self, len: usize) -> Result<&'a [u8], String> {
        let end = self
            .pos
            .checked_add(len)
            .ok_or_else(|| "LPT1 cursor overflow.".to_string())?;
        if end > self.buf.len() {
            return Err(format!(
                "Truncated LPT1 archive: needed {end} bytes, have {}.",
                self.buf.len()
            ));
        }
        let slice = &self.buf[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn read_u16(&mut self) -> Result<u16, String> {
        let s = self.take(2)?;
        Ok(u16::from_le_bytes([s[0], s[1]]))
    }

    fn read_f32(&mut self) -> Result<f32, String> {
        let s = self.take(4)?;
        Ok(f32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }
}

impl LptrajArchive {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < LPT1_HEADER_BYTES {
            return Err(format!(
                "LPT1 archive must be at least {LPT1_HEADER_BYTES} bytes (got {}).",
                bytes.len()
            ));
        }
        let mut cur = ByteCursor::new(bytes);
        let magic = cur.take(4)?;
        if magic != LPT1_MAGIC {
            return Err("Invalid LPT1 magic header (expected b\"LPT1\").".into());
        }
        let version = cur.read_u16()?;
        if version != LPT1_VERSION {
            return Err(format!(
                "Unsupported LPT1 version {version} (expected {LPT1_VERSION})."
            ));
        }
        let flags = cur.read_u16()?;
        if (flags & !KNOWN_LPT1_FLAGS) != 0 {
            return Err(format!("Unsupported LPT1 flags {flags:#06x}."));
        }
        let n_atoms = cur.read_u16()?;
        let n = usize::from(n_atoms);
        if !(1..=LPT1_MAX_ATOMS).contains(&n) {
            return Err(format!(
                "LPT1 n_atoms {n} out of supported range 1..={LPT1_MAX_ATOMS}."
            ));
        }
        let n_passive_frames = cur.read_u16()?;
        let n_active_frames = cur.read_u16()?;
        if n_passive_frames == 0 || n_active_frames == 0 {
            return Err("LPT1 archive requires >= 1 passive and >= 1 active keyframe.".into());
        }
        let pbc_mask = cur.read_u16()?;
        let pos_scale_a = cur.read_f32()?;
        if !pos_scale_a.is_finite() || pos_scale_a <= 0.0 {
            return Err(format!(
                "LPT1 pos_scale_a must be finite and > 0 (got {pos_scale_a})."
            ));
        }
        let sha_slice = cur.take(12)?;
        let mut initial_sha256_prefix12 = [0_u8; 12];
        initial_sha256_prefix12.copy_from_slice(sha_slice);

        let header = LptrajHeader {
            version,
            flags,
            n_atoms,
            n_passive_frames,
            n_active_frames,
            pbc_mask,
            pos_scale_a,
            initial_sha256_prefix12,
        };

        // Anchor Block
        let z_padded = cur.take(pad4(n))?;
        let atomic_numbers = z_padded[..n].to_vec();

        let mut cell0 = [0.0_f32; 9];
        for slot in &mut cell0 {
            let v = cur.read_f32()?;
            if !v.is_finite() {
                return Err("LPT1 cell0 contains non-finite float.".into());
            }
            *slot = v;
        }

        let mut pos0 = Vec::with_capacity(3 * n);
        for _ in 0..(3 * n) {
            let v = cur.read_f32()?;
            if !v.is_finite() {
                return Err("LPT1 pos0 contains non-finite coordinate.".into());
            }
            pos0.push(v);
        }

        let read_keyframe = |cur: &mut ByteCursor<'_>| -> Result<LptrajKeyframe, String> {
            let step = cur.read_u16()?;
            let reserved = cur.read_u16()?;
            let f_t4_max_ev_a = cur.read_f32()?;
            if !f_t4_max_ev_a.is_finite() || f_t4_max_ev_a < 0.0 {
                return Err(format!(
                    "LPT1 keyframe at step {step} has invalid f_t4_max_ev_a ({f_t4_max_ev_a})."
                ));
            }
            let fsha = cur.take(8)?;
            let mut frame_sha256_prefix8 = [0_u8; 8];
            frame_sha256_prefix8.copy_from_slice(fsha);

            let cell = if header.has_deforming_cell() {
                let mut c = [0.0_f32; 9];
                for slot in &mut c {
                    let v = cur.read_f32()?;
                    if !v.is_finite() {
                        return Err("LPT1 keyframe cell contains non-finite float.".into());
                    }
                    *slot = v;
                }
                Some(c)
            } else {
                None
            };

            let disp_bytes = cur.take(pad4(6 * n))?;
            let mut disp = Vec::with_capacity(3 * n);
            for k in 0..(3 * n) {
                disp.push(i16::from_le_bytes([
                    disp_bytes[2 * k],
                    disp_bytes[2 * k + 1],
                ]));
            }

            let t4_df = if header.has_t4_vectors() {
                let df_bytes = cur.take(pad4(3 * n))?;
                let mut df = Vec::with_capacity(3 * n);
                for &b in &df_bytes[..3 * n] {
                    df.push(b as i8);
                }
                Some(df)
            } else {
                None
            };

            let calm_q = if header.has_calm_gamma() {
                let q_bytes = cur.take(pad4(n))?;
                Some(q_bytes[..n].to_vec())
            } else {
                None
            };

            Ok(LptrajKeyframe {
                step,
                reserved,
                f_t4_max_ev_a,
                frame_sha256_prefix8,
                cell,
                disp,
                t4_df,
                calm_q,
            })
        };

        let mut passive_frames = Vec::with_capacity(usize::from(n_passive_frames));
        for _ in 0..n_passive_frames {
            passive_frames.push(read_keyframe(&mut cur)?);
        }
        let mut active_frames = Vec::with_capacity(usize::from(n_active_frames));
        for _ in 0..n_active_frames {
            active_frames.push(read_keyframe(&mut cur)?);
        }

        if cur.pos != bytes.len() {
            return Err(format!(
                "LPT1 archive has {} unexpected trailing bytes.",
                bytes.len() - cur.pos
            ));
        }

        let (hero_atom_index, max_arm_displacement_a) = Self::analyze_motion_envelope(
            n,
            pos_scale_a,
            &atomic_numbers,
            &passive_frames,
            &active_frames,
        );

        Ok(Self {
            header,
            atomic_numbers,
            cell0,
            pos0,
            passive_frames,
            active_frames,
            hero_atom_index,
            max_arm_displacement_a,
        })
    }

    fn analyze_motion_envelope(
        n: usize,
        scale: f32,
        atomic_numbers: &[u8],
        passive_frames: &[LptrajKeyframe],
        active_frames: &[LptrajKeyframe],
    ) -> (usize, f32) {
        let mut cum_path = vec![0.0_f32; n];
        for frames in [active_frames, passive_frames] {
            for win in frames.windows(2) {
                let d0 = &win[0].disp;
                let d1 = &win[1].disp;
                for i in 0..n {
                    let dx = (f32::from(d1[3 * i]) - f32::from(d0[3 * i])) * scale;
                    let dy = (f32::from(d1[3 * i + 1]) - f32::from(d0[3 * i + 1])) * scale;
                    let dz = (f32::from(d1[3 * i + 2]) - f32::from(d0[3 * i + 2])) * scale;
                    cum_path[i] += (dx * dx + dy * dy + dz * dz).sqrt();
                }
            }
        }
        // Prefer mobile intercalant ions (e.g. Li Z=3) when tied or dominant, otherwise max cumulative path.
        let mut hero_idx = 0_usize;
        let mut best_score = -1.0_f32;
        for (i, &path) in cum_path.iter().enumerate() {
            let bonus = if atomic_numbers.get(i) == Some(&3) {
                1.05
            } else {
                1.0
            };
            let score = path * bonus;
            if score > best_score {
                best_score = score;
                hero_idx = i;
            }
        }

        let mut max_arm_disp = 0.0_f32;
        if let (Some(pf), Some(af)) = (passive_frames.last(), active_frames.last()) {
            for i in 0..n {
                let dx = (f32::from(pf.disp[3 * i]) - f32::from(af.disp[3 * i])) * scale;
                let dy = (f32::from(pf.disp[3 * i + 1]) - f32::from(af.disp[3 * i + 1])) * scale;
                let dz = (f32::from(pf.disp[3 * i + 2]) - f32::from(af.disp[3 * i + 2])) * scale;
                max_arm_disp = max_arm_disp.max((dx * dx + dy * dy + dz * dz).sqrt());
            }
        }
        for kf in passive_frames.iter().chain(active_frames.iter()) {
            for i in 0..n {
                let dx = f32::from(kf.disp[3 * i]) * scale;
                let dy = f32::from(kf.disp[3 * i + 1]) * scale;
                let dz = f32::from(kf.disp[3 * i + 2]) * scale;
                max_arm_disp = max_arm_disp.max((dx * dx + dy * dy + dz * dz).sqrt());
            }
        }

        (hero_idx, max_arm_disp)
    }

    pub fn encode_lpt1(&self) -> Result<Vec<u8>, String> {
        let n = usize::from(self.header.n_atoms);
        if !(1..=LPT1_MAX_ATOMS).contains(&n)
            || self.atomic_numbers.len() != n
            || self.pos0.len() != 3 * n
        {
            return Err(
                "LPT1 encode failed: anchor dimensions disagree with header.n_atoms.".into(),
            );
        }
        if self.passive_frames.is_empty()
            || self.active_frames.is_empty()
            || self.passive_frames.len() != usize::from(self.header.n_passive_frames)
            || self.active_frames.len() != usize::from(self.header.n_active_frames)
        {
            return Err("LPT1 encode failed: keyframe counts disagree with header.".into());
        }
        if !self.header.pos_scale_a.is_finite() || self.header.pos_scale_a <= 0.0 {
            return Err("LPT1 encode failed: pos_scale_a must be finite and > 0.".into());
        }

        let mut out = Vec::new();
        out.extend_from_slice(LPT1_MAGIC);
        out.extend_from_slice(&LPT1_VERSION.to_le_bytes());
        out.extend_from_slice(&self.header.flags.to_le_bytes());
        out.extend_from_slice(&self.header.n_atoms.to_le_bytes());
        out.extend_from_slice(&self.header.n_passive_frames.to_le_bytes());
        out.extend_from_slice(&self.header.n_active_frames.to_le_bytes());
        out.extend_from_slice(&self.header.pbc_mask.to_le_bytes());
        out.extend_from_slice(&self.header.pos_scale_a.to_le_bytes());
        out.extend_from_slice(&self.header.initial_sha256_prefix12);

        // Anchor Block
        out.extend_from_slice(&self.atomic_numbers);
        out.resize(out.len() + (pad4(n) - n), 0);
        for &c in &self.cell0 {
            out.extend_from_slice(&c.to_le_bytes());
        }
        for &p in &self.pos0 {
            out.extend_from_slice(&p.to_le_bytes());
        }

        let write_kf = |out: &mut Vec<u8>, kf: &LptrajKeyframe| -> Result<(), String> {
            if kf.disp.len() != 3 * n {
                return Err("LPT1 encode failed: keyframe disp length mismatch.".into());
            }
            out.extend_from_slice(&kf.step.to_le_bytes());
            out.extend_from_slice(&kf.reserved.to_le_bytes());
            out.extend_from_slice(&kf.f_t4_max_ev_a.to_le_bytes());
            out.extend_from_slice(&kf.frame_sha256_prefix8);

            if self.header.has_deforming_cell() {
                let cell = kf
                    .cell
                    .ok_or("LPT1 encode failed: missing deforming cell on keyframe.")?;
                for &v in &cell {
                    out.extend_from_slice(&v.to_le_bytes());
                }
            }

            for &d in &kf.disp {
                out.extend_from_slice(&d.to_le_bytes());
            }
            let disp_raw = 6 * n;
            out.resize(out.len() + (pad4(disp_raw) - disp_raw), 0);

            if self.header.has_t4_vectors() {
                let df = kf
                    .t4_df
                    .as_ref()
                    .ok_or("LPT1 encode failed: missing t4_df vectors on keyframe.")?;
                if df.len() != 3 * n {
                    return Err("LPT1 encode failed: keyframe t4_df length mismatch.".into());
                }
                for &v in df {
                    out.push(v as u8);
                }
                let df_raw = 3 * n;
                out.resize(out.len() + (pad4(df_raw) - df_raw), 0);
            }

            if self.header.has_calm_gamma() {
                let q = kf
                    .calm_q
                    .as_ref()
                    .ok_or("LPT1 encode failed: missing calm_q values on keyframe.")?;
                if q.len() != n {
                    return Err("LPT1 encode failed: keyframe calm_q length mismatch.".into());
                }
                out.extend_from_slice(q);
                out.resize(out.len() + (pad4(n) - n), 0);
            }
            Ok(())
        };

        for kf in &self.passive_frames {
            write_kf(&mut out, kf)?;
        }
        for kf in &self.active_frames {
            write_kf(&mut out, kf)?;
        }
        Ok(out)
    }

    pub fn verify_against_comparison(&self, comp: &SimulatorComparison) -> Result<(), String> {
        let n = usize::from(self.header.n_atoms);
        if n != comp.doc.atom_count {
            return Err(format!(
                "LPT1 atom count ({n}) disagrees with comparison atom_count ({}).",
                comp.doc.atom_count
            ));
        }
        let expected_sha = comp
            .doc
            .initial_structure_commitment_sha256
            .trim()
            .to_ascii_lowercase();
        if expected_sha.len() < 24 {
            return Err(
                "Comparison initial_structure_commitment_sha256 is shorter than 24 hex chars."
                    .into(),
            );
        }
        let got_prefix = self.header.initial_sha256_prefix_hex();
        if got_prefix != expected_sha[..24] {
            return Err(format!(
                "LPT1 initial SHA-256 prefix mismatch: archive has '{got_prefix}', comparison expects '{}'.",
                &expected_sha[..24]
            ));
        }
        for (arm_name, frames) in [
            ("passive", &self.passive_frames),
            ("active", &self.active_frames),
        ] {
            for win in frames.windows(2) {
                if win[1].step < win[0].step {
                    return Err(format!(
                        "LPT1 '{arm_name}' keyframe steps are not monotonic ({} -> {}).",
                        win[0].step, win[1].step
                    ));
                }
            }
        }
        Ok(())
    }

    fn interpolate_arm(
        &self,
        frames: &[LptrajKeyframe],
        step: usize,
    ) -> (
        Vec<[f32; 3]>,
        [f32; 9],
        Vec<[f32; 3]>,
        Vec<f32>,
        Vec<[f32; 3]>,
    ) {
        let n = usize::from(self.header.n_atoms);
        let scale = self.header.pos_scale_a;

        let (idx0, idx1, alpha) = if step <= usize::from(frames[0].step) {
            (0, 0, 0.0_f32)
        } else if step >= usize::from(frames[frames.len() - 1].step) {
            let last = frames.len() - 1;
            (last, last, 0.0_f32)
        } else {
            let mut hi = 1_usize;
            while hi < frames.len() && usize::from(frames[hi].step) < step {
                hi += 1;
            }
            let lo = hi - 1;
            let s0 = usize::from(frames[lo].step);
            let s1 = usize::from(frames[hi].step);
            let a = if s1 > s0 {
                (step - s0) as f32 / (s1 - s0) as f32
            } else {
                0.0
            };
            (lo, hi, a)
        };

        let kf0 = &frames[idx0];
        let kf1 = &frames[idx1];

        let mut pos = Vec::with_capacity(n);
        for i in 0..n {
            let mut xyz = [0.0_f32; 3];
            for c in 0..3 {
                let k = 3 * i + c;
                let p0 = self.pos0[k] + f32::from(kf0.disp[k]) * scale;
                let p1 = self.pos0[k] + f32::from(kf1.disp[k]) * scale;
                xyz[c] = p0 + alpha * (p1 - p0);
            }
            pos.push(xyz);
        }

        let c0 = kf0.cell.unwrap_or(self.cell0);
        let c1 = kf1.cell.unwrap_or(self.cell0);
        let mut cell = [0.0_f32; 9];
        for j in 0..9 {
            cell[j] = c0[j] + alpha * (c1[j] - c0[j]);
        }

        let mut t4_df = vec![[0.0_f32; 3]; n];
        if let (Some(df0), Some(df1)) = (&kf0.t4_df, &kf1.t4_df) {
            let m0 = kf0.f_t4_max_ev_a / 127.0;
            let m1 = kf1.f_t4_max_ev_a / 127.0;
            for (i, slot) in t4_df.iter_mut().enumerate() {
                for c in 0..3 {
                    let k = 3 * i + c;
                    let v0 = f32::from(df0[k]) * m0;
                    let v1 = f32::from(df1[k]) * m1;
                    slot[c] = v0 + alpha * (v1 - v0);
                }
            }
        }

        let mut calm = vec![0.0_f32; n];
        if let (Some(q0), Some(q1)) = (&kf0.calm_q, &kf1.calm_q) {
            for i in 0..n {
                let g0 = f32::from(q0[i]) * 0.02;
                let g1 = f32::from(q1[i]) * 0.02;
                calm[i] = g0 + alpha * (g1 - g0);
            }
        }

        // Worldline trail for hero atom from frame 0 up to interpolated `step`.
        let h = self.hero_atom_index.min(n.saturating_sub(1));
        let mut trail = Vec::with_capacity(idx0 + 2);
        for kf in &frames[..=idx0] {
            trail.push([
                self.pos0[3 * h] + f32::from(kf.disp[3 * h]) * scale,
                self.pos0[3 * h + 1] + f32::from(kf.disp[3 * h + 1]) * scale,
                self.pos0[3 * h + 2] + f32::from(kf.disp[3 * h + 2]) * scale,
            ]);
        }
        if alpha > 1e-4
            && let Some(&cur_hero) = pos.get(h)
        {
            trail.push(cur_hero);
        }

        (pos, cell, t4_df, calm, trail)
    }

    pub fn interpolate_step(&self, step: usize) -> DualArmSnapshot {
        let n = usize::from(self.header.n_atoms);
        let (passive_pos, passive_cell, passive_t4_df, passive_calm, passive_trail) =
            self.interpolate_arm(&self.passive_frames, step);
        let (active_pos, cell, active_t4_df, active_calm, active_trail) =
            self.interpolate_arm(&self.active_frames, step);

        // Compare passive T4 noise at `step` vs active.
        let mut t4_df = Vec::with_capacity(n);
        let mut calm_gamma = Vec::with_capacity(n);
        let mut peak_calm_gamma = 0.0_f32;
        let mut atom_displacements_a = Vec::with_capacity(n);
        let mut max_displacement_a = 0.0_f32;

        for i in 0..n {
            let pdf = passive_t4_df[i];
            let adf = active_t4_df[i];
            let p_norm2 = pdf[0] * pdf[0] + pdf[1] * pdf[1] + pdf[2] * pdf[2];
            let a_norm2 = adf[0] * adf[0] + adf[1] * adf[1] + adf[2] * adf[2];
            let chosen_df = if p_norm2 >= a_norm2 {
                [pdf[0] - adf[0], pdf[1] - adf[1], pdf[2] - adf[2]]
            } else {
                adf
            };
            // When passive and active have identical step-0 T4 vectors before escalation, keep passive T4 noise visible.
            let final_df = if p_norm2 > 1e-12
                && (chosen_df[0].powi(2) + chosen_df[1].powi(2) + chosen_df[2].powi(2)) < 1e-12
            {
                pdf
            } else {
                chosen_df
            };
            t4_df.push(final_df);

            let g = active_calm[i].max(passive_calm[i]);
            peak_calm_gamma = peak_calm_gamma.max(g);
            calm_gamma.push(g);

            let d = dist3(passive_pos[i], active_pos[i]);
            max_displacement_a = max_displacement_a.max(d);
            atom_displacements_a.push(d);
        }

        let passive_closest_pair = find_closest_pair(&passive_pos);
        let active_closest_pair = find_closest_pair(&active_pos);
        let closest_pair = match (passive_closest_pair, active_closest_pair) {
            (Some((pa, pb, pd)), Some((aa, ab, ad))) => {
                if pd <= ad {
                    Some((pa, pb, pd, dist3(active_pos[pa], active_pos[pb])))
                } else {
                    Some((aa, ab, dist3(passive_pos[aa], passive_pos[ab]), ad))
                }
            }
            (None, Some((aa, ab, ad))) => Some((aa, ab, ad, ad)),
            (Some((pa, pb, pd)), None) => Some((pa, pb, pd, pd)),
            (None, None) => None,
        };

        let bonds = perceive_bonds(&self.atomic_numbers, &active_pos);
        let passive_bonds = if max_displacement_a > 0.35 {
            perceive_bonds(&self.atomic_numbers, &passive_pos)
        } else {
            bonds.clone()
        };

        DualArmSnapshot {
            step,
            atomic_numbers: self.atomic_numbers.clone(),
            passive_pos,
            active_pos,
            passive_cell,
            cell,
            t4_df,
            passive_t4_df,
            active_t4_df,
            calm_gamma,
            peak_calm_gamma,
            atom_displacements_a,
            max_displacement_a,
            closest_pair,
            passive_closest_pair,
            active_closest_pair,
            hero_atom_index: self.hero_atom_index,
            passive_trail,
            active_trail,
            passive_bonds,
            bonds,
        }
    }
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

    fn sample_odd_atom_archive(sha24_hex: &str, n_atoms: u16) -> LptrajArchive {
        let n = usize::from(n_atoms);
        let prefix12 = hex_decode_prefix::<12>(sha24_hex).expect("valid 24-char hex");
        let atomic_numbers: Vec<u8> = (0..n)
            .map(|i| match i % 3 {
                0 => 3,  // Li
                1 => 15, // P
                _ => 16, // S
            })
            .collect();
        let cell0 = [10.0, 0.0, 0.0, 0.0, 10.0, 0.0, 0.0, 0.0, 10.0];
        let mut pos0 = Vec::with_capacity(3 * n);
        for i in 0..n {
            pos0.push((i as f32) * 1.45);
            pos0.push(((i % 2) as f32) * 0.90);
            pos0.push(((i % 3) as f32) * 0.75);
        }

        let mk_kf = |step: u16, shift: i16, t4_max: f32, gamma_q: u8| LptrajKeyframe {
            step,
            reserved: 0,
            f_t4_max_ev_a: t4_max,
            frame_sha256_prefix8: [0x10, 0xe0, 0x54, 0xf1, 0x9a, 0x02, 0x5e, 0x70],
            cell: Some([
                10.0 + f32::from(step) * 0.01,
                0.0,
                0.0,
                0.0,
                10.0 - f32::from(step) * 0.01,
                0.0,
                0.0,
                0.0,
                10.0,
            ]),
            disp: (0..(3 * n))
                .map(|k| {
                    if k < 3 {
                        shift * 4 // atom 0 is hopping Li+ hero atom
                    } else {
                        shift
                    }
                })
                .collect(),
            t4_df: Some(
                (0..(3 * n))
                    .map(|k| if k % 3 == 0 { 127_i8 } else { -64_i8 })
                    .collect(),
            ),
            calm_q: Some(vec![gamma_q; n]),
        };

        LptrajArchive {
            header: LptrajHeader {
                version: LPT1_VERSION,
                flags: HAS_T4_VECTORS | HAS_CALM_GAMMA | HAS_DEFORMING_CELL,
                n_atoms,
                n_passive_frames: 2,
                n_active_frames: 2,
                pbc_mask: 0b0111,
                pos_scale_a: 0.001,
                initial_sha256_prefix12: prefix12,
            },
            atomic_numbers,
            cell0,
            pos0,
            passive_frames: vec![mk_kf(0, 0, 0.25, 25), mk_kf(10, 300, 0.50, 80)],
            active_frames: vec![mk_kf(0, 0, 0.0, 25), mk_kf(10, 100, 0.0, 45)],
            hero_atom_index: 0,
            max_arm_displacement_a: 0.8,
        }
    }

    #[test]
    fn lpt1_encode_decode_round_trip_and_interpolation_exact() {
        // Odd n_atoms = 5 exercises pad4 alignment on atomic_numbers, disp, t4_df, and calm_q!
        let orig = sample_odd_atom_archive("10e054f19a025e70cc3a7169", 5);
        let bytes = orig.encode_lpt1().expect("encode LPT1");
        assert_eq!(&bytes[0..4], b"LPT1");
        assert_eq!(bytes.len() % 4, 0, "all LPT1 blocks are 4-byte aligned");

        let b64 = encode_base64(&bytes);
        let from_b64 = decode_base64_any(&b64).expect("decode base64");
        assert_eq!(from_b64, bytes);

        let decoded = LptrajArchive::from_bytes(&bytes).expect("decode LPT1");
        assert_eq!(decoded.header, orig.header);
        assert_eq!(decoded.atomic_numbers, orig.atomic_numbers);
        assert_eq!(decoded.cell0, orig.cell0);
        assert_eq!(decoded.pos0, orig.pos0);
        assert_eq!(decoded.passive_frames, orig.passive_frames);
        assert_eq!(decoded.active_frames, orig.active_frames);
        assert_eq!(decoded.hero_atom_index, 0);

        // Midpoint step = 5 interpolates halfway between step 0 and step 10.
        let snap = decoded.interpolate_step(5);
        assert_eq!(snap.step, 5);
        assert!((snap.passive_pos[0][0] - 0.600).abs() < 1e-5);
        assert!((snap.active_pos[0][0] - 0.200).abs() < 1e-5);
        assert!((snap.atom_displacements_a[0] - 0.400 * 3.0_f32.sqrt()).abs() < 1e-4);
        assert!((snap.t4_df[0][0] - 0.375).abs() < 1e-4);
        assert!((snap.calm_gamma[0] - 1.05).abs() < 1e-4);
        assert_eq!(snap.active_trail.len(), 2);
    }

    #[test]
    fn lpt1_rejects_sha256_prefix_mismatch_and_malformed_headers() {
        let comp = SimulatorComparison::bundled_torchsim_a100().expect("bundled cantor");
        let n_atoms = comp.doc.atom_count as u16;
        let matching =
            sample_odd_atom_archive(&comp.doc.initial_structure_commitment_sha256[..24], n_atoms);
        matching
            .verify_against_comparison(&comp)
            .expect("matching SHA-256 prefix and atom count must verify");

        let mut wrong_sha = matching.clone();
        wrong_sha.header.initial_sha256_prefix12[11] ^= 0x01;
        let err = wrong_sha
            .verify_against_comparison(&comp)
            .expect_err("must reject 1-bit SHA-256 commitment prefix mismatch");
        assert!(err.contains("SHA-256 prefix mismatch"), "got: {err}");

        let mut wrong_count = matching.clone();
        wrong_count.header.n_atoms += 1;
        assert!(wrong_count.verify_against_comparison(&comp).is_err());

        let mut raw = matching.encode_lpt1().expect("encode");
        raw[0] = b'X';
        assert!(LptrajArchive::from_bytes(&raw).is_err());

        let valid_raw = matching.encode_lpt1().expect("encode");
        assert!(LptrajArchive::from_bytes(&valid_raw[..valid_raw.len() - 4]).is_err());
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
}

#[cfg(test)]
impl SymmetryBound {
    fn projected_check_zero(&self, proj: &SymmetryProjection) -> [f64; 3] {
        proj.projected_force_ev_per_a(1).unwrap_or([1.0, 1.0, 1.0])
    }
}
