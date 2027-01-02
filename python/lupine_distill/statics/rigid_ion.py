"""ASE calculator for rigid-ion models, evaluated by the Rust engine.

``lupinectl serve-ipi --rigid-ion-model FILE`` computes the energies, forces and stresses. This module plays
the i-PI integrator over a local socket, so that every calculation in this package can run on an ionic crystal
with full long-range electrostatics::

    with RigidIonCalculator("distill/crates/lupine-atomistic/models/nacl-fumi-tosi.json") as calculator:
        compute_schottky_formation(calculator, "NaCl", "rocksalt", 5.62, supercell=(4, 4, 4))

Build the binary with ``cargo build --release --bin lupinectl`` in ``distill/``.
"""

from __future__ import annotations

import json
import os
import shutil
import socket
import struct
import subprocess
import tempfile
import time
from pathlib import Path
from typing import Final, Sequence

import numpy as np
from ase import Atoms
from ase.calculators.calculator import Calculator, all_changes
from ase.io import write
from ase.stress import full_3x3_to_voigt_6_stress

from lupine_distill.statics.errors import CalculationError, InputValidationError

# CODATA 2018, the values the engine converts with.
_BOHR: Final[float] = 0.529177210903
_HARTREE: Final[float] = 27.211386245988
_HEADER: Final[int] = 12
_START_TIMEOUT_S: Final[float] = 20.0
_REPLY_TIMEOUT_S: Final[float] = 600.0
_BINARY: Final[Path] = (
    Path(__file__).resolve().parents[3]
    / "distill"
    / "target"
    / "release"
    / ("lupinectl.exe" if os.name == "nt" else "lupinectl")
)


def find_lupinectl() -> Path | None:
    """``$LUPINECTL``, the release build in this repository, or ``lupinectl`` on the path."""
    override = os.environ.get("LUPINECTL")
    if override:
        return Path(override)
    if _BINARY.is_file():
        return _BINARY
    found = shutil.which("lupinectl")
    return Path(found) if found else None


class RigidIonCalculator(Calculator):
    """Energy, forces and stress of a rigid-ion model. Use as a context manager, or call ``close()``.

    ``audit`` holds what the engine reported with the last result, including the error bounds of its
    electrostatic sum.
    """

    implemented_properties = ["energy", "free_energy", "forces", "stress"]

    def __init__(self, model_file: str | os.PathLike[str], lupinectl: Path | None = None) -> None:
        super().__init__()
        self.model_file = Path(model_file).resolve()
        if not self.model_file.is_file():
            raise InputValidationError(f"rigid-ion model file missing: {self.model_file}")
        binary = lupinectl or find_lupinectl()
        if binary is None or not Path(binary).is_file():
            raise InputValidationError(
                "lupinectl not found; build it with `cargo build --release --bin lupinectl` "
                "in distill/ or set LUPINECTL"
            )
        self._binary = Path(binary)
        self._species: tuple[int, ...] | None = None
        self._scratch: tempfile.TemporaryDirectory[str] | None = None
        self._process: subprocess.Popen[bytes] | None = None
        self._connection: socket.socket | None = None
        self.audit: dict[str, object] = {}

    def __enter__(self) -> RigidIonCalculator:
        return self

    def __exit__(self, *_: object) -> None:
        self.close()

    def __del__(self) -> None:
        self.close()

    def close(self) -> None:
        """Stop the engine and remove its temporary files."""
        connection, self._connection = getattr(self, "_connection", None), None
        if connection is not None:
            try:
                self._send(connection, "EXIT")
            except OSError:
                pass
            connection.close()
        process, self._process = getattr(self, "_process", None), None
        if process is not None:
            try:
                process.wait(timeout=10)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()
        scratch, self._scratch = getattr(self, "_scratch", None), None
        if scratch is not None:
            scratch.cleanup()
        self._species = None

    def calculate(
        self,
        atoms: Atoms | None = None,
        properties: Sequence[str] = ("energy",),
        system_changes: Sequence[str] = all_changes,
    ) -> None:
        super().calculate(atoms, properties, system_changes)
        structure = self.atoms
        if len(structure) == 1:
            # Energies are measured from isolated ions, and a lone ion is never a neutral crystal.
            self.results = {"energy": 0.0, "free_energy": 0.0, "forces": np.zeros((1, 3))}
            return
        species = tuple(int(z) for z in structure.numbers)
        if self._connection is None or species != self._species:
            self.close()
            self._start(structure)
            self._species = species
        try:
            energy, forces, virial, extra = self._evaluate(structure)
        except (OSError, CalculationError) as exc:
            reason = self._log()
            self.close()
            raise CalculationError(f"rigid-ion engine failed: {reason or exc}") from exc
        self.audit = json.loads(extra) if extra else {}
        stress = -virial / structure.get_volume()
        self.results = {
            "energy": energy,
            "free_energy": energy,
            "forces": forces,
            "stress": full_3x3_to_voigt_6_stress(stress),
        }

    # -- engine process and i-PI protocol ----------------------------------

    def _start(self, atoms: Atoms) -> None:
        self._scratch = tempfile.TemporaryDirectory(prefix="lupine-")
        folder = Path(self._scratch.name)
        template = folder / "species.extxyz"
        bare = Atoms(atoms.symbols, positions=atoms.positions, cell=atoms.cell, pbc=atoms.pbc)
        write(template, bare, format="extxyz")
        with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as server:
            server.bind(("127.0.0.1", 0))
            server.listen(1)
            server.settimeout(0.1)
            port = server.getsockname()[1]
            with open(folder / "log", "wb") as log:
                self._process = subprocess.Popen(
                    [
                        str(self._binary),
                        "serve-ipi",
                        "--integrator-tcp",
                        f"127.0.0.1:{port}",
                        "--template",
                        str(template),
                        "--rigid-ion-model",
                        str(self.model_file),
                        "--output",
                        str(folder / "report.json"),
                    ],
                    stdout=log,
                    stderr=log,
                )
            deadline = time.monotonic() + _START_TIMEOUT_S
            while True:
                try:
                    self._connection, _ = server.accept()
                    break
                except TimeoutError:
                    if self._process.poll() is not None or time.monotonic() > deadline:
                        reason = self._log() or "it did not connect"
                        self.close()
                        raise CalculationError(
                            f"rigid-ion engine did not start: {reason}"
                        ) from None
        self._connection.settimeout(_REPLY_TIMEOUT_S)
        self._connection.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)

    def _log(self) -> str:
        """The engine's error message, once it has exited."""
        if self._process is None or self._scratch is None:
            return ""
        try:
            self._process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            return ""
        text = (Path(self._scratch.name) / "log").read_text(encoding="utf-8", errors="replace")
        return " ".join(text.split())

    @staticmethod
    def _send(connection: socket.socket, header: str, *payload: bytes) -> None:
        connection.sendall(header.ljust(_HEADER).encode("ascii") + b"".join(payload))

    def _read(self, size: int) -> bytes:
        assert self._connection is not None
        chunks = bytearray()
        while len(chunks) < size:
            chunk = self._connection.recv(size - len(chunks))
            if not chunk:
                raise CalculationError("the engine closed the connection")
            chunks += chunk
        return bytes(chunks)

    def _expect(self, *headers: str) -> str:
        header = self._read(_HEADER).decode("ascii").strip()
        if header not in headers:
            raise CalculationError(f"expected {' or '.join(headers)}, got {header!r}")
        return header

    def _evaluate(self, atoms: Atoms) -> tuple[float, np.ndarray, np.ndarray, bytes]:
        connection = self._connection
        assert connection is not None
        self._send(connection, "STATUS")
        if self._expect("READY", "NEEDINIT") == "NEEDINIT":
            self._send(connection, "INIT", struct.pack("<ii", 0, 1), b"\0")
        # Cell vectors are columns on the wire.
        cell = atoms.cell.array.T / _BOHR
        self._send(
            connection,
            "POSDATA",
            np.asarray(cell, dtype="<f8").tobytes(),
            np.asarray(np.linalg.inv(cell), dtype="<f8").tobytes(),
            struct.pack("<i", len(atoms)),
            np.asarray(atoms.positions / _BOHR, dtype="<f8").tobytes(),
        )
        self._send(connection, "STATUS")
        self._expect("HAVEDATA")
        self._send(connection, "GETFORCE")
        self._expect("FORCEREADY")
        (energy,) = struct.unpack("<d", self._read(8))
        (count,) = struct.unpack("<i", self._read(4))
        if count != len(atoms):
            raise CalculationError(f"asked for {len(atoms)} forces, got {count}")
        forces = np.frombuffer(self._read(24 * count), dtype="<f8").reshape(-1, 3)
        virial = np.frombuffer(self._read(72), dtype="<f8").reshape(3, 3)
        (length,) = struct.unpack("<i", self._read(4))
        extra = self._read(length)
        return energy * _HARTREE, forces * _HARTREE / _BOHR, virial * _HARTREE, extra


__all__ = ["RigidIonCalculator", "find_lupinectl"]
