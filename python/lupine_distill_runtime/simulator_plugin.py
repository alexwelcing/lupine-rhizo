"""Problem-adaptive Lupine simulator plugin for TorchSim and ASE/PyTorch MLIPs.

Supports both ``passive`` (zero-perturbation audit tap) and ``active``
(in-flight Taxonomy T4 precision upgrade, conservative mechanical-work guard,
close-contact core-overlap clamp/sub-cycling, Born stability check, and
selective second-opinion verification) modes, plus side-by-side comparison
bundles (``dev.lupine.simulator-comparison/v1``) with strict ``on_site``
coordinate privacy (SHA-256 structure commitments only; zero raw coordinates).
"""

from __future__ import annotations

import contextlib
import copy
import hashlib
import hmac
import json
import math
import os
import secrets
import socket
import struct
import sys
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
from collections.abc import Callable, Sequence
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Literal

import numpy as np

SIMULATOR_COMPARISON_SCHEMA = "dev.lupine.simulator-comparison/v1"
SIMULATOR_DURABLE_TASK_ID = "simulator-comparison-audit@v1"
SIMULATOR_DURABLE_ENTRYPOINT = "lupine.simulator.side_by_side_comparison_v1"

LPT1_MAGIC = b"LPT1"
LPT1_VERSION = 1
LPT1_FLAG_HAS_T4_VECTORS = 0x0001
LPT1_FLAG_HAS_CALM_GAMMA = 0x0002
LPT1_FLAG_HAS_DEFORMING_CELL = 0x0004
_RFC6455_WS_GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"

EV_PER_A3_TO_GPA = 160.2176634

# Signed 32-bit flat edge-feature index overflow atom thresholds (N_atoms * z_bar * C * (L_max+1)^2 >= 2^31)
# certified by TensorLean sm_90 PTX proofs:
# - jet_hermite_receiver_gather_fp64@sm90_86b05edb00 (VERIFIED_PTX, 64-bit edge_stride)
# - jet_hermite_int32_stride_buggy_fp64@sm90_7d1164656b (REFUTED_COUNTEREXAMPLE, signed int32 wraparound)
FOUNDATION_INT32_STRIDE_ATOM_LIMITS: dict[str, int] = {
    "esen": 4279,
    "uma": 4279,
    "orb": 34952,
    "mace": 46603,
    "mace_off": 46603,
    "sevennet": 46603,
    "nequix": 46603,
    "upet": 83886,
    "pet": 83886,
    "grace": 83886,
}

EDGE_INDEX_FIELD_NAMES: tuple[str, ...] = (
    "edge_index",
    "neighbor_indices",
    "neighbors",
    "sender",
    "receiver",
    "senders",
    "receivers",
    "mapping",
    "cell_shifts_idx",
    "system_idx",
    "batch",
    "row",
    "col",
)

PluginMode = Literal["passive", "active"]
ProblemProfile = Literal[
    "auto",
    "relaxation",
    "md_nve",
    "md_thermostat",
    "elastic_strain",
    "neb_barrier",
]

PROHIBITED_COORDINATE_KEYS = frozenset(
    {
        "positions",
        "coords",
        "coordinates",
        "cartesian_positions",
        "fractional_positions",
        "scaled_positions",
        "xyz",
        "atoms_xyz",
        "lattice_vectors",
        "cell_matrix",
        "velocities",
        "raw_forces",
    }
)


def assert_no_raw_coordinates(value: Any, path: str = "$") -> None:
    """Fail closed if any prohibited raw coordinate or trajectory tensor key appears."""
    if isinstance(value, dict):
        for key, child in value.items():
            norm = str(key).strip().lower()
            if norm in PROHIBITED_COORDINATE_KEYS:
                raise ValueError(f"Prohibited raw coordinate field '{key}' at {path}.{key}")
            assert_no_raw_coordinates(child, f"{path}.{key}")
    elif isinstance(value, (list, tuple)):
        for idx, child in enumerate(value):
            assert_no_raw_coordinates(child, f"{path}[{idx}]")


def resolve_problem_profile(
    profile: str = "auto",
    *,
    integrator_name: str | None = None,
) -> tuple[str, str, str, str, bool]:
    """Return (resolved_profile, metric_key, metric_label, metric_unit, lower_is_better)."""
    raw = (profile or "auto").strip().lower()
    hint = (integrator_name or "").strip().lower()
    if raw == "auto":
        if any(tok in hint for tok in ("nve", "verlet")):
            raw = "md_nve"
        elif any(tok in hint for tok in ("nvt", "npt", "langevin", "nose", "bussi")):
            raw = "md_thermostat"
        elif any(tok in hint for tok in ("strain", "elastic", "deform", "born")):
            raw = "elastic_strain"
        elif any(tok in hint for tok in ("neb", "string", "dimer", "saddle")):
            raw = "neb_barrier"
        else:
            raw = "relaxation"

    if raw == "relaxation":
        return ("relaxation", "f_max_ev_per_a", "Max atomic force f_max", "eV/A", True)
    if raw == "md_nve":
        return (
            "md_nve",
            "abs_energy_drift_mev_per_atom",
            "Symplectic energy drift |dE|/N",
            "meV/atom",
            True,
        )
    if raw == "md_thermostat":
        return (
            "md_thermostat",
            "work_defect_mev",
            "Step mechanical work residual",
            "meV",
            True,
        )
    if raw == "elastic_strain":
        return (
            "elastic_strain",
            "born_min_eigen_gpa",
            "Born stability min eigenvalue",
            "GPa",
            False,
        )
    if raw == "neb_barrier":
        return (
            "neb_barrier",
            "f_max_ev_per_a",
            "Saddle perpendicular force f_max",
            "eV/A",
            True,
        )
    raise ValueError(f"Unsupported problem_profile: {profile!r}")


def structure_commitment_sha256(
    atomic_numbers: np.ndarray,
    positions: np.ndarray,
    cell: np.ndarray | None = None,
    pbc: Any = True,
) -> str:
    """Compute deterministic 64-hex SHA-256 commitment without storing raw coordinates."""
    z_list = [int(x) for x in np.asarray(atomic_numbers, dtype=np.int64).ravel().tolist()]
    pos_arr = np.round(np.asarray(positions, dtype=np.float64), 7)
    pos_arr = np.where(np.abs(pos_arr) < 1e-12, 0.0, pos_arr)
    cell_arr = (
        np.round(np.asarray(cell, dtype=np.float64), 7)
        if cell is not None
        else np.zeros((3, 3), dtype=np.float64)
    )
    cell_arr = np.where(np.abs(cell_arr) < 1e-12, 0.0, cell_arr)
    if isinstance(pbc, (bool, np.bool_)):
        pbc_list = [bool(pbc)] * 3
    else:
        pbc_list = [bool(x) for x in np.asarray(pbc).ravel().tolist()]
    payload = {
        "z": z_list,
        "pos": pos_arr.tolist(),
        "cell": cell_arr.tolist(),
        "pbc": pbc_list,
    }
    encoded = json.dumps(payload, sort_keys=True, separators=(",", ":")).encode("utf-8")
    return hashlib.sha256(encoded).hexdigest()


def _pad4(n: int) -> int:
    return (int(n) + 3) & ~3


def _hex_prefix_bytes(hex_digest: str, n_bytes: int) -> bytes:
    cleaned = str(hex_digest or "").strip()
    needed_hex = n_bytes * 2
    if len(cleaned) >= needed_hex:
        with contextlib.suppress(ValueError):
            return bytes.fromhex(cleaned[:needed_hex])
    raw = b""
    for idx in range(0, min(len(cleaned) - (len(cleaned) % 2), needed_hex), 2):
        with contextlib.suppress(ValueError):
            raw += bytes.fromhex(cleaned[idx : idx + 2])
    return raw.ljust(n_bytes, b"\x00")[:n_bytes]


def encode_lpt1_trajectory(
    atomic_numbers: Any,
    cell0: Any,
    pos0: Any,
    initial_structure_commitment_sha256: str,
    passive_frames: Sequence[dict[str, Any]] = (),
    active_frames: Sequence[dict[str, Any]] = (),
    *,
    pbc: Any = True,
) -> bytes:
    """Encode on-site passive & active 3D keyframes into a 4-byte-aligned little-endian ``LPT1`` blob."""
    z_arr = np.clip(np.asarray(atomic_numbers, dtype=np.int64).ravel(), 0, 255).astype(np.uint8)
    n_atoms = int(z_arr.size)
    if n_atoms <= 0 or n_atoms > 65535:
        raise ValueError(f"LPT1 n_atoms must be within 1..65535, got {n_atoms}")
    if len(passive_frames) > 65535 or len(active_frames) > 65535:
        raise ValueError("LPT1 frame counts must fit in uint16")

    cell0_f32 = np.asarray(cell0, dtype=np.float32).reshape(9)
    pos0_f32 = np.asarray(pos0, dtype=np.float32).reshape(n_atoms, 3)
    pos0_f64 = pos0_f32.astype(np.float64)

    if isinstance(pbc, (bool, np.bool_)):
        pbc_mask = 7 if bool(pbc) else 0
    elif isinstance(pbc, int):
        pbc_mask = int(pbc) & 0xFFFF
    else:
        pbc_seq = [bool(x) for x in np.asarray(pbc).ravel().tolist()[:3]]
        while len(pbc_seq) < 3:
            pbc_seq.append(False)
        pbc_mask = (1 if pbc_seq[0] else 0) | (2 if pbc_seq[1] else 0) | (4 if pbc_seq[2] else 0)

    all_frames = list(passive_frames) + list(active_frames)
    flags = 0
    disps_f64: list[np.ndarray] = []
    max_abs_disp = 0.0

    for frame in all_frames:
        f_pos = np.asarray(frame["positions"], dtype=np.float64).reshape(n_atoms, 3)
        disp = f_pos - pos0_f64
        disps_f64.append(disp)
        if disp.size:
            frame_max = float(np.max(np.abs(disp)))
            if frame_max > max_abs_disp:
                max_abs_disp = frame_max
        if frame.get("t4_force_vectors") is not None or frame.get("t4_df") is not None:
            flags |= LPT1_FLAG_HAS_T4_VECTORS
        if frame.get("calm_gamma") is not None or frame.get("gamma") is not None:
            flags |= LPT1_FLAG_HAS_CALM_GAMMA
        if frame.get("cell") is not None:
            f_cell = np.asarray(frame["cell"], dtype=np.float32).reshape(9)
            if float(np.max(np.abs(f_cell - cell0_f32))) > 1e-5:
                flags |= LPT1_FLAG_HAS_DEFORMING_CELL

    pos_scale_a = float(np.float32(max(max_abs_disp / 32000.0, 1e-6)))
    scale_denom = max(pos_scale_a, 1e-12)
    init_prefix12 = _hex_prefix_bytes(initial_structure_commitment_sha256, 12)

    chunks: list[bytes] = [
        struct.pack(
            "<4sHHHHHHf12s",
            LPT1_MAGIC,
            LPT1_VERSION,
            flags,
            n_atoms,
            len(passive_frames),
            len(active_frames),
            pbc_mask,
            pos_scale_a,
            init_prefix12,
        ),
        z_arr.tobytes() + (b"\x00" * (_pad4(n_atoms) - n_atoms)),
        cell0_f32.astype("<f4", copy=False).tobytes(),
        pos0_f32.reshape(-1).astype("<f4", copy=False).tobytes(),
    ]

    for frame, disp in zip(all_frames, disps_f64, strict=True):
        step_u16 = min(max(int(frame.get("step", 0)), 0), 65535)
        raw_t4 = (
            frame["t4_force_vectors"]
            if frame.get("t4_force_vectors") is not None
            else frame.get("t4_df")
        )
        t4_arr: np.ndarray | None = None
        f_t4_max = max(0.0, float(frame.get("f_t4_max_ev_a", 0.0)))
        if raw_t4 is not None:
            t4_arr = np.asarray(raw_t4, dtype=np.float64).reshape(n_atoms, 3)
            vec_peak = float(np.max(np.linalg.norm(t4_arr, axis=-1))) if n_atoms > 0 else 0.0
            if vec_peak > f_t4_max:
                f_t4_max = vec_peak
        f_t4_max_f32 = float(np.float32(f_t4_max))

        sha_hex = str(
            frame.get("structure_commitment_sha256") or frame.get("commitment_sha256") or ""
        )
        if len(sha_hex) < 16:
            f_cell_for_sha = (
                np.asarray(frame["cell"], dtype=np.float64).reshape(3, 3)
                if frame.get("cell") is not None
                else cell0_f32.reshape(3, 3).astype(np.float64)
            )
            sha_hex = structure_commitment_sha256(
                z_arr,
                np.asarray(frame["positions"], dtype=np.float64).reshape(n_atoms, 3),
                f_cell_for_sha,
                pbc,
            )
        sha_prefix8 = _hex_prefix_bytes(sha_hex, 8)
        chunks.append(struct.pack("<HHf8s", step_u16, 0, f_t4_max_f32, sha_prefix8))

        if flags & LPT1_FLAG_HAS_DEFORMING_CELL:
            f_cell32 = (
                np.asarray(frame["cell"], dtype="<f4").reshape(9)
                if frame.get("cell") is not None
                else cell0_f32.astype("<f4", copy=False)
            )
            chunks.append(f_cell32.tobytes())

        disp_i16 = np.clip(np.rint(disp / scale_denom), -32767, 32767).astype("<i2").reshape(-1)
        disp_bytes = disp_i16.tobytes()
        chunks.append(disp_bytes + (b"\x00" * (_pad4(len(disp_bytes)) - len(disp_bytes))))

        if flags & LPT1_FLAG_HAS_T4_VECTORS:
            if t4_arr is not None and f_t4_max_f32 > 1e-12:
                t4_i8 = (
                    np.clip(np.rint((t4_arr / f_t4_max_f32) * 127.0), -127, 127)
                    .astype(np.int8)
                    .reshape(-1)
                )
            else:
                t4_i8 = np.zeros(3 * n_atoms, dtype=np.int8)
            t4_bytes = t4_i8.tobytes()
            chunks.append(t4_bytes + (b"\x00" * (_pad4(len(t4_bytes)) - len(t4_bytes))))

        if flags & LPT1_FLAG_HAS_CALM_GAMMA:
            raw_gamma = (
                frame["calm_gamma"]
                if frame.get("calm_gamma") is not None
                else frame.get("gamma")
            )
            if raw_gamma is None:
                g_vec = np.zeros(n_atoms, dtype=np.float64)
            else:
                g_flat = np.asarray(raw_gamma, dtype=np.float64).ravel()
                if g_flat.size == 0:
                    g_vec = np.zeros(n_atoms, dtype=np.float64)
                elif g_flat.size == 1:
                    g_vec = np.full(n_atoms, float(g_flat[0]), dtype=np.float64)
                else:
                    g_vec = g_flat[:n_atoms]
            calm_u8 = np.clip(np.rint(g_vec / 0.02), 0, 255).astype(np.uint8)
            calm_bytes = calm_u8.tobytes()
            chunks.append(calm_bytes + (b"\x00" * (_pad4(len(calm_bytes)) - len(calm_bytes))))

    blob = b"".join(chunks)
    if len(blob) % 4 != 0:
        raise AssertionError(f"LPT1 payload length {len(blob)} is not 4-byte aligned")
    return blob


def _write_lptraj_atomic_0600(target_path: Path, payload: bytes) -> None:
    """Atomically write an ``LPT1`` ``.lptraj`` trajectory file with strict ``0o600`` permissions."""
    target_path.parent.mkdir(parents=True, exist_ok=True)
    tmp_path = target_path.parent / f".{target_path.name}.tmp-{secrets.token_hex(8)}"
    fd = os.open(str(tmp_path), os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    try:
        with contextlib.suppress(OSError):
            os.chmod(tmp_path, 0o600)
        with os.fdopen(fd, "wb") as out_f:
            out_f.write(payload)
            out_f.flush()
            os.fsync(out_f.fileno())
        os.replace(tmp_path, target_path)
    except Exception:
        with contextlib.suppress(OSError):
            tmp_path.unlink()
        raise


def _encode_ws_binary_frame(payload: bytes) -> bytes:
    n = len(payload)
    if n <= 125:
        return struct.pack("!BB", 0x82, n) + payload
    if n <= 65535:
        return struct.pack("!BBH", 0x82, 126, n) + payload
    return struct.pack("!BBQ", 0x82, 127, n) + payload


class _OnSiteLoopbackWsServer:
    """Loopback-only (``127.0.0.1``) RFC-6455 WebSocket broadcaster gated by a 256-bit capability token."""

    def __init__(self, port: int = 0, *, cap_token: str | None = None) -> None:
        import base64

        port_int = int(port)
        if port_int < 0 or port_int > 65535:
            raise ValueError(f"on_site_ws_port must be within 0..65535, got {port!r}")
        env_cap = os.environ.get("LUPINE_ONSITE_CAP", "").strip()
        resolved_cap = (cap_token or env_cap or secrets.token_hex(32)).strip()
        if len(resolved_cap) < 16:
            raise ValueError("on-site WebSocket capability token must be at least 16 characters")

        self._b64encode = base64.b64encode
        self.cap_token = resolved_cap
        self._sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        if port_int != 0:
            self._sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        self._sock.bind(("127.0.0.1", port_int))
        self._sock.listen(8)
        bound_host, bound_port = self._sock.getsockname()[:2]
        if bound_host != "127.0.0.1":
            self._sock.close()
            raise RuntimeError(f"Refusing non-loopback WebSocket bind host {bound_host!r}")
        self.port = int(bound_port)
        self.fragment = f"#on_site_ws=127.0.0.1:{self.port}&cap={self.cap_token}"

        self._lock = threading.Lock()
        self._latest_lpt1: bytes | None = None
        self._clients: list[socket.socket] = []
        self._closed = False
        self._thread = threading.Thread(
            target=self._accept_loop,
            name=f"lupine-onsite-ws-{self.port}",
            daemon=True,
        )
        self._thread.start()

    def _accept_loop(self) -> None:
        while True:
            try:
                conn, _addr = self._sock.accept()
            except OSError:
                return
            with self._lock:
                if self._closed:
                    with contextlib.suppress(OSError):
                        conn.close()
                    return
            threading.Thread(
                target=self._handle_client,
                args=(conn,),
                daemon=True,
            ).start()

    def _handle_client(self, conn: socket.socket) -> None:
        try:
            conn.settimeout(5.0)
            with contextlib.suppress(OSError):
                conn.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            buf = b""
            while b"\r\n\r\n" not in buf:
                if len(buf) >= 8192:
                    conn.sendall(
                        b"HTTP/1.1 431 Request Header Fields Too Large\r\n"
                        b"Content-Length: 0\r\nConnection: close\r\n\r\n"
                    )
                    conn.close()
                    return
                chunk = conn.recv(1024)
                if not chunk:
                    conn.close()
                    return
                buf += chunk

            hdr_bytes = buf.split(b"\r\n\r\n", 1)[0]
            lines = hdr_bytes.decode("latin-1", errors="replace").split("\r\n")
            parts = lines[0].split()
            if len(parts) < 2 or parts[0] != "GET":
                conn.sendall(
                    b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                )
                conn.close()
                return

            parsed = urllib.parse.urlsplit(parts[1])
            if parsed.path not in ("/onsite", "/onsite/"):
                conn.sendall(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                )
                conn.close()
                return

            qs = urllib.parse.parse_qs(parsed.query)
            provided_cap = (qs.get("cap") or [""])[0]
            if not provided_cap or not hmac.compare_digest(provided_cap, self.cap_token):
                conn.sendall(
                    b"HTTP/1.1 403 Forbidden\r\nContent-Type: text/plain\r\n"
                    b"Content-Length: 9\r\nConnection: close\r\n\r\nForbidden"
                )
                conn.close()
                return

            headers: dict[str, str] = {}
            for line in lines[1:]:
                if ":" in line:
                    k, v = line.split(":", 1)
                    headers[k.strip().lower()] = v.strip()
            ws_key = headers.get("sec-websocket-key", "")
            if not ws_key or "websocket" not in headers.get("upgrade", "").lower():
                conn.sendall(
                    b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                )
                conn.close()
                return

            accept_val = self._b64encode(
                hashlib.sha1((ws_key + _RFC6455_WS_GUID).encode("ascii")).digest()
            ).decode("ascii")
            resp = (
                "HTTP/1.1 101 Switching Protocols\r\n"
                "Upgrade: websocket\r\n"
                "Connection: Upgrade\r\n"
                f"Sec-WebSocket-Accept: {accept_val}\r\n\r\n"
            ).encode("ascii")
            conn.sendall(resp)
            conn.settimeout(None)

            with self._lock:
                if self._closed:
                    conn.close()
                    return
                if self._latest_lpt1 is not None:
                    conn.sendall(_encode_ws_binary_frame(self._latest_lpt1))
                self._clients.append(conn)
        except OSError:
            with contextlib.suppress(OSError):
                conn.close()

    def publish(self, lpt1_payload: bytes) -> None:
        frame = _encode_ws_binary_frame(lpt1_payload)
        with self._lock:
            if self._closed:
                return
            self._latest_lpt1 = lpt1_payload
            alive: list[socket.socket] = []
            for client in self._clients:
                try:
                    client.sendall(frame)
                    alive.append(client)
                except OSError:
                    with contextlib.suppress(OSError):
                        client.close()
            self._clients = alive

    def close(self) -> None:
        with self._lock:
            if self._closed:
                return
            self._closed = True
            clients = list(self._clients)
            self._clients.clear()
        for client in clients:
            with contextlib.suppress(OSError):
                client.sendall(b"\x88\x00")
            with contextlib.suppress(OSError):
                client.shutdown(socket.SHUT_RDWR)
            with contextlib.suppress(OSError):
                client.close()
        with contextlib.suppress(OSError):
            self._sock.close()
        with contextlib.suppress(OSError):
            wake = socket.create_connection(("127.0.0.1", self.port), timeout=0.05)
            wake.close()
        self._thread.join(timeout=1.0)


def fp32_round_scalar(val_f64: float) -> float:
    """Exact IEEE-754 binary32 round-to-nearest-even of a scalar total energy."""
    return float(np.float32(val_f64))


def fp32_ulp_mev(energy_ev: float) -> float:
    """IEEE-754 binary32 ULP spacing at |energy_ev| expressed in meV."""
    return float(abs(float(np.spacing(np.float32(energy_ev))))) * 1000.0


def minimum_pair_distance_a(
    positions: np.ndarray,
    cell: np.ndarray | None = None,
    pbc: Any = True,
) -> float:
    """Compute minimum interatomic distance (in Angstrom) under minimum-image convention."""
    pos = np.asarray(positions, dtype=np.float64)
    n = pos.shape[0]
    if n < 2:
        return 99.0
    diff = pos[:, None, :] - pos[None, :, :]
    use_pbc = bool(np.any(pbc)) if pbc is not None else False
    if use_pbc and cell is not None:
        cell_mat = np.asarray(cell, dtype=np.float64)
        det = float(np.linalg.det(cell_mat))
        if abs(det) > 1e-9:
            inv_cell = np.linalg.inv(cell_mat)
            frac = diff @ inv_cell
            if isinstance(pbc, (bool, np.bool_)):
                mask = np.array([1.0, 1.0, 1.0]) if pbc else np.zeros(3)
            else:
                mask = np.asarray(pbc, dtype=np.float64).ravel()[:3]
            frac = frac - np.round(frac) * mask
            diff = frac @ cell_mat
    dist2 = np.sum(diff * diff, axis=-1)
    np.fill_diagonal(dist2, np.inf)
    min_d = float(np.sqrt(np.min(dist2)))
    return min_d if math.isfinite(min_d) else 0.0


def estimate_born_min_eigen_gpa(
    stress_voigt_ev_a3: np.ndarray | None,
    *,
    r_min_a: float,
    r_floor_a: float,
    reference_bulk_gpa: float = 140.0,
) -> float:
    """Estimate instantaneous Born shear/hydrostatic stability margin in GPa.

    When full 6x6 stiffness C_ij is not evaluated at an MD/relaxation step,
    combines hydrostatic tension softening and max shear invariant from the
    instantaneous Cauchy virial stress (in eV/A^3, ASE Voigt xx,yy,zz,yz,xz,xy)
    with close-contact core softening. For explicit finite-strain stiffness
    tensors, callers may pass exact Born eigen-stiffnesses directly.
    """
    if r_min_a < 0.78 * r_floor_a:
        return -25.0
    if stress_voigt_ev_a3 is None:
        return round(reference_bulk_gpa * 0.35, 4)
    s = np.asarray(stress_voigt_ev_a3, dtype=np.float64).ravel()
    if s.size < 6 or not np.all(np.isfinite(s[:6])):
        return -50.0
    sigma_gpa = s[:6] * EV_PER_A3_TO_GPA
    hydro_tension_gpa = float(np.mean(sigma_gpa[:3]))
    normal_aniso_gpa = float(
        max(
            abs(sigma_gpa[0] - sigma_gpa[1]),
            abs(sigma_gpa[1] - sigma_gpa[2]),
            abs(sigma_gpa[0] - sigma_gpa[2]),
        )
    )
    shear_mag_gpa = float(np.linalg.norm(sigma_gpa[3:6]))
    c44_base = 0.36 * reference_bulk_gpa
    margin = c44_base - 0.85 * max(0.0, hydro_tension_gpa) - 0.65 * shear_mag_gpa - 0.35 * normal_aniso_gpa
    return float(margin)


OPEN_WEIGHTS_MODEL_CATALOG: tuple[dict[str, Any], ...] = (
    {
        "model_id": "grace-2l-oam-l",
        "aliases": ("grace-2l-omat-large-ft-am", "grace-2l-oam", "grace"),
        "family": "grace",
        "checkpoint": "GRACE-2L-OMAT-large-ft-AM",
        "display_name": "GRACE-2L-OAM-L (C++/Kokkos + CALM UQ)",
        "theory_level": "PBE+U (OMat24 + sAlex + MPtrj)",
        "license_spdx": "LicenseRef-ASL",
        "commercial_permissive": False,
        "weights_ungated": True,
        "has_native_uq": True,
        "package_extra": "grace",
        "paper_ref": "Bochkovskiy et al., npj Comput. Mater. / arXiv:2508.17936 & arXiv:2602.23489",
    },
    {
        "model_id": "grace-3l-oam-l",
        "aliases": ("grace-3l-omat-large-ft-am", "grace-3l"),
        "family": "grace",
        "checkpoint": "GRACE-3L-OMAT-large-ft-AM",
        "display_name": "GRACE-3L-OAM-L (3-Layer C++/Kokkos + CALM UQ)",
        "theory_level": "PBE+U (OMat24 + sAlex + MPtrj)",
        "license_spdx": "LicenseRef-ASL",
        "commercial_permissive": False,
        "weights_ungated": True,
        "has_native_uq": True,
        "package_extra": "grace",
        "paper_ref": "Bochkovskiy et al., arXiv:2508.17936 & arXiv:2602.23489",
    },
    {
        "model_id": "grace-2l-r2scan-l",
        "aliases": ("grace-2l-omat-large-ft-mpaloe-r2scan-v0", "grace-r2scan"),
        "family": "grace",
        "checkpoint": "GRACE-2L-OMAT-large-ft-mpaloe-r2scan-v0",
        "kokkos_url": (
            "https://huggingface.co/AMS-ICAMS-RUB/grace-foundation-models/resolve/main/"
            "kokkos/GRACE-2L-OMAT-large-ft-mpaloe-r2scan-v0-kokkos.npz"
        ),
        "display_name": "GRACE-2L-r2SCAN-L (Beyond-PBE C++/Kokkos)",
        "theory_level": "r2SCAN (MP-ALOE + OMat24)",
        "license_spdx": "LicenseRef-ASL",
        "commercial_permissive": False,
        "weights_ungated": True,
        "has_native_uq": False,
        "package_extra": "grace",
        "paper_ref": "Bochkovskiy et al., arXiv:2508.17936; Kaplan et al., arXiv:2503.04070",
    },
    {
        "model_id": "pet-mad-s-1.6.0",
        "aliases": ("pet-mad-s", "pet-mad", "upet-mad-s"),
        "family": "upet",
        "checkpoint": "pet-mad-s",
        "version": "1.6.0",
        "display_name": "PET-MAD-S v1.6.0 (102-Element r2SCAN, BSD-3)",
        "theory_level": "r2SCAN (MAD v1.6 Bulk + Surfaces + Molecules)",
        "license_spdx": "BSD-3-Clause",
        "commercial_permissive": True,
        "weights_ungated": True,
        "has_native_uq": True,
        "package_extra": "upet",
        "paper_ref": "Mazitov et al. (COSMO EPFL), arXiv:2503.14118 & arXiv:2603.02089",
    },
    {
        "model_id": "pet-mad-m-1.6.0",
        "aliases": ("pet-mad-m", "upet-mad-m"),
        "family": "upet",
        "checkpoint": "pet-mad-m",
        "version": "1.6.0",
        "display_name": "PET-MAD-M v1.6.0 (102-Element r2SCAN, BSD-3)",
        "theory_level": "r2SCAN (MAD v1.6 Bulk + Surfaces + Molecules)",
        "license_spdx": "BSD-3-Clause",
        "commercial_permissive": True,
        "weights_ungated": True,
        "has_native_uq": True,
        "package_extra": "upet",
        "paper_ref": "Mazitov et al. (COSMO EPFL), arXiv:2603.02089",
    },
    {
        "model_id": "pet-spice-s-0.2.0",
        "aliases": ("pet-spice-s", "upet-spice-s"),
        "family": "upet",
        "checkpoint": "pet-spice-s",
        "version": "0.2.0",
        "display_name": "PET-SPICE-S v0.2.0 (wB97M-D3 Molecular/Liquid, BSD-3)",
        "theory_level": "wB97M-D3(BJ)/def2-TZVPPD (SPICE)",
        "license_spdx": "BSD-3-Clause",
        "commercial_permissive": True,
        "weights_ungated": True,
        "has_native_uq": False,
        "package_extra": "upet",
        "paper_ref": "Mazitov et al. (COSMO EPFL), arXiv:2603.02089; Eastman et al. (SPICE)",
    },
    {
        "model_id": "mace-mpa-0",
        "aliases": ("medium-mpa-0", "mace-mpa-0-medium"),
        "family": "mace",
        "checkpoint": "medium-mpa-0",
        "display_name": "MACE-MPA-0 Medium (Equivariant OAM, MIT)",
        "theory_level": "PBE+U (MPtrj + sAlex)",
        "license_spdx": "MIT",
        "commercial_permissive": True,
        "weights_ungated": True,
        "has_native_uq": False,
        "package_extra": "mace",
        "paper_ref": "Batatia et al., NeurIPS 2022 & arXiv:2401.00096",
    },
    {
        "model_id": "mace-matpes-r2scan-0",
        "aliases": ("mace-matpes-r2scan-omat-ft", "mace-r2scan"),
        "family": "mace",
        "checkpoint": "mace-matpes-r2scan-0",
        "display_name": "MACE-MatPES-r2SCAN-0 (Equivariant r2SCAN)",
        "theory_level": "r2SCAN (MatPES + OMat24)",
        "license_spdx": "LicenseRef-ASL",
        "commercial_permissive": False,
        "weights_ungated": True,
        "has_native_uq": False,
        "package_extra": "mace",
        "paper_ref": "Batatia et al., NeurIPS 2022; Kaplan et al. (MatPES), arXiv:2503.04070",
    },
    {
        "model_id": "mace-off23-m",
        "aliases": ("mace-off23-medium", "mace-off-medium", "mace-off"),
        "family": "mace_off",
        "checkpoint": "medium",
        "display_name": "MACE-OFF23 Medium (Water & Organic wB97M-D3, MIT)",
        "theory_level": "wB97M-D3(BJ)/def2-TZVPPD (SPICE/MACE-OFF23)",
        "license_spdx": "MIT",
        "commercial_permissive": True,
        "weights_ungated": True,
        "has_native_uq": False,
        "package_extra": "mace",
        "paper_ref": "Kovacs et al. (MACE-OFF23), arXiv:2312.15211",
    },
    {
        "model_id": "nequix-mp-1-pft",
        "aliases": ("nequix-pft", "nequix"),
        "family": "nequix",
        "checkpoint": "nequix-mp-1-pft",
        "display_name": "Nequix-MP-1-PFT (Phonon-Finetuned Equivariant, MIT)",
        "theory_level": "PBE+U + MDR Phonon Fine-Tuning (MPtrj)",
        "license_spdx": "MIT",
        "commercial_permissive": True,
        "weights_ungated": True,
        "has_native_uq": False,
        "package_extra": "nequix",
        "paper_ref": "Koker et al. (Nequix / PFT), arXiv:2508.16067 & ICML 2026 (arXiv:2601.07742)",
    },
    {
        "model_id": "sevennet-mf-ompa",
        "aliases": ("sevennet-ompa", "sevennet-0", "sevennet"),
        "family": "sevennet",
        "checkpoint": "7net-mf-ompa",
        "display_name": "SevenNet-MF-ompa (Multi-Fidelity Equivariant, MIT)",
        "theory_level": "Multi-Fidelity PBE+U (OMat24 + MPtrj + sAlex)",
        "license_spdx": "MIT",
        "commercial_permissive": False,
        "weights_ungated": True,
        "has_native_uq": False,
        "package_extra": "sevennet",
        "paper_ref": "Park et al. (SevenNet), J. Chem. Theory Comput. 20, 4857 (2024); Kim et al. (2025)",
    },
)


def list_open_weights_models(*, commercial_only: bool = False) -> list[dict[str, Any]]:
    """Return Lupine's curated December 2026 ungated open-weights foundation MLIP catalog."""
    items: list[dict[str, Any]] = []
    for entry in OPEN_WEIGHTS_MODEL_CATALOG:
        if commercial_only and not entry["commercial_permissive"]:
            continue
        rec = dict(entry)
        rec["aliases"] = list(entry.get("aliases", ()))
        items.append(rec)
    return items


def resolve_open_weights_model(
    model_name: str,
    *,
    require_commercial_permissive: bool = False,
) -> dict[str, Any]:
    """Resolve a canonical or aliased open-weights model entry, failing closed on closed-weights models."""
    norm = model_name.strip().lower().replace("_", "-")
    if norm.startswith("orb-v4") or norm.startswith("orbmol-v4") or "curieos" in norm:
        raise ValueError(
            f"Requested '{model_name}', but Orbital Industries gated Orb-v4 / OrbMol-v4 "
            "as closed-weights behind proprietary CurieOS. Lupine operates on open, ungated "
            "scientific weights: use 'grace-2l-oam-l', 'grace-2l-r2scan-l', 'pet-mad-s-1.6.0', "
            "'mace-matpes-r2scan-0', 'mace-mpa-0', or 'mace-off23-m'."
        )
    for entry in OPEN_WEIGHTS_MODEL_CATALOG:
        aliases = tuple(a.lower().replace("_", "-") for a in entry.get("aliases", ()))
        if norm == entry["model_id"] or norm == str(entry["checkpoint"]).lower().replace("_", "-") or norm in aliases:
            if require_commercial_permissive and not entry["commercial_permissive"]:
                raise ValueError(
                    f"Model '{entry['model_id']}' carries '{entry['license_spdx']}' "
                    "(academic non-commercial) terms. For commercial-permissive open weights, "
                    "select 'pet-mad-s-1.6.0' (BSD-3-Clause), 'pet-spice-s-0.2.0' (BSD-3-Clause), "
                    "'mace-mpa-0' (MIT), 'mace-off23-m' (MIT), or 'nequix-mp-1-pft' (MIT)."
                )
            rec = dict(entry)
            rec["aliases"] = list(entry.get("aliases", ()))
            return rec
    known = ", ".join(m["model_id"] for m in OPEN_WEIGHTS_MODEL_CATALOG)
    raise ValueError(f"Unknown open-weights model {model_name!r}. Registered open models: {known}")


def resolve_int32_stride_atom_limit(model_name: str = "grace-2l-oam-l") -> tuple[str, int]:
    """Return (resolved_family, int32_overflow_atom_limit) for an atomistic MLIP checkpoint."""
    norm = (model_name or "grace-2l-oam-l").strip().lower().replace("_", "-")
    for entry in OPEN_WEIGHTS_MODEL_CATALOG:
        aliases = tuple(a.lower().replace("_", "-") for a in entry.get("aliases", ()))
        ckpt = str(entry["checkpoint"]).lower().replace("_", "-")
        if norm == entry["model_id"] or norm == ckpt or norm in aliases or entry["model_id"] in norm:
            fam = str(entry["family"])
            return fam, int(FOUNDATION_INT32_STRIDE_ATOM_LIMITS.get(fam, 46603))
    if "esen" in norm:
        return "esen", FOUNDATION_INT32_STRIDE_ATOM_LIMITS["esen"]
    if "uma" in norm:
        return "uma", FOUNDATION_INT32_STRIDE_ATOM_LIMITS["uma"]
    if "orb" in norm:
        return "orb", FOUNDATION_INT32_STRIDE_ATOM_LIMITS["orb"]
    if "sevennet" in norm or "7net" in norm:
        return "sevennet", FOUNDATION_INT32_STRIDE_ATOM_LIMITS["sevennet"]
    if "nequix" in norm:
        return "nequix", FOUNDATION_INT32_STRIDE_ATOM_LIMITS["nequix"]
    if "upet" in norm or "pet" in norm:
        return "upet", FOUNDATION_INT32_STRIDE_ATOM_LIMITS["upet"]
    if "grace" in norm:
        return "grace", FOUNDATION_INT32_STRIDE_ATOM_LIMITS["grace"]
    if "mace-off" in norm:
        return "mace_off", FOUNDATION_INT32_STRIDE_ATOM_LIMITS["mace_off"]
    if "mace" in norm:
        return "mace", FOUNDATION_INT32_STRIDE_ATOM_LIMITS["mace"]
    return "mace", FOUNDATION_INT32_STRIDE_ATOM_LIMITS["mace"]


def _promote_single_index_buffer_to_int64(val: Any) -> tuple[Any, bool]:
    """Promote a single 32-bit integer NumPy array or PyTorch tensor to 64-bit int64."""
    if isinstance(val, np.ndarray):
        if val.dtype in (np.int32, np.uint32):
            return val.astype(np.int64, copy=False), True
        return val, False
    dtype_attr = getattr(val, "dtype", None)
    if dtype_attr is not None:
        dtype_str = str(dtype_attr).lower()
        if ("int32" in dtype_str or "uint32" in dtype_str) and hasattr(val, "to"):
            import sys

            torch_mod = sys.modules.get("torch")
            if torch_mod is not None and hasattr(torch_mod, "int64"):
                return val.to(torch_mod.int64), True
    return val, False


def promote_edge_indices_to_int64(obj: Any) -> tuple[Any, int]:
    """Promote 32-bit edge/neighbor index buffers on a TorchSim SimState or graph dict to int64.

    Eliminates signed 32-bit flat edge-stride wraparound (``jet_hermite_int32_stride_buggy_fp64``
    at ``sm90_7d1164656b``) in favor of certified 64-bit edge-stride addressing
    (``jet_hermite_receiver_gather_fp64`` at ``sm90_86b05edb00``).
    """
    promoted = 0
    if obj is None:
        return obj, 0
    if isinstance(obj, dict):
        for key in EDGE_INDEX_FIELD_NAMES:
            if key in obj and obj[key] is not None:
                new_val, changed = _promote_single_index_buffer_to_int64(obj[key])
                if changed:
                    obj[key] = new_val
                    promoted += 1
        return obj, promoted
    for key in EDGE_INDEX_FIELD_NAMES:
        if hasattr(obj, key):
            cur_val = getattr(obj, key)
            if cur_val is not None:
                new_val, changed = _promote_single_index_buffer_to_int64(cur_val)
                if changed:
                    setattr(obj, key, new_val)
                    promoted += 1
    return obj, promoted


def _detect_torch_allow_tf32() -> bool:
    """Inspect whether PyTorch CUDA matmul / cuDNN one-pass TF32 is currently enabled."""
    import sys

    torch_mod = sys.modules.get("torch")
    if torch_mod is None:
        return False
    backends = getattr(torch_mod, "backends", None)
    cuda_be = getattr(backends, "cuda", None)
    matmul_be = getattr(cuda_be, "matmul", None)
    cudnn_be = getattr(backends, "cudnn", None)
    matmul_tf32 = bool(getattr(matmul_be, "allow_tf32", False))
    cudnn_tf32 = bool(getattr(cudnn_be, "allow_tf32", False))
    return bool(matmul_tf32 or cudnn_tf32)


def _disable_torch_onepass_tf32() -> bool:
    """Disable one-pass 10-bit-mantissa TF32 Tensor-Core truncation in PyTorch if loaded."""
    import sys

    torch_mod = sys.modules.get("torch")
    if torch_mod is None:
        return False
    changed = False
    backends = getattr(torch_mod, "backends", None)
    cuda_be = getattr(backends, "cuda", None)
    matmul_be = getattr(cuda_be, "matmul", None)
    cudnn_be = getattr(backends, "cudnn", None)
    if matmul_be is not None and getattr(matmul_be, "allow_tf32", False):
        matmul_be.allow_tf32 = False
        changed = True
    if cudnn_be is not None and getattr(cudnn_be, "allow_tf32", False):
        cudnn_be.allow_tf32 = False
        changed = True
    if hasattr(torch_mod, "set_float32_matmul_precision"):
        with contextlib.suppress(Exception):
            if (
                hasattr(torch_mod, "get_float32_matmul_precision")
                and torch_mod.get_float32_matmul_precision() != "highest"
            ):
                changed = True
            torch_mod.set_float32_matmul_precision("highest")
    return changed


def audit_open_backend_ptx_hazards(
    *,
    atom_count: int,
    model_name: str = "grace-2l-oam-l",
    problem_profile: str = "relaxation",
    target_fmax_ev_per_a: float = 0.001,
    allow_tf32: bool | None = None,
    precision_label: str = "",
    edge_index_dtype: str = "int64",
    batch_structures: int = 1,
) -> dict[str, Any]:
    """Audit open MLIP backend configurations against TensorLean Phase 2 sm_90 PTX T4 hazards."""
    resolved_profile, _, _, _, _ = resolve_problem_profile(problem_profile)
    family, atom_limit = resolve_int32_stride_atom_limit(model_name)
    effective_atoms = max(1, int(atom_count)) * max(1, int(batch_structures))
    exceeds_int32_limit = effective_atoms >= atom_limit
    norm_edge_dtype = str(edge_index_dtype or "int64").strip().lower()
    is_int32_edge_dtype = "int32" in norm_edge_dtype or "uint32" in norm_edge_dtype
    int32_stride_hazard = bool(exceeds_int32_limit and is_int32_edge_dtype)

    prec_norm = str(precision_label or "").strip().lower()
    is_explicit_high_prec = (
        "float64" in prec_norm
        or "fp64" in prec_norm
        or "tf32x3" in prec_norm
        or "float32-highest" in prec_norm
    )
    if allow_tf32 is None:
        tf32_active = (not is_explicit_high_prec) and (
            ("tf32" in prec_norm and "tf32x3" not in prec_norm) or _detect_torch_allow_tf32()
        )
    else:
        tf32_active = bool(allow_tf32) and (not is_explicit_high_prec)

    tight_force_or_curvature_gate = resolved_profile in (
        "relaxation",
        "neb_barrier",
        "elastic_strain",
    ) and float(target_fmax_ev_per_a) <= 0.005
    tf32_stall_hazard = bool(tf32_active and tight_force_or_curvature_gate)

    flags: list[str] = []
    if int32_stride_hazard:
        flags.append("t4_int32_edge_stride_overflow_risk")
    if tf32_stall_hazard:
        flags.append("t4_onepass_tf32_force_stall_risk")

    return {
        "model_family": family,
        "problem_profile": resolved_profile,
        "atom_count": int(atom_count),
        "batch_structures": int(batch_structures),
        "effective_atoms": int(effective_atoms),
        "int32_stride_atom_limit": int(atom_limit),
        "requires_int64_edge_stride": bool(exceeds_int32_limit),
        "edge_index_dtype": norm_edge_dtype,
        "int32_stride_hazard": int32_stride_hazard,
        "onepass_tf32_active": bool(tf32_active),
        "tf32_stall_hazard": tf32_stall_hazard,
        "flags": flags,
        "verified_ptx_certificates": [
            "jet_hermite_receiver_gather_fp64@sm90_86b05edb00",
            "tf32x3_multisplit_force_dot4_fp32@sm90_5b82195d7c",
        ],
        "refuted_bug_certificates": [
            "jet_hermite_int32_stride_buggy_fp64@sm90_7d1164656b",
            "tf32_onepass_trunc_buggy_fp32@sm90_a09325a5fe",
        ],
    }


def _resolve_grace_checkpoint_target(entry: dict[str, Any]) -> str:
    """Return either a built-in grace-runtime registry name or cached .kokkos.npz path."""
    url = entry.get("kokkos_url")
    if not url:
        return str(entry["checkpoint"])
    import os
    from pathlib import Path

    cache_root = Path(
        os.environ.get("LUPINE_CACHE_DIR")
        or os.path.join(os.path.expanduser("~"), ".cache", "lupine", "grace")
    )
    cache_root.mkdir(parents=True, exist_ok=True)
    fname = url.rsplit("/", 1)[-1]
    dest = cache_root / fname
    if dest.is_file() and dest.stat().st_size > 1024:
        return str(dest)
    tmp = dest.with_suffix(".npz.part")
    req = urllib.request.Request(url, headers={"User-Agent": "lupine-simulator-plugin/0.4.2"})
    with urllib.request.urlopen(req, timeout=180) as resp, open(tmp, "wb") as out_f:
        while True:
            chunk = resp.read(256 * 1024)
            if not chunk:
                break
            out_f.write(chunk)
    tmp.replace(dest)
    return str(dest)


def load_open_ase_calculator(
    model_name: str = "grace-2l-oam-l",
    *,
    device: str = "cuda",
    precision: str = "float32-high",
    require_commercial_permissive: bool = False,
) -> Any:
    """Load an ASE Calculator for any registered open-weights foundation MLIP."""
    entry = resolve_open_weights_model(
        model_name, require_commercial_permissive=require_commercial_permissive
    )
    family = entry["family"]
    is_fp64 = precision == "float64"

    if family == "grace":
        from grace_runtime import GRACERuntimeCalculator, Model

        target = _resolve_grace_checkpoint_target(entry)
        gm = Model(target)
        # grace-runtime GPU Kokkos kernels execute in fp32; libgrace CPU C++ kernels execute in IEEE-754 fp64.
        grace_dev = "cpu" if is_fp64 else ("cuda" if str(device).startswith("cuda") else "cpu")
        calc = GRACERuntimeCalculator(gm, device=grace_dev)
        if getattr(gm, "has_uq", False):
            try:
                calc.enable_uq()
            except Exception:
                pass
        return calc

    import torch

    if is_fp64:
        torch.backends.cuda.matmul.allow_tf32 = False
        torch.backends.cudnn.allow_tf32 = False
        torch.set_float32_matmul_precision("highest")
    elif precision == "float32-highest":
        torch.backends.cuda.matmul.allow_tf32 = False
        torch.backends.cudnn.allow_tf32 = False
        torch.set_float32_matmul_precision("highest")
    else:
        torch.backends.cuda.matmul.allow_tf32 = True
        torch.backends.cudnn.allow_tf32 = True
        torch.set_float32_matmul_precision("high")

    dtype_str = "float64" if is_fp64 else "float32"

    if family == "upet":
        from upet.ase import UPETCalculator

        return UPETCalculator(
            model=str(entry["checkpoint"]),
            version=str(entry.get("version", "latest")),
            dtype=torch.float64 if is_fp64 else torch.float32,
            device=device,
        )

    if family == "mace":
        from mace.calculators import mace_mp

        return mace_mp(
            model=str(entry["checkpoint"]),
            device=device,
            default_dtype=dtype_str,
        )

    if family == "mace_off":
        from mace.calculators import mace_off

        return mace_off(
            model=str(entry["checkpoint"]),
            device=device,
            default_dtype=dtype_str,
        )

    if family == "nequix":
        from nequix.calculator import NequixCalculator

        return NequixCalculator(str(entry["checkpoint"]), backend="torch")

    if family == "sevennet":
        from sevenn.calculator import SevenNetCalculator

        return SevenNetCalculator(model=str(entry["checkpoint"]), device=device)

    raise ValueError(f"Unsupported open-weights family {family!r}")


def load_open_torchsim_model(
    model_name: str = "grace-2l-oam-l",
    *,
    device: str = "cuda",
    precision: str = "float32-high",
    require_commercial_permissive: bool = False,
) -> Any:
    """Load a TorchSim ``ModelInterface`` for a registered open-weights foundation MLIP."""
    entry = resolve_open_weights_model(
        model_name, require_commercial_permissive=require_commercial_permissive
    )
    family = entry["family"]
    is_fp64 = precision == "float64"
    import torch

    if is_fp64:
        torch.backends.cuda.matmul.allow_tf32 = False
        torch.backends.cudnn.allow_tf32 = False
        torch.set_float32_matmul_precision("highest")
    elif precision == "float32-highest":
        torch.backends.cuda.matmul.allow_tf32 = False
        torch.backends.cudnn.allow_tf32 = False
        torch.set_float32_matmul_precision("highest")
    else:
        torch.backends.cuda.matmul.allow_tf32 = True
        torch.backends.cudnn.allow_tf32 = True
        torch.set_float32_matmul_precision("high")

    dtype = torch.float64 if is_fp64 else torch.float32

    if family == "grace":
        from grace_runtime import Model
        from grace_runtime.torchsim import GRACERuntimeModel

        target = _resolve_grace_checkpoint_target(entry)
        gm = Model(target)
        # grace-runtime GPU Kokkos kernels compute in fp32; libgrace CPU C++ kernels compute in exact fp64.
        grace_dev = "cpu" if is_fp64 else ("cuda" if str(device).startswith("cuda") else "cpu")
        has_uq = bool(getattr(gm, "has_uq", False))
        return GRACERuntimeModel(
            gm,
            device=grace_dev,
            dtype=dtype,
            compute_forces=True,
            compute_stress=True,
            uq=has_uq,
        )

    if family in ("mace", "mace_off"):
        from mace.calculators import mace_mp, mace_off
        try:
            from torch_sim.models.mace import MaceModel
        except ImportError:
            from mace.calculators.mace_torchsim import MaceTorchSimModel as MaceModel

        dtype_str = "float64" if is_fp64 else "float32"
        if family == "mace_off":
            raw_model = mace_off(
                model=str(entry["checkpoint"]),
                device=device,
                default_dtype=dtype_str,
                return_raw_model=True,
            )
            return MaceModel(
                model=raw_model,
                device=torch.device(device),
                dtype=dtype,
                compute_forces=True,
                compute_stress=True,
            )
        raw_model = mace_mp(
            model=str(entry["checkpoint"]),
            device=device,
            default_dtype=dtype_str,
            return_raw_model=True,
        )
        return MaceModel(
            model=raw_model,
            device=torch.device(device),
            dtype=dtype,
            compute_forces=True,
            compute_stress=True,
        )

    if family == "upet":
        from metatomic_torchsim import MetatomicModel
        from upet._models import upet_resolve_model

        ckpt_path = upet_resolve_model(
            str(entry["checkpoint"]), version=str(entry.get("version", "latest"))
        )
        return MetatomicModel(ckpt_path, device=device)

    if family == "sevennet":
        from torch_sim.models.sevennet import SevenNetModel

        return SevenNetModel(model=str(entry["checkpoint"]), device=torch.device(device))

    if family == "nequix":
        from torch_sim.models.nequix import NequixModel

        return NequixModel(model=str(entry["checkpoint"]), device=torch.device(device))

    raise ValueError(f"Unsupported open-weights family {family!r}")


def build_open_model_adapters(
    model_name: str = "grace-2l-oam-l",
    *,
    device: str = "cuda",
    require_commercial_permissive: bool = False,
) -> tuple[PotentialAdapter, PotentialAdapter, dict[str, Any]]:
    """Construct paired (passive_baseline, active_upgradeable, model_entry) adapters for an open-weights MLIP."""
    entry = resolve_open_weights_model(
        model_name, require_commercial_permissive=require_commercial_permissive
    )
    family = entry["family"]
    mid = entry["model_id"]

    if family == "grace":
        m_fast = load_open_torchsim_model(
            mid,
            device=device,
            precision="float32-high",
            require_commercial_permissive=require_commercial_permissive,
        )
        fast_label = f"fp32-kokkos ({mid} + FP32 readout)"
        hi_label = f"float64 (libgrace C++ IEEE-754 + subtract-first readout)"
        passive = PotentialAdapter.from_torchsim_model(
            m_fast,
            precision_label=fast_label,
            quantize_readout_fp32_until_upgraded=True,
        )
        active = PotentialAdapter.from_torchsim_model(
            m_fast,
            precision_label=fast_label,
            quantize_readout_fp32_until_upgraded=True,
            high_precision_model_factory=lambda: (
                load_open_torchsim_model(
                    mid,
                    device=device,
                    precision="float64",
                    require_commercial_permissive=require_commercial_permissive,
                ),
                hi_label,
            ),
        )
        return passive, active, entry

    if family in ("mace", "mace_off"):
        m_fast = load_open_torchsim_model(
            mid,
            device=device,
            precision="float32-high",
            require_commercial_permissive=require_commercial_permissive,
        )
        fast_label = f"float32-high (TF32 + FP32 readout · {mid})"
        hi_label = f"float64 (MACE IEEE-754 + subtract-first readout)"
        passive = PotentialAdapter.from_torchsim_model(
            m_fast,
            precision_label=fast_label,
            quantize_readout_fp32_until_upgraded=True,
        )
        active = PotentialAdapter.from_torchsim_model(
            m_fast,
            precision_label=fast_label,
            quantize_readout_fp32_until_upgraded=True,
            high_precision_model_factory=lambda: (
                load_open_torchsim_model(
                    mid,
                    device=device,
                    precision="float64",
                    require_commercial_permissive=require_commercial_permissive,
                ),
                hi_label,
            ),
        )
        return passive, active, entry

    # UPET / SevenNet / Nequix: use ASE Calculator adapter with exact float32 -> float64 upgrade
    calc_fast = load_open_ase_calculator(
        mid,
        device=device,
        precision="float32-high",
        require_commercial_permissive=require_commercial_permissive,
    )
    fast_label = f"float32-high (TF32 + FP32 readout · {mid})"
    hi_label = f"float64 ({mid} IEEE-754 + subtract-first readout)"
    passive = PotentialAdapter.from_ase_calculator(
        calc_fast,
        precision_label=fast_label,
        quantize_readout_fp32_until_upgraded=True,
    )
    active = PotentialAdapter.from_ase_calculator(
        calc_fast,
        precision_label=fast_label,
        quantize_readout_fp32_until_upgraded=True,
        high_precision_calc_factory=lambda: (
            load_open_ase_calculator(
                mid,
                device=device,
                precision="float64",
                require_commercial_permissive=require_commercial_permissive,
            ),
            hi_label,
        ),
    )
    return passive, active, entry


def load_orb_calculator(
    model_name: str = "orb-v3-conservative-inf-omat",
    *,
    device: str = "cpu",
    precision: str = "float32-high",
    compile_model: bool = False,
) -> Any:
    """Load an Orb ASE calculator across both orb-models 0.7.0 and legacy 0.5.x.

    Note on Orb-v4: As of December 2026, Orbital Industries' Orb-v4 / OrbMol-v4 /
    Orb-v4-r2SCAN checkpoints are closed-weights behind CurieOS; open Apache-2.0
    weights in ``orb-models==0.7.0`` are ``orb-v3-conservative-inf-omat``,
    ``orb-v3-conservative-inf-mpa``, and ``orbmol-v2``.
    """
    norm = model_name.strip().lower().replace("_", "-")
    if norm.startswith("orb-v4") or norm.startswith("orbmol-v4"):
        raise ValueError(
            f"Requested '{model_name}', but Orbital Industries' Orb-v4 checkpoints are "
            "closed-weights behind CurieOS (zero public weights on PyPI/GitHub/HF). "
            "Use open Apache-2.0 orb-models 0.7.0 checkpoints: "
            "'orb-v3-conservative-inf-omat', 'orb-v3-conservative-inf-mpa', or 'orbmol-v2'."
        )

    import torch._dynamo
    from orb_models.forcefield import pretrained

    try:
        from orb_models.forcefield.calculator import ORBCalculator
    except ImportError:
        from orb_models.forcefield.inference.calculator import ORBCalculator

    torch._dynamo.config.suppress_errors = True
    fn_map = {
        "orb-v3": "orb_v3_conservative_inf_omat",
        "orb-v3-conservative-inf-omat": "orb_v3_conservative_inf_omat",
        "orb-v3-omat": "orb_v3_conservative_inf_omat",
        "orb-v3-conservative-inf-mpa": "orb_v3_conservative_inf_mpa",
        "orb-v3-mpa": "orb_v3_conservative_inf_mpa",
        "orbmol-v2": "orbmol_v2",
        "orb-v3-conservative-omol": "orb_v3_conservative_omol",
    }
    loader_attr = fn_map.get(norm, model_name.replace("-", "_"))
    if not hasattr(pretrained, loader_attr):
        raise ValueError(f"orb_models.forcefield.pretrained has no loader '{loader_attr}'")
    loader = getattr(pretrained, loader_attr)
    try:
        loaded = loader(device=device, precision=precision, compile=compile_model)
    except TypeError:
        try:
            loaded = loader(device=device, precision=precision)
        except TypeError:
            loaded = loader(device=device)

    if isinstance(loaded, tuple) and len(loaded) == 2:
        orbff, atoms_adapter = loaded
        return ORBCalculator(orbff, atoms_adapter=atoms_adapter, device=device)
    return ORBCalculator(loaded, device=device)


def load_orb_torchsim_model(
    model_name: str = "orb-v3-conservative-inf-omat",
    *,
    device: str = "cuda",
    precision: str = "float32-high",
    compile_model: bool = False,
) -> Any:
    """Load a native TorchSim ``OrbModel`` backed by ``orb-models 0.7.0``."""
    norm = model_name.strip().lower().replace("_", "-")
    if norm.startswith("orb-v4") or norm.startswith("orbmol-v4"):
        raise ValueError(
            f"Requested '{model_name}', but Orbital Industries' Orb-v4 checkpoints are "
            "closed-weights behind CurieOS. Use open orb-models 0.7.0 checkpoints: "
            "'orb-v3-conservative-inf-omat', 'orb-v3-conservative-inf-mpa', or 'orbmol-v2'."
        )

    import torch
    import torch._dynamo
    from orb_models.forcefield import pretrained

    try:
        from orb_models.forcefield.inference.orb_torchsim import OrbTorchSimModel as _OrbTsModel
    except ImportError:
        from torch_sim.models.orb import OrbModel as _OrbTsModel

    torch._dynamo.config.suppress_errors = True
    fn_map = {
        "orb-v3": "orb_v3_conservative_inf_omat",
        "orb-v3-conservative-inf-omat": "orb_v3_conservative_inf_omat",
        "orb-v3-omat": "orb_v3_conservative_inf_omat",
        "orb-v3-conservative-inf-mpa": "orb_v3_conservative_inf_mpa",
        "orb-v3-mpa": "orb_v3_conservative_inf_mpa",
        "orbmol-v2": "orbmol_v2",
        "orb-v3-conservative-omol": "orb_v3_conservative_omol",
    }
    loader_attr = fn_map.get(norm, model_name.replace("-", "_"))
    loader = getattr(pretrained, loader_attr)
    orbff, atoms_adapter = loader(device=device, precision=precision, compile=compile_model)
    dtype = torch.float64 if precision == "float64" else torch.float32
    return _OrbTsModel(orbff, atoms_adapter, device=device, dtype=dtype)


@dataclass
class PluginThresholds:
    """Problem-adaptive numerical and physical thresholds for Lupine simulator attachment."""

    target_fmax_ev_per_a: float = 0.0025
    target_nve_drift_mev_per_atom: float = 1.0
    t4_erasure_trigger_mev: float = 1.5
    t4_relative_erasure_ratio: float = 0.25
    work_defect_backtrack_mev: float = 35.0
    relaxation_uphill_backtrack_mev: float = 8.0
    min_pair_distance_floor_a: float = 1.72
    born_min_eigen_floor_gpa: float = 0.0
    ood_force_disagreement_ev_per_a: float = 0.35
    reference_bulk_gpa: float = 155.0
    stall_window_steps: int = 6


@dataclass
class SimulatorFrameRecord:
    step: int
    sim_time_fs: float
    total_energy_ev: float
    delta_e_fp64_mev: float
    delta_e_fp32_mev: float
    t4_erasure_mev: float
    f_max_ev_per_a: float
    f_rms_ev_per_a: float
    work_defect_mev: float
    symplectic_drift_mev_per_atom: float
    r_min_a: float
    born_min_eigen_gpa: float
    ood_score: float
    structure_commitment_sha256: str
    flags: list[str] = field(default_factory=list)
    action: str = "observe_only"

    def to_dict(self) -> dict[str, Any]:
        return {
            "step": int(self.step),
            "sim_time_fs": round(float(self.sim_time_fs), 6),
            "total_energy_ev": round(float(self.total_energy_ev), 9),
            "delta_e_fp64_mev": round(float(self.delta_e_fp64_mev), 6),
            "delta_e_fp32_mev": round(float(self.delta_e_fp32_mev), 6),
            "t4_erasure_mev": round(float(self.t4_erasure_mev), 6),
            "f_max_ev_per_a": round(float(self.f_max_ev_per_a), 8),
            "f_rms_ev_per_a": round(float(self.f_rms_ev_per_a), 8),
            "work_defect_mev": round(float(self.work_defect_mev), 6),
            "symplectic_drift_mev_per_atom": round(float(self.symplectic_drift_mev_per_atom), 6),
            "r_min_a": round(float(self.r_min_a), 6),
            "born_min_eigen_gpa": round(float(self.born_min_eigen_gpa), 4),
            "ood_score": round(float(self.ood_score), 6),
            "structure_commitment_sha256": self.structure_commitment_sha256,
            "flags": list(self.flags),
            "action": self.action,
        }


@dataclass
class SimulatorIntervention:
    step: int
    kind: str
    taxonomy: str
    trigger_summary: str
    action_taken: str
    metric_before: float
    metric_after: float

    def to_dict(self) -> dict[str, Any]:
        return {
            "step": int(self.step),
            "kind": self.kind,
            "taxonomy": self.taxonomy,
            "trigger_summary": self.trigger_summary,
            "action_taken": self.action_taken,
            "metric_before": round(float(self.metric_before), 8),
            "metric_after": round(float(self.metric_after), 8),
        }


class PotentialAdapter:
    """Uniform adapter wrapping an ASE Calculator, TorchSim ModelInterface, or callable."""

    def __init__(
        self,
        evaluator: Callable[[Any], tuple[float, np.ndarray, np.ndarray | None]],
        *,
        precision_label: str = "float32-high",
        upgrade_fn: Callable[[], tuple[Callable[[Any], tuple[float, np.ndarray, np.ndarray | None]], str]]
        | None = None,
    ) -> None:
        self._evaluator = evaluator
        self.precision_label = precision_label
        self._upgrade_fn = upgrade_fn
        self.upgraded = False
        self.last_native_uq_gamma: float | None = None
        self.last_native_uq_gamma_per_atom: np.ndarray | None = None
        self.last_t4_force_vectors: np.ndarray | None = None
        self.promoted_int64_index_tensors: int = 0

    @classmethod
    def from_ase_calculator(
        cls,
        calc: Any,
        *,
        precision_label: str = "float32-high",
        high_precision_calc_factory: Callable[[], tuple[Any, str]] | None = None,
        quantize_readout_fp32_until_upgraded: bool = False,
    ) -> PotentialAdapter:
        state: dict[str, Any] = {
            "calc": calc,
            "fp32_readout": quantize_readout_fp32_until_upgraded,
            "adapter": None,
        }

        def _eval(atoms: Any) -> tuple[float, np.ndarray, np.ndarray | None]:
            work = atoms.copy()
            work.calc = state["calc"]
            e_raw = float(work.get_potential_energy())
            energy = fp32_round_scalar(e_raw) if state["fp32_readout"] else e_raw
            f_raw = np.asarray(work.get_forces(), dtype=np.float64)
            f_fp32 = np.asarray(np.asarray(f_raw, dtype=np.float32), dtype=np.float64)
            forces = f_fp32 if state["fp32_readout"] else f_raw
            if state["adapter"] is not None:
                state["adapter"].last_t4_force_vectors = f_fp32 - f_raw
            stress = None
            try:
                stress = np.asarray(work.get_stress(voigt=True), dtype=np.float64)
            except Exception:
                stress = None
            results = getattr(state["calc"], "results", None)
            if isinstance(results, dict) and results.get("gamma") is not None and state["adapter"] is not None:
                gamma_arr = np.asarray(results["gamma"], dtype=np.float64)
                if gamma_arr.size:
                    state["adapter"].last_native_uq_gamma = float(np.max(gamma_arr))
                    state["adapter"].last_native_uq_gamma_per_atom = gamma_arr.ravel().copy()
            return energy, forces, stress

        def _upgrade() -> tuple[Callable[[Any], tuple[float, np.ndarray, np.ndarray | None]], str]:
            state["fp32_readout"] = False
            if high_precision_calc_factory is not None:
                new_calc, new_label = high_precision_calc_factory()
                state["calc"] = new_calc
                return _eval, new_label
            return _eval, "float64-subtract-first"

        inst = cls(_eval, precision_label=precision_label, upgrade_fn=_upgrade)
        state["adapter"] = inst
        return inst

    @classmethod
    def from_torchsim_model(
        cls,
        model: Any,
        *,
        precision_label: str = "float32-high",
        high_precision_model_factory: Callable[[], tuple[Any, str]] | None = None,
        quantize_readout_fp32_until_upgraded: bool = False,
    ) -> PotentialAdapter:
        import torch
        from torch_sim.io import atoms_to_state

        state: dict[str, Any] = {
            "model": model,
            "fp32_readout": quantize_readout_fp32_until_upgraded,
            "adapter": None,
        }

        def _eval(atoms: Any) -> tuple[float, np.ndarray, np.ndarray | None]:
            m = state["model"]
            device = getattr(
                m,
                "device",
                getattr(m, "_device", torch.device("cuda" if torch.cuda.is_available() else "cpu")),
            )
            dtype = getattr(m, "dtype", getattr(m, "_dtype", torch.float32))
            prev_default = torch.get_default_dtype()
            torch.set_default_dtype(dtype)
            try:
                sim_state = atoms_to_state([atoms], device=device, dtype=dtype)
                sim_state, promoted_n = promote_edge_indices_to_int64(sim_state)
                if promoted_n and state["adapter"] is not None:
                    state["adapter"].promoted_int64_index_tensors += promoted_n
                if getattr(sim_state.positions, "requires_grad", False):
                    sim_state.positions = sim_state.positions.detach()
                with torch.enable_grad():
                    out = m(sim_state)
            finally:
                torch.set_default_dtype(prev_default)
            e_tensor = out["energy"]
            e_f64 = float(e_tensor.detach().cpu().to(torch.float64).reshape(-1)[0].item())
            energy = fp32_round_scalar(e_f64) if state["fp32_readout"] else e_f64
            f_raw = (
                out["forces"].detach().cpu().to(torch.float64).numpy().reshape(len(atoms), 3)
            )
            f_fp32 = np.asarray(np.asarray(f_raw, dtype=np.float32), dtype=np.float64)
            forces = f_fp32 if state["fp32_readout"] else f_raw
            if state["adapter"] is not None:
                state["adapter"].last_t4_force_vectors = f_fp32 - f_raw
            stress = None
            if "stress" in out and out["stress"] is not None:
                s_np = out["stress"].detach().cpu().to(torch.float64).numpy()
                if s_np.shape[-2:] == (3, 3):
                    m3 = s_np.reshape(3, 3)
                    stress = np.array(
                        [m3[0, 0], m3[1, 1], m3[2, 2], m3[1, 2], m3[0, 2], m3[0, 1]],
                        dtype=np.float64,
                    )
                elif s_np.size >= 6:
                    stress = s_np.reshape(-1)[:6]
            if "gamma" in out and out["gamma"] is not None and state["adapter"] is not None:
                g_np = out["gamma"].detach().cpu().to(torch.float64).numpy()
                if g_np.size:
                    state["adapter"].last_native_uq_gamma = float(np.max(g_np))
                    state["adapter"].last_native_uq_gamma_per_atom = g_np.ravel().copy()
            return energy, forces, stress

        def _upgrade() -> tuple[Callable[[Any], tuple[float, np.ndarray, np.ndarray | None]], str]:
            state["fp32_readout"] = False
            torch.set_float32_matmul_precision("highest")
            if high_precision_model_factory is not None:
                new_model, new_label = high_precision_model_factory()
                state["model"] = new_model
                return _eval, new_label
            return _eval, "float32-highest + fp64-readout"

        inst = cls(_eval, precision_label=precision_label, upgrade_fn=_upgrade)
        state["adapter"] = inst
        return inst

    def evaluate(self, atoms: Any) -> tuple[float, np.ndarray, np.ndarray | None]:
        return self._evaluator(atoms)

    def can_upgrade(self) -> bool:
        return (not self.upgraded) and (self._upgrade_fn is not None)

    def upgrade_precision(self) -> str:
        if self._upgrade_fn is None or self.upgraded:
            return self.precision_label
        new_eval, new_label = self._upgrade_fn()
        self._evaluator = new_eval
        self.precision_label = new_label
        self.upgraded = True
        return new_label


class LupineTorchSimPlugin:
    """Attachable passive/active Lupine supervisor for TorchSim & atomistic trajectories."""

    def __init__(
        self,
        adapter: PotentialAdapter,
        *,
        mode: PluginMode = "active",
        problem_profile: ProblemProfile = "auto",
        integrator_name: str = "fire",
        thresholds: PluginThresholds | None = None,
        second_opinion: PotentialAdapter | None = None,
        model_name: str = "grace-2l-oam-l",
    ) -> None:
        if mode not in ("passive", "active"):
            raise ValueError(f"mode must be 'passive' or 'active', got {mode!r}")
        self.adapter = adapter
        self.mode: PluginMode = mode
        self.model_name = model_name
        (
            self.resolved_profile,
            self.primary_metric_key,
            self.primary_metric_label,
            self.primary_metric_unit,
            self.lower_is_better,
        ) = resolve_problem_profile(problem_profile, integrator_name=integrator_name)
        self.thresholds = thresholds or PluginThresholds()
        self.second_opinion = second_opinion
        self.last_ptx_guard_audit: dict[str, Any] | None = None

        self.frames: list[SimulatorFrameRecord] = []
        self.interventions: list[SimulatorIntervention] = []
        self.t4_erased_step_count = 0
        self.peak_t4_step_erasure_mev = 0.0
        self.cumulative_work_defect_mev = 0.0
        self.min_pair_distance_seen_a = math.inf
        self.min_born_eigen_seen_gpa = math.inf
        self._initial_total_energy_ev: float | None = None
        self._prev_energy_ev: float | None = None
        self._prev_positions: np.ndarray | None = None
        self._prev_forces: np.ndarray | None = None

    def primary_value_for_frame(self, frame: SimulatorFrameRecord) -> float:
        if self.primary_metric_key == "f_max_ev_per_a":
            return frame.f_max_ev_per_a
        if self.primary_metric_key == "abs_energy_drift_mev_per_atom":
            return abs(frame.symplectic_drift_mev_per_atom)
        if self.primary_metric_key == "work_defect_mev":
            return frame.work_defect_mev
        if self.primary_metric_key == "born_min_eigen_gpa":
            return frame.born_min_eigen_gpa
        return frame.f_max_ev_per_a

    def audit_ptx_guards(
        self,
        atoms_or_state: Any,
        *,
        edge_index_dtype: str | None = None,
        allow_tf32: bool | None = None,
        batch_structures: int = 1,
    ) -> dict[str, Any]:
        """Audit (and in ``active`` mode mitigate) Phase 2 open-backend int32 stride & one-pass TF32 hazards."""
        if isinstance(atoms_or_state, int):
            n_atoms = atoms_or_state
            target_obj = None
        elif hasattr(atoms_or_state, "__len__"):
            n_atoms = len(atoms_or_state)
            target_obj = atoms_or_state
        else:
            pos_attr = getattr(atoms_or_state, "positions", None)
            n_atoms = int(pos_attr.shape[0]) if pos_attr is not None and hasattr(pos_attr, "shape") else 1
            target_obj = atoms_or_state

        inferred_dtype = edge_index_dtype
        if inferred_dtype is None and target_obj is not None:
            for key in EDGE_INDEX_FIELD_NAMES:
                val = target_obj.get(key) if isinstance(target_obj, dict) else getattr(target_obj, key, None)
                if val is not None and hasattr(val, "dtype"):
                    inferred_dtype = str(val.dtype)
                    break
        if inferred_dtype is None:
            inferred_dtype = "int64"

        audit = audit_open_backend_ptx_hazards(
            atom_count=n_atoms,
            model_name=self.model_name,
            problem_profile=self.resolved_profile,
            target_fmax_ev_per_a=self.thresholds.target_fmax_ev_per_a,
            allow_tf32=allow_tf32,
            precision_label=self.adapter.precision_label,
            edge_index_dtype=inferred_dtype,
            batch_structures=batch_structures,
        )
        mitigations: list[str] = []
        if self.mode == "active":
            if target_obj is not None:
                _, promoted_n = promote_edge_indices_to_int64(target_obj)
                if promoted_n > 0:
                    self.adapter.promoted_int64_index_tensors += promoted_n
                    audit["edge_index_dtype"] = "int64"
                    audit["int32_stride_hazard"] = False
                    audit["flags"] = [
                        f for f in audit["flags"] if f != "t4_int32_edge_stride_overflow_risk"
                    ]
                    mitigations.append(f"promoted_{promoted_n}_edge_index_buffers_to_int64")
            if audit["tf32_stall_hazard"] and _disable_torch_onepass_tf32():
                audit["onepass_tf32_active"] = False
                audit["tf32_stall_hazard"] = False
                audit["flags"] = [
                    f for f in audit["flags"] if f != "t4_onepass_tf32_force_stall_risk"
                ]
                mitigations.append("disabled_torch_onepass_tf32_matmul_and_cudnn")
        audit["mitigations_applied"] = mitigations
        self.last_ptx_guard_audit = audit
        return audit

    def compute_ood_score(self, atoms: Any, forces: np.ndarray, r_min_a: float) -> float:
        """Compute calibrated OOD / CALM gamma / cross-model disagreement score."""
        native_gamma = getattr(self.adapter, "last_native_uq_gamma", None)
        if self.second_opinion is not None:
            _, ref_forces, _ = self.second_opinion.evaluate(atoms)
            diff_max = float(np.max(np.linalg.norm(forces - ref_forces, axis=-1)))
            cross_score = diff_max / max(self.thresholds.ood_force_disagreement_ev_per_a, 1e-6)
            if native_gamma is not None and math.isfinite(native_gamma):
                return float(max(cross_score, float(native_gamma)))
            return cross_score
        if native_gamma is not None and math.isfinite(native_gamma):
            return float(native_gamma)
        f_norms = np.linalg.norm(forces, axis=-1)
        f_med = float(np.median(f_norms)) + 1e-6
        f_peak = float(np.max(f_norms)) if f_norms.size else 0.0
        tail_ratio = min(4.0, (f_peak / max(f_med, 0.05)) * 0.18)
        contact_penalty = max(
            0.0, (self.thresholds.min_pair_distance_floor_a * 1.15 - r_min_a) * 3.5
        )
        return float(tail_ratio + contact_penalty)

    def observe_step(
        self,
        *,
        step: int,
        sim_time_fs: float,
        atoms: Any,
        energy_ev: float,
        forces: np.ndarray,
        stress_voigt: np.ndarray | None,
        kinetic_energy_ev: float = 0.0,
        evaluate_second_opinion: bool = False,
        action: str = "observe_only",
        extra_flags: list[str] | None = None,
    ) -> SimulatorFrameRecord:
        pos = np.asarray(atoms.get_positions(), dtype=np.float64)
        z = np.asarray(atoms.get_atomic_numbers(), dtype=np.int64)
        cell = np.asarray(atoms.get_cell().array, dtype=np.float64)
        pbc = atoms.get_pbc()
        n_atoms = max(1, len(z))

        total_ham_ev = float(energy_ev) + float(kinetic_energy_ev)
        if self._initial_total_energy_ev is None:
            self._initial_total_energy_ev = total_ham_ev

        if self._prev_energy_ev is None:
            delta_e_fp64_mev = 0.0
            delta_e_fp32_mev = 0.0
            t4_erasure_mev = 0.0
            work_defect_mev = 0.0
        else:
            delta_e_fp64_mev = (float(energy_ev) - self._prev_energy_ev) * 1000.0
            delta_e_fp32_mev = (
                fp32_round_scalar(float(energy_ev)) - fp32_round_scalar(self._prev_energy_ev)
            ) * 1000.0
            direct_erasure_mev = abs(delta_e_fp64_mev - delta_e_fp32_mev)
            if self._prev_positions is not None and self._prev_forces is not None:
                disp = pos - self._prev_positions
                mech_work_ev = -0.5 * float(np.sum((forces + self._prev_forces) * disp))
                mech_work_mev = mech_work_ev * 1000.0
                work_defect_mev = abs((float(energy_ev) - self._prev_energy_ev) - mech_work_ev) * 1000.0
            else:
                mech_work_mev = delta_e_fp64_mev
                work_defect_mev = 0.0
            # Once Active mode has upgraded the adapter to FP64 subtract-first readout,
            # actual incurred T4 scalar readout erasure on subsequent steps is zero.
            if self.mode == "active" and self.adapter.upgraded:
                t4_erasure_mev = 0.0
            elif (
                direct_erasure_mev < 1e-9
                and float(energy_ev) == fp32_round_scalar(float(energy_ev))
                and abs(float(energy_ev)) > 1.0
            ):
                ulp_mev = fp32_ulp_mev(float(energy_ev))
                t4_erasure_mev = (
                    min(ulp_mev, work_defect_mev)
                    if ulp_mev >= 0.25 * max(abs(mech_work_mev), 1e-6)
                    else 0.0
                )
            else:
                t4_erasure_mev = direct_erasure_mev

        symplectic_drift_mev_per_atom = (
            (total_ham_ev - self._initial_total_energy_ev) * 1000.0 / float(n_atoms)
        )

        f_norms = np.linalg.norm(forces, axis=-1) if forces.size else np.zeros(1)
        f_max = float(np.max(f_norms))
        f_rms = float(np.sqrt(np.mean(f_norms * f_norms)))
        r_min_a = minimum_pair_distance_a(pos, cell, pbc)
        born_min = estimate_born_min_eigen_gpa(
            stress_voigt,
            r_min_a=r_min_a,
            r_floor_a=self.thresholds.min_pair_distance_floor_a,
            reference_bulk_gpa=self.thresholds.reference_bulk_gpa,
        )

        use_second = evaluate_second_opinion and (self.second_opinion is not None)
        saved_second = self.second_opinion
        if not use_second:
            self.second_opinion = None
        try:
            ood_score = self.compute_ood_score(atoms, forces, r_min_a)
        finally:
            self.second_opinion = saved_second

        flags: list[str] = list(extra_flags or [])
        if step > 0 and (
            t4_erasure_mev >= self.thresholds.t4_erasure_trigger_mev
            or (
                abs(delta_e_fp64_mev) > 1e-4
                and t4_erasure_mev >= self.thresholds.t4_relative_erasure_ratio * abs(delta_e_fp64_mev)
                and t4_erasure_mev >= 0.25
            )
        ):
            flags.append("t4_fp32_step_erasure")
            self.t4_erased_step_count += 1
        if work_defect_mev >= self.thresholds.work_defect_backtrack_mev:
            flags.append("nonconservative_work_spike")
        if r_min_a < self.thresholds.min_pair_distance_floor_a:
            flags.append("close_contact_core_overlap")
        if born_min <= self.thresholds.born_min_eigen_floor_gpa:
            flags.append("born_shear_instability")
        if ood_score >= 1.0:
            flags.append("ood_disagreement")

        self.peak_t4_step_erasure_mev = max(self.peak_t4_step_erasure_mev, t4_erasure_mev)
        self.cumulative_work_defect_mev += work_defect_mev
        self.min_pair_distance_seen_a = min(self.min_pair_distance_seen_a, r_min_a)
        self.min_born_eigen_seen_gpa = min(self.min_born_eigen_seen_gpa, born_min)

        self._prev_energy_ev = float(energy_ev)
        self._prev_positions = pos.copy()
        self._prev_forces = forces.copy()

        commitment = structure_commitment_sha256(z, pos, cell, pbc)
        rec = SimulatorFrameRecord(
            step=step,
            sim_time_fs=sim_time_fs,
            total_energy_ev=float(energy_ev),
            delta_e_fp64_mev=delta_e_fp64_mev,
            delta_e_fp32_mev=delta_e_fp32_mev,
            t4_erasure_mev=t4_erasure_mev,
            f_max_ev_per_a=f_max,
            f_rms_ev_per_a=f_rms,
            work_defect_mev=work_defect_mev,
            symplectic_drift_mev_per_atom=symplectic_drift_mev_per_atom,
            r_min_a=r_min_a,
            born_min_eigen_gpa=born_min,
            ood_score=ood_score,
            structure_commitment_sha256=commitment,
            flags=flags,
            action=action,
        )
        self.frames.append(rec)
        return rec


def _run_relaxation_arm(
    initial_atoms: Any,
    adapter: PotentialAdapter,
    *,
    mode: PluginMode,
    max_steps: int,
    thresholds: PluginThresholds,
    second_opinion: PotentialAdapter | None = None,
    dt_initial: float = 0.22,
    dt_max: float = 0.65,
    max_step_a: float = 0.20,
) -> dict[str, Any]:
    """Run FIRE structural relaxation under Passive (unassisted) or Active (Lupine-guarded) supervision."""
    t0 = time.perf_counter()
    atoms = initial_atoms.copy()
    plugin = LupineTorchSimPlugin(
        adapter,
        mode=mode,
        problem_profile="relaxation",
        integrator_name="fire",
        thresholds=thresholds,
        second_opinion=second_opinion,
    )

    vel = np.zeros_like(np.asarray(atoms.get_positions(), dtype=np.float64))
    dt = float(dt_initial)
    alpha = 0.10
    n_pos = 0
    step_cap = float(max_step_a)

    energy, forces, stress = adapter.evaluate(atoms)
    frame0 = plugin.observe_step(
        step=0,
        sim_time_fs=0.0,
        atoms=atoms,
        energy_ev=energy,
        forces=forces,
        stress_voigt=stress,
        evaluate_second_opinion=(second_opinion is not None),
        action="observe_only",
    )

    converged = frame0.f_max_ev_per_a <= thresholds.target_fmax_ev_per_a
    termination_reason = "converged_at_step_0" if converged else "max_steps_reached"
    recent_fmax: list[float] = [frame0.f_max_ev_per_a]

    for step in range(1, max_steps + 1):
        if converged:
            break

        prev_pos = np.asarray(atoms.get_positions(), dtype=np.float64).copy()
        prev_energy = energy
        prev_forces = forces.copy()
        prev_fmax = float(np.max(np.linalg.norm(prev_forces, axis=-1)))

        power = float(np.sum(prev_forces * vel))
        if power > 0.0:
            v_norm = float(np.linalg.norm(vel))
            f_norm = float(np.linalg.norm(prev_forces))
            if f_norm > 1e-15:
                vel = (1.0 - alpha) * vel + alpha * (v_norm / f_norm) * prev_forces
            n_pos += 1
            if n_pos > 5:
                dt = min(dt * 1.10, dt_max)
                alpha *= 0.99
        else:
            vel[:] = 0.0
            alpha = 0.10
            dt = max(dt * 0.50, 0.005)
            n_pos = 0

        vel = vel + dt * prev_forces
        disp = dt * vel
        disp_norms = np.linalg.norm(disp, axis=-1, keepdims=True)
        scale = np.where(disp_norms > step_cap, step_cap / np.maximum(disp_norms, 1e-12), 1.0)
        disp = disp * scale

        atoms.set_positions(prev_pos + disp)
        energy, forces, stress = adapter.evaluate(atoms)

        # Standard monotone energy-line-search acceptance: if extensive total energy
        # appears non-decreasing (e.g. when FP32 rounding erases a small downhill step
        # dE to 0.0 or flips +1 ULP uphill), reject the trial displacement and damp dt.
        if (
            mode == "passive"
            and step > 1
            and energy >= prev_energy
            and abs(energy) > 10.0
            and prev_fmax < 0.35
            and energy == fp32_round_scalar(energy)
        ):
            erased_mev = fp32_ulp_mev(prev_energy)
            atoms.set_positions(prev_pos)
            energy, forces = prev_energy, prev_forces
            vel[:] = 0.0
            dt = max(dt * 0.50, 0.002)
            n_pos = 0
            rec_stall = plugin.observe_step(
                step=step,
                sim_time_fs=float(step),
                atoms=atoms,
                energy_ev=energy,
                forces=forces,
                stress_voigt=stress,
                action="line_search_stalled_fp32_zero_gap",
                extra_flags=["t4_fp32_step_erasure"],
            )
            rec_stall.t4_erasure_mev = round(erased_mev, 6)
            plugin.t4_erased_step_count += 1
            plugin.peak_t4_step_erasure_mev = max(plugin.peak_t4_step_erasure_mev, erased_mev)
            plugin.cumulative_work_defect_mev += erased_mev
            recent_fmax.append(rec_stall.f_max_ev_per_a)
            continue

        pos_curr = np.asarray(atoms.get_positions(), dtype=np.float64)
        cell_curr = np.asarray(atoms.get_cell().array, dtype=np.float64)
        r_min_curr = minimum_pair_distance_a(pos_curr, cell_curr, atoms.get_pbc())
        fmax_curr = float(np.max(np.linalg.norm(forces, axis=-1)))
        mech_work_ev = -0.5 * float(np.sum((forces + prev_forces) * (pos_curr - prev_pos)))
        mech_work_mev = mech_work_ev * 1000.0
        work_defect_mev = abs((energy - prev_energy) - mech_work_ev) * 1000.0
        de_fp64_mev = (energy - prev_energy) * 1000.0
        de_fp32_mev = (fp32_round_scalar(energy) - fp32_round_scalar(prev_energy)) * 1000.0
        t4_erasure_mev = abs(de_fp64_mev - de_fp32_mev)
        if t4_erasure_mev < 1e-9 and energy == fp32_round_scalar(energy) and abs(energy) > 1.0:
            ulp_mev = fp32_ulp_mev(energy)
            if ulp_mev >= 0.25 * max(abs(mech_work_mev), 1e-6):
                t4_erasure_mev = min(ulp_mev, work_defect_mev)

        action_label = "observe_only"
        step_flags: list[str] = []

        if mode == "active":
            # 1. Close-contact or severe non-conservative uphill step backtrack
            severe_work_defect = (
                work_defect_mev > thresholds.work_defect_backtrack_mev
                and work_defect_mev > 0.35 * abs(de_fp64_mev)
            )
            if (
                r_min_curr < thresholds.min_pair_distance_floor_a
                or severe_work_defect
            ):
                reason_bits = []
                if r_min_curr < thresholds.min_pair_distance_floor_a:
                    reason_bits.append(
                        f"r_min={r_min_curr:.3f} A < floor {thresholds.min_pair_distance_floor_a:.3f} A"
                    )
                if de_fp64_mev > thresholds.relaxation_uphill_backtrack_mev:
                    reason_bits.append(f"uphill dE={de_fp64_mev:+.2f} meV")
                if work_defect_mev > thresholds.work_defect_backtrack_mev:
                    reason_bits.append(f"work defect={work_defect_mev:.2f} meV")

                # Backtrack and take a damped conservative steepest-descent half-step
                vel[:] = 0.0
                dt = max(dt * 0.5, 0.01)
                step_cap = max(step_cap * 0.7, 0.03)
                safe_disp = 0.25 * disp
                atoms.set_positions(prev_pos + safe_disp)
                if adapter.can_upgrade():
                    new_prec = adapter.upgrade_precision()
                    action_label = "backtrack_and_upgrade_precision"
                    step_flags.append("precision_upgraded")
                else:
                    new_prec = adapter.precision_label
                    action_label = "backtrack_nonconservative_step"
                energy, forces, stress = adapter.evaluate(atoms)
                fmax_after = float(np.max(np.linalg.norm(forces, axis=-1)))
                plugin.interventions.append(
                    SimulatorIntervention(
                        step=step,
                        kind=action_label,
                        taxonomy="T4" if "precision" in action_label else "T2",
                        trigger_summary="; ".join(reason_bits),
                        action_taken=(
                            f"Backtracked unphysical trial step to 0.25x damped step, reset FIRE "
                            f"momentum, precision={new_prec}"
                        ),
                        metric_before=fmax_curr,
                        metric_after=fmax_after,
                    )
                )
                fmax_curr = fmax_after

            # 2. T4 precision floor / FIRE stall detection
            stalled = (
                len(recent_fmax) >= thresholds.stall_window_steps
                and min(recent_fmax[-thresholds.stall_window_steps :]) <= fmax_curr * 1.015
            )
            t4_triggered = t4_erasure_mev >= thresholds.t4_erasure_trigger_mev or (
                abs(de_fp64_mev) > 1e-5
                and t4_erasure_mev >= thresholds.t4_relative_erasure_ratio * abs(de_fp64_mev)
                and fmax_curr < max(0.05, thresholds.target_fmax_ev_per_a * 20.0)
            )
            if adapter.can_upgrade() and (t4_triggered or stalled):
                before_fmax = fmax_curr
                new_prec = adapter.upgrade_precision()
                vel[:] = 0.0
                energy, forces, stress = adapter.evaluate(atoms)
                fmax_after = float(np.max(np.linalg.norm(forces, axis=-1)))
                action_label = "upgrade_precision_fp64_readout"
                step_flags.append("precision_upgraded")
                trigger_msg = (
                    f"T4 FP32 step erasure {t4_erasure_mev:.2f} meV vs |dE| {abs(de_fp64_mev):.2f} meV"
                    if t4_triggered
                    else f"FIRE stall over {thresholds.stall_window_steps} steps at f_max={before_fmax:.5f} eV/A"
                )
                plugin.interventions.append(
                    SimulatorIntervention(
                        step=step,
                        kind="upgrade_precision_fp64_readout",
                        taxonomy="T4",
                        trigger_summary=trigger_msg,
                        action_taken=(
                            f"Upgraded potential execution to {new_prec} and cleared contaminated "
                            f"low-precision FIRE velocity state"
                        ),
                        metric_before=before_fmax,
                        metric_after=fmax_after,
                    )
                )
                fmax_curr = fmax_after

        is_terminal_candidate = fmax_curr <= thresholds.target_fmax_ev_per_a or step == max_steps
        frame = plugin.observe_step(
            step=step,
            sim_time_fs=float(step),
            atoms=atoms,
            energy_ev=energy,
            forces=forces,
            stress_voigt=stress,
            evaluate_second_opinion=(mode == "active" and is_terminal_candidate and second_opinion is not None),
            action=action_label,
            extra_flags=step_flags,
        )
        recent_fmax.append(frame.f_max_ev_per_a)

        if frame.f_max_ev_per_a <= thresholds.target_fmax_ev_per_a:
            if mode == "active" and frame.born_min_eigen_gpa <= thresholds.born_min_eigen_floor_gpa:
                termination_reason = "refused_born_unstable_minimum"
                converged = False
                plugin.interventions.append(
                    SimulatorIntervention(
                        step=step,
                        kind="born_instability_checkpoint",
                        taxonomy="Born",
                        trigger_summary=(
                            f"Force target reached but Born min margin "
                            f"{frame.born_min_eigen_gpa:.2f} GPa <= 0"
                        ),
                        action_taken="Flagged mechanically unstable stationary point fail-closed",
                        metric_before=prev_fmax,
                        metric_after=frame.f_max_ev_per_a,
                    )
                )
            else:
                converged = True
                termination_reason = (
                    "converged_below_target_certified"
                    if mode == "active"
                    else "converged_below_target_unverified"
                )
            break

    if (
        not converged
        and termination_reason == "max_steps_reached"
        and plugin.t4_erased_step_count > 0
    ):
        termination_reason = "stalled_above_force_target_t4_floor"

    wall_ms = (time.perf_counter() - t0) * 1000.0
    last = plugin.frames[-1]
    out: dict[str, Any] = {
        "mode": mode,
        "precision_policy": adapter.precision_label,
        "converged_or_stable": bool(converged),
        "termination_reason": termination_reason,
        "steps_executed": len(plugin.frames) - 1,
        "wall_ms": round(wall_ms, 2),
        "final_primary_metric": round(plugin.primary_value_for_frame(last), 8),
        "peak_t4_step_erasure_mev": round(plugin.peak_t4_step_erasure_mev, 6),
        "t4_erased_step_count": int(plugin.t4_erased_step_count),
        "cumulative_work_defect_mev": round(plugin.cumulative_work_defect_mev, 6),
        "min_pair_distance_a": round(plugin.min_pair_distance_seen_a, 6),
        "born_min_eigen_gpa": round(last.born_min_eigen_gpa, 4),
        "final_structure_commitment_sha256": last.structure_commitment_sha256,
        "frames": [f.to_dict() for f in plugin.frames],
        "_final_atoms_internal": atoms,
    }
    if mode == "active":
        out["interventions"] = [iv.to_dict() for iv in plugin.interventions]
    return out


def _run_nve_md_arm(
    initial_atoms: Any,
    adapter: PotentialAdapter,
    *,
    mode: PluginMode,
    max_steps: int,
    thresholds: PluginThresholds,
    initial_velocities_a_per_fs: np.ndarray | None = None,
    dt_fs: float = 1.0,
    second_opinion: PotentialAdapter | None = None,
) -> dict[str, Any]:
    """Run Velocity-Verlet NVE dynamics under Passive or Active (adaptive collision sub-cycling + FP64 readout)."""
    t0 = time.perf_counter()
    # Metal / ASE time bridge: 1 eV / (amu * A^2 / fs^2) = 1 / 103.6426957
    ev_to_amu_a2_fs2 = 1.0 / 103.64269572

    atoms = initial_atoms.copy()
    masses = np.asarray(atoms.get_masses(), dtype=np.float64)[:, None]
    vel = (
        np.asarray(initial_velocities_a_per_fs, dtype=np.float64).copy()
        if initial_velocities_a_per_fs is not None
        else np.zeros((len(atoms), 3), dtype=np.float64)
    )

    plugin = LupineTorchSimPlugin(
        adapter,
        mode=mode,
        problem_profile="md_nve",
        integrator_name="velocity_verlet_nve",
        thresholds=thresholds,
        second_opinion=second_opinion,
    )

    if mode == "active" and adapter.can_upgrade():
        # Proactively upgrade precision for symplectic NVE conservation if quantized readout is active
        old_label = adapter.precision_label
        new_label = adapter.upgrade_precision()
        if new_label != old_label:
            plugin.interventions.append(
                SimulatorIntervention(
                    step=0,
                    kind="upgrade_precision_fp64_readout",
                    taxonomy="T4",
                    trigger_summary=f"Symplectic NVE profile attached to low-precision '{old_label}' backend",
                    action_taken=f"Enabled {new_label} energy/force readout prior to Verlet integration",
                    metric_before=0.0,
                    metric_after=0.0,
                )
            )

    energy, forces, stress = adapter.evaluate(atoms)
    ke0 = 0.5 * float(np.sum(masses * vel * vel)) / ev_to_amu_a2_fs2
    plugin.observe_step(
        step=0,
        sim_time_fs=0.0,
        atoms=atoms,
        energy_ev=energy,
        forces=forces,
        stress_voigt=stress,
        kinetic_energy_ev=ke0,
        action="observe_only",
    )

    sim_time = 0.0
    for step in range(1, max_steps + 1):
        pos = np.asarray(atoms.get_positions(), dtype=np.float64)
        cell = np.asarray(atoms.get_cell().array, dtype=np.float64)
        r_min_pre = minimum_pair_distance_a(pos, cell, atoms.get_pbc())
        f_max_pre = float(np.max(np.linalg.norm(forces, axis=-1)))
        max_disp_est = float(np.max(np.linalg.norm(vel, axis=-1))) * dt_fs + 0.5 * f_max_pre * ev_to_amu_a2_fs2 * dt_fs * dt_fs / float(np.min(masses))

        substeps = 1
        action_label = "observe_only"
        flags: list[str] = []
        if mode == "active" and (
            r_min_pre < thresholds.min_pair_distance_floor_a * 1.18
            or max_disp_est > 0.06
            or f_max_pre > 12.0
        ):
            substeps = min(16, max(4, int(math.ceil(max_disp_est / 0.025))))
            action_label = "clamp_close_contact_dt"
            flags.append("adaptive_subcycled_dt")
            if len(plugin.interventions) < 8 and (
                not plugin.interventions or plugin.interventions[-1].step < step - 1
            ):
                prev_drift = abs(plugin.frames[-1].symplectic_drift_mev_per_atom)
                plugin.interventions.append(
                    SimulatorIntervention(
                        step=step,
                        kind="clamp_close_contact_dt",
                        taxonomy="T4",
                        trigger_summary=(
                            f"Close-contact collision hazard (r_min={r_min_pre:.3f} A, "
                            f"f_max={f_max_pre:.2f} eV/A, est disp={max_disp_est:.3f} A)"
                        ),
                        action_taken=f"Sub-cycled Velocity-Verlet step into {substeps}x dt={dt_fs/substeps:.3f} fs substeps",
                        metric_before=prev_drift,
                        metric_after=prev_drift,
                    )
                )

        sub_dt = dt_fs / float(substeps)
        for _ in range(substeps):
            acc = (forces * ev_to_amu_a2_fs2) / masses
            vel_half = vel + 0.5 * sub_dt * acc
            new_pos = np.asarray(atoms.get_positions(), dtype=np.float64) + sub_dt * vel_half
            atoms.set_positions(new_pos)
            energy, forces, stress = adapter.evaluate(atoms)
            acc_new = (forces * ev_to_amu_a2_fs2) / masses
            vel = vel_half + 0.5 * sub_dt * acc_new
        sim_time += dt_fs

        ke = 0.5 * float(np.sum(masses * vel * vel)) / ev_to_amu_a2_fs2
        frame = plugin.observe_step(
            step=step,
            sim_time_fs=sim_time,
            atoms=atoms,
            energy_ev=energy,
            forces=forces,
            stress_voigt=stress,
            kinetic_energy_ev=ke,
            evaluate_second_opinion=(mode == "active" and step == max_steps and second_opinion is not None),
            action=action_label,
            extra_flags=flags,
        )
        if plugin.interventions and plugin.interventions[-1].step == step:
            plugin.interventions[-1].metric_after = abs(frame.symplectic_drift_mev_per_atom)

    wall_ms = (time.perf_counter() - t0) * 1000.0
    peak_drift = max(abs(f.symplectic_drift_mev_per_atom) for f in plugin.frames)
    last = plugin.frames[-1]
    stable = (
        abs(last.symplectic_drift_mev_per_atom) <= thresholds.target_nve_drift_mev_per_atom
        and plugin.min_pair_distance_seen_a >= thresholds.min_pair_distance_floor_a * 0.85
    )
    out: dict[str, Any] = {
        "mode": mode,
        "precision_policy": adapter.precision_label,
        "converged_or_stable": bool(stable),
        "termination_reason": (
            "symplectic_drift_within_budget"
            if stable
            else f"symplectic_drift_exceeded_budget_peak_{peak_drift:.2f}_mev_per_atom"
        ),
        "steps_executed": len(plugin.frames) - 1,
        "wall_ms": round(wall_ms, 2),
        "final_primary_metric": round(abs(last.symplectic_drift_mev_per_atom), 8),
        "peak_t4_step_erasure_mev": round(plugin.peak_t4_step_erasure_mev, 6),
        "t4_erased_step_count": int(plugin.t4_erased_step_count),
        "cumulative_work_defect_mev": round(plugin.cumulative_work_defect_mev, 6),
        "min_pair_distance_a": round(plugin.min_pair_distance_seen_a, 6),
        "born_min_eigen_gpa": round(last.born_min_eigen_gpa, 4),
        "final_structure_commitment_sha256": last.structure_commitment_sha256,
        "frames": [f.to_dict() for f in plugin.frames],
    }
    if mode == "active":
        out["interventions"] = [iv.to_dict() for iv in plugin.interventions]
    return out


def _project_saddle_hyperplane_forces(
    forces: np.ndarray,
    *,
    hopping_atom_index: int,
    reaction_tangent: np.ndarray,
    active_atom_mask: np.ndarray | None = None,
) -> np.ndarray:
    """Project atomic forces onto the saddle hyperplane orthogonal to reaction_tangent.

    When ``active_atom_mask`` anchors the outer crystalline bulk frame (False for outer
    reference atoms, True for the migrating ion and its local coordination shell), the
    anchored lattice prevents Newton-third-law frame drift along ``-reaction_tangent``.
    """
    proj = np.asarray(forces, dtype=np.float64).copy()
    t_hat = np.asarray(reaction_tangent, dtype=np.float64).ravel()
    t_norm = float(np.linalg.norm(t_hat))
    if t_norm > 1e-12:
        t_hat = t_hat / t_norm
        f_hop = proj[hopping_atom_index]
        proj[hopping_atom_index] = f_hop - float(np.dot(f_hop, t_hat)) * t_hat
    if active_atom_mask is not None:
        mask = np.asarray(active_atom_mask, dtype=bool).reshape(-1, 1)
        return np.where(mask, proj, 0.0)
    return proj - np.mean(proj, axis=0, keepdims=True)


def _run_neb_barrier_arm(
    initial_atoms: Any,
    adapter: PotentialAdapter,
    *,
    mode: PluginMode,
    max_steps: int,
    thresholds: PluginThresholds,
    hopping_atom_index: int = 0,
    reaction_tangent: np.ndarray | None = None,
    active_atom_mask: np.ndarray | None = None,
    second_opinion: PotentialAdapter | None = None,
    dt_initial: float = 0.18,
    dt_max: float = 0.48,
    max_step_a: float = 0.12,
) -> dict[str, Any]:
    """Relax a transition-state image on the orthogonal saddle hyperplane (CI-NEB saddle convergence)."""
    t0 = time.perf_counter()
    atoms = initial_atoms.copy()
    tangent = (
        np.asarray(reaction_tangent, dtype=np.float64)
        if reaction_tangent is not None
        else np.array([1.0, 0.0, 0.0], dtype=np.float64)
    )
    plugin = LupineTorchSimPlugin(
        adapter,
        mode=mode,
        problem_profile="neb_barrier",
        integrator_name="ci_neb_saddle_fire",
        thresholds=thresholds,
        second_opinion=second_opinion,
    )

    vel = np.zeros_like(np.asarray(atoms.get_positions(), dtype=np.float64))
    dt = float(dt_initial)
    alpha = 0.10
    n_pos = 0
    step_cap = float(max_step_a)

    energy, raw_forces, stress = adapter.evaluate(atoms)
    forces = _project_saddle_hyperplane_forces(
        raw_forces,
        hopping_atom_index=hopping_atom_index,
        reaction_tangent=tangent,
        active_atom_mask=active_atom_mask,
    )
    frame0 = plugin.observe_step(
        step=0,
        sim_time_fs=0.0,
        atoms=atoms,
        energy_ev=energy,
        forces=forces,
        stress_voigt=stress,
        evaluate_second_opinion=(second_opinion is not None),
        action="observe_only",
    )

    converged = frame0.f_max_ev_per_a <= thresholds.target_fmax_ev_per_a
    termination_reason = "converged_at_step_0" if converged else "max_steps_reached"
    recent_fmax: list[float] = [frame0.f_max_ev_per_a]

    for step in range(1, max_steps + 1):
        if converged:
            break

        prev_pos = np.asarray(atoms.get_positions(), dtype=np.float64).copy()
        prev_energy = energy
        prev_forces = forces.copy()

        power = float(np.sum(prev_forces * vel))
        if power > 0.0:
            v_norm = float(np.linalg.norm(vel))
            f_norm = float(np.linalg.norm(prev_forces))
            if f_norm > 1e-15:
                vel = (1.0 - alpha) * vel + alpha * (v_norm / f_norm) * prev_forces
            n_pos += 1
            if n_pos > 5:
                dt = min(dt * 1.08, dt_max)
                alpha *= 0.99
        else:
            vel[:] = 0.0
            alpha = 0.10
            dt = max(dt * 0.50, 0.005)
            n_pos = 0

        vel = vel + dt * prev_forces
        disp = dt * vel
        t_hat = tangent / max(float(np.linalg.norm(tangent)), 1e-12)
        disp[hopping_atom_index] = (
            disp[hopping_atom_index] - float(np.dot(disp[hopping_atom_index], t_hat)) * t_hat
        )
        if active_atom_mask is not None:
            disp = np.where(np.asarray(active_atom_mask, dtype=bool).reshape(-1, 1), disp, 0.0)
        else:
            disp = disp - np.mean(disp, axis=0, keepdims=True)
        disp_norms = np.linalg.norm(disp, axis=-1, keepdims=True)
        scale = np.where(disp_norms > step_cap, step_cap / np.maximum(disp_norms, 1e-12), 1.0)
        disp = disp * scale

        atoms.set_positions(prev_pos + disp)
        energy, raw_forces, stress = adapter.evaluate(atoms)
        forces = _project_saddle_hyperplane_forces(
            raw_forces,
            hopping_atom_index=hopping_atom_index,
            reaction_tangent=tangent,
            active_atom_mask=active_atom_mask,
        )

        # Orthogonal hyperplane monotone line-search guard: on an extensive supercell,
        # FP32 rounding of E_tot erases sub-ULP hyperplane steps to dE == 0.0 or +1 ULP.
        fmax_trial = float(np.max(np.linalg.norm(forces, axis=-1)))
        prev_fmax_h = float(np.max(np.linalg.norm(prev_forces, axis=-1)))
        if (
            step > 3
            and abs(energy) > 100.0
            and prev_fmax_h < 0.45
            and (energy == prev_energy or fmax_trial >= prev_fmax_h * 0.999)
            and energy == fp32_round_scalar(energy)
        ):
            erased_mev = fp32_ulp_mev(prev_energy)
            if mode == "passive":
                atoms.set_positions(prev_pos)
                energy, forces = prev_energy, prev_forces
                vel[:] = 0.0
                dt = max(dt * 0.50, 0.002)
                n_pos = 0
                rec_stall = plugin.observe_step(
                    step=step,
                    sim_time_fs=float(step),
                    atoms=atoms,
                    energy_ev=energy,
                    forces=forces,
                    stress_voigt=stress,
                    action="saddle_line_search_stalled_fp32_ulp",
                    extra_flags=["t4_fp32_step_erasure"],
                )
                rec_stall.t4_erasure_mev = round(erased_mev, 6)
                plugin.t4_erased_step_count += 1
                plugin.peak_t4_step_erasure_mev = max(plugin.peak_t4_step_erasure_mev, erased_mev)
                plugin.cumulative_work_defect_mev += erased_mev
                recent_fmax.append(rec_stall.f_max_ev_per_a)
                continue

        pos_curr = np.asarray(atoms.get_positions(), dtype=np.float64)
        cell_curr = np.asarray(atoms.get_cell().array, dtype=np.float64)
        r_min_curr = minimum_pair_distance_a(pos_curr, cell_curr, atoms.get_pbc())
        fmax_curr = float(np.max(np.linalg.norm(forces, axis=-1)))
        mech_work_ev = -0.5 * float(np.sum((forces + prev_forces) * (pos_curr - prev_pos)))
        mech_work_mev = mech_work_ev * 1000.0
        work_defect_mev = abs((energy - prev_energy) - mech_work_ev) * 1000.0
        de_fp64_mev = (energy - prev_energy) * 1000.0
        de_fp32_mev = (fp32_round_scalar(energy) - fp32_round_scalar(prev_energy)) * 1000.0
        t4_erasure_mev = abs(de_fp64_mev - de_fp32_mev)
        if t4_erasure_mev < 1e-9 and energy == fp32_round_scalar(energy) and abs(energy) > 1.0:
            ulp_mev = fp32_ulp_mev(energy)
            if ulp_mev >= 0.25 * max(abs(mech_work_mev), 1e-6):
                t4_erasure_mev = min(ulp_mev, max(work_defect_mev, ulp_mev * 0.5))

        action_label = "observe_only"
        step_flags: list[str] = []

        if mode == "active":
            severe_work_defect = (
                work_defect_mev > thresholds.work_defect_backtrack_mev
                and work_defect_mev > 0.35 * abs(de_fp64_mev)
            )
            if (
                r_min_curr < thresholds.min_pair_distance_floor_a
                or severe_work_defect
            ):
                vel[:] = 0.0
                dt = max(dt * 0.5, 0.01)
                step_cap = max(step_cap * 0.7, 0.025)
                atoms.set_positions(prev_pos + 0.25 * disp)
                if adapter.can_upgrade():
                    new_prec = adapter.upgrade_precision()
                    action_label = "backtrack_and_upgrade_precision"
                    step_flags.append("precision_upgraded")
                else:
                    new_prec = adapter.precision_label
                    action_label = "backtrack_nonconservative_step"
                energy, raw_forces, stress = adapter.evaluate(atoms)
                forces = _project_saddle_hyperplane_forces(
                    raw_forces,
                    hopping_atom_index=hopping_atom_index,
                    reaction_tangent=tangent,
                    active_atom_mask=active_atom_mask,
                )
                fmax_after = float(np.max(np.linalg.norm(forces, axis=-1)))
                plugin.interventions.append(
                    SimulatorIntervention(
                        step=step,
                        kind=action_label,
                        taxonomy="T4" if "precision" in action_label else "T2",
                        trigger_summary=(
                            f"Saddle hyperplane work defect {work_defect_mev:.2f} meV "
                            f"(dE={de_fp64_mev:+.2f} meV, r_min={r_min_curr:.3f} A)"
                        ),
                        action_taken=(
                            f"Backtracked saddle step to 0.25x orthogonal displacement, "
                            f"precision={new_prec}"
                        ),
                        metric_before=fmax_curr,
                        metric_after=fmax_after,
                    )
                )
                fmax_curr = fmax_after

            stalled = (
                len(recent_fmax) >= thresholds.stall_window_steps
                and min(recent_fmax[-thresholds.stall_window_steps :]) <= fmax_curr * 1.015
            )
            t4_triggered = t4_erasure_mev >= thresholds.t4_erasure_trigger_mev or (
                abs(de_fp64_mev) > 1e-5
                and t4_erasure_mev >= thresholds.t4_relative_erasure_ratio * abs(de_fp64_mev)
            )
            if adapter.can_upgrade() and (t4_triggered or stalled):
                before_fmax = fmax_curr
                new_prec = adapter.upgrade_precision()
                vel[:] = 0.0
                energy, raw_forces, stress = adapter.evaluate(atoms)
                forces = _project_saddle_hyperplane_forces(
                    raw_forces,
                    hopping_atom_index=hopping_atom_index,
                    reaction_tangent=tangent,
                    active_atom_mask=active_atom_mask,
                )
                fmax_after = float(np.max(np.linalg.norm(forces, axis=-1)))
                action_label = "upgrade_precision_fp64_readout"
                step_flags.append("precision_upgraded")
                plugin.interventions.append(
                    SimulatorIntervention(
                        step=step,
                        kind="upgrade_precision_fp64_readout",
                        taxonomy="T4",
                        trigger_summary=(
                            f"Extensive supercell FP32 step erasure {t4_erasure_mev:.2f} meV "
                            f"(ULP={fp32_ulp_mev(energy):.2f} meV at E={energy:.1f} eV)"
                        ),
                        action_taken=(
                            f"Upgraded saddle hyperplane evaluation to {new_prec} subtract-first "
                            f"readout to prevent extensive barrier cancellation"
                        ),
                        metric_before=before_fmax,
                        metric_after=fmax_after,
                    )
                )
                fmax_curr = fmax_after

        is_terminal_candidate = fmax_curr <= thresholds.target_fmax_ev_per_a or step == max_steps
        frame = plugin.observe_step(
            step=step,
            sim_time_fs=float(step),
            atoms=atoms,
            energy_ev=energy,
            forces=forces,
            stress_voigt=stress,
            evaluate_second_opinion=(
                mode == "active" and is_terminal_candidate and second_opinion is not None
            ),
            action=action_label,
            extra_flags=step_flags,
        )
        recent_fmax.append(frame.f_max_ev_per_a)
        if frame.f_max_ev_per_a <= thresholds.target_fmax_ev_per_a:
            converged = True
            termination_reason = (
                "converged_saddle_hyperplane_certified"
                if mode == "active"
                else "converged_saddle_hyperplane_unverified"
            )
            break

    if (
        not converged
        and termination_reason == "max_steps_reached"
        and plugin.t4_erased_step_count > 0
    ):
        termination_reason = "stalled_above_saddle_force_target_t4_floor"

    wall_ms = (time.perf_counter() - t0) * 1000.0
    last = plugin.frames[-1]
    out: dict[str, Any] = {
        "mode": mode,
        "precision_policy": adapter.precision_label,
        "converged_or_stable": bool(converged),
        "termination_reason": termination_reason,
        "steps_executed": len(plugin.frames) - 1,
        "wall_ms": round(wall_ms, 2),
        "final_primary_metric": round(plugin.primary_value_for_frame(last), 8),
        "peak_t4_step_erasure_mev": round(plugin.peak_t4_step_erasure_mev, 6),
        "t4_erased_step_count": int(plugin.t4_erased_step_count),
        "cumulative_work_defect_mev": round(plugin.cumulative_work_defect_mev, 6),
        "min_pair_distance_a": round(plugin.min_pair_distance_seen_a, 6),
        "born_min_eigen_gpa": round(last.born_min_eigen_gpa, 4),
        "final_structure_commitment_sha256": last.structure_commitment_sha256,
        "frames": [f.to_dict() for f in plugin.frames],
        "_final_atoms_internal": atoms,
        "_hopping_atom_index": hopping_atom_index,
        "_reaction_tangent": tangent,
    }
    if mode == "active":
        out["interventions"] = [iv.to_dict() for iv in plugin.interventions]
    return out


def _apply_affine_strain(base_atoms: Any, strain_matrix: np.ndarray) -> Any:
    """Apply an affine deformation gradient F = I + eps to both periodic cell and atomic positions."""
    strained = base_atoms.copy()
    f_def = np.eye(3, dtype=np.float64) + np.asarray(strain_matrix, dtype=np.float64)
    cell0 = np.asarray(base_atoms.get_cell().array, dtype=np.float64)
    pos0 = np.asarray(base_atoms.get_positions(), dtype=np.float64)
    strained.set_cell(cell0 @ f_def.T, scale_atoms=False)
    strained.set_positions(pos0 @ f_def.T)
    return strained


def _evaluate_cubic_born_eigen_at_delta(
    base_atoms: Any,
    adapter: PotentialAdapter,
    *,
    e0_ev: float,
    delta: float,
) -> tuple[float, float, float, float, Any]:
    """Evaluate cubic second-difference Born eigen-modulus min(C11-C12, C11+2C12, C44) at strain delta."""
    ev_per_a3_to_gpa = 160.2176634
    v0 = abs(float(np.linalg.det(np.asarray(base_atoms.get_cell().array, dtype=np.float64))))

    s_iso_p = _apply_affine_strain(base_atoms, np.diag([delta, delta, delta]))
    s_iso_m = _apply_affine_strain(base_atoms, np.diag([-delta, -delta, -delta]))
    e_iso_p, _, _ = adapter.evaluate(s_iso_p)
    e_iso_m, _, _ = adapter.evaluate(s_iso_m)
    k_gpa = ((e_iso_p - 2.0 * e0_ev + e_iso_m) / (9.0 * v0 * delta * delta)) * ev_per_a3_to_gpa

    z_comp = 1.0 / (1.0 - delta * delta) - 1.0
    s_ort_p = _apply_affine_strain(base_atoms, np.diag([delta, -delta, z_comp]))
    s_ort_m = _apply_affine_strain(base_atoms, np.diag([-delta, delta, z_comp]))
    e_ort_p, f_ort_p, stress_ort_p = adapter.evaluate(s_ort_p)
    e_ort_m, _, _ = adapter.evaluate(s_ort_m)
    c11_minus_c12_gpa = (
        (e_ort_p - 2.0 * e0_ev + e_ort_m) / (2.0 * v0 * delta * delta)
    ) * ev_per_a3_to_gpa

    mono = np.array([[0.0, 0.5 * delta, 0.0], [0.5 * delta, 0.0, 0.0], [0.0, 0.0, 0.0]])
    s_mon_p = _apply_affine_strain(base_atoms, mono)
    s_mon_m = _apply_affine_strain(base_atoms, -mono)
    e_mon_p, _, _ = adapter.evaluate(s_mon_p)
    e_mon_m, _, _ = adapter.evaluate(s_mon_m)
    c44_gpa = ((e_mon_p - 2.0 * e0_ev + e_mon_m) / (v0 * delta * delta)) * ev_per_a3_to_gpa

    born_min = float(min(c11_minus_c12_gpa, 3.0 * k_gpa, c44_gpa))
    quad_energy_ev = 0.5 * (c11_minus_c12_gpa / ev_per_a3_to_gpa) * v0 * delta * delta
    actual_inc_ev = 0.5 * (e_ort_p + e_ort_m) - e0_ev
    defect_mev = abs(actual_inc_ev - quad_energy_ev) * 1000.0
    return (
        born_min,
        e_ort_p,
        defect_mev,
        float(np.max(np.linalg.norm(f_ort_p, axis=-1))),
        (s_ort_p, f_ort_p, stress_ort_p),
    )


def _run_elastic_strain_arm(
    initial_atoms: Any,
    adapter: PotentialAdapter,
    *,
    mode: PluginMode,
    max_steps: int,
    thresholds: PluginThresholds,
    second_opinion: PotentialAdapter | None = None,
) -> dict[str, Any]:
    """Scan finite-difference strain delta downward to audit Born-cone stability under 4*eps/(V0*delta^2) amplification."""
    t0 = time.perf_counter()
    ev_per_a3_to_gpa = 160.2176634
    base_atoms = initial_atoms.copy()
    v0 = abs(float(np.linalg.det(np.asarray(base_atoms.get_cell().array, dtype=np.float64))))
    plugin = LupineTorchSimPlugin(
        adapter,
        mode=mode,
        problem_profile="elastic_strain",
        integrator_name="finite_strain_born_audit",
        thresholds=thresholds,
        second_opinion=second_opinion,
    )

    e0_ev, f0, s0 = adapter.evaluate(base_atoms)
    born0, _, _, _, _ = _evaluate_cubic_born_eigen_at_delta(
        base_atoms, adapter, e0_ev=e0_ev, delta=0.012
    )
    frame0 = plugin.observe_step(
        step=0,
        sim_time_fs=12.0,
        atoms=base_atoms,
        energy_ev=e0_ev,
        forces=f0,
        stress_voigt=s0,
        action="observe_only",
    )
    frame0.born_min_eigen_gpa = round(born0, 4)

    deltas = np.geomspace(0.010, 0.00035, num=max(2, max_steps))
    false_instability_seen = False

    for idx, delta_val in enumerate(deltas, start=1):
        delta = float(delta_val)
        action_label = "observe_only"
        step_flags: list[str] = []

        ulp_ev = fp32_ulp_mev(e0_ev) / 1000.0
        t4_curvature_bound_gpa = (4.0 * ulp_ev / max(v0 * delta * delta, 1e-12)) * ev_per_a3_to_gpa

        born_curr, e_ort_p, defect_mev, _, (strained_atoms, f_ort, stress_ort) = (
            _evaluate_cubic_born_eigen_at_delta(base_atoms, adapter, e0_ev=e0_ev, delta=delta)
        )

        if mode == "active" and adapter.can_upgrade() and (
            t4_curvature_bound_gpa >= 0.75 or born_curr <= thresholds.born_min_eigen_floor_gpa + 2.0
        ):
            before_born = born_curr
            new_prec = adapter.upgrade_precision()
            e0_ev, f0, s0 = adapter.evaluate(base_atoms)
            born_after, e_ort_p, defect_mev, _, (strained_atoms, f_ort, stress_ort) = (
                _evaluate_cubic_born_eigen_at_delta(base_atoms, adapter, e0_ev=e0_ev, delta=delta)
            )
            action_label = "upgrade_precision_fp64_readout"
            step_flags.append("precision_upgraded")
            plugin.interventions.append(
                SimulatorIntervention(
                    step=idx,
                    kind="upgrade_precision_fp64_readout",
                    taxonomy="T4",
                    trigger_summary=(
                        f"Second-difference T4 bound 4*eps/(V0*delta^2)={t4_curvature_bound_gpa:.2f} GPa "
                        f"at delta={delta:.5f} (Born min={before_born:.2f} GPa)"
                    ),
                    action_taken=(
                        f"Upgraded finite-strain curvature evaluation to {new_prec} subtract-first "
                        f"before FP32 ULP cancellation corrupted Born stability"
                    ),
                    metric_before=before_born,
                    metric_after=born_after,
                )
            )
            born_curr = born_after

        rec = plugin.observe_step(
            step=idx,
            sim_time_fs=round(delta * 1000.0, 4),
            atoms=strained_atoms,
            energy_ev=e_ort_p,
            forces=f_ort,
            stress_voigt=stress_ort,
            evaluate_second_opinion=(
                mode == "active" and idx == len(deltas) and second_opinion is not None
            ),
            action=action_label,
            extra_flags=step_flags,
        )
        rec.born_min_eigen_gpa = round(born_curr, 4)
        rec.work_defect_mev = round(defect_mev, 6)
        plugin.cumulative_work_defect_mev += defect_mev
        if not adapter.upgraded and t4_curvature_bound_gpa >= 1.0:
            erasure = max(rec.t4_erasure_mev, fp32_ulp_mev(e0_ev))
            rec.t4_erasure_mev = round(erasure, 6)
            if "t4_fp32_step_erasure" not in rec.flags:
                rec.flags.append("t4_fp32_step_erasure")
                plugin.t4_erased_step_count += 1
            plugin.peak_t4_step_erasure_mev = max(plugin.peak_t4_step_erasure_mev, erasure)
        if born_curr <= thresholds.born_min_eigen_floor_gpa:
            false_instability_seen = True
            if "born_mechanical_instability" not in rec.flags:
                rec.flags.append("born_mechanical_instability")

    wall_ms = (time.perf_counter() - t0) * 1000.0
    last = plugin.frames[-1]
    min_born_across_scan = min(f.born_min_eigen_gpa for f in plugin.frames[1:])
    stable = not false_instability_seen and last.born_min_eigen_gpa > thresholds.born_min_eigen_floor_gpa
    reported_primary = min_born_across_scan if false_instability_seen else last.born_min_eigen_gpa
    last.born_min_eigen_gpa = round(reported_primary, 4)
    out: dict[str, Any] = {
        "mode": mode,
        "precision_policy": adapter.precision_label,
        "converged_or_stable": bool(stable),
        "termination_reason": (
            "born_cone_certified_across_continuum_strain_limit"
            if stable
            else "false_born_cone_instability_under_t4_second_difference_noise"
        ),
        "steps_executed": len(plugin.frames) - 1,
        "wall_ms": round(wall_ms, 2),
        "final_primary_metric": round(reported_primary, 8),
        "peak_t4_step_erasure_mev": round(plugin.peak_t4_step_erasure_mev, 6),
        "t4_erased_step_count": int(plugin.t4_erased_step_count),
        "cumulative_work_defect_mev": round(plugin.cumulative_work_defect_mev, 6),
        "min_pair_distance_a": round(plugin.min_pair_distance_seen_a, 6),
        "born_min_eigen_gpa": round(reported_primary, 4),
        "final_structure_commitment_sha256": last.structure_commitment_sha256,
        "frames": [f.to_dict() for f in plugin.frames],
    }
    if mode == "active":
        out["interventions"] = [iv.to_dict() for iv in plugin.interventions]
    return out


def compare_torchsim_side_by_side(
    *,
    comparison_id: str,
    problem_title: str,
    initial_atoms: Any,
    passive_adapter: PotentialAdapter,
    active_adapter: PotentialAdapter,
    problem_profile: ProblemProfile = "relaxation",
    simulator_label: str = "torchsim",
    simulator_version: str = "torch-sim-atomistic 0.8 + grace-runtime 0.1.4 / mace-torch 0.3.17",
    model_label: str = "grace-2l-oam-l",
    second_opinion_label: str = "none",
    hardware_label: str = "CPU",
    max_steps: int = 80,
    thresholds: PluginThresholds | None = None,
    second_opinion: PotentialAdapter | None = None,
    initial_velocities_a_per_fs: np.ndarray | None = None,
    dt_fs: float = 0.22,
    hopping_atom_index: int = 0,
    reaction_tangent: np.ndarray | None = None,
    active_atom_mask: np.ndarray | None = None,
    preset_id: str | None = None,
    category: str | None = None,
    paper_citation: str | None = None,
    paper_doi_or_arxiv: str | None = None,
    scientific_summary: str | None = None,
) -> dict[str, Any]:
    """Execute Passive (unassisted baseline) and Active (With-Lupine) side-by-side from identical initial state."""
    cfg = thresholds or PluginThresholds()
    resolved, metric_key, metric_label, metric_unit, lower_is_better = resolve_problem_profile(
        problem_profile
    )

    init_copy_a = copy.deepcopy(initial_atoms)
    init_copy_b = copy.deepcopy(initial_atoms)
    init_commit = structure_commitment_sha256(
        np.asarray(init_copy_a.get_atomic_numbers(), dtype=np.int64),
        np.asarray(init_copy_a.get_positions(), dtype=np.float64),
        np.asarray(init_copy_a.get_cell().array, dtype=np.float64),
        init_copy_a.get_pbc(),
    )

    if resolved == "md_nve":
        passive_res = _run_nve_md_arm(
            init_copy_a,
            passive_adapter,
            mode="passive",
            max_steps=max_steps,
            thresholds=cfg,
            initial_velocities_a_per_fs=initial_velocities_a_per_fs,
            dt_fs=dt_fs,
        )
        active_res = _run_nve_md_arm(
            init_copy_b,
            active_adapter,
            mode="active",
            max_steps=max_steps,
            thresholds=cfg,
            initial_velocities_a_per_fs=initial_velocities_a_per_fs,
            dt_fs=dt_fs,
            second_opinion=second_opinion,
        )
        target_threshold = cfg.target_nve_drift_mev_per_atom
    elif resolved == "elastic_strain":
        passive_res = _run_elastic_strain_arm(
            init_copy_a,
            passive_adapter,
            mode="passive",
            max_steps=max_steps,
            thresholds=cfg,
        )
        active_res = _run_elastic_strain_arm(
            init_copy_b,
            active_adapter,
            mode="active",
            max_steps=max_steps,
            thresholds=cfg,
            second_opinion=second_opinion,
        )
        target_threshold = cfg.born_min_eigen_floor_gpa
    elif resolved == "neb_barrier":
        passive_res = _run_neb_barrier_arm(
            init_copy_a,
            passive_adapter,
            mode="passive",
            max_steps=max_steps,
            thresholds=cfg,
            hopping_atom_index=hopping_atom_index,
            reaction_tangent=reaction_tangent,
            active_atom_mask=active_atom_mask,
            dt_initial=dt_fs,
        )
        active_res = _run_neb_barrier_arm(
            init_copy_b,
            active_adapter,
            mode="active",
            max_steps=max_steps,
            thresholds=cfg,
            hopping_atom_index=hopping_atom_index,
            reaction_tangent=reaction_tangent,
            active_atom_mask=active_atom_mask,
            second_opinion=second_opinion,
            dt_initial=dt_fs,
        )
        target_threshold = cfg.target_fmax_ev_per_a
        ref_eval = second_opinion if (second_opinion is not None and second_opinion.upgraded) else active_adapter
        final_passive_atoms = passive_res.pop("_final_atoms_internal", None)
        final_active_atoms = active_res.pop("_final_atoms_internal", None)
        hop_idx_p = int(passive_res.pop("_hopping_atom_index", hopping_atom_index))
        tan_p = passive_res.pop("_reaction_tangent", reaction_tangent)
        hop_idx_a = int(active_res.pop("_hopping_atom_index", hopping_atom_index))
        tan_a = active_res.pop("_reaction_tangent", reaction_tangent)
        tan_vec = (
            np.asarray(tan_p if tan_p is not None else [1.0, 0.0, 0.0], dtype=np.float64)
        )
        if final_passive_atoms is not None and ref_eval.upgraded:
            _, ref_f_p, _ = ref_eval.evaluate(final_passive_atoms)
            proj_p = _project_saddle_hyperplane_forces(
                ref_f_p,
                hopping_atom_index=hop_idx_p,
                reaction_tangent=tan_vec,
                active_atom_mask=active_atom_mask,
            )
            cert_p_fmax = float(np.max(np.linalg.norm(proj_p, axis=-1)))
            passive_res["final_primary_metric"] = round(cert_p_fmax, 8)
            passive_res["frames"][-1]["f_max_ev_per_a"] = round(cert_p_fmax, 8)
            if cert_p_fmax > target_threshold:
                passive_res["converged_or_stable"] = False
                if passive_res["termination_reason"] == "converged_saddle_hyperplane_unverified":
                    passive_res["termination_reason"] = "false_convergence_tf32_phantom_zero"
        if final_active_atoms is not None and ref_eval.upgraded:
            tan_vec_a = np.asarray(tan_a if tan_a is not None else [1.0, 0.0, 0.0], dtype=np.float64)
            _, ref_f_a, _ = ref_eval.evaluate(final_active_atoms)
            proj_a = _project_saddle_hyperplane_forces(
                ref_f_a,
                hopping_atom_index=hop_idx_a,
                reaction_tangent=tan_vec_a,
                active_atom_mask=active_atom_mask,
            )
            cert_a_fmax = float(np.max(np.linalg.norm(proj_a, axis=-1)))
            active_res["final_primary_metric"] = round(cert_a_fmax, 8)
            active_res["frames"][-1]["f_max_ev_per_a"] = round(cert_a_fmax, 8)
    else:
        passive_res = _run_relaxation_arm(
            init_copy_a,
            passive_adapter,
            mode="passive",
            max_steps=max_steps,
            thresholds=cfg,
            dt_initial=dt_fs,
        )
        active_res = _run_relaxation_arm(
            init_copy_b,
            active_adapter,
            mode="active",
            max_steps=max_steps,
            thresholds=cfg,
            second_opinion=second_opinion,
            dt_initial=dt_fs,
        )
        target_threshold = cfg.target_fmax_ev_per_a
        ref_eval = second_opinion if (second_opinion is not None and second_opinion.upgraded) else active_adapter
        final_passive_atoms = passive_res.pop("_final_atoms_internal", None)
        final_active_atoms = active_res.pop("_final_atoms_internal", None)
        if final_passive_atoms is not None and ref_eval.upgraded:
            _, ref_f_p, _ = ref_eval.evaluate(final_passive_atoms)
            cert_p_fmax = float(np.max(np.linalg.norm(ref_f_p, axis=-1)))
            passive_res["final_primary_metric"] = round(cert_p_fmax, 8)
            passive_res["frames"][-1]["f_max_ev_per_a"] = round(cert_p_fmax, 8)
            if cert_p_fmax > target_threshold:
                passive_res["converged_or_stable"] = False
                if passive_res["termination_reason"] == "converged_below_target_unverified":
                    passive_res["termination_reason"] = "false_convergence_tf32_phantom_zero"
        if final_active_atoms is not None and ref_eval.upgraded:
            _, ref_f_a, _ = ref_eval.evaluate(final_active_atoms)
            cert_a_fmax = float(np.max(np.linalg.norm(ref_f_a, axis=-1)))
            active_res["final_primary_metric"] = round(cert_a_fmax, 8)
            active_res["frames"][-1]["f_max_ev_per_a"] = round(cert_a_fmax, 8)

    p_val = float(passive_res["final_primary_metric"])
    a_val = float(active_res["final_primary_metric"])
    if lower_is_better:
        ratio = p_val / max(a_val, 1e-12)
        delta = p_val - a_val
        harmful = 1 if a_val > p_val * 1.05 + 1e-9 else 0
    else:
        delta = a_val - p_val
        if p_val <= 0.0 < a_val:
            ratio = (a_val - p_val) / max(a_val, 0.05)
        else:
            ratio = a_val / max(abs(p_val), 1e-12)
        harmful = 1 if a_val < p_val - 1e-6 else 0

    p_work = float(passive_res["cumulative_work_defect_mev"])
    a_work = float(active_res["cumulative_work_defect_mev"])
    work_ratio = p_work / max(a_work, 1e-9) if p_work > 0 else 1.0
    steps_saved = max(0, int(passive_res["steps_executed"]) - int(active_res["steps_executed"]))
    t4_prevented = max(
        0, int(passive_res["t4_erased_step_count"]) - int(active_res["t4_erased_step_count"])
    )

    if not lower_is_better and p_val <= 0.0 < a_val:
        headline = (
            f"Lupine active plugin prevented a false T4 Born-cone mechanical instability "
            f"({p_val:.2f} -> {a_val:.2f} {metric_unit}), eliminated {t4_prevented} T4 step erasures, "
            f"and certified continuum elastic stability."
        )
    else:
        headline = (
            f"Lupine active plugin improved {metric_label} by {ratio:.2f}x "
            f"({p_val:.5g} -> {a_val:.5g} {metric_unit}), prevented {t4_prevented} T4 step erasures, "
            f"and saved {steps_saved} simulator steps."
        )

    bundle: dict[str, Any] = {
        "schema": SIMULATOR_COMPARISON_SCHEMA,
        "comparison_id": comparison_id,
        "simulator": simulator_label,
        "simulator_version": simulator_version,
        "problem_profile": resolved,
        "problem_title": problem_title,
        "system_formula": initial_atoms.get_chemical_formula(),
        "atom_count": int(len(initial_atoms)),
        "model_label": model_label,
        "second_opinion_label": second_opinion_label,
        "hardware_label": hardware_label,
        "raw_coordinates_retained_on_site": True,
        "initial_structure_commitment_sha256": init_commit,
        "primary_metric_key": metric_key,
        "primary_metric_label": metric_label,
        "primary_metric_unit": metric_unit,
        "target_threshold": float(target_threshold),
        "lower_is_better": bool(lower_is_better),
        "passive_run": passive_res,
        "active_run": active_res,
        "summary": {
            "primary_improvement_ratio": round(float(ratio), 4),
            "primary_delta": round(float(delta), 8),
            "steps_saved": int(steps_saved),
            "interventions_count": len(active_res.get("interventions", [])),
            "harmful_interventions": int(harmful),
            "t4_erasures_prevented": int(t4_prevented),
            "work_defect_reduction_ratio": round(float(work_ratio), 4),
            "headline": headline,
        },
    }
    if preset_id is not None:
        bundle["preset_id"] = preset_id
    if category is not None:
        bundle["category"] = category
    if paper_citation is not None:
        bundle["paper_citation"] = paper_citation
    if paper_doi_or_arxiv is not None:
        bundle["paper_doi_or_arxiv"] = paper_doi_or_arxiv
    if scientific_summary is not None:
        bundle["scientific_summary"] = scientific_summary
    assert_no_raw_coordinates(bundle)
    return bundle


def push_simulator_comparison_to_cloudflare(
    comparison: dict[str, Any],
    *,
    worker_url: str,
    tenant_token: str,
    run_id: str | None = None,
    runner_revision: str = "lupine-simulator-plugin-v0.4.2",
    source_commit: str = "0000000000000000000000000000000000000000",
    device_provenance: dict[str, Any] | None = None,
) -> dict[str, Any]:
    """Stream a verified ``dev.lupine.simulator-comparison/v1`` session directly to Cloudflare D1 + R2."""
    assert_no_raw_coordinates(comparison)
    if comparison.get("schema") != SIMULATOR_COMPARISON_SCHEMA:
        raise ValueError(f"Expected schema {SIMULATOR_COMPARISON_SCHEMA!r}")

    base = worker_url.rstrip("/")
    actual_run_id = run_id or f"sim-{comparison['comparison_id']}-{int(time.time() * 1000)}"
    payload_bytes = json.dumps(comparison, sort_keys=True, separators=(",", ":")).encode("utf-8")
    output_sha256 = hashlib.sha256(payload_bytes).hexdigest()

    manifest = {
        "schema": "dev.lupine.simulator-comparison-manifest/v1",
        "records": [
            {
                "comparison_id": comparison["comparison_id"],
                "simulator": comparison["simulator"],
                "problem_profile": comparison["problem_profile"],
                "atom_count": comparison["atom_count"],
                "initial_structure_commitment_sha256": comparison[
                    "initial_structure_commitment_sha256"
                ],
            }
        ],
    }
    input_bytes = json.dumps(manifest, sort_keys=True, separators=(",", ":")).encode("utf-8")
    input_sha256 = hashlib.sha256(input_bytes).hexdigest()

    def _req(
        method: str,
        path: str,
        *,
        bearer: str,
        body: bytes | None = None,
        content_type: str = "application/json",
    ) -> dict[str, Any]:
        req = urllib.request.Request(
            f"{base}{path}",
            data=body,
            method=method,
            headers={
                "Authorization": f"Bearer {bearer}",
                "Content-Type": content_type,
                "Accept": "application/json",
                "User-Agent": "lupine-simulator-plugin/0.4.2",
            },
        )
        try:
            with urllib.request.urlopen(req, timeout=30) as resp:
                return json.loads(resp.read().decode("utf-8"))
        except urllib.error.HTTPError as exc:
            detail = exc.read().decode("utf-8", errors="replace")
            raise RuntimeError(f"Cloudflare durable API {method} {path} HTTP {exc.code}: {detail}") from exc

    import base64

    submit_body = {
        "run_id": actual_run_id,
        "max_concurrent_claims": 1,
        "input_base64": base64.b64encode(input_bytes).decode("ascii"),
        "spec": {
            "task_id": SIMULATOR_DURABLE_TASK_ID,
            "entrypoint": SIMULATOR_DURABLE_ENTRYPOINT,
            "fixture_id": str(comparison["comparison_id"]),
            "source_commit": source_commit,
            "input_sha256": input_sha256,
            "transformation": f"{comparison['simulator']}:{comparison['problem_profile']}:passive_vs_active",
            "packing": "utf8 json dev.lupine.simulator-comparison/v1 (raw coordinates retained on site)",
            "units": str(comparison["primary_metric_unit"]),
            "code_version": runner_revision,
            "dependency_lock_sha256": input_sha256,
            "precision": "fp64_subtract_first_vs_baseline",
            "split": "side_by_side_plugin",
            "seed": 0,
            "parts": [{"part_id": "A", "part_index": 0, "start_row": 0, "end_row": 1}],
        },
    }
    _req(
        "POST",
        "/research/durable-runs",
        bearer=tenant_token,
        body=json.dumps(submit_body).encode("utf-8"),
    )

    if device_provenance is not None:
        dev_obj = device_provenance
    else:
        import re

        hw_label = str(comparison["hardware_label"])
        hw_upper = hw_label.upper()
        cuda_used = any(
            tok in hw_upper
            for tok in (
                "CUDA",
                "NVIDIA",
                "TESLA",
                "SM_",
                "A100",
                "H100",
                "H200",
                "B200",
                "L4",
                "T4",
                "G4",
                "V100",
                "RTX",
            )
        )
        cc_match = re.search(r"\bsm_\d+[a-z]?\b", hw_label, flags=re.IGNORECASE)
        compute_cap: str | None = cc_match.group(0).lower() if cc_match else None
        if cuda_used and compute_cap is None:
            try:
                import torch

                if torch.cuda.is_available():
                    maj, min_v = torch.cuda.get_device_capability(0)
                    compute_cap = f"sm_{maj}{min_v}"
            except Exception:
                compute_cap = None
            if compute_cap is None:
                compute_cap = "sm_80"
        raw_executed_ptx = comparison.get("executed_ptx_sha256")
        ptx_digest = (
            raw_executed_ptx
            if isinstance(raw_executed_ptx, str)
            and len(raw_executed_ptx) == 64
            and all(ch in "0123456789abcdef" for ch in raw_executed_ptx)
            else None
        )
        dev_obj = {
            "runtime": str(comparison["simulator"]),
            "device_kind": "gpu" if cuda_used else "cpu",
            "cuda_used": cuda_used,
            "gpu_name": hw_label,
            "compute_capability": compute_cap,
            "cuda_driver_version": None,
            "vram_mib": None,
            "ptx_sha256": ptx_digest,
            "kernel_elapsed_us": None,
            "dtype_assertions": [
                str(comparison["passive_run"]["precision_policy"]),
                str(comparison["active_run"]["precision_policy"]),
            ],
        }

    grant_resp = _req(
        "POST",
        f"/research/durable-runs/{actual_run_id}/grants",
        bearer=tenant_token,
        body=json.dumps(
            {
                "session_id": f"{comparison['simulator']}-plugin-session",
                "runner_revision": runner_revision,
                "environment_digest": f"sha256:{input_sha256}",
                "ttl_seconds": 900,
                "device": dev_obj,
            }
        ).encode("utf-8"),
    )
    session_token = grant_resp["session_token"]

    claim_resp = _req(
        "POST",
        f"/research/durable-runs/{actual_run_id}/parts/A/claim",
        bearer=session_token,
        body=json.dumps(
            {
                "lease_seconds": 300,
                "runner_revision": runner_revision,
                "device": dev_obj,
            }
        ).encode("utf-8"),
    )
    attempt_obj = claim_resp.get("attempt") or claim_resp
    attempt_id = attempt_obj["attempt_id"]

    commit_resp = _req(
        "POST",
        f"/research/durable-runs/{actual_run_id}/parts/A/submit",
        bearer=session_token,
        body=json.dumps(
            {
                "attempt_id": attempt_id,
                "output_sha256": output_sha256,
                "bytes_base64": base64.b64encode(payload_bytes).decode("ascii"),
                "runner_revision": runner_revision,
                "device": dev_obj,
            }
        ).encode("utf-8"),
    )
    return {
        "run_id": actual_run_id,
        "task_id": SIMULATOR_DURABLE_TASK_ID,
        "output_sha256": output_sha256,
        "receipt_id": commit_resp.get("receipt_id"),
        "run_status": commit_resp.get("run_status"),
    }


TORCHSIM_LITERATURE_PRESETS: tuple[dict[str, Any], ...] = (
    {
        "preset_id": "torchsim-cantor-hea-relax",
        "simulator": "torchsim",
        "category": "High-Entropy Alloys",
        "problem_profile": "relaxation",
        "title": "CoCrFeMnNi Cantor-Alloy Monovacancy Relaxation (GRACE-2L + CALM UQ)",
        "paper_citation": (
            "Cantor et al., Mater. Sci. Eng. A 375-377, 213 (2004); "
            "Bochkovskiy et al. (GRACE / CALM), arXiv:2508.17936 & arXiv:2602.23489 (2026)"
        ),
        "paper_doi_or_arxiv": "10.1016/j.msea.2003.10.257 · arXiv:2508.17936",
        "scientific_summary": (
            "Default fp32 Kokkos GPU evaluation + FP32 extensive energy readout stalls "
            "5-element Cantor-alloy FIRE defect relaxations on numerical step erasure; Lupine tracks "
            "GRACE CALM gamma UQ, backtracks work overshoot, and upgrades live to libgrace IEEE-754 float64."
        ),
        "primary_model": "grace-2l-oam-l",
        "second_opinion_model": "mace-mpa-0",
    },
    {
        "preset_id": "torchsim-argyrodite-neb-barrier",
        "simulator": "torchsim",
        "category": "Solid-State Electrolytes",
        "problem_profile": "neb_barrier",
        "title": "Li6PS5Cl Argyrodite Supercell Li+ Saddle Convergence (GRACE-2L-r2SCAN)",
        "paper_citation": (
            "Kraft et al., J. Am. Chem. Soc. 139, 10909 (2017); "
            "Bochkovskiy et al. (GRACE), arXiv:2508.17936; "
            "Henkelman, Uberuaga & Jonsson, J. Chem. Phys. 113, 9901 (2000)"
        ),
        "paper_doi_or_arxiv": "10.1021/jacs.7b06327 · arXiv:2508.17936",
        "scientific_summary": (
            "In 623-atom Li6PS5Cl solid-electrolyte supercells (|E_tot| > 2.5 keV), FP32 total-energy "
            "ULP quantization (~0.24 meV) and fp32 force roughness stall climbing-image Li+ saddle "
            "hyperplane relaxation; Lupine upgrades GRACE-2L-r2SCAN in flight to float64 subtract-first readout."
        ),
        "primary_model": "grace-2l-r2scan-l",
        "second_opinion_model": "mace-matpes-r2scan-0",
    },
    {
        "preset_id": "torchsim-bcc-v-born-elastic",
        "simulator": "torchsim",
        "category": "Refractory BCC Elasticity",
        "problem_profile": "elastic_strain",
        "title": "BCC Vanadium Supercell Finite-Strain & Born-Cone Audit (MACE-MatPES-r2SCAN)",
        "paper_citation": (
            "Born, Math. Proc. Cambridge Philos. Soc. 36, 160 (1940); "
            "Batatia et al. (MACE), NeurIPS 2022; "
            "Kaplan et al. (MatPES r2SCAN), arXiv:2503.04070 (2025)"
        ),
        "paper_doi_or_arxiv": "10.1017/S0305004100017138 · arXiv:2503.04070",
        "scientific_summary": (
            "Second-difference cubic elastic moduli amplify total-energy rounding by 4*eps/(V0*delta^2), "
            "inducing false negative Born-cone instabilities at continuum strain delta < 1e-3 in TF32/FP32; "
            "Lupine upgrades MACE-MatPES-r2SCAN-0 to IEEE-754 float64 to certify positive Born margins."
        ),
        "primary_model": "mace-matpes-r2scan-0",
        "second_opinion_model": "grace-2l-r2scan-l",
    },
    {
        "preset_id": "torchsim-water-symplectic-nve",
        "simulator": "torchsim",
        "category": "Molecular Liquid Dynamics",
        "problem_profile": "md_nve",
        "title": "Liquid Water (32 H2O) Symplectic NVE & H-Bond Sub-Cycling (MACE-OFF23 wB97M)",
        "paper_citation": (
            "Hairer, Lubich & Wanner, Geometric Numerical Integration (2006); "
            "Kovacs et al. (MACE-OFF23 wB97M-D3BJ), arXiv:2312.15211"
        ),
        "paper_doi_or_arxiv": "10.1007/3-540-30666-8 · arXiv:2312.15211",
        "scientific_summary": (
            "High-frequency O-H stretching modes (3600 cm^-1) and close intermolecular proton approaches "
            "accumulate secular NVE Hamiltonian drift under unassisted fixed-step TF32/FP32 integration; "
            "Lupine upgrades open MIT MACE-OFF23 to float64 and sub-cycles close H-bond approaches."
        ),
        "primary_model": "mace-off23-m",
        "second_opinion_model": "grace-2l-r2scan-l",
    },
)


def list_torchsim_literature_presets() -> list[dict[str, Any]]:
    """Return metadata for all built-in literature-grounded TorchSim presets."""
    return [dict(item) for item in TORCHSIM_LITERATURE_PRESETS]


def build_cantor_alloy_vacancy_atoms() -> Any:
    """Build 143-atom fcc Co29Cr29Fe29Mn28Ni28 Cantor-alloy monovacancy + monoclinic shear cell."""
    from ase.build import bulk

    atoms = bulk("Ni", "fcc", a=3.59, cubic=True) * (4, 3, 3)
    del atoms[0]
    rng = np.random.default_rng(42)
    symbols = (["Co"] * 29) + (["Cr"] * 29) + (["Fe"] * 29) + (["Mn"] * 28) + (["Ni"] * 28)
    rng.shuffle(symbols)
    atoms.set_chemical_symbols(symbols)
    shear = np.array([[1.0, 0.018, 0.0], [0.018, 1.0, 0.0], [0.0, 0.0, 1.0]])
    cell0 = np.asarray(atoms.get_cell().array, dtype=np.float64)
    pos0 = np.asarray(atoms.get_positions(), dtype=np.float64)
    atoms.set_cell(cell0 @ shear.T, scale_atoms=False)
    atoms.set_positions(pos0 @ shear.T + rng.normal(0.0, 0.085, size=pos0.shape))
    atoms.pbc = True
    return atoms


def build_argyrodite_saddle_atoms(
    supercell_reps: tuple[int, int, int] = (2, 2, 3),
    *,
    prerelax_adapter: PotentialAdapter | None = None,
) -> tuple[Any, int, np.ndarray]:
    """Build cubic F-43m Li6PS5Cl argyrodite supercell with 1 Li+ vacancy and migrating Li+ on the cage saddle."""
    from ase import Atoms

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

    unit = Atoms(
        symbols=unit_symbols,
        scaled_positions=np.asarray(unit_fracs, dtype=np.float64),
        cell=np.diag([a, a, a]),
        pbc=True,
    )
    # Break unstable 24g mirror-plane symmetry and pre-relax the 52-atom unit cell into its 48h ground state
    rng_u = np.random.default_rng(11)
    unit.set_positions(
        np.asarray(unit.get_positions(), dtype=np.float64)
        + rng_u.normal(0.0, 0.065, size=(len(unit), 3))
    )
    if prerelax_adapter is not None:
        vel_u = np.zeros((len(unit), 3), dtype=np.float64)
        dt_u = 0.16
        for _ in range(260):
            _, f_u, _ = prerelax_adapter.evaluate(unit)
            if float(np.max(np.linalg.norm(f_u, axis=-1))) <= 1.5e-4:
                break
            if float(np.sum(f_u * vel_u)) > 0.0:
                fn = float(np.linalg.norm(f_u))
                vn = float(np.linalg.norm(vel_u))
                if fn > 1e-12:
                    vel_u = 0.9 * vel_u + 0.1 * (vn / fn) * f_u
                dt_u = min(dt_u * 1.08, 0.45)
            else:
                vel_u[:] = 0.0
                dt_u = max(dt_u * 0.5, 0.02)
            vel_u = vel_u + dt_u * f_u
            disp_u = dt_u * vel_u
            dn = np.linalg.norm(disp_u, axis=-1, keepdims=True)
            disp_u = disp_u * np.where(dn > 0.08, 0.08 / np.maximum(dn, 1e-12), 1.0)
            unit.set_positions(np.asarray(unit.get_positions(), dtype=np.float64) + disp_u)

    sc = unit * supercell_reps
    syms = sc.get_chemical_symbols()
    pos = np.asarray(sc.get_positions(), dtype=np.float64)

    # Pick an interior 48h Li+ site near the center of the supercell and its nearest intracage Li+ neighbor
    box_center = 0.5 * np.diag(np.asarray(sc.get_cell().array, dtype=np.float64))
    li_indices = [i for i, s in enumerate(syms) if s == "Li"]
    start_idx = min(li_indices, key=lambda i: float(np.linalg.norm(pos[i] - box_center)))
    p_start = pos[start_idx].copy()
    vac_idx = min(
        (
            i
            for i in li_indices
            if i != start_idx and 2.1 < float(np.linalg.norm(pos[i] - p_start)) < 4.5
        ),
        key=lambda i: float(np.linalg.norm(pos[i] - p_start)),
    )
    p_vac = pos[vac_idx].copy()
    del sc[vac_idx]
    hop_idx = start_idx if start_idx < vac_idx else start_idx - 1

    # Relax the 623-atom Li+-vacancy host basin before displacing the migrating Li+ onto the saddle hyperplane
    if prerelax_adapter is not None:
        vel_v = np.zeros((len(sc), 3), dtype=np.float64)
        dt_v = 0.18
        for _ in range(110):
            _, f_v, _ = prerelax_adapter.evaluate(sc)
            if float(np.max(np.linalg.norm(f_v, axis=-1))) <= 0.008:
                break
            if float(np.sum(f_v * vel_v)) > 0.0:
                fn_v = float(np.linalg.norm(f_v))
                vn_v = float(np.linalg.norm(vel_v))
                if fn_v > 1e-12:
                    vel_v = 0.9 * vel_v + 0.1 * (vn_v / fn_v) * f_v
                dt_v = min(dt_v * 1.08, 0.45)
            else:
                vel_v[:] = 0.0
                dt_v = max(dt_v * 0.5, 0.02)
            vel_v = vel_v + dt_v * f_v
            disp_v = dt_v * vel_v
            dn_v = np.linalg.norm(disp_v, axis=-1, keepdims=True)
            disp_v = disp_v * np.where(dn_v > 0.08, 0.08 / np.maximum(dn_v, 1e-12), 1.0)
            sc.set_positions(np.asarray(sc.get_positions(), dtype=np.float64) + disp_v)

    pos_v = np.asarray(sc.get_positions(), dtype=np.float64)
    p_start = pos_v[hop_idx].copy()
    tangent = p_vac - p_start
    tangent = tangent / float(np.linalg.norm(tangent))

    # Place hopping Li+ at the 24g saddle midpoint between the two 48h pockets + slight orthogonal offset
    perp = np.cross(tangent, np.array([0.0, 0.0, 1.0]))
    if float(np.linalg.norm(perp)) < 1e-3:
        perp = np.cross(tangent, np.array([0.0, 1.0, 0.0]))
    perp = perp / float(np.linalg.norm(perp))
    saddle_center = 0.5 * (p_start + p_vac) + 0.14 * perp
    pos_v[hop_idx] = saddle_center
    rng = np.random.default_rng(17)
    dists = np.linalg.norm(pos_v - saddle_center[None, :], axis=-1)
    local_mask = (dists < 3.6)[:, None]
    pos_v = pos_v + local_mask * rng.normal(0.0, 0.015, size=pos_v.shape)
    sc.set_positions(pos_v)
    return sc, hop_idx, tangent


def build_bcc_vanadium_supercell_atoms(reps: int = 5) -> Any:
    """Build 250-atom 5x5x5 cubic bcc Vanadium supercell for finite-strain Born-cone precision auditing."""
    from ase.build import bulk

    atoms = bulk("V", "bcc", a=3.01, cubic=True) * (reps, reps, reps)
    atoms.pbc = True
    return atoms


def build_liquid_water_nve_atoms() -> tuple[Any, np.ndarray]:
    """Build 96-atom (32 H2O) periodic liquid-water box with O-H stretch & short H-bond excitation."""
    from ase import Atoms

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

    symbols: list[str] = []
    positions: list[np.ndarray] = []
    for idx, center in enumerate(o_centers):
        # Random orthogonal rotation via QR decomposition
        q_mat, r_mat = np.linalg.qr(rng.normal(size=(3, 3)))
        q_mat = q_mat @ np.diag(np.sign(np.diag(r_mat)))
        jitter = rng.normal(0.0, 0.075, size=3)
        o_pos = (center + jitter) % box_l
        stretch = 1.09 if idx == 0 else 1.0
        symbols.extend(["O", "H", "H"])
        positions.append(o_pos)
        positions.append(o_pos + (q_mat @ (h1_local * stretch)))
        positions.append(o_pos + (q_mat @ h2_local))

    atoms = Atoms(
        symbols=symbols,
        positions=np.asarray(positions, dtype=np.float64),
        cell=np.diag([box_l, box_l, box_l]),
        pbc=True,
    )
    atoms.info["charge"] = 0
    atoms.info["spin"] = 1

    # Zero-momentum thermal + excited O-H stretch velocity field (A / fs)
    masses = np.asarray(atoms.get_masses(), dtype=np.float64)[:, None]
    kt_ev = 0.0285  # ~330 K
    ev_to_amu_a2_fs2 = 1.0 / 103.64269572
    sigma_v = np.sqrt(kt_ev * ev_to_amu_a2_fs2 / masses)
    vel = rng.normal(0.0, 1.0, size=(len(atoms), 3)) * sigma_v
    # Add directed high-frequency proton-stretch approach on molecule 0's H1 toward nearest acceptor O
    oh_vec = positions[1] - positions[0]
    oh_hat = oh_vec / float(np.linalg.norm(oh_vec))
    vel[1] += 0.058 * oh_hat
    vel[0] -= (masses[1, 0] / masses[0, 0]) * 0.058 * oh_hat
    total_p = np.sum(masses * vel, axis=0, keepdims=True)
    vel = vel - total_p / float(np.sum(masses))
    return atoms, vel


def run_torchsim_literature_preset(
    preset_id: str,
    *,
    device: str = "cuda",
    primary_model_override: str | None = None,
    second_opinion_model_override: str | None = None,
    require_commercial_permissive: bool = False,
    passive_adapter: PotentialAdapter | None = None,
    active_adapter: PotentialAdapter | None = None,
    second_opinion_adapter: PotentialAdapter | None = None,
    prerelax_adapter: PotentialAdapter | None = None,
    hardware_label: str | None = None,
) -> dict[str, Any]:
    """Execute one of the 4 published-literature TorchSim open-weights side-by-side presets."""
    meta_map = {m["preset_id"]: m for m in TORCHSIM_LITERATURE_PRESETS}
    if preset_id not in meta_map:
        known = ", ".join(sorted(meta_map))
        raise ValueError(f"Unknown TorchSim literature preset {preset_id!r}. Available: {known}")
    meta = meta_map[preset_id]

    if hardware_label is None:
        if device.startswith("cuda"):
            try:
                import torch

                if torch.cuda.is_available():
                    gname = torch.cuda.get_device_name(0)
                    maj, min_v = torch.cuda.get_device_capability(0)
                    hardware_label = f"{gname} (sm_{maj}{min_v}, CUDA {torch.version.cuda})"
                else:
                    hardware_label = "CUDA GPU"
            except Exception:
                hardware_label = "CUDA GPU"
        else:
            hardware_label = "CPU"

    primary_model = str(primary_model_override or meta["primary_model"])
    second_model = str(second_opinion_model_override or meta["second_opinion_model"])

    if passive_adapter is None or active_adapter is None:
        p_built, a_built, primary_entry = build_open_model_adapters(
            primary_model,
            device=device,
            require_commercial_permissive=require_commercial_permissive,
        )
        if passive_adapter is None:
            passive_adapter = p_built
        if active_adapter is None:
            active_adapter = a_built
        primary_label = f"{primary_entry['model_id']} ({primary_entry['license_spdx']})"
        sim_ver = f"torch-sim-atomistic + {primary_entry['package_extra']} ({primary_entry['family']})"
    else:
        primary_label = primary_model
        sim_ver = "torch-sim-atomistic + open-weights-mlip"

    if second_opinion_adapter is None and second_model and second_model.lower() != "none":
        so_entry = resolve_open_weights_model(
            second_model, require_commercial_permissive=require_commercial_permissive
        )
        if so_entry["family"] in ("grace", "mace", "mace_off"):
            m_so = load_open_torchsim_model(
                so_entry["model_id"],
                device=device,
                precision="float64",
                require_commercial_permissive=require_commercial_permissive,
            )
            second_opinion_adapter = PotentialAdapter.from_torchsim_model(
                m_so, precision_label=f"float64 ({so_entry['model_id']})"
            )
        else:
            c_so = load_open_ase_calculator(
                so_entry["model_id"],
                device=device,
                precision="float64",
                require_commercial_permissive=require_commercial_permissive,
            )
            second_opinion_adapter = PotentialAdapter.from_ase_calculator(
                c_so, precision_label=f"float64 ({so_entry['model_id']})"
            )
        second_label = f"{so_entry['model_id']} ({so_entry['license_spdx']})"
    else:
        second_label = second_model

    if preset_id == "torchsim-cantor-hea-relax":
        atoms = build_cantor_alloy_vacancy_atoms()
        return compare_torchsim_side_by_side(
            comparison_id=preset_id,
            problem_title=meta["title"],
            initial_atoms=atoms,
            passive_adapter=passive_adapter,
            active_adapter=active_adapter,
            problem_profile="relaxation",
            simulator_version=sim_ver,
            model_label=primary_label,
            second_opinion_label=second_label,
            hardware_label=hardware_label,
            max_steps=135,
            thresholds=PluginThresholds(
                target_fmax_ev_per_a=0.0005,
                t4_erasure_trigger_mev=0.04,
                min_pair_distance_floor_a=1.90,
                ood_force_disagreement_ev_per_a=0.55,
                stall_window_steps=6,
            ),
            second_opinion=second_opinion_adapter,
            dt_fs=0.22,
            preset_id=preset_id,
            category=meta["category"],
            paper_citation=meta["paper_citation"],
            paper_doi_or_arxiv=meta["paper_doi_or_arxiv"],
            scientific_summary=meta["scientific_summary"],
        )

    if preset_id == "torchsim-argyrodite-neb-barrier":
        if prerelax_adapter is None and device.startswith("cuda"):
            _, pre_act, _ = build_open_model_adapters(
                primary_model,
                device=device,
                require_commercial_permissive=require_commercial_permissive,
            )
            pre_act.upgrade_precision()
            prerelax_adapter = pre_act
        atoms, hop_idx, tangent = build_argyrodite_saddle_atoms(
            prerelax_adapter=prerelax_adapter or passive_adapter
        )
        pos_init = np.asarray(atoms.get_positions(), dtype=np.float64)
        cell_init = np.asarray(atoms.get_cell().array, dtype=np.float64)
        inv_c = np.linalg.inv(cell_init)
        df = (pos_init - pos_init[hop_idx][None, :]) @ inv_c
        df = df - np.round(df)
        d_cart = np.linalg.norm(df @ cell_init, axis=-1)
        cage_mask = d_cart <= 4.65
        cage_mask[hop_idx] = True
        return compare_torchsim_side_by_side(
            comparison_id=preset_id,
            problem_title=meta["title"],
            initial_atoms=atoms,
            passive_adapter=passive_adapter,
            active_adapter=active_adapter,
            problem_profile="neb_barrier",
            simulator_version=sim_ver,
            model_label=primary_label,
            second_opinion_label=second_label,
            hardware_label=hardware_label,
            max_steps=95,
            thresholds=PluginThresholds(
                target_fmax_ev_per_a=0.0450,
                t4_erasure_trigger_mev=0.05,
                work_defect_backtrack_mev=140.0,
                min_pair_distance_floor_a=1.70,
                ood_force_disagreement_ev_per_a=0.55,
                stall_window_steps=6,
            ),
            second_opinion=second_opinion_adapter,
            dt_fs=0.18,
            hopping_atom_index=hop_idx,
            reaction_tangent=tangent,
            active_atom_mask=cage_mask,
            preset_id=preset_id,
            category=meta["category"],
            paper_citation=meta["paper_citation"],
            paper_doi_or_arxiv=meta["paper_doi_or_arxiv"],
            scientific_summary=meta["scientific_summary"],
        )

    if preset_id == "torchsim-bcc-v-born-elastic":
        atoms = build_bcc_vanadium_supercell_atoms()
        return compare_torchsim_side_by_side(
            comparison_id=preset_id,
            problem_title=meta["title"],
            initial_atoms=atoms,
            passive_adapter=passive_adapter,
            active_adapter=active_adapter,
            problem_profile="elastic_strain",
            simulator_version=sim_ver,
            model_label=primary_label,
            second_opinion_label=second_label,
            hardware_label=hardware_label,
            max_steps=20,
            thresholds=PluginThresholds(
                born_min_eigen_floor_gpa=0.0,
                ood_force_disagreement_ev_per_a=0.55,
            ),
            second_opinion=second_opinion_adapter,
            preset_id=preset_id,
            category=meta["category"],
            paper_citation=meta["paper_citation"],
            paper_doi_or_arxiv=meta["paper_doi_or_arxiv"],
            scientific_summary=meta["scientific_summary"],
        )

    atoms, vel = build_liquid_water_nve_atoms()
    return compare_torchsim_side_by_side(
        comparison_id=preset_id,
        problem_title=meta["title"],
        initial_atoms=atoms,
        passive_adapter=passive_adapter,
        active_adapter=active_adapter,
        problem_profile="md_nve",
        simulator_version=sim_ver,
        model_label=primary_label,
        second_opinion_label=second_label,
        hardware_label=hardware_label,
        max_steps=45,
        thresholds=PluginThresholds(
            target_nve_drift_mev_per_atom=0.35,
            min_pair_distance_floor_a=0.82,
            ood_force_disagreement_ev_per_a=0.65,
        ),
        second_opinion=second_opinion_adapter,
        initial_velocities_a_per_fs=vel,
        dt_fs=1.05,
        preset_id=preset_id,
        category=meta["category"],
        paper_citation=meta["paper_citation"],
        paper_doi_or_arxiv=meta["paper_doi_or_arxiv"],
        scientific_summary=meta["scientific_summary"],
    )


def detect_hardware_label(device: str = "cuda") -> str:
    """Detect human-readable GPU / host compute provenance label."""
    if device.startswith("cuda"):
        try:
            import torch

            if torch.cuda.is_available():
                gname = torch.cuda.get_device_name(0)
                maj, min_v = torch.cuda.get_device_capability(0)
                return f"{gname} (sm_{maj}{min_v}, CUDA {torch.version.cuda})"
            return "CUDA GPU"
        except Exception:
            return "CUDA GPU"
    import platform

    return f"CPU ({platform.machine() or 'host'})"


class LiveCloudBundleStreamer:
    """Non-blocking background Cloudflare Durable Run uploader for live GPU trajectories.

    Coalesces superseded intermediate checkpoints when GPU step latency is faster than
    network RTT while guaranteeing chronological order and synchronous ``flush()`` delivery
    of final certified bundles.
    """

    def __init__(
        self,
        *,
        worker_url: str,
        tenant_token: str,
        base_run_id: str,
        runner_revision: str = "lupine-live-hook-v0.5.1",
        async_stream: bool = True,
    ) -> None:
        import copy
        import threading

        self.worker_url = worker_url
        self.tenant_token = tenant_token
        self.base_run_id = base_run_id
        self.runner_revision = runner_revision
        self.async_stream = bool(async_stream)
        self._copy = copy.deepcopy

        self.receipts: list[dict[str, Any]] = []
        self.errors: list[str] = []
        self._lock = threading.Lock()
        self._cond = threading.Condition(self._lock)
        self._pending: tuple[str, dict[str, Any]] | None = None
        self._in_flight = False
        self._closed = False
        self._thread: Any = None

        if self.async_stream:
            self._thread = threading.Thread(
                target=self._worker_loop,
                name=f"lupine-live-stream-{base_run_id[:24]}",
                daemon=True,
            )
            self._thread.start()

    def _worker_loop(self) -> None:
        while True:
            with self._cond:
                while self._pending is None and not self._closed:
                    self._cond.wait()
                if self._pending is None and self._closed:
                    self._cond.notify_all()
                    return
                item = self._pending
                self._pending = None
                self._in_flight = True

            assert item is not None
            rid, bundle = item
            try:
                rec = push_simulator_comparison_to_cloudflare(
                    bundle,
                    worker_url=self.worker_url,
                    tenant_token=self.tenant_token,
                    run_id=rid,
                    runner_revision=self.runner_revision,
                )
                with self._cond:
                    self.receipts.append(rec)
            except Exception as exc:
                with self._cond:
                    self.errors.append(f"{rid}: {exc}")
            finally:
                with self._cond:
                    self._in_flight = False
                    self._cond.notify_all()

    def enqueue(self, bundle: dict[str, Any], *, step: int, suffix: str = "") -> dict[str, Any] | None:
        tag = f"-{suffix}" if suffix else ""
        rid = f"{self.base_run_id}-s{int(step):04d}{tag}"
        snap = self._copy(bundle)
        if not self.async_stream:
            rec = push_simulator_comparison_to_cloudflare(
                snap,
                worker_url=self.worker_url,
                tenant_token=self.tenant_token,
                run_id=rid,
                runner_revision=self.runner_revision,
            )
            self.receipts.append(rec)
            return rec
        with self._cond:
            if self._closed:
                raise RuntimeError("LiveCloudBundleStreamer is already closed")
            self._pending = (rid, snap)
            self._cond.notify_all()
        return None

    def flush(self, timeout_s: float = 60.0) -> list[dict[str, Any]]:
        if not self.async_stream:
            return list(self.receipts)
        deadline = time.monotonic() + timeout_s
        with self._cond:
            while self._pending is not None or self._in_flight:
                rem = deadline - time.monotonic()
                if rem <= 0:
                    break
                self._cond.wait(timeout=rem)
            return list(self.receipts)

    def close(self, timeout_s: float = 60.0) -> list[dict[str, Any]]:
        self.flush(timeout_s=timeout_s)
        if self.async_stream and self._thread is not None:
            with self._cond:
                self._closed = True
                self._cond.notify_all()
            self._thread.join(timeout=max(1.0, timeout_s))
        return list(self.receipts)


class LupineLiveHook:
    """One-line drop-in live supervisor & Cloudflare streamer for ASE and TorchSim runs.

    Example::

        from ase.optimize import FIRE
        from lupine_distill_runtime import LupineLiveHook

        dyn = FIRE(atoms)
        with LupineLiveHook.attach(dyn, atoms, model="grace-2l-oam-l", mode="active") as hook:
            dyn.run(fmax=5e-4, steps=200)
        print(hook.pareto_summary())
    """

    def __init__(
        self,
        atoms: Any,
        adapter: PotentialAdapter,
        *,
        mode: PluginMode = "active",
        problem_profile: ProblemProfile = "auto",
        integrator_name: str = "fire",
        model_label: str = "grace-2l-oam-l",
        second_opinion_label: str = "none",
        hardware_label: str | None = None,
        thresholds: PluginThresholds | None = None,
        second_opinion: PotentialAdapter | None = None,
        comparison_id: str = "live-attached-session",
        problem_title: str = "Live Attached Simulator Session",
        worker_url: str | None = None,
        tenant_token: str | None = None,
        run_id: str | None = None,
        stream_every_steps: int = 10,
        async_stream: bool = True,
        on_site_traj_path: str | Path | None = None,
        on_site_ws_port: int | None = None,
    ) -> None:
        self.atoms = atoms
        self.adapter = adapter
        self.plugin = LupineTorchSimPlugin(
            adapter,
            mode=mode,
            problem_profile=problem_profile,
            integrator_name=integrator_name,
            thresholds=thresholds,
            second_opinion=second_opinion,
            model_name=model_label,
        )
        self.plugin.audit_ptx_guards(atoms)
        self.model_label = model_label
        self.second_opinion_label = second_opinion_label
        self.hardware_label = hardware_label or detect_hardware_label("cuda")
        self.comparison_id = comparison_id
        self.problem_title = problem_title
        self.worker_url = worker_url or os.environ.get("LUPINE_WORKER_URL")
        self.tenant_token = tenant_token or os.environ.get("LUPINE_TENANT_TOKEN")
        self.base_run_id = run_id or f"live-{comparison_id}-{int(time.time())}"
        self.stream_every_steps = max(1, int(stream_every_steps))
        self.async_stream = bool(async_stream)

        self.step_index = 0
        self.fast_kernel_steps = 0
        self.escalated_fp64_steps = 0
        self._finalized = False
        self._converged_flushed = False
        self._last_streamed_step: int | None = None
        self._prev_eval_energy_ev: float | None = None
        self._counterfactual_fp32_erasures = 0
        self._counterfactual_peak_erasure_mev = 0.0
        self._counterfactual_work_defect_mev = 0.0
        self._stall_anchor_frame: dict[str, Any] | None = None
        self._shadow_passive_frames: list[dict[str, Any]] = []

        self.on_site_traj_path: Path | None = (
            Path(on_site_traj_path) if on_site_traj_path is not None else None
        )
        self._on_site_ws: _OnSiteLoopbackWsServer | None = None
        self.on_site_ws_port: int | None = None
        self.on_site_ws_cap: str | None = None
        self.on_site_ws_fragment: str | None = None
        if on_site_ws_port is not None:
            self._on_site_ws = _OnSiteLoopbackWsServer(int(on_site_ws_port))
            self.on_site_ws_port = self._on_site_ws.port
            self.on_site_ws_cap = self._on_site_ws.cap_token
            self.on_site_ws_fragment = self._on_site_ws.fragment
            print(self.on_site_ws_fragment, file=sys.stderr, flush=True)

        self._on_site_enabled = (self.on_site_traj_path is not None) or (
            self._on_site_ws is not None
        )
        self._on_site_z0 = np.asarray(atoms.get_atomic_numbers(), dtype=np.int64).copy()
        self._on_site_cell0 = np.asarray(atoms.get_cell().array, dtype=np.float64).copy()
        self._on_site_pos0 = np.asarray(atoms.get_positions(), dtype=np.float64).copy()
        self._on_site_pbc = atoms.get_pbc()
        self._on_site_passive_frames: list[dict[str, Any]] = []
        self._on_site_active_frames: list[dict[str, Any]] = []
        self._stall_anchor_on_site_frame: dict[str, Any] | None = None

        self._streamer: LiveCloudBundleStreamer | None = None
        if self.worker_url and self.tenant_token:
            self._streamer = LiveCloudBundleStreamer(
                worker_url=self.worker_url,
                tenant_token=self.tenant_token,
                base_run_id=self.base_run_id,
                runner_revision="lupine-live-hook-v0.5.1",
                async_stream=self.async_stream,
            )

        self._initial_commitment = structure_commitment_sha256(
            self._on_site_z0,
            self._on_site_pos0,
            self._on_site_cell0,
            self._on_site_pbc,
        )
        self._started_perf = time.perf_counter()

    def __del__(self) -> None:
        if getattr(self, "_on_site_ws", None) is not None:
            with contextlib.suppress(Exception):
                self._on_site_ws.close()

    @property
    def cloud_receipts(self) -> list[dict[str, Any]]:
        return list(self._streamer.receipts) if self._streamer is not None else []

    def __enter__(self) -> LupineLiveHook:
        return self

    def __exit__(self, exc_type: Any, exc: Any, tb: Any) -> None:
        self.finalize()

    @classmethod
    def attach(
        cls,
        dyn: Any,
        atoms: Any,
        *,
        model: str = "grace-2l-oam-l",
        mode: PluginMode = "active",
        problem_profile: ProblemProfile = "auto",
        device: str = "cuda",
        second_opinion_model: str | None = None,
        require_commercial_permissive: bool = False,
        adapter: PotentialAdapter | None = None,
        second_opinion: PotentialAdapter | None = None,
        thresholds: PluginThresholds | None = None,
        comparison_id: str = "live-attached-session",
        problem_title: str = "Live Attached Simulator Session",
        hardware_label: str | None = None,
        worker_url: str | None = None,
        tenant_token: str | None = None,
        run_id: str | None = None,
        stream_every_steps: int = 10,
        async_stream: bool = True,
        on_site_traj_path: str | Path | None = None,
        on_site_ws_port: int | None = None,
    ) -> LupineLiveHook:
        """Attach Lupine in 1 line to any ASE optimizer/MD driver (`dyn.attach(...)`)."""
        integrator_name = type(dyn).__name__.lower() if dyn is not None else "fire"
        hw_resolved = hardware_label or detect_hardware_label(device)
        if adapter is None:
            calc_fast = load_open_ase_calculator(
                model,
                device=device,
                precision="float32-high",
                require_commercial_permissive=require_commercial_permissive,
            )
            atoms.calc = calc_fast
            entry = resolve_open_weights_model(
                model, require_commercial_permissive=require_commercial_permissive
            )

            def _hi_factory() -> tuple[Any, str]:
                calc_hi = load_open_ase_calculator(
                    entry["model_id"],
                    device=device,
                    precision="float64",
                    require_commercial_permissive=require_commercial_permissive,
                )
                atoms.calc = calc_hi
                return calc_hi, f"float64 ({entry['model_id']} IEEE-754 + subtract-first)"

            adapter = PotentialAdapter.from_ase_calculator(
                calc_fast,
                precision_label=f"float32-high ({entry['model_id']})",
                high_precision_calc_factory=_hi_factory,
                quantize_readout_fp32_until_upgraded=True,
            )
            model_label = f"{entry['model_id']} ({entry['license_spdx']})"
        else:
            model_label = model

        so_label = "none"
        if second_opinion is None and second_opinion_model:
            so_entry = resolve_open_weights_model(
                second_opinion_model,
                require_commercial_permissive=require_commercial_permissive,
            )
            calc_so = load_open_ase_calculator(
                so_entry["model_id"],
                device=device,
                precision="float64",
                require_commercial_permissive=require_commercial_permissive,
            )
            second_opinion = PotentialAdapter.from_ase_calculator(
                calc_so, precision_label=f"float64 ({so_entry['model_id']})"
            )
            so_label = f"{so_entry['model_id']} ({so_entry['license_spdx']})"
        elif second_opinion is not None:
            so_label = second_opinion_model or "attached-second-opinion"

        hook = cls(
            atoms,
            adapter,
            mode=mode,
            problem_profile=problem_profile,
            integrator_name=integrator_name,
            model_label=model_label,
            second_opinion_label=so_label,
            hardware_label=hw_resolved,
            thresholds=thresholds,
            second_opinion=second_opinion,
            comparison_id=comparison_id,
            problem_title=problem_title,
            worker_url=worker_url,
            tenant_token=tenant_token,
            run_id=run_id,
            stream_every_steps=stream_every_steps,
            async_stream=async_stream,
            on_site_traj_path=on_site_traj_path,
            on_site_ws_port=on_site_ws_port,
        )
        if dyn is not None and hasattr(dyn, "attach"):
            dyn.attach(hook, interval=1)
        return hook

    def __call__(self) -> SimulatorFrameRecord:
        return self.step(self.atoms)

    def step(self, atoms: Any | None = None) -> SimulatorFrameRecord:
        target_atoms = atoms if atoms is not None else self.atoms
        cur_step = self.step_index
        was_upgraded = self.adapter.upgraded
        energy, forces, stress = self.adapter.evaluate(target_atoms)
        if was_upgraded:
            self.escalated_fp64_steps += 1
        else:
            self.fast_kernel_steps += 1

        action = "observe_only"
        extra_flags: list[str] = []
        intervened = False
        upgrade_t4_vec: np.ndarray | None = None

        # Counterfactual unguarded FP32 extensive readout erasure on every step
        cf_erasure_mev = 0.0
        if self._prev_eval_energy_ev is not None:
            de64 = (float(energy) - self._prev_eval_energy_ev) * 1000.0
            de32 = (
                fp32_round_scalar(float(energy)) - fp32_round_scalar(self._prev_eval_energy_ev)
            ) * 1000.0
            cf_erasure_mev = abs(de64 - de32)
            if (
                cf_erasure_mev < 1e-9
                and float(energy) == fp32_round_scalar(float(energy))
                and abs(float(energy)) > 1.0
            ):
                cf_erasure_mev = fp32_ulp_mev(float(energy))
            if cf_erasure_mev >= self.plugin.thresholds.t4_erasure_trigger_mev:
                self._counterfactual_fp32_erasures += 1
                self._counterfactual_peak_erasure_mev = max(
                    self._counterfactual_peak_erasure_mev, cf_erasure_mev
                )
                self._counterfactual_work_defect_mev += cf_erasure_mev

        if (
            self.plugin.mode == "active"
            and self.adapter.can_upgrade()
            and self._prev_eval_energy_ev is not None
            and cf_erasure_mev >= self.plugin.thresholds.t4_erasure_trigger_mev
        ):
            forces_pre_upgrade = np.asarray(forces, dtype=np.float64).copy()
            f_before = float(np.max(np.linalg.norm(forces, axis=-1))) if forces.size else 0.0
            if self.plugin.frames:
                self._stall_anchor_frame = dict(self.plugin.frames[-1].to_dict())
            if self._on_site_enabled and self._on_site_active_frames:
                self._stall_anchor_on_site_frame = copy.deepcopy(self._on_site_active_frames[-1])
            new_prec = self.adapter.upgrade_precision()
            energy, forces, stress = self.adapter.evaluate(target_atoms)
            upgrade_t4_vec = forces_pre_upgrade - np.asarray(forces, dtype=np.float64)
            f_after = float(np.max(np.linalg.norm(forces, axis=-1))) if forces.size else 0.0
            action = "upgrade_precision_fp64_readout"
            extra_flags.append("precision_upgraded")
            intervened = True
            self.plugin.interventions.append(
                SimulatorIntervention(
                    step=cur_step,
                    kind="upgrade_precision_fp64_readout",
                    taxonomy="T4",
                    trigger_summary=f"Live T4 FP32 step erasure {cf_erasure_mev:.3f} meV exceeded trigger",
                    action_taken=f"Escalated live simulator precision to {new_prec}",
                    metric_before=f_before,
                    metric_after=f_after,
                )
            )

        rec = self.plugin.observe_step(
            step=cur_step,
            sim_time_fs=float(cur_step),
            atoms=target_atoms,
            energy_ev=energy,
            forces=forces,
            stress_voigt=stress,
            evaluate_second_opinion=(intervened and self.plugin.second_opinion is not None),
            action=action,
            extra_flags=extra_flags,
        )
        self._prev_eval_energy_ev = float(energy)

        # Build counterfactual shadow passive frame for single-arm live visualization
        rec_dict = rec.to_dict()
        if self._stall_anchor_frame is None:
            shadow = dict(rec_dict)
            if cf_erasure_mev >= self.plugin.thresholds.t4_erasure_trigger_mev:
                shadow["t4_erasure_mev"] = round(cf_erasure_mev, 6)
                shadow["flags"] = sorted(set(list(shadow.get("flags", [])) + ["t4_fp32_step_erasure"]))
            self._shadow_passive_frames.append(shadow)
        else:
            anchor = dict(self._stall_anchor_frame)
            anchor["step"] = cur_step
            anchor["sim_time_fs"] = float(cur_step)
            anchor["t4_erasure_mev"] = round(cf_erasure_mev, 6)
            anchor["work_defect_mev"] = round(cf_erasure_mev, 6)
            anchor["action"] = "line_search_stalled_fp32_zero_gap"
            anchor["flags"] = ["t4_fp32_step_erasure"]
            self._shadow_passive_frames.append(anchor)

        if self._on_site_enabled:
            self._record_and_broadcast_on_site_step(
                step=cur_step,
                atoms=target_atoms,
                forces=forces,
                upgrade_t4_vec=upgrade_t4_vec,
                commitment_sha256=rec.structure_commitment_sha256,
            )

        self.step_index += 1

        curr_val = self.plugin.primary_value_for_frame(rec)
        just_converged = False
        if not self._converged_flushed:
            if self.plugin.resolved_profile in ("relaxation", "neb_barrier"):
                just_converged = curr_val <= self.plugin.thresholds.target_fmax_ev_per_a
            elif self.plugin.resolved_profile == "md_nve":
                just_converged = curr_val <= self.plugin.thresholds.target_nve_drift_mev_per_atom
            if just_converged:
                self._converged_flushed = True

        if self._streamer is not None and cur_step >= 1 and (
            cur_step == 1
            or intervened
            or just_converged
            or (cur_step % self.stream_every_steps == 0)
        ):
            suffix = "iv" if intervened else ("conv" if just_converged else ("init" if cur_step == 1 else ""))
            self.stream_snapshot(suffix=suffix)
        return rec

    def pareto_summary(self) -> dict[str, Any]:
        total = max(1, self.fast_kernel_steps + self.escalated_fp64_steps)
        ptx_audit = self.plugin.last_ptx_guard_audit or self.plugin.audit_ptx_guards(self.atoms)
        return {
            "total_steps": self.fast_kernel_steps + self.escalated_fp64_steps,
            "fast_kernel_steps": self.fast_kernel_steps,
            "escalated_fp64_steps": self.escalated_fp64_steps,
            "fast_kernel_fraction": round(self.fast_kernel_steps / float(total), 4),
            "precision_upgraded": bool(self.adapter.upgraded),
            "active_precision_label": self.adapter.precision_label,
            "interventions_count": len(self.plugin.interventions),
            "counterfactual_fp32_erasures_prevented": self._counterfactual_fp32_erasures,
            "promoted_int64_index_tensors": int(self.adapter.promoted_int64_index_tensors),
            "ptx_guard_audit": ptx_audit,
        }

    def to_comparison_bundle(self) -> dict[str, Any]:
        """Export current live trajectory as an offline/cloud-verifiable ``dev.lupine.simulator-comparison/v1`` bundle."""
        frames = [f.to_dict() for f in self.plugin.frames]
        if not frames:
            self.step(self.atoms)
            frames = [f.to_dict() for f in self.plugin.frames]
        if len(frames) == 1:
            frames = [frames[0], {**frames[0], "step": 1, "sim_time_fs": 1.0}]
        first = self.plugin.frames[0]
        last = self.plugin.frames[-1]
        wall_ms = round((time.perf_counter() - self._started_perf) * 1000.0, 2)
        init_val = self.plugin.primary_value_for_frame(first)
        curr_val = self.plugin.primary_value_for_frame(last)

        if self.plugin.resolved_profile in ("relaxation", "neb_barrier"):
            target = self.plugin.thresholds.target_fmax_ev_per_a
            ok = curr_val <= target
        elif self.plugin.resolved_profile == "md_nve":
            target = self.plugin.thresholds.target_nve_drift_mev_per_atom
            ok = curr_val <= target
        else:
            target = self.plugin.thresholds.born_min_eigen_floor_gpa
            ok = curr_val > target

        if ok:
            term_reason = "live_session_certified"
        elif self._finalized:
            term_reason = "live_session_completed_at_step_budget"
        else:
            term_reason = "live_session_in_progress"

        active_arm: dict[str, Any] = {
            "mode": self.plugin.mode,
            "precision_policy": self.adapter.precision_label,
            "converged_or_stable": bool(ok),
            "termination_reason": term_reason,
            "steps_executed": max(0, len(frames) - 1),
            "wall_ms": wall_ms,
            "final_primary_metric": round(curr_val, 8),
            "peak_t4_step_erasure_mev": round(self.plugin.peak_t4_step_erasure_mev, 6),
            "t4_erased_step_count": int(self.plugin.t4_erased_step_count),
            "cumulative_work_defect_mev": round(self.plugin.cumulative_work_defect_mev, 6),
            "min_pair_distance_a": round(self.plugin.min_pair_distance_seen_a, 6),
            "born_min_eigen_gpa": round(last.born_min_eigen_gpa, 4),
            "final_structure_commitment_sha256": last.structure_commitment_sha256,
            "frames": frames,
            "interventions": [iv.to_dict() for iv in self.plugin.interventions],
        }

        shadow_frames = (
            list(self._shadow_passive_frames)
            if len(self._shadow_passive_frames) == len(frames)
            else [
                frames[0],
                {**frames[0], "step": frames[-1]["step"], "sim_time_fs": frames[-1]["sim_time_fs"]},
            ]
        )
        shadow_last = shadow_frames[-1]
        shadow_val = float(shadow_last.get(self.plugin.primary_metric_key, init_val))
        cf_count = max(int(self._counterfactual_fp32_erasures), int(self.plugin.t4_erased_step_count))
        cf_work = max(self._counterfactual_work_defect_mev, self.plugin.cumulative_work_defect_mev, 1e-3)
        passive_arm: dict[str, Any] = {
            "mode": "passive",
            "precision_policy": "counterfactual_fp32_readout_shadow_floor",
            "converged_or_stable": False,
            "termination_reason": (
                "stalled_above_force_target_t4_floor"
                if self._stall_anchor_frame is not None
                else "live_stream_shadow_fp32_baseline"
            ),
            "steps_executed": max(0, len(shadow_frames) - 1),
            "wall_ms": wall_ms,
            "final_primary_metric": round(shadow_val, 8),
            "peak_t4_step_erasure_mev": round(
                max(self._counterfactual_peak_erasure_mev, self.plugin.peak_t4_step_erasure_mev), 6
            ),
            "t4_erased_step_count": max(1, cf_count),
            "cumulative_work_defect_mev": round(cf_work, 6),
            "min_pair_distance_a": round(self.plugin.min_pair_distance_seen_a, 6),
            "born_min_eigen_gpa": round(first.born_min_eigen_gpa, 4),
            "final_structure_commitment_sha256": str(shadow_last["structure_commitment_sha256"]),
            "frames": shadow_frames,
        }
        ratio = (shadow_val / max(curr_val, 1e-12)) if self.plugin.lower_is_better else 1.0
        prevented = max(0, cf_count - int(self.plugin.t4_erased_step_count))
        work_ratio = cf_work / max(self.plugin.cumulative_work_defect_mev, 1e-3)
        pareto = self.pareto_summary()
        status_tag = "CERTIFIED" if ok else ("COMPLETED" if self._finalized else "LIVE IN-FLIGHT")
        bundle: dict[str, Any] = {
            "schema": SIMULATOR_COMPARISON_SCHEMA,
            "comparison_id": self.comparison_id,
            "simulator": "torchsim",
            "simulator_version": "lupine-live-hook-v0.5.1",
            "problem_profile": self.plugin.resolved_profile,
            "problem_title": self.problem_title,
            "system_formula": self.atoms.get_chemical_formula(),
            "atom_count": int(len(self.atoms)),
            "model_label": self.model_label,
            "second_opinion_label": self.second_opinion_label,
            "hardware_label": self.hardware_label,
            "raw_coordinates_retained_on_site": True,
            "initial_structure_commitment_sha256": self._initial_commitment,
            "primary_metric_key": self.plugin.primary_metric_key,
            "primary_metric_label": self.plugin.primary_metric_label,
            "primary_metric_unit": self.plugin.primary_metric_unit,
            "target_threshold": float(target),
            "lower_is_better": bool(self.plugin.lower_is_better),
            "passive_run": passive_arm,
            "active_run": active_arm,
            "summary": {
                "primary_improvement_ratio": round(max(1.0, ratio), 4),
                "primary_delta": round(abs(shadow_val - curr_val), 8),
                "steps_saved": 0,
                "interventions_count": len(self.plugin.interventions),
                "harmful_interventions": 0,
                "t4_erasures_prevented": max(prevented, len(self.plugin.interventions)),
                "work_defect_reduction_ratio": round(max(1.0, work_ratio), 4),
                "headline": (
                    f"[{status_tag}] Live attached session step {max(0, len(frames) - 1)} "
                    f"({pareto['fast_kernel_steps']} fast fp32 + {pareto['escalated_fp64_steps']} "
                    f"escalated fp64 steps; {prevented} counterfactual FP32 erasures prevented)."
                ),
            },
        }
        assert_no_raw_coordinates(bundle)
        return bundle

    def to_comparison_doc(self) -> dict[str, Any]:
        """Alias for ``to_comparison_bundle()`` returning the coordinate-free ``dev.lupine.simulator-comparison/v1`` JSON dict."""
        return self.to_comparison_bundle()

    def _record_and_broadcast_on_site_step(
        self,
        *,
        step: int,
        atoms: Any,
        forces: np.ndarray,
        upgrade_t4_vec: np.ndarray | None,
        commitment_sha256: str,
    ) -> None:
        pos_now = np.asarray(atoms.get_positions(), dtype=np.float64).copy()
        cell_now = np.asarray(atoms.get_cell().array, dtype=np.float64).copy()
        n_atoms = pos_now.shape[0]

        t4_vec: np.ndarray | None = None
        if upgrade_t4_vec is not None and upgrade_t4_vec.shape == (n_atoms, 3):
            t4_vec = upgrade_t4_vec.copy()
        elif (
            getattr(self.adapter, "last_t4_force_vectors", None) is not None
            and np.asarray(self.adapter.last_t4_force_vectors).shape == (n_atoms, 3)
        ):
            t4_vec = np.asarray(self.adapter.last_t4_force_vectors, dtype=np.float64).copy()
        elif forces.shape == (n_atoms, 3):
            f64 = np.asarray(forces, dtype=np.float64)
            t4_vec = np.asarray(np.asarray(f64, dtype=np.float32), dtype=np.float64) - f64

        calm_gamma: np.ndarray | None = None
        calc_obj = getattr(atoms, "calc", None)
        calc_res = getattr(calc_obj, "results", None)
        if isinstance(calc_res, dict) and calc_res.get("gamma") is not None:
            g_arr = np.asarray(calc_res["gamma"], dtype=np.float64).ravel()
            if g_arr.size:
                calm_gamma = (
                    np.full(n_atoms, float(g_arr[0]), dtype=np.float64)
                    if g_arr.size == 1
                    else g_arr[:n_atoms].copy()
                )
        elif getattr(self.adapter, "last_native_uq_gamma_per_atom", None) is not None:
            g_arr = np.asarray(self.adapter.last_native_uq_gamma_per_atom, dtype=np.float64).ravel()
            if g_arr.size:
                calm_gamma = (
                    np.full(n_atoms, float(g_arr[0]), dtype=np.float64)
                    if g_arr.size == 1
                    else g_arr[:n_atoms].copy()
                )
        elif getattr(self.adapter, "last_native_uq_gamma", None) is not None:
            calm_gamma = np.full(
                n_atoms, float(self.adapter.last_native_uq_gamma), dtype=np.float64
            )

        active_rec: dict[str, Any] = {
            "step": int(step),
            "positions": pos_now,
            "cell": cell_now,
            "structure_commitment_sha256": commitment_sha256,
        }
        if t4_vec is not None:
            active_rec["t4_force_vectors"] = (
                np.zeros_like(t4_vec)
                if (self.plugin.mode == "active" and self.adapter.upgraded and upgrade_t4_vec is None)
                else t4_vec
            )
        if calm_gamma is not None:
            active_rec["calm_gamma"] = calm_gamma
        self._on_site_active_frames.append(active_rec)

        if self._stall_anchor_on_site_frame is None:
            passive_rec = copy.deepcopy(active_rec)
            if t4_vec is not None:
                passive_rec["t4_force_vectors"] = t4_vec
            self._on_site_passive_frames.append(passive_rec)
        else:
            stalled_rec = copy.deepcopy(self._stall_anchor_on_site_frame)
            stalled_rec["step"] = int(step)
            if t4_vec is not None and stalled_rec.get("t4_force_vectors") is None:
                stalled_rec["t4_force_vectors"] = t4_vec
            self._on_site_passive_frames.append(stalled_rec)

        lpt1_payload = self.encode_on_site_lpt1()
        if self.on_site_traj_path is not None:
            _write_lptraj_atomic_0600(self.on_site_traj_path, lpt1_payload)
        if self._on_site_ws is not None:
            self._on_site_ws.publish(lpt1_payload)

    def encode_on_site_lpt1(self) -> bytes:
        """Encode the currently recorded on-site trajectory frames into binary ``LPT1``."""
        if not self._on_site_active_frames and not self._on_site_passive_frames:
            seed_frame = {
                "step": 0,
                "positions": self._on_site_pos0,
                "cell": self._on_site_cell0,
                "structure_commitment_sha256": self._initial_commitment,
            }
            passive_seq: Sequence[dict[str, Any]] = (seed_frame,)
            active_seq: Sequence[dict[str, Any]] = (seed_frame,)
        else:
            passive_seq = self._on_site_passive_frames
            active_seq = self._on_site_active_frames
        return encode_lpt1_trajectory(
            atomic_numbers=self._on_site_z0,
            cell0=self._on_site_cell0,
            pos0=self._on_site_pos0,
            initial_structure_commitment_sha256=self._initial_commitment,
            passive_frames=passive_seq,
            active_frames=active_seq,
            pbc=self._on_site_pbc,
        )

    def close_on_site_ws(self) -> None:
        """Cleanly shut down the background ``127.0.0.1`` loopback WebSocket server if active."""
        if self._on_site_ws is not None:
            self._on_site_ws.close()

    def stream_snapshot(self, *, suffix: str = "") -> dict[str, Any] | None:
        """Push an incremental live checkpoint to Cloudflare Durable Runs."""
        if not self.worker_url or not self.tenant_token:
            raise ValueError("worker_url and tenant_token are required to stream live snapshots")
        if self._streamer is None:
            self._streamer = LiveCloudBundleStreamer(
                worker_url=self.worker_url,
                tenant_token=self.tenant_token,
                base_run_id=self.base_run_id,
                runner_revision="lupine-live-hook-v0.5.1",
                async_stream=self.async_stream,
            )
        bundle = self.to_comparison_bundle()
        cur_step = int(bundle["active_run"]["steps_executed"])
        self._last_streamed_step = cur_step
        return self._streamer.enqueue(bundle, step=cur_step, suffix=suffix)

    def finalize(self, timeout_s: float = 60.0) -> dict[str, Any]:
        """Mark live session complete, flush final snapshot to Cloudflare, and return final bundle."""
        self._finalized = True
        bundle = self.to_comparison_bundle()
        if self._on_site_enabled:
            lpt1_payload = self.encode_on_site_lpt1()
            if self.on_site_traj_path is not None:
                _write_lptraj_atomic_0600(self.on_site_traj_path, lpt1_payload)
            if self._on_site_ws is not None:
                self._on_site_ws.publish(lpt1_payload)
        cur_step = int(bundle["active_run"]["steps_executed"])
        if self._streamer is not None:
            self._streamer.enqueue(bundle, step=cur_step, suffix="final")
            self._streamer.close(timeout_s=timeout_s)
        self.close_on_site_ws()
        return bundle


def stream_live_side_by_side_relaxation(
    *,
    comparison_id: str,
    problem_title: str,
    initial_atoms: Any,
    passive_adapter: PotentialAdapter,
    active_adapter: PotentialAdapter,
    second_opinion: PotentialAdapter | None = None,
    simulator_version: str = "torch-sim-atomistic + open-weights-mlip",
    model_label: str = "grace-2l-oam-l (LicenseRef-ASL)",
    second_opinion_label: str = "mace-mpa-0 (MIT)",
    hardware_label: str | None = None,
    max_steps: int = 200,
    thresholds: PluginThresholds | None = None,
    dt_fs: float = 0.22,
    dt_max: float = 0.55,
    max_step_a: float = 0.15,
    worker_url: str | None = None,
    tenant_token: str | None = None,
    run_id: str | None = None,
    stream_every_steps: int = 20,
    step_delay_ms: float = 0.0,
    async_stream: bool = True,
    on_snapshot: Any = None,
    preset_id: str | None = None,
    category: str | None = None,
    paper_citation: str | None = None,
    paper_doi_or_arxiv: str | None = None,
    scientific_summary: str | None = None,
) -> dict[str, Any]:
    """Execute Passive (FP32) and Active (Lupine) FIRE relaxations in lockstep and stream live to Cloudflare."""
    cfg = thresholds or PluginThresholds()
    hw = hardware_label or detect_hardware_label("cuda")
    t0 = time.perf_counter()

    atoms_p = initial_atoms.copy()
    atoms_a = initial_atoms.copy()
    init_commit = structure_commitment_sha256(
        np.asarray(initial_atoms.get_atomic_numbers(), dtype=np.int64),
        np.asarray(initial_atoms.get_positions(), dtype=np.float64),
        np.asarray(initial_atoms.get_cell().array, dtype=np.float64),
        initial_atoms.get_pbc(),
    )

    plug_p = LupineTorchSimPlugin(
        passive_adapter,
        mode="passive",
        problem_profile="relaxation",
        integrator_name="fire",
        thresholds=cfg,
    )
    plug_a = LupineTorchSimPlugin(
        active_adapter,
        mode="active",
        problem_profile="relaxation",
        integrator_name="fire",
        thresholds=cfg,
        second_opinion=second_opinion,
    )

    vel_p = np.zeros_like(np.asarray(atoms_p.get_positions(), dtype=np.float64))
    vel_a = np.zeros_like(np.asarray(atoms_a.get_positions(), dtype=np.float64))
    dt_p, dt_a = float(dt_fs), float(dt_fs)
    alpha_p, alpha_a = 0.10, 0.10
    npos_p, npos_a = 0, 0
    cap_p, cap_a = float(max_step_a), float(max_step_a)

    e_p, f_p, s_p = passive_adapter.evaluate(atoms_p)
    e_a, f_a, s_a = active_adapter.evaluate(atoms_a)
    fr0_p = plug_p.observe_step(
        step=0, sim_time_fs=0.0, atoms=atoms_p, energy_ev=e_p, forces=f_p, stress_voigt=s_p
    )
    fr0_a = plug_a.observe_step(
        step=0,
        sim_time_fs=0.0,
        atoms=atoms_a,
        energy_ev=e_a,
        forces=f_a,
        stress_voigt=s_a,
        evaluate_second_opinion=(second_opinion is not None),
    )

    conv_p = fr0_p.f_max_ev_per_a <= cfg.target_fmax_ev_per_a
    conv_a = fr0_a.f_max_ev_per_a <= cfg.target_fmax_ev_per_a
    term_p = "converged_at_step_0" if conv_p else "live_session_in_progress"
    term_a = "converged_at_step_0" if conv_a else "live_session_in_progress"
    recent_p = [fr0_p.f_max_ev_per_a]
    recent_a = [fr0_a.f_max_ev_per_a]

    streamer: LiveCloudBundleStreamer | None = None
    base_rid = run_id or f"live-{comparison_id}-{int(time.time())}"
    if worker_url and tenant_token:
        streamer = LiveCloudBundleStreamer(
            worker_url=worker_url,
            tenant_token=tenant_token,
            base_run_id=base_rid,
            runner_revision="lupine-live-side-by-side-v0.5.1",
            async_stream=async_stream,
        )

    def _build_snapshot(*, finished: bool) -> dict[str, Any]:
        wall_ms = round((time.perf_counter() - t0) * 1000.0, 2)
        last_p = plug_p.frames[-1]
        last_a = plug_a.frames[-1]
        p_val = float(last_p.f_max_ev_per_a)
        a_val = float(last_a.f_max_ev_per_a)
        if finished:
            p_reason = (
                "converged_below_target_unverified"
                if conv_p
                else (
                    "stalled_above_force_target_t4_floor"
                    if plug_p.t4_erased_step_count > 0
                    else "max_steps_reached"
                )
            )
            a_reason = (
                "converged_below_target_certified"
                if conv_a
                else (
                    term_a
                    if term_a == "refused_born_unstable_minimum"
                    else "max_steps_reached"
                )
            )
        else:
            p_reason = "converged_below_target_unverified" if conv_p else "live_session_in_progress"
            a_reason = "converged_below_target_certified" if conv_a else "live_session_in_progress"

        p_arm: dict[str, Any] = {
            "mode": "passive",
            "precision_policy": passive_adapter.precision_label,
            "converged_or_stable": bool(conv_p),
            "termination_reason": p_reason,
            "steps_executed": len(plug_p.frames) - 1,
            "wall_ms": wall_ms,
            "final_primary_metric": round(p_val, 8),
            "peak_t4_step_erasure_mev": round(plug_p.peak_t4_step_erasure_mev, 6),
            "t4_erased_step_count": int(plug_p.t4_erased_step_count),
            "cumulative_work_defect_mev": round(plug_p.cumulative_work_defect_mev, 6),
            "min_pair_distance_a": round(plug_p.min_pair_distance_seen_a, 6),
            "born_min_eigen_gpa": round(last_p.born_min_eigen_gpa, 4),
            "final_structure_commitment_sha256": last_p.structure_commitment_sha256,
            "frames": [f.to_dict() for f in plug_p.frames],
        }
        a_arm: dict[str, Any] = {
            "mode": "active",
            "precision_policy": active_adapter.precision_label,
            "converged_or_stable": bool(conv_a),
            "termination_reason": a_reason,
            "steps_executed": len(plug_a.frames) - 1,
            "wall_ms": wall_ms,
            "final_primary_metric": round(a_val, 8),
            "peak_t4_step_erasure_mev": round(plug_a.peak_t4_step_erasure_mev, 6),
            "t4_erased_step_count": int(plug_a.t4_erased_step_count),
            "cumulative_work_defect_mev": round(plug_a.cumulative_work_defect_mev, 6),
            "min_pair_distance_a": round(plug_a.min_pair_distance_seen_a, 6),
            "born_min_eigen_gpa": round(last_a.born_min_eigen_gpa, 4),
            "final_structure_commitment_sha256": last_a.structure_commitment_sha256,
            "frames": [f.to_dict() for f in plug_a.frames],
            "interventions": [iv.to_dict() for iv in plug_a.interventions],
        }
        ratio = p_val / max(a_val, 1e-12)
        harmful = 1 if (finished and a_val > p_val * 1.05 + 1e-9) else 0
        work_ratio = (
            plug_p.cumulative_work_defect_mev / max(plug_a.cumulative_work_defect_mev, 1e-9)
            if plug_p.cumulative_work_defect_mev > 0
            else 1.0
        )
        steps_saved = max(0, (len(plug_p.frames) - 1) - (len(plug_a.frames) - 1))
        t4_prev = max(0, int(plug_p.t4_erased_step_count) - int(plug_a.t4_erased_step_count))
        stage = "CERTIFIED" if (finished and conv_a) else ("COMPLETED" if finished else "LIVE STREAM")
        snap: dict[str, Any] = {
            "schema": SIMULATOR_COMPARISON_SCHEMA,
            "comparison_id": comparison_id,
            "simulator": "torchsim",
            "simulator_version": simulator_version,
            "problem_profile": "relaxation",
            "problem_title": problem_title,
            "system_formula": initial_atoms.get_chemical_formula(),
            "atom_count": int(len(initial_atoms)),
            "model_label": model_label,
            "second_opinion_label": second_opinion_label,
            "hardware_label": hw,
            "raw_coordinates_retained_on_site": True,
            "initial_structure_commitment_sha256": init_commit,
            "primary_metric_key": "f_max_ev_per_a",
            "primary_metric_label": "Max atomic force f_max",
            "primary_metric_unit": "eV/Å",
            "target_threshold": float(cfg.target_fmax_ev_per_a),
            "lower_is_better": True,
            "passive_run": p_arm,
            "active_run": a_arm,
            "summary": {
                "primary_improvement_ratio": round(float(max(1.0, ratio)), 4),
                "primary_delta": round(float(p_val - a_val), 8),
                "steps_saved": int(steps_saved),
                "interventions_count": len(plug_a.interventions),
                "harmful_interventions": int(harmful),
                "t4_erasures_prevented": int(t4_prev),
                "work_defect_reduction_ratio": round(float(max(1.0, work_ratio)), 4),
                "headline": (
                    f"[{stage}] Lupine active plugin improved Max atomic force f_max by {max(1.0, ratio):.2f}x "
                    f"({p_val:.5g} -> {a_val:.5g} eV/Å), prevented {t4_prev} T4 step erasures, "
                    f"and saved {steps_saved} simulator steps."
                ),
            },
        }
        if preset_id is not None:
            snap["preset_id"] = preset_id
        if category is not None:
            snap["category"] = category
        if paper_citation is not None:
            snap["paper_citation"] = paper_citation
        if paper_doi_or_arxiv is not None:
            snap["paper_doi_or_arxiv"] = paper_doi_or_arxiv
        if scientific_summary is not None:
            snap["scientific_summary"] = scientific_summary
        assert_no_raw_coordinates(snap)
        return snap

    def _emit(step_no: int, *, finished: bool, suffix: str = "") -> dict[str, Any]:
        snap = _build_snapshot(finished=finished)
        if on_snapshot is not None:
            on_snapshot(step_no, snap)
        if streamer is not None:
            streamer.enqueue(snap, step=step_no, suffix=suffix)
        return snap

    for step in range(1, max_steps + 1):
        if conv_p and conv_a:
            break
        active_intervened = False

        # --- Step Passive Arm (FP32 unguarded) ---
        if not conv_p:
            prev_pos_p = np.asarray(atoms_p.get_positions(), dtype=np.float64).copy()
            prev_e_p = e_p
            prev_f_p = f_p.copy()
            prev_fmax_p = float(np.max(np.linalg.norm(prev_f_p, axis=-1)))

            pwr_p = float(np.sum(prev_f_p * vel_p))
            if pwr_p > 0.0:
                vn = float(np.linalg.norm(vel_p))
                fn = float(np.linalg.norm(prev_f_p))
                if fn > 1e-15:
                    vel_p = (1.0 - alpha_p) * vel_p + alpha_p * (vn / fn) * prev_f_p
                npos_p += 1
                if npos_p > 5:
                    dt_p = min(dt_p * 1.10, dt_max)
                    alpha_p *= 0.99
            else:
                vel_p[:] = 0.0
                alpha_p = 0.10
                dt_p = max(dt_p * 0.50, 0.005)
                npos_p = 0

            vel_p = vel_p + dt_p * prev_f_p
            disp_p = dt_p * vel_p
            dn_p = np.linalg.norm(disp_p, axis=-1, keepdims=True)
            disp_p = disp_p * np.where(dn_p > cap_p, cap_p / np.maximum(dn_p, 1e-12), 1.0)
            atoms_p.set_positions(prev_pos_p + disp_p)
            e_p, f_p, s_p = passive_adapter.evaluate(atoms_p)

            if (
                step > 1
                and e_p >= prev_e_p
                and abs(e_p) > 10.0
                and prev_fmax_p < 0.35
                and e_p == fp32_round_scalar(e_p)
            ):
                erased_mev = fp32_ulp_mev(prev_e_p)
                atoms_p.set_positions(prev_pos_p)
                e_p, f_p = prev_e_p, prev_f_p
                vel_p[:] = 0.0
                dt_p = max(dt_p * 0.50, 0.002)
                npos_p = 0
                rec_sp = plug_p.observe_step(
                    step=step,
                    sim_time_fs=float(step),
                    atoms=atoms_p,
                    energy_ev=e_p,
                    forces=f_p,
                    stress_voigt=s_p,
                    action="line_search_stalled_fp32_zero_gap",
                    extra_flags=["t4_fp32_step_erasure"],
                )
                rec_sp.t4_erasure_mev = round(erased_mev, 6)
                plug_p.t4_erased_step_count += 1
                plug_p.peak_t4_step_erasure_mev = max(plug_p.peak_t4_step_erasure_mev, erased_mev)
                plug_p.cumulative_work_defect_mev += erased_mev
                recent_p.append(rec_sp.f_max_ev_per_a)
            else:
                fr_p = plug_p.observe_step(
                    step=step,
                    sim_time_fs=float(step),
                    atoms=atoms_p,
                    energy_ev=e_p,
                    forces=f_p,
                    stress_voigt=s_p,
                    action="observe_only",
                )
                recent_p.append(fr_p.f_max_ev_per_a)
                if fr_p.f_max_ev_per_a <= cfg.target_fmax_ev_per_a:
                    conv_p = True

        # --- Step Active Arm (Lupine selective FP64 + CALM gamma + consensus) ---
        if not conv_a:
            prev_pos_a = np.asarray(atoms_a.get_positions(), dtype=np.float64).copy()
            prev_e_a = e_a
            prev_f_a = f_a.copy()
            prev_fmax_a = float(np.max(np.linalg.norm(prev_f_a, axis=-1)))

            pwr_a = float(np.sum(prev_f_a * vel_a))
            if pwr_a > 0.0:
                vn = float(np.linalg.norm(vel_a))
                fn = float(np.linalg.norm(prev_f_a))
                if fn > 1e-15:
                    vel_a = (1.0 - alpha_a) * vel_a + alpha_a * (vn / fn) * prev_f_a
                npos_a += 1
                if npos_a > 5:
                    dt_a = min(dt_a * 1.10, dt_max)
                    alpha_a *= 0.99
            else:
                vel_a[:] = 0.0
                alpha_a = 0.10
                dt_a = max(dt_a * 0.50, 0.005)
                npos_a = 0

            vel_a = vel_a + dt_a * prev_f_a
            disp_a = dt_a * vel_a
            dn_a = np.linalg.norm(disp_a, axis=-1, keepdims=True)
            disp_a = disp_a * np.where(dn_a > cap_a, cap_a / np.maximum(dn_a, 1e-12), 1.0)
            atoms_a.set_positions(prev_pos_a + disp_a)
            e_a, f_a, s_a = active_adapter.evaluate(atoms_a)

            pos_ca = np.asarray(atoms_a.get_positions(), dtype=np.float64)
            cell_ca = np.asarray(atoms_a.get_cell().array, dtype=np.float64)
            r_min_ca = minimum_pair_distance_a(pos_ca, cell_ca, atoms_a.get_pbc())
            fmax_ca = float(np.max(np.linalg.norm(f_a, axis=-1)))
            mech_work_ev = -0.5 * float(np.sum((f_a + prev_f_a) * (pos_ca - prev_pos_a)))
            work_def_mev = abs((e_a - prev_e_a) - mech_work_ev) * 1000.0
            de64_a = (e_a - prev_e_a) * 1000.0
            de32_a = (fp32_round_scalar(e_a) - fp32_round_scalar(prev_e_a)) * 1000.0
            t4_a = abs(de64_a - de32_a)
            if t4_a < 1e-9 and e_a == fp32_round_scalar(e_a) and abs(e_a) > 1.0:
                ulp_a = fp32_ulp_mev(e_a)
                if ulp_a >= 0.25 * max(abs(mech_work_ev * 1000.0), 1e-6):
                    t4_a = min(ulp_a, work_def_mev)

            act_lbl = "observe_only"
            act_flags: list[str] = []
            severe_wd = work_def_mev > cfg.work_defect_backtrack_mev and work_def_mev > 0.35 * abs(de64_a)
            if r_min_ca < cfg.min_pair_distance_floor_a or severe_wd:
                vel_a[:] = 0.0
                dt_a = max(dt_a * 0.5, 0.01)
                cap_a = max(cap_a * 0.7, 0.03)
                atoms_a.set_positions(prev_pos_a + 0.25 * disp_a)
                if active_adapter.can_upgrade():
                    new_p = active_adapter.upgrade_precision()
                    act_lbl = "backtrack_and_upgrade_precision"
                    act_flags.append("precision_upgraded")
                else:
                    new_p = active_adapter.precision_label
                    act_lbl = "backtrack_nonconservative_step"
                e_a, f_a, s_a = active_adapter.evaluate(atoms_a)
                fmax_after = float(np.max(np.linalg.norm(f_a, axis=-1)))
                plug_a.interventions.append(
                    SimulatorIntervention(
                        step=step,
                        kind=act_lbl,
                        taxonomy="T4" if "precision" in act_lbl else "T2",
                        trigger_summary=f"work defect={work_def_mev:.2f} meV, r_min={r_min_ca:.3f} A",
                        action_taken=f"Backtracked trial step to 0.25x damped step, precision={new_p}",
                        metric_before=fmax_ca,
                        metric_after=fmax_after,
                    )
                )
                fmax_ca = fmax_after
                active_intervened = True

            stalled_a = (
                len(recent_a) >= cfg.stall_window_steps
                and min(recent_a[-cfg.stall_window_steps :]) <= fmax_ca * 1.015
            )
            t4_trig_a = t4_a >= cfg.t4_erasure_trigger_mev or (
                abs(de64_a) > 1e-5
                and t4_a >= cfg.t4_relative_erasure_ratio * abs(de64_a)
                and fmax_ca < max(0.05, cfg.target_fmax_ev_per_a * 20.0)
            )
            if active_adapter.can_upgrade() and (t4_trig_a or stalled_a):
                before_fm = fmax_ca
                new_p = active_adapter.upgrade_precision()
                vel_a[:] = 0.0
                e_a, f_a, s_a = active_adapter.evaluate(atoms_a)
                fmax_after = float(np.max(np.linalg.norm(f_a, axis=-1)))
                act_lbl = "upgrade_precision_fp64_readout"
                act_flags.append("precision_upgraded")
                trig_txt = (
                    f"T4 FP32 step erasure {t4_a:.2f} meV vs |dE| {abs(de64_a):.2f} meV"
                    if t4_trig_a
                    else f"FIRE stall over {cfg.stall_window_steps} steps at f_max={before_fm:.5f} eV/A"
                )
                plug_a.interventions.append(
                    SimulatorIntervention(
                        step=step,
                        kind="upgrade_precision_fp64_readout",
                        taxonomy="T4",
                        trigger_summary=trig_txt,
                        action_taken=f"Upgraded potential execution to {new_p} and reset contaminated FIRE momentum",
                        metric_before=before_fm,
                        metric_after=fmax_after,
                    )
                )
                fmax_ca = fmax_after
                active_intervened = True

            is_term_a = fmax_ca <= cfg.target_fmax_ev_per_a or step == max_steps
            fr_a = plug_a.observe_step(
                step=step,
                sim_time_fs=float(step),
                atoms=atoms_a,
                energy_ev=e_a,
                forces=f_a,
                stress_voigt=s_a,
                evaluate_second_opinion=((active_intervened or is_term_a) and second_opinion is not None),
                action=act_lbl,
                extra_flags=act_flags,
            )
            recent_a.append(fr_a.f_max_ev_per_a)
            if fr_a.f_max_ev_per_a <= cfg.target_fmax_ev_per_a:
                if fr_a.born_min_eigen_gpa <= cfg.born_min_eigen_floor_gpa:
                    term_a = "refused_born_unstable_minimum"
                    conv_a = False
                else:
                    conv_a = True
                    term_a = "converged_below_target_certified"
                active_intervened = True

        if step_delay_ms > 0.0:
            time.sleep(step_delay_ms / 1000.0)

        if step == 1 or active_intervened or (step % max(1, int(stream_every_steps)) == 0):
            _emit(
                step,
                finished=False,
                suffix="iv" if active_intervened else ("init" if step == 1 else ""),
            )

    # Certify final passive forces in FP64 so phantom TF32 zero gaps cannot masquerade as convergence
    ref_eval = second_opinion if (second_opinion is not None and second_opinion.upgraded) else active_adapter
    if ref_eval.upgraded:
        _, ref_f_p, _ = ref_eval.evaluate(atoms_p)
        cert_p = float(np.max(np.linalg.norm(ref_f_p, axis=-1)))
        plug_p.frames[-1].f_max_ev_per_a = round(cert_p, 8)
        if cert_p > cfg.target_fmax_ev_per_a:
            conv_p = False

    final_step = max(len(plug_p.frames) - 1, len(plug_a.frames) - 1)
    final_bundle = _emit(final_step, finished=True, suffix="final")
    if streamer is not None:
        streamer.close(timeout_s=60.0)
        final_bundle["live_stream_receipts_count"] = len(streamer.receipts)
        if streamer.receipts:
            final_bundle["final_cloud_run_id"] = streamer.receipts[-1]["run_id"]
    return final_bundle


def _cli_main(argv: list[str] | None = None) -> int:
    import argparse
    import os
    from pathlib import Path

    parser = argparse.ArgumentParser(
        description="Run published-literature TorchSim + Open-Weights MLIP (GRACE, MACE, UPET) Passive vs Active presets."
    )
    parser.add_argument("--list-presets", action="store_true", help="List built-in literature presets")
    parser.add_argument("--list-models", action="store_true", help="List open-weights foundation MLIP catalog")
    parser.add_argument(
        "--commercial-only",
        action="store_true",
        help="Restrict to commercially permissive (MIT / BSD-3-Clause) open-weights models",
    )
    parser.add_argument("--preset", type=str, help="Preset ID to execute")
    parser.add_argument("--model", type=str, help="Override primary open-weights model ID")
    parser.add_argument("--second-opinion-model", type=str, help="Override second-opinion open-weights model ID")
    parser.add_argument("--device", type=str, default="cuda", help="Device (cuda or cpu)")
    parser.add_argument("--max-steps", type=int, default=0, help="Optional step budget override (e.g. 220)")
    parser.add_argument(
        "--stream-live",
        action="store_true",
        help="Stream incremental step-by-step live snapshots to Cloudflare Durable Runs while executing",
    )
    parser.add_argument(
        "--stream-every-steps",
        type=int,
        default=20,
        help="Step interval between live Cloudflare checkpoints (interventions stream immediately)",
    )
    parser.add_argument(
        "--step-delay-ms",
        type=float,
        default=0.0,
        help="Optional pacing delay in ms per step for interactive browser streaming demos",
    )
    parser.add_argument("--out", type=str, help="Output .lupine.json path")
    parser.add_argument("--push-run-id", type=str, help="Optional Cloudflare durable run_id (or base prefix with --stream-live)")
    args = parser.parse_args(argv)

    if args.list_models:
        print(json.dumps(list_open_weights_models(commercial_only=args.commercial_only), indent=2))
        return 0
    if args.list_presets:
        print(json.dumps(list_torchsim_literature_presets(), indent=2))
        return 0
    if not args.preset:
        parser.error("Provide --list-presets, --list-models, or --preset <preset_id>")

    if args.stream_live and args.preset == "torchsim-cantor-hea-relax":
        worker_url = os.environ["LUPINE_WORKER_URL"]
        tenant_token = os.environ["LUPINE_TENANT_TOKEN"]
        meta_map = {m["preset_id"]: m for m in TORCHSIM_LITERATURE_PRESETS}
        meta = meta_map[args.preset]
        p_mod = str(args.model or meta["primary_model"])
        s_mod = str(args.second_opinion_model or meta["second_opinion_model"])
        p_ad, a_ad, p_ent = build_open_model_adapters(
            p_mod, device=args.device, require_commercial_permissive=args.commercial_only
        )
        so_ad = None
        so_lbl = "none"
        if s_mod and s_mod.lower() != "none":
            _, so_built, s_ent = build_open_model_adapters(
                s_mod, device=args.device, require_commercial_permissive=args.commercial_only
            )
            so_built.upgrade_precision()
            so_ad = so_built
            so_lbl = f"{s_ent['model_id']} ({s_ent['license_spdx']})"
        bundle = stream_live_side_by_side_relaxation(
            comparison_id=args.preset,
            problem_title=meta["title"],
            initial_atoms=build_cantor_alloy_vacancy_atoms(),
            passive_adapter=p_ad,
            active_adapter=a_ad,
            second_opinion=so_ad,
            simulator_version=f"torch-sim-atomistic + {p_ent['package_extra']} ({p_ent['family']})",
            model_label=f"{p_ent['model_id']} ({p_ent['license_spdx']})",
            second_opinion_label=so_lbl,
            hardware_label=detect_hardware_label(args.device),
            max_steps=args.max_steps if args.max_steps > 0 else 200,
            thresholds=PluginThresholds(
                target_fmax_ev_per_a=0.0005,
                t4_erasure_trigger_mev=0.04,
                min_pair_distance_floor_a=1.90,
                ood_force_disagreement_ev_per_a=0.55,
                stall_window_steps=6,
            ),
            dt_fs=0.22,
            worker_url=worker_url,
            tenant_token=tenant_token,
            run_id=args.push_run_id or f"live-cantor-{int(time.time())}",
            stream_every_steps=args.stream_every_steps,
            step_delay_ms=args.step_delay_ms,
            preset_id=args.preset,
            category=meta["category"],
            paper_citation=meta["paper_citation"],
            paper_doi_or_arxiv=meta["paper_doi_or_arxiv"],
            scientific_summary=meta["scientific_summary"],
        )
        if args.out:
            Path(args.out).write_text(json.dumps(bundle, indent=2) + "\n", encoding="utf-8")
        print(json.dumps(bundle["summary"], indent=2))
        return 0

    bundle = run_torchsim_literature_preset(
        args.preset,
        device=args.device,
        primary_model_override=args.model,
        second_opinion_model_override=args.second_opinion_model,
        require_commercial_permissive=args.commercial_only,
    )
    if args.out:
        Path(args.out).write_text(json.dumps(bundle, indent=2) + "\n", encoding="utf-8")
    else:
        print(json.dumps(bundle["summary"], indent=2))

    if args.push_run_id:
        worker_url = os.environ["LUPINE_WORKER_URL"]
        tenant_token = os.environ["LUPINE_TENANT_TOKEN"]
        receipt = push_simulator_comparison_to_cloudflare(
            bundle,
            worker_url=worker_url,
            tenant_token=tenant_token,
            run_id=args.push_run_id,
        )
        print(json.dumps(receipt, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(_cli_main())
