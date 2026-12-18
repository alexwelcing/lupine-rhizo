//! Unified `LPT1` & `LPT2` scale binary trajectory codec, commitment verifier, and `O(N)` interpolator.
//!
//! ### `LPT2` Binary Wire Layout (Little-Endian, 4-Byte Aligned)
//! - **Header (`64` bytes)**:
//!   - `0..4`:   `magic = b"LPT2"`
//!   - `4..6`:   `version: u16 = 2`
//!   - `6..8`:   `flags: u16` (`HAS_T4_VECTORS | HAS_CALM_GAMMA | HAS_DEFORMING_CELL | HAS_PERIODIC_REANCHORS | HAS_FORCE_MAG`)
//!   - `8..12`:  `n_atoms: u32` (`1..=250_000`)
//!   - `12..16`: `n_passive_frames: u32` (`>= 1`)
//!   - `16..20`: `n_active_frames: u32` (`>= 1`)
//!   - `20..22`: `pbc_mask: u16`
//!   - `22..24`: `reanchor_stride: u16`
//!   - `24..28`: `pos_scale_a: f32` (`> 0`, finite)
//!   - `28..32`: `reserved: u32 = 0`
//!   - `32..64`: `initial_sha256: [u8; 32]` (full 32-byte structure commitment digest)
//! - **Anchor Block**:
//!   - `atomic_numbers: u8[n_atoms]` zero-padded to `pad4(n_atoms)`
//!   - `cell0: f32[9]` (`36` bytes)
//!   - `pos0: f32[3 * n_atoms]` (`12 * n_atoms` bytes)
//! - **Keyframes (`n_passive_frames` passive, then `n_active_frames` active; running anchor resets to `pos0` per arm)**:
//!   - `0..8`:   `step: u64`
//!   - `8..16`:  `sim_time_fs: f64`
//!   - `16..18`: `kf_flags: u16` (`KF_FLAG_REANCHOR = 0x0001`)
//!   - `18..20`: `kf_reserved: u16 = 0`
//!   - `20..24`: `f_t4_max_ev_a: f32`
//!   - `24..28`: `f_mag_max_ev_a: f32`
//!   - `28..36`: `frame_sha256_prefix8: [u8; 8]`
//!   - Optional `cell: f32[9]` (`36` bytes) when `HAS_DEFORMING_CELL`
//!   - Coordinates:
//!     - When `KF_FLAG_REANCHOR` is set: `reanchor_pos: f32[3 * n_atoms]` (`12 * n_atoms` bytes); becomes running anchor!
//!     - Otherwise: `disp: i16[3 * n_atoms]` zero-padded to `pad4(6 * n_atoms)` relative to running anchor
//!   - Optional `t4_df: i8[3 * n_atoms]` zero-padded to `pad4(3 * n_atoms)` when `HAS_T4_VECTORS` (outward-rounded)
//!   - Optional `calm_milli: u16[n_atoms]` zero-padded to `pad4(2 * n_atoms)` when `HAS_CALM_GAMMA` (outward-rounded `0.001` units)
//!   - Optional `force_mag_q8: u8[n_atoms]` zero-padded to `pad4(n_atoms)` when `HAS_FORCE_MAG` (outward-rounded `q8`)

use crate::codec::{hex_decode_exact, hex_decode_prefix, hex_encode, pad4};
use crate::commitment::{
    canonical_structure_commitment_sha256, verify_archive_sha256_against_comparison,
};
use crate::comparison::SimulatorComparisonDoc;

pub const LPT1_MAGIC: &[u8; 4] = b"LPT1";
pub const LPT1_VERSION: u16 = 1;
pub const LPT1_HEADER_BYTES: usize = 32;
pub const LPT1_MAX_ATOMS: usize = 20_000;

pub const LPT2_MAGIC: &[u8; 4] = b"LPT2";
pub const LPT2_VERSION: u16 = 2;
pub const LPT2_HEADER_BYTES: usize = 64;
pub const LPT2_MAX_ATOMS: usize = 250_000;

pub const HAS_T4_VECTORS: u16 = 0x0001;
pub const HAS_CALM_GAMMA: u16 = 0x0002;
pub const HAS_DEFORMING_CELL: u16 = 0x0004;
pub const HAS_PERIODIC_REANCHORS: u16 = 0x0008;
pub const HAS_FORCE_MAG: u16 = 0x0010;

const KNOWN_LPT1_FLAGS: u16 = HAS_T4_VECTORS | HAS_CALM_GAMMA | HAS_DEFORMING_CELL;
const KNOWN_LPT2_FLAGS: u16 =
    HAS_T4_VECTORS | HAS_CALM_GAMMA | HAS_DEFORMING_CELL | HAS_PERIODIC_REANCHORS | HAS_FORCE_MAG;

pub const KF_FLAG_REANCHOR: u16 = 0x0001;
const KNOWN_LPT2_KF_FLAGS: u16 = KF_FLAG_REANCHOR;

/// Automatic re-anchor displacement ceiling (`12.0 Å`), guaranteeing
/// `pos_scale_a <= 12.0 / 32767.0 ≈ 0.000366 Å` (`< 5e-4 Å` 3D quantization error).
pub const LPT2_REANCHOR_DISP_THRESHOLD_A: f32 = 12.0;

/// Unquantized input frame for [`encode_lpt2_frames`].
#[derive(Clone, Debug, PartialEq)]
pub struct RawTrajectoryFrame {
    pub step: u64,
    pub sim_time_fs: f64,
    pub atomic_numbers: Vec<u8>,
    pub cell: [f32; 9],
    pub positions: Vec<[f32; 3]>,
    pub frame_commitment_sha256: Option<String>,
    pub f_t4_max_ev_a: f32,
    pub t4_force_vectors: Option<Vec<[f32; 3]>>,
    pub calm_gamma: Option<Vec<f32>>,
    pub f_mag_max_ev_a: f32,
    pub force_magnitudes_ev_a: Option<Vec<f32>>,
}

impl RawTrajectoryFrame {
    /// Construct a minimal raw trajectory frame with optional channels defaulted to `None`.
    pub fn new(
        step: u64,
        sim_time_fs: f64,
        atomic_numbers: Vec<u8>,
        cell: [f32; 9],
        positions: Vec<[f32; 3]>,
    ) -> Self {
        Self {
            step,
            sim_time_fs,
            atomic_numbers,
            cell,
            positions,
            frame_commitment_sha256: None,
            f_t4_max_ev_a: 0.0,
            t4_force_vectors: None,
            calm_gamma: None,
            f_mag_max_ev_a: 0.0,
            force_magnitudes_ev_a: None,
        }
    }
}

/// Unified header covering both `LPT1` (version 1) and `LPT2` (version 2) archives.
#[derive(Clone, Debug, PartialEq)]
pub struct UnifiedLptrajHeader {
    pub version: u16,
    pub flags: u16,
    pub n_atoms: u32,
    pub n_passive_frames: u32,
    pub n_active_frames: u32,
    pub pbc_mask: u16,
    pub reanchor_stride: u16,
    pub pos_scale_a: f32,
    /// `24` lowercase hex chars for `LPT1` (12-byte prefix), or `64` lowercase hex chars for `LPT2` (full 32-byte digest).
    pub initial_sha256_hex: String,
}

impl UnifiedLptrajHeader {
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
}

/// Unified keyframe representation for both `LPT1` and `LPT2`.
#[derive(Clone, Debug, PartialEq)]
pub struct UnifiedLptrajKeyframe {
    pub step: u64,
    pub sim_time_fs: f64,
    pub kf_flags: u16,
    pub f_t4_max_ev_a: f32,
    pub f_mag_max_ev_a: f32,
    pub frame_sha256_prefix8_hex: String,
    pub cell: Option<[f32; 9]>,
    /// `3 * n_atoms` full `f32` coordinates when `KF_FLAG_REANCHOR` is set (`None` otherwise).
    pub reanchor_pos: Option<Vec<f32>>,
    /// `3 * n_atoms` `i16` deltas relative to the active anchor when not a re-anchor (empty when `reanchor_pos` is `Some`).
    pub disp: Vec<i16>,
    /// Precomputed index in the arm's keyframe slice holding the active `reanchor_pos`,
    /// or `None` when deltas are anchored directly to `archive.pos0`.
    pub anchor_keyframe_index: Option<usize>,
    /// Outward-rounded T4 force-error vectors (`3 * n_atoms` `i8`, scaled by `f_t4_max_ev_a / 127.0`).
    pub t4_df: Option<Vec<i8>>,
    /// Outward-rounded CALM `γ` in `0.001` milli-units (`u16`, up to `65.535` in `LPT2`; mapped from `u8 * 20` in `LPT1`).
    pub calm_milli: Option<Vec<u16>>,
    /// Outward-rounded per-atom force magnitudes (`u8`, scaled by `f_mag_max_ev_a / 255.0`).
    pub force_mag_q8: Option<Vec<u8>>,
}

impl UnifiedLptrajKeyframe {
    #[inline]
    pub fn is_reanchor(&self) -> bool {
        (self.kf_flags & KF_FLAG_REANCHOR) != 0
    }
}

/// Interpolated single-arm state at an arbitrary `u64` simulation step.
#[derive(Clone, Debug, PartialEq)]
pub struct InterpolatedArmState {
    pub step: u64,
    pub sim_time_fs: f64,
    pub positions: Vec<[f32; 3]>,
    pub cell: [f32; 9],
    pub t4_df: Vec<[f32; 3]>,
    pub calm_gamma: Vec<f32>,
    pub force_mag_ev_a: Vec<f32>,
    pub hero_trail: Vec<[f32; 3]>,
}

/// Interpolated dual-arm (`passive` vs. `active`) state at an arbitrary `u64` simulation step.
#[derive(Clone, Debug, PartialEq)]
pub struct InterpolatedDualArmStep {
    pub step: u64,
    pub atomic_numbers: Vec<u8>,
    pub passive: InterpolatedArmState,
    pub active: InterpolatedArmState,
    pub primary_t4_df: Vec<[f32; 3]>,
    pub combined_calm_gamma: Vec<f32>,
    pub peak_calm_gamma: f32,
    pub atom_displacements_a: Vec<f32>,
    pub max_displacement_a: f32,
    pub hero_atom_index: usize,
}

/// Unified decoded binary trajectory archive (`LPT1` or `LPT2`).
#[derive(Clone, Debug, PartialEq)]
pub struct UnifiedLptrajArchive {
    pub header: UnifiedLptrajHeader,
    pub atomic_numbers: Vec<u8>,
    pub cell0: [f32; 9],
    pub pos0: Vec<f32>,
    pub passive_frames: Vec<UnifiedLptrajKeyframe>,
    pub active_frames: Vec<UnifiedLptrajKeyframe>,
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
            .ok_or_else(|| "LPTRAJ cursor overflow.".to_string())?;
        if end > self.buf.len() {
            return Err(format!(
                "Truncated LPTRAJ archive: needed {end} bytes, have {}.",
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

    fn read_u32(&mut self) -> Result<u32, String> {
        let s = self.take(4)?;
        Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }

    fn read_u64(&mut self) -> Result<u64, String> {
        let s = self.take(8)?;
        Ok(u64::from_le_bytes([
            s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
        ]))
    }

    fn read_f32(&mut self) -> Result<f32, String> {
        let s = self.take(4)?;
        Ok(f32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }

    fn read_f64(&mut self) -> Result<f64, String> {
        let s = self.take(8)?;
        Ok(f64::from_le_bytes([
            s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
        ]))
    }
}

#[inline]
fn dist3(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    (dx * dx + dy * dy + dz * dz).sqrt()
}

#[inline]
fn resolved_coord_at(
    pos0: &[f32],
    frames: &[UnifiedLptrajKeyframe],
    frame_idx: usize,
    coord_idx: usize,
    scale: f32,
) -> f32 {
    let kf = &frames[frame_idx];
    if let Some(ref full) = kf.reanchor_pos {
        return full[coord_idx];
    }
    let anchor_slice = match kf.anchor_keyframe_index {
        Some(a_idx) => frames[a_idx].reanchor_pos.as_deref().unwrap_or(pos0),
        None => pos0,
    };
    anchor_slice[coord_idx] + f32::from(kf.disp[coord_idx]) * scale
}

/// Outward-round a signed force-error component `v` into `-127..=127` away from zero
/// so `|q as f32 * (f_t4_max / 127.0)| >= |v|` holds in IEEE-754 `f32`.
#[inline]
fn quantize_t4_outward_i8(v: f32, f_t4_max: f32) -> i8 {
    if !v.is_finite() || v == 0.0 || !f_t4_max.is_finite() || f_t4_max <= 0.0 {
        return 0;
    }
    let abs_v = v.abs();
    let unit = f_t4_max / 127.0_f32;
    let mut q_mag = ((f64::from(abs_v) / f64::from(f_t4_max)) * 127.0)
        .ceil()
        .clamp(1.0, 127.0) as i16;
    if (q_mag as f32) * unit < abs_v && q_mag < 127 {
        q_mag += 1;
    }
    if v > 0.0 {
        q_mag as i8
    } else {
        -(q_mag as i8)
    }
}

/// Outward-round a non-negative `CALM γ` float into `0.001` milli-units (`u16`, up to `65.535`)
/// so `f32::from(q) * 0.001_f32 >= gamma` holds without over-bumping exact binary32 literals like `12.345_f32`.
#[inline]
fn quantize_calm_outward_milli_u16(gamma: f32) -> u16 {
    if !gamma.is_finite() || gamma <= 0.0 {
        return 0;
    }
    let mut q = (gamma * 1000.0_f32).ceil().clamp(0.0, f32::from(u16::MAX)) as u16;
    if (f32::from(q) * 0.001_f32) < gamma && q < u16::MAX {
        q += 1;
    }
    q
}

/// Outward-round a non-negative force magnitude into `u8` (`0..=255`) against `f_mag_max / 255.0`.
#[inline]
fn quantize_force_mag_outward_u8(mag: f32, f_mag_max: f32) -> u8 {
    if !mag.is_finite() || mag <= 0.0 || !f_mag_max.is_finite() || f_mag_max <= 0.0 {
        return 0;
    }
    let unit = f_mag_max / 255.0_f32;
    let mut q = ((f64::from(mag) / f64::from(f_mag_max)) * 255.0)
        .ceil()
        .clamp(1.0, 255.0) as u16;
    if (q as f32) * unit < mag && q < 255 {
        q += 1;
    }
    q as u8
}

/// Encode passive and active raw trajectory arms into a self-contained `LPT2` binary buffer.
///
/// Automatically emits a `KF_FLAG_REANCHOR` full-`f32` keyframe whenever:
/// 1. Any atom's Euclidean displacement from the current running anchor exceeds `12.0 Å`, OR
/// 2. `reanchor_stride > 0` and `frame_idx > 0 && frame_idx % usize::from(reanchor_stride) == 0`.
///
/// This guarantees `pos_scale_a <= 12.0 / 32767.0 ≈ 0.000366 Å` (`< 5e-4 Å` 3D precision)
/// even across `100+ Å` diffusive runs and `> 65,535` simulation steps.
pub fn encode_lpt2_frames(
    passive: &[RawTrajectoryFrame],
    active: &[RawTrajectoryFrame],
    initial_sha256_hex: &str,
    pbc_mask: u16,
    reanchor_stride: u16,
) -> Result<Vec<u8>, String> {
    if passive.is_empty() || active.is_empty() {
        return Err("LPT2 encode requires >= 1 passive and >= 1 active frame.".into());
    }
    if u32::try_from(passive.len()).is_err() || u32::try_from(active.len()).is_err() {
        return Err("LPT2 frame count exceeds u32::MAX.".into());
    }
    let initial_sha256 = hex_decode_exact::<32>(initial_sha256_hex.trim())?;

    let n = passive[0].atomic_numbers.len();
    if !(1..=LPT2_MAX_ATOMS).contains(&n) {
        return Err(format!(
            "LPT2 n_atoms {n} out of supported range 1..={LPT2_MAX_ATOMS}."
        ));
    }
    let atomic_numbers = &passive[0].atomic_numbers;
    let cell0 = passive[0].cell;
    for &c in &cell0 {
        if !c.is_finite() {
            return Err("LPT2 cell0 contains non-finite float.".into());
        }
    }

    let mut has_t4 = false;
    let mut has_calm = false;
    let mut has_deforming_cell = false;
    let mut has_force_mag = false;

    for (arm_label, frames) in [("passive", passive), ("active", active)] {
        for (idx, frame) in frames.iter().enumerate() {
            if frame.atomic_numbers.len() != n || frame.positions.len() != n {
                return Err(format!(
                    "LPT2 '{arm_label}' frame {idx} atom dimension mismatch (expected {n})."
                ));
            }
            if frame.atomic_numbers != *atomic_numbers {
                return Err(format!(
                    "LPT2 '{arm_label}' frame {idx} atomic_numbers disagree with anchor."
                ));
            }
            if !frame.sim_time_fs.is_finite() {
                return Err(format!(
                    "LPT2 '{arm_label}' frame {idx} has non-finite sim_time_fs."
                ));
            }
            if idx > 0 && frame.step < frames[idx - 1].step {
                return Err(format!(
                    "LPT2 '{arm_label}' frame steps are not monotonic ({} -> {}).",
                    frames[idx - 1].step,
                    frame.step
                ));
            }
            for (&c0, &c) in cell0.iter().zip(frame.cell.iter()) {
                if !c.is_finite() {
                    return Err(format!(
                        "LPT2 '{arm_label}' frame {idx} cell contains non-finite float."
                    ));
                }
                if (c - c0).abs() > 1e-7 {
                    has_deforming_cell = true;
                }
            }
            for pos in &frame.positions {
                if !pos[0].is_finite() || !pos[1].is_finite() || !pos[2].is_finite() {
                    return Err(format!(
                        "LPT2 '{arm_label}' frame {idx} contains non-finite coordinates."
                    ));
                }
            }
            if let Some(ref df) = frame.t4_force_vectors {
                if df.len() != n {
                    return Err(format!(
                        "LPT2 '{arm_label}' frame {idx} t4_force_vectors length mismatch."
                    ));
                }
                for v in df {
                    if !v[0].is_finite() || !v[1].is_finite() || !v[2].is_finite() {
                        return Err(format!(
                            "LPT2 '{arm_label}' frame {idx} t4_force_vectors has non-finite value."
                        ));
                    }
                }
                has_t4 = true;
            }
            if let Some(ref cg) = frame.calm_gamma {
                if cg.len() != n {
                    return Err(format!(
                        "LPT2 '{arm_label}' frame {idx} calm_gamma length mismatch."
                    ));
                }
                for &g in cg {
                    if !g.is_finite() {
                        return Err(format!(
                            "LPT2 '{arm_label}' frame {idx} calm_gamma has non-finite value."
                        ));
                    }
                }
                has_calm = true;
            }
            if let Some(ref fm) = frame.force_magnitudes_ev_a {
                if fm.len() != n {
                    return Err(format!(
                        "LPT2 '{arm_label}' frame {idx} force_magnitudes_ev_a length mismatch."
                    ));
                }
                for &m in fm {
                    if !m.is_finite() {
                        return Err(format!(
                            "LPT2 '{arm_label}' frame {idx} force_magnitudes_ev_a has non-finite value."
                        ));
                    }
                }
                has_force_mag = true;
            }
        }
    }

    // Pass 1: Plan re-anchor keyframes per arm and measure max non-reanchor axis displacement.
    let stride_usize = usize::from(reanchor_stride);
    let mut any_reanchor = false;
    let mut max_abs_axis_delta = 0.0_f32;

    let mut plan_arm = |frames: &[RawTrajectoryFrame]| -> Vec<bool> {
        let mut reanchors = Vec::with_capacity(frames.len());
        let mut running_anchor: &[[f32; 3]] = &passive[0].positions;
        for (idx, frame) in frames.iter().enumerate() {
            let stride_trigger = stride_usize > 0 && idx > 0 && (idx % stride_usize == 0);
            let disp_trigger = frame
                .positions
                .iter()
                .zip(running_anchor.iter())
                .any(|(&p, &a)| dist3(p, a) > LPT2_REANCHOR_DISP_THRESHOLD_A);

            if stride_trigger || disp_trigger {
                reanchors.push(true);
                running_anchor = &frame.positions;
                any_reanchor = true;
            } else {
                reanchors.push(false);
                for (p, a) in frame.positions.iter().zip(running_anchor.iter()) {
                    for axis in 0..3 {
                        max_abs_axis_delta = max_abs_axis_delta.max((p[axis] - a[axis]).abs());
                    }
                }
            }
        }
        reanchors
    };

    let passive_reanchors = plan_arm(passive);
    let active_reanchors = plan_arm(active);

    let max_safe_scale = LPT2_REANCHOR_DISP_THRESHOLD_A / 32_767.0_f32;
    let mut pos_scale_a = if max_abs_axis_delta <= 0.0 {
        1e-6_f32
    } else {
        (max_abs_axis_delta / 32_767.0_f32).max(1e-7_f32)
    };
    if max_abs_axis_delta > 0.0 && (max_abs_axis_delta / pos_scale_a) > 32_767.0_f32 {
        pos_scale_a = f32::from_bits(pos_scale_a.to_bits() + 1);
    }
    if pos_scale_a > max_safe_scale {
        pos_scale_a = max_safe_scale;
    }

    let mut flags = 0_u16;
    if has_t4 {
        flags |= HAS_T4_VECTORS;
    }
    if has_calm {
        flags |= HAS_CALM_GAMMA;
    }
    if has_deforming_cell {
        flags |= HAS_DEFORMING_CELL;
    }
    if any_reanchor {
        flags |= HAS_PERIODIC_REANCHORS;
    }
    if has_force_mag {
        flags |= HAS_FORCE_MAG;
    }

    // Serialize 64-byte LPT2 Header
    let mut out = Vec::new();
    out.extend_from_slice(LPT2_MAGIC);
    out.extend_from_slice(&LPT2_VERSION.to_le_bytes());
    out.extend_from_slice(&flags.to_le_bytes());
    out.extend_from_slice(&(n as u32).to_le_bytes());
    out.extend_from_slice(&(passive.len() as u32).to_le_bytes());
    out.extend_from_slice(&(active.len() as u32).to_le_bytes());
    out.extend_from_slice(&pbc_mask.to_le_bytes());
    out.extend_from_slice(&reanchor_stride.to_le_bytes());
    out.extend_from_slice(&pos_scale_a.to_le_bytes());
    out.extend_from_slice(&0_u32.to_le_bytes());
    out.extend_from_slice(&initial_sha256);
    debug_assert_eq!(out.len(), LPT2_HEADER_BYTES);

    // Serialize Anchor Block
    out.extend_from_slice(atomic_numbers);
    out.resize(out.len() + (pad4(n) - n), 0);
    for &c in &cell0 {
        out.extend_from_slice(&c.to_le_bytes());
    }
    for pos in &passive[0].positions {
        out.extend_from_slice(&pos[0].to_le_bytes());
        out.extend_from_slice(&pos[1].to_le_bytes());
        out.extend_from_slice(&pos[2].to_le_bytes());
    }

    // Pass 2: Serialize Passive then Active Keyframes
    let write_arm = |out: &mut Vec<u8>,
                     frames: &[RawTrajectoryFrame],
                     reanchors: &[bool]|
     -> Result<(), String> {
        let mut running_anchor: &[[f32; 3]] = &passive[0].positions;
        for (frame, &is_reanchor) in frames.iter().zip(reanchors.iter()) {
            let kf_flags = if is_reanchor { KF_FLAG_REANCHOR } else { 0 };

            let mut f_t4_max = if frame.f_t4_max_ev_a.is_finite() && frame.f_t4_max_ev_a > 0.0 {
                frame.f_t4_max_ev_a
            } else {
                0.0_f32
            };
            if let Some(ref df) = frame.t4_force_vectors {
                let mut max_comp = 0.0_f32;
                for v in df {
                    max_comp = max_comp.max(v[0].abs()).max(v[1].abs()).max(v[2].abs());
                }
                if max_comp > f_t4_max {
                    f_t4_max = max_comp;
                }
                if f_t4_max > 0.0 && 127.0_f32 * (f_t4_max / 127.0_f32) < max_comp {
                    f_t4_max = f32::from_bits(f_t4_max.to_bits() + 1);
                }
            }

            let mut f_mag_max = if frame.f_mag_max_ev_a.is_finite() && frame.f_mag_max_ev_a > 0.0 {
                frame.f_mag_max_ev_a
            } else {
                0.0_f32
            };
            if let Some(ref fm) = frame.force_magnitudes_ev_a {
                let mut max_m = 0.0_f32;
                for &m in fm {
                    max_m = max_m.max(m.max(0.0));
                }
                if max_m > f_mag_max {
                    f_mag_max = max_m;
                }
                if f_mag_max > 0.0 && 255.0_f32 * (f_mag_max / 255.0_f32) < max_m {
                    f_mag_max = f32::from_bits(f_mag_max.to_bits() + 1);
                }
            }

            let sha_prefix8 = match frame.frame_commitment_sha256 {
                Some(ref hex_str) => hex_decode_prefix::<8>(hex_str.trim())?,
                None => {
                    let full_hex = canonical_structure_commitment_sha256(
                        &frame.atomic_numbers,
                        &frame.cell,
                        &frame.positions,
                        pbc_mask,
                    );
                    hex_decode_prefix::<8>(&full_hex)?
                }
            };

            // 36-byte fixed LPT2 keyframe header
            out.extend_from_slice(&frame.step.to_le_bytes());
            out.extend_from_slice(&frame.sim_time_fs.to_le_bytes());
            out.extend_from_slice(&kf_flags.to_le_bytes());
            out.extend_from_slice(&0_u16.to_le_bytes());
            out.extend_from_slice(&f_t4_max.to_le_bytes());
            out.extend_from_slice(&f_mag_max.to_le_bytes());
            out.extend_from_slice(&sha_prefix8);

            if has_deforming_cell {
                for &c in &frame.cell {
                    out.extend_from_slice(&c.to_le_bytes());
                }
            }

            if is_reanchor {
                for pos in &frame.positions {
                    out.extend_from_slice(&pos[0].to_le_bytes());
                    out.extend_from_slice(&pos[1].to_le_bytes());
                    out.extend_from_slice(&pos[2].to_le_bytes());
                }
                running_anchor = &frame.positions;
            } else {
                for (p, a) in frame.positions.iter().zip(running_anchor.iter()) {
                    for axis in 0..3 {
                        let q = ((p[axis] - a[axis]) / pos_scale_a)
                            .round()
                            .clamp(f32::from(i16::MIN), f32::from(i16::MAX))
                            as i16;
                        out.extend_from_slice(&q.to_le_bytes());
                    }
                }
                let disp_raw = 6 * n;
                out.resize(out.len() + (pad4(disp_raw) - disp_raw), 0);
            }

            if has_t4 {
                if let Some(ref df) = frame.t4_force_vectors {
                    for v in df {
                        out.push(quantize_t4_outward_i8(v[0], f_t4_max) as u8);
                        out.push(quantize_t4_outward_i8(v[1], f_t4_max) as u8);
                        out.push(quantize_t4_outward_i8(v[2], f_t4_max) as u8);
                    }
                } else {
                    out.resize(out.len() + 3 * n, 0);
                }
                let df_raw = 3 * n;
                out.resize(out.len() + (pad4(df_raw) - df_raw), 0);
            }

            if has_calm {
                if let Some(ref cg) = frame.calm_gamma {
                    for &g in cg {
                        out.extend_from_slice(&quantize_calm_outward_milli_u16(g).to_le_bytes());
                    }
                } else {
                    out.resize(out.len() + 2 * n, 0);
                }
                let calm_raw = 2 * n;
                out.resize(out.len() + (pad4(calm_raw) - calm_raw), 0);
            }

            if has_force_mag {
                if let Some(ref fm) = frame.force_magnitudes_ev_a {
                    for &m in fm {
                        out.push(quantize_force_mag_outward_u8(m, f_mag_max));
                    }
                } else {
                    out.resize(out.len() + n, 0);
                }
                out.resize(out.len() + (pad4(n) - n), 0);
            }
        }
        Ok(())
    };

    write_arm(&mut out, passive, &passive_reanchors)?;
    write_arm(&mut out, active, &active_reanchors)?;
    Ok(out)
}

type DecodedAnchorBlock = (Vec<u8>, [f32; 9], Vec<f32>);

impl UnifiedLptrajArchive {
    /// Auto-detect and decode either an `LPT1` or `LPT2` binary trajectory archive,
    /// precomputing per-keyframe anchor indices for `O(N)` random-access step interpolation.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < 4 {
            return Err(format!(
                "LPTRAJ archive too short to contain magic header (got {} bytes).",
                bytes.len()
            ));
        }
        match &bytes[0..4] {
            b"LPT1" => Self::decode_lpt1(bytes),
            b"LPT2" => Self::decode_lpt2(bytes),
            _ => Err("Invalid LPTRAJ magic header (expected b\"LPT1\" or b\"LPT2\").".into()),
        }
    }

    fn decode_lpt1(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < LPT1_HEADER_BYTES {
            return Err(format!(
                "LPT1 archive must be at least {LPT1_HEADER_BYTES} bytes (got {}).",
                bytes.len()
            ));
        }
        let mut cur = ByteCursor::new(bytes);
        let _magic = cur.take(4)?;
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
        let n_atoms_u16 = cur.read_u16()?;
        let n = usize::from(n_atoms_u16);
        if !(1..=LPT1_MAX_ATOMS).contains(&n) {
            return Err(format!(
                "LPT1 n_atoms {n} out of supported range 1..={LPT1_MAX_ATOMS}."
            ));
        }
        let n_passive_u16 = cur.read_u16()?;
        let n_active_u16 = cur.read_u16()?;
        if n_passive_u16 == 0 || n_active_u16 == 0 {
            return Err("LPT1 archive requires >= 1 passive and >= 1 active keyframe.".into());
        }
        let pbc_mask = cur.read_u16()?;
        let pos_scale_a = cur.read_f32()?;
        if !pos_scale_a.is_finite() || pos_scale_a <= 0.0 {
            return Err(format!(
                "LPT1 pos_scale_a must be finite and > 0 (got {pos_scale_a})."
            ));
        }
        let sha12 = cur.take(12)?;
        let initial_sha256_hex = hex_encode(sha12);

        let header = UnifiedLptrajHeader {
            version,
            flags,
            n_atoms: u32::from(n_atoms_u16),
            n_passive_frames: u32::from(n_passive_u16),
            n_active_frames: u32::from(n_active_u16),
            pbc_mask,
            reanchor_stride: 0,
            pos_scale_a,
            initial_sha256_hex,
        };

        let (atomic_numbers, cell0, pos0) = Self::read_anchor_block(&mut cur, n)?;

        let read_kf = |cur: &mut ByteCursor<'_>| -> Result<UnifiedLptrajKeyframe, String> {
            let step = u64::from(cur.read_u16()?);
            let _reserved = cur.read_u16()?;
            let f_t4_max_ev_a = cur.read_f32()?;
            if !f_t4_max_ev_a.is_finite() || f_t4_max_ev_a < 0.0 {
                return Err(format!(
                    "LPT1 keyframe at step {step} has invalid f_t4_max_ev_a ({f_t4_max_ev_a})."
                ));
            }
            let fsha = cur.take(8)?;
            let frame_sha256_prefix8_hex = hex_encode(fsha);

            let cell = if header.has_deforming_cell() {
                Some(Self::read_cell9(cur)?)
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

            let calm_milli = if header.has_calm_gamma() {
                let q_bytes = cur.take(pad4(n))?;
                let mut milli = Vec::with_capacity(n);
                for &q in &q_bytes[..n] {
                    milli.push(u16::from(q) * 20);
                }
                Some(milli)
            } else {
                None
            };

            Ok(UnifiedLptrajKeyframe {
                step,
                sim_time_fs: 0.0,
                kf_flags: 0,
                f_t4_max_ev_a,
                f_mag_max_ev_a: 0.0,
                frame_sha256_prefix8_hex,
                cell,
                reanchor_pos: None,
                disp,
                anchor_keyframe_index: None,
                t4_df,
                calm_milli,
                force_mag_q8: None,
            })
        };

        let mut passive_frames = Vec::with_capacity(usize::from(n_passive_u16));
        for _ in 0..n_passive_u16 {
            passive_frames.push(read_kf(&mut cur)?);
        }
        let mut active_frames = Vec::with_capacity(usize::from(n_active_u16));
        for _ in 0..n_active_u16 {
            active_frames.push(read_kf(&mut cur)?);
        }

        if cur.pos != bytes.len() {
            return Err(format!(
                "LPT1 archive has {} unexpected trailing bytes.",
                bytes.len() - cur.pos
            ));
        }

        Self::validate_monotonic_steps("passive", &passive_frames)?;
        Self::validate_monotonic_steps("active", &active_frames)?;

        let (hero_atom_index, max_arm_displacement_a) = Self::analyze_motion_envelope(
            n,
            pos_scale_a,
            &pos0,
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

    fn decode_lpt2(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < LPT2_HEADER_BYTES {
            return Err(format!(
                "LPT2 archive must be at least {LPT2_HEADER_BYTES} bytes (got {}).",
                bytes.len()
            ));
        }
        let mut cur = ByteCursor::new(bytes);
        let _magic = cur.take(4)?;
        let version = cur.read_u16()?;
        if version != LPT2_VERSION {
            return Err(format!(
                "Unsupported LPT2 version {version} (expected {LPT2_VERSION})."
            ));
        }
        let flags = cur.read_u16()?;
        if (flags & !KNOWN_LPT2_FLAGS) != 0 {
            return Err(format!("Unsupported LPT2 flags {flags:#06x}."));
        }
        let n_atoms = cur.read_u32()?;
        let n = n_atoms as usize;
        if !(1..=LPT2_MAX_ATOMS).contains(&n) {
            return Err(format!(
                "LPT2 n_atoms {n} out of supported range 1..={LPT2_MAX_ATOMS}."
            ));
        }
        let n_passive_frames = cur.read_u32()?;
        let n_active_frames = cur.read_u32()?;
        if n_passive_frames == 0 || n_active_frames == 0 {
            return Err("LPT2 archive requires >= 1 passive and >= 1 active keyframe.".into());
        }
        let pbc_mask = cur.read_u16()?;
        let reanchor_stride = cur.read_u16()?;
        let pos_scale_a = cur.read_f32()?;
        if !pos_scale_a.is_finite() || pos_scale_a <= 0.0 {
            return Err(format!(
                "LPT2 pos_scale_a must be finite and > 0 (got {pos_scale_a})."
            ));
        }
        let _reserved = cur.read_u32()?;
        let sha32 = cur.take(32)?;
        let initial_sha256_hex = hex_encode(sha32);

        let header = UnifiedLptrajHeader {
            version,
            flags,
            n_atoms,
            n_passive_frames,
            n_active_frames,
            pbc_mask,
            reanchor_stride,
            pos_scale_a,
            initial_sha256_hex,
        };

        let (atomic_numbers, cell0, pos0) = Self::read_anchor_block(&mut cur, n)?;

        let read_arm = |cur: &mut ByteCursor<'_>,
                        count: u32|
         -> Result<Vec<UnifiedLptrajKeyframe>, String> {
            let cap = count as usize;
            let mut frames = Vec::with_capacity(cap);
            let mut active_anchor_idx: Option<usize> = None;

            for idx in 0..cap {
                let step = cur.read_u64()?;
                let sim_time_fs = cur.read_f64()?;
                if !sim_time_fs.is_finite() {
                    return Err(format!(
                        "LPT2 keyframe at step {step} has non-finite sim_time_fs."
                    ));
                }
                let kf_flags = cur.read_u16()?;
                if (kf_flags & !KNOWN_LPT2_KF_FLAGS) != 0 {
                    return Err(format!(
                        "Unsupported LPT2 keyframe flags {kf_flags:#06x} at step {step}."
                    ));
                }
                let _kf_reserved = cur.read_u16()?;
                let f_t4_max_ev_a = cur.read_f32()?;
                if !f_t4_max_ev_a.is_finite() || f_t4_max_ev_a < 0.0 {
                    return Err(format!(
                        "LPT2 keyframe at step {step} has invalid f_t4_max_ev_a ({f_t4_max_ev_a})."
                    ));
                }
                let f_mag_max_ev_a = cur.read_f32()?;
                if !f_mag_max_ev_a.is_finite() || f_mag_max_ev_a < 0.0 {
                    return Err(format!(
                        "LPT2 keyframe at step {step} has invalid f_mag_max_ev_a ({f_mag_max_ev_a})."
                    ));
                }
                let fsha = cur.take(8)?;
                let frame_sha256_prefix8_hex = hex_encode(fsha);

                let cell = if header.has_deforming_cell() {
                    Some(Self::read_cell9(cur)?)
                } else {
                    None
                };

                let is_reanchor = (kf_flags & KF_FLAG_REANCHOR) != 0;
                let (reanchor_pos, disp, anchor_keyframe_index) = if is_reanchor {
                    let mut full = Vec::with_capacity(3 * n);
                    for _ in 0..(3 * n) {
                        let v = cur.read_f32()?;
                        if !v.is_finite() {
                            return Err(format!(
                                "LPT2 reanchor_pos at step {step} contains non-finite coordinate."
                            ));
                        }
                        full.push(v);
                    }
                    active_anchor_idx = Some(idx);
                    (Some(full), Vec::new(), Some(idx))
                } else {
                    let disp_bytes = cur.take(pad4(6 * n))?;
                    let mut d = Vec::with_capacity(3 * n);
                    for k in 0..(3 * n) {
                        d.push(i16::from_le_bytes([
                            disp_bytes[2 * k],
                            disp_bytes[2 * k + 1],
                        ]));
                    }
                    (None, d, active_anchor_idx)
                };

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

                let calm_milli = if header.has_calm_gamma() {
                    let c_bytes = cur.take(pad4(2 * n))?;
                    let mut milli = Vec::with_capacity(n);
                    for i in 0..n {
                        milli.push(u16::from_le_bytes([c_bytes[2 * i], c_bytes[2 * i + 1]]));
                    }
                    Some(milli)
                } else {
                    None
                };

                let force_mag_q8 = if header.has_force_mag() {
                    let m_bytes = cur.take(pad4(n))?;
                    Some(m_bytes[..n].to_vec())
                } else {
                    None
                };

                frames.push(UnifiedLptrajKeyframe {
                    step,
                    sim_time_fs,
                    kf_flags,
                    f_t4_max_ev_a,
                    f_mag_max_ev_a,
                    frame_sha256_prefix8_hex,
                    cell,
                    reanchor_pos,
                    disp,
                    anchor_keyframe_index,
                    t4_df,
                    calm_milli,
                    force_mag_q8,
                });
            }
            Ok(frames)
        };

        let passive_frames = read_arm(&mut cur, n_passive_frames)?;
        let active_frames = read_arm(&mut cur, n_active_frames)?;

        if cur.pos != bytes.len() {
            return Err(format!(
                "LPT2 archive has {} unexpected trailing bytes.",
                bytes.len() - cur.pos
            ));
        }

        Self::validate_monotonic_steps("passive", &passive_frames)?;
        Self::validate_monotonic_steps("active", &active_frames)?;

        let (hero_atom_index, max_arm_displacement_a) = Self::analyze_motion_envelope(
            n,
            pos_scale_a,
            &pos0,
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

    fn read_cell9(cur: &mut ByteCursor<'_>) -> Result<[f32; 9], String> {
        let mut c = [0.0_f32; 9];
        for slot in &mut c {
            let v = cur.read_f32()?;
            if !v.is_finite() {
                return Err("LPTRAJ cell contains non-finite float.".into());
            }
            *slot = v;
        }
        Ok(c)
    }

    fn read_anchor_block(cur: &mut ByteCursor<'_>, n: usize) -> Result<DecodedAnchorBlock, String> {
        let z_padded = cur.take(pad4(n))?;
        let atomic_numbers = z_padded[..n].to_vec();
        let cell0 = Self::read_cell9(cur)?;
        let mut pos0 = Vec::with_capacity(3 * n);
        for _ in 0..(3 * n) {
            let v = cur.read_f32()?;
            if !v.is_finite() {
                return Err("LPTRAJ pos0 contains non-finite coordinate.".into());
            }
            pos0.push(v);
        }
        Ok((atomic_numbers, cell0, pos0))
    }

    fn validate_monotonic_steps(
        arm_name: &str,
        frames: &[UnifiedLptrajKeyframe],
    ) -> Result<(), String> {
        for win in frames.windows(2) {
            if win[1].step < win[0].step {
                return Err(format!(
                    "LPTRAJ '{arm_name}' keyframe steps are not monotonic ({} -> {}).",
                    win[0].step, win[1].step
                ));
            }
        }
        Ok(())
    }

    fn analyze_motion_envelope(
        n: usize,
        scale: f32,
        pos0: &[f32],
        atomic_numbers: &[u8],
        passive_frames: &[UnifiedLptrajKeyframe],
        active_frames: &[UnifiedLptrajKeyframe],
    ) -> (usize, f32) {
        let mut cum_path = vec![0.0_f32; n];
        for frames in [active_frames, passive_frames] {
            for idx in 1..frames.len() {
                for (i, slot) in cum_path.iter_mut().enumerate() {
                    let dx = resolved_coord_at(pos0, frames, idx, 3 * i, scale)
                        - resolved_coord_at(pos0, frames, idx - 1, 3 * i, scale);
                    let dy = resolved_coord_at(pos0, frames, idx, 3 * i + 1, scale)
                        - resolved_coord_at(pos0, frames, idx - 1, 3 * i + 1, scale);
                    let dz = resolved_coord_at(pos0, frames, idx, 3 * i + 2, scale)
                        - resolved_coord_at(pos0, frames, idx - 1, 3 * i + 2, scale);
                    *slot += (dx * dx + dy * dy + dz * dz).sqrt();
                }
            }
        }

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
        if !passive_frames.is_empty() && !active_frames.is_empty() {
            let p_last = passive_frames.len() - 1;
            let a_last = active_frames.len() - 1;
            for i in 0..n {
                let dx = resolved_coord_at(pos0, passive_frames, p_last, 3 * i, scale)
                    - resolved_coord_at(pos0, active_frames, a_last, 3 * i, scale);
                let dy = resolved_coord_at(pos0, passive_frames, p_last, 3 * i + 1, scale)
                    - resolved_coord_at(pos0, active_frames, a_last, 3 * i + 1, scale);
                let dz = resolved_coord_at(pos0, passive_frames, p_last, 3 * i + 2, scale)
                    - resolved_coord_at(pos0, active_frames, a_last, 3 * i + 2, scale);
                max_arm_disp = max_arm_disp.max((dx * dx + dy * dy + dz * dz).sqrt());
            }
        }
        for frames in [passive_frames, active_frames] {
            for idx in 0..frames.len() {
                for i in 0..n {
                    let dx = resolved_coord_at(pos0, frames, idx, 3 * i, scale) - pos0[3 * i];
                    let dy =
                        resolved_coord_at(pos0, frames, idx, 3 * i + 1, scale) - pos0[3 * i + 1];
                    let dz =
                        resolved_coord_at(pos0, frames, idx, 3 * i + 2, scale) - pos0[3 * i + 2];
                    max_arm_disp = max_arm_disp.max((dx * dx + dy * dy + dz * dz).sqrt());
                }
            }
        }

        (hero_idx, max_arm_disp)
    }

    /// Minimum simulation step across passive and active keyframes.
    pub fn min_step(&self) -> u64 {
        let p = self.passive_frames.first().map_or(0, |k| k.step);
        let a = self.active_frames.first().map_or(0, |k| k.step);
        p.min(a)
    }

    /// Maximum simulation step across passive and active keyframes.
    pub fn max_step(&self) -> u64 {
        let p = self.passive_frames.last().map_or(0, |k| k.step);
        let a = self.active_frames.last().map_or(0, |k| k.step);
        p.max(a)
    }

    /// Verify this archive's atom count, initial SHA-256 commitment (full 64-hex for `LPT2`,
    /// 24-hex prefix for `LPT1`), and keyframe step monotonicity against a [`SimulatorComparisonDoc`].
    pub fn verify_against_comparison_doc(
        &self,
        comp: &SimulatorComparisonDoc,
    ) -> Result<(), String> {
        let n = self.header.n_atoms as usize;
        if n != comp.atom_count {
            return Err(format!(
                "LPTRAJ atom count ({n}) disagrees with comparison atom_count ({}).",
                comp.atom_count
            ));
        }
        verify_archive_sha256_against_comparison(
            &self.header.initial_sha256_hex,
            &comp.initial_structure_commitment_sha256,
        )?;
        Self::validate_monotonic_steps("passive", &self.passive_frames)?;
        Self::validate_monotonic_steps("active", &self.active_frames)?;
        Ok(())
    }

    /// Resolve exact world-space positions (`Vec<[f32; 3]>`) for `arm_frames[frame_idx]` in `O(N)`.
    pub fn resolved_keyframe_positions(
        &self,
        arm_frames: &[UnifiedLptrajKeyframe],
        frame_idx: usize,
    ) -> Vec<[f32; 3]> {
        let n = self.header.n_atoms as usize;
        let scale = self.header.pos_scale_a;
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            out.push([
                resolved_coord_at(&self.pos0, arm_frames, frame_idx, 3 * i, scale),
                resolved_coord_at(&self.pos0, arm_frames, frame_idx, 3 * i + 1, scale),
                resolved_coord_at(&self.pos0, arm_frames, frame_idx, 3 * i + 2, scale),
            ]);
        }
        out
    }

    /// Random-access `O(N)` linear interpolation of one trajectory arm (`passive_frames` or `active_frames`)
    /// at arbitrary `step: u64`, using `O(log K)` binary search over monotonic keyframe steps and
    /// precomputed `O(1)` per-keyframe anchor resolution.
    pub fn interpolate_arm(
        &self,
        arm_frames: &[UnifiedLptrajKeyframe],
        step: u64,
    ) -> InterpolatedArmState {
        let n = self.header.n_atoms as usize;
        let scale = self.header.pos_scale_a;

        if arm_frames.is_empty() {
            let mut positions = Vec::with_capacity(n);
            for i in 0..n {
                positions.push([self.pos0[3 * i], self.pos0[3 * i + 1], self.pos0[3 * i + 2]]);
            }
            return InterpolatedArmState {
                step,
                sim_time_fs: 0.0,
                positions,
                cell: self.cell0,
                t4_df: vec![[0.0; 3]; n],
                calm_gamma: vec![0.0; n],
                force_mag_ev_a: vec![0.0; n],
                hero_trail: Vec::new(),
            };
        }

        let (idx0, idx1, alpha) = if step <= arm_frames[0].step || arm_frames.len() == 1 {
            (0, 0, 0.0_f32)
        } else if step >= arm_frames[arm_frames.len() - 1].step {
            let last = arm_frames.len() - 1;
            (last, last, 0.0_f32)
        } else {
            let hi = arm_frames.partition_point(|kf| kf.step < step);
            let lo = hi - 1;
            let s0 = arm_frames[lo].step;
            let s1 = arm_frames[hi].step;
            let a = if s1 > s0 {
                (((step - s0) as f64) / ((s1 - s0) as f64)) as f32
            } else {
                0.0
            };
            (lo, hi, a)
        };

        let kf0 = &arm_frames[idx0];
        let kf1 = &arm_frames[idx1];
        let sim_time_fs = kf0.sim_time_fs + f64::from(alpha) * (kf1.sim_time_fs - kf0.sim_time_fs);

        let mut positions = Vec::with_capacity(n);
        for i in 0..n {
            let mut xyz = [0.0_f32; 3];
            for (c, xyz_c) in xyz.iter_mut().enumerate() {
                let k = 3 * i + c;
                let p0 = resolved_coord_at(&self.pos0, arm_frames, idx0, k, scale);
                let p1 = resolved_coord_at(&self.pos0, arm_frames, idx1, k, scale);
                *xyz_c = p0 + alpha * (p1 - p0);
            }
            positions.push(xyz);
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
                for (c, slot_c) in slot.iter_mut().enumerate() {
                    let k = 3 * i + c;
                    let v0 = f32::from(df0[k]) * m0;
                    let v1 = f32::from(df1[k]) * m1;
                    *slot_c = v0 + alpha * (v1 - v0);
                }
            }
        }

        let mut calm_gamma = vec![0.0_f32; n];
        if let (Some(cm0), Some(cm1)) = (&kf0.calm_milli, &kf1.calm_milli) {
            for i in 0..n {
                let g0 = f32::from(cm0[i]) * 0.001;
                let g1 = f32::from(cm1[i]) * 0.001;
                calm_gamma[i] = g0 + alpha * (g1 - g0);
            }
        }

        let mut force_mag_ev_a = vec![0.0_f32; n];
        if let (Some(fm0), Some(fm1)) = (&kf0.force_mag_q8, &kf1.force_mag_q8) {
            let s0 = kf0.f_mag_max_ev_a / 255.0;
            let s1 = kf1.f_mag_max_ev_a / 255.0;
            for i in 0..n {
                let v0 = f32::from(fm0[i]) * s0;
                let v1 = f32::from(fm1[i]) * s1;
                force_mag_ev_a[i] = v0 + alpha * (v1 - v0);
            }
        }

        // Hero atom trail (capped at <= 256 stride-sampled points so even 50k-keyframe runs stay O(1)).
        let h = self.hero_atom_index.min(n.saturating_sub(1));
        let trail_stride = ((idx0 + 1) / 256).max(1);
        let mut hero_trail = Vec::with_capacity(((idx0 + 1) / trail_stride) + 3);
        let mut t_idx = 0_usize;
        while t_idx <= idx0 {
            hero_trail.push([
                resolved_coord_at(&self.pos0, arm_frames, t_idx, 3 * h, scale),
                resolved_coord_at(&self.pos0, arm_frames, t_idx, 3 * h + 1, scale),
                resolved_coord_at(&self.pos0, arm_frames, t_idx, 3 * h + 2, scale),
            ]);
            t_idx += trail_stride;
        }
        if idx0 % trail_stride != 0 {
            hero_trail.push([
                resolved_coord_at(&self.pos0, arm_frames, idx0, 3 * h, scale),
                resolved_coord_at(&self.pos0, arm_frames, idx0, 3 * h + 1, scale),
                resolved_coord_at(&self.pos0, arm_frames, idx0, 3 * h + 2, scale),
            ]);
        }
        if alpha > 1e-4 {
            if let Some(&cur_hero) = positions.get(h) {
                hero_trail.push(cur_hero);
            }
        }

        InterpolatedArmState {
            step,
            sim_time_fs,
            positions,
            cell,
            t4_df,
            calm_gamma,
            force_mag_ev_a,
            hero_trail,
        }
    }

    /// Interpolate both passive and active arms simultaneously at `step: u64`.
    pub fn interpolate_step(&self, step: u64) -> InterpolatedDualArmStep {
        let n = self.header.n_atoms as usize;
        let passive = self.interpolate_arm(&self.passive_frames, step);
        let active = self.interpolate_arm(&self.active_frames, step);

        let mut primary_t4_df = Vec::with_capacity(n);
        let mut combined_calm_gamma = Vec::with_capacity(n);
        let mut peak_calm_gamma = 0.0_f32;
        let mut atom_displacements_a = Vec::with_capacity(n);
        let mut max_displacement_a = 0.0_f32;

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

            let g = active.calm_gamma[i].max(passive.calm_gamma[i]);
            peak_calm_gamma = peak_calm_gamma.max(g);
            combined_calm_gamma.push(g);

            let d = dist3(passive.positions[i], active.positions[i]);
            max_displacement_a = max_displacement_a.max(d);
            atom_displacements_a.push(d);
        }

        InterpolatedDualArmStep {
            step,
            atomic_numbers: self.atomic_numbers.clone(),
            passive,
            active,
            primary_t4_df,
            combined_calm_gamma,
            peak_calm_gamma,
            atom_displacements_a,
            max_displacement_a,
            hero_atom_index: self.hero_atom_index,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lpt2_roundtrip_handles_over_65535_steps_diffusive_reanchors_and_outward_calm_and_t4() {
        let z = vec![3_u8, 15, 16, 17];
        let cell0 = [10.2_f32, 0.0, 0.0, 0.0, 10.2, 0.0, 0.0, 0.0, 10.2];
        let base_pos = vec![
            [0.5_f32, 0.5, 0.5],
            [2.5, 2.5, 2.5],
            [4.5, 4.5, 4.5],
            [6.5, 6.5, 6.5],
        ];
        let init_sha = canonical_structure_commitment_sha256(&z, &cell0, &base_pos, 7);

        let mut passive = Vec::new();
        let mut active = Vec::new();
        // 12 keyframes spanning 0 ..= 250_000 steps and > 88 A of Li+ diffusion!
        for k in 0..=11_u64 {
            let step = if k == 11 { 250_000 } else { k * 20_000 };
            let drift_x = (k as f32) * 8.25; // reaches 90.75 A (> 50 A, triggers multiple 12 A reanchors!)
            let drift_y = (k as f32) * -3.10;
            let drift_z = (k as f32) * 4.40;

            let mut p_pos = base_pos.clone();
            p_pos[0] = [
                base_pos[0][0] + drift_x,
                base_pos[0][1] + drift_y,
                base_pos[0][2] + drift_z,
            ];
            let mut a_pos = p_pos.clone();
            a_pos[0][0] += 0.125 * (k as f32);

            let mut cell_k = cell0;
            cell_k[0] += 0.01 * (k as f32);

            let t4_vec = vec![
                [0.0137_f32, -0.0419, 0.0883],
                [-0.0021, 0.0055, -0.0194],
                [0.0, 0.0, 0.0],
                [0.1124, -0.0771, 0.0312],
            ];
            let calm_vec = vec![42.5_f32, 12.345, 2.5001, 0.0004];
            let fmag_vec = vec![3.75_f32, 1.20, 0.45, 8.90];

            let mut pf =
                RawTrajectoryFrame::new(step, (step as f64) * 0.5, z.clone(), cell_k, p_pos);
            pf.t4_force_vectors = Some(t4_vec.clone());
            pf.calm_gamma = Some(calm_vec.clone());
            pf.force_magnitudes_ev_a = Some(fmag_vec.clone());
            passive.push(pf);

            let mut af =
                RawTrajectoryFrame::new(step, (step as f64) * 0.5, z.clone(), cell_k, a_pos);
            af.t4_force_vectors = Some(t4_vec);
            af.calm_gamma = Some(calm_vec);
            af.force_magnitudes_ev_a = Some(fmag_vec);
            active.push(af);
        }

        let encoded = encode_lpt2_frames(&passive, &active, &init_sha, 7, 0).expect("encode LPT2");
        assert_eq!(&encoded[0..4], LPT2_MAGIC);

        let archive = UnifiedLptrajArchive::from_bytes(&encoded).expect("decode LPT2");
        assert_eq!(archive.header.version, LPT2_VERSION);
        assert_eq!(archive.header.n_atoms, 4);
        assert_eq!(archive.header.initial_sha256_hex, init_sha);
        assert!(archive.header.has_periodic_reanchors());
        assert!(archive.header.has_t4_vectors());
        assert!(archive.header.has_calm_gamma());
        assert!(archive.header.has_deforming_cell());
        assert!(archive.header.has_force_mag());
        assert!(archive.header.pos_scale_a <= LPT2_REANCHOR_DISP_THRESHOLD_A / 32_767.0);
        assert_eq!(archive.max_step(), 250_000);
        assert_eq!(archive.hero_atom_index, 0);

        // Verify multiple reanchors occurred and precision across > 90 A diffusion is < 5e-4 A!
        let reanchor_count = archive
            .active_frames
            .iter()
            .filter(|kf| kf.is_reanchor())
            .count();
        assert!(
            reanchor_count >= 4,
            "expected >= 4 reanchors, got {reanchor_count}"
        );

        for (idx, raw) in active.iter().enumerate() {
            let snap = archive.interpolate_arm(&archive.active_frames, raw.step);
            assert_eq!(snap.step, raw.step);
            assert!((snap.sim_time_fs - raw.sim_time_fs).abs() < 1e-9);
            for i in 0..4 {
                let err = dist3(snap.positions[i], raw.positions[i]);
                assert!(
                    err < 5e-4,
                    "frame {idx} (step {}) atom {i} 3D error {err} >= 5e-4 A",
                    raw.step
                );
                // Outward-rounded T4 force-error vector magnitude never under-estimates |dF_T4|!
                let orig_df = raw.t4_force_vectors.as_ref().unwrap()[i];
                let dec_df = snap.t4_df[i];
                let orig_mag =
                    (orig_df[0] * orig_df[0] + orig_df[1] * orig_df[1] + orig_df[2] * orig_df[2])
                        .sqrt();
                let dec_mag =
                    (dec_df[0] * dec_df[0] + dec_df[1] * dec_df[1] + dec_df[2] * dec_df[2]).sqrt();
                assert!(
                    dec_mag >= orig_mag,
                    "T4 magnitude underestimated at atom {i}: {dec_mag} < {orig_mag}"
                );

                // Outward-rounded CALM gamma never under-estimates input gamma, up to 42.5+!
                let orig_g = raw.calm_gamma.as_ref().unwrap()[i];
                let dec_g = snap.calm_gamma[i];
                assert!(
                    dec_g >= orig_g,
                    "CALM gamma underestimated at atom {i}: {dec_g} < {orig_g}"
                );
                assert!((dec_g - orig_g) < 0.0015);
            }
            assert!((snap.calm_gamma[0] - 42.5).abs() < 1e-5);
            assert!((snap.calm_gamma[1] - 12.345).abs() < 1e-5);
        }

        // Midpoint step interpolation between step 200_000 and 250_000 (step = 225_000)
        let mid = archive.interpolate_step(225_000);
        let expected_mid_x = 0.5 * (active[10].positions[0][0] + active[11].positions[0][0]);
        assert!((mid.active.positions[0][0] - expected_mid_x).abs() < 5e-4);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn decodes_all_8_committed_lpt1_research_trajectories_and_verifies_commitments() {
        use crate::comparison::parse_and_validate_simulator_comparison_json;
        use std::fs;
        use std::path::Path;

        let research_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../desktop/research");
        let traj_dir = research_dir.join("trajectories");

        let pairs = [
            (
                "lammps-cu-pka-cascade-nve.lptraj",
                "lammps_cascade_comparison.lupine.json",
            ),
            (
                "lammps-fe-dumbbell-zbl-relax.lptraj",
                "lammps_fe_dumbbell_zbl.lupine.json",
            ),
            (
                "lammps-si-sw-divacancy-relax.lptraj",
                "lammps_si_sw_divacancy.lupine.json",
            ),
            (
                "lammps-sic-tersoff-zbl-cascade.lptraj",
                "lammps_sic_zbl_cascade.lupine.json",
            ),
            (
                "torchsim-argyrodite-neb-barrier.lptraj",
                "torchsim_argyrodite_a100_neb.lupine.json",
            ),
            (
                "torchsim-bcc-v-born-elastic.lptraj",
                "torchsim_vanadium_a100_born.lupine.json",
            ),
            (
                "torchsim-cantor-hea-relax.lptraj",
                "torchsim_cantor_a100_comparison.lupine.json",
            ),
            (
                "torchsim-water-symplectic-nve.lptraj",
                "torchsim_water_a100_nve.lupine.json",
            ),
        ];

        for (lpt_name, json_name) in pairs {
            let lpt_bytes = fs::read(traj_dir.join(lpt_name)).expect("read .lptraj");
            let json_bytes = fs::read(research_dir.join(json_name)).expect("read .lupine.json");
            let archive = UnifiedLptrajArchive::from_bytes(&lpt_bytes)
                .unwrap_or_else(|e| panic!("failed decoding {lpt_name}: {e}"));
            assert_eq!(archive.header.version, LPT1_VERSION);
            assert_eq!(archive.header.initial_sha256_hex.len(), 24);

            let comp = parse_and_validate_simulator_comparison_json(&json_bytes)
                .unwrap_or_else(|e| panic!("failed parsing {json_name}: {e}"));
            archive
                .verify_against_comparison_doc(&comp)
                .unwrap_or_else(|e| panic!("failed verifying {lpt_name} vs {json_name}: {e}"));

            let mid_step = archive.max_step() / 2;
            let snap = archive.interpolate_step(mid_step);
            assert_eq!(snap.atomic_numbers.len(), comp.atom_count);
            assert_eq!(snap.active.positions.len(), comp.atom_count);
            assert_eq!(snap.passive.positions.len(), comp.atom_count);
        }
    }
}
