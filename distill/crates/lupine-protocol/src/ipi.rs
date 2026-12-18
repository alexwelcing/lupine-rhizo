//! Zero-Python binary `i-PI` socket wire protocol (`STATUS`, `NEEDINIT`, `READY`,
//! `HAVEDATA`, `INIT`, `POSDATA`, `GETFORCE`, `FORCEREADY`, `EXIT`), exact atomic-unit
//! (`Bohr` / `Hartree` / `Ha·Bohr⁻¹`) conversions, and shared loopback WebSocket
//! live steering messages ([`IpiControlMessage`] & [`IpiTelemetryMessage`]).
//!
//! Pure Rust (`#![forbid(unsafe_code)]`) and `wasm32-unknown-unknown`-clean.

use crate::durable_kernels::EV_PER_A3_TO_GPA;
use crate::privacy::assert_no_raw_coordinates;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{self, Cursor, Read, Write};

/// Fixed 12-byte ASCII space-padded message header width in the `i-PI` wire protocol.
pub const IPI_HEADER_BYTES: usize = 12;

/// Maximum supported atom count per `i-PI` frame (`250,000`, matching `LPT2_MAX_ATOMS`).
pub const IPI_MAX_ATOMS: usize = 250_000;

/// Maximum accepted byte length (`16 MiB`) for `INIT` or `FORCEREADY` extra strings.
pub const IPI_MAX_EXTRA_BYTES: usize = 16 * 1024 * 1024;

/// Exact CODATA Bohr radius in Ångströms (`1 Bohr = 0.529177210903 Å`).
pub const BOHR_TO_ANGSTROM: f64 = 0.529_177_210_903;

/// Inverse length conversion factor (`1 Å in Bohr`).
pub const ANGSTROM_TO_BOHR: f64 = 1.0 / BOHR_TO_ANGSTROM;

/// Exact CODATA Hartree energy in electron-volts (`1 Ha = 27.211386245988 eV`).
pub const HARTREE_TO_EV: f64 = 27.211_386_245_988;

/// Inverse energy conversion factor (`1 eV in Hartree`).
pub const EV_TO_HARTREE: f64 = 1.0 / HARTREE_TO_EV;

/// Exact atomic force conversion factor (`1 Ha/Bohr = 51.4220674763259 eV/Å`).
pub const HA_PER_BOHR_TO_EV_PER_A: f64 = HARTREE_TO_EV / BOHR_TO_ANGSTROM;

/// Inverse atomic force conversion factor (`1 eV/Å in Ha/Bohr`).
pub const EV_PER_A_TO_HA_PER_BOHR: f64 = BOHR_TO_ANGSTROM / HARTREE_TO_EV;

// ============================================================================
// Exact Unit Conversion Helpers
// ============================================================================

/// Convert a length from atomic units (`Bohr`) to Ångströms (`Å`).
#[inline]
pub fn bohr_to_angstrom(bohr: f64) -> f64 {
    bohr * BOHR_TO_ANGSTROM
}

/// Convert a length from Ångströms (`Å`) to atomic units (`Bohr`).
#[inline]
pub fn angstrom_to_bohr(angstrom: f64) -> f64 {
    angstrom / BOHR_TO_ANGSTROM
}

/// Convert an energy from atomic units (`Hartree`) to electron-volts (`eV`).
#[inline]
pub fn hartree_to_ev(hartree: f64) -> f64 {
    hartree * HARTREE_TO_EV
}

/// Convert an energy from electron-volts (`eV`) to atomic units (`Hartree`).
#[inline]
pub fn ev_to_hartree(ev: f64) -> f64 {
    ev / HARTREE_TO_EV
}

/// Convert a force component from `eV/Å` to atomic units (`Ha/Bohr`).
#[inline]
pub fn ev_per_a_to_ha_per_bohr(ev_per_a: f64) -> f64 {
    ev_per_a / HA_PER_BOHR_TO_EV_PER_A
}

/// Convert a force component from atomic units (`Ha/Bohr`) to `eV/Å`.
#[inline]
pub fn ha_per_bohr_to_ev_per_a(ha_per_bohr: f64) -> f64 {
    ha_per_bohr * HA_PER_BOHR_TO_EV_PER_A
}

/// Convert a virial energy component (`eV`) at cell volume `volume_a3` (`Å³`) into stress in `GPa`.
///
/// Returns `0.0` if `virial_ev` or `volume_a3` is non-finite or `volume_a3 <= 1e-12`.
#[inline]
pub fn ev_virial_to_gpa(virial_ev: f64, volume_a3: f64) -> f64 {
    if !virial_ev.is_finite() || !volume_a3.is_finite() || volume_a3 <= 1e-12 {
        0.0
    } else {
        (virial_ev / volume_a3) * EV_PER_A3_TO_GPA
    }
}

/// Inverse helper converting a stress component (`GPa`) at cell volume `volume_a3` (`Å³`) into virial (`eV`).
#[inline]
pub fn gpa_to_ev_virial(stress_gpa: f64, volume_a3: f64) -> f64 {
    if !stress_gpa.is_finite() || !volume_a3.is_finite() || volume_a3 <= 0.0 {
        0.0
    } else {
        (stress_gpa / EV_PER_A3_TO_GPA) * volume_a3
    }
}

/// Convert a `3×3` `i-PI` virial tensor in `Hartree` into a symmetrized Voigt-6 stress tensor
/// `[xx, yy, zz, yz, xz, xy]` in `GPa` for cell volume `volume_a3` (`Å³`).
pub fn ha_virial_tensor_to_voigt6_gpa(virial_ha: &[f64; 9], volume_a3: f64) -> [f64; 6] {
    let w_xx = hartree_to_ev(virial_ha[0]);
    let w_yy = hartree_to_ev(virial_ha[4]);
    let w_zz = hartree_to_ev(virial_ha[8]);
    let w_yz = hartree_to_ev(0.5 * (virial_ha[5] + virial_ha[7]));
    let w_xz = hartree_to_ev(0.5 * (virial_ha[2] + virial_ha[6]));
    let w_xy = hartree_to_ev(0.5 * (virial_ha[1] + virial_ha[3]));
    [
        ev_virial_to_gpa(w_xx, volume_a3),
        ev_virial_to_gpa(w_yy, volume_a3),
        ev_virial_to_gpa(w_zz, volume_a3),
        ev_virial_to_gpa(w_yz, volume_a3),
        ev_virial_to_gpa(w_xz, volume_a3),
        ev_virial_to_gpa(w_xy, volume_a3),
    ]
}

/// Transpose a `3×3` matrix stored in flat 9-element order.
#[inline]
pub fn transpose_3x3_matrix(m: &[f64; 9]) -> [f64; 9] {
    [m[0], m[3], m[6], m[1], m[4], m[7], m[2], m[5], m[8]]
}

/// Compute the exact inverse of a `3×3` matrix (`None` if singular or non-finite).
pub fn invert_3x3_matrix(m: &[f64; 9]) -> Option<[f64; 9]> {
    let c00 = m[4] * m[8] - m[5] * m[7];
    let c01 = -(m[3] * m[8] - m[5] * m[6]);
    let c02 = m[3] * m[7] - m[4] * m[6];

    let c10 = -(m[1] * m[8] - m[2] * m[7]);
    let c11 = m[0] * m[8] - m[2] * m[6];
    let c12 = -(m[0] * m[7] - m[1] * m[6]);

    let c20 = m[1] * m[5] - m[2] * m[4];
    let c21 = -(m[0] * m[5] - m[2] * m[3]);
    let c22 = m[0] * m[4] - m[1] * m[3];

    let det = m[0] * c00 + m[1] * c01 + m[2] * c02;
    if !m.iter().all(|v| v.is_finite()) || !det.is_finite() || det.abs() <= 1e-12 {
        return None;
    }
    let inv_det = 1.0 / det;
    Some([
        c00 * inv_det,
        c10 * inv_det,
        c20 * inv_det,
        c01 * inv_det,
        c11 * inv_det,
        c21 * inv_det,
        c02 * inv_det,
        c12 * inv_det,
        c22 * inv_det,
    ])
}

// ============================================================================
// Binary `i-PI` 12-Byte ASCII Headers & Wire Messages
// ============================================================================

/// The 9 canonical 12-byte space-padded ASCII message headers in the `i-PI` socket protocol.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum IpiHeader {
    Status,
    NeedInit,
    Ready,
    HaveData,
    Init,
    PosData,
    GetForce,
    ForceReady,
    Exit,
}

impl IpiHeader {
    /// Trimmed uppercase ASCII token name.
    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Status => "STATUS",
            Self::NeedInit => "NEEDINIT",
            Self::Ready => "READY",
            Self::HaveData => "HAVEDATA",
            Self::Init => "INIT",
            Self::PosData => "POSDATA",
            Self::GetForce => "GETFORCE",
            Self::ForceReady => "FORCEREADY",
            Self::Exit => "EXIT",
        }
    }

    /// Encode into an exact 12-byte ASCII space-padded (`0x20`) `i-PI` wire header.
    #[inline]
    pub const fn to_bytes(self) -> [u8; IPI_HEADER_BYTES] {
        match self {
            Self::Status => *b"STATUS      ",
            Self::NeedInit => *b"NEEDINIT    ",
            Self::Ready => *b"READY       ",
            Self::HaveData => *b"HAVEDATA    ",
            Self::Init => *b"INIT        ",
            Self::PosData => *b"POSDATA     ",
            Self::GetForce => *b"GETFORCE    ",
            Self::ForceReady => *b"FORCEREADY  ",
            Self::Exit => *b"EXIT        ",
        }
    }

    /// Parse a 12-byte ASCII wire header, failing closed on non-ASCII or unknown tags.
    pub fn from_bytes(raw: &[u8; IPI_HEADER_BYTES]) -> Result<Self, String> {
        if !raw.is_ascii() {
            return Err("i-PI wire header contains non-ASCII bytes.".to_string());
        }
        let text = std::str::from_utf8(raw)
            .map_err(|_| "i-PI wire header is not valid ASCII.".to_string())?;
        let token = text.trim_end_matches([' ', '\0']);
        match token {
            "STATUS" => Ok(Self::Status),
            "NEEDINIT" => Ok(Self::NeedInit),
            "READY" => Ok(Self::Ready),
            "HAVEDATA" => Ok(Self::HaveData),
            "INIT" => Ok(Self::Init),
            "POSDATA" => Ok(Self::PosData),
            "GETFORCE" => Ok(Self::GetForce),
            "FORCEREADY" => Ok(Self::ForceReady),
            "EXIT" => Ok(Self::Exit),
            other => Err(format!("Unknown i-PI wire header '{other}'.")),
        }
    }

    /// Write the 12-byte space-padded header to `writer`.
    pub fn write_to<W: Write>(self, writer: &mut W) -> Result<(), String> {
        writer
            .write_all(&self.to_bytes())
            .map_err(|e| format!("Failed writing i-PI '{}' header: {e}", self.as_str()))
    }

    /// Read the next 12-byte header from `reader`.
    ///
    /// Returns `Ok(None)` on clean EOF before the first byte of a header arrives,
    /// and `Err(...)` on mid-header truncation or malformed header bytes.
    pub fn read_from<R: Read>(reader: &mut R) -> Result<Option<Self>, String> {
        let mut buf = [0_u8; IPI_HEADER_BYTES];
        let mut first_read = 0_usize;
        while first_read == 0 {
            match reader.read(&mut buf[..1]) {
                Ok(0) => return Ok(None),
                Ok(n) => first_read = n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(format!("Failed reading i-PI header: {e}")),
            }
        }
        read_exact_retry(reader, &mut buf[1..], "i-PI 12-byte header")?;
        Self::from_bytes(&buf).map(Some)
    }
}

fn read_exact_retry<R: Read>(reader: &mut R, mut dst: &mut [u8], ctx: &str) -> Result<(), String> {
    while !dst.is_empty() {
        match reader.read(dst) {
            Ok(0) => {
                return Err(format!(
                    "Unexpected EOF while reading {ctx} ({} bytes remaining).",
                    dst.len()
                ));
            }
            Ok(n) => {
                dst = &mut dst[n..];
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(format!("I/O error while reading {ctx}: {e}")),
        }
    }
    Ok(())
}

fn read_i32_le<R: Read>(reader: &mut R, ctx: &str) -> Result<i32, String> {
    let mut b = [0_u8; 4];
    read_exact_retry(reader, &mut b, ctx)?;
    Ok(i32::from_le_bytes(b))
}

fn read_f64_le<R: Read>(reader: &mut R, ctx: &str) -> Result<f64, String> {
    let mut b = [0_u8; 8];
    read_exact_retry(reader, &mut b, ctx)?;
    let val = f64::from_le_bytes(b);
    if !val.is_finite() {
        return Err(format!("Non-finite f64 ({val}) encountered in {ctx}."));
    }
    Ok(val)
}

/// `INIT` packet payload (`bead_index: i32`, `nbytes: i32`, `init_bytes: [u8; nbytes]`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IpiInitPacket {
    pub bead_index: i32,
    pub init_bytes: Vec<u8>,
}

impl IpiInitPacket {
    pub fn new(bead_index: i32, init_bytes: impl Into<Vec<u8>>) -> Self {
        Self {
            bead_index,
            init_bytes: init_bytes.into(),
        }
    }

    pub fn from_utf8(bead_index: i32, text: &str) -> Self {
        Self {
            bead_index,
            init_bytes: text.as_bytes().to_vec(),
        }
    }

    pub fn init_str(&self) -> Option<&str> {
        std::str::from_utf8(&self.init_bytes).ok()
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.bead_index < 0 {
            return Err(format!(
                "i-PI INIT bead_index must be >= 0, got {}.",
                self.bead_index
            ));
        }
        if self.init_bytes.len() > IPI_MAX_EXTRA_BYTES {
            return Err(format!(
                "i-PI INIT string length {} exceeds maximum {} bytes.",
                self.init_bytes.len(),
                IPI_MAX_EXTRA_BYTES
            ));
        }
        Ok(())
    }

    pub fn encode_payload(&self) -> Result<Vec<u8>, String> {
        self.validate()?;
        let nbytes = i32::try_from(self.init_bytes.len())
            .map_err(|_| "i-PI INIT payload exceeds i32::MAX.".to_string())?;
        let mut out = Vec::with_capacity(8 + self.init_bytes.len());
        out.extend_from_slice(&self.bead_index.to_le_bytes());
        out.extend_from_slice(&nbytes.to_le_bytes());
        out.extend_from_slice(&self.init_bytes);
        Ok(out)
    }

    pub fn encode_message(&self) -> Result<Vec<u8>, String> {
        let payload = self.encode_payload()?;
        let mut msg = Vec::with_capacity(IPI_HEADER_BYTES + payload.len());
        msg.extend_from_slice(&IpiHeader::Init.to_bytes());
        msg.extend_from_slice(&payload);
        Ok(msg)
    }

    pub fn write_message<W: Write>(&self, writer: &mut W) -> Result<(), String> {
        let bytes = self.encode_message()?;
        writer
            .write_all(&bytes)
            .map_err(|e| format!("Failed writing i-PI INIT message: {e}"))
    }

    pub fn read_payload<R: Read>(reader: &mut R) -> Result<Self, String> {
        let bead_index = read_i32_le(reader, "INIT bead_index")?;
        if bead_index < 0 {
            return Err(format!(
                "Invalid negative i-PI INIT bead_index {bead_index}."
            ));
        }
        let nbytes = read_i32_le(reader, "INIT nbytes")?;
        if nbytes < 0 || (nbytes as usize) > IPI_MAX_EXTRA_BYTES {
            return Err(format!("Invalid i-PI INIT nbytes {nbytes}."));
        }
        let mut init_bytes = vec![0_u8; nbytes as usize];
        if nbytes > 0 {
            read_exact_retry(reader, &mut init_bytes, "INIT init_bytes")?;
        }
        Ok(Self {
            bead_index,
            init_bytes,
        })
    }
}

/// `POSDATA` packet payload:
/// - `9 × f64` cell matrix $h$ in **Bohr** (standard `i-PI` column-vector layout `[a | b | c]`),
/// - `9 × f64` inverse cell matrix $h^{-1}$ in **Bohr⁻¹**,
/// - `i32` `natoms`,
/// - `3 × natoms` `f64` Cartesian coordinates in **Bohr**.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IpiPosData {
    pub cell_bohr: [f64; 9],
    pub cell_inv_bohr: [f64; 9],
    pub positions_bohr: Vec<[f64; 3]>,
}

impl IpiPosData {
    #[inline]
    pub fn natoms(&self) -> usize {
        self.positions_bohr.len()
    }

    /// Build `IpiPosData` from a Lupine row-major `[a; b; c]` cell matrix in `Å` and Cartesian positions in `Å`.
    ///
    /// Transposes `[a; b; c]` into `i-PI`'s column-vector cell convention `[a | b | c]` in `Bohr`
    /// and computes exact `FP64` `cell_inv_bohr` (or `[0.0; 9]` for open/singular cells).
    pub fn from_row_major_angstrom(cell_row_major_a: &[f64; 9], positions_a: &[[f64; 3]]) -> Self {
        let mut row_bohr = [0.0_f64; 9];
        for (dst, &src) in row_bohr.iter_mut().zip(cell_row_major_a.iter()) {
            *dst = angstrom_to_bohr(src);
        }
        let cell_bohr = transpose_3x3_matrix(&row_bohr);
        let cell_inv_bohr = invert_3x3_matrix(&cell_bohr).unwrap_or([0.0; 9]);
        let positions_bohr = positions_a
            .iter()
            .map(|p| {
                [
                    angstrom_to_bohr(p[0]),
                    angstrom_to_bohr(p[1]),
                    angstrom_to_bohr(p[2]),
                ]
            })
            .collect();
        Self {
            cell_bohr,
            cell_inv_bohr,
            positions_bohr,
        }
    }

    /// Convert `IpiPosData` into a Lupine row-major `[a; b; c]` cell matrix in `Å` and Cartesian positions in `Å`.
    pub fn to_row_major_angstrom(&self) -> ([f64; 9], Vec<[f64; 3]>) {
        let row_bohr = transpose_3x3_matrix(&self.cell_bohr);
        let mut cell_a = [0.0_f64; 9];
        for (dst, &src) in cell_a.iter_mut().zip(row_bohr.iter()) {
            *dst = bohr_to_angstrom(src);
        }
        let positions_a = self
            .positions_bohr
            .iter()
            .map(|p| {
                [
                    bohr_to_angstrom(p[0]),
                    bohr_to_angstrom(p[1]),
                    bohr_to_angstrom(p[2]),
                ]
            })
            .collect();
        (cell_a, positions_a)
    }

    /// Convert `IpiPosData` into `f32` row-major `[a; b; c]` cell and `f32` Cartesian positions in `Å`
    /// for `PeriodicCell`, `CalmSidecarModel`, and `LPT2` encoding.
    pub fn to_row_major_angstrom_f32(&self) -> ([f32; 9], Vec<[f32; 3]>) {
        let (cell_a, pos_a) = self.to_row_major_angstrom();
        let mut cell_f32 = [0.0_f32; 9];
        for (dst, &src) in cell_f32.iter_mut().zip(cell_a.iter()) {
            *dst = src as f32;
        }
        let pos_f32 = pos_a
            .iter()
            .map(|p| [p[0] as f32, p[1] as f32, p[2] as f32])
            .collect();
        (cell_f32, pos_f32)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.positions_bohr.is_empty() || self.positions_bohr.len() > IPI_MAX_ATOMS {
            return Err(format!(
                "i-PI POSDATA natoms ({}) must be within 1..={IPI_MAX_ATOMS}.",
                self.positions_bohr.len()
            ));
        }
        if self.cell_bohr.iter().any(|v| !v.is_finite())
            || self.cell_inv_bohr.iter().any(|v| !v.is_finite())
        {
            return Err("i-PI POSDATA cell or inverse cell contains non-finite entries.".into());
        }
        if self
            .positions_bohr
            .iter()
            .any(|p| !p[0].is_finite() || !p[1].is_finite() || !p[2].is_finite())
        {
            return Err("i-PI POSDATA atomic coordinates contain non-finite entries.".into());
        }
        Ok(())
    }

    pub fn encode_payload(&self) -> Result<Vec<u8>, String> {
        self.validate()?;
        let natoms_i32 = i32::try_from(self.positions_bohr.len())
            .map_err(|_| "i-PI POSDATA natoms overflows i32.".to_string())?;
        let mut out = Vec::with_capacity(148 + self.positions_bohr.len() * 24);
        for &v in &self.cell_bohr {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for &v in &self.cell_inv_bohr {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&natoms_i32.to_le_bytes());
        for pos in &self.positions_bohr {
            for &coord in pos {
                out.extend_from_slice(&coord.to_le_bytes());
            }
        }
        Ok(out)
    }

    pub fn encode_message(&self) -> Result<Vec<u8>, String> {
        let payload = self.encode_payload()?;
        let mut msg = Vec::with_capacity(IPI_HEADER_BYTES + payload.len());
        msg.extend_from_slice(&IpiHeader::PosData.to_bytes());
        msg.extend_from_slice(&payload);
        Ok(msg)
    }

    pub fn write_message<W: Write>(&self, writer: &mut W) -> Result<(), String> {
        let bytes = self.encode_message()?;
        writer
            .write_all(&bytes)
            .map_err(|e| format!("Failed writing i-PI POSDATA message: {e}"))
    }

    pub fn read_payload<R: Read>(reader: &mut R) -> Result<Self, String> {
        let mut cell_bohr = [0.0_f64; 9];
        for dst in &mut cell_bohr {
            *dst = read_f64_le(reader, "POSDATA cell_bohr")?;
        }
        let mut cell_inv_bohr = [0.0_f64; 9];
        for dst in &mut cell_inv_bohr {
            *dst = read_f64_le(reader, "POSDATA cell_inv_bohr")?;
        }
        let natoms_raw = read_i32_le(reader, "POSDATA natoms")?;
        if natoms_raw <= 0 || (natoms_raw as usize) > IPI_MAX_ATOMS {
            return Err(format!(
                "Invalid i-PI POSDATA natoms {natoms_raw} (expected 1..={IPI_MAX_ATOMS})."
            ));
        }
        let natoms = natoms_raw as usize;
        let mut raw_coords = vec![0_u8; natoms * 24];
        read_exact_retry(reader, &mut raw_coords, "POSDATA coordinates")?;
        let mut positions_bohr = Vec::with_capacity(natoms);
        for atom_chunk in raw_coords.as_chunks::<24>().0 {
            let x = f64::from_le_bytes([
                atom_chunk[0],
                atom_chunk[1],
                atom_chunk[2],
                atom_chunk[3],
                atom_chunk[4],
                atom_chunk[5],
                atom_chunk[6],
                atom_chunk[7],
            ]);
            let y = f64::from_le_bytes([
                atom_chunk[8],
                atom_chunk[9],
                atom_chunk[10],
                atom_chunk[11],
                atom_chunk[12],
                atom_chunk[13],
                atom_chunk[14],
                atom_chunk[15],
            ]);
            let z = f64::from_le_bytes([
                atom_chunk[16],
                atom_chunk[17],
                atom_chunk[18],
                atom_chunk[19],
                atom_chunk[20],
                atom_chunk[21],
                atom_chunk[22],
                atom_chunk[23],
            ]);
            if !x.is_finite() || !y.is_finite() || !z.is_finite() {
                return Err("Non-finite coordinate in i-PI POSDATA.".to_string());
            }
            positions_bohr.push([x, y, z]);
        }
        Ok(Self {
            cell_bohr,
            cell_inv_bohr,
            positions_bohr,
        })
    }
}

/// `FORCEREADY` packet payload:
/// - `f64` potential energy in **Hartree**,
/// - `i32` `natoms`,
/// - `3 × natoms` `f64` Cartesian forces in **Ha/Bohr**,
/// - `9 × f64` virial tensor in **Hartree**,
/// - `i32` `nbytes_extra` + UTF-8 JSON audit metadata (`extra_bytes`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IpiForceReady {
    pub energy_ha: f64,
    pub forces_ha_per_bohr: Vec<[f64; 3]>,
    pub virial_ha: [f64; 9],
    pub extra_bytes: Vec<u8>,
}

impl IpiForceReady {
    #[inline]
    pub fn natoms(&self) -> usize {
        self.forces_ha_per_bohr.len()
    }

    /// Build `IpiForceReady` from potential energy in `eV`, Cartesian forces in `eV/Å`,
    /// `3×3` virial tensor in `eV`, and optional UTF-8 JSON audit metadata (checked via
    /// [`assert_no_raw_coordinates`] so extra audit strings never leak raw coordinates).
    pub fn from_ev_and_angstrom(
        energy_ev: f64,
        forces_ev_per_a: &[[f64; 3]],
        virial_ev: &[f64; 9],
        audit_json: Option<&Value>,
    ) -> Result<Self, String> {
        let extra_bytes = match audit_json {
            Some(val) => {
                assert_no_raw_coordinates(val, "$.forceready_extra")?;
                serde_json::to_vec(val)
                    .map_err(|e| format!("Failed serializing FORCEREADY extra JSON: {e}"))?
            }
            None => Vec::new(),
        };
        let energy_ha = ev_to_hartree(energy_ev);
        let forces_ha_per_bohr = forces_ev_per_a
            .iter()
            .map(|f| {
                [
                    ev_per_a_to_ha_per_bohr(f[0]),
                    ev_per_a_to_ha_per_bohr(f[1]),
                    ev_per_a_to_ha_per_bohr(f[2]),
                ]
            })
            .collect();
        let mut virial_ha = [0.0_f64; 9];
        for (dst, &src) in virial_ha.iter_mut().zip(virial_ev.iter()) {
            *dst = ev_to_hartree(src);
        }
        let pkt = Self {
            energy_ha,
            forces_ha_per_bohr,
            virial_ha,
            extra_bytes,
        };
        pkt.validate()?;
        Ok(pkt)
    }

    /// Convert `IpiForceReady` into `(energy_ev, forces_ev_per_a, virial_ev)`.
    pub fn to_ev_and_angstrom(&self) -> (f64, Vec<[f64; 3]>, [f64; 9]) {
        let energy_ev = hartree_to_ev(self.energy_ha);
        let forces_ev_per_a = self
            .forces_ha_per_bohr
            .iter()
            .map(|f| {
                [
                    ha_per_bohr_to_ev_per_a(f[0]),
                    ha_per_bohr_to_ev_per_a(f[1]),
                    ha_per_bohr_to_ev_per_a(f[2]),
                ]
            })
            .collect();
        let mut virial_ev = [0.0_f64; 9];
        for (dst, &src) in virial_ev.iter_mut().zip(self.virial_ha.iter()) {
            *dst = hartree_to_ev(src);
        }
        (energy_ev, forces_ev_per_a, virial_ev)
    }

    pub fn extra_str(&self) -> Option<&str> {
        std::str::from_utf8(&self.extra_bytes).ok()
    }

    pub fn extra_json(&self) -> Option<Value> {
        if self.extra_bytes.is_empty() {
            None
        } else {
            serde_json::from_slice(&self.extra_bytes).ok()
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if !self.energy_ha.is_finite() {
            return Err("i-PI FORCEREADY energy_ha must be finite.".into());
        }
        if self.forces_ha_per_bohr.is_empty() || self.forces_ha_per_bohr.len() > IPI_MAX_ATOMS {
            return Err(format!(
                "i-PI FORCEREADY natoms ({}) must be within 1..={IPI_MAX_ATOMS}.",
                self.forces_ha_per_bohr.len()
            ));
        }
        if self
            .forces_ha_per_bohr
            .iter()
            .any(|f| !f[0].is_finite() || !f[1].is_finite() || !f[2].is_finite())
        {
            return Err("i-PI FORCEREADY forces contain non-finite entries.".into());
        }
        if self.virial_ha.iter().any(|v| !v.is_finite()) {
            return Err("i-PI FORCEREADY virial_ha contains non-finite entries.".into());
        }
        if self.extra_bytes.len() > IPI_MAX_EXTRA_BYTES {
            return Err(format!(
                "i-PI FORCEREADY extra_bytes length {} exceeds {} bytes.",
                self.extra_bytes.len(),
                IPI_MAX_EXTRA_BYTES
            ));
        }
        Ok(())
    }

    pub fn encode_payload(&self) -> Result<Vec<u8>, String> {
        self.validate()?;
        let natoms_i32 = i32::try_from(self.forces_ha_per_bohr.len())
            .map_err(|_| "i-PI FORCEREADY natoms overflows i32.".to_string())?;
        let nbytes_extra = i32::try_from(self.extra_bytes.len())
            .map_err(|_| "i-PI FORCEREADY extra_bytes overflows i32.".to_string())?;
        let mut out =
            Vec::with_capacity(88 + self.forces_ha_per_bohr.len() * 24 + self.extra_bytes.len());
        out.extend_from_slice(&self.energy_ha.to_le_bytes());
        out.extend_from_slice(&natoms_i32.to_le_bytes());
        for force in &self.forces_ha_per_bohr {
            for &comp in force {
                out.extend_from_slice(&comp.to_le_bytes());
            }
        }
        for &v in &self.virial_ha {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&nbytes_extra.to_le_bytes());
        out.extend_from_slice(&self.extra_bytes);
        Ok(out)
    }

    pub fn encode_message(&self) -> Result<Vec<u8>, String> {
        let payload = self.encode_payload()?;
        let mut msg = Vec::with_capacity(IPI_HEADER_BYTES + payload.len());
        msg.extend_from_slice(&IpiHeader::ForceReady.to_bytes());
        msg.extend_from_slice(&payload);
        Ok(msg)
    }

    pub fn write_message<W: Write>(&self, writer: &mut W) -> Result<(), String> {
        let bytes = self.encode_message()?;
        writer
            .write_all(&bytes)
            .map_err(|e| format!("Failed writing i-PI FORCEREADY message: {e}"))
    }

    pub fn read_payload<R: Read>(reader: &mut R) -> Result<Self, String> {
        let energy_ha = read_f64_le(reader, "FORCEREADY energy_ha")?;
        let natoms_raw = read_i32_le(reader, "FORCEREADY natoms")?;
        if natoms_raw <= 0 || (natoms_raw as usize) > IPI_MAX_ATOMS {
            return Err(format!(
                "Invalid i-PI FORCEREADY natoms {natoms_raw} (expected 1..={IPI_MAX_ATOMS})."
            ));
        }
        let natoms = natoms_raw as usize;
        let mut raw_forces = vec![0_u8; natoms * 24];
        read_exact_retry(reader, &mut raw_forces, "FORCEREADY forces")?;
        let mut forces_ha_per_bohr = Vec::with_capacity(natoms);
        for atom_chunk in raw_forces.as_chunks::<24>().0 {
            let fx = f64::from_le_bytes([
                atom_chunk[0],
                atom_chunk[1],
                atom_chunk[2],
                atom_chunk[3],
                atom_chunk[4],
                atom_chunk[5],
                atom_chunk[6],
                atom_chunk[7],
            ]);
            let fy = f64::from_le_bytes([
                atom_chunk[8],
                atom_chunk[9],
                atom_chunk[10],
                atom_chunk[11],
                atom_chunk[12],
                atom_chunk[13],
                atom_chunk[14],
                atom_chunk[15],
            ]);
            let fz = f64::from_le_bytes([
                atom_chunk[16],
                atom_chunk[17],
                atom_chunk[18],
                atom_chunk[19],
                atom_chunk[20],
                atom_chunk[21],
                atom_chunk[22],
                atom_chunk[23],
            ]);
            if !fx.is_finite() || !fy.is_finite() || !fz.is_finite() {
                return Err("Non-finite force component in i-PI FORCEREADY.".to_string());
            }
            forces_ha_per_bohr.push([fx, fy, fz]);
        }

        let mut virial_ha = [0.0_f64; 9];
        for dst in &mut virial_ha {
            *dst = read_f64_le(reader, "FORCEREADY virial_ha")?;
        }

        let nbytes_extra = read_i32_le(reader, "FORCEREADY nbytes_extra")?;
        if nbytes_extra < 0 || (nbytes_extra as usize) > IPI_MAX_EXTRA_BYTES {
            return Err(format!(
                "Invalid i-PI FORCEREADY nbytes_extra {nbytes_extra}."
            ));
        }
        let mut extra_bytes = vec![0_u8; nbytes_extra as usize];
        if nbytes_extra > 0 {
            read_exact_retry(reader, &mut extra_bytes, "FORCEREADY extra_bytes")?;
        }

        Ok(Self {
            energy_ha,
            forces_ha_per_bohr,
            virial_ha,
            extra_bytes,
        })
    }
}

/// Complete typed `i-PI` wire message (header + any associated binary payload).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum IpiMessage {
    Status,
    NeedInit,
    Ready,
    HaveData,
    Init(IpiInitPacket),
    PosData(IpiPosData),
    GetForce,
    ForceReady(IpiForceReady),
    Exit,
}

impl IpiMessage {
    #[inline]
    pub const fn header(&self) -> IpiHeader {
        match self {
            Self::Status => IpiHeader::Status,
            Self::NeedInit => IpiHeader::NeedInit,
            Self::Ready => IpiHeader::Ready,
            Self::HaveData => IpiHeader::HaveData,
            Self::Init(_) => IpiHeader::Init,
            Self::PosData(_) => IpiHeader::PosData,
            Self::GetForce => IpiHeader::GetForce,
            Self::ForceReady(_) => IpiHeader::ForceReady,
            Self::Exit => IpiHeader::Exit,
        }
    }

    pub fn encode_to_bytes(&self) -> Result<Vec<u8>, String> {
        match self {
            Self::Status
            | Self::NeedInit
            | Self::Ready
            | Self::HaveData
            | Self::GetForce
            | Self::Exit => Ok(self.header().to_bytes().to_vec()),
            Self::Init(pkt) => pkt.encode_message(),
            Self::PosData(pos) => pos.encode_message(),
            Self::ForceReady(fr) => fr.encode_message(),
        }
    }

    pub fn write_to<W: Write>(&self, writer: &mut W) -> Result<(), String> {
        match self {
            Self::Status
            | Self::NeedInit
            | Self::Ready
            | Self::HaveData
            | Self::GetForce
            | Self::Exit => self.header().write_to(writer),
            Self::Init(pkt) => pkt.write_message(writer),
            Self::PosData(pos) => pos.write_message(writer),
            Self::ForceReady(fr) => fr.write_message(writer),
        }
    }

    pub fn read_from<R: Read>(reader: &mut R) -> Result<Option<Self>, String> {
        let Some(hdr) = IpiHeader::read_from(reader)? else {
            return Ok(None);
        };
        let msg = match hdr {
            IpiHeader::Status => Self::Status,
            IpiHeader::NeedInit => Self::NeedInit,
            IpiHeader::Ready => Self::Ready,
            IpiHeader::HaveData => Self::HaveData,
            IpiHeader::Init => Self::Init(IpiInitPacket::read_payload(reader)?),
            IpiHeader::PosData => Self::PosData(IpiPosData::read_payload(reader)?),
            IpiHeader::GetForce => Self::GetForce,
            IpiHeader::ForceReady => Self::ForceReady(IpiForceReady::read_payload(reader)?),
            IpiHeader::Exit => Self::Exit,
        };
        Ok(Some(msg))
    }

    pub fn decode_from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let mut cur = Cursor::new(bytes);
        let msg = Self::read_from(&mut cur)?
            .ok_or_else(|| "Cannot decode i-PI message from empty byte buffer.".to_string())?;
        if (cur.position() as usize) != bytes.len() {
            return Err(format!(
                "Trailing {} unexpected bytes after i-PI '{}' message.",
                bytes.len() - (cur.position() as usize),
                msg.header().as_str()
            ));
        }
        Ok(msg)
    }
}

// ============================================================================
// Shared Loopback WebSocket Live Steering Messages (`ipi_control` / `ipi_telemetry`)
// ============================================================================

/// Discriminator tag enforcing `"type": "ipi_control"` on [`IpiControlMessage`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum IpiControlTag {
    #[default]
    #[serde(rename = "ipi_control")]
    IpiControl,
}

/// Steering actions sent from a local browser/cockpit client to `lupinectl serve-ipi`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum IpiControlAction {
    #[serde(rename = "pause")]
    Pause,
    #[serde(rename = "resume")]
    Resume,
    #[serde(rename = "step_once", alias = "step")]
    StepOnce,
    #[serde(rename = "force_certified_audit", alias = "force_fp64")]
    ForceCertifiedAudit,
    #[serde(rename = "set_calm_threshold")]
    SetCalmThreshold,
    #[serde(rename = "export_relabel_extxyz", alias = "export_extxyz")]
    ExportRelabelExtxyz,
}

/// Client -> `serve-ipi` loopback WebSocket control message:
/// `{"type":"ipi_control","action":"pause"|"resume"|"step_once"|"force_certified_audit"|"set_calm_threshold"|"export_relabel_extxyz","tau_refuse"?:number,"center_atom"?:number,"radius_a"?:number}`
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IpiControlMessage {
    #[serde(rename = "type")]
    pub kind: IpiControlTag,
    pub action: IpiControlAction,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tau_refuse: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub center_atom: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius_a: Option<f64>,
}

impl IpiControlMessage {
    pub const fn pause() -> Self {
        Self {
            kind: IpiControlTag::IpiControl,
            action: IpiControlAction::Pause,
            tau_refuse: None,
            center_atom: None,
            radius_a: None,
        }
    }

    pub const fn resume() -> Self {
        Self {
            kind: IpiControlTag::IpiControl,
            action: IpiControlAction::Resume,
            tau_refuse: None,
            center_atom: None,
            radius_a: None,
        }
    }

    pub const fn step_once() -> Self {
        Self {
            kind: IpiControlTag::IpiControl,
            action: IpiControlAction::StepOnce,
            tau_refuse: None,
            center_atom: None,
            radius_a: None,
        }
    }

    pub const fn force_certified_audit() -> Self {
        Self {
            kind: IpiControlTag::IpiControl,
            action: IpiControlAction::ForceCertifiedAudit,
            tau_refuse: None,
            center_atom: None,
            radius_a: None,
        }
    }

    pub const fn set_calm_threshold(tau_refuse: f64) -> Self {
        Self {
            kind: IpiControlTag::IpiControl,
            action: IpiControlAction::SetCalmThreshold,
            tau_refuse: Some(tau_refuse),
            center_atom: None,
            radius_a: None,
        }
    }

    pub const fn export_relabel_extxyz(center_atom: Option<usize>, radius_a: Option<f64>) -> Self {
        Self {
            kind: IpiControlTag::IpiControl,
            action: IpiControlAction::ExportRelabelExtxyz,
            tau_refuse: None,
            center_atom,
            radius_a,
        }
    }
}

/// Discriminator tag enforcing `"type": "ipi_telemetry"` on [`IpiTelemetryMessage`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum IpiTelemetryTag {
    #[default]
    #[serde(rename = "ipi_telemetry")]
    IpiTelemetry,
}

/// Pre-commit evaluator backend selected for an `i-PI` trial step.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum IpiRoutedBackend {
    #[serde(rename = "fast")]
    Fast,
    #[serde(rename = "certified_fp64")]
    CertifiedFp64,
    #[serde(rename = "zbl_shield")]
    ZblShield,
}

impl IpiRoutedBackend {
    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Fast => "fast",
            Self::CertifiedFp64 => "certified_fp64",
            Self::ZblShield => "zbl_shield",
        }
    }
}

/// `serve-ipi` -> Client loopback WebSocket telemetry message:
/// `{"type":"ipi_telemetry","paused":boolean,"step":number,"tau_refuse":number,"routed_backend":"fast"|"certified_fp64"|"zbl_shield","calm_max_gamma":number,"r_min_a":number,"relabel_snapshots_saved":number}`
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IpiTelemetryMessage {
    #[serde(rename = "type")]
    pub kind: IpiTelemetryTag,
    pub paused: bool,
    pub step: u64,
    pub tau_refuse: f64,
    pub routed_backend: IpiRoutedBackend,
    pub calm_max_gamma: f64,
    pub r_min_a: f64,
    pub relabel_snapshots_saved: usize,
}

impl IpiTelemetryMessage {
    pub const fn new(
        paused: bool,
        step: u64,
        tau_refuse: f64,
        routed_backend: IpiRoutedBackend,
        calm_max_gamma: f64,
        r_min_a: f64,
        relabel_snapshots_saved: usize,
    ) -> Self {
        Self {
            kind: IpiTelemetryTag::IpiTelemetry,
            paused,
            step,
            tau_refuse,
            routed_backend,
            calm_max_gamma,
            r_min_a,
            relabel_snapshots_saved,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn unit_conversions_match_codata_constants_and_roundtrip_cleanly() {
        assert!((bohr_to_angstrom(1.0) - 0.529_177_210_903).abs() < 1e-15);
        assert!((hartree_to_ev(1.0) - 27.211_386_245_988).abs() < 1e-15);
        assert!((ha_per_bohr_to_ev_per_a(1.0) - 51.422_067_476_325_9).abs() < 1e-12);

        for &len_a in &[0.529_177_210_903_f64, 1.45, 3.615, 18.42] {
            let b = angstrom_to_bohr(len_a);
            let round = bohr_to_angstrom(b);
            assert!((round - len_a).abs() < 1e-13);
        }

        for &e_ev in &[-112.485_123_f64, 0.0, 1.0, 27.211_386_245_988] {
            let ha = ev_to_hartree(e_ev);
            let round = hartree_to_ev(ha);
            assert!((round - e_ev).abs() < 1e-12);
        }

        for &f_ev_a in &[-42.125_f64, -0.0185, 0.0, 12.75, 51.422_067_476_325_9] {
            let f_au = ev_per_a_to_ha_per_bohr(f_ev_a);
            let round = ha_per_bohr_to_ev_per_a(f_au);
            assert!((round - f_ev_a).abs() < 1e-12);
        }

        let vol_a3 = 47.241_673_375_f64; // 3.615^3
        for &w_ev in &[-8.5_f64, 0.0, 3.25, 19.4] {
            let gpa = ev_virial_to_gpa(w_ev, vol_a3);
            let round = gpa_to_ev_virial(gpa, vol_a3);
            assert!((round - w_ev).abs() < 1e-12);
        }
        assert_eq!(ev_virial_to_gpa(5.0, 0.0), 0.0);
        assert_eq!(ev_virial_to_gpa(f64::NAN, vol_a3), 0.0);
    }

    #[test]
    fn all_nine_ipi_headers_encode_to_exact_12_byte_space_padded_ascii_and_roundtrip() {
        let cases = [
            (IpiHeader::Status, b"STATUS      "),
            (IpiHeader::NeedInit, b"NEEDINIT    "),
            (IpiHeader::Ready, b"READY       "),
            (IpiHeader::HaveData, b"HAVEDATA    "),
            (IpiHeader::Init, b"INIT        "),
            (IpiHeader::PosData, b"POSDATA     "),
            (IpiHeader::GetForce, b"GETFORCE    "),
            (IpiHeader::ForceReady, b"FORCEREADY  "),
            (IpiHeader::Exit, b"EXIT        "),
        ];
        for (hdr, expected_raw) in cases {
            let encoded = hdr.to_bytes();
            assert_eq!(&encoded, expected_raw);
            assert_eq!(encoded.len(), 12);
            let decoded = IpiHeader::from_bytes(&encoded).expect("valid header");
            assert_eq!(decoded, hdr);
        }

        assert!(IpiHeader::from_bytes(b"BOGUSHEADER ").is_err());
        assert!(IpiHeader::from_bytes(&[0xFF; 12]).is_err());

        let mut empty = Cursor::new(Vec::<u8>::new());
        assert_eq!(IpiHeader::read_from(&mut empty).unwrap(), None);
    }

    #[test]
    fn posdata_forceready_and_init_wire_messages_roundtrip_triclinic_cells_and_audit_json() {
        // Skewed triclinic cell: a = (4.50, 0, 0), b = (0.65, 4.36, 0), c = (0.20, 0.15, 4.40) A
        let cell_row_a = [4.50_f64, 0.0, 0.0, 0.65, 4.36, 0.0, 0.20, 0.15, 4.40];
        let positions_a = vec![
            [0.10_f64, 0.20, 0.30],
            [2.25, 1.85, 0.45],
            [1.10, 3.10, 2.75],
        ];
        let pos_pkt = IpiPosData::from_row_major_angstrom(&cell_row_a, &positions_a);
        assert_eq!(pos_pkt.natoms(), 3);

        // Verify cell_bohr * cell_inv_bohr == I_3
        let h = &pos_pkt.cell_bohr;
        let hi = &pos_pkt.cell_inv_bohr;
        for r in 0..3 {
            for c in 0..3 {
                let dot = h[r * 3] * hi[c] + h[r * 3 + 1] * hi[3 + c] + h[r * 3 + 2] * hi[6 + c];
                let target = if r == c { 1.0 } else { 0.0 };
                assert!((dot - target).abs() < 1e-12);
            }
        }

        let pos_msg = IpiMessage::PosData(pos_pkt.clone());
        let pos_bytes = pos_msg.encode_to_bytes().expect("encode POSDATA");
        assert_eq!(&pos_bytes[..12], b"POSDATA     ");
        assert_eq!(pos_bytes.len(), 12 + 72 + 72 + 4 + 3 * 24);

        let decoded_pos = match IpiMessage::decode_from_bytes(&pos_bytes).expect("decode POSDATA") {
            IpiMessage::PosData(p) => p,
            other => panic!("expected PosData, got {other:?}"),
        };
        let (round_cell_a, round_pos_a) = decoded_pos.to_row_major_angstrom();
        for (a, b) in round_cell_a.iter().zip(cell_row_a.iter()) {
            assert!((a - b).abs() < 1e-12);
        }
        for (pa, pb) in round_pos_a.iter().zip(positions_a.iter()) {
            for (ca, cb) in pa.iter().zip(pb.iter()) {
                assert!((ca - cb).abs() < 1e-12);
            }
        }

        // FORCEREADY with extra JSON metadata
        let forces_ev_a = vec![
            [0.45_f64, -0.12, 0.08],
            [-0.30, 0.22, -0.05],
            [-0.15, -0.10, -0.03],
        ];
        let virial_ev = [1.20_f64, 0.05, -0.02, 0.05, 1.15, 0.01, -0.02, 0.01, 1.18];
        let extra = json!({
            "schema": "dev.lupine.ipi-step-audit/v1",
            "step": 7,
            "routed_backend": "certified_fp64",
            "calm_max_gamma": 2.84,
            "r_min_a": 1.62
        });
        let fr_pkt = IpiForceReady::from_ev_and_angstrom(
            -14.825_125,
            &forces_ev_a,
            &virial_ev,
            Some(&extra),
        )
        .expect("build FORCEREADY");
        let fr_bytes = IpiMessage::ForceReady(fr_pkt)
            .encode_to_bytes()
            .expect("encode FORCEREADY");
        assert_eq!(&fr_bytes[..12], b"FORCEREADY  ");

        let decoded_fr = match IpiMessage::decode_from_bytes(&fr_bytes).expect("decode FORCEREADY")
        {
            IpiMessage::ForceReady(f) => f,
            other => panic!("expected ForceReady, got {other:?}"),
        };
        let (round_e, round_f, round_v) = decoded_fr.to_ev_and_angstrom();
        assert!((round_e - (-14.825_125)).abs() < 1e-11);
        for (fa, fb) in round_f.iter().zip(forces_ev_a.iter()) {
            for (ca, cb) in fa.iter().zip(fb.iter()) {
                assert!((ca - cb).abs() < 1e-11);
            }
        }
        for (va, vb) in round_v.iter().zip(virial_ev.iter()) {
            assert!((va - vb).abs() < 1e-11);
        }
        assert_eq!(decoded_fr.extra_json().unwrap(), extra);

        // Privacy check: raw coordinates inside FORCEREADY extra JSON must be rejected fail-closed!
        let bad_extra = json!({
            "positions": [[0.0, 0.0, 0.0]]
        });
        assert!(IpiForceReady::from_ev_and_angstrom(
            -1.0,
            &forces_ev_a,
            &virial_ev,
            Some(&bad_extra)
        )
        .is_err());

        // INIT packet roundtrip
        let init_msg = IpiMessage::Init(IpiInitPacket::from_utf8(0, r#"{"elements":["Cu","Zr"]}"#));
        let init_bytes = init_msg.encode_to_bytes().unwrap();
        assert_eq!(&init_bytes[..12], b"INIT        ");
        let decoded_init = IpiMessage::decode_from_bytes(&init_bytes).unwrap();
        assert_eq!(decoded_init, init_msg);
    }

    #[test]
    fn websocket_ipi_control_and_telemetry_json_contracts_match_exact_wire_schema() {
        let ctrl_cases = [
            (
                r#"{"type":"ipi_control","action":"pause"}"#,
                IpiControlMessage::pause(),
            ),
            (
                r#"{"type":"ipi_control","action":"resume"}"#,
                IpiControlMessage::resume(),
            ),
            (
                r#"{"type":"ipi_control","action":"step_once"}"#,
                IpiControlMessage::step_once(),
            ),
            (
                r#"{"type":"ipi_control","action":"force_certified_audit"}"#,
                IpiControlMessage::force_certified_audit(),
            ),
            (
                r#"{"type":"ipi_control","action":"set_calm_threshold","tau_refuse":2.15}"#,
                IpiControlMessage::set_calm_threshold(2.15),
            ),
            (
                r#"{"type":"ipi_control","action":"export_relabel_extxyz","center_atom":12,"radius_a":4.5}"#,
                IpiControlMessage::export_relabel_extxyz(Some(12), Some(4.5)),
            ),
        ];

        for (raw_json, expected) in ctrl_cases {
            let parsed: IpiControlMessage = serde_json::from_str(raw_json).unwrap();
            assert_eq!(parsed, expected);
            let serialized = serde_json::to_string(&parsed).unwrap();
            assert_eq!(serialized, raw_json);
        }

        // Unrelated WS messages (e.g. `{"type":"auth"}`) must NOT deserialize as IpiControlMessage
        assert!(
            serde_json::from_str::<IpiControlMessage>(r#"{"type":"auth","cap":"abc"}"#).is_err()
        );

        let telem =
            IpiTelemetryMessage::new(true, 42, 2.5, IpiRoutedBackend::ZblShield, 3.25, 1.28, 3);
        let telem_val = serde_json::to_value(&telem).unwrap();
        assert_no_raw_coordinates(&telem_val, "$").unwrap();
        assert_eq!(
            telem_val,
            json!({
                "type": "ipi_telemetry",
                "paused": true,
                "step": 42,
                "tau_refuse": 2.5,
                "routed_backend": "zbl_shield",
                "calm_max_gamma": 3.25,
                "r_min_a": 1.28,
                "relabel_snapshots_saved": 3
            })
        );
        let round_telem: IpiTelemetryMessage = serde_json::from_value(telem_val).unwrap();
        assert_eq!(round_telem, telem);
    }
}
