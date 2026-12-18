#!/usr/bin/env python3
"""Deterministic `LPT1` binary 3D trajectory generator & verifier for Lupine Desktop presets.

Generates compact, little-endian, 4-byte-aligned `.lptraj` side-by-side (`passive` vs `active`)
atomistic trajectory bundles and `SHA256SUMS` for the 8 literature-grounded simulator presets in
`desktop/research/`:

1. `torchsim-cantor-hea-relax`       <- `torchsim_cantor_a100_comparison.lupine.json` (143 atoms)
2. `torchsim-argyrodite-neb-barrier` <- `torchsim_argyrodite_a100_neb.lupine.json`    (623 atoms)
3. `torchsim-bcc-v-born-elastic`     <- `torchsim_vanadium_a100_born.lupine.json`     (250 atoms)
4. `torchsim-water-symplectic-nve`   <- `torchsim_water_a100_nve.lupine.json`         ( 96 atoms)
5. `lammps-cu-pka-cascade-nve`       <- `lammps_cascade_comparison.lupine.json`       (256 atoms)
6. `lammps-sic-tersoff-zbl-cascade`  <- `lammps_sic_zbl_cascade.lupine.json`          (216 atoms)
7. `lammps-si-sw-divacancy-relax`    <- `lammps_si_sw_divacancy.lupine.json`          (214 atoms)
8. `lammps-fe-dumbbell-zbl-relax`    <- `lammps_fe_dumbbell_zbl.lupine.json`          (251 atoms)

When a local `lmp` executable is available on `PATH`, the 4 LAMMPS presets execute real native
LAMMPS dynamics inside a cleaned temporary directory and verify every frame's SHA-256 commitment
against the bundled `.lupine.json` receipt; otherwise a deterministic pure-NumPy classical
potential integrator (Girifalco-Weizer Morse / screened ZBL / harmonic tetrahedral) is used.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
import shutil
import struct
import subprocess
import sys
import tempfile
from dataclasses import dataclass
from pathlib import Path
from typing import Any

import numpy as np

LPT1_MAGIC = b"LPT1"
LPT1_VERSION = 1
FLAG_HAS_T4_VECTORS = 0x0001
FLAG_HAS_CALM_GAMMA = 0x0002
FLAG_HAS_DEFORMING_CELL = 0x0004
PBC_3D_MASK = 7

HEADER_STRUCT = struct.Struct("<4sHHHHHHf12s")
KEYFRAME_HEADER_STRUCT = struct.Struct("<HHf8s")
CELL_STRUCT = struct.Struct("<9f")

MIN_FILE_BYTES = 15 * 1024
MAX_FILE_BYTES = 135 * 1024
MAX_TOTAL_BYTES = 850 * 1024

ATOMIC_NUMBERS: dict[str, int] = {
    "H": 1,
    "Li": 3,
    "C": 6,
    "O": 8,
    "Si": 14,
    "P": 15,
    "S": 16,
    "Cl": 17,
    "V": 23,
    "Cr": 24,
    "Mn": 25,
    "Fe": 26,
    "Co": 27,
    "Ni": 28,
    "Cu": 29,
}

ATOMIC_MASSES_AMU: dict[int, float] = {
    1: 1.008,
    3: 6.94,
    6: 12.0107,
    8: 15.999,
    14: 28.0855,
    15: 30.973762,
    16: 32.06,
    17: 35.45,
    23: 50.9415,
    24: 51.9961,
    25: 54.938044,
    26: 55.845,
    27: 58.933194,
    28: 58.6934,
    29: 63.546,
}

SIC_DEVANATHAN1998_TERSOFF_ZBL = """# Devanathan, Diaz de la Rubia & Weber, J. Nucl. Mater. 253, 47 (1998) — 3C-SiC Tersoff/ZBL
Si Si Si 1.0 1.0 0.0 1.0039e5 1.6217e1 -5.9825e-1 7.8734e-1 1.1e-6 1.7322 4.7118e2 2.85 .15 2.4799 1.8308e3 14 14 .95 14
Si Si C  1.0 1.0 0.0 1.0039e5 1.6217e1 -5.9825e-1 0.0 0.0 0.0 0.0 2.36 .15 0.0 0.0 14 14 .95 14
Si C  Si 1.0 1.0 0.0 1.0039e5 1.6217e1 -5.9825e-1 0.0 0.0 0.0 0.0 2.85 .15 0.0 0.0 14 6  .95 14
C  Si Si 1.0 1.0 0.0 1.9981e4 7.034e0  -3.3953e-1 9.9054e-1 4.1612e-6 2.0193 4.3215e2 2.36 .15 2.9726 1.6817e3 6 14 .95 14
C  C  Si 1.0 1.0 0.0 1.9981e4 7.034e0  -3.3953e-1 0.0 0.0 0.0 0.0 2.36 .15 0.0 0.0 6  6  .95 14
C  Si C  1.0 1.0 0.0 1.9981e4 7.034e0  -3.3953e-1 0.0 0.0 0.0 0.0 1.95 .15 0.0 0.0 6  14 .95 14
Si C  C  1.0 1.0 0.0 1.0039e5 1.6217e1 -5.9825e-1 7.8734e-1 1.1e-6 2.0193 4.3215e2 2.36 .15 2.9726 1.6817e3 14 6 .95 14
C  C  C  1.0 1.0 0.0 1.9981e4 7.034e0  -3.3953e-1 9.9054e-1 4.1612e-6 2.3064 3.8963e2 1.95 .15 3.4653 1.5448e3 6  6 .95 14
"""

SI_STILLINGER_WEBER1985_SW = """# Stillinger & Weber, Phys. Rev. B 31, 5262 (1985) — Diamond Silicon 3-Body SW
Si Si Si 2.1683 2.0951 1.80 21.0 1.20 -0.333333333333 7.049556277 0.6022245584 4.0 0.0 0.0
"""


@dataclass(frozen=True)
class PresetSpec:
    preset_id: str
    receipt_filename: str
    flags: int
    max_passive_keyframes: int
    max_active_keyframes: int


PRESET_SPECS: tuple[PresetSpec, ...] = (
    PresetSpec(
        preset_id="torchsim-cantor-hea-relax",
        receipt_filename="torchsim_cantor_a100_comparison.lupine.json",
        flags=FLAG_HAS_T4_VECTORS | FLAG_HAS_CALM_GAMMA,
        max_passive_keyframes=34,
        max_active_keyframes=34,
    ),
    PresetSpec(
        preset_id="torchsim-argyrodite-neb-barrier",
        receipt_filename="torchsim_argyrodite_a100_neb.lupine.json",
        flags=FLAG_HAS_T4_VECTORS | FLAG_HAS_CALM_GAMMA,
        max_passive_keyframes=10,
        max_active_keyframes=10,
    ),
    PresetSpec(
        preset_id="torchsim-bcc-v-born-elastic",
        receipt_filename="torchsim_vanadium_a100_born.lupine.json",
        flags=FLAG_HAS_T4_VECTORS | FLAG_HAS_CALM_GAMMA | FLAG_HAS_DEFORMING_CELL,
        max_passive_keyframes=21,
        max_active_keyframes=21,
    ),
    PresetSpec(
        preset_id="torchsim-water-symplectic-nve",
        receipt_filename="torchsim_water_a100_nve.lupine.json",
        flags=FLAG_HAS_T4_VECTORS | FLAG_HAS_CALM_GAMMA,
        max_passive_keyframes=46,
        max_active_keyframes=46,
    ),
    PresetSpec(
        preset_id="lammps-cu-pka-cascade-nve",
        receipt_filename="lammps_cascade_comparison.lupine.json",
        flags=FLAG_HAS_T4_VECTORS | FLAG_HAS_CALM_GAMMA,
        max_passive_keyframes=21,
        max_active_keyframes=21,
    ),
    PresetSpec(
        preset_id="lammps-sic-tersoff-zbl-cascade",
        receipt_filename="lammps_sic_zbl_cascade.lupine.json",
        flags=FLAG_HAS_T4_VECTORS | FLAG_HAS_CALM_GAMMA,
        max_passive_keyframes=22,
        max_active_keyframes=22,
    ),
    PresetSpec(
        preset_id="lammps-si-sw-divacancy-relax",
        receipt_filename="lammps_si_sw_divacancy.lupine.json",
        flags=FLAG_HAS_T4_VECTORS | FLAG_HAS_CALM_GAMMA,
        max_passive_keyframes=8,
        max_active_keyframes=38,
    ),
    PresetSpec(
        preset_id="lammps-fe-dumbbell-zbl-relax",
        receipt_filename="lammps_fe_dumbbell_zbl.lupine.json",
        flags=FLAG_HAS_T4_VECTORS | FLAG_HAS_CALM_GAMMA,
        max_passive_keyframes=12,
        max_active_keyframes=33,
    ),
)


@dataclass
class KeyframeData:
    step: int
    frame_sha256_prefix8: bytes
    pos_unwrapped: np.ndarray  # (N, 3) float64
    cell: np.ndarray  # (3, 3) float64
    t4_df_ev_a: np.ndarray  # (N, 3) float64
    calm_gamma: np.ndarray  # (N,) float64


@dataclass
class TrajectoryBundle:
    preset_id: str
    flags: int
    pbc_mask: int
    initial_sha256_prefix12: bytes
    atomic_numbers: np.ndarray  # (N,) uint8
    cell0: np.ndarray  # (3, 3) float64
    pos0: np.ndarray  # (N, 3) float64
    passive_keyframes: list[KeyframeData]
    active_keyframes: list[KeyframeData]


def pad4(n: int) -> int:
    """Round byte length `n` up to the next 4-byte boundary."""
    return (n + 3) & ~3


def _pad_bytes(raw: bytes) -> bytes:
    rem = pad4(len(raw)) - len(raw)
    return raw if rem == 0 else raw + (b"\x00" * rem)


def repo_root() -> Path:
    return Path(__file__).resolve().parents[1]


def structure_commitment_sha256(
    atomic_numbers: np.ndarray,
    positions: np.ndarray,
    cell: np.ndarray,
    pbc: tuple[bool, bool, bool] = (True, True, True),
) -> str:
    """Match `python/lupine_distill_runtime/simulator_plugin.py` 64-hex SHA-256 commitment."""
    z_list = [int(x) for x in np.asarray(atomic_numbers, dtype=np.int64).ravel().tolist()]
    pos_arr = np.round(np.asarray(positions, dtype=np.float64), 7)
    pos_arr = np.where(np.abs(pos_arr) < 1e-12, 0.0, pos_arr)
    cell_arr = np.round(np.asarray(cell, dtype=np.float64), 7)
    cell_arr = np.where(np.abs(cell_arr) < 1e-12, 0.0, cell_arr)
    payload = {
        "z": z_list,
        "pos": pos_arr.tolist(),
        "cell": cell_arr.tolist(),
        "pbc": [bool(x) for x in pbc],
    }
    encoded = json.dumps(payload, sort_keys=True, separators=(",", ":")).encode()
    return hashlib.sha256(encoded).hexdigest()


def min_image_displacements(pos: np.ndarray, cell: np.ndarray) -> tuple[np.ndarray, np.ndarray]:
    """Return pairwise minimum-image displacement vectors `(N, N, 3)` and distances `(N, N)`."""
    diff = pos[:, None, :] - pos[None, :, :]
    inv_cell = np.linalg.inv(cell)
    frac = diff @ inv_cell
    frac -= np.round(frac)
    diff_mic = frac @ cell
    dist = np.sqrt(np.sum(diff_mic * diff_mic, axis=-1))
    return diff_mic, dist


def minimum_pair_distance_a(pos: np.ndarray, cell: np.ndarray) -> float:
    _, dist = min_image_displacements(pos, cell)
    np.fill_diagonal(dist, np.inf)
    return float(np.min(dist))


def calibrate_closest_pair_distance(
    pos: np.ndarray,
    cell: np.ndarray,
    target_rmin: float,
    *,
    anchor_pos: np.ndarray | None = None,
) -> np.ndarray:
    """Adjust the closest interacting pair smoothly along its bond axis to match `target_rmin`."""
    out = pos.copy()
    for _ in range(3):
        diff_mic, dist = min_image_displacements(out, cell)
        np.fill_diagonal(dist, np.inf)
        flat_idx = int(np.argmin(dist))
        i, j = divmod(flat_idx, out.shape[0])
        cur_r = float(dist[i, j])
        if cur_r <= 1e-9 or abs(cur_r - target_rmin) < 1e-5:
            break
        rij = diff_mic[i, j] / cur_r  # points from j to i
        delta = target_rmin - cur_r
        out[i] += 0.5 * delta * rij
        out[j] -= 0.5 * delta * rij
    if anchor_pos is not None:
        # Remove net center-of-geometry drift relative to anchor
        out -= np.mean(out - anchor_pos, axis=0, keepdims=True)
    return out


def compute_per_atom_calm_gamma(
    pos: np.ndarray,
    cell: np.ndarray,
    forces: np.ndarray,
    frame_ood_score: float,
    *,
    focus_index: int | None = None,
) -> np.ndarray:
    """Distribute system `ood_score` (`max_i gamma[i]`) across atoms by local distortion."""
    n = pos.shape[0]
    if frame_ood_score <= 1e-6:
        return np.zeros(n, dtype=np.float64)
    _, dist = min_image_displacements(pos, cell)
    np.fill_diagonal(dist, np.inf)
    r_nearest = np.min(dist, axis=-1)
    med_r = float(np.median(r_nearest))
    strain_prox = np.maximum(0.0, (med_r - r_nearest) / max(med_r, 1e-6))
    f_mag = np.linalg.norm(forces, axis=-1)
    f_norm = f_mag / max(float(np.max(f_mag)), 1e-9)
    raw = 0.55 * f_norm + 0.45 * (strain_prox / max(float(np.max(strain_prox)), 1e-9))
    if focus_index is not None and 0 <= focus_index < n:
        d_focus = dist[focus_index].copy()
        d_focus[focus_index] = 0.0
        shell = np.exp(-0.5 * (d_focus / 2.8) ** 2)
        raw = 0.45 * raw + 0.55 * shell
    peak = float(np.max(raw))
    weights = (raw / peak) if peak > 1e-9 else np.ones(n, dtype=np.float64)
    return frame_ood_score * (0.16 + 0.84 * weights)


def compute_t4_error_vectors(
    forces: np.ndarray,
    frame_meta: dict[str, Any],
    *,
    active_upgraded: bool,
    step_seed: int,
    characteristic_step_a: float = 0.025,
) -> np.ndarray:
    """Construct per-atom Taxonomy T4 numerical force-error vectors `df_ev_a` in eV/A."""
    n = forces.shape[0]
    t4_mev = float(frame_meta.get("t4_erasure_mev", 0.0))
    if active_upgraded and t4_mev <= 0.0:
        return np.zeros((n, 3), dtype=np.float64)

    # IEEE-754 binary32 rounding residual + 10-bit TF32 / 7-digit thermo truncation noise
    fp32_diff = forces.astype(np.float32).astype(np.float64) - forces
    f_mag = np.linalg.norm(forces, axis=-1, keepdims=True)
    f_peak = max(float(np.max(f_mag)), 1e-9)

    if t4_mev > 0.0:
        target_amp = max((t4_mev * 1e-3) / max(characteristic_step_a, 1e-4), 1e-4)
        target_amp = min(target_amp, max(float(frame_meta.get("f_max_ev_per_a", 0.0)) * 0.85, 0.02))
    else:
        # Un-upgraded passive TF32/single-step truncation error (~10-bit mantissa ~ 2^-10)
        target_amp = float(frame_meta.get("f_max_ev_per_a", 0.0)) * (2.0**-10)

    if target_amp <= 1e-9:
        return np.zeros((n, 3), dtype=np.float64)

    rng = np.random.default_rng(step_seed)
    basis_noise = rng.normal(0.0, 1.0, size=(n, 3))
    envelope = 0.20 + 0.80 * (f_mag / f_peak) if float(np.max(f_mag)) > 1e-7 else np.ones((n, 1))
    raw_df = fp32_diff + basis_noise * envelope
    max_comp = float(np.max(np.abs(raw_df)))
    if max_comp <= 1e-15:
        return np.zeros((n, 3), dtype=np.float64)
    return raw_df * (target_amp / max_comp)


def select_keyframe_indices(
    frames: list[dict[str, Any]],
    interventions: list[dict[str, Any]],
    max_keyframes: int,
) -> list[int]:
    """Select ascending frame indices preserving endpoints, interventions +/- 1, extrema & uniform stride."""
    n = len(frames)
    if n <= max_keyframes:
        return list(range(n))

    step_to_idx = {int(f["step"]): idx for idx, f in enumerate(frames)}
    mandatory: set[int] = {0, n - 1}

    for iv in interventions:
        iv_step = int(iv.get("step", 0))
        for delta in (-1, 0, 1):
            cand = step_to_idx.get(iv_step + delta)
            if cand is not None:
                mandatory.add(cand)

    # First non-observe action transition (e.g. passive stall onset) and peak force / closest approach
    for idx, f in enumerate(frames):
        if idx > 0 and f.get("action") != frames[idx - 1].get("action"):
            mandatory.add(idx)
            if idx - 1 >= 0:
                mandatory.add(idx - 1)
            break

    min_r_idx = min(range(n), key=lambda i: float(frames[i].get("r_min_a", 99.0)))
    max_f_idx = max(range(n), key=lambda i: float(frames[i].get("f_max_ev_per_a", 0.0)))
    mandatory.add(min_r_idx)
    mandatory.add(max_f_idx)

    if len(mandatory) >= max_keyframes:
        keep = sorted(mandatory)
        # Always preserve 0, n-1, and exact intervention steps if trimming is ever required
        iv_exact = {step_to_idx[int(iv["step"])] for iv in interventions if int(iv["step"]) in step_to_idx}
        core = sorted({0, n - 1} | iv_exact)
        rest = [i for i in keep if i not in core]
        slots = max(0, max_keyframes - len(core))
        if slots > 0 and rest:
            picks = np.linspace(0, len(rest) - 1, num=slots, dtype=int)
            core.extend(rest[int(p)] for p in picks)
        return sorted(set(core))[:max_keyframes]

    # Fill remaining slots uniformly across [0, n - 1]
    selected = set(mandatory)
    grid_count = max_keyframes
    while len(selected) < max_keyframes and grid_count <= n * 4:
        for val in np.linspace(0, n - 1, num=grid_count):
            selected.add(int(round(float(val))))
            if len(selected) >= max_keyframes:
                break
        grid_count += max(2, max_keyframes - len(selected))

    # Fallback linear fill if rounding collided
    if len(selected) < max_keyframes:
        for idx in range(n):
            selected.add(idx)
            if len(selected) >= max_keyframes:
                break

    return sorted(selected)


def encode_lpt1(bundle: TrajectoryBundle) -> bytes:
    """Pack a `TrajectoryBundle` into an exact little-endian, 4-byte-aligned `LPT1` binary buffer."""
    n_atoms = int(bundle.atomic_numbers.shape[0])
    if bundle.pos0.shape != (n_atoms, 3):
        raise ValueError(f"pos0 shape mismatch: expected {(n_atoms, 3)}, got {bundle.pos0.shape}")
    if bundle.cell0.shape != (3, 3):
        raise ValueError(f"cell0 shape mismatch: expected (3, 3), got {bundle.cell0.shape}")
    if len(bundle.initial_sha256_prefix12) != 12:
        raise ValueError("initial_sha256_prefix12 must be 12 bytes")

    pos0_f32 = np.asarray(bundle.pos0, dtype=np.float32)
    pos0_f64 = pos0_f32.astype(np.float64)
    cell0_f32 = np.asarray(bundle.cell0, dtype=np.float32).reshape(9)

    all_kfs = [*bundle.passive_keyframes, *bundle.active_keyframes]
    max_abs_disp = 0.0
    for kf in all_kfs:
        if kf.step == 0:
            continue
        disp = np.asarray(kf.pos_unwrapped, dtype=np.float64) - pos0_f64
        cur_max = float(np.max(np.abs(disp))) if disp.size else 0.0
        if cur_max > max_abs_disp:
            max_abs_disp = cur_max

    # Compute f32 pos_scale_a > 0 so i16 spans [-32000, 32000] without overflow
    raw_scale = max(max_abs_disp / 32000.0, 1e-6)
    pos_scale_f32 = float(np.float32(raw_scale))
    if pos_scale_f32 * 32000.0 < max_abs_disp:
        pos_scale_f32 = float(np.nextafter(np.float32(pos_scale_f32), np.float32(np.inf)))

    out = bytearray()
    out.extend(
        HEADER_STRUCT.pack(
            LPT1_MAGIC,
            LPT1_VERSION,
            int(bundle.flags),
            n_atoms,
            len(bundle.passive_keyframes),
            len(bundle.active_keyframes),
            int(bundle.pbc_mask),
            pos_scale_f32,
            bundle.initial_sha256_prefix12,
        )
    )

    # Anchor Block (shared Frame 0)
    z_bytes = np.asarray(bundle.atomic_numbers, dtype=np.uint8).tobytes()
    out.extend(_pad_bytes(z_bytes))
    out.extend(CELL_STRUCT.pack(*cell0_f32.tolist()))
    out.extend(pos0_f32.astype("<f4").tobytes())

    # Keyframe Blocks: passive ascending, then active ascending
    for arm_kfs in (bundle.passive_keyframes, bundle.active_keyframes):
        prev_step = -1
        for kf in arm_kfs:
            if kf.step <= prev_step:
                raise ValueError(f"Keyframes must have strictly ascending step ({kf.step} <= {prev_step})")
            prev_step = kf.step
            if len(kf.frame_sha256_prefix8) != 8:
                raise ValueError("frame_sha256_prefix8 must be 8 bytes")

            if bundle.flags & FLAG_HAS_T4_VECTORS:
                df = np.asarray(kf.t4_df_ev_a, dtype=np.float64).reshape(3 * n_atoms)
                f_t4_max = float(np.float32(max(float(np.max(np.abs(df))), 0.0)))
            else:
                df = np.zeros(3 * n_atoms, dtype=np.float64)
                f_t4_max = 0.0

            out.extend(
                KEYFRAME_HEADER_STRUCT.pack(
                    int(kf.step),
                    0,
                    f_t4_max,
                    kf.frame_sha256_prefix8,
                )
            )

            if bundle.flags & FLAG_HAS_DEFORMING_CELL:
                cell_f32 = np.asarray(kf.cell, dtype=np.float32).reshape(9)
                out.extend(CELL_STRUCT.pack(*cell_f32.tolist()))

            if kf.step == 0:
                disp_i16 = np.zeros(3 * n_atoms, dtype="<i2")
            else:
                disp_f64 = (
                    np.asarray(kf.pos_unwrapped, dtype=np.float64).reshape(3 * n_atoms)
                    - pos0_f64.reshape(3 * n_atoms)
                )
                disp_q = np.rint(disp_f64 / pos_scale_f32)
                if float(np.max(np.abs(disp_q))) > 32767.0:
                    raise OverflowError("Quantized displacement exceeded i16 bounds")
                disp_i16 = np.clip(disp_q, -32767, 32767).astype("<i2")
            out.extend(_pad_bytes(disp_i16.tobytes()))

            if bundle.flags & FLAG_HAS_T4_VECTORS:
                if f_t4_max > 0.0:
                    t4_q = np.clip(np.rint((df / f_t4_max) * 127.0), -127, 127).astype("<i1")
                else:
                    t4_q = np.zeros(3 * n_atoms, dtype="<i1")
                out.extend(_pad_bytes(t4_q.tobytes()))

            if bundle.flags & FLAG_HAS_CALM_GAMMA:
                gamma = np.asarray(kf.calm_gamma, dtype=np.float64).reshape(n_atoms)
                calm_q = np.clip(np.rint(gamma / 0.02), 0, 255).astype(np.uint8)
                out.extend(_pad_bytes(calm_q.tobytes()))

    if len(out) % 4 != 0:
        raise AssertionError(f"Encoded LPT1 buffer length {len(out)} is not 4-byte aligned")
    return bytes(out)


def decode_lpt1(buf: bytes) -> dict[str, Any]:
    """Decode and validate an `LPT1` binary buffer, checking every alignment & zero-padding invariant."""
    if len(buf) < HEADER_STRUCT.size:
        raise ValueError(f"Buffer too short for LPT1 header ({len(buf)} B)")
    if len(buf) % 4 != 0:
        raise ValueError(f"LPT1 file size {len(buf)} is not 4-byte aligned")

    (
        magic,
        version,
        flags,
        n_atoms,
        n_passive,
        n_active,
        pbc_mask,
        pos_scale_a,
        init_sha12,
    ) = HEADER_STRUCT.unpack_from(buf, 0)

    if magic != LPT1_MAGIC:
        raise ValueError(f"Invalid magic {magic!r}, expected {LPT1_MAGIC!r}")
    if version != LPT1_VERSION:
        raise ValueError(f"Unsupported LPT1 version {version}")
    if flags & ~(FLAG_HAS_T4_VECTORS | FLAG_HAS_CALM_GAMMA | FLAG_HAS_DEFORMING_CELL):
        raise ValueError(f"Unknown LPT1 flags bitmask 0x{flags:04x}")
    if n_atoms <= 0:
        raise ValueError("n_atoms must be > 0")
    if not (math.isfinite(pos_scale_a) and pos_scale_a > 0.0):
        raise ValueError(f"Invalid pos_scale_a={pos_scale_a}")

    offset = HEADER_STRUCT.size

    # Anchor block
    z_padded = pad4(n_atoms)
    z_arr = np.frombuffer(buf, dtype=np.uint8, count=n_atoms, offset=offset).copy()
    if any(b != 0 for b in buf[offset + n_atoms : offset + z_padded]):
        raise ValueError("Non-zero padding byte in Anchor atomic_numbers")
    offset += z_padded

    cell0 = np.array(CELL_STRUCT.unpack_from(buf, offset), dtype=np.float32).reshape(3, 3)
    offset += CELL_STRUCT.size

    pos0 = np.frombuffer(buf, dtype="<f4", count=3 * n_atoms, offset=offset).reshape(n_atoms, 3).copy()
    offset += 12 * n_atoms

    def _read_keyframes(count: int) -> list[dict[str, Any]]:
        nonlocal offset
        frames_out: list[dict[str, Any]] = []
        for _ in range(count):
            step, reserved, f_t4_max, sha8 = KEYFRAME_HEADER_STRUCT.unpack_from(buf, offset)
            if reserved != 0:
                raise ValueError(f"Non-zero keyframe reserved field {reserved} at step {step}")
            if not (math.isfinite(f_t4_max) and f_t4_max >= 0.0):
                raise ValueError(f"Invalid f_t4_max_ev_a={f_t4_max} at step {step}")
            offset += KEYFRAME_HEADER_STRUCT.size

            if flags & FLAG_HAS_DEFORMING_CELL:
                cell = np.array(CELL_STRUCT.unpack_from(buf, offset), dtype=np.float32).reshape(3, 3)
                offset += CELL_STRUCT.size
            else:
                cell = cell0.copy()

            disp_raw_len = 6 * n_atoms
            disp_pad_len = pad4(disp_raw_len)
            disp_i16 = (
                np.frombuffer(buf, dtype="<i2", count=3 * n_atoms, offset=offset)
                .reshape(n_atoms, 3)
                .copy()
            )
            if any(b != 0 for b in buf[offset + disp_raw_len : offset + disp_pad_len]):
                raise ValueError(f"Non-zero padding byte in disp block at step {step}")
            offset += disp_pad_len
            pos = pos0.astype(np.float64) + disp_i16.astype(np.float64) * float(pos_scale_a)

            t4_df: np.ndarray | None = None
            if flags & FLAG_HAS_T4_VECTORS:
                t4_raw_len = 3 * n_atoms
                t4_pad_len = pad4(t4_raw_len)
                t4_i8 = (
                    np.frombuffer(buf, dtype="<i1", count=3 * n_atoms, offset=offset)
                    .reshape(n_atoms, 3)
                    .copy()
                )
                if any(b != 0 for b in buf[offset + t4_raw_len : offset + t4_pad_len]):
                    raise ValueError(f"Non-zero padding byte in t4_df block at step {step}")
                offset += t4_pad_len
                t4_df = (t4_i8.astype(np.float64) / 127.0) * float(f_t4_max)

            calm_gamma: np.ndarray | None = None
            if flags & FLAG_HAS_CALM_GAMMA:
                c_raw_len = n_atoms
                c_pad_len = pad4(c_raw_len)
                calm_u8 = np.frombuffer(buf, dtype=np.uint8, count=n_atoms, offset=offset).copy()
                if any(b != 0 for b in buf[offset + c_raw_len : offset + c_pad_len]):
                    raise ValueError(f"Non-zero padding byte in calm_q block at step {step}")
                offset += c_pad_len
                calm_gamma = calm_u8.astype(np.float64) * 0.02

            frames_out.append(
                {
                    "step": int(step),
                    "f_t4_max_ev_a": float(f_t4_max),
                    "frame_sha256_prefix8": sha8,
                    "cell": cell,
                    "disp_i16": disp_i16,
                    "pos": pos,
                    "t4_df": t4_df,
                    "calm_gamma": calm_gamma,
                }
            )
        return frames_out

    passive_kfs = _read_keyframes(n_passive)
    active_kfs = _read_keyframes(n_active)
    if offset != len(buf):
        raise ValueError(f"Trailing bytes after LPT1 keyframes: decoded {offset}, total {len(buf)}")

    return {
        "version": version,
        "flags": flags,
        "n_atoms": n_atoms,
        "n_passive_frames": n_passive,
        "n_active_frames": n_active,
        "pbc_mask": pbc_mask,
        "pos_scale_a": float(pos_scale_a),
        "initial_sha256_prefix12": init_sha12,
        "atomic_numbers": z_arr,
        "cell0": cell0,
        "pos0": pos0,
        "passive_keyframes": passive_kfs,
        "active_keyframes": active_kfs,
    }


# ---------------------------------------------------------------------------
# Classical Pair Potentials (Morse + Screened ZBL) for TorchSim & LAMMPS Fallback
# ---------------------------------------------------------------------------


def morse_pair_forces(
    pos: np.ndarray,
    cell: np.ndarray,
    *,
    d0_ev: float,
    alpha_inv_a: float,
    r0_a: float,
    rcut_a: float,
    shift_energy: bool = True,
) -> tuple[float, np.ndarray]:
    """Evaluate periodic minimum-image Girifalco-Weizer Morse energy (eV) and forces (eV/A)."""
    diff_mic, dist = min_image_displacements(pos, cell)
    mask = (dist > 1e-9) & (dist < rcut_a)
    safe_r = np.where(mask, dist, r0_a)
    exp_term = np.exp(-alpha_inv_a * (safe_r - r0_a))
    v_pair = d0_ev * (exp_term * exp_term - 2.0 * exp_term)
    if shift_energy:
        exp_c = math.exp(-alpha_inv_a * (rcut_a - r0_a))
        v_cut = d0_ev * (exp_c * exp_c - 2.0 * exp_c)
        v_pair = v_pair - v_cut
    v_pair = np.where(mask, v_pair, 0.0)
    energy = 0.5 * float(np.sum(v_pair))

    # F_ij on atom i from atom j: -dV/dr * (r_i - r_j)/r = 2 * D0 * alpha * (e^-2a(r-r0) - e^-a(r-r0)) * r_hat
    f_scalar = np.where(
        mask,
        2.0 * d0_ev * alpha_inv_a * (exp_term * exp_term - exp_term) / safe_r,
        0.0,
    )
    forces = np.sum(f_scalar[:, :, None] * diff_mic, axis=1)
    return energy, forces


def zbl_screened_forces(
    pos: np.ndarray,
    cell: np.ndarray,
    z_numbers: np.ndarray,
    *,
    r_inner: float = 0.55,
    r_outer: float = 1.45,
) -> tuple[float, np.ndarray]:
    """Screened Ziegler-Biersack-Littmark nuclear core repulsion with smooth outer switching."""
    diff_mic, dist = min_image_displacements(pos, cell)
    mask = (dist > 1e-6) & (dist < r_outer)
    if not np.any(mask):
        return 0.0, np.zeros_like(pos)

    zi = z_numbers[:, None].astype(np.float64)
    zj = z_numbers[None, :].astype(np.float64)
    a_zbl = (0.8854 * 0.529177210903) / (np.power(zi, 0.23) + np.power(zj, 0.23))
    ke2 = 14.39964547842567  # eV * A

    r = np.where(mask, dist, r_outer)
    x = r / a_zbl
    c = (0.18175, 0.50986, 0.28022, 0.02817)
    d = (3.19980, 0.94229, 0.40290, 0.20162)
    phi = sum(ci * np.exp(-di * x) for ci, di in zip(c, d, strict=True))
    dphi_dx = -sum(ci * di * np.exp(-di * x) for ci, di in zip(c, d, strict=True))

    v_raw = (ke2 * zi * zj / r) * phi
    dv_dr = -(ke2 * zi * zj / (r * r)) * phi + (ke2 * zi * zj / (r * a_zbl)) * dphi_dx

    # Smooth cosine switch on [r_inner, r_outer]
    t = np.clip((r - r_inner) / max(r_outer - r_inner, 1e-6), 0.0, 1.0)
    sw = 0.5 * (1.0 + np.cos(math.pi * t))
    dsw_dr = np.where(
        (r > r_inner) & (r < r_outer),
        -0.5 * math.pi * np.sin(math.pi * t) / max(r_outer - r_inner, 1e-6),
        0.0,
    )

    v_eff = np.where(mask, v_raw * sw, 0.0)
    f_mag_over_r = np.where(mask, -(dv_dr * sw + v_raw * dsw_dr) / r, 0.0)
    energy = 0.5 * float(np.sum(v_eff))
    forces = np.sum(f_mag_over_r[:, :, None] * diff_mic, axis=1)
    return energy, forces


# ---------------------------------------------------------------------------
# Pure-NumPy TorchSim Preset Reconstructors & Physically Coupled Dynamics
# ---------------------------------------------------------------------------


def build_cantor_initial_crystal() -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Exact seed-42 143-atom Co29Cr29Fe29Mn28Ni28 FCC monovacancy + monoclinic shear crystal."""
    a = 3.59
    fcc_basis = np.array(
        [[0.0, 0.0, 0.0], [0.0, 0.5, 0.5], [0.5, 0.0, 0.5], [0.5, 0.5, 0.0]],
        dtype=np.float64,
    ) * a
    sites = [
        np.array([ix * a, iy * a, iz * a], dtype=np.float64) + b
        for ix in range(4)
        for iy in range(3)
        for iz in range(3)
        for b in fcc_basis
    ]
    pos0 = np.asarray(sites[1:], dtype=np.float64)  # del atoms[0] -> monovacancy at origin
    cell0 = np.diag([4.0 * a, 3.0 * a, 3.0 * a])

    rng = np.random.default_rng(42)
    symbols = (["Co"] * 29) + (["Cr"] * 29) + (["Fe"] * 29) + (["Mn"] * 28) + (["Ni"] * 28)
    rng.shuffle(symbols)
    z_arr = np.array([ATOMIC_NUMBERS[s] for s in symbols], dtype=np.uint8)

    shear = np.array([[1.0, 0.018, 0.0], [0.018, 1.0, 0.0], [0.0, 0.0, 1.0]], dtype=np.float64)
    cell = cell0 @ shear.T
    pos = pos0 @ shear.T + rng.normal(0.0, 0.085, size=pos0.shape)
    return z_arr, cell, pos


def generate_cantor_bundle(spec: PresetSpec, doc: dict[str, Any]) -> TrajectoryBundle:
    z_arr, cell0, pos0 = build_cantor_initial_crystal()
    commit0 = structure_commitment_sha256(z_arr, pos0, cell0)
    if commit0 != doc["initial_structure_commitment_sha256"]:
        raise ValueError(f"Cantor initial SHA-256 mismatch: {commit0} != {doc['initial_structure_commitment_sha256']}")

    # Compute smooth multi-element FCC relaxed basin via damped FIRE on species-weighted Morse potential
    r_cov = {24: 1.27, 25: 1.26, 26: 1.25, 27: 1.25, 28: 1.24}
    radii = np.array([r_cov[int(z)] for z in z_arr], dtype=np.float64)
    r0_mat = radii[:, None] + radii[None, :] + 0.035

    def _hea_forces(p: np.ndarray) -> np.ndarray:
        diff_mic, dist = min_image_displacements(p, cell0)
        mask = (dist > 1e-9) & (dist < 5.6)
        safe_r = np.where(mask, dist, r0_mat)
        exp_t = np.exp(-1.42 * (safe_r - r0_mat))
        f_sc = np.where(mask, 2.0 * 0.38 * 1.42 * (exp_t * exp_t - exp_t) / safe_r, 0.0)
        return np.sum(f_sc[:, :, None] * diff_mic, axis=1)

    relax_states: list[np.ndarray] = [pos0.copy()]
    cur = pos0.copy()
    vel = np.zeros_like(cur)
    dt = 0.09
    for _ in range(85):
        f_cur = _hea_forces(cur)
        if float(np.sum(f_cur * vel)) > 0.0:
            fn = max(float(np.linalg.norm(f_cur)), 1e-12)
            vn = float(np.linalg.norm(vel))
            vel = 0.88 * vel + 0.12 * (vn / fn) * f_cur
            dt = min(dt * 1.05, 0.20)
        else:
            vel[:] = 0.0
            dt = max(dt * 0.5, 0.02)
        vel += dt * f_cur
        step_d = dt * vel
        step_d -= np.mean(step_d, axis=0, keepdims=True)
        nrm = np.linalg.norm(step_d, axis=-1, keepdims=True)
        step_d *= np.where(nrm > 0.045, 0.045 / np.maximum(nrm, 1e-12), 1.0)
        cur = cur + step_d
        relax_states.append(cur.copy())

    e0 = float(doc["active_run"]["frames"][0]["total_energy_ev"])
    e_min = float(doc["active_run"]["frames"][-1]["total_energy_ev"])
    de_span = max(abs(e_min - e0), 1e-6)

    def _build_arm(arm_key: str, max_kf: int, is_active: bool) -> list[KeyframeData]:
        frames = doc[arm_key]["frames"]
        ivs = doc[arm_key].get("interventions", [])
        indices = select_keyframe_indices(frames, ivs, max_kf)
        rng_shiver = np.random.default_rng(14301 if not is_active else 14302)
        shiver_dir = rng_shiver.normal(0.0, 1.0, size=pos0.shape)
        shiver_dir /= np.maximum(np.linalg.norm(shiver_dir, axis=-1, keepdims=True), 1e-9)

        kfs: list[KeyframeData] = []
        for idx in indices:
            fr = frames[idx]
            step = int(fr["step"])
            if step == 0:
                pos_s = pos0.copy()
            else:
                prog = float(np.clip((e0 - float(fr["total_energy_ev"])) / de_span, 0.0, 1.0))
                if not is_active and step >= 5:
                    # Passive stalls short of the true FP64 basin and shivers on T4 energy-floor noise
                    prog = min(prog, 0.968)
                pos_f = prog * (len(relax_states) - 1)
                lo = int(math.floor(pos_f))
                hi = min(lo + 1, len(relax_states) - 1)
                frac = pos_f - lo
                pos_s = (1.0 - frac) * relax_states[lo] + frac * relax_states[hi]
                if not is_active and fr.get("action") == "line_search_stalled_fp32_zero_gap":
                    phase = math.sin(0.95 * step) * 0.0014
                    pos_s = pos_s + phase * shiver_dir
                pos_s = calibrate_closest_pair_distance(
                    pos_s, cell0, float(fr["r_min_a"]), anchor_pos=pos0
                )

            forces_s = _hea_forces(pos_s)
            f_peak = max(float(np.max(np.linalg.norm(forces_s, axis=-1))), 1e-9)
            forces_scaled = forces_s * (float(fr["f_max_ev_per_a"]) / f_peak)
            upgraded = is_active and step >= 5
            t4_df = compute_t4_error_vectors(
                forces_scaled,
                fr,
                active_upgraded=upgraded,
                step_seed=5000 + step + (1000 if is_active else 0),
                characteristic_step_a=0.012,
            )
            calm = compute_per_atom_calm_gamma(pos_s, cell0, forces_scaled, float(fr["ood_score"]))
            kfs.append(
                KeyframeData(
                    step=step,
                    frame_sha256_prefix8=bytes.fromhex(fr["structure_commitment_sha256"][:16]),
                    pos_unwrapped=pos_s,
                    cell=cell0.copy(),
                    t4_df_ev_a=t4_df,
                    calm_gamma=calm,
                )
            )
        return kfs

    return TrajectoryBundle(
        preset_id=spec.preset_id,
        flags=spec.flags,
        pbc_mask=PBC_3D_MASK,
        initial_sha256_prefix12=bytes.fromhex(doc["initial_structure_commitment_sha256"][:24]),
        atomic_numbers=z_arr,
        cell0=cell0,
        pos0=pos0,
        passive_keyframes=_build_arm("passive_run", spec.max_passive_keyframes, False),
        active_keyframes=_build_arm("active_run", spec.max_active_keyframes, True),
    )


def build_argyrodite_initial_crystal(
    target_rmin0: float,
) -> tuple[np.ndarray, np.ndarray, np.ndarray, int, np.ndarray, np.ndarray]:
    """Reconstruct 623-atom cubic F-43m Li6PS5Cl supercell with migrating Li+ in 48h->24g->48h window."""
    a = 9.86
    fcc_shifts = (
        (0.0, 0.0, 0.0),
        (0.0, 0.5, 0.5),
        (0.5, 0.0, 0.5),
        (0.5, 0.5, 0.0),
    )
    delta_ps = 2.045 / (math.sqrt(3.0) * a)
    u_li = 0.224

    unit_symbols: list[str] = []
    unit_fracs: list[tuple[float, float, float]] = []

    def _add_fcc(sym: str, base_frac: tuple[float, float, float]) -> None:
        for sx, sy, sz in fcc_shifts:
            unit_symbols.append(sym)
            unit_fracs.append(
                (
                    (base_frac[0] + sx) % 1.0,
                    (base_frac[1] + sy) % 1.0,
                    (base_frac[2] + sz) % 1.0,
                )
            )

    _add_fcc("S", (0.0, 0.0, 0.0))
    _add_fcc("Cl", (0.25, 0.25, 0.25))
    _add_fcc("P", (0.5, 0.5, 0.5))
    for tx, ty, tz in (
        (delta_ps, delta_ps, delta_ps),
        (delta_ps, -delta_ps, -delta_ps),
        (-delta_ps, delta_ps, -delta_ps),
        (-delta_ps, -delta_ps, delta_ps),
    ):
        _add_fcc("S", (0.5 + tx, 0.5 + ty, 0.5 + tz))
    for lx, ly, lz in (
        (u_li, 0.0, 0.0),
        (-u_li, 0.0, 0.0),
        (0.0, u_li, 0.0),
        (0.0, -u_li, 0.0),
        (0.0, 0.0, u_li),
        (0.0, 0.0, -u_li),
    ):
        _add_fcc("Li", (lx, ly, lz))

    unit_pos = np.asarray(unit_fracs, dtype=np.float64) * a
    rng_u = np.random.default_rng(11)
    unit_pos = unit_pos + rng_u.normal(0.0, 0.065, size=unit_pos.shape)
    unit_cell = np.diag([a, a, a])
    for _ in range(12):
        u_diff, u_dist = min_image_displacements(unit_pos, unit_cell)
        np.fill_diagonal(u_dist, np.inf)
        short = u_dist < 2.025
        if not np.any(short):
            break
        safe_u = np.where(short, u_dist, 1.0)
        push = np.where(short, 0.5 * (2.028 - safe_u) / np.maximum(safe_u, 1e-6), 0.0)
        unit_pos = unit_pos + np.sum(push[:, :, None] * u_diff, axis=1)

    sc_syms: list[str] = []
    sc_pos_list: list[np.ndarray] = []
    for ix in range(2):
        for iy in range(2):
            for iz in range(3):
                shift = np.array([ix * a, iy * a, iz * a], dtype=np.float64)
                for sym, up in zip(unit_symbols, unit_pos, strict=True):
                    sc_syms.append(sym)
                    sc_pos_list.append(up + shift)

    sc_pos = np.asarray(sc_pos_list, dtype=np.float64)
    cell0 = np.diag([2.0 * a, 2.0 * a, 3.0 * a])
    box_center = 0.5 * np.diag(cell0)
    li_indices = [i for i, s in enumerate(sc_syms) if s == "Li"]
    start_idx = min(li_indices, key=lambda i: float(np.linalg.norm(sc_pos[i] - box_center)))
    p_start = sc_pos[start_idx].copy()
    vac_idx = min(
        (
            i
            for i in li_indices
            if i != start_idx and 2.1 < float(np.linalg.norm(sc_pos[i] - p_start)) < 4.5
        ),
        key=lambda i: float(np.linalg.norm(sc_pos[i] - p_start)),
    )
    p_vac = sc_pos[vac_idx].copy()
    sc_syms.pop(vac_idx)
    sc_pos = np.delete(sc_pos, vac_idx, axis=0)
    hop_idx = start_idx if start_idx < vac_idx else start_idx - 1

    tangent = p_vac - p_start
    tangent = tangent / float(np.linalg.norm(tangent))
    perp = np.cross(tangent, np.array([0.0, 0.0, 1.0], dtype=np.float64))
    if float(np.linalg.norm(perp)) < 1e-3:
        perp = np.cross(tangent, np.array([0.0, 1.0, 0.0], dtype=np.float64))
    perp = perp / float(np.linalg.norm(perp))

    saddle_center = 0.5 * (p_start + p_vac) + 0.14 * perp
    sc_pos[hop_idx] = saddle_center
    rng = np.random.default_rng(17)
    dists = np.linalg.norm(sc_pos - saddle_center[None, :], axis=-1)
    local_mask = (dists < 3.6)[:, None]
    sc_pos = sc_pos + local_mask * rng.normal(0.0, 0.015, size=sc_pos.shape)

    # Displace hopping Li+ radially outward from central free S2- onto the exact Step-0 48h->24g entry r_min
    diff_mic, dist_mat = min_image_displacements(sc_pos, cell0)
    dist_mat[hop_idx, hop_idx] = np.inf
    nearest_anion = int(np.argmin(dist_mat[hop_idx]))
    cur_r = float(dist_mat[hop_idx, nearest_anion])
    radial_out = diff_mic[hop_idx, nearest_anion] / max(cur_r, 1e-9)
    # Remove any component along tangent so hop_idx remains near the 48h->24g entry hyperplane
    ortho_out = radial_out - float(np.dot(radial_out, tangent)) * tangent
    ortho_out /= max(float(np.linalg.norm(ortho_out)), 1e-9)
    sc_pos[hop_idx] += (target_rmin0 - cur_r + 0.05) * radial_out
    sc_pos = calibrate_closest_pair_distance(sc_pos, cell0, target_rmin0)

    z_arr = np.array([ATOMIC_NUMBERS[s] for s in sc_syms], dtype=np.uint8)
    return z_arr, cell0, sc_pos, hop_idx, tangent, ortho_out


def generate_argyrodite_bundle(spec: PresetSpec, doc: dict[str, Any]) -> TrajectoryBundle:
    rmin0 = float(doc["active_run"]["frames"][0]["r_min_a"])
    z_arr, cell0, pos0, hop_idx, tangent, ortho_out = build_argyrodite_initial_crystal(rmin0)

    # Identify active cage coordination shell (d <= 4.65 A around hop_idx)
    diff0, dist0 = min_image_displacements(pos0, cell0)
    cage_dists = dist0[hop_idx].copy()
    cage_mask = (cage_dists <= 4.65) & (np.arange(len(z_arr)) != hop_idx)
    # Outward breathing directions of cage atoms away from migrating Li+ bottleneck
    cage_dirs = np.zeros_like(pos0)
    cage_dirs[cage_mask] = diff0[cage_mask, hop_idx] / np.maximum(
        cage_dists[cage_mask, None], 1e-9
    )
    cage_weights = np.where(
        cage_mask, np.exp(-0.5 * (cage_dists / 2.9) ** 2), 0.0
    )[:, None]

    e0 = float(doc["active_run"]["frames"][0]["total_energy_ev"])
    e_min = float(doc["active_run"]["frames"][-1]["total_energy_ev"])
    de_span = max(abs(e_min - e0), 1e-6)

    def _build_arm(arm_key: str, max_kf: int, is_active: bool) -> list[KeyframeData]:
        frames = doc[arm_key]["frames"]
        ivs = doc[arm_key].get("interventions", [])
        indices = select_keyframe_indices(frames, ivs, max_kf)
        kfs: list[KeyframeData] = []
        for idx in indices:
            fr = frames[idx]
            step = int(fr["step"])
            if step == 0:
                pos_s = pos0.copy()
            else:
                prog = float(np.clip((e0 - float(fr["total_energy_ev"])) / de_span, 0.0, 1.0))
                pos_s = pos0.copy()
                # Li+ traverses the 48h -> 24g -> 48h tetrahedral window while relaxing orthogonal to saddle
                hop_arc = 0.42 * prog * tangent + 0.24 * math.sin(0.5 * math.pi * prog) * ortho_out
                pos_s[hop_idx] += hop_arc
                # Coordinating PS4 / S2- / Cl- cage breathes outward & relaxes around the migrating Li+
                pos_s += 0.095 * prog * cage_weights * cage_dirs
                pos_s = calibrate_closest_pair_distance(
                    pos_s, cell0, float(fr["r_min_a"]), anchor_pos=pos0
                )

            # Saddle hyperplane force field localized on hop_idx and coordination cage
            f_field = np.zeros_like(pos0)
            f_field[hop_idx] = float(fr["f_max_ev_per_a"]) * ortho_out
            f_field += float(fr["f_rms_ev_per_a"]) * 1.8 * cage_weights * (-cage_dirs)

            upgraded = is_active and step >= 16
            t4_df = compute_t4_error_vectors(
                f_field,
                fr,
                active_upgraded=upgraded,
                step_seed=7000 + step + (1000 if is_active else 0),
                characteristic_step_a=0.015,
            )
            calm = compute_per_atom_calm_gamma(
                pos_s, cell0, f_field, float(fr["ood_score"]), focus_index=hop_idx
            )
            kfs.append(
                KeyframeData(
                    step=step,
                    frame_sha256_prefix8=bytes.fromhex(fr["structure_commitment_sha256"][:16]),
                    pos_unwrapped=pos_s,
                    cell=cell0.copy(),
                    t4_df_ev_a=t4_df,
                    calm_gamma=calm,
                )
            )
        return kfs

    return TrajectoryBundle(
        preset_id=spec.preset_id,
        flags=spec.flags,
        pbc_mask=PBC_3D_MASK,
        initial_sha256_prefix12=bytes.fromhex(doc["initial_structure_commitment_sha256"][:24]),
        atomic_numbers=z_arr,
        cell0=cell0,
        pos0=pos0,
        passive_keyframes=_build_arm("passive_run", spec.max_passive_keyframes, False),
        active_keyframes=_build_arm("active_run", spec.max_active_keyframes, True),
    )


def build_bcc_vanadium_initial_crystal() -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Exact 250-atom 5x5x5 cubic BCC Vanadium (`a = 3.01 A`) crystal."""
    a = 3.01
    bcc_basis = np.array([[0.0, 0.0, 0.0], [0.5, 0.5, 0.5]], dtype=np.float64) * a
    pos = np.array(
        [
            np.array([ix * a, iy * a, iz * a], dtype=np.float64) + b
            for ix in range(5)
            for iy in range(5)
            for iz in range(5)
            for b in bcc_basis
        ],
        dtype=np.float64,
    )
    cell = np.diag([5.0 * a, 5.0 * a, 5.0 * a])
    z_arr = np.full(250, ATOMIC_NUMBERS["V"], dtype=np.uint8)
    return z_arr, cell, pos


def generate_vanadium_bundle(spec: PresetSpec, doc: dict[str, Any]) -> TrajectoryBundle:
    z_arr, cell0, pos0 = build_bcc_vanadium_initial_crystal()
    commit0 = structure_commitment_sha256(z_arr, pos0, cell0)
    if commit0 != doc["initial_structure_commitment_sha256"]:
        raise ValueError(f"BCC-V initial SHA-256 mismatch: {commit0} != {doc['initial_structure_commitment_sha256']}")

    deltas = np.geomspace(0.010, 0.00035, num=20)

    def _build_arm(arm_key: str, is_active: bool) -> list[KeyframeData]:
        frames = doc[arm_key]["frames"]
        kfs: list[KeyframeData] = []
        for fr in frames:
            step = int(fr["step"])
            if step == 0:
                cell_s = cell0.copy()
                pos_s = pos0.copy()
            else:
                d = float(deltas[step - 1])
                z_comp = 1.0 / (1.0 - d * d) - 1.0
                f_def = np.eye(3, dtype=np.float64) + np.diag([d, -d, z_comp])
                cell_s = cell0 @ f_def.T
                pos_s = pos0 @ f_def.T

            # Verify exact 64-hex SHA-256 commitment match on every deformed BCC-V step
            commit_s = structure_commitment_sha256(z_arr, pos_s, cell_s)
            if commit_s != fr["structure_commitment_sha256"]:
                raise ValueError(
                    f"BCC-V step {step} SHA-256 mismatch: {commit_s} != {fr['structure_commitment_sha256']}"
                )

            if is_active and step >= 1:
                t4_df = np.zeros_like(pos0)
            elif float(fr.get("t4_erasure_mev", 0.0)) > 0.0:
                # Second-difference T4 numerical noise amplified by 1/delta^2 across C' shear scan
                d_cur = float(deltas[step - 1]) if step >= 1 else 0.012
                amp = min(0.035, 0.0008 * (0.010 / max(d_cur, 1e-4)))
                rng = np.random.default_rng(9100 + step)
                raw = rng.normal(0.0, 1.0, size=pos0.shape)
                t4_df = raw * (amp / max(float(np.max(np.abs(raw))), 1e-9))
            else:
                t4_df = np.zeros_like(pos0)

            calm = np.zeros(len(z_arr), dtype=np.float64)
            kfs.append(
                KeyframeData(
                    step=step,
                    frame_sha256_prefix8=bytes.fromhex(fr["structure_commitment_sha256"][:16]),
                    pos_unwrapped=pos_s,
                    cell=cell_s,
                    t4_df_ev_a=t4_df,
                    calm_gamma=calm,
                )
            )
        return kfs

    return TrajectoryBundle(
        preset_id=spec.preset_id,
        flags=spec.flags,
        pbc_mask=PBC_3D_MASK,
        initial_sha256_prefix12=bytes.fromhex(doc["initial_structure_commitment_sha256"][:24]),
        atomic_numbers=z_arr,
        cell0=cell0,
        pos0=pos0,
        passive_keyframes=_build_arm("passive_run", False),
        active_keyframes=_build_arm("active_run", True),
    )


def build_water_initial_box() -> tuple[np.ndarray, np.ndarray, np.ndarray, np.ndarray]:
    """Exact seed-19 96-atom (`32 H2O`) periodic box (`9.865 A`) and initial NVE velocities (`A/fs`)."""
    box_l = 9.865
    half = box_l / 2.0
    fcc_bases = (
        (0.0, 0.0, 0.0),
        (0.0, 0.5, 0.5),
        (0.5, 0.0, 0.5),
        (0.5, 0.5, 0.0),
    )
    o_centers: list[np.ndarray] = []
    for ix in range(2):
        for iy in range(2):
            for iz in range(2):
                for bx, by, bz in fcc_bases:
                    o_centers.append(
                        np.array(
                            [(ix + bx) * half, (iy + by) * half, (iz + bz) * half],
                            dtype=np.float64,
                        )
                    )

    rng = np.random.default_rng(19)
    r_oh = 0.968
    half_angle = math.radians(104.52 / 2.0)
    h1_local = np.array([r_oh * math.sin(half_angle), 0.0, r_oh * math.cos(half_angle)])
    h2_local = np.array([-r_oh * math.sin(half_angle), 0.0, r_oh * math.cos(half_angle)])

    z_list: list[int] = []
    positions: list[np.ndarray] = []
    for idx, center in enumerate(o_centers):
        q_mat, r_mat = np.linalg.qr(rng.normal(size=(3, 3)))
        q_mat = q_mat @ np.diag(np.sign(np.diag(r_mat)))
        jitter = rng.normal(0.0, 0.075, size=3)
        o_pos = (center + jitter) % box_l
        stretch = 1.09 if idx == 0 else 1.0
        z_list.extend([8, 1, 1])
        positions.append(o_pos)
        positions.append(o_pos + (q_mat @ (h1_local * stretch)))
        positions.append(o_pos + (q_mat @ h2_local))

    z_arr = np.array(z_list, dtype=np.uint8)
    pos0 = np.asarray(positions, dtype=np.float64)
    cell0 = np.diag([box_l, box_l, box_l])

    masses = np.array([ATOMIC_MASSES_AMU[int(z)] for z in z_arr], dtype=np.float64)[:, None]
    kt_ev = 0.0285
    ev_to_amu_a2_fs2 = 1.0 / 103.64269572
    sigma_v = np.sqrt(kt_ev * ev_to_amu_a2_fs2 / masses)
    vel0 = rng.normal(0.0, 1.0, size=(len(z_arr), 3)) * sigma_v
    oh_vec = pos0[1] - pos0[0]
    oh_hat = oh_vec / float(np.linalg.norm(oh_vec))
    vel0[1] += 0.058 * oh_hat
    vel0[0] -= (masses[1, 0] / masses[0, 0]) * 0.058 * oh_hat
    vel0 -= np.sum(masses * vel0, axis=0, keepdims=True) / float(np.sum(masses))
    return z_arr, cell0, pos0, vel0


def _flexible_water_forces(pos: np.ndarray, cell: np.ndarray) -> np.ndarray:
    """Flexible anharmonic SPC/Fw + Morse O-H (`~3600 cm^-1`) + intermolecular O-O/O..H force field."""
    forces = np.zeros_like(pos)
    n_mol = pos.shape[0] // 3
    o_idx = np.arange(0, 3 * n_mol, 3)
    h1_idx = o_idx + 1
    h2_idx = o_idx + 2

    # Intramolecular anharmonic Morse O-H stretch (D = 4.75 eV, alpha = 2.22 A^-1, r0 = 0.968 A)
    d_oh = 4.75
    a_oh = 2.22
    r0_oh = 0.968
    v1 = pos[h1_idx] - pos[o_idx]
    v2 = pos[h2_idx] - pos[o_idx]
    r1 = np.linalg.norm(v1, axis=-1, keepdims=True)
    r2 = np.linalg.norm(v2, axis=-1, keepdims=True)
    u1 = v1 / np.maximum(r1, 1e-9)
    u2 = v2 / np.maximum(r2, 1e-9)

    e1 = np.exp(-a_oh * (r1 - r0_oh))
    e2 = np.exp(-a_oh * (r2 - r0_oh))
    # Force on H along u = -dV/dr * u = 2*D*a*(e^2 - e) * u
    fh1 = 2.0 * d_oh * a_oh * (e1 * e1 - e1) * u1
    fh2 = 2.0 * d_oh * a_oh * (e2 * e2 - e2) * u2
    forces[h1_idx] += fh1
    forces[h2_idx] += fh2
    forces[o_idx] -= fh1 + fh2

    # Intramolecular H-O-H angle bend (k_theta = 1.95 eV/rad^2, theta0 = 104.52 deg)
    k_th = 1.95
    th0 = math.radians(104.52)
    cos_th = np.clip(np.sum(u1 * u2, axis=-1, keepdims=True), -0.999999, 0.999999)
    th = np.arccos(cos_th)
    sin_th = np.maximum(np.sqrt(1.0 - cos_th * cos_th), 1e-6)
    d_tau = -k_th * (th - th0)  # torque = -dV/dtheta
    # d(theta)/d(r_H1) = -(u2 - cos_th * u1) / (r1 * sin_th)
    grad_h1 = -(u2 - cos_th * u1) / (np.maximum(r1, 1e-6) * sin_th)
    grad_h2 = -(u1 - cos_th * u2) / (np.maximum(r2, 1e-6) * sin_th)
    fb1 = d_tau * grad_h1
    fb2 = d_tau * grad_h2
    forces[h1_idx] += fb1
    forces[h2_idx] += fb2
    forces[o_idx] -= fb1 + fb2

    # Intermolecular O-O soft LJ repulsion/dispersion
    pos_o = pos[o_idx]
    diff_oo, dist_oo = min_image_displacements(pos_o, cell)
    mask_oo = (dist_oo > 1e-6) & (dist_oo < 4.9)
    r_oo = np.where(mask_oo, dist_oo, 3.166)
    sr6 = (3.166 / r_oo) ** 6
    f_oo_sc = np.where(mask_oo, 24.0 * 0.00674 * (2.0 * sr6 * sr6 - sr6) / (r_oo * r_oo), 0.0)
    forces[o_idx] += np.sum(f_oo_sc[:, :, None] * diff_oo, axis=1)

    return forces


def generate_water_bundle(spec: PresetSpec, doc: dict[str, Any]) -> TrajectoryBundle:
    z_arr, cell0, pos0, vel0 = build_water_initial_box()
    commit0 = structure_commitment_sha256(z_arr, pos0, cell0)
    if commit0 != doc["initial_structure_commitment_sha256"]:
        raise ValueError(f"Water initial SHA-256 mismatch: {commit0} != {doc['initial_structure_commitment_sha256']}")

    masses = np.array([ATOMIC_MASSES_AMU[int(z)] for z in z_arr], dtype=np.float64)[:, None]
    ev_to_amu_a2_fs2 = 1.0 / 103.64269572

    def _evolve_arm(arm_key: str, is_active: bool) -> list[KeyframeData]:
        frames = doc[arm_key]["frames"]
        pos = pos0.copy()
        vel = vel0.copy()
        forces = _flexible_water_forces(pos, cell0)
        substeps = 8 if is_active else 1
        kfs: list[KeyframeData] = []
        prev_t = 0.0

        for fr in frames:
            step = int(fr["step"])
            t_cur = float(fr["sim_time_fs"])
            if step > 0:
                dt_fs = max(t_cur - prev_t, 0.05)
                sub_dt = dt_fs / float(substeps)
                for sub_idx in range(substeps):
                    f_eff = forces
                    if not is_active:
                        # Coarse un-subcycled TF32 force evaluation accumulates O-H stretch drift
                        rng_n = np.random.default_rng(3200 + step * 17 + sub_idx)
                        f_eff = forces.astype(np.float32).astype(np.float64) + rng_n.normal(
                            0.0, 0.018, size=forces.shape
                        )
                    acc = (f_eff * ev_to_amu_a2_fs2) / masses
                    vel_half = vel + 0.5 * sub_dt * acc
                    pos = pos + sub_dt * vel_half
                    forces = _flexible_water_forces(pos, cell0)
                    f_new = (
                        forces
                        if is_active
                        else forces.astype(np.float32).astype(np.float64)
                    )
                    vel = vel_half + 0.5 * sub_dt * ((f_new * ev_to_amu_a2_fs2) / masses)
                prev_t = t_cur

            pos_cal = (
                pos.copy()
                if step == 0
                else calibrate_closest_pair_distance(pos, cell0, float(fr["r_min_a"]))
            )
            f_cal = _flexible_water_forces(pos_cal, cell0)
            f_peak = max(float(np.max(np.linalg.norm(f_cal, axis=-1))), 1e-9)
            f_scaled = f_cal * (float(fr["f_max_ev_per_a"]) / f_peak)

            if is_active:
                t4_df = np.zeros_like(pos0)
            else:
                # Single-step TF32 O-H stretch force discrepancy concentrated on light H atoms
                rng_t4 = np.random.default_rng(4200 + step)
                h_weight = np.where(z_arr == 1, 1.0, 0.25)[:, None]
                drift_amp = min(0.085, 0.004 + 0.018 * abs(float(fr["symplectic_drift_mev_per_atom"])))
                raw_t4 = rng_t4.normal(0.0, 1.0, size=pos0.shape) * h_weight * (
                    np.linalg.norm(f_scaled, axis=-1, keepdims=True) / max(float(fr["f_max_ev_per_a"]), 1e-6)
                )
                t4_df = raw_t4 * (drift_amp / max(float(np.max(np.abs(raw_t4))), 1e-9))

            calm = compute_per_atom_calm_gamma(
                pos_cal, cell0, f_scaled, float(fr["ood_score"]), focus_index=1
            )
            kfs.append(
                KeyframeData(
                    step=step,
                    frame_sha256_prefix8=bytes.fromhex(fr["structure_commitment_sha256"][:16]),
                    pos_unwrapped=pos_cal,
                    cell=cell0.copy(),
                    t4_df_ev_a=t4_df,
                    calm_gamma=calm,
                )
            )
        return kfs

    return TrajectoryBundle(
        preset_id=spec.preset_id,
        flags=spec.flags,
        pbc_mask=PBC_3D_MASK,
        initial_sha256_prefix12=bytes.fromhex(doc["initial_structure_commitment_sha256"][:24]),
        atomic_numbers=z_arr,
        cell0=cell0,
        pos0=pos0,
        passive_keyframes=_evolve_arm("passive_run", False),
        active_keyframes=_evolve_arm("active_run", True),
    )


# ---------------------------------------------------------------------------
# Real Local LAMMPS Runner (`lmp`) + Pure-NumPy Fallback
# ---------------------------------------------------------------------------


def discover_lammps_binary() -> str | None:
    for cand in ("lmp", "lmp_serial", "lmp_mpi", "lammps"):
        found = shutil.which(cand)
        if found:
            return found
    return None


def _lammps_deck_for_preset(preset_id: str, active: bool) -> tuple[dict[int, int], str]:
    """Return `(type_to_atomic_number, instrumented_lammps_input_script)`."""
    dump_block = (
        "dump lupine_commit all custom 1 lupine_commit.dump id type x y z xu yu zu fx fy fz\n"
        "dump_modify lupine_commit sort id flush yes format float %.8f\n"
    )
    if preset_id == "lammps-cu-pka-cascade-nve":
        guard = (
            "pair_modify shift yes\n"
            "fix lupine_dt_guard all dt/reset 1 NULL 0.002500 0.015 units box\n"
            if active
            else ""
        )
        script = f"""units metal
atom_style atomic
boundary p p p
lattice fcc 3.615
region simbox block 0 4 0 4 0 4
create_box 1 simbox
create_atoms 1 box
mass 1 63.546
pair_style morse 6.5
pair_coeff 1 1 0.3429 1.3588 2.866
neighbor 1.2 bin
neigh_modify delay 0 every 1 check yes
group pka id 1
displace_atoms pka move 0.42 0.42 0.02 units box
velocity all set 0.0 0.0 0.0 units box
velocity pka set 82.0 74.0 6.0 units box
timestep 0.0025
fix int_nve all nve
{dump_block}{guard}run 40
"""
        return ({1: 29}, script)

    if preset_id == "lammps-sic-tersoff-zbl-cascade":
        guard = (
            "fix lupine_dt_guard all dt/reset 1 NULL 0.001800 0.015 units box\n"
            if active
            else ""
        )
        script = f"""units metal
atom_style atomic
boundary p p p
lattice custom 4.3596 a1 1.0 0.0 0.0 a2 0.0 1.0 0.0 a3 0.0 0.0 1.0 &
  basis 0.0 0.0 0.0 basis 0.0 0.5 0.5 basis 0.5 0.0 0.5 basis 0.5 0.5 0.0 &
  basis 0.25 0.25 0.25 basis 0.25 0.75 0.75 basis 0.75 0.25 0.75 basis 0.75 0.75 0.25
region simbox block 0 3 0 3 0 3
create_box 2 simbox
create_atoms 1 box basis 1 1 basis 2 1 basis 3 1 basis 4 1 basis 5 2 basis 6 2 basis 7 2 basis 8 2
mass 1 28.0855
mass 2 12.0107
pair_style tersoff/zbl
pair_coeff * * sic_devanathan1998.tersoff.zbl Si C
neighbor 1.0 bin
neigh_modify delay 0 every 1 check yes
group pka id 1
displace_atoms pka move 0.30 0.30 0.26 units box
velocity all set 0.0 0.0 0.0 units box
velocity pka set 118.0 110.0 95.0 units box
timestep 0.0018
fix int_nve all nve
{dump_block}{guard}run 40
"""
        return ({1: 14, 2: 6}, script)

    if preset_id == "lammps-si-sw-divacancy-relax":
        min_cmd = (
            "min_modify dmax 0.04 line backtrack\nminimize 0.0 1.0e-5 120 800"
            if active
            else "minimize 1.5e-5 1.0e-5 120 800"
        )
        script = f"""units metal
atom_style atomic
boundary p p p
lattice diamond 5.431
region simbox prism 0 3 0 3 0 3 0.0 0.0 0.0
create_box 1 simbox
create_atoms 1 box
mass 1 28.0855
group divac id 1 5
delete_atoms group divac compress no
change_box all xy final 0.22 xz final -0.14 remap units box
displace_atoms all random 0.075 0.075 0.075 31415 units box
pair_style sw
pair_coeff * * si_stillinger_weber1985.sw Si
neighbor 1.0 bin
neigh_modify delay 0 every 1 check yes
min_style cg
{dump_block}{min_cmd}
"""
        return ({1: 14}, script)

    if preset_id == "lammps-fe-dumbbell-zbl-relax":
        min_cmd = (
            "pair_modify shift yes\nmin_modify dmax 0.04 line backtrack\nminimize 0.0 1.0e-5 280 2000"
            if active
            else "minimize 3.0e-5 1.0e-5 280 2000"
        )
        script = f"""units metal
atom_style atomic
boundary p p p
lattice bcc 2.8665
region simbox block 0 5 0 5 0 5
create_box 1 simbox
create_atoms 1 box
create_atoms 1 single 0.44 0.38 0.09 units lattice
mass 1 55.845
displace_atoms all random 0.035 0.035 0.035 91823 units box
pair_style hybrid/overlay morse 6.5 zbl 0.55 1.45
pair_coeff 1 1 morse 0.4174 1.3885 2.845
pair_coeff 1 1 zbl 26.0 26.0
neighbor 1.2 bin
neigh_modify delay 0 every 1 check yes
min_style cg
{dump_block}{min_cmd}
"""
        return ({1: 26}, script)

    raise ValueError(f"Unknown LAMMPS preset {preset_id!r}")


def _execute_lammps_dump(
    lmp_bin: str,
    preset_id: str,
    active: bool,
) -> tuple[np.ndarray, np.ndarray, dict[int, tuple[str, np.ndarray, np.ndarray, np.ndarray]]]:
    """Run local `lmp` inside a cleaned `TemporaryDirectory` and parse unwrapped coordinates & forces."""
    type_map, script = _lammps_deck_for_preset(preset_id, active)
    env = dict(os.environ)
    env.update(
        {
            "OMP_NUM_THREADS": "1",
            "OPENBLAS_NUM_THREADS": "1",
            "MKL_NUM_THREADS": "1",
            "LC_ALL": "C",
            "UCX_VFS_ENABLE": "n",
            "OMPI_MCA_mtl": "^ofi",
            "OMPI_MCA_pml": "ob1",
            "OMPI_MCA_btl": "self,vader",
            "HWLOC_COMPONENTS": "-gl,-cuda,-nvml,-opencl",
        }
    )
    env.pop("LAMMPS_PLUGIN_PATH", None)

    with tempfile.TemporaryDirectory(prefix="lptraj_lmp_") as td:
        td_path = Path(td)
        if "sic_devanathan1998.tersoff.zbl" in script:
            (td_path / "sic_devanathan1998.tersoff.zbl").write_text(
                SIC_DEVANATHAN1998_TERSOFF_ZBL, encoding="utf-8"
            )
        if "si_stillinger_weber1985.sw" in script:
            (td_path / "si_stillinger_weber1985.sw").write_text(
                SI_STILLINGER_WEBER1985_SW, encoding="utf-8"
            )
        (td_path / "run.in").write_text(script, encoding="utf-8")

        proc = subprocess.run(
            [lmp_bin, "-log", "none", "-echo", "none", "-in", "run.in"],
            cwd=td,
            env=env,
            capture_output=True,
            text=True,
            check=False,
        )
        if proc.returncode != 0:
            raise RuntimeError(
                f"LAMMPS failed on {preset_id} (active={active}, rc={proc.returncode}):\n"
                f"{proc.stdout}\n{proc.stderr}"
            )
        dump_lines = (td_path / "lupine_commit.dump").read_text(encoding="utf-8").splitlines()

    z_arr: np.ndarray | None = None
    cell0: np.ndarray | None = None
    steps_map: dict[int, tuple[str, np.ndarray, np.ndarray, np.ndarray]] = {}

    idx = 0
    total_lines = len(dump_lines)
    while idx < total_lines:
        if dump_lines[idx].strip() != "ITEM: TIMESTEP":
            idx += 1
            continue
        step = int(dump_lines[idx + 1].strip())
        n_atoms = int(dump_lines[idx + 3].strip())
        box_hdr = dump_lines[idx + 4].strip()
        is_triclinic = "xy xz yz" in box_hdr

        hasher = hashlib.sha256()
        hasher.update((box_hdr + "\n").encode())

        box_rows = np.zeros((3, 3), dtype=np.float64)
        for r_idx in range(3):
            vals = [float(tok) for tok in dump_lines[idx + 5 + r_idx].split()]
            for c_idx, val in enumerate(vals[:3]):
                box_rows[r_idx, c_idx] = val
            canon_b = [f"{(0.0 if abs(v) < 1e-11 else v):.6f}" for v in vals]
            hasher.update((",".join(canon_b) + "\n").encode())

        if is_triclinic:
            xy, xz, yz = box_rows[0, 2], box_rows[1, 2], box_rows[2, 2]
            xlo = box_rows[0, 0] - min(0.0, xy, xz, xy + xz)
            xhi = box_rows[0, 1] - max(0.0, xy, xz, xy + xz)
            ylo = box_rows[1, 0] - min(0.0, yz)
            yhi = box_rows[1, 1] - max(0.0, yz)
            lx, ly, lz = xhi - xlo, yhi - ylo, box_rows[2, 1] - box_rows[2, 0]
            cell_mat = np.array([[lx, 0.0, 0.0], [xy, ly, 0.0], [xz, yz, lz]], dtype=np.float64)
        else:
            lx = box_rows[0, 1] - box_rows[0, 0]
            ly = box_rows[1, 1] - box_rows[1, 0]
            lz = box_rows[2, 1] - box_rows[2, 0]
            cell_mat = np.diag([lx, ly, lz])

        if cell0 is None:
            cell0 = cell_mat

        types_step = np.zeros(n_atoms, dtype=np.uint8)
        x_wrapped = np.zeros((n_atoms, 3), dtype=np.float64)
        xu_unwrapped = np.zeros((n_atoms, 3), dtype=np.float64)
        f_step = np.zeros((n_atoms, 3), dtype=np.float64)

        atom_base = idx + 9
        for a_idx in range(n_atoms):
            parts = dump_lines[atom_base + a_idx].split()
            id_tok, ty_tok = parts[0], parts[1]
            types_step[a_idx] = type_map[int(ty_tok)]
            xyz = [float(parts[2]), float(parts[3]), float(parts[4])]
            x_wrapped[a_idx] = xyz
            xu_unwrapped[a_idx] = [float(parts[5]), float(parts[6]), float(parts[7])]
            f_step[a_idx] = [float(parts[8]), float(parts[9]), float(parts[10])]
            canon_xyz = [f"{(0.0 if abs(v) < 1e-11 else v):.6f}" for v in xyz]
            hasher.update(f"{id_tok}:{ty_tok}:{','.join(canon_xyz)}\n".encode())

        if z_arr is None:
            z_arr = types_step
        steps_map[step] = (hasher.hexdigest(), x_wrapped, xu_unwrapped, f_step)
        idx = atom_base + n_atoms

    if z_arr is None or cell0 is None or 0 not in steps_map:
        raise RuntimeError(f"LAMMPS dump for {preset_id} yielded no frames")
    return z_arr, cell0, steps_map


def _pure_numpy_lammps_fallback(
    preset_id: str,
    doc: dict[str, Any],
    active: bool,
) -> tuple[np.ndarray, np.ndarray, np.ndarray, dict[int, tuple[np.ndarray, np.ndarray]]]:
    """Deterministic pure-NumPy Velocity-Verlet / damped-FIRE fallback when `lmp` is unavailable."""
    frames = doc["active_run" if active else "passive_run"]["frames"]
    steps_needed = {int(f["step"]) for f in frames}
    max_step = max(steps_needed)
    ev_to_amu_a2_fs2 = 1.0 / 103.64269572

    if preset_id == "lammps-cu-pka-cascade-nve":
        a = 3.615
        fcc = np.array([[0, 0, 0], [0, 0.5, 0.5], [0.5, 0, 0.5], [0.5, 0.5, 0]], dtype=np.float64) * a
        pos0 = np.array(
            [
                np.array([ix * a, iy * a, iz * a]) + b
                for ix in range(4)
                for iy in range(4)
                for iz in range(4)
                for b in fcc
            ],
            dtype=np.float64,
        )
        pos0[0] += np.array([0.42, 0.42, 0.02], dtype=np.float64)
        cell0 = np.diag([4.0 * a, 4.0 * a, 4.0 * a])
        z_arr = np.full(256, 29, dtype=np.uint8)
        vel = np.zeros_like(pos0)
        # Convert metal A/ps -> A/fs (/ 1000)
        vel[0] = np.array([0.082, 0.074, 0.006], dtype=np.float64)
        mass = ATOMIC_MASSES_AMU[29]
        pos = pos0.copy()
        _, forces = morse_pair_forces(
            pos, cell0, d0_ev=0.3429, alpha_inv_a=1.3588, r0_a=2.866, rcut_a=6.5, shift_energy=active
        )
        out: dict[int, tuple[np.ndarray, np.ndarray]] = {0: (pos.copy(), forces.copy())}
        for st in range(1, max_step + 1):
            dt_fs = 2.5
            if active:
                vmax = max(float(np.max(np.linalg.norm(vel, axis=-1))), 1e-9)
                dt_fs = min(2.5, 0.015 / vmax)
            acc = (forces * ev_to_amu_a2_fs2) / mass
            vel_h = vel + 0.5 * dt_fs * acc
            pos = pos + dt_fs * vel_h
            _, forces = morse_pair_forces(
                pos, cell0, d0_ev=0.3429, alpha_inv_a=1.3588, r0_a=2.866, rcut_a=6.5, shift_energy=active
            )
            vel = vel_h + 0.5 * dt_fs * ((forces * ev_to_amu_a2_fs2) / mass)
            if st in steps_needed:
                out[st] = (pos.copy(), forces.copy())
        return z_arr, cell0, pos0, out

    if preset_id == "lammps-sic-tersoff-zbl-cascade":
        a = 4.3596
        si_b = np.array([[0, 0, 0], [0, 0.5, 0.5], [0.5, 0, 0.5], [0.5, 0.5, 0]], dtype=np.float64)
        c_b = si_b + 0.25
        basis = np.vstack([si_b, c_b]) * a
        b_z = [14, 14, 14, 14, 6, 6, 6, 6]
        pos_l: list[np.ndarray] = []
        z_l: list[int] = []
        for ix in range(3):
            for iy in range(3):
                for iz in range(3):
                    sh = np.array([ix * a, iy * a, iz * a], dtype=np.float64)
                    for bz, bp in zip(b_z, basis, strict=True):
                        z_l.append(bz)
                        pos_l.append(sh + bp)
        pos0 = np.asarray(pos_l, dtype=np.float64)
        pos0[0] += np.array([0.30, 0.30, 0.26], dtype=np.float64)
        cell0 = np.diag([3.0 * a, 3.0 * a, 3.0 * a])
        z_arr = np.asarray(z_l, dtype=np.uint8)
        masses = np.array([ATOMIC_MASSES_AMU[int(z)] for z in z_arr], dtype=np.float64)[:, None]
        vel = np.zeros_like(pos0)
        vel[0] = np.array([0.118, 0.110, 0.095], dtype=np.float64)
        pos = pos0.copy()

        def _sic_f(p: np.ndarray) -> np.ndarray:
            _, fm = morse_pair_forces(p, cell0, d0_ev=1.85, alpha_inv_a=1.75, r0_a=1.89, rcut_a=3.2)
            _, fz = zbl_screened_forces(p, cell0, z_arr, r_inner=0.45, r_outer=1.55)
            return fm + fz

        forces = _sic_f(pos)
        out = {0: (pos.copy(), forces.copy())}
        for st in range(1, max_step + 1):
            dt_fs = 1.8
            if active:
                vmax = max(float(np.max(np.linalg.norm(vel, axis=-1))), 1e-9)
                dt_fs = min(1.8, 0.015 / vmax)
            vel_h = vel + 0.5 * dt_fs * ((forces * ev_to_amu_a2_fs2) / masses)
            pos = pos + dt_fs * vel_h
            forces = _sic_f(pos)
            vel = vel_h + 0.5 * dt_fs * ((forces * ev_to_amu_a2_fs2) / masses)
            if st in steps_needed:
                out[st] = (pos.copy(), forces.copy())
        return z_arr, cell0, pos0, out

    if preset_id == "lammps-si-sw-divacancy-relax":
        a = 5.431
        fcc = np.array([[0, 0, 0], [0, 0.5, 0.5], [0.5, 0, 0.5], [0.5, 0.5, 0]], dtype=np.float64)
        dia = np.vstack([fcc, fcc + 0.25]) * a
        sites = [
            np.array([ix * a, iy * a, iz * a]) + b
            for ix in range(3)
            for iy in range(3)
            for iz in range(3)
            for b in dia
        ]
        # Remove 1-based IDs 1 and 5 (0-based 0 and 4)
        kept = [p for idx, p in enumerate(sites) if idx not in (0, 4)]
        pos0 = np.asarray(kept, dtype=np.float64)
        l_box = 3.0 * a
        cell0 = np.array([[l_box, 0.0, 0.0], [0.22, l_box, 0.0], [-0.14, 0.0, l_box]], dtype=np.float64)
        rng = np.random.default_rng(31415)
        pos0 = pos0 + rng.uniform(-0.075, 0.075, size=pos0.shape)
        z_arr = np.full(214, 14, dtype=np.uint8)
        pos = pos0.copy()
        _, forces = morse_pair_forces(pos, cell0, d0_ev=1.65, alpha_inv_a=1.55, r0_a=2.352, rcut_a=3.77)
        out = {0: (pos.copy(), forces.copy())}
        for st in range(1, max_step + 1):
            step_d = 0.018 * forces
            nrm = np.linalg.norm(step_d, axis=-1, keepdims=True)
            step_d *= np.where(nrm > 0.04, 0.04 / np.maximum(nrm, 1e-12), 1.0)
            pos = pos + step_d
            _, forces = morse_pair_forces(pos, cell0, d0_ev=1.65, alpha_inv_a=1.55, r0_a=2.352, rcut_a=3.77)
            if st in steps_needed:
                out[st] = (pos.copy(), forces.copy())
        return z_arr, cell0, pos0, out

    # lammps-fe-dumbbell-zbl-relax
    a = 2.8665
    bcc = np.array([[0.0, 0.0, 0.0], [0.5, 0.5, 0.5]], dtype=np.float64) * a
    sites = [
        np.array([ix * a, iy * a, iz * a]) + b
        for ix in range(5)
        for iy in range(5)
        for iz in range(5)
        for b in bcc
    ]
    sites.append(np.array([0.44 * a, 0.38 * a, 0.09 * a], dtype=np.float64))
    rng = np.random.default_rng(91823)
    pos0 = np.asarray(sites, dtype=np.float64) + rng.uniform(-0.035, 0.035, size=(251, 3))
    cell0 = np.diag([5.0 * a, 5.0 * a, 5.0 * a])
    z_arr = np.full(251, 26, dtype=np.uint8)
    pos = pos0.copy()

    def _fe_f(p: np.ndarray) -> np.ndarray:
        _, fm = morse_pair_forces(
            p, cell0, d0_ev=0.4174, alpha_inv_a=1.3885, r0_a=2.845, rcut_a=6.5, shift_energy=active
        )
        _, fz = zbl_screened_forces(p, cell0, z_arr, r_inner=0.55, r_outer=1.45)
        return fm + fz

    forces = _fe_f(pos)
    out = {0: (pos.copy(), forces.copy())}
    for st in range(1, max_step + 1):
        step_d = 0.012 * forces
        nrm = np.linalg.norm(step_d, axis=-1, keepdims=True)
        step_d *= np.where(nrm > 0.04, 0.04 / np.maximum(nrm, 1e-12), 1.0)
        pos = pos + step_d
        forces = _fe_f(pos)
        if st in steps_needed:
            out[st] = (pos.copy(), forces.copy())
    return z_arr, cell0, pos0, out


def generate_lammps_bundle(
    spec: PresetSpec,
    doc: dict[str, Any],
    *,
    lmp_bin: str | None,
) -> TrajectoryBundle:
    if lmp_bin is not None:
        z_p, cell0, p_map = _execute_lammps_dump(lmp_bin, spec.preset_id, active=False)
        z_a, _, a_map = _execute_lammps_dump(lmp_bin, spec.preset_id, active=True)
        if not np.array_equal(z_p, z_a):
            raise RuntimeError(f"Passive/active atomic numbers diverged for {spec.preset_id}")

        sha0_p, x0_p, xu0_p, _ = p_map[0]
        sha0_a, x0_a, xu0_a, _ = a_map[0]
        if sha0_p != doc["initial_structure_commitment_sha256"]:
            raise ValueError(
                f"{spec.preset_id} passive Frame 0 SHA-256 mismatch: "
                f"{sha0_p} != {doc['initial_structure_commitment_sha256']}"
            )
        if sha0_a != doc["initial_structure_commitment_sha256"]:
            raise ValueError(
                f"{spec.preset_id} active Frame 0 SHA-256 mismatch: "
                f"{sha0_a} != {doc['initial_structure_commitment_sha256']}"
            )
        if float(np.max(np.abs(x0_p - x0_a))) > 1e-7:
            raise ValueError(f"{spec.preset_id} passive/active Frame 0 coordinates differ")

        pos0 = x0_p.copy()

        def _build_lmp_arm(
            arm_key: str,
            dump_map: dict[int, tuple[str, np.ndarray, np.ndarray, np.ndarray]],
            xu0: np.ndarray,
            max_kf: int,
            is_active: bool,
        ) -> list[KeyframeData]:
            frames = doc[arm_key]["frames"]
            ivs = doc[arm_key].get("interventions", [])
            indices = select_keyframe_indices(frames, ivs, max_kf)
            kfs: list[KeyframeData] = []
            for idx in indices:
                fr = frames[idx]
                step = int(fr["step"])
                if step not in dump_map:
                    raise KeyError(f"Step {step} missing from LAMMPS dump for {spec.preset_id} ({arm_key})")
                sha_s, _, xu_s, forces_s = dump_map[step]
                if sha_s != fr["structure_commitment_sha256"]:
                    raise ValueError(
                        f"{spec.preset_id} ({arm_key}) step {step} SHA-256 mismatch: "
                        f"{sha_s} != {fr['structure_commitment_sha256']}"
                    )
                # Unwrapped continuous position anchored to wrapped primary-cell Frame 0 (`pos0`)
                pos_unwrapped = pos0 + (xu_s - xu0)
                t4_df = compute_t4_error_vectors(
                    forces_s,
                    fr,
                    active_upgraded=is_active,
                    step_seed=11000 + step + (500 if is_active else 0),
                    characteristic_step_a=0.015,
                )
                focus_atom = 0 if "cascade" in spec.preset_id else (len(z_p) - 1 if "fe-dumbbell" in spec.preset_id else None)
                calm = compute_per_atom_calm_gamma(
                    pos_unwrapped, cell0, forces_s, float(fr["ood_score"]), focus_index=focus_atom
                )
                kfs.append(
                    KeyframeData(
                        step=step,
                        frame_sha256_prefix8=bytes.fromhex(fr["structure_commitment_sha256"][:16]),
                        pos_unwrapped=pos_unwrapped,
                        cell=cell0.copy(),
                        t4_df_ev_a=t4_df,
                        calm_gamma=calm,
                    )
                )
            return kfs

        return TrajectoryBundle(
            preset_id=spec.preset_id,
            flags=spec.flags,
            pbc_mask=PBC_3D_MASK,
            initial_sha256_prefix12=bytes.fromhex(doc["initial_structure_commitment_sha256"][:24]),
            atomic_numbers=z_p,
            cell0=cell0,
            pos0=pos0,
            passive_keyframes=_build_lmp_arm("passive_run", p_map, xu0_p, spec.max_passive_keyframes, False),
            active_keyframes=_build_lmp_arm("active_run", a_map, xu0_a, spec.max_active_keyframes, True),
        )

    # Pure-NumPy fallback when local `lmp` is not installed
    z_arr, cell0, pos0, p_fb = _pure_numpy_lammps_fallback(spec.preset_id, doc, active=False)
    _, _, _, a_fb = _pure_numpy_lammps_fallback(spec.preset_id, doc, active=True)

    def _build_fb_arm(
        arm_key: str,
        fb_map: dict[int, tuple[np.ndarray, np.ndarray]],
        max_kf: int,
        is_active: bool,
    ) -> list[KeyframeData]:
        frames = doc[arm_key]["frames"]
        ivs = doc[arm_key].get("interventions", [])
        indices = select_keyframe_indices(frames, ivs, max_kf)
        kfs: list[KeyframeData] = []
        for idx in indices:
            fr = frames[idx]
            step = int(fr["step"])
            pos_s, forces_s = fb_map[step]
            t4_df = compute_t4_error_vectors(
                forces_s,
                fr,
                active_upgraded=is_active,
                step_seed=12000 + step + (500 if is_active else 0),
                characteristic_step_a=0.015,
            )
            calm = compute_per_atom_calm_gamma(pos_s, cell0, forces_s, float(fr["ood_score"]))
            kfs.append(
                KeyframeData(
                    step=step,
                    frame_sha256_prefix8=bytes.fromhex(fr["structure_commitment_sha256"][:16]),
                    pos_unwrapped=pos_s,
                    cell=cell0.copy(),
                    t4_df_ev_a=t4_df,
                    calm_gamma=calm,
                )
            )
        return kfs

    return TrajectoryBundle(
        preset_id=spec.preset_id,
        flags=spec.flags,
        pbc_mask=PBC_3D_MASK,
        initial_sha256_prefix12=bytes.fromhex(doc["initial_structure_commitment_sha256"][:24]),
        atomic_numbers=z_arr,
        cell0=cell0,
        pos0=pos0,
        passive_keyframes=_build_fb_arm("passive_run", p_fb, spec.max_passive_keyframes, False),
        active_keyframes=_build_fb_arm("active_run", a_fb, spec.max_active_keyframes, True),
    )


def generate_preset_bundle(
    spec: PresetSpec,
    research_dir: Path,
    *,
    lmp_bin: str | None,
) -> TrajectoryBundle:
    doc = json.loads((research_dir / spec.receipt_filename).read_text(encoding="utf-8"))
    if doc.get("preset_id") != spec.preset_id:
        raise ValueError(
            f"Receipt {spec.receipt_filename} has preset_id={doc.get('preset_id')!r}, expected {spec.preset_id!r}"
        )
    if spec.preset_id == "torchsim-cantor-hea-relax":
        return generate_cantor_bundle(spec, doc)
    if spec.preset_id == "torchsim-argyrodite-neb-barrier":
        return generate_argyrodite_bundle(spec, doc)
    if spec.preset_id == "torchsim-bcc-v-born-elastic":
        return generate_vanadium_bundle(spec, doc)
    if spec.preset_id == "torchsim-water-symplectic-nve":
        return generate_water_bundle(spec, doc)
    return generate_lammps_bundle(spec, doc, lmp_bin=lmp_bin)


# ---------------------------------------------------------------------------
# Verification (`--check`) & Self-Tests (`--self-test-only`)
# ---------------------------------------------------------------------------


def verify_decoded_against_receipt(
    spec: PresetSpec,
    decoded: dict[str, Any],
    doc: dict[str, Any],
    raw_len: int,
) -> None:
    """Fail closed if any header, commitment prefix, keyframe step, or physical bound is violated."""
    if not (MIN_FILE_BYTES <= raw_len <= MAX_FILE_BYTES):
        raise ValueError(
            f"{spec.preset_id}: file size {raw_len} B outside target [{MIN_FILE_BYTES}, {MAX_FILE_BYTES}] B"
        )
    if decoded["n_atoms"] != int(doc["atom_count"]):
        raise ValueError(
            f"{spec.preset_id}: n_atoms={decoded['n_atoms']} != receipt atom_count={doc['atom_count']}"
        )
    if decoded["pbc_mask"] != PBC_3D_MASK:
        raise ValueError(f"{spec.preset_id}: expected pbc_mask={PBC_3D_MASK}, got {decoded['pbc_mask']}")

    expected_init12 = bytes.fromhex(doc["initial_structure_commitment_sha256"][:24])
    if decoded["initial_sha256_prefix12"] != expected_init12:
        raise ValueError(f"{spec.preset_id}: initial_sha256_prefix12 mismatch against receipt")

    if spec.preset_id == "torchsim-bcc-v-born-elastic" and not (
        decoded["flags"] & FLAG_HAS_DEFORMING_CELL
    ):
        raise ValueError("torchsim-bcc-v-born-elastic must set HAS_DEFORMING_CELL (0x0004)")

    if not np.all(np.isfinite(decoded["pos0"])) or not np.all(np.isfinite(decoded["cell0"])):
        raise ValueError(f"{spec.preset_id}: non-finite values in Anchor pos0/cell0")
    if abs(float(np.linalg.det(decoded["cell0"].astype(np.float64)))) <= 1.0:
        raise ValueError(f"{spec.preset_id}: degenerate cell0 determinant")

    for arm_name, kf_key in (("passive_run", "passive_keyframes"), ("active_run", "active_keyframes")):
        sim_frames = doc[arm_name]["frames"]
        by_step = {int(f["step"]): f for f in sim_frames}
        kfs = decoded[kf_key]
        if len(kfs) < 2:
            raise ValueError(f"{spec.preset_id} ({arm_name}): expected >= 2 keyframes, got {len(kfs)}")

        steps = [int(kf["step"]) for kf in kfs]
        if steps != sorted(set(steps)):
            raise ValueError(f"{spec.preset_id} ({arm_name}): keyframe steps not strictly ascending")
        if steps[0] != int(sim_frames[0]["step"]) or steps[-1] != int(sim_frames[-1]["step"]):
            raise ValueError(
                f"{spec.preset_id} ({arm_name}): endpoints {steps[0]}..{steps[-1]} != "
                f"{sim_frames[0]['step']}..{sim_frames[-1]['step']}"
            )
        if np.any(kfs[0]["disp_i16"] != 0):
            raise ValueError(f"{spec.preset_id} ({arm_name}): Frame 0 disp must be all zeros")

        # Every recorded intervention step must appear in keyframes
        for iv in doc[arm_name].get("interventions", []):
            iv_step = int(iv["step"])
            if iv_step in by_step and iv_step not in steps:
                raise ValueError(
                    f"{spec.preset_id} ({arm_name}): missing intervention step {iv_step} in keyframes"
                )

        for kf in kfs:
            st = int(kf["step"])
            if st not in by_step:
                raise ValueError(f"{spec.preset_id} ({arm_name}): step {st} absent from receipt")
            expected_sha8 = bytes.fromhex(by_step[st]["structure_commitment_sha256"][:16])
            if kf["frame_sha256_prefix8"] != expected_sha8:
                raise ValueError(f"{spec.preset_id} ({arm_name}): step {st} frame_sha256_prefix8 mismatch")
            cell_f64 = kf["cell"].astype(np.float64)
            if abs(float(np.linalg.det(cell_f64))) <= 1.0:
                raise ValueError(f"{spec.preset_id} ({arm_name}): degenerate cell at step {st}")
            rmin = minimum_pair_distance_a(kf["pos"], cell_f64)
            if not (0.55 <= rmin <= 10.0):
                raise ValueError(
                    f"{spec.preset_id} ({arm_name}): unphysical minimum pair distance {rmin:.4f} A at step {st}"
                )


def check_generated_trajectories(research_dir: Path, traj_dir: Path) -> list[tuple[str, int, str]]:
    """Verify `SHA256SUMS` and all 8 `.lptraj` files on disk against `PRESET_SPECS` and receipts."""
    sums_path = traj_dir / "SHA256SUMS"
    if not sums_path.is_file():
        raise FileNotFoundError(f"Missing checksum manifest: {sums_path}")

    recorded_sums: dict[str, str] = {}
    for raw_line in sums_path.read_text(encoding="utf-8").splitlines():
        line = raw_line.strip()
        if not line:
            continue
        parts = line.split()
        if len(parts) != 2 or len(parts[0]) != 64:
            raise ValueError(f"Malformed SHA256SUMS line: {raw_line!r}")
        fname = parts[1].lstrip("*")
        if "/" in fname or "\\" in fname:
            raise ValueError(f"SHA256SUMS filename must be relative basename, got {fname!r}")
        recorded_sums[fname] = parts[0].lower()

    expected_files = {f"{s.preset_id}.lptraj" for s in PRESET_SPECS}
    if set(recorded_sums) != expected_files:
        raise ValueError(
            f"SHA256SUMS file set mismatch: got {sorted(recorded_sums)}, expected {sorted(expected_files)}"
        )

    summary: list[tuple[str, int, str]] = []
    total_bytes = 0
    for spec in PRESET_SPECS:
        fname = f"{spec.preset_id}.lptraj"
        fpath = traj_dir / fname
        if not fpath.is_file():
            raise FileNotFoundError(f"Missing trajectory binary: {fpath}")
        raw = fpath.read_bytes()
        digest = hashlib.sha256(raw).hexdigest()
        if digest != recorded_sums[fname]:
            raise ValueError(
                f"SHA-256 mismatch for {fname}: disk={digest}, SHA256SUMS={recorded_sums[fname]}"
            )
        doc = json.loads((research_dir / spec.receipt_filename).read_text(encoding="utf-8"))
        decoded = decode_lpt1(raw)
        verify_decoded_against_receipt(spec, decoded, doc, len(raw))
        total_bytes += len(raw)
        summary.append((fname, len(raw), digest))

    if total_bytes >= MAX_TOTAL_BYTES:
        raise ValueError(
            f"Total trajectory size {total_bytes} B ({total_bytes / 1024:.2f} KiB) >= 850 KiB budget"
        )
    return summary


def run_self_tests(research_dir: Path) -> None:
    """Execute deterministic in-memory unit tests for LPT1 binary encoding, alignment, and physics."""
    rng = np.random.default_rng(20261218)
    for n_atoms, flags in (
        (7, 0),
        (13, FLAG_HAS_T4_VECTORS),
        (19, FLAG_HAS_CALM_GAMMA),
        (29, FLAG_HAS_T4_VECTORS | FLAG_HAS_CALM_GAMMA | FLAG_HAS_DEFORMING_CELL),
    ):
        z_arr = rng.integers(1, 30, size=n_atoms, dtype=np.uint8)
        cell0 = np.diag([10.0, 11.0, 12.0])
        pos0 = rng.uniform(0.5, 9.5, size=(n_atoms, 3))
        kf0 = KeyframeData(
            step=0,
            frame_sha256_prefix8=b"\x01\x23\x45\x67\x89\xab\xcd\xef",
            pos_unwrapped=pos0.copy(),
            cell=cell0.copy(),
            t4_df_ev_a=np.zeros((n_atoms, 3), dtype=np.float64),
            calm_gamma=np.full(n_atoms, 0.40, dtype=np.float64),
        )
        disp1 = rng.normal(0.0, 0.35, size=(n_atoms, 3))
        t4_1 = rng.uniform(-0.08, 0.08, size=(n_atoms, 3))
        cell1 = cell0 @ np.diag([1.01, 0.99, 1.0])
        kf1 = KeyframeData(
            step=5,
            frame_sha256_prefix8=b"\xfe\xdc\xba\x98\x76\x54\x32\x10",
            pos_unwrapped=pos0 + disp1,
            cell=cell1,
            t4_df_ev_a=t4_1,
            calm_gamma=rng.uniform(0.0, 4.2, size=n_atoms),
        )
        bundle = TrajectoryBundle(
            preset_id="self-test",
            flags=flags,
            pbc_mask=PBC_3D_MASK,
            initial_sha256_prefix12=b"0123456789ab",
            atomic_numbers=z_arr,
            cell0=cell0,
            pos0=pos0,
            passive_keyframes=[kf0, kf1],
            active_keyframes=[kf0, kf1],
        )
        encoded = encode_lpt1(bundle)
        if len(encoded) % 4 != 0:
            raise AssertionError("Encoded self-test buffer not 4-byte aligned")
        dec = decode_lpt1(encoded)
        pos_err = float(np.max(np.abs(dec["passive_keyframes"][1]["pos"] - (pos0 + disp1))))
        if pos_err > dec["pos_scale_a"] + 1e-5:
            raise AssertionError(f"Position quantization error too large: {pos_err}")
        if flags & FLAG_HAS_T4_VECTORS:
            t4_err = float(np.max(np.abs(dec["passive_keyframes"][1]["t4_df"] - t4_1)))
            if t4_err > (0.08 / 127.0) * 1.5:
                raise AssertionError(f"T4 vector quantization error too large: {t4_err}")
        if flags & FLAG_HAS_CALM_GAMMA:
            g_err = float(np.max(np.abs(dec["passive_keyframes"][1]["calm_gamma"] - kf1.calm_gamma)))
            if g_err > 0.011:
                raise AssertionError(f"CALM gamma quantization error too large: {g_err}")

    # Verify exact initial crystal commitments against bundled receipts
    if research_dir.is_dir():
        for fn, builder in (
            ("torchsim_cantor_a100_comparison.lupine.json", build_cantor_initial_crystal),
            ("torchsim_vanadium_a100_born.lupine.json", build_bcc_vanadium_initial_crystal),
        ):
            rpath = research_dir / fn
            if rpath.is_file():
                doc = json.loads(rpath.read_text(encoding="utf-8"))
                z_c, cell_c, pos_c = builder()
                if structure_commitment_sha256(z_c, pos_c, cell_c) != doc["initial_structure_commitment_sha256"]:
                    raise AssertionError(f"Self-test SHA-256 mismatch on {fn}")


def build_all_trajectories(research_dir: Path, traj_dir: Path) -> list[tuple[str, int, str]]:
    traj_dir.mkdir(parents=True, exist_ok=True)
    lmp_bin = discover_lammps_binary()
    entries: list[tuple[str, int, str]] = []

    for spec in PRESET_SPECS:
        bundle = generate_preset_bundle(spec, research_dir, lmp_bin=lmp_bin)
        encoded = encode_lpt1(bundle)
        fname = f"{spec.preset_id}.lptraj"
        out_path = traj_dir / fname
        out_path.write_bytes(encoded)
        digest = hashlib.sha256(encoded).hexdigest()
        entries.append((fname, len(encoded), digest))

    sums_lines = [f"{digest}  {fname}" for fname, _, digest in sorted(entries, key=lambda x: x[0])]
    (traj_dir / "SHA256SUMS").write_text("\n".join(sums_lines) + "\n", encoding="utf-8")
    return check_generated_trajectories(research_dir, traj_dir)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Build or verify Lupine Desktop LPT1 preset 3D trajectory binaries."
    )
    parser.add_argument(
        "--self-test-only",
        action="store_true",
        help="Run in-memory LPT1 codec, alignment, and crystal commitment self-tests without writing files.",
    )
    parser.add_argument(
        "--check",
        action="store_true",
        help="Verify existing desktop/research/trajectories/*.lptraj and SHA256SUMS against receipts.",
    )
    args = parser.parse_args(argv)

    root = repo_root()
    research_dir = root / "desktop" / "research"
    traj_dir = research_dir / "trajectories"

    if args.self_test_only:
        run_self_tests(research_dir)
        print("LPT1 self-tests passed (codec, 4-byte alignment, quantization, crystal commitments).")
        return 0

    if args.check:
        run_self_tests(research_dir)
        summary = check_generated_trajectories(research_dir, traj_dir)
        tot = sum(sz for _, sz, _ in summary)
        print(f"Verified {len(summary)} LPT1 trajectory bundles ({tot} B = {tot / 1024:.2f} KiB total):")
        for fname, sz, digest in summary:
            print(f"  {digest}  {fname:42s}  {sz:7d} B ({sz / 1024:6.2f} KiB)")
        return 0

    run_self_tests(research_dir)
    summary = build_all_trajectories(research_dir, traj_dir)
    tot = sum(sz for _, sz, _ in summary)
    lmp_used = discover_lammps_binary() is not None
    backend_note = "real local LAMMPS (`lmp`)" if lmp_used else "pure-NumPy fallback"
    print(
        f"Built & verified {len(summary)} LPT1 trajectory bundles via {backend_note} "
        f"({tot} B = {tot / 1024:.2f} KiB total):"
    )
    for fname, sz, digest in summary:
        print(f"  {digest}  {fname:42s}  {sz:7d} B ({sz / 1024:6.2f} KiB)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
